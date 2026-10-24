//! `design.measure`: distances, angles, radii, lengths and areas of the elements of the
//! bodies (revue doc 19, R-901).
//!
//! Conception (français) : opération en **lecture seule** sur une ou deux sélections —
//! un point (coordonnées), un sommet, une arête, une face ou un corps entier, désignés
//! par leur nom persistant (celui de la vue 3D). Chaque élément est décrit seul (longueur
//! d'une arête, aire d'une face, rayon et diamètre d'une arête circulaire ou d'une face
//! cylindrique, normale d'une face plane, direction d'une arête droite, volume d'un
//! corps) ; deux éléments donnent en plus la **distance minimale** entre eux avec les
//! deux points qui la réalisent (cote temporaire de la vue), ses composantes, l'angle
//! entre deux arêtes droites, deux faces planes ou une arête et une face, et l'entraxe de
//! deux éléments circulaires. Le calcul porte sur le maillage du noyau polyédrique
//! (facettes à 0,01 mm près) : la distance est exacte entre facettes (point, segment,
//! triangle), les rayons viennent de l'ajustement d'un cercle ou d'un cylindre.
//! Parcours dans un ordre fixe, égalités départagées par l'ordre : résultat bit à bit
//! identique d'une exécution à l'autre.

use crate::body::bodies;
use crate::cache::BuiltShape;
use crate::codes;
use crate::ops::{fail, recompute, shape};
use gustave_api::{OpError, Session};
use gustave_document::Fault;
use gustave_math::{Point3, Vec3};
use kernel_api::{EdgeId, TopoId, VertexId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// An element to measure: a name (body, face, edge or vertex) or a point `[x, y, z]`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum ElementArg {
    /// Coordinates of a point (mm).
    Point([f64; 3]),
    /// Persistent name of a face, an edge or a vertex, or the name of a body.
    Name(String),
}

/// Parameters of `design.measure`.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct MeasureParams {
    /// First element: a body name, a persistent face / edge / vertex name (as listed by
    /// design.face.list or shown in the 3D view) or a point `[x, y, z]` (mm).
    pub a: ElementArg,
    /// Second element (optional): measured against the first one.
    #[serde(default)]
    pub b: Option<ElementArg>,
    /// Body holding `a` (default: the first body that has it).
    #[serde(default)]
    pub body_a: Option<String>,
    /// Body holding `b` (default: the first body that has it).
    #[serde(default)]
    pub body_b: Option<String>,
}

/// What one element is and its own measures.
#[derive(Debug, Clone, Default, PartialEq, Serialize, JsonSchema)]
pub struct ElementMeasure {
    /// Name as given (body, face, edge, vertex) or `""` for a point.
    pub name: String,
    /// Body holding the element (`""` for a point).
    pub body: String,
    /// `point`, `vertex`, `edge`, `face` or `body`.
    pub kind: String,
    /// Geometry: `point`, `line`, `circle`, `arc`, `curve` (edges); `plane`,
    /// `cylinder`, `cone`, `surface` (faces); `solid` (bodies).
    pub shape: String,
    /// Position of a point or vertex (mm).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<[f64; 3]>,
    /// Length of an edge (mm).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<f64>,
    /// Area of a face or a body (mm²).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area_mm2: Option<f64>,
    /// Volume of a body (mm³).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume_mm3: Option<f64>,
    /// Radius of a circular edge or a cylindrical face (mm).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius_mm: Option<f64>,
    /// Diameter of a circular edge or a cylindrical face (mm).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diameter_mm: Option<f64>,
    /// Centre of a circular edge, a point of the axis of a cylindrical face (mm).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<[f64; 3]>,
    /// Unit direction of a straight edge, axis of a circle or a cylinder, normal of a
    /// plane.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<[f64; 3]>,
}

/// Result of `design.measure`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct MeasureResult {
    /// First element.
    pub a: ElementMeasure,
    /// Second element, when given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub b: Option<ElementMeasure>,
    /// Minimum distance between the two elements (mm; 0 when they touch).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance_mm: Option<f64>,
    /// Points of `a` and `b` realising the minimum distance (mm).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points: Option<[[f64; 3]; 2]>,
    /// Components (x, y, z) of the vector from the point of `a` to the point of `b`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<[f64; 3]>,
    /// Angle between two straight edges, two planar faces or a straight edge and a
    /// planar face (degrees, 0 to 90).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<f64>,
    /// Distance between the centres (or axes) of two circular elements (mm).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center_distance_mm: Option<f64>,
}

// ------------------------------------------------------------------ geometry

/// A primitive of the measured geometry.
#[derive(Debug, Clone, Copy)]
enum Prim {
    Point(Point3),
    Seg(Point3, Point3),
    Tri(Point3, Point3, Point3),
}

impl Prim {
    fn bbox(&self) -> (Point3, Point3) {
        let pts: &[Point3] = match self {
            Prim::Point(p) => std::slice::from_ref(p),
            Prim::Seg(a, b) => &[*a, *b],
            Prim::Tri(a, b, c) => &[*a, *b, *c],
        };
        let mut lo = pts[0];
        let mut hi = pts[0];
        for p in &pts[1..] {
            lo = Point3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = Point3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
        }
        (lo, hi)
    }
}

/// Distance between two boxes (0 when they overlap).
fn box_distance(a: &(Point3, Point3), b: &(Point3, Point3)) -> f64 {
    let gap = |lo1: f64, hi1: f64, lo2: f64, hi2: f64| (lo2 - hi1).max(lo1 - hi2).max(0.0);
    let dx = gap(a.0.x, a.1.x, b.0.x, b.1.x);
    let dy = gap(a.0.y, a.1.y, b.0.y, b.1.y);
    let dz = gap(a.0.z, a.1.z, b.0.z, b.1.z);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Closest point of the triangle `a b c` to `p` (Ericson, *Real-Time Collision
/// Detection*, 5.1.5).
fn closest_on_triangle(p: Point3, a: Point3, b: Point3, c: Point3) -> Point3 {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return a + ab * v;
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return a + ac * w;
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return b + (c - b) * w;
    }
    let denom = va + vb + vc;
    if denom.abs() < 1e-300 {
        // Triangle dégénéré : le plus proche de ses trois côtés.
        let cands = [
            closest_on_segment(p, a, b),
            closest_on_segment(p, b, c),
            closest_on_segment(p, c, a),
        ];
        return nearest_of(p, &cands);
    }
    let v = vb / denom;
    let w = vc / denom;
    a + ab * v + ac * w
}

fn nearest_of(p: Point3, cands: &[Point3]) -> Point3 {
    let mut best = cands[0];
    for c in &cands[1..] {
        if p.distance(*c) < p.distance(best) {
            best = *c;
        }
    }
    best
}

/// Closest point of the segment `a b` to `p`.
fn closest_on_segment(p: Point3, a: Point3, b: Point3) -> Point3 {
    let ab = b - a;
    let l2 = ab.dot(ab);
    if l2 <= 1e-300 {
        return a;
    }
    let t = ((p - a).dot(ab) / l2).clamp(0.0, 1.0);
    a + ab * t
}

/// Closest points of two segments (Ericson 5.1.9).
fn closest_segments(p1: Point3, q1: Point3, p2: Point3, q2: Point3) -> (Point3, Point3) {
    let d1 = q1 - p1;
    let d2 = q2 - p2;
    let r = p1 - p2;
    let a = d1.dot(d1);
    let e = d2.dot(d2);
    let f = d2.dot(r);
    let eps = 1e-300;
    let (s, t);
    if a <= eps && e <= eps {
        return (p1, p2);
    }
    if a <= eps {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(r);
        if e <= eps {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut s0 = if denom > 1e-18 * a * e {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut t0 = (b * s0 + f) / e;
            if t0 < 0.0 {
                t0 = 0.0;
                s0 = (-c / a).clamp(0.0, 1.0);
            } else if t0 > 1.0 {
                t0 = 1.0;
                s0 = ((b - c) / a).clamp(0.0, 1.0);
            }
            s = s0;
            t = t0;
        }
    }
    (p1 + d1 * s, p2 + d2 * t)
}

/// Point where the segment `p q` crosses the triangle `a b c`, if it does.
fn segment_hits_triangle(p: Point3, q: Point3, a: Point3, b: Point3, c: Point3) -> Option<Point3> {
    let dir = q - p;
    let e1 = b - a;
    let e2 = c - a;
    let h = dir.cross(e2);
    let det = e1.dot(h);
    let scale = e1.length() * e2.length() * dir.length();
    if det.abs() <= 1e-12 * scale.max(1e-300) {
        return None;
    }
    let inv = 1.0 / det;
    let s = p - a;
    let u = s.dot(h) * inv;
    if !(-1e-12..=1.0 + 1e-12).contains(&u) {
        return None;
    }
    let qv = s.cross(e1);
    let v = dir.dot(qv) * inv;
    if v < -1e-12 || u + v > 1.0 + 1e-12 {
        return None;
    }
    let t = e2.dot(qv) * inv;
    (-1e-12..=1.0 + 1e-12).contains(&t).then(|| p + dir * t)
}

fn segment_triangle(p: Point3, q: Point3, a: Point3, b: Point3, c: Point3) -> (Point3, Point3) {
    if let Some(x) = segment_hits_triangle(p, q, a, b, c) {
        return (x, x);
    }
    let mut best = (p, closest_on_triangle(p, a, b, c));
    let mut consider = |u: Point3, v: Point3| {
        if u.distance(v) < best.0.distance(best.1) {
            best = (u, v);
        }
    };
    consider(q, closest_on_triangle(q, a, b, c));
    for (x, y) in [(a, b), (b, c), (c, a)] {
        let (u, v) = closest_segments(p, q, x, y);
        consider(u, v);
    }
    best
}

fn swap((a, b): (Point3, Point3)) -> (Point3, Point3) {
    (b, a)
}

/// Closest points of two primitives (first on `x`, second on `y`).
fn closest(x: &Prim, y: &Prim) -> (Point3, Point3) {
    use Prim::*;
    match (*x, *y) {
        (Point(p), Point(q)) => (p, q),
        (Point(p), Seg(a, b)) => (p, closest_on_segment(p, a, b)),
        (Seg(a, b), Point(p)) => (closest_on_segment(p, a, b), p),
        (Point(p), Tri(a, b, c)) => (p, closest_on_triangle(p, a, b, c)),
        (Tri(a, b, c), Point(p)) => (closest_on_triangle(p, a, b, c), p),
        (Seg(a, b), Seg(c, d)) => closest_segments(a, b, c, d),
        (Seg(p, q), Tri(a, b, c)) => segment_triangle(p, q, a, b, c),
        (Tri(a, b, c), Seg(p, q)) => swap(segment_triangle(p, q, a, b, c)),
        (Tri(a, b, c), Tri(d, e, f)) => {
            let mut best: Option<(Point3, Point3)> = None;
            let mut consider = |r: (Point3, Point3)| {
                if best.is_none_or(|b| r.0.distance(r.1) < b.0.distance(b.1)) {
                    best = Some(r);
                }
            };
            for (p, q) in [(a, b), (b, c), (c, a)] {
                consider(segment_triangle(p, q, d, e, f));
            }
            for (p, q) in [(d, e), (e, f), (f, d)] {
                consider(swap(segment_triangle(p, q, a, b, c)));
            }
            best.unwrap_or((a, d))
        }
    }
}

/// Minimum distance between two sets of primitives, with the realising points.
fn min_distance(a: &[Prim], b: &[Prim]) -> Option<(f64, Point3, Point3)> {
    let ba: Vec<_> = a.iter().map(Prim::bbox).collect();
    let bb: Vec<_> = b.iter().map(Prim::bbox).collect();
    let mut best: Option<(f64, Point3, Point3)> = None;
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            if best.is_some_and(|(d, _, _)| box_distance(&ba[i], &bb[j]) >= d) {
                continue;
            }
            let (p, q) = closest(x, y);
            let d = p.distance(q);
            if best.is_none_or(|(bd, _, _)| d < bd) {
                best = Some((d, p, q));
                if d == 0.0 {
                    return best;
                }
            }
        }
    }
    best
}

// ------------------------------------------------------------------ elements

/// A resolved element: its own measures and its primitives.
struct Resolved {
    info: ElementMeasure,
    prims: Vec<Prim>,
    /// Straight direction (line edge) — for angles.
    line: Option<Vec3>,
    /// Plane normal (planar face) — for angles.
    plane: Option<Vec3>,
    /// Centre and axis of a circular element — for the distance between centres.
    circle: Option<(Point3, Vec3)>,
}

fn arr(p: Point3) -> [f64; 3] {
    [p.x, p.y, p.z]
}

fn varr(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

/// Direction with a canonical sign (largest component positive), for display.
fn canonical(v: Vec3) -> Vec3 {
    let m = if v.x.abs() >= v.y.abs() && v.x.abs() >= v.z.abs() {
        v.x
    } else if v.y.abs() >= v.z.abs() {
        v.y
    } else {
        v.z
    };
    if m < 0.0 { v * -1.0 } else { v }
}

/// Fits a circle through a closed or open polyline: centre, unit axis and radius, when
/// every point lies on it within `tol`.
fn fit_circle(pts: &[Point3], tol: f64) -> Option<(Point3, Vec3, f64)> {
    if pts.len() < 3 {
        return None;
    }
    let n = pts.len();
    let (a, b, c) = (pts[0], pts[n / 3], pts[(2 * n) / 3]);
    let ab = b - a;
    let ac = c - a;
    let normal = ab.cross(ac);
    let nn = normal.dot(normal);
    if nn <= 1e-18 * ab.dot(ab) * ac.dot(ac) {
        return None;
    }
    // Centre du cercle circonscrit.
    let center =
        a + (normal.cross(ab) * ac.dot(ac) + ac.cross(normal) * ab.dot(ab)) * (1.0 / (2.0 * nn));
    let axis = normal.normalized()?;
    let mut radius: f64 = 0.0;
    for p in pts {
        radius = radius.max(p.distance(center));
    }
    let ok = pts.iter().all(|p| {
        ((p.distance(center) - radius).abs() <= tol) && (*p - center).dot(axis).abs() <= tol
    });
    ok.then_some((center, axis, radius))
}

fn polyline_prims(pts: &[Point3]) -> Vec<Prim> {
    if pts.len() == 1 {
        return vec![Prim::Point(pts[0])];
    }
    pts.windows(2).map(|w| Prim::Seg(w[0], w[1])).collect()
}

/// Edge measures from its polyline.
fn edge_element(name: &str, body: &str, points: &[Point3], closed: bool, length: f64) -> Resolved {
    let mut info = ElementMeasure {
        name: name.to_string(),
        body: body.to_string(),
        kind: "edge".into(),
        shape: "curve".into(),
        length_mm: Some(length),
        ..ElementMeasure::default()
    };
    let mut line = None;
    let mut circle = None;
    let first = points.first().copied().unwrap_or(Point3::ORIGIN);
    let last = points.last().copied().unwrap_or(first);
    let chord = last - first;
    let straight = !closed
        && chord.length() > 1e-9
        && points
            .iter()
            .all(|p| (*p - first).cross(chord).length() <= 1e-6 * chord.length().max(1.0));
    if straight {
        let d = canonical(chord.normalized().unwrap_or(Vec3::X));
        info.shape = "line".into();
        info.direction = Some(varr(d));
        line = Some(d);
    } else if let Some((c, axis, r)) = fit_circle(points, 0.02_f64.max(1e-3 * length)) {
        info.shape = if closed { "circle" } else { "arc" }.into();
        info.radius_mm = Some(r);
        info.diameter_mm = Some(2.0 * r);
        info.center = Some(arr(c));
        let axis = canonical(axis);
        info.direction = Some(varr(axis));
        circle = Some((c, axis));
    }
    Resolved {
        info,
        prims: polyline_prims(points),
        line,
        plane: None,
        circle,
    }
}

/// Face measures from its triangles.
fn face_element(name: &str, body: &str, sh: &BuiltShape, id: &TopoId) -> Option<Resolved> {
    let mesh = sh.solid.mesh();
    let fidx: Vec<u32> = mesh
        .faces
        .iter()
        .enumerate()
        .filter(|(_, f)| *f == id)
        .map(|(i, _)| i as u32)
        .collect();
    if fidx.is_empty() {
        return None;
    }
    let mut prims = Vec::new();
    let mut area = 0.0;
    let mut normals: Vec<Vec3> = Vec::new();
    for (t, tri) in mesh.triangles.iter().enumerate() {
        if !fidx.contains(&mesh.face_ids[t]) {
            continue;
        }
        let [a, b, c] = tri.map(|i| mesh.positions[i as usize]);
        let n = (b - a).cross(c - a);
        area += 0.5 * n.length();
        if let Some(u) = n.normalized() {
            normals.push(u);
        }
        prims.push(Prim::Tri(a, b, c));
    }
    let mut info = ElementMeasure {
        name: name.to_string(),
        body: body.to_string(),
        kind: "face".into(),
        shape: "surface".into(),
        area_mm2: Some(area),
        ..ElementMeasure::default()
    };
    let mut plane = None;
    let mut circle = None;
    let planar = normals
        .first()
        .is_some_and(|n0| normals.iter().all(|n| n.dot(*n0) >= 1.0 - 1e-9));
    if planar {
        let n = normals[0];
        info.shape = "plane".into();
        info.direction = Some(varr(n));
        plane = Some(n);
    } else if let Ok(g) = crate::thread_feature::analyse_face(sh, std::slice::from_ref(id))
        && g.fit_error <= 0.05_f64.max(0.01 * g.radius(0.5 * (g.s_min + g.s_max)).abs())
    {
        let mid = 0.5 * (g.s_min + g.s_max);
        let r = g.radius(mid);
        info.shape = if g.k.abs() <= 1e-6 {
            "cylinder"
        } else {
            "cone"
        }
        .into();
        info.radius_mm = Some(r);
        info.diameter_mm = Some(2.0 * r);
        let c = g.origin + g.axis * mid;
        info.center = Some(arr(c));
        info.direction = Some(varr(g.axis));
        circle = Some((c, g.axis));
    }
    Some(Resolved {
        info,
        prims,
        line: None,
        plane,
        circle,
    })
}

/// Bodies with their tip shapes, in the order of the document.
fn body_shapes(s: &mut Session) -> Result<Vec<(String, Arc<BuiltShape>)>, OpError> {
    recompute(s);
    let list = bodies(&s.doc);
    if list.is_empty() {
        return Err(fail("the part has no body yet"));
    }
    let mut out = Vec::new();
    for b in list {
        if let Some(id) = b.tip_id()
            && let Ok(sh) = shape(s, id)
        {
            out.push((b.name.clone(), sh));
        }
    }
    Ok(out)
}

fn unknown(text: &str) -> Fault {
    Fault::new(
        codes::MEASURE_UNKNOWN_ELEMENT,
        format!(
            "`{text}` is not a body, face, edge or vertex of the part (give a name shown by \
             design.face.list or the 3D view, or a point [x, y, z])"
        ),
    )
    .with("element", text)
}

fn resolve(
    arg: &ElementArg,
    body: Option<&str>,
    shapes: &[(String, Arc<BuiltShape>)],
) -> Result<Resolved, Fault> {
    let text = match arg {
        ElementArg::Point(p) => {
            let p = Point3::new(p[0], p[1], p[2]);
            return Ok(Resolved {
                info: ElementMeasure {
                    kind: "point".into(),
                    shape: "point".into(),
                    position: Some(arr(p)),
                    ..ElementMeasure::default()
                },
                prims: vec![Prim::Point(p)],
                line: None,
                plane: None,
                circle: None,
            });
        }
        ElementArg::Name(t) => t.trim(),
    };
    let candidates: Vec<&(String, Arc<BuiltShape>)> = shapes
        .iter()
        .filter(|(n, _)| body.is_none_or(|b| b == n))
        .collect();
    // Corps entier.
    if let Some((name, sh)) = candidates.iter().find(|(n, _)| n == text) {
        let mesh = sh.solid.mesh();
        let prims = mesh
            .triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
                Prim::Tri(a, b, c)
            })
            .collect();
        return Ok(Resolved {
            info: ElementMeasure {
                name: name.clone(),
                body: name.clone(),
                kind: "body".into(),
                shape: "solid".into(),
                area_mm2: Some(sh.unit_mass.area),
                volume_mm3: Some(sh.unit_mass.volume),
                ..ElementMeasure::default()
            },
            prims,
            line: None,
            plane: None,
            circle: None,
        });
    }
    if let Ok(id) = text.parse::<TopoId>() {
        for (name, sh) in &candidates {
            if let Some(r) = face_element(text, name, sh, &id) {
                return Ok(r);
            }
        }
    } else if let Ok(id) = text.parse::<EdgeId>() {
        for (name, sh) in &candidates {
            let topo = sh.solid.topology();
            let found = topo.find_edges(&id);
            if let Some(e) = found.first() {
                let d = &e.descriptor;
                return Ok(edge_element(text, name, &d.points, d.closed, d.length));
            }
        }
    } else if let Ok(id) = text.parse::<VertexId>() {
        for (name, sh) in &candidates {
            let topo = sh.solid.topology();
            if let Some(v) = topo.vertices.iter().find(|v| v.descriptor.id == id) {
                let p = v.descriptor.position;
                return Ok(Resolved {
                    info: ElementMeasure {
                        name: text.to_string(),
                        body: name.clone(),
                        kind: "vertex".into(),
                        shape: "point".into(),
                        position: Some(arr(p)),
                        ..ElementMeasure::default()
                    },
                    prims: vec![Prim::Point(p)],
                    line: None,
                    plane: None,
                    circle: None,
                });
            }
        }
    }
    Err(unknown(text))
}

/// Acute angle (degrees) between two directions seen as lines.
fn line_angle(u: Vec3, v: Vec3) -> f64 {
    let c = u.dot(v).abs().min(1.0);
    c.acos().to_degrees()
}

/// Measures one or two elements of the document of a session (see the module
/// documentation).
pub fn measure(s: &mut Session, p: &MeasureParams) -> Result<MeasureResult, OpError> {
    let shapes = body_shapes(s)?;
    measure_shapes(&shapes, p).map_err(fail)
}

/// Measures one or two elements of the given bodies (name, tip shape) — used by the
/// interface with the shapes it already shows.
pub fn measure_shapes(
    shapes: &[(String, Arc<BuiltShape>)],
    p: &MeasureParams,
) -> Result<MeasureResult, Fault> {
    let a = resolve(&p.a, p.body_a.as_deref(), shapes)?;
    let Some(b_arg) = &p.b else {
        return Ok(MeasureResult {
            a: a.info,
            b: None,
            distance_mm: None,
            points: None,
            delta: None,
            angle_deg: None,
            center_distance_mm: None,
        });
    };
    let b = resolve(b_arg, p.body_b.as_deref(), shapes)?;
    let (distance_mm, points, delta) = match min_distance(&a.prims, &b.prims) {
        Some((d, pa, pb)) => (Some(d), Some([arr(pa), arr(pb)]), Some(varr(pb - pa))),
        None => (None, None, None),
    };
    let angle_deg = match (a.line, a.plane, b.line, b.plane) {
        (Some(u), _, Some(v), _) | (_, Some(u), _, Some(v)) => Some(line_angle(u, v)),
        // Arête et face : angle entre la droite et le plan.
        (Some(u), _, _, Some(n)) | (_, Some(n), Some(u), _) => Some(90.0 - line_angle(u, n)),
        _ => None,
    };
    let center_distance_mm = match (a.circle, b.circle) {
        (Some((ca, ua)), Some((cb, _))) => {
            let d = cb - ca;
            // Axes parallèles (cylindres, cercles coaxiaux…) : distance entre les axes.
            Some(
                if b.circle
                    .is_some_and(|(_, ub)| ub.cross(ua).length() <= 1e-6)
                {
                    (d - ua * d.dot(ua)).length()
                } else {
                    d.length()
                },
            )
        }
        _ => None,
    };
    Ok(MeasureResult {
        a: a.info,
        b: Some(b.info),
        distance_mm,
        points,
        delta,
        angle_deg,
        center_distance_mm,
    })
}

/// Registers `design.measure`.
pub(crate) fn register(r: &mut gustave_api::Registry) {
    use gustave_api::{Risk, TypedOp};
    use serde_json::json;
    r.register(TypedOp::new(
        "design.measure",
        "Measure",
        "Measures one or two elements of the bodies, without changing the document. \
         Elements are body names, persistent face / edge / vertex names (design.face.list, \
         the 3D view) or points [x, y, z]. One element: length of an edge, area of a face \
         or body, radius and diameter of a circular edge or a cylindrical face, direction \
         of a straight edge or normal of a planar face, volume of a body. Two elements: \
         minimum distance with the two closest points and its x/y/z components, angle \
         between straight edges / planar faces (0–90°), distance between the centres or \
         axes of circular elements.",
        Risk::Read,
        vec![
            (
                "Thickness of a plate",
                json!({"a": "Plaque/start", "b": "Plaque/end"}),
            ),
            (
                "Diameter of a hole",
                json!({"a": "Plaque/in1(Hole1/hole[0])"}),
            ),
            (
                "Distance from the origin",
                json!({"a": [0, 0, 0], "b": "Plaque"}),
            ),
        ],
        |s, p: MeasureParams| measure(s, &p),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64, z: f64) -> Point3 {
        Point3::new(x, y, z)
    }

    #[test]
    fn primitive_distances() {
        let t = Prim::Tri(p(0.0, 0.0, 0.0), p(10.0, 0.0, 0.0), p(0.0, 10.0, 0.0));
        let (a, b) = closest(&Prim::Point(p(2.0, 2.0, 5.0)), &t);
        assert_eq!((a, b), (p(2.0, 2.0, 5.0), p(2.0, 2.0, 0.0)));
        let (a, b) = closest(&Prim::Seg(p(-5.0, 3.0, 1.0), p(5.0, 3.0, 1.0)), &t);
        assert!((a.distance(b) - 1.0).abs() < 1e-12, "{a:?} {b:?}");
        // Segment qui traverse le triangle.
        let (a, b) = closest(&Prim::Seg(p(1.0, 1.0, -1.0), p(1.0, 1.0, 1.0)), &t);
        assert_eq!(a.distance(b), 0.0);
        // Deux triangles parallèles à 3 mm.
        let u = Prim::Tri(p(0.0, 0.0, 3.0), p(10.0, 0.0, 3.0), p(0.0, 10.0, 3.0));
        let (a, b) = closest(&t, &u);
        assert!((a.distance(b) - 3.0).abs() < 1e-12);
        let (a, b) = closest_segments(
            p(0.0, 0.0, 0.0),
            p(1.0, 0.0, 0.0),
            p(0.5, 1.0, 2.0),
            p(0.5, -1.0, 2.0),
        );
        assert_eq!((a, b), (p(0.5, 0.0, 0.0), p(0.5, 0.0, 2.0)));
    }

    #[test]
    fn circles_are_fitted() {
        let pts: Vec<Point3> = (0..=24)
            .map(|i| {
                let a = std::f64::consts::TAU * f64::from(i) / 24.0;
                p(5.0 + 3.0 * a.cos(), 2.0, 1.0 + 3.0 * a.sin())
            })
            .collect();
        let (c, axis, r) = fit_circle(&pts, 1e-6).expect("circle");
        assert!(c.distance(p(5.0, 2.0, 1.0)) < 1e-9);
        assert!((r - 3.0).abs() < 1e-9);
        assert!(axis.cross(Vec3::Y).length() < 1e-9);
        let line = [p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0), p(2.0, 0.0, 0.0)];
        assert!(fit_circle(&line, 1e-6).is_none());
    }
}
