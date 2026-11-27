//! Saved elements: reusable bodies inserted into a part (`design.element` features).
//!
//! Conception (français, lot L1 du doc 19, ADR-0032, doc 21) : un **élément enregistré**
//! est un corps mis de côté dans une bibliothèque (dossier de l'utilisateur ou du projet)
//! pour être réinséré dans une autre conception : un clip, une attache, un pied, un
//! logement d'aimant… Il porte :
//! - une partie **à ajouter** (le corps lui-même, forme figée : maillage fermé avec ses
//!   faces) ;
//! - en option une partie **à enlever** (la fente de dégagement d'un clip, le logement
//!   d'une attache) : à l'insertion, elle est soustraite du corps hôte **avant** que la
//!   partie à ajouter y soit fusionnée, dans la même fonction, donc en une seule étape
//!   d'annulation ;
//! - des **repères d'accroche** (origine, axe X, normale « vers la matière » de
//!   l'élément) : poser l'élément, c'est faire coïncider un repère avec un point d'un plan
//!   ou d'une face plane, normale contre normale, puis le tourner autour de la normale,
//!   le décaler, ou le retourner.
//!
//! La fonction `design.element` de l'arbre garde **toute** la définition de l'élément
//! (propriété `frozen`) : le document reste autonome et se reconstruit à l'identique
//! même si la bibliothèque a disparu (pas de code, pas de lien obligatoire — ADR-0031
//! §4 et §6). Le chemin d'origine (`source`) ne sert qu'à « Mettre à jour depuis la
//! bibliothèque » (`design.element.update`), une opération explicite.
//!
//! Placement (propriétés de la fonction) :
//! - `plane` (plan d'origine ou de construction) ou `face` + `support` (face plane d'un
//!   corps), décalé de `plane_offset` le long de la normale ;
//! - `x`, `y` : position dans le repère du plan ou de la face (absents sur une face : le
//!   centre de la face ; sur un plan : l'origine du plan) ;
//! - `angle` : rotation autour de la normale ; `flip` : retourne l'élément (sa normale
//!   d'accroche part dans l'autre sens, l'élément entre dans la face) ;
//! - `anchor` : nom du repère d'accroche (absent : le premier).
//!
//! Opération (comme une extrusion, ADR-0026) : `auto` par défaut (fusion avec les corps
//! que la partie à ajouter touche, décidée à la création puis figée), `join`, `cut`,
//! `intersect`, `new`. La partie à enlever ne s'applique qu'à un corps cible : avec
//! `new` (ou `auto` sans contact), elle est ignorée et la sortie `removal` le dit
//! (`ignored`).

pub mod anchors;
pub mod library;
pub(crate) mod ops;
pub(crate) mod share;
pub mod template;
pub mod thumbnail;

use crate::cache::{BuiltShape, StableHasher};
use crate::feature::{
    Engine, Evaluated, Operation, bool_prop, boolean_fault, check_material_removed, kernel_error,
    material_of, merge_inputs, operation_of, quantity_prop, target_input, text_prop,
};
use crate::placement::{Frame, planar_faces, resolve_faces, selections_at, support_of};
use gustave_document::{EvalContext, Fault, Object, Value};
use gustave_math::{Point3, Transform3, Vec3};
use gustave_units::Dimension;
use kernel_api::{FaceRole, Kernel, Mesh, TopoHistory, TopoId};
use kernel_mesh::MeshSolid;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Kind of inserted elements.
pub const ELEMENT_KIND: &str = "design.element";

/// Property holding the frozen definition of the element ([`ElementDef`] as JSON).
pub const FROZEN_KEY: &str = "frozen";

/// Version of the element definition format: 1 for frozen shapes (lot L1), 2 for
/// parametric templates (lot L3; a frozen element is still written as 1, so that its
/// bytes do not change).
pub const FORMAT: u32 = 2;
/// Format written for a frozen element.
pub const FORMAT_FROZEN: u32 = 1;

/// `nature` of a frozen element.
pub const NATURE_FROZEN: &str = "frozen";
/// `nature` of a parametric template.
pub const NATURE_TEMPLATE: &str = "template";

/// Name of the default anchor (bottom of the body, at the centre of its bounding box).
pub const ANCHOR_BASE: &str = "Base";
/// Name of the anchor at the origin of the source part.
pub const ANCHOR_ORIGIN: &str = "Origin";

/// An anchor of an element: where and how it is posed (element coordinates).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Anchor {
    /// Name shown in the placement choice (`Base`, `Origin`, or a name given when
    /// saving).
    pub name: String,
    /// Origin (mm).
    pub origin: [f64; 3],
    /// X axis (unit): the direction that the rotation angle starts from.
    pub x: [f64; 3],
    /// Normal (unit), pointing into the element: posed on a face, it is aligned with
    /// the outward normal of the face, so that the element stands on it.
    pub normal: [f64; 3],
    /// How the anchor was found (recomputed on the shape of a template); absent in the
    /// elements of lot L1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<anchors::AnchorRule>,
}

impl Anchor {
    fn vec(a: [f64; 3]) -> Vec3 {
        Vec3::new(a[0], a[1], a[2])
    }

    /// Element → anchor-local transform (inverse of the anchor frame), turned upside
    /// down when `flip` (rotation of 180° about the anchor X axis).
    fn to_local(&self, flip: bool) -> Result<Transform3, Fault> {
        let n = Self::vec(self.normal)
            .normalized()
            .ok_or_else(|| anchor_fault(&self.name))?;
        let x = Self::vec(self.x);
        let x = (x - n * x.dot(n))
            .normalized()
            .ok_or_else(|| anchor_fault(&self.name))?;
        let mut y = n.cross(x);
        if flip {
            y = -y;
        }
        let o = Point3::new(self.origin[0], self.origin[1], self.origin[2]);
        Transform3::from_frame(o, x, y)
            .and_then(|t| t.inverse())
            .ok_or_else(|| anchor_fault(&self.name))
    }
}

fn anchor_fault(name: &str) -> Fault {
    Fault::generic(format!(
        "anchor `{name}` of the element is degenerate (its X axis and normal must be \
         independent)"
    ))
}

/// Definition of a saved element, as stored in its package and frozen in every
/// `design.element` feature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ElementDef {
    /// Format version ([`FORMAT`]).
    pub format: u32,
    /// Package id (`local/elements/<slug>`, compatible with `.cuvpkg` ids).
    pub id: String,
    /// Package version (semantic version).
    pub version: String,
    /// Name given by the user.
    pub name: String,
    /// Description (free text).
    #[serde(default)]
    pub description: String,
    /// Search keywords.
    #[serde(default)]
    pub keywords: Vec<String>,
    /// `frozen` (exact shape) or `template` (features replayed with parameters,
    /// [`template::Template`]).
    pub nature: String,
    /// Category chosen in the library (free text, e.g. `Attaches`), lot L3.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    /// Part to add (closed mesh, `crate::mesh_to_json` form); for a template, its shape
    /// with the default values.
    #[schemars(with = "serde_json::Value")]
    pub add: serde_json::Value,
    /// Part to remove from the host body (closed mesh), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<serde_json::Value>")]
    pub remove: Option<serde_json::Value>,
    /// Anchors (at least one).
    pub anchors: Vec<Anchor>,
    /// Features replayed with the parameters of the insertion (`nature = template`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<template::Template>,
    /// `b3:` hash of the geometry and anchors ([`ElementDef::geometry_hash`]).
    pub hash: String,
}

impl ElementDef {
    /// Hash of what determines the inserted shape (parts and anchors), `b3:<hex>`.
    pub fn geometry_hash(&self) -> String {
        let mut canon = serde_json::json!({
            "add": self.add,
            "remove": self.remove,
            "anchors": self.anchors,
        });
        // Un gabarit ajoute sa définition ; une forme figée garde l'empreinte du lot L1.
        if let Some(t) = &self.template {
            canon["template"] = serde_json::to_value(t).unwrap_or_default();
        }
        // `serde_json::Map` est trié (pas de `preserve_order`) : sérialisation stable.
        gustave_storage::blob_hash(&serde_json::to_vec(&canon).unwrap_or_default())
    }

    /// Reads the definition stored in a feature or a package.
    pub fn from_json(v: &serde_json::Value) -> Result<Self, String> {
        let def: ElementDef =
            serde_json::from_value(v.clone()).map_err(|e| format!("unreadable element: {e}"))?;
        if def.format > FORMAT {
            return Err(format!(
                "element format {} is newer than this version of Poncelet ({FORMAT})",
                def.format
            ));
        }
        if def.anchors.is_empty() {
            return Err("the element has no anchor".into());
        }
        if def.nature == NATURE_TEMPLATE && def.template.is_none() {
            return Err("the template element has no features".into());
        }
        Ok(def)
    }

    /// The anchor called `name` (`None`: the first one).
    pub fn anchor(&self, name: Option<&str>) -> Result<&Anchor, Fault> {
        match name.map(str::trim).filter(|n| !n.is_empty()) {
            None => self.anchors.first().ok_or_else(|| anchor_fault("")),
            Some(n) => self.anchors.iter().find(|a| a.name == n).ok_or_else(|| {
                Fault::new(
                    crate::codes::ELEMENT_ANCHOR_UNKNOWN,
                    format!(
                        "element `{}` has no anchor `{n}` (anchors: {})",
                        self.name,
                        self.anchor_names().join(", ")
                    ),
                )
                .with("anchor", n)
                .with("anchors", self.anchor_names())
            }),
        }
    }

    /// `true` for a parametric template.
    pub fn is_template(&self) -> bool {
        self.template.is_some()
    }

    /// Names of the anchors, in order.
    pub fn anchor_names(&self) -> Vec<String> {
        self.anchors.iter().map(|a| a.name.clone()).collect()
    }
}

/// Reads the frozen definition of a `design.element` feature.
pub fn element_def(o: &Object) -> Result<ElementDef, Fault> {
    match o.props.get(FROZEN_KEY) {
        Some(Value::Json(j)) => ElementDef::from_json(j).map_err(Fault::generic),
        Some(other) => Err(format!("`frozen` must be JSON, got {}", other.type_name()).into()),
        None => Err(crate::ops::missing_value(
            FROZEN_KEY,
            "missing `frozen` (insert the element again with design.element)",
        )
        .fault()),
    }
}

/// Faces of the part to add are `<feature>/imported[i]`; those of the part to remove
/// follow them (`imported[n + i]`), so that every face of the result has a stable name.
fn named_mesh(v: &serde_json::Value, feature: &str, first: u32) -> Result<Mesh, Fault> {
    let mesh = crate::mesh_from_json(v, feature).map_err(Fault::generic)?;
    Ok(if first > 0 {
        renamed(mesh, feature, first)
    } else {
        mesh
    })
}

/// The faces of `mesh` renamed `<feature>/imported[first + i]` (shape of a template:
/// its faces carry the template's names).
fn renamed(mut mesh: Mesh, feature: &str, first: u32) -> Mesh {
    mesh.faces = (0..mesh.faces.len() as u32)
        .map(|i| {
            TopoId::new(
                feature,
                FaceRole::Imported {
                    index: first.saturating_add(i),
                },
            )
        })
        .collect();
    mesh
}

/// Where the anchor is posed: the plane or face frame (moved by `plane_offset`) and the
/// default position in it (centre of a face, origin of a plane).
pub(crate) fn placement_frame(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
    depth: usize,
) -> Result<(Frame, [f64; 2]), Fault> {
    let offset = crate::feature::plane_offset(ctx, o)?;
    if o.props.contains_key("face") {
        let support = support_of(o)
            .ok_or("an element posed on a face needs the body holding it (`support`)")?;
        let sels = selections_at(o, "face")?;
        let sel = match sels.as_slice() {
            [one] => one,
            _ => return Err("`face` must name exactly one face".into()),
        };
        let shape = engine.shape_of(ctx, support, depth)?;
        let faces = resolve_faces(&shape, std::slice::from_ref(sel))
            .map_err(|e| e.fault(&o.name, Some("face")))?;
        let ids = faces.into_iter().next().unwrap_or_default();
        let (c, n) = planar_faces(&shape, &ids)?;
        let stored = sel.dir.map(|a| Vec3::new(a[0], a[1], a[2]));
        let f = Frame::following(c, n, stored)
            .ok_or_else(|| Fault::from(format!("face `{}` has no normal", sel.id)))?;
        let d = c - f.origin;
        return Ok((f.offset(offset), [d.dot(f.x), d.dot(f.y)]));
    }
    let (f, _) = crate::placement::feature_frame(engine, ctx, o, offset, depth)?;
    Ok((f, [0.0, 0.0]))
}

/// Element → world transform of a feature: anchor-local, then rotated by `angle` about
/// the normal and moved to `(x, y)` of the placement frame.
pub(crate) fn placement_transform(
    frame: &Frame,
    at: [f64; 2],
    angle: f64,
    local: &Transform3,
) -> Transform3 {
    let (s, c) = angle.sin_cos();
    let x = frame.x * c + frame.y * s;
    let y = frame.normal.cross(x);
    let origin = frame.origin + frame.x * at[0] + frame.y * at[1];
    let place = Transform3::from_frame(origin, x, y).unwrap_or(Transform3::IDENTITY);
    local.then(&place)
}

pub(crate) fn hash_transform(h: &mut StableHasher, t: &Transform3) {
    for row in &t.m {
        for v in row {
            h.f64(*v);
        }
    }
}

impl Engine {
    /// Evaluates a `design.element` feature.
    pub(crate) fn evaluate_element(
        &self,
        ctx: &EvalContext<'_>,
        o: &Object,
        depth: usize,
    ) -> Result<Evaluated, Fault> {
        let operation = operation_of(o)?;
        let def = element_def(o)?;
        let anchor_name = text_prop(o, "anchor")?;
        let anchor = def.anchor(anchor_name.as_deref())?;
        let flip = bool_prop(o, "flip")?;
        let (frame, centre) = placement_frame(self, ctx, o, depth)?;
        let at = [
            quantity_prop(ctx, o, "x", Dimension::LENGTH, "10 mm", true)?.unwrap_or(centre[0]),
            quantity_prop(ctx, o, "y", Dimension::LENGTH, "10 mm", true)?.unwrap_or(centre[1]),
        ];
        let angle =
            quantity_prop(ctx, o, "angle", Dimension::ANGLE, "90 deg", true)?.unwrap_or(0.0);
        // Gabarit (lot L3) : valeurs des paramètres lues dans la pièce hôte ; le repère
        // est recalculé sur la forme produite, la transformation vient donc après.
        let values = match &def.template {
            Some(t) => Some(template::values_of(ctx, o, t)?),
            None => None,
        };
        let transform = placement_transform(&frame, at, angle, &anchor.to_local(flip)?);
        let target = target_input(ctx, o, operation)?;
        let merged = merge_inputs(ctx, o)?;
        let material = material_of(ctx, o, target.as_ref())?;
        let removal = match (&def.remove, &target) {
            (None, _) => "none",
            (Some(_), Some(_)) if operation == Operation::Join => "applied",
            (Some(_), _) => "ignored",
        };
        let mut h = StableHasher::new();
        h.str(&o.kind)
            .str(&o.id.to_string())
            .str(&o.name)
            .str(&def.hash)
            .str(&anchor.name);
        match &values {
            None => hash_transform(&mut h, &transform),
            Some(v) => {
                let place = placement_transform(&frame, at, angle, &Transform3::IDENTITY);
                hash_transform(&mut h, &place);
                h.u64(u64::from(flip)).u64(template::values_key(&def, v));
            }
        }
        h.str(operation.as_str())
            .str(removal)
            .f64(self.kernel.approximation_tolerance())
            .u64(target.as_ref().map_or(0, |t| t.key));
        crate::auto_op::hash_merged(&mut h, &merged);
        let key = h.finish();
        let body = target
            .as_ref()
            .map_or_else(|| o.name.clone(), |t| t.body.clone());
        let mut extra = vec![
            ("element".to_string(), Value::Text(def.name.clone())),
            ("element_id".to_string(), Value::Text(def.id.clone())),
            ("anchor".to_string(), Value::Text(anchor.name.clone())),
            ("removal".to_string(), Value::Text(removal.into())),
            ("frame".to_string(), Value::Json(frame.to_json())),
        ];
        if let Some(v) = &values {
            let map: serde_json::Map<String, serde_json::Value> = v
                .iter()
                .map(|(n, l)| (n.clone(), serde_json::Value::String(l.clone())))
                .collect();
            extra.push(("parameters".to_string(), Value::Json(map.into())));
        }
        if let Some(shape) = self.cache.get(o.id, key) {
            return Ok(Evaluated {
                shape,
                key,
                body,
                operation,
                material,
                cached: true,
                extra,
            });
        }
        let (add_mesh, remove_mesh, transform) = match &values {
            None => (
                named_mesh(&def.add, &o.name, 0)?,
                def.remove.as_ref().map(|r| (r.clone(), None)),
                transform,
            ),
            Some(v) => {
                let g = template::generate(&def, v)?;
                let a = g
                    .anchors
                    .iter()
                    .find(|a| a.name == anchor.name)
                    .ok_or_else(|| anchor_fault(&anchor.name))?;
                let t = placement_transform(&frame, at, angle, &a.to_local(flip)?);
                (
                    renamed(g.add.clone(), &o.name, 0),
                    g.remove.clone().map(|m| (serde_json::Value::Null, Some(m))),
                    t,
                )
            }
        };
        let solid = |mut mesh: Mesh| -> Result<(MeshSolid, Vec<TopoId>), Fault> {
            mesh.transform(&transform);
            let faces = mesh.faces.clone();
            Ok((MeshSolid::from_mesh(mesh).map_err(kernel_error)?, faces))
        };
        let (add, add_faces) = solid(add_mesh)?;
        let mut history = TopoHistory {
            generated: add_faces.clone(),
            ..TopoHistory::default()
        };
        let built = match (operation.boolean(), &target) {
            (Some(kind), Some(t)) => {
                let base = self.target_shape(ctx, t, depth)?;
                let mut current = base.solid.clone();
                if removal == "applied"
                    && let Some((json, mesh)) = remove_mesh
                {
                    let first = add_faces.len() as u32;
                    let mesh = match mesh {
                        Some(m) => renamed(m, &o.name, first),
                        None => named_mesh(&json, &o.name, first)?,
                    };
                    let (cutter, cut_faces) = solid(mesh)?;
                    history.generated.extend(cut_faces);
                    let op = self
                        .kernel
                        .boolean(
                            &current,
                            &cutter,
                            kernel_api::BooleanKind::Difference,
                            &o.name,
                        )
                        .map_err(|e| {
                            boolean_fault(e, Operation::Cut, &t.body, Some((&current, &cutter)))
                        })?;
                    history.extend(op.history);
                    current = op.shape;
                }
                let r = self
                    .kernel
                    .boolean(&current, &add, kind, &o.name)
                    .map_err(|e| boolean_fault(e, operation, &t.body, Some((&current, &add))))?;
                history.extend(r.history);
                let shape =
                    self.merge_bodies(ctx, r.shape, &mut history, &merged, &o.name, depth)?;
                let built = Arc::new(BuiltShape::new(&self.kernel, shape, history)?);
                if operation == Operation::Cut {
                    check_material_removed(&base.unit_mass, &built.unit_mass, &o.name, &target)?;
                }
                built
            }
            _ => Arc::new(BuiltShape::new(&self.kernel, add, history)?),
        };
        self.cache.insert(o.id, key, built.clone());
        Ok(Evaluated {
            shape: built,
            key,
            body,
            operation,
            material,
            cached: false,
            extra,
        })
    }
}

/// Evaluator of `design.element` features.
#[derive(Debug, Clone)]
pub struct ElementFeature {
    engine: Engine,
}

impl ElementFeature {
    /// Feature using the given shape cache.
    pub fn new(cache: crate::ShapeCache) -> Self {
        Self {
            engine: Engine::with_cache(cache),
        }
    }
}

impl Default for ElementFeature {
    /// Feature using [`crate::ShapeCache::global`].
    fn default() -> Self {
        Self::new(crate::ShapeCache::global().clone())
    }
}

impl gustave_document::Feature for ElementFeature {
    fn kind(&self) -> &'static str {
        ELEMENT_KIND
    }

    fn evaluate(
        &self,
        ctx: &EvalContext<'_>,
        object: &Object,
    ) -> Result<gustave_document::Outputs, Fault> {
        self.engine.outputs(ctx, object)
    }

    fn passes_failed_input(
        &self,
        doc: &gustave_document::Document,
        object: &Object,
        input: gustave_document::ObjectId,
    ) -> bool {
        crate::feature::passes_failed_body(doc, object, input)
    }
}
