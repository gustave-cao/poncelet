//! Interference detection between occurrences.
//!
//! Conception (français) : d'abord un test léger par boîtes englobantes (dans le repère
//! du monde, réduites de la tolérance de contact), puis, pour chaque paire de corps
//! dont les boîtes se recouvrent, l'intersection booléenne exacte du noyau
//! polyédrique. Le volume et l'aire de l'intersection donnent une **épaisseur
//! moyenne** (`2·V / A`) : sous la tolérance (0,01 mm par défaut), c'est un contact
//! (deux faces posées l'une sur l'autre par une liaison plan sur plan), pas une
//! interférence. Une paire reliée par une liaison qui apparie deux filetages
//! compatibles est marquée `threaded` : le recouvrement des filets cosmétiques (vis
//! au diamètre nominal dans un avant-trou) est attendu.

use super::component::MATE_KIND;
use super::component::{OCCURRENCE_KIND, component_of, occurrence_pose, world_bbox};
use gustave_document::{Document, ObjectId, ObjectState, Value};
use kernel_api::gustave_math::BBox3;
use kernel_api::{BooleanKind, Kernel, Mesh};
use kernel_mesh::{MeshKernel, MeshSolid};
use schemars::JsonSchema;
use serde::Serialize;

/// Default contact tolerance (mm).
pub const CONTACT_TOLERANCE: f64 = 0.01;

/// Options of [`interferences`].
#[derive(Debug, Clone, Default)]
pub struct InterferenceOptions {
    /// Only these occurrences (names; empty = all).
    pub only: Vec<String>,
    /// Contact tolerance (mm; default [`CONTACT_TOLERANCE`]).
    pub tolerance: Option<f64>,
    /// Skip hidden occurrences.
    pub visible_only: bool,
    /// Keep the intersection meshes (for display).
    pub with_meshes: bool,
}

/// One interfering pair of bodies.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Interference {
    /// First occurrence.
    pub a: String,
    /// Body of the first occurrence.
    pub body_a: String,
    /// Second occurrence.
    pub b: String,
    /// Body of the second occurrence.
    pub body_b: String,
    /// Volume of the intersection (mm³).
    pub volume_mm3: f64,
    /// Mean thickness of the intersection (`2·V / A`, mm).
    pub depth_mm: f64,
    /// Bounding box of the intersection: min corner (mm).
    pub min: [f64; 3],
    /// Bounding box of the intersection: max corner (mm).
    pub max: [f64; 3],
    /// The pair is linked by a mate between compatible threads (overlap expected).
    pub threaded: bool,
    /// The boolean failed: the pair may interfere (boxes overlap).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uncertain: Option<String>,
    /// Intersection mesh (world), when requested.
    #[serde(skip)]
    #[schemars(skip)]
    pub mesh: Option<Mesh>,
}

/// Result of [`interferences`] (`design.interference`).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct InterferenceReport {
    /// Interfering pairs.
    pub interferences: Vec<Interference>,
    /// Pairs only in contact (within the tolerance).
    pub contacts: Vec<[String; 2]>,
    /// Pairs of bodies whose boxes overlap (tested exactly).
    pub tested: usize,
    /// Occurrences checked.
    pub occurrences: usize,
    /// Contact tolerance used (mm).
    pub tolerance_mm: f64,
}

fn arr(p: kernel_api::gustave_math::Point3) -> [f64; 3] {
    [p.x + 0.0, p.y + 0.0, p.z + 0.0]
}

/// Overlap of two boxes shrunk by `tol` on each side.
fn boxes_overlap(a: &BBox3, b: &BBox3, tol: f64) -> bool {
    a.min.x + tol < b.max.x - tol
        && b.min.x + tol < a.max.x - tol
        && a.min.y + tol < b.max.y - tol
        && b.min.y + tol < a.max.y - tol
        && a.min.z + tol < b.max.z - tol
        && b.min.z + tol < a.max.z - tol
}

/// Pairs of occurrences linked by a mate between compatible threads.
fn threaded_pairs(doc: &Document) -> Vec<(ObjectId, ObjectId)> {
    doc.objects()
        .filter(|o| o.kind == MATE_KIND && doc.state(o.id) == ObjectState::Ok)
        .filter(
            |o| match doc.outputs(o.id).and_then(|out| out.get("thread_pairing")) {
                Some(Value::Json(j)) => {
                    j.get("verdict").and_then(serde_json::Value::as_str) != Some("error")
                }
                _ => false,
            },
        )
        .filter_map(
            |o| match (o.props.get("occurrence1"), o.props.get("occurrence2")) {
                (Some(Value::Ref(a)), Some(Value::Ref(b))) => Some((*a, *b)),
                _ => None,
            },
        )
        .collect()
}

/// Detects interferences between the occurrences of a recomputed document.
pub fn interferences(
    doc: &Document,
    opts: &InterferenceOptions,
) -> Result<InterferenceReport, String> {
    let tol = opts.tolerance.unwrap_or(CONTACT_TOLERANCE);
    if !(tol.is_finite() && tol >= 0.0) {
        return Err("`tolerance` must be a positive length (mm)".into());
    }
    for n in &opts.only {
        if !doc
            .objects()
            .any(|o| o.kind == OCCURRENCE_KIND && &o.name == n)
        {
            return Err(format!("no occurrence named `{n}`"));
        }
    }
    let kernel = MeshKernel::new();
    struct Item {
        id: ObjectId,
        name: String,
        bodies: Vec<(String, Mesh, BBox3)>,
        bbox: BBox3,
    }
    let mut items = Vec::new();
    for o in super::component::occurrences(doc) {
        if doc.state(o.id) != ObjectState::Ok {
            continue;
        }
        if !opts.only.is_empty() && !opts.only.contains(&o.name) {
            continue;
        }
        if opts.visible_only && crate::body::is_hidden(o) {
            continue;
        }
        let data = component_of(doc, o.id)?;
        let pose = occurrence_pose(o)?;
        let bodies = data
            .world_meshes(&pose)
            .into_iter()
            .map(|(n, m)| {
                let b = m.bbox();
                (n, m, b)
            })
            .collect();
        items.push(Item {
            id: o.id,
            name: o.name.clone(),
            bodies,
            bbox: world_bbox(&data, &pose),
        });
    }
    let threaded = threaded_pairs(doc);
    let mut out = Vec::new();
    let mut contacts = Vec::new();
    let mut tested = 0;
    for i in 0..items.len() {
        for j in i + 1..items.len() {
            let (a, b) = (&items[i], &items[j]);
            if !boxes_overlap(&a.bbox, &b.bbox, tol) {
                continue;
            }
            let is_threaded = threaded
                .iter()
                .any(|p| *p == (a.id, b.id) || *p == (b.id, a.id));
            let mut touching = false;
            for (na, ma, ba) in &a.bodies {
                for (nb, mb, bb) in &b.bodies {
                    if !boxes_overlap(ba, bb, tol) {
                        continue;
                    }
                    tested += 1;
                    let result = MeshSolid::from_mesh(ma.clone())
                        .and_then(|sa| Ok((sa, MeshSolid::from_mesh(mb.clone())?)))
                        .and_then(|(sa, sb)| {
                            kernel.boolean(&sa, &sb, BooleanKind::Intersection, "Interference")
                        });
                    let mk = |volume: f64, depth: f64, bbox: BBox3, uncertain, mesh| Interference {
                        a: a.name.clone(),
                        body_a: na.clone(),
                        b: b.name.clone(),
                        body_b: nb.clone(),
                        volume_mm3: volume,
                        depth_mm: depth,
                        min: arr(bbox.min),
                        max: arr(bbox.max),
                        threaded: is_threaded,
                        uncertain,
                        mesh,
                    };
                    match result {
                        Ok(op) => {
                            let m = op.shape.mesh();
                            let volume = m.volume().abs();
                            let area = m.area();
                            let depth = if area > 0.0 { 2.0 * volume / area } else { 0.0 };
                            if m.triangle_count() == 0 || depth <= tol {
                                touching = true;
                                continue;
                            }
                            out.push(mk(
                                volume,
                                depth,
                                m.bbox(),
                                None,
                                opts.with_meshes.then(|| m.clone()),
                            ));
                        }
                        Err(kernel_api::KernelError::EmptyResult) => {}
                        Err(e) => {
                            let overlap = BBox3 {
                                min: kernel_api::gustave_math::Point3::new(
                                    ba.min.x.max(bb.min.x),
                                    ba.min.y.max(bb.min.y),
                                    ba.min.z.max(bb.min.z),
                                ),
                                max: kernel_api::gustave_math::Point3::new(
                                    ba.max.x.min(bb.max.x),
                                    ba.max.y.min(bb.max.y),
                                    ba.max.z.min(bb.max.z),
                                ),
                            };
                            out.push(mk(0.0, 0.0, overlap, Some(e.to_string()), None));
                        }
                    }
                }
            }
            if touching && !out.iter().any(|x| x.a == a.name && x.b == b.name) {
                contacts.push([a.name.clone(), b.name.clone()]);
            }
        }
    }
    Ok(InterferenceReport {
        interferences: out,
        contacts,
        tested,
        occurrences: items.len(),
        tolerance_mm: tol,
    })
}
