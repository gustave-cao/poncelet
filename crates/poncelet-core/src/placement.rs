//! Placement of sketches and features: planes, axes and points in the part.
//!
//! Conception (français) : un plan est un **repère** (origine, axes x et y, normale).
//! Les plans de base `XY`, `XZ`, `YZ` gardent les axes de [`SketchPlane`]. Un plan
//! quelconque (plan de construction, face plane d'un corps) reçoit un repère
//! **canonique** qui ne dépend que du plan lui-même — origine = projection de l'origine
//! du monde sur le plan, axe x = projection de X (ou de Y si la normale est presque X),
//! y = normale × x — : il ne change donc pas quand le contour de la face change, et il
//! coïncide avec celui de `XY`, `XZ`, `YZ` pour ces plans. Une esquisse placée sur une
//! face ou un plan de construction est dessinée dans ce repère.
//!
//! Les références à des faces ou des arêtes d'un corps sont des sélections persistantes
//! ([`EdgeSelection`], comme celles des congés), résolues à chaque recalcul (nom exact →
//! lignée → géométrie) ; une référence perdue met la fonction « à réparer ».

use crate::cache::{BuiltShape, StableHasher, key_from_text};
use crate::dressup::{EdgeSelection, LostReference, SelectKind, SelectionError};
use crate::feature::{Engine, is_design_kind};
use crate::profile::SketchPlane;
use gustave_document::{EvalContext, Object, ObjectId, Value};
use kernel_api::gustave_math::{Point3, Transform3, Vec3};
use kernel_api::{EdgeId, EdgeReference, FaceReference, Resolver, TopoId};
use std::sync::Arc;

/// Kind of construction planes.
pub const PLANE_KIND: &str = "design.plane";
/// Kind of construction axes.
pub const AXIS_KIND: &str = "design.axis";
/// Kind of construction points.
pub const POINT_KIND: &str = "design.point";

/// Returns `true` for construction geometry (planes, axes, points).
pub fn is_datum_kind(kind: &str) -> bool {
    kind == PLANE_KIND || kind == AXIS_KIND || kind == POINT_KIND
}

/// A plane with its sketch frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// Origin of the sketch coordinates.
    pub origin: Point3,
    /// Sketch X axis (unit).
    pub x: Vec3,
    /// Sketch Y axis (unit).
    pub y: Vec3,
    /// Normal (unit, `x × y`).
    pub normal: Vec3,
}

fn arr(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn parr(p: Point3) -> [f64; 3] {
    [p.x, p.y, p.z]
}

pub(crate) fn json_point(v: &serde_json::Value) -> Option<Point3> {
    let a = v.as_array()?;
    if a.len() != 3 {
        return None;
    }
    let x = a[0].as_f64()?;
    let y = a[1].as_f64()?;
    let z = a[2].as_f64()?;
    Some(Point3::new(x, y, z))
}

pub(crate) fn json_vec(v: &serde_json::Value) -> Option<Vec3> {
    json_point(v).map(|p| p.to_vec())
}

impl Frame {
    /// Frame of a base sketch plane, moved by `offset` along its normal.
    pub fn base(plane: SketchPlane, offset: f64) -> Self {
        let (x, y) = plane.axes();
        let n = plane.normal();
        // Same arithmetic as `SketchPlane::frame`: bit-identical solids.
        Self {
            origin: Point3::new(n.x * offset, n.y * offset, n.z * offset),
            x,
            y,
            normal: n,
        }
    }

    /// Canonical frame of the plane through `point` with normal `normal`.
    pub fn canonical(point: Point3, normal: Vec3) -> Option<Self> {
        let n = normal.normalized()?;
        let origin = Point3::ORIGIN + n * n.dot(point.to_vec());
        let seed = if n.x.abs() < 0.99 { Vec3::X } else { Vec3::Y };
        let x = (seed - n * seed.dot(n)).normalized()?;
        let y = n.cross(x);
        Some(Self {
            origin,
            x,
            y,
            normal: n,
        })
    }

    /// Frame of the plane through `point` with normal `normal` whose x axis follows the
    /// canonical x axis of `stored` (the normal of the face when it was selected),
    /// projected on the plane. The canonical frame switches its seed axis when the
    /// normal comes close to world X, which turned a face sketch by 90° when a parameter
    /// tilted its face (review R-014); the stored normal keeps the x axis continuous.
    /// Identical to [`Frame::canonical`] while the face keeps its normal.
    pub fn following(point: Point3, normal: Vec3, stored: Option<Vec3>) -> Option<Self> {
        let canonical = Self::canonical(point, normal);
        let (Some(c), Some(n0)) = (canonical, stored.and_then(|s| s.normalized())) else {
            return canonical;
        };
        let n = c.normal;
        if (n - n0).length() <= 1e-9 {
            return canonical;
        }
        let x0 = Self::canonical(Point3::ORIGIN, n0)?.x;
        let along = x0 - n * x0.dot(n);
        if along.length() < 1e-3 {
            return canonical;
        }
        let x = along.normalized()?;
        Some(Self {
            origin: c.origin,
            x,
            y: n.cross(x),
            normal: n,
        })
    }

    /// The same frame moved by `d` along the normal.
    pub fn offset(&self, d: f64) -> Self {
        Self {
            origin: self.origin + self.normal * d,
            ..*self
        }
    }

    /// Local (sketch) → world transform.
    pub fn transform(&self) -> Transform3 {
        Transform3::from_frame(self.origin, self.x, self.y).unwrap_or(Transform3::IDENTITY)
    }

    /// Signed distance of a point to the plane.
    pub fn distance(&self, p: Point3) -> f64 {
        (p - self.origin).dot(self.normal)
    }

    /// JSON form (`frame` output of a construction plane).
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "origin": parr(self.origin),
            "x": arr(self.x),
            "y": arr(self.y),
            "normal": arr(self.normal),
        })
    }

    /// Reads the JSON form.
    pub fn from_json(v: &serde_json::Value) -> Option<Self> {
        Some(Self {
            origin: json_point(v.get("origin")?)?,
            x: json_vec(v.get("x")?)?,
            y: json_vec(v.get("y")?)?,
            normal: json_vec(v.get("normal")?)?,
        })
    }

    pub(crate) fn hash(&self, h: &mut StableHasher) {
        for v in [self.origin.to_vec(), self.x, self.y, self.normal] {
            h.f64(v.x).f64(v.y).f64(v.z);
        }
    }
}

/// An axis in world coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldAxis {
    /// A point of the axis.
    pub origin: Point3,
    /// Unit direction.
    pub direction: Vec3,
}

impl WorldAxis {
    pub(crate) fn hash(&self, h: &mut StableHasher) {
        for v in [self.origin.to_vec(), self.direction] {
            h.f64(v.x).f64(v.y).f64(v.z);
        }
    }

    /// JSON form.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({"origin": parr(self.origin), "direction": arr(self.direction)})
    }
}

/// Parses a base axis: `X`, `Y`, `Z`, optionally signed (`-Z`).
pub fn base_axis(text: &str) -> Option<WorldAxis> {
    let t = text.trim().to_ascii_uppercase();
    let (sign, name) = match t.strip_prefix('-') {
        Some(r) => (-1.0, r.to_string()),
        None => (1.0, t.strip_prefix('+').unwrap_or(&t).to_string()),
    };
    let d = match name.as_str() {
        "X" => Vec3::X,
        "Y" => Vec3::Y,
        "Z" => Vec3::Z,
        _ => return None,
    };
    Some(WorldAxis {
        origin: Point3::ORIGIN,
        direction: d * sign,
    })
}

fn datum<'a>(
    ctx: &EvalContext<'a>,
    id: ObjectId,
    kind: &str,
    what: &str,
) -> Result<&'a Object, String> {
    let o = ctx
        .doc()
        .get(id)
        .ok_or_else(|| format!("the {what} no longer exists"))?;
    if o.kind != kind {
        return Err(format!("`{}` is a {}, not a {what}", o.name, o.kind));
    }
    Ok(o)
}

/// Frame of a plane value: `XY` / `XZ` / `YZ` text or a reference to a construction
/// plane.
pub(crate) fn plane_value(ctx: &EvalContext<'_>, key: &str, v: &Value) -> Result<Frame, String> {
    match v {
        Value::Text(t) => Ok(Frame::base(t.parse::<SketchPlane>()?, 0.0)),
        Value::Ref(id) => {
            let o = datum(ctx, *id, PLANE_KIND, "construction plane")?;
            match ctx.output(*id, "frame") {
                Some(Value::Json(j)) => Frame::from_json(j)
                    .ok_or_else(|| format!("construction plane `{}` is unreadable", o.name)),
                _ => Err(format!(
                    "construction plane `{}` has no geometry (is it in error or suppressed?)",
                    o.name
                )),
            }
        }
        other => Err(format!(
            "`{key}` must be `XY`, `XZ`, `YZ` or a construction plane, got {}",
            other.type_name()
        )),
    }
}

/// Axis value: `X` / `Y` / `Z` text or a reference to a construction axis.
pub(crate) fn axis_value(ctx: &EvalContext<'_>, key: &str, v: &Value) -> Result<WorldAxis, String> {
    match v {
        Value::Text(t) => base_axis(t).ok_or_else(|| {
            format!("`{key}` must be `X`, `Y`, `Z` (or `-X`…) or a construction axis, got `{t}`")
        }),
        Value::Ref(id) => {
            let o = datum(ctx, *id, AXIS_KIND, "construction axis")?;
            let get = |k: &str| match ctx.output(*id, k) {
                Some(Value::Json(j)) => json_point(j),
                _ => None,
            };
            match (get("origin"), get("direction")) {
                (Some(origin), Some(d)) => Ok(WorldAxis {
                    origin,
                    direction: d.to_vec().normalized().ok_or("zero axis direction")?,
                }),
                _ => Err(format!(
                    "construction axis `{}` has no geometry (is it in error or suppressed?)",
                    o.name
                )),
            }
        }
        other => Err(format!(
            "`{key}` must be an axis (`X`, `Y`, `Z` or a construction axis), got {}",
            other.type_name()
        )),
    }
}

/// Point value: `[x, y, z]` (mm) or a reference to a construction point.
pub(crate) fn point_value(ctx: &EvalContext<'_>, key: &str, v: &Value) -> Result<Point3, String> {
    match v {
        Value::Json(j) => json_point(j).ok_or_else(|| format!("`{key}`: expected [x, y, z] in mm")),
        Value::Ref(id) => {
            let o = datum(ctx, *id, POINT_KIND, "construction point")?;
            match ctx.output(*id, "position") {
                Some(Value::Json(j)) => json_point(j)
                    .ok_or_else(|| format!("construction point `{}` is unreadable", o.name)),
                _ => Err(format!(
                    "construction point `{}` has no position (is it in error?)",
                    o.name
                )),
            }
        }
        other => Err(format!(
            "`{key}` must be [x, y, z] or a construction point, got {}",
            other.type_name()
        )),
    }
}

impl Engine {
    /// Current shape of a body feature referenced by `id` (rebuilt on a cache miss).
    pub(crate) fn shape_of(
        &self,
        ctx: &EvalContext<'_>,
        id: ObjectId,
        depth: usize,
    ) -> Result<Arc<BuiltShape>, String> {
        if ctx.doc().get(id).is_none() {
            return Err("the referenced body feature no longer exists".into());
        }
        let (id, o) = crate::feature::effective_body_feature(ctx.doc(), id)?;
        let key = match ctx.output(id, "shape_key") {
            Some(Value::Text(k)) => key_from_text(k),
            _ => None,
        }
        .ok_or_else(|| format!("`{}` has no shape (in error or suppressed?)", o.name))?;
        if let Some(s) = self.cache.get(id, key) {
            return Ok(s);
        }
        Ok(self
            .evaluate(ctx, o, depth + 1)
            .map_err(|e| format!("rebuilding `{}`: {e}", o.name))?
            .shape)
    }
}

/// Reads a list of persistent selections stored under `key` (absent: empty list).
pub(crate) fn selections_at(o: &Object, key: &str) -> Result<Vec<EdgeSelection>, String> {
    match o.props.get(key) {
        None => Ok(Vec::new()),
        Some(Value::Json(j)) => {
            serde_json::from_value(j.clone()).map_err(|e| format!("`{key}` is unreadable: {e}"))
        }
        Some(other) => Err(format!(
            "`{key}` must be a JSON list of selections, got {}",
            other.type_name()
        )),
    }
}

/// Resolves face selections on a shape: the current faces of every selection.
pub(crate) fn resolve_faces(
    shape: &BuiltShape,
    sels: &[EdgeSelection],
) -> Result<Vec<Vec<TopoId>>, SelectionError> {
    let topo = shape.solid.topology();
    let (edges, vertices) = (topo.edge_descriptors(), topo.vertex_descriptors());
    let resolver = Resolver::new(&shape.faces, &edges, &vertices).with_histories(&[&shape.history]);
    let mut out = Vec::new();
    let mut lost = Vec::new();
    for (i, sel) in sels.iter().enumerate() {
        if sel.select != SelectKind::Face {
            return Err(SelectionError::Invalid(format!(
                "reference #{i} `{}` must be a face",
                sel.id
            )));
        }
        let id: TopoId = sel
            .id
            .parse()
            .map_err(|e: kernel_api::ParseIdError| SelectionError::Invalid(e.to_string()))?;
        let r = FaceReference {
            id,
            normal: sel.dir.map(|a| Vec3::new(a[0], a[1], a[2])),
            centroid: sel.at.map(|a| Point3::new(a[0], a[1], a[2])),
            area: sel.size,
        };
        match resolver.resolve_face(&r) {
            Ok(r) => out.push(r.ids),
            Err(e) => match crate::dressup::exact_candidate(&e) {
                Some(kernel_api::EntityId::Face(id)) => out.push(vec![id.clone()]),
                _ => lost.push(LostReference::from_repair(i, sel, &e)),
            },
        }
    }
    if !lost.is_empty() {
        return Err(SelectionError::Lost(lost));
    }
    Ok(out)
}

/// Resolves one edge selection on a shape.
pub(crate) fn resolve_edge(
    shape: &BuiltShape,
    sel: &EdgeSelection,
) -> Result<Vec<EdgeId>, SelectionError> {
    let topo = shape.solid.topology();
    let (edges, vertices) = (topo.edge_descriptors(), topo.vertex_descriptors());
    let resolver = Resolver::new(&shape.faces, &edges, &vertices).with_histories(&[&shape.history]);
    let id: EdgeId = sel
        .id
        .parse()
        .map_err(|e: kernel_api::ParseIdError| SelectionError::Invalid(e.to_string()))?;
    resolver
        .resolve_edge(&EdgeReference {
            id,
            midpoint: sel.at.map(|a| Point3::new(a[0], a[1], a[2])),
            direction: sel.dir.map(|a| Vec3::new(a[0], a[1], a[2])),
            length: sel.size,
        })
        .map(|r| r.ids)
        .or_else(|e| match crate::dressup::exact_candidate(&e) {
            Some(kernel_api::EntityId::Edge(id)) => Ok(vec![id.clone()]),
            _ => Err(SelectionError::Lost(vec![LostReference::from_repair(
                0, sel, &e,
            )])),
        })
}

/// Plane of a set of faces (they must be planar and coplanar): area centroid and
/// outward normal.
pub(crate) fn planar_faces(shape: &BuiltShape, ids: &[TopoId]) -> Result<(Point3, Vec3), String> {
    let mesh = shape.solid.mesh();
    let idx: Vec<u32> = ids
        .iter()
        .filter_map(|id| mesh.faces.iter().position(|f| f == id).map(|i| i as u32))
        .collect();
    let mut area = 0.0;
    let mut n = Vec3::ZERO;
    let mut c = Vec3::ZERO;
    let mut tris = Vec::new();
    for (t, f) in mesh.face_ids.iter().enumerate() {
        if !idx.contains(f) {
            continue;
        }
        let [a, b, d] = mesh.triangle(t);
        let cr = (b - a).cross(d - a);
        let ar = 0.5 * cr.length();
        area += ar;
        n += cr * 0.5;
        c += (a.to_vec() + b.to_vec() + d.to_vec()) * (ar / 3.0);
        tris.push(t);
    }
    let name = ids.first().map(ToString::to_string).unwrap_or_default();
    if area <= 0.0 {
        return Err(format!("face `{name}` has no area"));
    }
    let n = n
        .normalized()
        .ok_or_else(|| format!("face `{name}` is not planar"))?;
    let centroid = Point3::ORIGIN + c * (1.0 / area);
    for t in tris {
        let tn = mesh.normals[t];
        let off = mesh
            .triangle(t)
            .iter()
            .map(|p| (*p - centroid).dot(n).abs())
            .fold(0.0, f64::max);
        if (tn.length() > 0.5 && tn.dot(n) < 1.0 - 1e-9) || off > 1e-6 {
            return Err(format!(
                "face `{name}` is not planar (a curved face cannot hold a sketch or a plane)"
            ));
        }
    }
    Ok((centroid, n))
}

/// Frame of a planar face referenced by the selection stored under `key` of `o`, on the
/// shape of body feature `support`. A lost face puts `o` in the "needs repair" state.
pub(crate) fn face_frame(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
    key: &str,
    support: ObjectId,
    depth: usize,
) -> Result<Frame, String> {
    let sels = selections_at(o, key)?;
    let sel = match sels.as_slice() {
        [one] => one,
        [] => return Err(format!("`{key}` names no face")),
        _ => return Err(format!("`{key}` must name exactly one face")),
    };
    let shape = engine.shape_of(ctx, support, depth)?;
    let faces = resolve_faces(&shape, std::slice::from_ref(sel))
        .map_err(|e| key_message(e.message(&o.name), key))?;
    let ids = faces.into_iter().next().unwrap_or_default();
    let (c, n) = planar_faces(&shape, &ids)?;
    let stored = sel.dir.map(|a| Vec3::new(a[0], a[1], a[2]));
    Frame::following(c, n, stored).ok_or_else(|| format!("face `{}` has no normal", sel.id))
}

/// Adds the property key to the repair hint of a "needs repair" message (the default
/// key of design.repair is `edges` / `faces`).
pub(crate) fn key_message(m: String, key: &str) -> String {
    if m.starts_with("needs repair:") {
        m.replace(
            "\"reference\":",
            &format!("\"key\": \"{key}\", \"reference\":"),
        )
    } else {
        m
    }
}

/// The support body of a face reference: `support`, else `target`.
pub(crate) fn support_of(o: &Object) -> Option<ObjectId> {
    match (o.props.get("support"), o.props.get("target")) {
        (Some(Value::Ref(id)), _) => Some(*id),
        (_, Some(Value::Ref(id))) => Some(*id),
        _ => None,
    }
}

/// Sketch-plane frame of a feature: `plane` (text or construction plane) or `face`
/// (planar face of `support` / `target`), moved by `plane_offset`. Returns the frame
/// and, for a base plane, the plane and offset (kept for the historical shape keys).
pub(crate) fn feature_frame(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
    offset: f64,
    depth: usize,
) -> Result<(Frame, Option<SketchPlane>), String> {
    if o.props.contains_key("face") {
        let support = support_of(o).ok_or(
            "a sketch placed on a face needs the body holding the face (`support` or `target`)",
        )?;
        let f = face_frame(engine, ctx, o, "face", support, depth)?;
        return Ok((f.offset(offset), None));
    }
    match o.props.get("plane") {
        None => Ok((Frame::base(SketchPlane::XY, offset), Some(SketchPlane::XY))),
        Some(Value::Text(t)) => {
            let p = t.parse::<SketchPlane>()?;
            Ok((Frame::base(p, offset), Some(p)))
        }
        Some(v) => Ok((plane_value(ctx, "plane", v)?.offset(offset), None)),
    }
}

/// Sketch frame of a sketch object: its own support (`frame` output of a sketch placed
/// on a plane or a face, see [`crate::sketch_place`]), else the placement of the first
/// design feature using it as profile (`None` otherwise: `XY`), for displaying
/// sketches in 3D. Evaluates nothing: it reads the outputs already computed.
pub fn sketch_frame(doc: &gustave_document::Document, sketch: ObjectId) -> Option<Frame> {
    if let Some(Value::Json(j)) = doc.outputs(sketch).and_then(|out| out.get("frame")) {
        return Frame::from_json(j);
    }
    let user = doc.objects().find(|o| {
        is_design_kind(&o.kind)
            && matches!(o.props.get("profile"), Some(Value::Ref(r)) if *r == sketch)
    })?;
    match doc.outputs(user.id).and_then(|out| out.get("frame")) {
        Some(Value::Json(j)) => Frame::from_json(j),
        _ => None,
    }
}
