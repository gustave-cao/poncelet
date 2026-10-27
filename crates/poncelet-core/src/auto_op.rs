//! Automatic operation of the additive features (lot K1 of doc 19, ADR-0026).
//!
//! Conception (français) : une extrusion, une révolution, un balayage ou un lissage
//! créés avec l'opération `auto` (la valeur par défaut des opérations et du dialogue)
//! fusionnent avec **tous** les corps que leur volume touche ou chevauche — contact de
//! face compris, à la tolérance du noyau — et créent un nouveau corps sinon.
//!
//! Règles :
//! - **Quand** : la décision est prise à la création de la fonction et à chaque
//!   modification de la fonction elle-même (dialogue validé, `design.set_operation`
//!   avec `auto`). Elle est ensuite **figée** dans le document : `target` (le corps le
//!   plus ancien touché, qui garde son nom) et `merge` (les pointes des autres corps
//!   touchés). Une reconstruction ne la refait jamais : modifier un paramètre amont ne
//!   fait pas basculer un corps de « fusionné » à « séparé » ni l'inverse (pas de
//!   structure de corps qui dépende de la géométrie à chaque recalcul).
//! - **Contact** : l'union de l'outil et du corps candidat réussit et forme moins de
//!   composantes connexes que les deux pris séparément. Un contact par une arête ou un
//!   point seul, que le noyau ne sait pas unir, ne compte pas : nouveau corps.
//! - **Candidats** : les corps tels qu'ils sont juste avant la fonction (ordre de
//!   l'arbre, barre de reprise comprise). Un corps dont la pointe est déjà reprise par
//!   une fonction plus loin (barre remontée) n'est fusionné qu'en cible : la fonction
//!   suivante est alors raccordée à la nouvelle (comme une insertion).
//! - **Étendues liées à un corps** (`through_all`, `up_to_next`, `up_to_face`) : elles
//!   ont besoin d'une cible dès la création ; l'opération `auto` y garde la cible
//!   choisie (corps de la face d'esquisse ou dernier corps), sans test de contact.
//! - Les documents enregistrés gardent leur comportement : une opération absente ou
//!   `new` reste « nouveau corps », `join` / `cut` / `intersect` restent explicites.

use crate::body::{bodies_before, feature_shape, splice_into_chain};
use crate::cache::{BuiltShape, StableHasher};
use crate::feature::{
    Engine, MERGE_KEY, Operation, TargetInput, boolean_fault, chain_target, is_design_kind,
    merged_of, requested_operation,
};
use crate::ops::fail;
use gustave_api::OpError;
use gustave_document::{
    Document, EvalContext, Fault, FeatureRegistry, Object, ObjectId, ObjectState, Value,
};
use kernel_api::{BooleanKind, Kernel, Mesh, TopoHistory, weld_map};
use kernel_mesh::{MeshKernel, MeshSolid};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// What an automatic operation did (result of the creation and edition operations).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct AutoReport {
    /// `merged`: the feature joined the bodies it touches; `new`: it touches no body
    /// and starts its own.
    pub result: String,
    /// Bodies merged, oldest first (the first one keeps its name); empty for `new`.
    pub bodies: Vec<String>,
}

impl AutoReport {
    fn new_body() -> Self {
        Self {
            result: "new".into(),
            bodies: Vec::new(),
        }
    }
}

/// Hashes the merged bodies into a shape key (nothing when there are none: historical
/// keys unchanged).
pub(crate) fn hash_merged(h: &mut StableHasher, merged: &[TargetInput]) {
    for m in merged {
        h.str("merge").u64(m.key);
    }
}

impl Engine {
    /// Unites the bodies merged by a join (`merge`) with the joined solid.
    pub(crate) fn merge_bodies(
        &self,
        ctx: &EvalContext<'_>,
        mut solid: MeshSolid,
        history: &mut TopoHistory,
        merged: &[TargetInput],
        feature: &str,
        depth: usize,
    ) -> Result<MeshSolid, Fault> {
        for m in merged {
            let other = self.target_shape(ctx, m, depth)?;
            let r = self
                .kernel
                .boolean(&solid, &other.solid, BooleanKind::Union, feature)
                .map_err(|e| {
                    boolean_fault(e, Operation::Join, &m.body, Some((&solid, &other.solid)))
                })?;
            history.extend(r.history);
            solid = r.shape;
        }
        Ok(solid)
    }
}

/// Number of connected pieces of a mesh (triangles sharing a vertex, welded at `tol`).
fn components(mesh: &Mesh, tol: f64) -> usize {
    let rep = weld_map(&mesh.positions, tol);
    let mut parent: Vec<u32> = (0..mesh.positions.len() as u32).collect();
    fn find(parent: &mut [u32], mut x: u32) -> u32 {
        while parent[x as usize] != x {
            let up = parent[parent[x as usize] as usize];
            parent[x as usize] = up;
            x = up;
        }
        x
    }
    for t in &mesh.triangles {
        let a = find(&mut parent, rep[t[0] as usize]);
        for v in &t[1..] {
            let b = find(&mut parent, rep[*v as usize]);
            if a != b {
                parent[b as usize] = a;
            }
        }
    }
    let mut roots = HashSet::new();
    for t in &mesh.triangles {
        roots.insert(find(&mut parent, rep[t[0] as usize]));
    }
    roots.len()
}

/// `true` when the solids `a` and `b` touch (a face in common) or overlap, within the
/// kernel tolerance: their union succeeds and forms fewer pieces than they do apart.
pub fn touches(a: &MeshSolid, b: &MeshSolid) -> bool {
    let kernel = MeshKernel::new();
    let tol = 10.0 * kernel.options().weld_tolerance;
    let (p, q) = (a.mesh().bbox(), b.mesh().bbox());
    let apart = p.min.x > q.max.x + tol
        || q.min.x > p.max.x + tol
        || p.min.y > q.max.y + tol
        || q.min.y > p.max.y + tol
        || p.min.z > q.max.z + tol
        || q.min.z > p.max.z + tol;
    if apart {
        return false;
    }
    match kernel.boolean(a, b, BooleanKind::Union, "auto") {
        Ok(r) => {
            components(r.shape.mesh(), tol) < components(a.mesh(), tol) + components(b.mesh(), tol)
        }
        Err(_) => false,
    }
}

/// `true` when the extent of the feature needs its target body from the start
/// (`through_all`, `up_to_next`, `up_to_face`): no contact test.
pub(crate) fn needs_target(o: &Object) -> bool {
    matches!(o.props.get("extent"), Some(Value::Text(e)) if e == "through_all" || e == "up_to_next")
        || o.props.contains_key("up_to_face")
}

fn body_name(doc: &Document, tip: ObjectId) -> String {
    doc.outputs(tip)
        .and_then(|out| out.get("body"))
        .and_then(|v| match v {
            Value::Text(t) => Some(t.clone()),
            _ => None,
        })
        .or_else(|| doc.get(tip).map(|o| o.name.clone()))
        .unwrap_or_default()
}

/// Report of a feature whose automatic operation is already resolved (from its
/// `target` and `merge`).
pub fn report_of(doc: &Document, o: &Object) -> AutoReport {
    match chain_target(o) {
        None => AutoReport::new_body(),
        Some(t) => AutoReport {
            result: "merged".into(),
            bodies: std::iter::once(t)
                .chain(merged_of(o))
                .map(|id| body_name(doc, id))
                .collect(),
        },
    }
}

fn failed(doc: &Document, id: ObjectId) -> bool {
    matches!(
        doc.state(id),
        ObjectState::Error(_) | ObjectState::Blocked(_)
    )
}

/// Resolves the automatic operation of the feature `id` (no-op unless its stored
/// operation is `auto`): tests the contact of its volume with the bodies before it and
/// stores the result (`target`, `merge`). Must run inside a group of the caller (one
/// undo step with the creation or the edition).
pub(crate) fn resolve(
    doc: &mut Document,
    features: &FeatureRegistry,
    id: ObjectId,
    origin: &str,
) -> Result<Option<AutoReport>, OpError> {
    let Some(o) = doc.get(id) else {
        return Ok(None);
    };
    if requested_operation(o) != Ok(Operation::Auto) {
        return Ok(None);
    }
    if needs_target(o) {
        doc.recompute(features);
        let o = doc
            .get(id)
            .ok_or_else(|| fail("the feature no longer exists"))?;
        return Ok(Some(report_of(doc, o)));
    }
    let name = o.name.clone();
    let previous = (
        o.props.get("target").cloned(),
        o.props.get(MERGE_KEY).cloned(),
    );
    let set = |doc: &mut Document, target: Option<Value>, merge: Option<Value>| {
        doc.transact(format!("Automatic operation of {name}"), origin, |t| {
            t.set(id, "target", target)?;
            t.set(id, MERGE_KEY, merge)
        })
    };
    if previous.0.is_some() || previous.1.is_some() {
        set(doc, None, None)?;
    }
    // Sans cible, la fonction est son propre corps : sa forme est l'outil.
    doc.recompute(features);
    let tool = match feature_shape(doc, features, id) {
        Ok(t) if !failed(doc, id) => t,
        _ => {
            // En erreur : rien à décider, la cible d'avant est rendue.
            if previous.0.is_some() || previous.1.is_some() {
                set(doc, previous.0, previous.1)?;
                doc.recompute(features);
            }
            return Ok(None);
        }
    };
    let pos = doc
        .position(id)
        .ok_or_else(|| fail("the feature no longer exists"))?;
    let later_used: HashSet<ObjectId> = doc
        .objects()
        .skip(pos + 1)
        .filter(|x| is_design_kind(&x.kind))
        .flat_map(|x| chain_target(x).into_iter().chain(merged_of(x)))
        .collect();
    let mut candidates = bodies_before(doc, pos);
    let root_pos: HashMap<String, usize> = candidates
        .iter()
        .map(|b| {
            let p = b
                .features
                .first()
                .and_then(|f| doc.by_name(f))
                .and_then(|f| doc.position(f.id))
                .unwrap_or(usize::MAX);
            (b.tip.clone(), p)
        })
        .collect();
    candidates.sort_by_key(|b| root_pos.get(&b.tip).copied().unwrap_or(usize::MAX));
    let mut touched: Vec<(ObjectId, String)> = Vec::new();
    for b in candidates {
        let Some(tip) = b.tip_id() else { continue };
        if failed(doc, tip) {
            continue;
        }
        let Ok(shape): Result<Arc<BuiltShape>, _> = feature_shape(doc, features, tip) else {
            continue;
        };
        if touches(&tool.solid, &shape.solid) {
            touched.push((tip, b.name.clone()));
        }
    }
    let Some(((first, _), rest)) = touched.split_first() else {
        return Ok(Some(AutoReport::new_body()));
    };
    let merged: Vec<&(ObjectId, String)> = rest
        .iter()
        .filter(|(tip, _)| !later_used.contains(tip))
        .collect();
    let merge = (!merged.is_empty()).then(|| Value::Refs(merged.iter().map(|m| m.0).collect()));
    set(doc, Some(Value::Ref(*first)), merge)?;
    // Barre remontée : la fonction suivante qui reprenait la même version du corps
    // continue sur la nouvelle (comme une insertion).
    let splice = doc
        .get(id)
        .map(|o| splice_into_chain(doc, o))
        .unwrap_or_default();
    if !splice.is_empty() {
        doc.transact(format!("Automatic operation of {name}"), origin, |t| {
            for (u, k, v) in &splice {
                t.set(*u, k, v.clone())?;
            }
            Ok::<(), gustave_document::DocError>(())
        })?;
    }
    doc.recompute(features);
    let mut bodies = vec![touched[0].1.clone()];
    bodies.extend(merged.iter().map(|m| m.1.clone()));
    Ok(Some(AutoReport {
        result: "merged".into(),
        bodies,
    }))
}

/// Adds the feature `o` and resolves its automatic operation (one undo step).
pub(crate) fn add_resolved(
    doc: &mut Document,
    features: &FeatureRegistry,
    o: Object,
    label: String,
    origin: String,
) -> Result<Option<AutoReport>, OpError> {
    let id = o.id;
    if requested_operation(&o) != Ok(Operation::Auto) {
        doc.transact(label, origin, |t| t.add(o))?;
        return Ok(None);
    }
    doc.group(label.clone(), origin.clone(), |doc| {
        doc.transact(label, origin.clone(), |t| t.add(o))?;
        resolve(doc, features, id, &origin)
    })
}
