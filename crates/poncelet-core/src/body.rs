//! Bodies, shape lookup and persistent face names.
//!
//! A *body* starts with a feature whose operation is `new`; each `join`, `cut` or
//! `intersect` feature targeting it produces its next version. The current version of a
//! body is its *tip*: a design feature that no other feature targets. A body is named
//! after its first feature. Features below the rollback bar are not part of the bodies
//! (the part is shown as it is at the bar).
//!
//! Insertion au milieu de l'arbre ([`splice_into_chain`], crochet d'insertion installé
//! par [`crate::features`]) : une fonction créée pendant que la barre est remontée vise la
//! pointe du corps **à la barre** ; la fonction mise de côté qui visait la même version du
//! corps est raccordée à la nouvelle (sa `target` change, dans le même pas d'annulation),
//! pour que la chaîne reste linéaire quand la barre redescend. Ses sélections d'arêtes
//! sont alors résolues sur le nouveau solide par le nommage persistant (nom exact →
//! lignée → géométrie), ou elle passe « à réparer ».

use crate::cache::{BuiltShape, ShapeCache, key_from_text};
use crate::feature::{is_design_kind, merged_of};
use gustave_document::{Document, FeatureRegistry, Object, ObjectId, ObjectState, Value};
use kernel_api::TopoId;
use serde::Serialize;
use std::collections::HashSet;
use std::sync::Arc;

/// Property hiding an object in the 3D view (`true`; absent = shown): on the first
/// feature of a body (the whole body is hidden), on a sketch or on construction
/// geometry. Saved in the document; set by `design.visibility.set` (one undo step).
///
/// Conception (français) : la visibilité est une propriété ordinaire du document (elle
/// voyage avec le fichier et s'annule), mais aucune fonction ne la lit : les empreintes
/// des formes ne la contiennent pas, si bien que masquer un corps ne change ni ses
/// solides ni leur `shape_key` (le recalcul déclenché retrouve tout dans le cache).
pub const HIDDEN_KEY: &str = "hidden";

/// `true` when the object carries `hidden = true` ([`HIDDEN_KEY`]).
pub fn is_hidden(o: &Object) -> bool {
    matches!(o.props.get(HIDDEN_KEY), Some(Value::Bool(true)))
}

/// A body of the part.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Body {
    /// Body name (its first feature's name; the tip's name if several branches exist).
    pub name: String,
    /// Feature holding the current version.
    pub tip: String,
    /// Features of the body, first to last.
    pub features: Vec<String>,
    /// Hidden in the 3D view (its first feature carries [`HIDDEN_KEY`]).
    pub hidden: bool,
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) tip_id: Option<ObjectId>,
}

impl Body {
    /// Id of the tip feature.
    pub fn tip_id(&self) -> Option<ObjectId> {
        self.tip_id
    }
}

fn target_of(o: &Object) -> Option<ObjectId> {
    crate::feature::chain_target(o)
}

/// Bodies of a document, in the order of their tips.
pub fn bodies(doc: &Document) -> Vec<Body> {
    bodies_where(doc, |o| !doc.is_rolled_back(o.id))
}

/// Bodies as they are just before the object at position `pos` of the document (the
/// features from `pos` on are ignored): the candidates of an automatic operation
/// (lot K1).
pub(crate) fn bodies_before(doc: &Document, pos: usize) -> Vec<Body> {
    bodies_where(doc, |o| {
        !doc.is_rolled_back(o.id) && doc.position(o.id).is_some_and(|p| p < pos)
    })
}

/// Bodies made of the design features kept by `keep`.
///
/// Conception (français) : une jointure peut fusionner d'autres corps (`merge`, lot
/// K1) : leurs pointes ne sont plus des pointes, et leurs fonctions rejoignent la liste
/// du corps fusionné (ordre du document) ; le nom reste celui du corps cible, le plus
/// ancien.
fn bodies_where(doc: &Document, keep: impl Fn(&Object) -> bool) -> Vec<Body> {
    let design: Vec<&Object> = doc
        .objects()
        .filter(|o| is_design_kind(&o.kind) && !o.suppressed && keep(o))
        .collect();
    let targeted: HashSet<ObjectId> = design
        .iter()
        .flat_map(|o| target_of(o).into_iter().chain(merged_of(o)))
        .collect();
    let mut out: Vec<Body> = Vec::new();
    for tip in design.iter().filter(|o| !targeted.contains(&o.id)) {
        let mut chain = vec![tip.name.clone()];
        let mut seen = HashSet::from([tip.id]);
        let mut cur: &Object = tip;
        let mut absorbed: Vec<ObjectId> = merged_of(tip);
        while let Some(t) = target_of(cur).and_then(|id| doc.get(id)) {
            if !seen.insert(t.id) {
                break;
            }
            chain.push(t.name.clone());
            absorbed.extend(merged_of(t));
            cur = t;
        }
        chain.reverse();
        let root = chain[0].clone();
        if !absorbed.is_empty() {
            absorb(doc, &mut chain, &mut seen, absorbed);
        }
        let name = if out.iter().any(|b| b.name == root) {
            tip.name.clone()
        } else {
            root
        };
        let hidden = doc.by_name(&chain[0]).is_some_and(is_hidden);
        out.push(Body {
            hidden,
            name,
            tip: tip.name.clone(),
            features: chain,
            tip_id: Some(tip.id),
        });
    }
    out
}

/// Adds the features of the bodies merged into a chain (`merge`, lot K1), keeping
/// the document order (the first feature stays first: the target body is the oldest).
fn absorb(
    doc: &Document,
    chain: &mut Vec<String>,
    seen: &mut HashSet<ObjectId>,
    mut todo: Vec<ObjectId>,
) {
    let mut ids: Vec<ObjectId> = chain
        .iter()
        .filter_map(|n| doc.by_name(n).map(|o| o.id))
        .collect();
    let mut hops = 0;
    while let Some(id) = todo.pop() {
        hops += 1;
        if hops > 100_000 || !seen.insert(id) {
            continue;
        }
        let Some(o) = doc.get(id) else { continue };
        ids.push(id);
        todo.extend(target_of(o));
        todo.extend(merged_of(o));
    }
    let first = ids.first().copied();
    ids.sort_by_key(|id| (Some(*id) != first, doc.position(*id).unwrap_or(usize::MAX)));
    *chain = ids
        .into_iter()
        .filter_map(|id| doc.get(id).map(|o| o.name.clone()))
        .collect();
}

/// Insertion hook (see [`gustave_document::FeatureRegistry::add_insert_hook`]): when a
/// feature that modifies a body (join/cut/intersect, fillet, chamfer) is inserted in the
/// middle of the tree, the later feature that modified the same body version now builds
/// on the inserted one (`target` re-pointed). Returns the property edit, if any.
pub fn splice_into_chain(
    doc: &Document,
    inserted: &Object,
) -> Vec<(ObjectId, String, Option<Value>)> {
    if !is_design_kind(&inserted.kind) {
        return Vec::new();
    }
    let Some(base) = target_of(inserted) else {
        return Vec::new();
    };
    let Some(pos) = doc.position(inserted.id) else {
        return Vec::new();
    };
    doc.objects()
        .skip(pos + 1)
        .find(|o| is_design_kind(&o.kind) && target_of(o) == Some(base))
        .map(|next| vec![(next.id, "target".to_string(), Some(Value::Ref(inserted.id)))])
        .unwrap_or_default()
}

/// Finds the body named `name`, or the body containing the feature named `name`.
pub fn find_body(doc: &Document, name: &str) -> Result<Body, String> {
    let all = bodies(doc);
    if let Some(b) = all.iter().find(|b| b.name == name) {
        return Ok(b.clone());
    }
    if let Some(b) = all.iter().find(|b| b.features.iter().any(|f| f == name)) {
        return Ok(b.clone());
    }
    let names: Vec<&str> = all.iter().map(|b| b.name.as_str()).collect();
    Err(if names.is_empty() {
        format!("no body named `{name}`: the part has no body yet")
    } else {
        format!("no body named `{name}` (bodies: {})", names.join(", "))
    })
}

/// The tip of the most recent body (default target of join/cut/intersect).
pub fn last_body_tip(doc: &Document) -> Option<ObjectId> {
    bodies(doc).last().and_then(|b| b.tip_id)
}

/// Fetches the solid of a design feature after recomputing the document. A shape
/// evicted from the cache is rebuilt by recomputing the feature again.
pub fn feature_shape(
    doc: &mut Document,
    features: &FeatureRegistry,
    id: ObjectId,
) -> Result<Arc<BuiltShape>, String> {
    doc.recompute(features);
    let cache = ShapeCache::global();
    for attempt in 0..2 {
        let o = doc.get(id).ok_or("the feature no longer exists")?;
        let name = o.name.clone();
        if !is_design_kind(&o.kind) {
            return Err(format!("`{name}` is a {}, not a body feature", o.kind));
        }
        if o.suppressed {
            return Err(format!("`{name}` is suppressed"));
        }
        if doc.is_rolled_back(id) {
            return Err(format!("`{name}` is below the rollback bar"));
        }
        match doc.state(id) {
            ObjectState::Error(m) | ObjectState::Blocked(m) => {
                return Err(format!("`{name}` is in error: {m}"));
            }
            _ => {}
        }
        let key = match doc.outputs(id).and_then(|out| out.get("shape_key")) {
            Some(Value::Text(k)) => key_from_text(k),
            _ => None,
        }
        .ok_or_else(|| {
            format!(
                "`{name}` has no shape: the session must use the Poncelet features \
                 (poncelet_core::features())"
            )
        })?;
        if let Some(s) = cache.get(id, key) {
            return Ok(s);
        }
        if attempt == 0 {
            doc.mark_dirty(id);
            doc.recompute(features);
        }
    }
    Err("the shape could not be rebuilt (custom shape cache in use?)".into())
}

/// Parses the text form of a [`TopoId`] (as printed by its `Display`): `F/start`,
/// `F/end`, `F/side[l:s]`, `F/rev[l:s]`, `F/in<k>(<name>)`, `F/imported[i]`,
/// `F/fillet[<edge>]`, `F/chamfer[<edge>]`, `F/corner[<vertex>]`.
pub fn parse_topo_id(text: &str) -> Result<TopoId, String> {
    text.trim()
        .parse::<TopoId>()
        .map_err(|_| format!("`{text}` is not a face name (e.g. `Extrude1/side[2:5]`)"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel_api::FaceRole;

    #[test]
    fn topo_ids_roundtrip_through_text() {
        let side = TopoId::new(
            "Extrude1",
            FaceRole::Side {
                loop_index: 2,
                segment_index: 5,
            },
        );
        let ids = [
            side.clone(),
            TopoId::new("E", FaceRole::StartCap),
            TopoId::new("E", FaceRole::EndCap),
            TopoId::new(
                "R",
                FaceRole::Revolved {
                    loop_index: 0,
                    segment_index: 1,
                },
            ),
            TopoId::new("I", FaceRole::Imported { index: 3 }),
            TopoId::from_input("Cut2", 0, TopoId::from_input("Cut1", 1, side)),
        ];
        for id in ids {
            assert_eq!(parse_topo_id(&id.to_string()), Ok(id.clone()), "{id}");
        }
        for bad in ["", "x", "/start", "E/side[1]", "E/in0(E/start", "E/what"] {
            assert!(parse_topo_id(bad).is_err(), "{bad}");
        }
    }
}
