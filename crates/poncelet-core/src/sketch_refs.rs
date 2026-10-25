//! External references of a sketch (revue doc 19, R-102 / R-107): sketch origin and axes,
//! edges of the support face projected on the sketch plane.
//!
//! Conception (français) :
//! - Les références sont des entités **ordinaires** de l'esquisse, marquées externes
//!   (`gustave_sketch::Entity::external`), de construction et à paramètres fixes : les
//!   outils d'accrochage, de contrainte et de cote les traitent comme n'importe quelle
//!   entité (coter un trou depuis le bord de la pièce, rendre un point coïncident avec
//!   l'origine), et elles ne produisent jamais de profil.
//! - `design.sketch.references` les ajoute (origine, axes X et Y, puis chaque arête de la
//!   face d'appui, clé `edge:<nom persistant>`) ; elle est idempotente : rien n'est écrit
//!   si tout est déjà là. L'éditeur d'esquisse l'appelle à l'entrée dans une esquisse, et
//!   `design.sketch.create` avec `references: true` le fait dans la même étape
//!   d'annulation que la création.
//! - Au recalcul, l'évaluateur des esquisses de Poncelet ([`refresh_edge_refs`]) remet
//!   chaque arête projetée à la position actuelle de l'arête de même nom : une cote vers
//!   le bord de la pièce suit la pièce. Une arête disparue garde sa dernière position.
//! - Projection d'une arête (polyligne du maillage) : segment si elle est droite, cercle
//!   ou arc si ses sommets sont sur un cercle (ils le sont exactement pour un bord de
//!   cylindre facetté), sinon ignorée (courbe libre).

use crate::cache::BuiltShape;
use crate::dressup::EdgeSelection;
use crate::feature::Engine;
use crate::ops::{fail, recompute, sketch_id};
use crate::placement::{Frame, resolve_faces, selections_at, support_of};
use gustave_api::{OpError, Registry, Risk, Session, TypedOp};
use gustave_document::{EvalContext, Object, Value};
use gustave_math::Point2;
use gustave_sketch::{ExternalGeometry, Sketch};
use kernel_api::gustave_math::Point3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

/// Prefix of the external key of a projected edge: `edge:<persistent edge name>`.
pub const EDGE_REF_PREFIX: &str = "edge:";

fn project(f: &Frame, p: Point3) -> Point2 {
    let v = p - f.origin;
    Point2::new(v.dot(f.x), v.dot(f.y))
}

/// Circle through three points (`None` when they are aligned).
fn circle3(a: Point2, b: Point2, c: Point2) -> Option<(Point2, f64)> {
    let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
    if d.abs() < 1e-12 {
        return None;
    }
    let sq = |p: Point2| p.x * p.x + p.y * p.y;
    let ux = (sq(a) * (b.y - c.y) + sq(b) * (c.y - a.y) + sq(c) * (a.y - b.y)) / d;
    let uy = (sq(a) * (c.x - b.x) + sq(b) * (a.x - c.x) + sq(c) * (b.x - a.x)) / d;
    let center = Point2::new(ux, uy);
    Some((center, center.distance(a)))
}

/// Geometry of a projected polyline: segment, circle or arc; `None` for a free curve.
pub(crate) fn fit_polyline(points: &[Point2], closed: bool) -> Option<ExternalGeometry> {
    let n = points.len();
    if n < 2 {
        return None;
    }
    let (first, last) = (points[0], points[n - 1]);
    let size = points
        .iter()
        .map(|p| p.distance(first))
        .fold(0.0_f64, f64::max)
        .max(1e-9);
    let tol = 1e-6 * size.max(1.0);
    if !closed {
        let d = last - first;
        let len = d.length();
        if len > tol {
            let straight = points.iter().all(|p| {
                let v = *p - first;
                (v.x * d.y - v.y * d.x).abs() / len <= tol
            });
            if straight {
                return Some(ExternalGeometry::Line(first, last));
            }
        }
    }
    if n < 3 {
        return None;
    }
    let (a, b, c) = if closed {
        (points[0], points[n / 3], points[(2 * n) / 3])
    } else {
        (first, points[n / 2], last)
    };
    let (center, r) = circle3(a, b, c)?;
    let tol = 1e-5 * r.max(1.0);
    if points.iter().any(|p| (p.distance(center) - r).abs() > tol) {
        return None;
    }
    if closed {
        return Some(ExternalGeometry::Circle(center, r));
    }
    // Sens trigonométrique : le milieu de l'arc est à droite de la corde départ → arrivée.
    let chord = last - first;
    let m = b - first;
    let ccw = chord.x * m.y - chord.y * m.x < 0.0;
    Some(if ccw {
        ExternalGeometry::Arc {
            center,
            start: first,
            end: last,
        }
    } else {
        ExternalGeometry::Arc {
            center,
            start: last,
            end: first,
        }
    })
}

/// Edges of the face selected by `sel` on `shape`, projected in `frame`, by external key.
pub(crate) fn face_edge_refs(
    shape: &BuiltShape,
    sel: &EdgeSelection,
    frame: &Frame,
) -> Result<BTreeMap<String, ExternalGeometry>, String> {
    let faces = resolve_faces(shape, std::slice::from_ref(sel)).map_err(|e| format!("{e:?}"))?;
    let topo = shape.solid.topology();
    let mut out = BTreeMap::new();
    for face in faces.iter().flatten() {
        for e in topo.edges_of_face(face) {
            let d = &e.descriptor;
            let pts: Vec<Point2> = d.points.iter().map(|p| project(frame, *p)).collect();
            if let Some(g) = fit_polyline(&pts, d.closed) {
                out.insert(format!("{EDGE_REF_PREFIX}{}", d.id), g);
            }
        }
    }
    Ok(out)
}

/// Edge references of a sketch object placed on a face (`None` when it is not on a face
/// or the face cannot be read now).
fn edge_refs_with(
    shape: impl FnOnce(gustave_document::ObjectId) -> Option<std::sync::Arc<BuiltShape>>,
    o: &Object,
    frame: &Frame,
) -> Option<BTreeMap<String, ExternalGeometry>> {
    if !o.props.contains_key("face") {
        return None;
    }
    let sels = selections_at(o, "face").ok()?;
    let sel = sels.first()?;
    let shape = shape(support_of(o)?)?;
    face_edge_refs(&shape, sel, frame).ok()
}

/// Moves the projected edges of `sketch` (object `o`, frame `frame`) to the current
/// position of their edges (evaluation of a sketch placed on a face).
pub(crate) fn refresh_edge_refs(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
    frame: &Frame,
    sketch: &mut Sketch,
) {
    let externals = sketch.externals();
    if !externals
        .iter()
        .any(|(_, k)| k.starts_with(EDGE_REF_PREFIX))
    {
        return;
    }
    let Some(refs) = edge_refs_with(|id| engine.shape_of(ctx, id, 0).ok(), o, frame) else {
        return;
    };
    for (id, key) in externals {
        if let Some(g) = refs.get(&key) {
            let _ = sketch.set_external_geometry(id, g);
        }
    }
}

/// Parameters of `design.sketch.references`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub(crate) struct ReferencesParams {
    /// Sketch name.
    pub sketch: String,
}

/// Result of `design.sketch.references`.
#[derive(Debug, Clone, Default, Serialize, JsonSchema)]
pub struct ReferencesResult {
    /// Sketch name.
    pub sketch: String,
    /// Entity ids of the references added (empty: they were all there).
    pub added: Vec<u32>,
    /// Every external reference of the sketch: entity id and key (`origin`, `x_axis`,
    /// `y_axis`, `edge:<name>`).
    pub references: Vec<(u32, String)>,
}

/// The sketch object `id` with its missing references added: its object, the updated
/// sketch and the entity ids added (empty: nothing is missing).
fn with_references(
    s: &mut Session,
    id: gustave_document::ObjectId,
) -> Result<(Object, Sketch, Vec<u32>), OpError> {
    let o = s
        .doc
        .get(id)
        .cloned()
        .ok_or_else(|| fail("the sketch no longer exists"))?;
    let mut sketch: Sketch = match o.props.get("sketch") {
        Some(Value::Json(j)) => serde_json::from_value(j.clone()).map_err(fail)?,
        None => Sketch::new(),
        Some(_) => return Err(fail(format!("sketch `{}` is unreadable", o.name))),
    };
    let before: Vec<u32> = sketch.entities().map(|(e, _)| e.0).collect();
    sketch.ensure_origin_and_axes();
    if o.props.contains_key("face") {
        let frame = crate::placement::sketch_frame(&s.doc, id);
        let refs = frame.and_then(|f| {
            let mut shape_of = |b| crate::ops::shape(s, b).ok();
            let sh = support_of(&o).and_then(&mut shape_of)?;
            let sels = selections_at(&o, "face").ok()?;
            face_edge_refs(&sh, sels.first()?, &f).ok()
        });
        for (key, g) in refs.unwrap_or_default() {
            if sketch.external(&key).is_none() {
                sketch
                    .add_external(&key, g)
                    .map_err(|e| fail(e.to_string()))?;
            }
        }
    }
    let added: Vec<u32> = sketch
        .externals()
        .into_iter()
        .map(|(e, _)| e.0)
        .filter(|e| !before.contains(e))
        .collect();
    Ok((o, sketch, added))
}

/// Adds the missing references to the sketch object `id` (one transaction, none when
/// nothing is missing).
pub(crate) fn sync_references(
    s: &mut Session,
    id: gustave_document::ObjectId,
) -> Result<ReferencesResult, OpError> {
    let (o, sketch, added) = with_references(s, id)?;
    if !added.is_empty() {
        let json = serde_json::to_value(&sketch).map_err(fail)?;
        let origin = s.origin.clone();
        s.doc
            .transact(format!("References ({})", o.name), origin, |t| {
                t.set(id, "sketch", Some(Value::Json(json)))
            })?;
    }
    Ok(ReferencesResult {
        sketch: o.name,
        added,
        references: sketch
            .externals()
            .into_iter()
            .map(|(e, k)| (e.0, k))
            .collect(),
    })
}

/// Adds the missing references to every sketch of a document just opened, **outside the
/// history** (raw changes): an older file, saved before the references existed, opens
/// unmodified and opening one of its sketches adds no « References » undo step (revue
/// doc 19, lot F, R-1115). References are construction entities: the computed shapes do
/// not change. Returns the number of sketches brought up to date. Install it with
/// `gustave_shell::DocumentHost::with_open_migration`.
pub fn migrate_on_open(s: &mut Session) -> usize {
    recompute(s);
    let sketches: Vec<gustave_document::ObjectId> = s
        .doc
        .objects()
        .filter(|o| o.kind == crate::feature::SKETCH_KIND)
        .map(|o| o.id)
        .collect();
    let mut migrated = 0;
    for id in sketches {
        let Ok((o, sketch, added)) = with_references(s, id) else {
            continue;
        };
        if added.is_empty() {
            continue;
        }
        let Ok(json) = serde_json::to_value(&sketch) else {
            continue;
        };
        let change = gustave_document::Change::SetProperty {
            id,
            key: "sketch".into(),
            old: o.props.get("sketch").cloned(),
            new: Some(Value::Json(json)),
        };
        if s.doc.apply(&change).is_ok() {
            s.doc.mark_dirty(id);
            migrated += 1;
        }
    }
    if migrated > 0 {
        recompute(s);
    }
    migrated
}

pub(crate) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.sketch.references",
        "Add the reference geometry to a sketch",
        "Adds to a sketch, as reference entities (construction, fixed, marked `external`), \
         what it may be constrained or dimensioned to: its origin point and X / Y axes and, \
         for a sketch on a face, every edge of that face projected on the sketch plane \
         (segments, circles, arcs; key `edge:<persistent name>`). The edges follow the part \
         at every recompute. Idempotent: nothing is changed when every reference is there. \
         The sketch editor runs it when a sketch is opened.",
        Risk::Write,
        vec![("References of a sketch", json!({"sketch": "Sketch2"}))],
        |s, p: ReferencesParams| {
            recompute(s);
            let id = sketch_id(s, &p.sketch)?;
            sync_references(s, id)
        },
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polylines_become_lines_circles_and_arcs() {
        let p = Point2::new;
        assert_eq!(
            fit_polyline(&[p(0.0, 0.0), p(5.0, 0.0), p(10.0, 0.0)], false),
            Some(ExternalGeometry::Line(p(0.0, 0.0), p(10.0, 0.0)))
        );
        let ring: Vec<Point2> = (0..=24)
            .map(|i| {
                let a = std::f64::consts::TAU * f64::from(i) / 24.0;
                p(40.0 + 6.0 * a.cos(), 20.0 + 6.0 * a.sin())
            })
            .collect();
        match fit_polyline(&ring, true) {
            Some(ExternalGeometry::Circle(c, r)) => {
                assert!(c.distance(p(40.0, 20.0)) < 1e-9 && (r - 6.0).abs() < 1e-9);
            }
            other => panic!("{other:?}"),
        }
        // Quarter arc run clockwise: stored counter-clockwise (start and end swapped).
        let cw: Vec<Point2> = (0..=8)
            .map(|i| {
                let a = std::f64::consts::FRAC_PI_2 * (1.0 - f64::from(i) / 8.0);
                p(3.0 * a.cos(), 3.0 * a.sin())
            })
            .collect();
        match fit_polyline(&cw, false) {
            Some(ExternalGeometry::Arc { start, end, .. }) => {
                assert!(start.distance(p(3.0, 0.0)) < 1e-9, "{start:?}");
                assert!(end.distance(p(0.0, 3.0)) < 1e-9, "{end:?}");
            }
            other => panic!("{other:?}"),
        }
        // A free curve is ignored.
        assert_eq!(
            fit_polyline(&[p(0.0, 0.0), p(1.0, 1.0), p(2.0, 0.0), p(3.0, 2.0)], false),
            None
        );
    }
}
