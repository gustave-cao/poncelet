//! Construction geometry in the 3D view: planes (translucent quads with a border), axes
//! (lines) and points (small crosses), read from the outputs of `design.plane` /
//! `design.axis` / `design.point`, and their picking.
//!
//! Choix de conception : la géométrie de construction n'a pas de taille propre ; un plan
//! est dessiné comme un carré centré sur la projection du centre des corps (ou de
//! l'origine), de côté proportionnel à la scène, un axe comme un segment de même
//! longueur. La sélection reste un lancer de rayons sur CPU, fait ici et non par le
//! viewport : un point ou un axe se prend à quelques pixels près, un plan par son bord,
//! ou par son intérieur quand aucun corps n'est sous le curseur (un plan translucide
//! devant un corps ne lui vole donc pas les clics).

use crate::model::datum_frame;
use gustave_document::{Document, ObjectId, ObjectState, Value};
use gustave_viewport::{Bounds3, SceneItem, SceneLine, Vec3, ViewFrame, ViewMesh};
use poncelet_core::{AXIS_KIND, Frame, PLANE_KIND, POINT_KIND};
use std::sync::Arc;

/// Geometry of a construction object.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DatumShape {
    /// A plane with its sketch frame.
    Plane(Frame),
    /// An axis: a point and a unit direction.
    Axis {
        /// A point of the axis.
        origin: Vec3,
        /// Unit direction.
        direction: Vec3,
    },
    /// A point.
    Point(Vec3),
}

/// Kind of a construction object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatumKind {
    /// `design.plane`.
    Plane,
    /// `design.axis`.
    Axis,
    /// `design.point`.
    Point,
}

impl DatumShape {
    /// Kind of the shape.
    pub fn kind(&self) -> DatumKind {
        match self {
            DatumShape::Plane(_) => DatumKind::Plane,
            DatumShape::Axis { .. } => DatumKind::Axis,
            DatumShape::Point(_) => DatumKind::Point,
        }
    }
}

/// A construction object shown in the 3D view.
#[derive(Debug, Clone, PartialEq)]
pub struct DatumView {
    /// Object id.
    pub id: ObjectId,
    /// Object name.
    pub name: String,
    /// Geometry.
    pub shape: DatumShape,
}

fn vec_of(v: Option<&Value>) -> Option<Vec3> {
    let Some(Value::Json(j)) = v else {
        return None;
    };
    let a = j.as_array()?;
    if a.len() != 3 {
        return None;
    }
    Some(Vec3::new(a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?))
}

/// Construction objects of the document that are evaluated (not in error, not
/// suppressed, not below the rollback bar), in document order.
pub fn datum_views(doc: &Document) -> Vec<DatumView> {
    doc.objects()
        .filter(|o| [PLANE_KIND, AXIS_KIND, POINT_KIND].contains(&o.kind.as_str()))
        .filter(|o| !o.suppressed && !doc.is_rolled_back(o.id))
        .filter(|o| matches!(doc.state(o.id), ObjectState::Ok))
        .filter_map(|o| {
            let out = doc.outputs(o.id);
            let shape = match o.kind.as_str() {
                PLANE_KIND => DatumShape::Plane(datum_frame(doc, o.id)?),
                AXIS_KIND => {
                    let out = out?;
                    DatumShape::Axis {
                        origin: vec_of(out.get("origin"))?,
                        direction: vec_of(out.get("direction"))?.normalized()?,
                    }
                }
                _ => DatumShape::Point(vec_of(out?.get("position"))?),
            };
            Some(DatumView {
                id: o.id,
                name: o.name.clone(),
                shape,
            })
        })
        .collect()
}

fn v3(p: poncelet_core::kernel_api::gustave_math::Point3) -> Vec3 {
    Vec3::new(p.x, p.y, p.z)
}

fn d3(p: poncelet_core::kernel_api::gustave_math::Vec3) -> Vec3 {
    Vec3::new(p.x, p.y, p.z)
}

/// Size of the construction geometry: centre (of the bodies, else the origin) and half
/// side of the plane squares.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DatumScale {
    /// Centre projected on each plane / axis.
    pub center: Vec3,
    /// Half side of a plane square (half length of an axis).
    pub half: f64,
}

impl DatumScale {
    /// Scale fitting the bounds of the bodies (default: 30 mm around the origin).
    pub fn from_bounds(b: &Bounds3) -> DatumScale {
        if b.is_empty() {
            DatumScale {
                center: Vec3::ZERO,
                half: 30.0,
            }
        } else {
            DatumScale {
                center: b.center(),
                half: (b.radius() * 0.75).max(10.0),
            }
        }
    }
}

/// Corners of the square showing a plane.
pub fn plane_corners(f: &Frame, s: &DatumScale) -> [Vec3; 4] {
    let (o, n, x, y) = (v3(f.origin), d3(f.normal), d3(f.x), d3(f.y));
    let c = s.center - n * (s.center - o).dot(n);
    let h = s.half;
    [
        c - x * h - y * h,
        c + x * h - y * h,
        c + x * h + y * h,
        c - x * h + y * h,
    ]
}

/// End points of the segment showing an axis.
pub fn axis_segment(origin: Vec3, direction: Vec3, s: &DatumScale) -> [Vec3; 2] {
    let c = origin + direction * (s.center - origin).dot(direction);
    let h = s.half * 1.15;
    [c - direction * h, c + direction * h]
}

/// Translucent quad of a plane (a ghost item in `color`, not pickable by the viewport).
pub fn plane_item(d: &DatumView, f: &Frame, s: &DatumScale, color: [u8; 4]) -> SceneItem {
    let c = plane_corners(f, s);
    let n = d3(f.normal).to_f32();
    let mesh = ViewMesh::new(
        c.iter().map(|p| p.to_f32()).collect(),
        vec![n; 4],
        vec![0, 1, 2, 0, 2, 3],
        vec![0, 0],
        vec![d.name.clone()],
    )
    .unwrap_or_else(|_| ViewMesh::empty());
    let mut it = SceneItem::ghost(format!("datum:{}", d.name), Arc::new(mesh));
    it.color = Some(color);
    it
}

/// Lines of a construction object: border of a plane, segment of an axis, cross of a
/// point.
pub fn datum_lines(d: &DatumView, s: &DatumScale, color: [u8; 4], on_top: bool) -> Vec<SceneLine> {
    let line = |points: Vec<Vec3>| SceneLine {
        points,
        color,
        on_top,
    };
    match d.shape {
        DatumShape::Plane(f) => {
            let c = plane_corners(&f, s);
            vec![line(vec![c[0], c[1], c[2], c[3], c[0]])]
        }
        DatumShape::Axis { origin, direction } => {
            vec![line(axis_segment(origin, direction, s).to_vec())]
        }
        DatumShape::Point(p) => {
            let k = (s.half * 0.06).max(0.5);
            [Vec3::X, Vec3::Y, Vec3::Z]
                .into_iter()
                .map(|a| SceneLine {
                    points: vec![p - a * k, p + a * k],
                    color,
                    on_top: true,
                })
                .collect()
        }
    }
}

/// Screen distance from `(px, py)` to the projected segment `a b`, and the parameter of
/// the nearest point along it (0 at `a`, 1 at `b`).
fn segment_distance(px: f64, py: f64, a: Vec3, b: Vec3) -> (f64, f64) {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 1e-12 {
        (((px - a.x) * dx + (py - a.y) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (
        ((px - a.x - dx * t).powi(2) + (py - a.y - dy * t).powi(2)).sqrt(),
        t,
    )
}

/// Screen tolerance of construction geometry picking (pixels).
pub const DATUM_TOLERANCE_PX: f64 = 7.0;

/// Construction object under the screen position `(sx, sy)` (pixels from the top-left of
/// the viewport): the nearest point, axis or plane border within the tolerance, else a
/// plane whose square contains the position when `body_depth` is `None` (nothing else
/// under the cursor). `body_depth` is the distance along the view ray of the body under
/// the cursor: construction geometry behind it is hidden and cannot be picked (revue
/// doc 19, R-016 — the visible face wins over a reference plane behind the part).
pub fn pick_datum(
    datums: &[DatumView],
    s: &DatumScale,
    frame: &ViewFrame,
    sx: f64,
    sy: f64,
    body_depth: Option<f64>,
) -> Option<ObjectId> {
    let ray = frame.ray(sx, sy);
    let hidden = |p: Vec3| {
        body_depth.is_some_and(|t| (p - ray.origin).dot(ray.dir) > t + 1e-3 * t.abs().max(1.0))
    };
    let mut best: Option<(f64, ObjectId)> = None;
    let mut consider = |d: f64, at: Vec3, id: ObjectId| {
        if d <= DATUM_TOLERANCE_PX && !hidden(at) && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, id));
        }
    };
    let proj = |p: Vec3| frame.project(p);
    for d in datums {
        match d.shape {
            DatumShape::Point(p) => {
                if let Some(q) = proj(p) {
                    // Les points passent avant les axes et les bords de plans.
                    consider(
                        ((q.x - sx).powi(2) + (q.y - sy).powi(2)).sqrt() * 0.5,
                        p,
                        d.id,
                    );
                }
            }
            DatumShape::Axis { origin, direction } => {
                let [a3, b3] = axis_segment(origin, direction, s);
                if let (Some(a), Some(b)) = (proj(a3), proj(b3)) {
                    let (dist, u) = segment_distance(sx, sy, a, b);
                    consider(dist, a3.lerp(b3, u), d.id);
                }
            }
            DatumShape::Plane(f) => {
                let c = plane_corners(&f, s);
                for i in 0..4 {
                    let (a3, b3) = (c[i], c[(i + 1) % 4]);
                    if let (Some(a), Some(b)) = (proj(a3), proj(b3)) {
                        let (dist, u) = segment_distance(sx, sy, a, b);
                        consider(dist, a3.lerp(b3, u), d.id);
                    }
                }
            }
        }
    }
    if let Some((_, id)) = best {
        return Some(id);
    }
    if body_depth.is_some() {
        return None;
    }
    // Intérieur d'un plan : le plus proche le long du rayon.
    let mut inside: Option<(f64, ObjectId)> = None;
    for d in datums {
        let DatumShape::Plane(f) = d.shape else {
            continue;
        };
        let (o, n, x, y) = (v3(f.origin), d3(f.normal), d3(f.x), d3(f.y));
        let Some(t) = ray.hit_plane(o, n) else {
            continue;
        };
        if t <= 0.0 {
            continue;
        }
        let p = ray.at(t);
        let c = s.center - n * (s.center - o).dot(n);
        let (u, v) = ((p - c).dot(x), (p - c).dot(y));
        if u.abs() <= s.half && v.abs() <= s.half && inside.is_none_or(|(bt, _)| t < bt) {
            inside = Some((t, d.id));
        }
    }
    inside.map(|(_, id)| id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gustave_api::ExecOptions;
    use serde_json::json;

    #[test]
    fn datums_are_read_from_the_outputs_and_picked() {
        let mut h = crate::model::tests_support::plate_host();
        for (op, p) in [
            (
                "design.plane",
                json!({"name": "Haut", "base": "XY", "distance": "20 mm"}),
            ),
            (
                "design.axis",
                json!({"name": "AxeZ", "method": "two_points", "points": [[0, 0, 0], [0, 0, 10]]}),
            ),
            (
                "design.point",
                json!({"name": "P1", "x": 30, "y": 20, "z": 8}),
            ),
        ] {
            h.execute(op, p, ExecOptions::default()).expect(op);
        }
        let d = datum_views(h.doc());
        let names: Vec<&str> = d.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["Haut", "AxeZ", "P1"]);
        let DatumShape::Plane(f) = d[0].shape else {
            panic!("plane")
        };
        assert!((f.origin.z - 20.0).abs() < 1e-9);
        assert_eq!(d[1].shape.kind(), DatumKind::Axis);
        assert_eq!(d[2].shape, DatumShape::Point(Vec3::new(30.0, 20.0, 8.0)));

        // Picking in a top view of 800 × 800 px.
        let s = DatumScale::from_bounds(&Bounds3::new(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(60.0, 40.0, 8.0),
        ));
        let mut cam = gustave_viewport::Camera::default();
        cam.set_view(gustave_viewport::StandardView::Iso);
        cam.fit(
            &Bounds3::new(Vec3::new(-40.0, -40.0, 0.0), Vec3::new(100.0, 80.0, 30.0)),
            1.0,
        );
        let frame = cam.frame(800.0, 800.0, &Bounds3::EMPTY);
        let p = frame.project(Vec3::new(30.0, 20.0, 8.0)).expect("point");
        assert_eq!(
            pick_datum(&d, &s, &frame, p.x + 2.0, p.y, Some(1e9)),
            Some(d[2].id)
        );
        let corner = plane_corners(&f, &s)[0].lerp(plane_corners(&f, &s)[1], 0.5);
        let q = frame.project(corner).expect("border");
        assert_eq!(
            pick_datum(&d, &s, &frame, q.x, q.y + 1.0, Some(1e9)),
            Some(d[0].id)
        );
        // Inside the plane square: only when no body is under the cursor.
        let inner = s.center + Vec3::new(s.half * 0.5, s.half * 0.3, 20.0 - s.center.z);
        let r = frame.project(inner).expect("inner");
        assert_eq!(pick_datum(&d, &s, &frame, r.x, r.y, None), Some(d[0].id));
        assert_eq!(pick_datum(&d, &s, &frame, r.x, r.y, Some(1e9)), None);
        // R-016 : un corps devant le bord du plan (ou devant le point) le masque.
        let ray = frame.ray(q.x, q.y + 1.0);
        let edge_t = (corner - ray.origin).dot(ray.dir);
        assert_eq!(
            pick_datum(&d, &s, &frame, q.x, q.y + 1.0, Some(edge_t - 5.0)),
            None
        );
        assert_eq!(
            pick_datum(&d, &s, &frame, q.x, q.y + 1.0, Some(edge_t + 5.0)),
            Some(d[0].id)
        );
        let ray = frame.ray(p.x + 2.0, p.y);
        let point_t = (Vec3::new(30.0, 20.0, 8.0) - ray.origin).dot(ray.dir);
        assert_ne!(
            pick_datum(&d, &s, &frame, p.x + 2.0, p.y, Some(point_t - 5.0)),
            Some(d[2].id)
        );
        // Display items.
        let it = plane_item(&d[0], &f, &s, [1, 2, 3, 80]);
        assert_eq!(it.mesh.triangle_count(), 2);
        assert!(!it.pickable);
        assert_eq!(datum_lines(&d[2], &s, [0; 4], false).len(), 3);
    }
}
