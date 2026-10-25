//! Dress-up features: `design.fillet` and `design.chamfer`.
//!
//! Conception (français) : un congé ou un chanfrein produit la version suivante d'un
//! corps (comme `join`/`cut`) à partir d'arêtes de la version précédente (`target`).
//! Les arêtes sont mémorisées par **sélections** persistantes (propriété `edges`, JSON) :
//! - `{"select": "edge", "id": "Extrude1/end & Extrude1/side[0:1]", …}` : une arête,
//!   nommée par ses deux faces, avec sa signature géométrique (milieu, direction,
//!   longueur) au moment de la sélection ;
//! - `{"select": "face", "id": "Extrude1/end", …}` : **toutes les arêtes d'une face**,
//!   requête plus robuste (une arête ajoutée au contour est prise automatiquement).
//!
//! À chaque recalcul, chaque sélection est résolue sur la forme courante de la cible
//! en quatre étapes (`kernel_api::Resolver` : nom exact → même lignée → géométrie →
//! réparation). Une référence perdue met la fonction en erreur avec le code
//! [`codes::NEEDS_REPAIR`] (paramètres : références perdues et candidats ; ADR-0021) ;
//! c'est l'**état « à réparer »** du document 04, que `design.repair.list` détaille et
//! que `design.repair` corrige.

use crate::cache::{BuiltShape, StableHasher};
use crate::codes;
use crate::feature::{
    Engine, Evaluated, Operation, material_of, quantity_prop, target_input, text_prop,
};
use gustave_document::{EvalContext, Fault, Feature, Object, Outputs, Value};
use gustave_units::Dimension;
use kernel_api::gustave_math::{Point3, Vec3};
use kernel_api::{
    ChamferParams, EdgeDescriptor, EdgeId, EdgeReference, EntityId, FaceDescriptor, FaceReference,
    FilletParams, Kernel, NeedsRepair, Resolver, TopoId, VertexDescriptor,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Kind of fillet features.
pub const FILLET_KIND: &str = "design.fillet";
/// Kind of chamfer features.
pub const CHAMFER_KIND: &str = "design.chamfer";

/// Returns `true` for fillet and chamfer features.
pub fn is_dressup_kind(kind: &str) -> bool {
    kind == FILLET_KIND || kind == CHAMFER_KIND
}

/// `fillet` / `chamfer` for dress-up kinds (the `operation` output).
pub(crate) fn operation_label(kind: &str) -> Option<&'static str> {
    match kind {
        FILLET_KIND => Some("fillet"),
        CHAMFER_KIND => Some("chamfer"),
        _ => None,
    }
}

/// What a selection designates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SelectKind {
    /// One edge (`id` = `A & B`, optionally `#k` for one piece).
    Edge,
    /// Every edge bounding a face (`id` = face name); for features referencing faces
    /// (sketch placement, shell, hole…), the face itself.
    Face,
    /// A vertex (`id` = its faces joined by `&`), for construction points.
    Vertex,
    /// Construction geometry or a geometric output of a part inserted in an assembly
    /// (`id` = `Axis1`, `Plane2`, `Hole1.frame`, `Hole1.hole_axes[0]`,
    /// `Thread1.thread_axis`), referenced by a mate.
    Datum,
}

/// A persistent edge selection stored in the `edges` property of a fillet / chamfer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EdgeSelection {
    /// `edge` or `face` (every edge of the face).
    pub select: SelectKind,
    /// Persistent name: `Extrude1/end & Extrude1/side[0:1]` (edge) or `Extrude1/end`
    /// (face).
    pub id: String,
    /// Edge midpoint or face centroid when selected (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 3]>,
    /// Edge direction or face normal when selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<[f64; 3]>,
    /// Edge length (mm) or face area (mm²) when selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
}

fn arr(p: Point3) -> [f64; 3] {
    [p.x, p.y, p.z]
}

fn varr(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

impl EdgeSelection {
    /// Selection of a current edge, with its signature.
    pub fn edge(d: &EdgeDescriptor) -> Self {
        Self {
            select: SelectKind::Edge,
            id: d.id.to_string(),
            at: Some(arr(d.midpoint)),
            dir: d.direction().map(varr),
            size: Some(d.length),
        }
    }

    /// Selection of every edge of a current face, with the face's signature.
    pub fn face(d: &FaceDescriptor) -> Self {
        Self {
            select: SelectKind::Face,
            id: d.id.to_string(),
            at: Some(arr(d.centroid)),
            dir: Some(varr(d.normal)),
            size: Some(d.area),
        }
    }

    /// Selection by name only (no geometric fallback).
    pub fn by_name(select: SelectKind, id: impl Into<String>) -> Self {
        Self {
            select,
            id: id.into(),
            at: None,
            dir: None,
            size: None,
        }
    }

    fn point(&self) -> Option<Point3> {
        self.at.map(|a| Point3::new(a[0], a[1], a[2]))
    }

    fn vector(&self) -> Option<Vec3> {
        self.dir.map(|a| Vec3::new(a[0], a[1], a[2]))
    }
}

/// How one selection was resolved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SelectionStatus {
    /// Property holding the reference (`edges`, `faces`, `face`, `up_to_face`, `edge`);
    /// empty for `edges`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// Index of the selection in `edges`.
    pub index: usize,
    /// Stored name.
    pub id: String,
    /// `exact`, `lineage` or `geometric`.
    pub step: String,
    /// Current edges.
    pub edges: Vec<String>,
}

/// A replacement proposed for a lost reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RepairChoice {
    /// `edge` or `face`.
    pub kind: String,
    /// Current name (pass it to `design.repair`).
    pub id: String,
    /// Distance from the stored position (mm).
    pub distance_mm: Option<f64>,
    /// Angle from the stored direction / normal (degrees).
    pub angle_deg: Option<f64>,
    /// Shares part of the lost reference's lineage (e.g. one of its faces).
    pub related: bool,
}

/// A selection that cannot be resolved automatically ("needs repair").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LostReference {
    /// Property holding the reference (`edges`, `faces`, `face`, `up_to_face`, `edge`);
    /// empty for `edges`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// Index of the selection in `edges`.
    pub index: usize,
    /// Stored name.
    pub id: String,
    /// `edge` or `face`.
    pub select: SelectKind,
    /// Why it was lost.
    pub reason: String,
    /// Ranked replacement candidates.
    pub candidates: Vec<RepairChoice>,
}

impl LostReference {
    pub(crate) fn from_repair(index: usize, sel: &EdgeSelection, e: &NeedsRepair) -> Self {
        Self {
            key: String::new(),
            index,
            id: sel.id.clone(),
            select: sel.select,
            reason: e.reason.clone(),
            candidates: e
                .candidates
                .iter()
                .map(|c| RepairChoice {
                    kind: c.entity.kind().to_string(),
                    id: c.entity.to_string(),
                    distance_mm: c.distance,
                    angle_deg: c.angle.map(f64::to_degrees),
                    related: c.related,
                })
                .collect(),
        }
    }
}

/// Why selections could not be resolved.
#[derive(Debug, Clone, PartialEq)]
pub enum SelectionError {
    /// Malformed property or name.
    Invalid(String),
    /// Some references are lost: the feature needs repair.
    Lost(Vec<LostReference>),
}

impl SelectionError {
    /// The error as a [`Fault`]: lost references give [`codes::NEEDS_REPAIR`] with the
    /// references and their candidates as parameters (`key`: property holding them, absent
    /// for `edges`); a malformed selection gives a generic fault.
    pub fn fault(&self, feature: &str, key: Option<&str>) -> Fault {
        match self {
            SelectionError::Invalid(m) => Fault::generic(m.clone()),
            SelectionError::Lost(lost) => {
                let parts: Vec<String> = lost
                    .iter()
                    .map(|l| {
                        let cands: Vec<String> = l
                            .candidates
                            .iter()
                            .take(3)
                            .map(|c| match c.distance_mm {
                                Some(d) => format!("`{}` ({d:.2} mm away)", c.id),
                                None => format!("`{}`", c.id),
                            })
                            .collect();
                        format!(
                            "{} #{} `{}` {}{}",
                            match l.select {
                                SelectKind::Edge => "edge",
                                SelectKind::Face => "face",
                                SelectKind::Vertex => "vertex",
                                SelectKind::Datum => "datum",
                            },
                            l.index,
                            l.id,
                            l.reason,
                            if cands.is_empty() {
                                String::new()
                            } else {
                                format!(" — candidates: {}", cands.join(", "))
                            }
                        )
                    })
                    .collect();
                let (index, sel_key) = lost.first().map_or((0, "edge"), |l| {
                    (
                        l.index,
                        match l.select {
                            SelectKind::Edge => "edge",
                            SelectKind::Face => "face",
                            SelectKind::Vertex => "vertex",
                            SelectKind::Datum => "datum",
                        },
                    )
                });
                let key_hint = key
                    .map(|k| format!("\"key\": \"{k}\", "))
                    .unwrap_or_default();
                let mut f = Fault::new(
                    codes::NEEDS_REPAIR,
                    format!(
                        "needs repair: {}; reconnect with design.repair {{\"feature\": \
                         \"{feature}\", {key_hint}\"reference\": {index}, \"{select}\": \"…\"}} \
                         (see design.repair.list)",
                        parts.join("; "),
                        select = sel_key,
                    ),
                )
                .with("feature", feature)
                .with("index", index)
                .with("select", sel_key)
                .with("references", serde_json::to_value(lost).unwrap_or_default());
                if let Some(first) = lost.first() {
                    f = f.with("id", first.id.as_str()).with(
                        "candidates",
                        first
                            .candidates
                            .iter()
                            .map(|c| c.id.clone())
                            .collect::<Vec<_>>(),
                    );
                }
                if let Some(k) = key {
                    f = f.with("key", k);
                }
                f
            }
        }
    }
}

/// Distance (mm) and angle (rad) below which a repair candidate lies exactly where the
/// lost reference was.
const EXACT_CANDIDATE: (f64, f64) = (1e-6, 1e-6);

/// Replacement taken without asking the user (review R-005): the only candidate of the
/// same kind lying exactly where the lost reference was (same position, same direction).
/// A rename, a re-created sketch entity… leave such a twin behind; asking the user to
/// pick it is pointless.
pub(crate) fn exact_candidate(e: &NeedsRepair) -> Option<&EntityId> {
    let exact = |c: &&kernel_api::RepairCandidate| {
        c.entity.kind() == e.kind
            && c.distance.is_some_and(|d| d <= EXACT_CANDIDATE.0)
            && c.angle.is_none_or(|a| a <= EXACT_CANDIDATE.1)
    };
    let mut it = e.candidates.iter().filter(exact);
    let first = it.next()?;
    it.next().is_none().then_some(&first.entity)
}

/// Edges and vertices of a built shape.
pub fn shape_edges(shape: &BuiltShape) -> (Vec<EdgeDescriptor>, Vec<VertexDescriptor>) {
    let t = shape.solid.topology();
    (t.edge_descriptors(), t.vertex_descriptors())
}

/// Resolves selections against a shape: the current edges (deduplicated, in order) and
/// the status of every selection.
pub fn resolve_selections(
    shape: &BuiltShape,
    selections: &[EdgeSelection],
) -> Result<(Vec<EdgeId>, Vec<SelectionStatus>), SelectionError> {
    let (edges, vertices) = shape_edges(shape);
    let resolver = Resolver::new(&shape.faces, &edges, &vertices).with_histories(&[&shape.history]);
    let mut out: Vec<EdgeId> = Vec::new();
    let mut statuses = Vec::new();
    let mut lost = Vec::new();
    for (i, sel) in selections.iter().enumerate() {
        let r = match sel.select {
            SelectKind::Vertex | SelectKind::Datum => {
                return Err(SelectionError::Invalid(format!(
                    "reference #{i} `{}` is a vertex or a datum, not an edge or a face",
                    sel.id
                )));
            }
            SelectKind::Edge => {
                let id: EdgeId = sel.id.parse().map_err(|e: kernel_api::ParseIdError| {
                    SelectionError::Invalid(e.to_string())
                })?;
                resolver.resolve_edge(&EdgeReference {
                    id,
                    midpoint: sel.point(),
                    direction: sel.vector(),
                    length: sel.size,
                })
            }
            SelectKind::Face => {
                let id: TopoId = sel.id.parse().map_err(|e: kernel_api::ParseIdError| {
                    SelectionError::Invalid(e.to_string())
                })?;
                resolver.edges_of_face(&FaceReference {
                    id,
                    normal: sel.vector(),
                    centroid: sel.point(),
                    area: sel.size,
                })
            }
        };
        match r {
            Ok(r) => {
                statuses.push(SelectionStatus {
                    key: String::new(),
                    index: i,
                    id: sel.id.clone(),
                    step: r.step.as_str().into(),
                    edges: r.ids.iter().map(ToString::to_string).collect(),
                });
                for e in r.ids {
                    if !out.contains(&e) {
                        out.push(e);
                    }
                }
            }
            Err(e) => {
                let twin = match (sel.select, exact_candidate(&e)) {
                    (SelectKind::Edge, Some(EntityId::Edge(id))) => Some(vec![id.clone()]),
                    (SelectKind::Face, Some(EntityId::Face(id))) => resolver
                        .edges_of_face(&FaceReference {
                            id: id.clone(),
                            normal: None,
                            centroid: None,
                            area: None,
                        })
                        .ok()
                        .map(|r| r.ids),
                    _ => None,
                };
                match twin {
                    Some(ids) => {
                        statuses.push(SelectionStatus {
                            key: String::new(),
                            index: i,
                            id: sel.id.clone(),
                            step: "geometric".into(),
                            edges: ids.iter().map(ToString::to_string).collect(),
                        });
                        for e in ids {
                            if !out.contains(&e) {
                                out.push(e);
                            }
                        }
                    }
                    None => lost.push(LostReference::from_repair(i, sel, &e)),
                }
            }
        }
    }
    if !lost.is_empty() {
        return Err(SelectionError::Lost(lost));
    }
    if out.is_empty() {
        return Err(SelectionError::Invalid(
            "the selection designates no edge".into(),
        ));
    }
    Ok((out, statuses))
}

/// Largest angle between two edges meeting at a vertex for them to continue each other
/// in a tangent chain (degrees). The tangents of faceted curves are extrapolated from
/// their first two chords (exact for a regularly faceted arc), so the margin only
/// absorbs irregular facets; real corners are far sharper.
pub const TANGENT_CHAIN_ANGLE_DEG: f64 = 6.0;

/// Unit tangent of an edge at one of its ends, pointing into the edge (`at_start`: its
/// first point). Faceted curves: extrapolated from the first two chords.
fn end_tangent(d: &EdgeDescriptor, at_start: bool) -> Option<Vec3> {
    let n = d.points.len();
    if n < 2 {
        return None;
    }
    let p = |i: usize| {
        if at_start {
            d.points[i]
        } else {
            d.points[n - 1 - i]
        }
    };
    let c1 = (p(1) - p(0)).normalized()?;
    if n < 3 {
        return Some(c1);
    }
    match (p(2) - p(1)).normalized() {
        // Corde suivante tournée de θ : la tangente est à θ/2 en arrière de la première.
        Some(c2) => (c1 * 1.5 - c2 * 0.5).normalized().or(Some(c1)),
        None => Some(c1),
    }
}

/// Extends `seeds` with every edge of `all` reached through tangent continuity at the
/// vertices (G1 within [`TANGENT_CHAIN_ANGLE_DEG`]): seeds first, in order, then the
/// added edges in breadth-first order, neighbours by name — deterministic (revue doc 19,
/// lot H3, R-1603). Edges between tangent faces (no crease) are never added.
///
/// Conception (français) : c'est la « propagation tangente » des modeleurs : une arête
/// choisie au bord d'un coin arrondi entraîne l'arc du congé puis l'arête droite
/// suivante, et le chanfrein (ou le congé) fait le tour sans marche. Les arêtes lisses
/// (`convex == None`, comme la couture entre un congé et une face plane) ne sont pas
/// des arêtes vives : on ne les suit pas.
pub fn tangent_chains(all: &[EdgeDescriptor], seeds: &[EdgeId]) -> Vec<EdgeId> {
    let cos_max = TANGENT_CHAIN_ANGLE_DEG.to_radians().cos();
    let mut out: Vec<EdgeId> = seeds.to_vec();
    let mut queue: std::collections::VecDeque<EdgeId> = seeds.iter().cloned().collect();
    while let Some(id) = queue.pop_front() {
        let Some(e) = all.iter().find(|d| d.id == id) else {
            continue;
        };
        if e.closed {
            continue;
        }
        for (v, at_start) in [(&e.start, true), (&e.end, false)] {
            let (Some(v), Some(te)) = (v.as_ref(), end_tangent(e, at_start)) else {
                continue;
            };
            let mut next: Vec<&EdgeDescriptor> = all
                .iter()
                .filter(|d| !d.closed && d.convex.is_some() && !out.contains(&d.id))
                .filter(|d| {
                    [(&d.start, true), (&d.end, false)].iter().any(|(w, s)| {
                        w.as_ref() == Some(v)
                            && end_tangent(d, *s).is_some_and(|td| te.dot(td) <= -cos_max)
                    })
                })
                .collect();
            next.sort_by_key(|d| d.id.to_string());
            for d in next {
                if !out.contains(&d.id) {
                    out.push(d.id.clone());
                    queue.push_back(d.id.clone());
                }
            }
        }
    }
    out
}

/// Reads the `tangent` property of a fillet or chamfer: propagate the selection to the
/// tangent edges (default `true`, R-1603).
pub fn tangent_of(o: &Object) -> Result<bool, String> {
    match o.props.get("tangent") {
        None => Ok(true),
        Some(Value::Bool(b)) => Ok(*b),
        Some(other) => Err(format!(
            "`tangent` must be true or false, got {}",
            other.type_name()
        )),
    }
}

/// Reads the `edges` property.
pub fn selections_of(o: &Object) -> Result<Vec<EdgeSelection>, String> {
    match o.props.get("edges") {
        Some(Value::Json(j)) => serde_json::from_value(j.clone())
            .map_err(|e| format!("`edges` is not a list of edge selections: {e}")),
        Some(other) => Err(format!(
            "`edges` must be a JSON list of selections, got {}",
            other.type_name()
        )),
        None => Err("missing `edges` (the edges to blend)".into()),
    }
}

/// Kind-specific sizes.
enum Sizes {
    Fillet {
        radius: f64,
        tolerance: Option<f64>,
    },
    Chamfer {
        distance: f64,
        angle: Option<f64>,
        reference: Option<TopoId>,
    },
}

/// [`codes::ZERO_VALUE`] error of property `key`.
pub(crate) fn zero_value(key: &str) -> Fault {
    Fault::new(codes::ZERO_VALUE, format!("`{key}` must not be zero")).with("key", key)
}

/// [`codes::NOT_POSITIVE`] error of property `key`.
pub(crate) fn not_positive(key: &str) -> Fault {
    Fault::new(codes::NOT_POSITIVE, format!("`{key}` must be positive")).with("key", key)
}

fn sizes(ctx: &EvalContext<'_>, o: &Object) -> Result<Sizes, Fault> {
    if o.kind == FILLET_KIND {
        let radius = quantity_prop(ctx, o, "radius", Dimension::LENGTH, "2 mm", true)?
            .ok_or("missing `radius` (e.g. `2 mm`)")?;
        if radius <= 0.0 {
            return Err(not_positive("radius"));
        }
        let tolerance = quantity_prop(ctx, o, "tolerance", Dimension::LENGTH, "0.01 mm", true)?;
        if tolerance.is_some_and(|t| t <= 0.0) {
            return Err(not_positive("tolerance"));
        }
        Ok(Sizes::Fillet { radius, tolerance })
    } else {
        let distance = quantity_prop(ctx, o, "distance", Dimension::LENGTH, "1 mm", true)?
            .ok_or("missing `distance` (e.g. `1 mm`)")?;
        if distance <= 0.0 {
            return Err(not_positive("distance"));
        }
        let angle = quantity_prop(ctx, o, "angle", Dimension::ANGLE, "30 deg", false)?;
        let reference = text_prop(o, "reference_face")?
            .map(|t| crate::parse_topo_id(&t))
            .transpose()?;
        Ok(Sizes::Chamfer {
            distance,
            angle,
            reference,
        })
    }
}

impl Engine {
    /// Evaluates a `design.fillet` / `design.chamfer` object.
    pub(crate) fn evaluate_dressup(
        &self,
        ctx: &EvalContext<'_>,
        o: &Object,
        depth: usize,
    ) -> Result<Evaluated, Fault> {
        let what = operation_label(&o.kind).unwrap_or("blend");
        if !matches!(o.props.get("target"), Some(Value::Ref(_))) {
            return Err(format!(
                "a {what} needs a `target` body (the feature whose edges it rounds)"
            )
            .into());
        }
        let target =
            target_input(ctx, o, Operation::Join)?.ok_or("the target body feature is missing")?;
        let material = material_of(ctx, o, Some(&target))?;
        let selections = selections_of(o)?;
        let sizes = sizes(ctx, o)?;
        let base = self.target_shape(ctx, &target, depth)?;
        let (mut edges, statuses) =
            resolve_selections(&base, &selections).map_err(|e| e.fault(&o.name, None))?;
        if tangent_of(o)? {
            edges = tangent_chains(&shape_edges(&base).0, &edges);
        }
        let mut h = StableHasher::new();
        h.str(&o.kind)
            .str(&o.id.to_string())
            .str(&o.name)
            .u64(target.key)
            .f64(self.kernel.approximation_tolerance());
        for e in &edges {
            h.str(&e.to_string());
        }
        match &sizes {
            Sizes::Fillet { radius, tolerance } => {
                h.str("fillet").f64(*radius).f64(tolerance.unwrap_or(-1.0));
            }
            Sizes::Chamfer {
                distance,
                angle,
                reference,
            } => {
                h.str("chamfer")
                    .f64(*distance)
                    .f64(angle.unwrap_or(-1.0))
                    .str(
                        &reference
                            .as_ref()
                            .map(ToString::to_string)
                            .unwrap_or_default(),
                    );
            }
        }
        let key = h.finish();
        let extra = vec![
            (
                "edges".to_string(),
                Value::List(edges.iter().map(|e| Value::Text(e.to_string())).collect()),
            ),
            (
                "references".to_string(),
                Value::Json(serde_json::to_value(&statuses).unwrap_or_default()),
            ),
        ];
        if let Some(shape) = self.cache.get(o.id, key) {
            return Ok(Evaluated {
                shape,
                key,
                body: target.body.clone(),
                operation: Operation::Join,
                material,
                cached: true,
                extra,
            });
        }
        let op = match sizes {
            Sizes::Fillet { radius, tolerance } => self.kernel.fillet_edges(
                &base.solid,
                &FilletParams {
                    chordal_tolerance: tolerance,
                    ..FilletParams::new(o.name.clone(), edges, radius)
                },
            ),
            Sizes::Chamfer {
                distance,
                angle,
                reference,
            } => self.kernel.chamfer_edges(
                &base.solid,
                &ChamferParams {
                    angle,
                    reference_face: reference,
                    ..ChamferParams::equal(o.name.clone(), edges, distance)
                },
            ),
        }
        .map_err(|e| crate::feature::feature_kernel_fault(e, what, &target.body))?;
        let built = Arc::new(BuiltShape::new(&self.kernel, op.shape, op.history)?);
        self.cache.insert(o.id, key, built.clone());
        Ok(Evaluated {
            shape: built,
            key,
            body: target.body,
            operation: Operation::Join,
            material,
            cached: false,
            extra,
        })
    }

    /// The shape of a target feature (rebuilt on a cache miss).
    pub(crate) fn target_shape(
        &self,
        ctx: &EvalContext<'_>,
        t: &crate::feature::TargetInput,
        depth: usize,
    ) -> Result<Arc<BuiltShape>, Fault> {
        if let Some(s) = self.cache.get(t.id, t.key) {
            return Ok(s);
        }
        let tobj = ctx
            .doc()
            .get(t.id)
            .ok_or("the target body feature no longer exists")?;
        // Erreur de la cible : générique pour cette fonction (la cause est en paramètre).
        Ok(self
            .evaluate(ctx, tobj, depth + 1)
            .map_err(|e| {
                Fault::generic(format!("rebuilding target `{}`: {e}", t.name))
                    .with("cause", e.code.as_str())
            })?
            .shape)
    }
}

/// Evaluator of `design.fillet` objects.
#[derive(Debug, Clone)]
pub struct FilletFeature {
    engine: Engine,
}

/// Evaluator of `design.chamfer` objects.
#[derive(Debug, Clone)]
pub struct ChamferFeature {
    engine: Engine,
}

impl FilletFeature {
    /// Feature using the given shape cache.
    pub fn new(cache: crate::ShapeCache) -> Self {
        Self {
            engine: Engine::with_cache(cache),
        }
    }
}

impl ChamferFeature {
    /// Feature using the given shape cache.
    pub fn new(cache: crate::ShapeCache) -> Self {
        Self {
            engine: Engine::with_cache(cache),
        }
    }
}

impl Default for FilletFeature {
    /// Feature using [`crate::ShapeCache::global`].
    fn default() -> Self {
        Self::new(crate::ShapeCache::global().clone())
    }
}

impl Default for ChamferFeature {
    /// Feature using [`crate::ShapeCache::global`].
    fn default() -> Self {
        Self::new(crate::ShapeCache::global().clone())
    }
}

impl Feature for FilletFeature {
    fn kind(&self) -> &'static str {
        FILLET_KIND
    }

    fn evaluate(&self, ctx: &EvalContext<'_>, object: &Object) -> Result<Outputs, Fault> {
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

impl Feature for ChamferFeature {
    fn kind(&self) -> &'static str {
        CHAMFER_KIND
    }

    fn evaluate(&self, ctx: &EvalContext<'_>, object: &Object) -> Result<Outputs, Fault> {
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

/// Lost references of a dress-up feature against its target's current shape
/// (empty when everything resolves).
pub fn lost_references(
    target: &BuiltShape,
    selections: &[EdgeSelection],
) -> Result<Vec<LostReference>, String> {
    match resolve_selections(target, selections) {
        Ok(_) => Ok(Vec::new()),
        Err(SelectionError::Lost(l)) => Ok(l),
        Err(SelectionError::Invalid(m)) => Err(m),
    }
}

/// `true` when a feature error is the "needs repair" state ([`codes::NEEDS_REPAIR`]).
pub fn is_needs_repair(fault: &Fault) -> bool {
    fault.is(codes::NEEDS_REPAIR)
}
