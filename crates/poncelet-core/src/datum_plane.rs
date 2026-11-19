//! Construction planes: the complete plane builder (lot M1 of review doc 19, ADR-0034).
//!
//! Conception (français) : `design.plane` gardait trois méthodes (décalage, trois points,
//! angle autour d'un axe de base). Ce module ajoute les constructions demandées par le
//! mainteneur (2026-10-27) sans changer la nature de l'objet : un plan reste une fonction
//! paramétrique ordinaire du document, recalculée à chaque reconstruction depuis des
//! références persistantes (faces, arêtes, sommets, esquisses, objets de construction),
//! qui passe « à réparer » quand une référence disparaît.
//!
//! Méthodes ajoutées (propriété `method`) :
//! - `tangent` : tangent à une face cylindrique ou conique (`face` + `support`) ou à un
//!   arc / cercle d'esquisse (`sketch` + `curve`), le long de la génératrice repérée par
//!   un point (`point`) ou un angle (`angle`) ; sans l'un ni l'autre, au milieu de la
//!   face partielle ou de l'arc (angle 0 pour une révolution complète) ;
//! - `edge_point` : contient une arête rectiligne (`edge` + `edge_support`) ou un axe
//!   (`axis`) et passe par un point (`point`) ;
//! - `midplane` : à mi-chemin entre deux faces planes (`face` / `face2`) ou plans
//!   (`base` / `base2`) ; parallèles, le plan médian ; sécants, le plan bissecteur ;
//! - `normal_to_curve` : perpendiculaire à une courbe (arête `edge` ou courbe
//!   d'esquisse `sketch` + `curve`) au point le plus proche de `point`, ou à la fraction
//!   `ratio` de sa longueur (0 au début, 1 à la fin) ;
//! - `angle` accepte en plus une face plane (`face`) comme plan de départ et une arête
//!   rectiligne (`edge`) comme charnière : « à un angle d'une face autour d'une arête ».
//!
//! Points (`points` de `three_points`, `point` des autres méthodes) : `[x, y, z]` figé,
//! point de construction (référence), ou **référence typée** stockée en liste étiquetée
//! (ADR-0034) — `["sketch_point", @esquisse, id]` ou `["vertex", @corps, [sélection]]` —
//! pour que le plan suive l'esquisse ou le sommet et que la dépendance soit connue du
//! document (une liste porte ses références, `Value::referenced_ids`).

use crate::codes;
use crate::dressup::EdgeSelection;
use crate::feature::{Engine, quantity_prop};
use crate::placement::{
    Frame, WorldAxis, axis_value, face_frame, plane_value, point_value, resolve_edge,
    resolve_faces, selections_at, support_of,
};
use gustave_document::{EvalContext, Fault, Object, ObjectId, Value};
use gustave_units::Dimension;
use kernel_api::gustave_math::{Point3, Transform3, Vec3};
use std::f64::consts::TAU;

/// Tag of a sketch point reference stored in a list (`["sketch_point", @sketch, id]`).
pub const SKETCH_POINT_TAG: &str = "sketch_point";
/// Tag of a vertex reference stored in a list (`["vertex", @body, [selection]]`).
pub const VERTEX_TAG: &str = "vertex";

/// Methods of `design.plane`, in the order of the dialog.
pub const PLANE_METHODS: &[&str] = &[
    "offset",
    "three_points",
    "angle",
    "tangent",
    "edge_point",
    "midplane",
    "normal_to_curve",
];

/// `plane.invalid_reference` fault: the references do not define a plane.
pub(crate) fn invalid(o: &Object, method: &str, reason: &str, message: String) -> Fault {
    Fault::new(codes::PLANE_INVALID_REFERENCE, message)
        .with("feature", o.name.as_str())
        .with("method", method)
        .with("reason", reason)
}

fn missing(o: &Object, key: &str, what: &str) -> Fault {
    Fault::new(
        gustave_document::codes::OBJECT_MISSING_PROPERTY,
        format!("`{}`: missing `{key}` ({what})", o.name),
    )
    .with("object", o.name.as_str())
    .with("key", key)
}

fn sign_normalised(v: Vec3) -> Vec3 {
    let big = [v.x, v.y, v.z]
        .into_iter()
        .fold(0.0f64, |m, c| if c.abs() > m.abs() + 1e-12 { c } else { m });
    if big < 0.0 { -v } else { v }
}

// ------------------------------------------------------------------------ points

/// Position of a point value: `[x, y, z]`, a construction point, or a tagged sketch
/// point / vertex reference (see the module documentation).
pub(crate) fn point_ref_value(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
    key: &str,
    v: &Value,
) -> Result<Point3, Fault> {
    let Value::List(items) = v else {
        return point_value(ctx, key, v).map_err(Fault::from);
    };
    match items.as_slice() {
        [Value::Text(tag), Value::Ref(sk), Value::Int(id)] if tag == SKETCH_POINT_TAG => {
            let id = u32::try_from(*id).map_err(|e| e.to_string())?;
            crate::datum::sketch_point_at(ctx, o, key, *sk, id)
        }
        [Value::Text(tag), Value::Ref(body), sel] if tag == VERTEX_TAG => {
            let sels: Vec<EdgeSelection> = match sel {
                Value::Json(j) => serde_json::from_value(j.clone())
                    .map_err(|e| format!("`{key}`: unreadable vertex reference: {e}"))?,
                _ => return Err(format!("`{key}`: unreadable vertex reference").into()),
            };
            let sel = sels.first().ok_or("empty vertex reference")?;
            let shape = engine.shape_of(ctx, *body, 0)?;
            crate::datum::resolve_vertex(&shape, sel)
                .map(|(_, p)| p)
                .map_err(|e| e.fault(&o.name, Some(key)))
        }
        _ => point_value(ctx, key, v).map_err(Fault::from),
    }
}

fn point_prop(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
    key: &str,
) -> Result<Option<Point3>, Fault> {
    o.props
        .get(key)
        .map(|v| point_ref_value(engine, ctx, o, key, v))
        .transpose()
}

/// Plane through three points (method `three_points`).
pub(crate) fn three_points(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
) -> Result<Frame, Fault> {
    let pts = match o.props.get("points") {
        Some(Value::List(l)) if l.len() == 3 => l,
        Some(Value::List(l)) => {
            return Err(format!("`points` must hold 3 points, got {}", l.len()).into());
        }
        _ => return Err(missing(o, "points", "three points")),
    };
    let p: Vec<Point3> = pts
        .iter()
        .map(|v| point_ref_value(engine, ctx, o, "points", v))
        .collect::<Result<_, _>>()?;
    let n = (p[1] - p[0]).cross(p[2] - p[0]);
    if n.length() < 1e-9 * (1.0 + (p[1] - p[0]).length() * (p[2] - p[0]).length()) {
        return Err(invalid(
            o,
            "three_points",
            "aligned",
            "the three points are aligned: they do not define a plane".into(),
        ));
    }
    Frame::canonical(p[0], n).ok_or_else(|| "the three points do not define a plane".into())
}

// ------------------------------------------------------------------------- lines

/// Straight edge stored under `key` (body `edge_support`, else `support`).
fn straight_edge(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
    method: &str,
    key: &str,
) -> Result<WorldAxis, Fault> {
    let pts = edge_points(engine, ctx, o, key)?;
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let d = (b - a).normalized().ok_or_else(|| {
        invalid(
            o,
            method,
            "curved_edge",
            "the edge is closed: it has no direction".into(),
        )
    })?;
    for p in &pts {
        let v = *p - a;
        if (v - d * v.dot(d)).length() > 1e-6 * (1.0 + (b - a).length()) {
            return Err(invalid(
                o,
                method,
                "curved_edge",
                "the edge is not straight (pick a straight edge or an axis)".into(),
            ));
        }
    }
    Ok(WorldAxis {
        origin: a,
        direction: d,
    })
}

fn edge_support(o: &Object) -> Option<ObjectId> {
    match o.props.get("edge_support") {
        Some(Value::Ref(id)) => Some(*id),
        _ => support_of(o),
    }
}

/// Polyline of the edge stored under `key`.
fn edge_points(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
    key: &str,
) -> Result<Vec<Point3>, Fault> {
    let sels = selections_at(o, key)?;
    let sel = sels.first().ok_or_else(|| missing(o, key, "an edge"))?;
    let body = edge_support(o).ok_or("missing `edge_support` (the body holding the edge)")?;
    let shape = engine.shape_of(ctx, body, 0)?;
    let ids = resolve_edge(&shape, sel).map_err(|e| e.fault(&o.name, Some(key)))?;
    let topo = shape.solid.topology();
    let e = ids
        .first()
        .and_then(|id| topo.edges.iter().find(|e| &e.descriptor.id == id))
        .ok_or("the edge no longer exists")?;
    let pts = e.descriptor.points.clone();
    if pts.len() < 2 {
        return Err("the edge has no length".into());
    }
    Ok(pts)
}

/// The line of `edge_point` and `angle`: a straight edge (`edge`) or an axis (`axis`).
fn line_of(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
    method: &str,
) -> Result<WorldAxis, Fault> {
    if o.props.contains_key("edge") {
        return straight_edge(engine, ctx, o, method, "edge");
    }
    match o.props.get("axis") {
        Some(v) => Ok(axis_value(ctx, "axis", v)?),
        None => Err(missing(o, "axis", "an axis or a straight edge")),
    }
}

// ------------------------------------------------------------------------ angle

/// Plane containing an axis or straight edge, turned by `angle` from a base plane or a
/// planar face (method `angle`).
pub(crate) fn angle(engine: &Engine, ctx: &EvalContext<'_>, o: &Object) -> Result<Frame, Fault> {
    let base = if o.props.contains_key("face") {
        let support = support_of(o).ok_or("missing `support` (the body holding the face)")?;
        face_frame(engine, ctx, o, "face", support, 0)?
    } else {
        match o.props.get("base") {
            Some(v) => plane_value(ctx, "base", v)?,
            None => return Err(missing(o, "base", "a base plane or a planar face")),
        }
    };
    let axis = line_of(engine, ctx, o, "angle")?;
    if axis.direction.dot(base.normal).abs() > 1e-6 {
        return Err(invalid(
            o,
            "angle",
            "not_parallel",
            "the axis must be parallel to the base plane".into(),
        ));
    }
    let a = quantity_prop(ctx, o, "angle", Dimension::ANGLE, "30 deg", false)?
        .ok_or_else(|| missing(o, "angle", "e.g. `30 deg`"))?;
    let n = Transform3::rotation(axis.direction, a).apply_vec(base.normal);
    Frame::canonical(axis.origin, n).ok_or_else(|| "degenerate plane".into())
}

// --------------------------------------------------------------------- edge_point

/// Plane containing a straight edge or an axis and passing through a point.
pub(crate) fn edge_point(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
) -> Result<Frame, Fault> {
    let line = line_of(engine, ctx, o, "edge_point")?;
    let p = point_prop(engine, ctx, o, "point")?
        .ok_or_else(|| missing(o, "point", "a point off the edge"))?;
    let v = p - line.origin;
    let n = line.direction.cross(v);
    if n.length() < 1e-9 * (1.0 + v.length()) {
        return Err(invalid(
            o,
            "edge_point",
            "on_line",
            "the point lies on the edge (or the axis): it does not define a plane".into(),
        ));
    }
    Frame::canonical(p, n).ok_or_else(|| "degenerate plane".into())
}

// ----------------------------------------------------------------------- midplane

fn side_frame(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
    face: &str,
    support: &str,
    base: &str,
) -> Result<Frame, Fault> {
    if o.props.contains_key(face) {
        let body = match o.props.get(support) {
            Some(Value::Ref(id)) => *id,
            _ => return Err(format!("missing `{support}` (the body holding `{face}`)").into()),
        };
        return face_frame(engine, ctx, o, face, body, 0);
    }
    match o.props.get(base) {
        Some(v) => Ok(plane_value(ctx, base, v)?),
        None => Err(missing(o, face, "a planar face or a plane")),
    }
}

/// Plane halfway between two planar faces or planes: the mid plane of parallel ones,
/// the bisector of secant ones (the one between two faces looking away from each other,
/// i.e. inside the material of a wedge).
pub(crate) fn midplane(engine: &Engine, ctx: &EvalContext<'_>, o: &Object) -> Result<Frame, Fault> {
    let a = side_frame(engine, ctx, o, "face", "support", "base")?;
    let b = side_frame(engine, ctx, o, "face2", "support2", "base2")?;
    // Points p equidistant (signed) from both: n1·(p − o1) = s n2·(p − o2), s = +1 for
    // faces looking away from each other (two sides of a plate), −1 otherwise.
    let s = if a.normal.dot(b.normal) <= 0.0 {
        1.0
    } else {
        -1.0
    };
    let m = a.normal - b.normal * s;
    let c = a.normal.dot(a.origin.to_vec()) - s * b.normal.dot(b.origin.to_vec());
    let len = m.length();
    if len < 1e-9 {
        // Même plan, même sens : le plan lui-même.
        return Ok(a);
    }
    // Plan n·p = c. Côtés parallèles : normale du premier vers le second (dessous puis
    // dessus : vers le haut) ; sécants : dans le sens du premier côté.
    let parallel = a.normal.dot(b.normal).abs() > 1.0 - 1e-9;
    let toward = if parallel {
        let d = b.origin - a.origin;
        let along = a.normal * d.dot(a.normal);
        if along.length() > 1e-9 {
            along
        } else {
            a.normal
        }
    } else {
        a.normal
    };
    let (n, c) = if m.dot(toward) < 0.0 {
        (m * (-1.0 / len), -c / len)
    } else {
        (m * (1.0 / len), c / len)
    };
    Frame::canonical(Point3::ORIGIN + n * c, n).ok_or_else(|| "degenerate plane".into())
}

// ------------------------------------------------------------------------ curves

/// A curve in the part: a polyline (edge, sketch line) or a circular arc.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Curve3 {
    /// Polyline (at least two points).
    Poly(Vec<Point3>),
    /// Arc of centre `center` in the plane (`x`, `y`), radius `r`, from angle `a0`
    /// counter-clockwise by `sweep` (2π for a circle).
    Arc {
        center: Point3,
        x: Vec3,
        y: Vec3,
        r: f64,
        a0: f64,
        sweep: f64,
    },
}

impl Curve3 {
    fn arc_point(center: Point3, x: Vec3, y: Vec3, r: f64, a: f64) -> (Point3, Vec3) {
        let (s, c) = a.sin_cos();
        (center + (x * c + y * s) * r, x * -s + y * c)
    }

    fn length(&self) -> f64 {
        match self {
            Curve3::Poly(p) => p.windows(2).map(|w| (w[1] - w[0]).length()).sum(),
            Curve3::Arc { r, sweep, .. } => r * sweep,
        }
    }

    /// Point and unit tangent at the fraction `t` (0..1) of the length.
    fn at_ratio(&self, t: f64) -> Option<(Point3, Vec3)> {
        let t = t.clamp(0.0, 1.0);
        match self {
            Curve3::Arc {
                center,
                x,
                y,
                r,
                a0,
                sweep,
            } => Some(Self::arc_point(*center, *x, *y, *r, a0 + t * sweep)),
            Curve3::Poly(p) => {
                let total = self.length();
                let mut left = t * total;
                for w in p.windows(2) {
                    let d = w[1] - w[0];
                    let l = d.length();
                    if l <= 0.0 {
                        continue;
                    }
                    if left <= l + 1e-12 {
                        return Some((w[0] + d * (left.min(l) / l), d * (1.0 / l)));
                    }
                    left -= l;
                }
                let w = p.windows(2).rev().find(|w| (w[1] - w[0]).length() > 0.0)?;
                Some((w[1], (w[1] - w[0]).normalized()?))
            }
        }
    }

    /// Point of the curve nearest to `q`, with the unit tangent there.
    fn nearest(&self, q: Point3) -> Option<(Point3, Vec3)> {
        match self {
            Curve3::Arc {
                center,
                x,
                y,
                r,
                a0,
                sweep,
            } => {
                let v = q - *center;
                let a = v.dot(*y).atan2(v.dot(*x));
                let rel = (a - a0).rem_euclid(TAU);
                let rel = if rel <= *sweep {
                    rel
                } else if rel - sweep < TAU - rel {
                    *sweep
                } else {
                    0.0
                };
                Some(Self::arc_point(*center, *x, *y, *r, a0 + rel))
            }
            Curve3::Poly(p) => {
                let mut best: Option<(f64, Point3, Vec3)> = None;
                for w in p.windows(2) {
                    let d = w[1] - w[0];
                    let l2 = d.dot(d);
                    if l2 <= 0.0 {
                        continue;
                    }
                    let s = ((q - w[0]).dot(d) / l2).clamp(0.0, 1.0);
                    let at = w[0] + d * s;
                    let dist = (q - at).length();
                    if best.as_ref().is_none_or(|b| dist < b.0 - 1e-12) {
                        best = Some((dist, at, d * (1.0 / l2.sqrt())));
                    }
                }
                best.map(|(_, p, t)| (p, t))
            }
        }
    }
}

/// Frame of the sketch `sk` in the part (its own support, `XY` otherwise), as for
/// sketch points.
pub(crate) fn sketch_frame_of(ctx: &EvalContext<'_>, sk: ObjectId) -> Result<Frame, Fault> {
    Ok(match ctx.output(sk, "frame") {
        Some(Value::Json(j)) => Frame::from_json(j).ok_or("unreadable sketch frame")?,
        _ => Frame::base(crate::profile::SketchPlane::XY, 0.0),
    })
}

/// Curve `curve` (entity id) of the sketch `sketch`, in the part.
fn sketch_curve(ctx: &EvalContext<'_>, o: &Object) -> Result<Curve3, Fault> {
    let Some(Value::Ref(sk)) = o.props.get("sketch") else {
        return Err(missing(o, "sketch", "the sketch holding the curve"));
    };
    let id = match o.props.get("curve") {
        Some(Value::Int(i)) if *i >= 0 => u32::try_from(*i).map_err(|e| e.to_string())?,
        _ => return Err(missing(o, "curve", "a curve of the sketch, e.g. `E3`")),
    };
    let sk_name = ctx
        .doc()
        .get(*sk)
        .map(|x| x.name.clone())
        .ok_or("the sketch no longer exists")?;
    let solved: gustave_sketch::Sketch = match ctx.output(*sk, "solved") {
        Some(Value::Json(j)) => serde_json::from_value(j.clone())
            .map_err(|e| format!("sketch `{sk_name}` is unreadable: {e}"))?,
        _ => return Err(format!("sketch `{sk_name}` has no solution").into()),
    };
    let lost = || {
        Fault::new(
            codes::NEEDS_REPAIR,
            format!("needs repair: curve E{id} of sketch `{sk_name}` no longer exists"),
        )
        .with("feature", o.name.as_str())
        .with("key", "curve")
        .with("select", "curve")
        .with("id", format!("E{id}"))
        .with("sketch", sk_name.as_str())
    };
    use gustave_sketch::{ArcId, CircleId, EntityId, EntityKind, LineId};
    let eid = EntityId(id);
    let e = solved.entity(eid).ok_or_else(lost)?;
    let f = sketch_frame_of(ctx, *sk)?;
    let t = f.transform();
    let p3 = |p: gustave_math::Point2| t.apply_point(Point3::new(p.x, p.y, 0.0));
    Ok(match e.kind {
        EntityKind::Line { .. } => {
            let (a, b) = solved.line(LineId(eid)).map_err(|_| lost())?;
            Curve3::Poly(vec![p3(a), p3(b)])
        }
        EntityKind::Circle { .. } => {
            let (c, r) = solved.circle(CircleId(eid)).map_err(|_| lost())?;
            Curve3::Arc {
                center: p3(c),
                x: f.x,
                y: f.y,
                r,
                a0: 0.0,
                sweep: TAU,
            }
        }
        EntityKind::Arc { .. } => {
            let g = solved.arc(ArcId(eid)).map_err(|_| lost())?;
            Curve3::Arc {
                center: p3(g.center),
                x: f.x,
                y: f.y,
                r: g.radius,
                a0: g.start_angle,
                sweep: g.sweep,
            }
        }
        EntityKind::Point { .. } => {
            return Err(invalid(
                o,
                "normal_to_curve",
                "not_a_curve",
                format!("E{id} of sketch `{sk_name}` is a point, not a curve"),
            ));
        }
    })
}

/// Plane perpendicular to a curve (edge or sketch curve) at a point.
pub(crate) fn normal_to_curve(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
) -> Result<Frame, Fault> {
    let curve = if o.props.contains_key("edge") {
        Curve3::Poly(edge_points(engine, ctx, o, "edge")?)
    } else {
        sketch_curve(ctx, o)?
    };
    if curve.length() <= 1e-9 {
        return Err(invalid(
            o,
            "normal_to_curve",
            "zero_length",
            "the curve has no length".into(),
        ));
    }
    let at = match point_prop(engine, ctx, o, "point")? {
        Some(q) => curve.nearest(q),
        None => {
            let t = quantity_prop(ctx, o, "ratio", Dimension::NONE, "0.5", true)?.unwrap_or(0.0);
            if !(0.0..=1.0).contains(&t) {
                return Err(Fault::new(
                    codes::PLANE_INVALID_REFERENCE,
                    format!("`ratio` must lie between 0 and 1, got {t}"),
                )
                .with("feature", o.name.as_str())
                .with("method", "normal_to_curve")
                .with("reason", "ratio")
                .with("key", "ratio"));
            }
            curve.at_ratio(t)
        }
    };
    let (p, tangent) = at.ok_or("the curve has no length")?;
    Frame::canonical(p, tangent).ok_or_else(|| "degenerate plane".into())
}

// ------------------------------------------------------------------------ tangent

/// Cylinder or cone fitted on a (possibly partial) round face.
struct Round {
    origin: Point3,
    /// Unit axis (sign normalised).
    axis: Vec3,
    /// Radius at axial coordinate 0 (from `origin`).
    r0: f64,
    /// Radius change per unit axial length (0 for a cylinder).
    k: f64,
    /// Middle of the axial extent of the face.
    s_mid: f64,
    /// Area-weighted mean radial direction (short for a full revolution).
    mean_radial: Vec3,
}

fn round_face(shape: &crate::BuiltShape, ids: &[kernel_api::TopoId]) -> Result<Round, String> {
    // Cylindre (même partiel : congé, demi-rond) d'abord, puis cône complet.
    let (origin, axis, cone) = match crate::datum::cylinder_axis(shape, ids) {
        Ok(a) => (a.origin, sign_normalised(a.direction), None),
        Err(_) => {
            let g = crate::thread_feature::analyse_face(shape, ids)?;
            (g.origin, sign_normalised(g.axis), Some(g))
        }
    };
    let mesh = shape.solid.mesh();
    let fidx: Vec<u32> = ids
        .iter()
        .filter_map(|id| mesh.faces.iter().position(|f| f == id).map(|i| i as u32))
        .collect();
    let mut verts: Vec<u32> = Vec::new();
    let mut mean = Vec3::ZERO;
    for (t, f) in mesh.face_ids.iter().enumerate() {
        if !fidx.contains(f) {
            continue;
        }
        let [a, b, c] = mesh.triangle(t);
        let area = 0.5 * (b - a).cross(c - a).length();
        let cen = Point3::ORIGIN + (a.to_vec() + b.to_vec() + c.to_vec()) * (1.0 / 3.0);
        let q = cen - origin;
        if let Some(r) = (q - axis * q.dot(axis)).normalized() {
            mean += r * area;
        }
        verts.extend(mesh.triangles[t]);
    }
    verts.sort_unstable();
    verts.dedup();
    if verts.is_empty() {
        return Err("the face has no triangles".into());
    }
    let pts: Vec<(f64, f64)> = verts
        .iter()
        .map(|i| {
            let q = mesh.positions[*i as usize] - origin;
            let s = q.dot(axis);
            (s, (q - axis * s).length())
        })
        .collect();
    let n = pts.len() as f64;
    let ms = pts.iter().map(|p| p.0).sum::<f64>() / n;
    let mr = pts.iter().map(|p| p.1).sum::<f64>() / n;
    let (r0, k) = match cone {
        None => (mr, 0.0),
        Some(_) => {
            let sxx: f64 = pts.iter().map(|p| (p.0 - ms).powi(2)).sum();
            let sxy: f64 = pts.iter().map(|p| (p.0 - ms) * (p.1 - mr)).sum();
            let k = if sxx > 1e-12 { sxy / sxx } else { 0.0 };
            (mr - k * ms, k)
        }
    };
    let (lo, hi) = pts
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
            (a.min(p.0), b.max(p.0))
        });
    let total: f64 = (0..mesh.triangles.len())
        .filter(|t| fidx.contains(&mesh.face_ids[*t]))
        .map(|t| {
            let [a, b, c] = mesh.triangle(t);
            0.5 * (b - a).cross(c - a).length()
        })
        .sum();
    Ok(Round {
        origin,
        axis,
        r0,
        k,
        s_mid: 0.5 * (lo + hi),
        mean_radial: if total > 0.0 {
            mean * (1.0 / total)
        } else {
            Vec3::ZERO
        },
    })
}

/// Unit radial direction of the generator: from a reference point, an angle about the
/// axis (from `x0`, counter-clockwise about `axis`), else `fallback`, else `x0`.
#[allow(clippy::too_many_arguments)]
fn radial_direction(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
    center: Point3,
    axis: Vec3,
    x0: Vec3,
    fallback: Option<Vec3>,
) -> Result<Vec3, Fault> {
    if let Some(p) = point_prop(engine, ctx, o, "point")? {
        let q = p - center;
        return (q - axis * q.dot(axis)).normalized().ok_or_else(|| {
            invalid(
                o,
                "tangent",
                "on_axis",
                "the reference point lies on the axis: it gives no direction".into(),
            )
        });
    }
    if let Some(a) = quantity_prop(ctx, o, "angle", Dimension::ANGLE, "30 deg", false)? {
        return Ok(Transform3::rotation(axis, a).apply_vec(x0));
    }
    Ok(fallback.unwrap_or(x0))
}

/// Plane tangent to a cylindrical / conical face or to a sketch arc or circle.
pub(crate) fn tangent(engine: &Engine, ctx: &EvalContext<'_>, o: &Object) -> Result<Frame, Fault> {
    if o.props.contains_key("face") {
        let sels = selections_at(o, "face")?;
        let support = support_of(o).ok_or("missing `support` (the body holding the face)")?;
        let shape = engine.shape_of(ctx, support, 0)?;
        let faces = resolve_faces(&shape, &sels).map_err(|e| e.fault(&o.name, Some("face")))?;
        let ids: Vec<_> = faces.into_iter().flatten().collect();
        let face = sels.first().map(|s| s.id.clone()).unwrap_or_default();
        let r = round_face(&shape, &ids).map_err(|m| {
            invalid(
                o,
                "tangent",
                "not_round_face",
                format!("face `{face}` is neither cylindrical nor conical: {m}"),
            )
            .with("face", face.as_str())
        })?;
        let x0 = Frame::canonical(r.origin, r.axis)
            .ok_or("degenerate axis")?
            .x;
        let fallback = (r.mean_radial.length() > 0.2)
            .then(|| r.mean_radial.normalized())
            .flatten();
        let radial = radial_direction(engine, ctx, o, r.origin, r.axis, x0, fallback)?;
        let p = r.origin + r.axis * r.s_mid + radial * (r.r0 + r.k * r.s_mid);
        // Normale de la surface le long de la génératrice : radiale, inclinée par la
        // conicité (rayon r0 + k s : gradient de ρ − k s).
        let n = radial - r.axis * r.k;
        return Frame::canonical(p, n).ok_or_else(|| "degenerate plane".into());
    }
    if !o.props.contains_key("sketch") {
        return Err(missing(
            o,
            "face",
            "a cylindrical or conical face, or a sketch arc",
        ));
    }
    match sketch_curve(ctx, o)? {
        Curve3::Arc {
            center,
            x,
            y,
            r,
            a0,
            sweep,
        } => {
            let axis = x.cross(y);
            let mid = (sweep < TAU - 1e-9).then(|| {
                let (s, c) = (a0 + 0.5 * sweep).sin_cos();
                x * c + y * s
            });
            let radial = radial_direction(engine, ctx, o, center, axis, x, mid)?;
            Frame::canonical(center + radial * r, radial).ok_or_else(|| "degenerate plane".into())
        }
        Curve3::Poly(_) => Err(invalid(
            o,
            "tangent",
            "not_round_curve",
            "the sketch curve is a line: pick an arc or a circle".into(),
        )),
    }
}

/// Frame of the new methods (`None`: not one of them).
pub(crate) fn plane_of_method(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
    method: &str,
) -> Option<Result<Frame, Fault>> {
    Some(match method {
        "three_points" => three_points(engine, ctx, o),
        "angle" => angle(engine, ctx, o),
        "tangent" => tangent(engine, ctx, o),
        "edge_point" => edge_point(engine, ctx, o),
        "midplane" => midplane(engine, ctx, o),
        "normal_to_curve" => normal_to_curve(engine, ctx, o),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arcs_give_points_tangents_and_nearest_points() {
        let c = Curve3::Arc {
            center: Point3::ORIGIN,
            x: Vec3::X,
            y: Vec3::Y,
            r: 2.0,
            a0: 0.0,
            sweep: std::f64::consts::FRAC_PI_2,
        };
        let (p, t) = c.at_ratio(1.0).expect("end");
        assert!((p - Point3::new(0.0, 2.0, 0.0)).length() < 1e-12);
        assert!((t - (-Vec3::X)).length() < 1e-12);
        // Hors de l'arc : l'extrémité la plus proche.
        let (p, _) = c.nearest(Point3::new(-1.0, -0.1, 0.0)).expect("near");
        assert!((p - Point3::new(0.0, 2.0, 0.0)).length() < 1e-9, "{p:?}");
        let (p, _) = c.nearest(Point3::new(5.0, 5.0, 3.0)).expect("near");
        assert!((p.x - p.y).abs() < 1e-12);
    }

    #[test]
    fn polylines_are_walked_by_length() {
        let c = Curve3::Poly(vec![
            Point3::ORIGIN,
            Point3::new(10.0, 0.0, 0.0),
            Point3::new(10.0, 10.0, 0.0),
        ]);
        let (p, t) = c.at_ratio(0.75).expect("at");
        assert!((p - Point3::new(10.0, 5.0, 0.0)).length() < 1e-12);
        assert!((t - Vec3::Y).length() < 1e-12);
        let (p, t) = c.nearest(Point3::new(3.0, -4.0, 1.0)).expect("near");
        assert!((p - Point3::new(3.0, 0.0, 0.0)).length() < 1e-12);
        assert!((t - Vec3::X).length() < 1e-12);
    }
}
