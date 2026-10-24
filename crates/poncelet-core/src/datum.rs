//! Construction geometry: `design.plane`, `design.axis` and `design.point`.
//!
//! Conception (français) : la géométrie de construction ne crée pas de solide ; elle
//! sert de support aux esquisses (plan), d'axe aux révolutions et répétitions
//! circulaires, de direction aux répétitions linéaires, de plan aux symétries et de
//! limite aux extrusions « jusqu'à ». Chaque objet est une fonction paramétrique
//! ordinaire du document (expressions, barre de reprise, dépendances) dont les sorties
//! sont sa géométrie (`frame` / `origin` / `normal` pour un plan, `origin` /
//! `direction` pour un axe, `position` pour un point, en JSON, mm). Les références à une
//! face, une arête ou un sommet d'un corps sont persistantes et passent « à réparer »
//! quand elles sont perdues.
//!
//! Méthodes :
//! - plan : `offset` (décalage `distance` d'un plan de base, d'un autre plan de
//!   construction ou d'une face plane `face` du corps `support`), `three_points`
//!   (`points` : trois points), `angle` (plan contenant l'axe `axis`, tourné de `angle`
//!   depuis le plan `base`) ; `flip` retourne la normale ;
//! - axe : `two_points`, `edge` (arête rectiligne), `planes` (intersection de deux
//!   plans), `cylinder` (axe d'une face cylindrique facettée) ;
//! - point : `coordinates` (`x`, `y`, `z`, expressions de longueur), `vertex` (sommet
//!   nommé d'un corps), `sketch_point` (point `point` de l'esquisse `sketch`, dans le
//!   repère de son support propre, `XY` pour une esquisse sans support : il suit
//!   l'esquisse).

use crate::cache::ShapeCache;
use crate::dressup::{EdgeSelection, LostReference, SelectKind, SelectionError};
use crate::feature::{Engine, quantity_prop, text_prop};
use crate::placement::{
    AXIS_KIND, Frame, PLANE_KIND, POINT_KIND, WorldAxis, axis_value, face_frame, plane_value,
    point_value, resolve_edge, resolve_faces, selections_at, support_of,
};
use gustave_document::Fault;
use gustave_document::{EvalContext, Feature, Object, Outputs, Value};
use gustave_units::Dimension;
use kernel_api::gustave_math::{Point3, Transform3, Vec3};
use kernel_api::{Resolver, VertexId, VertexReference};

fn parr(p: Point3) -> serde_json::Value {
    serde_json::json!([p.x, p.y, p.z])
}

fn varr(v: Vec3) -> serde_json::Value {
    serde_json::json!([v.x, v.y, v.z])
}

fn method(o: &Object, default: &str) -> Result<String, String> {
    Ok(text_prop(o, "method")?
        .map(|m| m.trim().to_ascii_lowercase())
        .unwrap_or_else(|| default.to_string()))
}

fn support(o: &Object) -> Result<gustave_document::ObjectId, String> {
    support_of(o).ok_or_else(|| "missing `support` (the body holding the reference)".into())
}

fn list_prop<'a>(o: &'a Object, key: &str, n: usize, what: &str) -> Result<&'a [Value], String> {
    match o.props.get(key) {
        Some(Value::List(l)) if l.len() == n => Ok(l),
        Some(Value::List(l)) => Err(format!("`{key}` must hold {n} {what}, got {}", l.len())),
        Some(other) => Err(format!(
            "`{key}` must be a list of {n} {what}, got {}",
            other.type_name()
        )),
        None => Err(format!("missing `{key}` ({n} {what})")),
    }
}

/// Plane of a construction plane object.
fn plane_of(engine: &Engine, ctx: &EvalContext<'_>, o: &Object) -> Result<Frame, Fault> {
    let m = method(o, "offset")?;
    let flip = matches!(o.props.get("flip"), Some(Value::Bool(true)));
    let frame = match m.as_str() {
        "offset" => {
            let d =
                quantity_prop(ctx, o, "distance", Dimension::LENGTH, "10 mm", true)?.unwrap_or(0.0);
            let base = if o.props.contains_key("face") {
                face_frame(engine, ctx, o, "face", support(o)?, 0)?
            } else {
                match o.props.get("base") {
                    Some(v) => plane_value(ctx, "base", v)?,
                    None => return Err("missing `base` plane or `face`".into()),
                }
            };
            base.offset(d)
        }
        "three_points" => {
            let pts = list_prop(o, "points", 3, "points")?;
            let p: Vec<Point3> = pts
                .iter()
                .map(|v| point_value(ctx, "points", v))
                .collect::<Result<_, _>>()?;
            let n = (p[1] - p[0]).cross(p[2] - p[0]);
            if n.length() < 1e-9 * (1.0 + (p[1] - p[0]).length() * (p[2] - p[0]).length()) {
                return Err("the three points are aligned: they do not define a plane".into());
            }
            Frame::canonical(p[0], n).ok_or("the three points do not define a plane")?
        }
        "angle" => {
            let base = match o.props.get("base") {
                Some(v) => plane_value(ctx, "base", v)?,
                None => return Err("missing `base` plane".into()),
            };
            let axis = match o.props.get("axis") {
                Some(v) => axis_value(ctx, "axis", v)?,
                None => return Err("missing `axis` (an axis lying in the base plane)".into()),
            };
            if axis.direction.dot(base.normal).abs() > 1e-6 {
                return Err("the axis must be parallel to the base plane".into());
            }
            let angle = quantity_prop(ctx, o, "angle", Dimension::ANGLE, "30 deg", false)?
                .ok_or("missing `angle` (e.g. `30 deg`)")?;
            let n = Transform3::rotation(axis.direction, angle).apply_vec(base.normal);
            Frame::canonical(axis.origin, n).ok_or("degenerate plane")?
        }
        other => {
            return Err(format!(
                "unknown plane method `{other}` (expected offset, three_points or angle)"
            )
            .into());
        }
    };
    Ok(if flip {
        Frame::canonical(frame.origin, -frame.normal).unwrap_or(frame)
    } else {
        frame
    })
}

/// Solves a 3×3 linear system (partial pivoting).
#[allow(clippy::needless_range_loop)] // élimination de Gauss : indices explicites plus lisibles
fn solve3(mut m: [[f64; 3]; 3], mut b: [f64; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let piv = (col..3).max_by(|&i, &j| m[i][col].abs().total_cmp(&m[j][col].abs()))?;
        if m[piv][col].abs() < 1e-300 {
            return None;
        }
        m.swap(col, piv);
        b.swap(col, piv);
        for r in col + 1..3 {
            let f = m[r][col] / m[col][col];
            for c in col..3 {
                m[r][c] -= f * m[col][c];
            }
            b[r] -= f * b[col];
        }
    }
    let mut x = [0.0; 3];
    for r in (0..3).rev() {
        let mut acc = b[r];
        for c in r + 1..3 {
            acc -= m[r][c] * x[c];
        }
        x[r] = acc / m[r][r];
    }
    Some(x)
}

/// Axis of a faceted cylindrical face (facet normals all perpendicular to the axis and
/// all passing through it).
fn cylinder_axis(
    shape: &crate::BuiltShape,
    ids: &[kernel_api::TopoId],
) -> Result<WorldAxis, Fault> {
    let mesh = shape.solid.mesh();
    let idx: Vec<u32> = ids
        .iter()
        .filter_map(|id| mesh.faces.iter().position(|f| f == id).map(|i| i as u32))
        .collect();
    let mut facets: Vec<(Point3, Vec3, f64)> = Vec::new();
    for (t, f) in mesh.face_ids.iter().enumerate() {
        if idx.contains(f) {
            let [a, b, c] = mesh.triangle(t);
            let ar = 0.5 * (b - a).cross(c - a).length();
            if ar > 0.0 {
                let cen = Point3::ORIGIN + (a.to_vec() + b.to_vec() + c.to_vec()) * (1.0 / 3.0);
                facets.push((cen, mesh.normals[t], ar));
            }
        }
    }
    let not_cyl =
        || "the face is not cylindrical (pick the side face of a hole or a boss)".to_string();
    let mut best = (0.0, Vec3::ZERO);
    for i in 0..facets.len() {
        for j in i + 1..facets.len() {
            let c = facets[i].1.cross(facets[j].1);
            if c.length() > best.0 {
                best = (c.length(), c);
            }
        }
    }
    if best.0 < 1e-3 {
        return Err(not_cyl().into());
    }
    let u = best.1.normalized().ok_or_else(not_cyl)?;
    if facets.iter().any(|(_, n, _)| n.dot(u).abs() > 1e-3) {
        return Err(not_cyl().into());
    }
    let mut m = [[0.0f64; 3]; 3];
    let mut b = [0.0f64; 3];
    let mut mean = Vec3::ZERO;
    let mut wsum = 0.0;
    for (c, n, w) in &facets {
        let na = [n.x, n.y, n.z];
        let ca = [c.x, c.y, c.z];
        for r in 0..3 {
            for k in 0..3 {
                let p = if r == k { 1.0 } else { 0.0 } - na[r] * na[k];
                m[r][k] += w * p;
                b[r] += w * p * ca[k];
            }
        }
        mean += c.to_vec() * *w;
        wsum += w;
    }
    let mean = mean * (1.0 / wsum);
    let ua = [u.x, u.y, u.z];
    let ma = [mean.x, mean.y, mean.z];
    for r in 0..3 {
        for k in 0..3 {
            m[r][k] += wsum * ua[r] * ua[k];
            b[r] += wsum * ua[r] * ua[k] * ma[k];
        }
    }
    let x = solve3(m, b).ok_or_else(not_cyl)?;
    let origin = Point3::new(x[0], x[1], x[2]);
    // Chaque facette regarde l'axe (ou s'en détourne) et toutes sont à peu près à la
    // même distance de l'axe : le centre d'un triangle n'est pas au milieu de sa
    // facette, d'où des tolérances de quelques pour cent.
    let mut radii = Vec::with_capacity(facets.len());
    for (c, n, _) in &facets {
        let v = *c - origin;
        let off = v - u * v.dot(u);
        let r = off.length();
        if r < 1e-9 || (off.dot(*n) / r).abs() < 0.98 {
            return Err(not_cyl().into());
        }
        radii.push(r);
    }
    let (lo, hi) = radii
        .iter()
        .fold((f64::INFINITY, 0.0f64), |(a, b), r| (a.min(*r), b.max(*r)));
    if hi - lo > 0.02 * hi {
        return Err(not_cyl().into());
    }
    Ok(WorldAxis {
        origin,
        direction: u,
    })
}

/// Resolves a stored vertex selection on a shape: current name and position.
pub(crate) fn resolve_vertex(
    shape: &crate::BuiltShape,
    sel: &EdgeSelection,
) -> Result<(String, Point3), SelectionError> {
    let id: VertexId = sel
        .id
        .parse()
        .map_err(|e: kernel_api::ParseIdError| SelectionError::Invalid(e.to_string()))?;
    let topo = shape.solid.topology();
    let (edges, vertices) = (topo.edge_descriptors(), topo.vertex_descriptors());
    let ids = Resolver::new(&shape.faces, &edges, &vertices)
        .with_histories(&[&shape.history])
        .resolve_vertex(&VertexReference {
            id,
            position: sel.at.map(|a| Point3::new(a[0], a[1], a[2])),
        })
        .map(|r| r.ids)
        .or_else(|e| match crate::dressup::exact_candidate(&e) {
            Some(kernel_api::EntityId::Vertex(v)) => Ok(vec![v.clone()]),
            _ => Err(SelectionError::Lost(vec![LostReference::from_repair(
                0, sel, &e,
            )])),
        })?;
    let v = ids
        .first()
        .ok_or_else(|| SelectionError::Invalid("vertex lost".into()))?;
    vertices
        .iter()
        .find(|d| &d.id == v)
        .map(|d| (d.id.to_string(), d.position))
        .ok_or_else(|| SelectionError::Invalid("vertex lost".into()))
}

fn axis_of(engine: &Engine, ctx: &EvalContext<'_>, o: &Object) -> Result<WorldAxis, Fault> {
    let m = method(o, "two_points")?;
    let axis = match m.as_str() {
        "two_points" => {
            let pts = list_prop(o, "points", 2, "points")?;
            let a = point_value(ctx, "points", &pts[0])?;
            let b = point_value(ctx, "points", &pts[1])?;
            WorldAxis {
                origin: a,
                direction: (b - a)
                    .normalized()
                    .ok_or("the two points coincide: they do not define an axis")?,
            }
        }
        "edge" => {
            let sels = selections_at(o, "edge")?;
            let sel = sels.first().ok_or("missing `edge`")?;
            let shape = engine.shape_of(ctx, support(o)?, 0)?;
            let ids = resolve_edge(&shape, sel).map_err(|e| e.fault(&o.name, Some("edge")))?;
            let topo = shape.solid.topology();
            let e = ids
                .first()
                .and_then(|id| topo.edges.iter().find(|e| &e.descriptor.id == id))
                .ok_or("the edge no longer exists")?;
            let pts = &e.descriptor.points;
            let (a, b) = (pts[0], pts[pts.len() - 1]);
            let d = (b - a)
                .normalized()
                .ok_or("the edge is closed: it has no direction")?;
            for p in pts {
                let v = *p - a;
                if (v - d * v.dot(d)).length() > 1e-6 {
                    return Err(format!(
                        "edge `{}` is not straight (use a cylinder axis for a round edge)",
                        e.descriptor.id
                    )
                    .into());
                }
            }
            WorldAxis {
                origin: a,
                direction: d,
            }
        }
        "planes" => {
            let pl = list_prop(o, "planes", 2, "planes")?;
            let p = plane_value(ctx, "planes", &pl[0])?;
            let q = plane_value(ctx, "planes", &pl[1])?;
            let d = p.normal.cross(q.normal);
            let dn = d
                .normalized()
                .ok_or("the two planes are parallel: no intersection")?;
            if d.length() < 1e-9 {
                return Err("the two planes are parallel: no intersection".into());
            }
            // Point on both planes closest to the origin: n1·x = h1, n2·x = h2, d·x = 0.
            let (h1, h2) = (
                p.normal.dot(p.origin.to_vec()),
                q.normal.dot(q.origin.to_vec()),
            );
            let m = [
                [p.normal.x, p.normal.y, p.normal.z],
                [q.normal.x, q.normal.y, q.normal.z],
                [dn.x, dn.y, dn.z],
            ];
            let x = solve3(m, [h1, h2, 0.0]).ok_or("the two planes are parallel")?;
            WorldAxis {
                origin: Point3::new(x[0], x[1], x[2]),
                direction: dn,
            }
        }
        "cylinder" => {
            let sels = selections_at(o, "face")?;
            let shape = engine.shape_of(ctx, support(o)?, 0)?;
            let faces = resolve_faces(&shape, &sels).map_err(|e| e.fault(&o.name, Some("face")))?;
            let ids: Vec<_> = faces.into_iter().flatten().collect();
            cylinder_axis(&shape, &ids)?
        }
        other => {
            return Err(format!(
                "unknown axis method `{other}` (expected two_points, edge, planes or cylinder)"
            )
            .into());
        }
    };
    Ok(if matches!(o.props.get("flip"), Some(Value::Bool(true))) {
        WorldAxis {
            direction: -axis.direction,
            ..axis
        }
    } else {
        axis
    })
}

fn point_of(engine: &Engine, ctx: &EvalContext<'_>, o: &Object) -> Result<Point3, Fault> {
    match method(o, "coordinates")?.as_str() {
        "coordinates" => {
            let c = |k: &str| -> Result<f64, String> {
                Ok(quantity_prop(ctx, o, k, Dimension::LENGTH, "10 mm", true)
                    .map_err(|f| f.message)?
                    .unwrap_or(0.0))
            };
            Ok(Point3::new(c("x")?, c("y")?, c("z")?))
        }
        "vertex" => {
            let sels = selections_at(o, "vertex")?;
            let sel = sels.first().ok_or("missing `vertex`")?;
            let shape = engine.shape_of(ctx, support(o)?, 0)?;
            resolve_vertex(&shape, sel)
                .map(|(_, p)| p)
                .map_err(|e| e.fault(&o.name, Some("vertex")))
        }
        "sketch_point" => sketch_point(ctx, o),
        other => Err(format!(
            "unknown point method `{other}` (expected coordinates, vertex or sketch_point)"
        )
        .into()),
    }
}

/// Position of point `point` of sketch `sketch` in the part.
fn sketch_point(ctx: &EvalContext<'_>, o: &Object) -> Result<Point3, Fault> {
    let Some(Value::Ref(sk)) = o.props.get("sketch") else {
        return Err("missing `sketch` (a reference to a sketch)".into());
    };
    let id = match o.props.get("point") {
        Some(Value::Int(i)) if *i >= 0 => u32::try_from(*i).map_err(|e| e.to_string())?,
        _ => return Err("missing `point` (a point id of the sketch)".into()),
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
    let (_, _, _, p) = crate::sketch_place::solved_points(&solved)
        .into_iter()
        .find(|(i, ..)| *i == id)
        .ok_or_else(|| {
            Fault::new(
                crate::codes::NEEDS_REPAIR,
                format!("needs repair: point P{id} of sketch `{sk_name}` no longer exists"),
            )
            .with("feature", o.name.as_str())
            .with("key", "point")
            .with("select", "point")
            .with("id", format!("P{id}"))
            .with("sketch", sk_name.as_str())
        })?;
    let frame = match ctx.output(*sk, "frame") {
        Some(Value::Json(j)) => Frame::from_json(j).ok_or("unreadable sketch frame")?,
        _ => Frame::base(crate::profile::SketchPlane::XY, 0.0),
    };
    Ok(frame.transform().apply_point(Point3::new(p.x, p.y, 0.0)))
}

/// Evaluator of construction geometry (`design.plane`, `design.axis`, `design.point`).
#[derive(Debug, Clone)]
pub struct DatumFeature {
    kind: &'static str,
    engine: Engine,
}

impl DatumFeature {
    /// Evaluator of `kind` (one of [`PLANE_KIND`], [`AXIS_KIND`], [`POINT_KIND`]) using
    /// the given shape cache.
    pub fn new(kind: &'static str, cache: ShapeCache) -> Self {
        Self {
            kind,
            engine: Engine::with_cache(cache),
        }
    }

    /// Construction planes (global shape cache).
    pub fn plane() -> Self {
        Self::new(PLANE_KIND, ShapeCache::global().clone())
    }

    /// Construction axes (global shape cache).
    pub fn axis() -> Self {
        Self::new(AXIS_KIND, ShapeCache::global().clone())
    }

    /// Construction points (global shape cache).
    pub fn point() -> Self {
        Self::new(POINT_KIND, ShapeCache::global().clone())
    }
}

impl Feature for DatumFeature {
    fn kind(&self) -> &'static str {
        self.kind
    }

    fn evaluate(&self, ctx: &EvalContext<'_>, o: &Object) -> Result<Outputs, Fault> {
        let mut out = Outputs::new();
        match self.kind {
            PLANE_KIND => {
                let f = plane_of(&self.engine, ctx, o)?;
                out.insert("frame".into(), Value::Json(f.to_json()));
                out.insert("origin".into(), Value::Json(parr(f.origin)));
                out.insert("normal".into(), Value::Json(varr(f.normal)));
            }
            AXIS_KIND => {
                let a = axis_of(&self.engine, ctx, o)?;
                out.insert("origin".into(), Value::Json(parr(a.origin)));
                out.insert("direction".into(), Value::Json(varr(a.direction)));
            }
            _ => {
                let p = point_of(&self.engine, ctx, o)?;
                out.insert("position".into(), Value::Json(parr(p)));
            }
        }
        Ok(out)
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

/// Stored selection of a vertex (position captured).
pub(crate) fn vertex_selection(d: &kernel_api::VertexDescriptor) -> EdgeSelection {
    EdgeSelection {
        select: SelectKind::Vertex,
        id: d.id.to_string(),
        at: Some([d.position.x, d.position.y, d.position.z]),
        dir: None,
        size: None,
    }
}
