//! Operations of construction geometry and body features: `design.plane`,
//! `design.axis`, `design.point`, `design.shell`, `design.hole`, `design.pattern`,
//! `design.mirror`, `design.delete`; placement and extent properties of
//! `design.extrude` / `design.revolve`.

use crate::body::{bodies, find_body, last_body_tip};
use crate::bodyops::{HOLE_KIND, MIRROR_KIND, PATTERN_KIND, SHELL_KIND};
use crate::cache::BuiltShape;
use crate::dressup::EdgeSelection;
use crate::feature::{Operation, chain_target, is_design_kind};
use crate::ops::{PlacementArgs, expr_value, fail, new_name, recompute, shape};
use crate::placement::{AXIS_KIND, PLANE_KIND, POINT_KIND, base_axis};
use crate::profile::SketchPlane;
use gustave_api::{Created, OpError, Registry, Risk, Session, TypedOp};
use gustave_document::{Object, ObjectId, ObjectState, Value};
use kernel_api::{EdgeId, TopoId, VertexId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;

// ----------------------------------------------------------------------- helpers

/// `XY` / `XZ` / `YZ` as text, or a reference to the construction plane named `text`.
pub(crate) fn plane_ref(s: &Session, text: &str, what: &str) -> Result<Value, OpError> {
    if let Ok(p) = text.parse::<SketchPlane>() {
        return Ok(Value::Text(p.to_string()));
    }
    let o = s.doc.by_name(text.trim()).ok_or_else(|| {
        fail(format!(
            "`{what}`: `{text}` is neither XY, XZ, YZ nor a construction plane (create one \
             with design.plane)"
        ))
    })?;
    if o.kind != PLANE_KIND {
        return Err(fail(format!(
            "`{what}`: `{text}` is a {}, not a construction plane",
            o.kind
        )));
    }
    Ok(Value::Ref(o.id))
}

/// `X` / `Y` / `Z` (signed) as text, or a reference to the construction axis `text`.
pub(crate) fn axis_ref(s: &Session, text: &str, what: &str) -> Result<Value, OpError> {
    if base_axis(text).is_some() {
        return Ok(Value::Text(text.trim().to_ascii_uppercase()));
    }
    let o = s.doc.by_name(text.trim()).ok_or_else(|| {
        fail(format!(
            "`{what}`: `{text}` is neither X, Y, Z nor a construction axis (create one with \
             design.axis)"
        ))
    })?;
    if o.kind != AXIS_KIND {
        return Err(fail(format!(
            "`{what}`: `{text}` is a {}, not a construction axis",
            o.kind
        )));
    }
    Ok(Value::Ref(o.id))
}

/// `[x, y, z]` (mm) or the name of a construction point.
fn point_ref(s: &Session, v: &serde_json::Value, what: &str) -> Result<Value, OpError> {
    match v {
        serde_json::Value::Array(a)
            if a.len() == 3 && a.iter().all(serde_json::Value::is_number) =>
        {
            Ok(Value::Json(v.clone()))
        }
        serde_json::Value::String(t) => {
            let o = s
                .doc
                .by_name(t.trim())
                .ok_or_else(|| fail(format!("`{what}`: no construction point named `{t}`")))?;
            if o.kind != POINT_KIND {
                return Err(fail(format!(
                    "`{what}`: `{t}` is a {}, not a construction point",
                    o.kind
                )));
            }
            Ok(Value::Ref(o.id))
        }
        _ => Err(fail(format!(
            "`{what}`: a point is [x, y, z] in mm or a construction point name"
        ))),
    }
}

/// Axis of a revolution: a sketch axis designation (`X`, `Y`, `E5`, `5`) kept as text,
/// or a construction axis.
pub(crate) fn revolve_axis_value(s: &Session, text: &str) -> Result<Value, OpError> {
    let t = text.trim();
    let sketchy = matches!(t.to_ascii_uppercase().as_str(), "X" | "Y")
        || t.strip_prefix(['E', 'e'])
            .unwrap_or(t)
            .parse::<u32>()
            .is_ok();
    if sketchy {
        return Ok(Value::Text(t.to_string()));
    }
    match s.doc.by_name(t) {
        Some(o) if o.kind == AXIS_KIND => Ok(Value::Ref(o.id)),
        Some(o) => Err(fail(format!(
            "`axis`: `{t}` is a {}, not a construction axis",
            o.kind
        ))),
        None => Err(fail(format!(
            "`axis` must be `X`, `Y`, a sketch line id like `E5` or a construction axis, got `{t}`"
        ))),
    }
}

/// Sketch and point rule of a hole: `sketch` + `sketch_points` (rule name or list of
/// points), or `points` (`["Sketch1/P3", …]`). Returns the sketch id and the
/// `sketch_points` property to store (`None`: default rule).
pub(crate) fn hole_sketch_points(
    s: &Session,
    sketch: &Option<String>,
    rule: &Option<serde_json::Value>,
    points: &[String],
) -> Result<(Option<ObjectId>, Option<Value>), OpError> {
    let mut sketch_name = sketch.clone();
    let mut ids: Vec<u32> = Vec::new();
    let mut add_ref = |text: &str, sketch_name: &mut Option<String>| -> Result<(), OpError> {
        let (sk, id) = crate::sketch_place::parse_point_ref(text).map_err(fail)?;
        if let Some(sk) = sk {
            match sketch_name {
                Some(cur) if *cur != sk => {
                    return Err(fail(format!(
                        "hole points must come from one sketch (`{cur}` and `{sk}`)"
                    )));
                }
                _ => *sketch_name = Some(sk),
            }
        }
        if !ids.contains(&id) {
            ids.push(id);
        }
        Ok(())
    };
    for t in points {
        add_ref(t, &mut sketch_name)?;
    }
    let mut stored = None;
    match rule {
        None | Some(serde_json::Value::Null) => {}
        Some(serde_json::Value::String(t)) => {
            crate::sketch_place::PointRule::parse(t).map_err(fail)?;
            stored = Some(Value::Text(t.trim().to_ascii_lowercase()));
        }
        Some(serde_json::Value::Array(items)) => {
            for it in items {
                match it {
                    serde_json::Value::Number(n) => add_ref(&n.to_string(), &mut sketch_name)?,
                    serde_json::Value::String(t) => add_ref(t, &mut sketch_name)?,
                    other => return Err(fail(format!("`{other}` is not a sketch point"))),
                }
            }
        }
        Some(other) => {
            return Err(fail(format!(
                "`sketch_points` must be a rule name or a list of points, got {other}"
            )));
        }
    }
    if !ids.is_empty() {
        if stored.is_some() {
            return Err(fail("give either a point rule or a list of points"));
        }
        stored = Some(Value::List(
            ids.iter().map(|i| Value::Int(i64::from(*i))).collect(),
        ));
    }
    let Some(name) = sketch_name else {
        if stored.is_some() {
            return Err(fail(
                "sketch points need a `sketch` (or `Sketch1/P3` names)",
            ));
        }
        return Ok((None, None));
    };
    let id = crate::ops::sketch_id(s, &name)?;
    // Défaut à la création (revue R-804) : points isolés **et** centres des cercles et
    // des arcs — une esquisse de positions faite de cercles marche telle quelle. La
    // règle est enregistrée : les documents existants (sans `sketch_points`) gardent
    // les points isolés.
    let stored = stored.or_else(|| Some(Value::Text("isolated_and_centers".into())));
    Ok((Some(id), stored))
}

/// Tip of a body given by name (or one of its features).
pub(crate) fn body_tip(s: &Session, name: &str) -> Result<ObjectId, OpError> {
    find_body(&s.doc, name)
        .map_err(fail)?
        .tip_id()
        .ok_or_else(|| fail("body without tip"))
}

pub(crate) fn body_name(s: &Session, id: ObjectId) -> String {
    let n = s.doc.get(id).map(|o| o.name.clone()).unwrap_or_default();
    find_body(&s.doc, &n).map(|b| b.name).unwrap_or(n)
}

/// Stored selection of the face `face` of a body: the given `body`, else `default`,
/// else the latest body having that face. Returns the support feature too.
pub(crate) fn capture_face(
    s: &mut Session,
    body: Option<&str>,
    default: Option<ObjectId>,
    face: &str,
) -> Result<(ObjectId, EdgeSelection), OpError> {
    let id: TopoId = face.trim().parse().map_err(fail)?;
    let candidates: Vec<ObjectId> = match (body, default) {
        (Some(b), _) => vec![body_tip(s, b)?],
        (None, Some(d)) => vec![d],
        (None, None) => bodies(&s.doc)
            .iter()
            .rev()
            .filter_map(|b| b.tip_id())
            .collect(),
    };
    if candidates.is_empty() {
        return Err(fail("the part has no body yet"));
    }
    for first in &candidates {
        // Pointe en erreur (fonction « à réparer »…) : dernière version valide du corps.
        let mut tip = *first;
        let sh = loop {
            match shape(s, tip) {
                Ok(sh) => break sh,
                Err(e) => match s.doc.get(tip).and_then(crate::feature::chain_target) {
                    Some(prev) if body.is_none() && default.is_none() => tip = prev,
                    _ => return Err(e),
                },
            }
        };
        let tip = &tip;
        if let Some(d) = sh.faces.iter().find(|f| f.id == id) {
            return Ok((*tip, EdgeSelection::face(d)));
        }
        // Nom d'origine d'une face renommée par une opération booléenne ultérieure
        // (`Extrude1/end` → `Extrude3/in0(Extrude1/end)`) : accepté s'il est unique.
        let mut heirs = sh.faces.iter().filter(|f| f.id.descends_from(&id));
        if let (Some(d), None) = (heirs.next(), heirs.next()) {
            return Ok((*tip, EdgeSelection::face(d)));
        }
    }
    Err(fail(format!(
        "{} has no face `{id}` (list them with design.face.list)",
        match candidates.as_slice() {
            [one] => format!("body `{}`", body_name(s, *one)),
            _ => "no body".to_string(),
        }
    )))
}

pub(crate) fn selection_json(sel: &[EdgeSelection]) -> Result<Value, OpError> {
    Ok(Value::Json(serde_json::to_value(sel).map_err(fail)?))
}

/// Placement properties (`plane`, `plane_offset`, `face` + `support`) of a feature.
pub(crate) fn placement_props(
    s: &mut Session,
    mut o: Object,
    place: &PlacementArgs<'_>,
    target: Option<ObjectId>,
) -> Result<Object, OpError> {
    if let Some(f) = place.face {
        if place.plane.is_some() {
            return Err(fail("give either `plane` or `face`, not both"));
        }
        let (support, sel) = capture_face(s, place.body.as_deref(), target, f)?;
        let built = shape(s, support)?;
        let ids = [sel.id.parse::<TopoId>().map_err(fail)?];
        crate::placement::planar_faces(&built, &ids).map_err(fail)?;
        o = o
            .with("face", selection_json(&[sel])?)
            .with("support", Value::Ref(support));
    } else if let Some(p) = place.plane {
        o = o.with("plane", plane_ref(s, p, "plane")?);
    }
    if let Some(off) = place.plane_offset {
        o = o.with("plane_offset", expr_value(off, "plane_offset", "mm")?);
    }
    Ok(o)
}

/// Extent properties of an extrusion.
#[allow(clippy::too_many_arguments)]
pub(crate) fn extent_props(
    s: &mut Session,
    mut o: Object,
    extent: &Option<String>,
    distance: &Option<serde_json::Value>,
    up_to: &Option<String>,
    up_to_face: &Option<String>,
    target: Option<&str>,
    operation: Option<&str>,
) -> Result<Object, OpError> {
    let ext = extent
        .as_deref()
        .map(|e| e.trim().to_ascii_lowercase().replace([' ', '-'], "_"))
        .unwrap_or_else(|| {
            if up_to.is_some() || up_to_face.is_some() {
                "up_to".into()
            } else {
                "blind".into()
            }
        });
    match ext.as_str() {
        "blind" => {
            // Distance absente : valeur manquante désignée (code et clé), pas un échec
            // générique (revue doc 19, lot F, R-1301).
            let d = distance.as_ref().ok_or_else(|| {
                crate::ops::missing_value(
                    "distance",
                    "missing `distance` (or choose another `extent`)",
                )
            })?;
            o = o.with("distance", expr_value(d, "distance", "mm")?);
        }
        "through_all" | "up_to_next" => {
            if crate::ops::parse_op(operation)? == Operation::New {
                return Err(fail(format!(
                    "extent `{ext}` needs a target body (operation join, cut or intersect)"
                )));
            }
            o = o.with("extent", Value::Text(ext.clone()));
        }
        "up_to" => {
            o = o.with("extent", Value::Text(ext.clone()));
            match (up_to, up_to_face) {
                (Some(p), None) => o = o.with("up_to", plane_ref(s, p, "up_to")?),
                (None, Some(f)) => {
                    let op = match crate::ops::parse_op(operation)? {
                        // Face limite : `auto` vise d'emblée le corps qui la porte (lot K1).
                        Operation::Auto => Operation::Join,
                        op => op,
                    };
                    let tip =
                        crate::ops::resolve_target(&s.doc, op, target, None)?.ok_or_else(|| {
                            fail("`up_to_face` needs a target body (operation join or cut)")
                        })?;
                    let (_, sel) = capture_face(s, None, Some(tip), f)?;
                    o = o.with("up_to_face", selection_json(&[sel])?);
                }
                _ => {
                    return Err(fail(
                        "extent `up_to` needs exactly one of `up_to` (a plane) or `up_to_face`",
                    ));
                }
            }
        }
        other => {
            return Err(fail(format!(
                "unknown extent `{other}` (expected blind, through_all, up_to or up_to_next)"
            )));
        }
    }
    Ok(o)
}

/// Adds a feature after checking that it evaluates (all-or-nothing, one undo step).
pub(crate) fn add_checked(s: &mut Session, o: Object, label: String) -> Result<ObjectId, OpError> {
    let id = o.id;
    let origin = s.origin.clone();
    let features = &s.features;
    s.doc.group(label.clone(), origin.clone(), |doc| {
        doc.transact(label, origin, |t| t.add(o))?;
        doc.recompute(features);
        match doc.state(id) {
            ObjectState::Error(m) | ObjectState::Blocked(m) => Err(fail(m)),
            _ => Ok(()),
        }
    })?;
    Ok(id)
}

#[derive(Serialize, JsonSchema)]
struct DatumCreated {
    /// Name of the construction object.
    name: String,
    /// `design.plane`, `design.axis` or `design.point`.
    kind: String,
    /// Its geometry (`frame` / `origin` / `normal`, `origin` / `direction` or
    /// `position`, mm).
    geometry: serde_json::Value,
    /// Objects created (uniform form).
    created: Vec<Created>,
}

fn datum_created(s: &Session, id: ObjectId) -> DatumCreated {
    let o = s.doc.get(id);
    let geometry = s
        .doc
        .outputs(id)
        .map(|out| {
            let mut m = serde_json::Map::new();
            for (k, v) in out {
                if let Value::Json(j) = v {
                    m.insert(k.clone(), j.clone());
                }
            }
            serde_json::Value::Object(m)
        })
        .unwrap_or_default();
    DatumCreated {
        name: o.map(|o| o.name.clone()).unwrap_or_default(),
        kind: o.map(|o| o.kind.clone()).unwrap_or_default(),
        geometry,
        created: o.map(Created::object).into_iter().collect(),
    }
}

#[derive(Serialize, JsonSchema)]
pub(crate) struct BodyOpCreated {
    /// Name of the new feature.
    name: String,
    /// Body it modifies.
    body: String,
    /// `shell`, `hole`, `pattern`, `mirror` or `thread`.
    operation: String,
    /// Feature-specific results: `open_faces` (shell), `holes`, `hole_diameter`,
    /// `threads` (hole, thread: threads with their faces), `thread_check`,
    /// `gauge_plane`, `face_measure`, `thread_axis` (thread), `instances` (pattern,
    /// mirror).
    details: serde_json::Value,
    /// Objects created (uniform form).
    created: Vec<Created>,
}

pub(crate) fn body_op_created(s: &Session, id: ObjectId, what: &str) -> BodyOpCreated {
    let o = s.doc.get(id);
    let mut details = serde_json::Map::new();
    if let Some(out) = s.doc.outputs(id) {
        for key in [
            "open_faces",
            "holes",
            "hole_diameter",
            "frame",
            "hole_axes",
            "threads",
            "thread_check",
            "gauge_plane",
            "face_measure",
            "face_sizing",
            "thread_axis",
            "instances",
            "volume",
        ] {
            if let Some(v) = out.get(key) {
                let j = match v {
                    Value::Json(j) => j.clone(),
                    Value::Int(i) => json!(i),
                    Value::Quantity(q) => json!(q.to_string()),
                    Value::List(l) => {
                        json!(l.iter().map(crate::feature::plain_text).collect::<Vec<_>>())
                    }
                    other => json!(other.to_string()),
                };
                details.insert(key.to_string(), j);
            }
        }
    }
    if let Some(note) = o.and_then(|o| iso7_tapping_note(s, o)) {
        details.insert("note".into(), json!(note));
    }
    BodyOpCreated {
        name: o.map(|o| o.name.clone()).unwrap_or_default(),
        body: body_name(s, id),
        operation: what.into(),
        details: serde_json::Value::Object(details),
        created: o.map(Created::object).into_iter().collect(),
    }
}

impl BodyOpCreated {
    /// Adds the features created in the same step (doc 19 R-1203): their objects go to
    /// `created`, their names to `details.features` (this one first).
    pub(crate) fn merge(&mut self, more: Vec<BodyOpCreated>) {
        if more.is_empty() {
            return;
        }
        let mut names = vec![json!(self.name)];
        for m in more {
            names.push(json!(m.name));
            self.created.extend(m.created);
        }
        if let Some(d) = self.details.as_object_mut() {
            d.insert("features".into(), serde_json::Value::Array(names));
        }
    }
}

/// Note when an external-only ISO 7 designation (`R 1/2`) was given for a tapped hole
/// or an internal thread: the tapping made is Rp (default) or Rc (doc 17, E-60).
fn iso7_tapping_note(s: &Session, o: &Object) -> Option<String> {
    let text = |k: &str| match o.props.get(k) {
        Some(Value::Text(t)) => Some(t.clone()),
        _ => None,
    };
    let designation = if o.kind == crate::bodyops::HOLE_KIND {
        (text("hole_type").as_deref() == Some("tapped")).then(|| text("size"))??
    } else if o.kind == crate::thread_feature::THREAD_KIND {
        let threads: Vec<crate::threads::Thread> = match s.doc.outputs(o.id)?.get("threads")? {
            Value::Json(j) => serde_json::from_value(j.clone()).ok()?,
            _ => return None,
        };
        if !threads.first()?.is_internal() {
            return None;
        }
        text("designation")?
    } else {
        return None;
    };
    crate::threads::internal_designation(&designation).ok()?.1
}

/// Target tip of a new body feature: `target`, else the latest body.
pub(crate) fn target_tip(
    s: &Session,
    target: Option<&str>,
    what: &str,
) -> Result<ObjectId, OpError> {
    match target {
        Some(t) => body_tip(s, t),
        None => last_body_tip(&s.doc).ok_or_else(|| {
            fail(format!(
                "the part has no body yet: create one (design.extrude…) before adding a {what}"
            ))
        }),
    }
}

// ------------------------------------------------------------------- parameters

#[derive(Deserialize, JsonSchema)]
struct PlaneParams {
    /// Name (generated when omitted: `Plane1`…).
    #[serde(default)]
    name: Option<String>,
    /// `offset` (default: from `base` or `face`, by `distance`), `three_points`
    /// (`points`) or `angle` (contains `axis`, at `angle` from `base`).
    #[serde(default)]
    method: Option<String>,
    /// Base plane: `XY`, `XZ`, `YZ` or a construction plane name.
    #[serde(default)]
    base: Option<String>,
    /// Planar face to offset from (persistent name) instead of `base`.
    #[serde(default)]
    face: Option<String>,
    /// Body holding `face` (default: the body that has it).
    #[serde(default)]
    body: Option<String>,
    /// Offset distance along the normal: number (mm) or expression; default 0.
    #[serde(default)]
    distance: Option<serde_json::Value>,
    /// Three points (`three_points`): each `[x, y, z]` in mm or a construction point.
    #[serde(default)]
    points: Vec<serde_json::Value>,
    /// Axis lying in the base plane (`angle`): `X`, `Y`, `Z` or a construction axis.
    #[serde(default)]
    axis: Option<String>,
    /// Angle from the base plane (`angle`): number (degrees) or expression.
    #[serde(default)]
    angle: Option<serde_json::Value>,
    /// Reverse the normal.
    #[serde(default)]
    flip: bool,
}

#[derive(Deserialize, JsonSchema)]
struct AxisParams {
    /// Name (generated when omitted: `Axis1`…).
    #[serde(default)]
    name: Option<String>,
    /// `two_points` (default), `edge` (straight edge), `planes` (intersection of two
    /// planes) or `cylinder` (axis of a cylindrical face).
    #[serde(default)]
    method: Option<String>,
    /// Two points (`two_points`): each `[x, y, z]` in mm or a construction point.
    #[serde(default)]
    points: Vec<serde_json::Value>,
    /// Straight edge (`edge`): persistent name, see design.edge.list.
    #[serde(default)]
    edge: Option<String>,
    /// Cylindrical face (`cylinder`): persistent name.
    #[serde(default)]
    face: Option<String>,
    /// Two planes (`planes`): `XY`, `XZ`, `YZ` or construction plane names.
    #[serde(default)]
    planes: Vec<String>,
    /// Body holding `edge` / `face` (default: the latest body).
    #[serde(default)]
    body: Option<String>,
    /// Reverse the direction.
    #[serde(default)]
    flip: bool,
}

#[derive(Deserialize, JsonSchema)]
struct PointParams {
    /// Name (generated when omitted: `Point1`…).
    #[serde(default)]
    name: Option<String>,
    /// X coordinate: number (mm) or expression (default 0).
    #[serde(default)]
    x: Option<serde_json::Value>,
    /// Y coordinate.
    #[serde(default)]
    y: Option<serde_json::Value>,
    /// Z coordinate.
    #[serde(default)]
    z: Option<serde_json::Value>,
    /// A vertex of a body instead (persistent name: its faces joined by `&`).
    #[serde(default)]
    vertex: Option<String>,
    /// Body holding `vertex` (default: the latest body).
    #[serde(default)]
    body: Option<String>,
    /// A sketch point instead (`Sketch1/P3`, see design.sketch.points): the point
    /// follows the sketch.
    #[serde(default)]
    sketch_point: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct ShellParams {
    /// Feature name (generated when omitted: `Shell1`…).
    #[serde(default)]
    name: Option<String>,
    /// Body (or one of its features) to hollow; default: the latest body.
    #[serde(default)]
    target: Option<String>,
    /// Faces to remove (open faces), by persistent name; none = closed hollow body.
    #[serde(default)]
    faces: Vec<String>,
    /// Wall thickness: number (mm) or expression such as `"2 mm"`.
    thickness: serde_json::Value,
}

#[derive(Deserialize, JsonSchema)]
struct HoleParams {
    /// Feature name (generated when omitted: `Hole1`…).
    #[serde(default)]
    name: Option<String>,
    /// Body (or one of its features) to drill; default: the latest body.
    #[serde(default)]
    target: Option<String>,
    /// Planar face the holes start from (persistent name, see design.face.list).
    face: String,
    /// Hole centres `[[u, v], …]` in mm, in the face's canonical frame (for a face
    /// parallel to XY: u = X, v = Y).
    #[serde(default)]
    positions: Vec<[f64; 2]>,
    /// Or a sketch whose points are the hole centres (a sketch with its own support is
    /// projected on the face; one without support is read in the face frame). The
    /// holes follow the sketch when it changes.
    #[serde(default)]
    sketch: Option<String>,
    /// Which points of `sketch`: `isolated` (points used by no line, circle or arc),
    /// `centers` (circle and arc centres), `isolated_and_centers` (default), `all` (every
    /// point, end points included; coincident points once), or a list of points
    /// (`[3, 7]`, `["P3", "Sketch1/P7"]`).
    #[serde(default)]
    sketch_points: Option<serde_json::Value>,
    /// Or individual sketch points `["Sketch1/P3", "Sketch1/P7"]` (one sketch; sets
    /// `sketch` and `sketch_points`).
    #[serde(default)]
    points: Vec<String>,
    /// Nature of the hole: `simple` (default, free `diameter`), `clearance` (screw
    /// clearance hole: `size` and `fit`) or `tapped`. Combines with any `entry`. The
    /// older values `counterbore` / `countersink` still mean a clearance hole with that
    /// entry.
    #[serde(default)]
    hole_type: Option<String>,
    /// Entry form: `simple` (default), `counterbore`, `countersink`,
    /// `counterbore_countersink` (counterbore with a countersunk top edge: give
    /// `csink_diameter` too) or `chamfer` (45° entry chamfer of length `chamfer`).
    #[serde(default)]
    entry: Option<String>,
    /// Entry chamfer length (radial = axial, 45°), for `entry` `chamfer`.
    #[serde(default)]
    chamfer: Option<serde_json::Value>,
    /// Bottom of a blind hole: `point` (default, drill point `drill_point`) or `flat`.
    #[serde(default)]
    bottom: Option<String>,
    /// Planar face the hole goes up to (`extent` `up_to_face`), persistent name.
    #[serde(default)]
    up_to_face: Option<String>,
    /// Size. Simple, clearance holes and their entries: ISO metric `M2` … `M24`.
    /// Tapped holes: any thread designation (`M6`, `M10x1.25`, `1/4-20 UNC`,
    /// `#10-32 UNF`, `G 1/2`, `Rc 1/2`, `Rp 3/8`, `1/2-14 NPT`, `PT 1/2`…; see
    /// design.thread.sizes).
    #[serde(default)]
    size: Option<String>,
    /// Drill diameter instead of the standard one: number (mm) or expression.
    #[serde(default)]
    diameter: Option<serde_json::Value>,
    /// Clearance series (ISO 273): `close`, `normal` (default) or `loose`.
    #[serde(default)]
    fit: Option<String>,
    /// `blind` (default, with `depth`), `through_all` or `up_to_face` (with
    /// `up_to_face`).
    #[serde(default)]
    extent: Option<String>,
    /// Depth of a blind hole (cylindrical part, without the drill point), from the face.
    #[serde(default)]
    depth: Option<serde_json::Value>,
    /// Drill point angle (default 118 deg; 180 = flat bottom).
    #[serde(default)]
    drill_point: Option<serde_json::Value>,
    /// Tapped holes: thread length, from the bottom of the entry (default: bore depth −
    /// 3 pitches; whole hole when through). At most the depth below the entry.
    #[serde(default)]
    thread_depth: Option<serde_json::Value>,
    /// Tapped holes: tolerance class (default: `6H` metric, `2B` Unified).
    #[serde(default)]
    tolerance_class: Option<String>,
    /// Tapped holes: drilling practice, `straight` (default: drill at the tap drill
    /// diameter) or `taper_ream` (taper threads Rc / NPT: 1:16 reamed cone).
    #[serde(default)]
    drill_practice: Option<String>,
    /// Tapped holes: `right` (default) or `left`.
    #[serde(default)]
    hand: Option<String>,
    /// Counterbore diameter (default: DIN 974-1 for ISO 4762).
    #[serde(default)]
    cbore_diameter: Option<serde_json::Value>,
    /// Counterbore depth (default: ISO 4762 head height).
    #[serde(default)]
    cbore_depth: Option<serde_json::Value>,
    /// Countersink diameter (default: ISO 15065).
    #[serde(default)]
    csink_diameter: Option<serde_json::Value>,
    /// Countersink angle (default 90 deg).
    #[serde(default)]
    csink_angle: Option<serde_json::Value>,
    /// Tapped holes: `custom` for a custom thread described by the properties below
    /// instead of `size` (same properties as design.thread; revue doc 19, lot H2, R-1551).
    #[serde(default)]
    standard: Option<String>,
    /// Custom thread: starting size, informative (`M10x1.5`).
    #[serde(default)]
    base: Option<String>,
    /// Custom thread: nominal (major) diameter.
    #[serde(default)]
    major_diameter: Option<serde_json::Value>,
    /// Custom thread: pitch (mm).
    #[serde(default)]
    pitch: Option<serde_json::Value>,
    /// Custom thread: threads per inch, instead of `pitch`.
    #[serde(default)]
    tpi: Option<f64>,
    /// Custom thread: included flank angle (default 60 deg).
    #[serde(default)]
    flank_angle: Option<serde_json::Value>,
    /// Custom thread: taper on the diameter (`none`, `1:16`…).
    #[serde(default)]
    taper: Option<serde_json::Value>,
    /// Custom thread: radial thread depth (default 5H/8).
    #[serde(default)]
    profile_depth: Option<serde_json::Value>,
    /// Tapped holes: number of starts (1 to 16).
    #[serde(default)]
    starts: Option<u32>,
    /// Custom thread: major diameter, minimum (limits `major_min` … `minor_max`).
    #[serde(default)]
    major_min: Option<serde_json::Value>,
    /// Custom thread: major diameter, maximum.
    #[serde(default)]
    major_max: Option<serde_json::Value>,
    /// Custom thread: pitch diameter, minimum.
    #[serde(default)]
    pitch_min: Option<serde_json::Value>,
    /// Custom thread: pitch diameter, maximum.
    #[serde(default)]
    pitch_max: Option<serde_json::Value>,
    /// Custom thread: minor diameter, minimum.
    #[serde(default)]
    minor_min: Option<serde_json::Value>,
    /// Custom thread: minor diameter, maximum.
    #[serde(default)]
    minor_max: Option<serde_json::Value>,
    /// Custom thread: name shown next to its neutral designation.
    #[serde(default)]
    custom_name: Option<String>,
    /// Tapped holes: `cosmetic` (default: the thread is recorded on the wall) or
    /// `modeled` (the thread is cut in each wall; parallel threads).
    #[serde(default)]
    representation: Option<String>,
    /// Modelled tapped holes: profile `basic` (default), `mean` or `print` (3D printing,
    /// with `clearance`).
    #[serde(default)]
    profile: Option<String>,
    /// Modelled tapped holes, profile `print`: radial clearance (default 0.1 mm).
    #[serde(default)]
    clearance: Option<serde_json::Value>,
}

#[derive(Deserialize, JsonSchema)]
struct PatternParams {
    /// Feature name (generated when omitted: `Pattern1`…).
    #[serde(default)]
    name: Option<String>,
    /// Body (or one of its features) to modify; default: the latest body.
    #[serde(default)]
    target: Option<String>,
    /// `linear` (default) or `circular`.
    #[serde(default)]
    pattern: Option<String>,
    /// Features to repeat (extrusions, revolutions, holes); none = the whole body.
    #[serde(default)]
    seeds: Vec<String>,
    /// Linear: first direction (`X`, `Y`, `Z`, `-X`… or a construction axis).
    #[serde(default)]
    direction: Option<String>,
    /// Number of instances, the seed included (first direction, or circular).
    count: serde_json::Value,
    /// Linear: distance between instances: number (mm) or expression.
    #[serde(default)]
    spacing: Option<serde_json::Value>,
    /// Linear: second direction (optional).
    #[serde(default)]
    direction2: Option<String>,
    /// Linear: number of instances along the second direction.
    #[serde(default)]
    count2: Option<serde_json::Value>,
    /// Linear: spacing along the second direction.
    #[serde(default)]
    spacing2: Option<serde_json::Value>,
    /// Circular: axis (`X`, `Y`, `Z` through the origin, or a construction axis).
    #[serde(default)]
    axis: Option<String>,
    /// Circular: total angle (default 360 deg, spread over `count`; a smaller angle is
    /// spread over `count − 1` gaps).
    #[serde(default)]
    angle: Option<serde_json::Value>,
}

#[derive(Deserialize, JsonSchema)]
struct MirrorParams {
    /// Feature name (generated when omitted: `Mirror1`…).
    #[serde(default)]
    name: Option<String>,
    /// Body (or one of its features) to modify; default: the latest body.
    #[serde(default)]
    target: Option<String>,
    /// Mirror plane: `XY`, `XZ`, `YZ` or a construction plane name.
    #[serde(default)]
    plane: Option<String>,
    /// Or a planar face of the target body (persistent name).
    #[serde(default)]
    face: Option<String>,
    /// Features to mirror (extrusions, revolutions, holes); none = the whole body.
    #[serde(default)]
    seeds: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
struct DeleteParams {
    /// Feature (or any object) to delete.
    feature: String,
    /// When the next feature of the same body builds on it, re-attach that feature to
    /// the previous version of the body (default `true`); `false` refuses instead.
    #[serde(default = "yes")]
    reconnect: bool,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, JsonSchema)]
struct DeleteResult {
    /// Objects deleted.
    deleted: Vec<String>,
    /// Features re-attached to the previous version of the body: `[feature, new target]`.
    reconnected: Vec<(String, String)>,
}

fn count_value(v: &serde_json::Value, what: &str) -> Result<Value, OpError> {
    match v {
        serde_json::Value::Number(n) => {
            let i = n
                .as_i64()
                .ok_or_else(|| fail(format!("`{what}` must be a whole number")))?;
            Ok(Value::Int(i))
        }
        serde_json::Value::String(t) => Ok(Value::Expr(t.trim().to_string())),
        _ => Err(fail(format!(
            "`{what}` must be a whole number or an expression"
        ))),
    }
}

fn seeds_value(s: &Session, seeds: &[String]) -> Result<Option<Value>, OpError> {
    if seeds.is_empty() {
        return Ok(None);
    }
    let mut ids = Vec::new();
    for n in seeds {
        let o = s.doc.resolve(n)?;
        if !is_design_kind(&o.kind) {
            return Err(fail(format!("seed `{n}` is a {}, not a feature", o.kind)));
        }
        ids.push(o.id);
    }
    Ok(Some(Value::Refs(ids)))
}

fn capture_named_edge(built: &Arc<BuiltShape>, text: &str) -> Result<EdgeSelection, OpError> {
    let id: EdgeId = text.trim().parse().map_err(fail)?;
    let topo = built.solid.topology();
    let d = topo
        .edges
        .iter()
        .find(|e| e.descriptor.id == id)
        .ok_or_else(|| fail(format!("no edge `{id}` (list them with design.edge.list)")))?;
    Ok(EdgeSelection::edge(&d.descriptor))
}

// ------------------------------------------------------------------ registration

pub(crate) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.plane",
        "Construction plane",
        "Creates a construction plane (`design.plane`): offset from XY/XZ/YZ, another \
         construction plane or a planar face of a body; through three points; or \
         containing an axis at an angle from a base plane. Sketches, extrusions and \
         revolutions can be placed on it (`plane`), mirrors use it, extrusions can stop \
         at it (`up_to`). Its geometry follows parameter changes; a lost face reference \
         puts it in the \"needs repair\" state.",
        Risk::Write,
        vec![
            ("10 mm above XY", json!({"base": "XY", "distance": "10 mm"})),
            ("On the top face of a body", json!({"face": "Extrude1/end"})),
            (
                "Through three points",
                json!({"method": "three_points", "points": [[0, 0, 0], [10, 0, 0], [0, 10, 5]]}),
            ),
            (
                "Tilted 30° about X",
                json!({"method": "angle", "base": "XY", "axis": "X", "angle": "30 deg"}),
            ),
        ],
        |s, p: PlaneParams| {
            recompute(s);
            let name = new_name(s, p.name.clone(), "Plane")?;
            let method = p.method.clone().unwrap_or_else(|| "offset".into());
            let mut o = Object::new(PLANE_KIND, name.clone())
                .with("method", Value::Text(method.trim().to_ascii_lowercase()));
            match method.trim().to_ascii_lowercase().as_str() {
                "offset" => {
                    if let Some(f) = &p.face {
                        let (support, sel) = capture_face(s, p.body.as_deref(), None, f)?;
                        o = o
                            .with("face", selection_json(&[sel])?)
                            .with("support", Value::Ref(support));
                    } else {
                        let b = p.base.clone().unwrap_or_else(|| "XY".into());
                        o = o.with("base", plane_ref(s, &b, "base")?);
                    }
                    if let Some(d) = &p.distance {
                        o = o.with("distance", expr_value(d, "distance", "mm")?);
                    }
                }
                "three_points" => {
                    if p.points.len() != 3 {
                        return Err(fail("`three_points` needs exactly 3 `points`"));
                    }
                    let pts = p
                        .points
                        .iter()
                        .map(|v| point_ref(s, v, "points"))
                        .collect::<Result<Vec<_>, _>>()?;
                    o = o.with("points", Value::List(pts));
                }
                "angle" => {
                    let b = p.base.clone().unwrap_or_else(|| "XY".into());
                    o = o.with("base", plane_ref(s, &b, "base")?);
                    let a = p.axis.as_deref().ok_or_else(|| fail("missing `axis`"))?;
                    o = o.with("axis", axis_ref(s, a, "axis")?);
                    let ang = p.angle.as_ref().ok_or_else(|| fail("missing `angle`"))?;
                    o = o.with("angle", expr_value(ang, "angle", "deg")?);
                }
                other => {
                    return Err(fail(format!(
                        "unknown plane method `{other}` (expected offset, three_points or angle)"
                    )));
                }
            }
            if p.flip {
                o = o.with("flip", Value::Bool(true));
            }
            let id = add_checked(s, o, format!("Plane {name}"))?;
            Ok(datum_created(s, id))
        },
    ));

    r.register(TypedOp::new(
        "design.axis",
        "Construction axis",
        "Creates a construction axis (`design.axis`): through two points, along a \
         straight edge, at the intersection of two planes, or on the axis of a \
         cylindrical face (hole, boss). Revolutions turn about it, circular patterns \
         repeat about it, linear patterns follow it.",
        Risk::Write,
        vec![
            (
                "Through two points",
                json!({"points": [[0, 0, 0], [0, 0, 10]]}),
            ),
            (
                "Along an edge",
                json!({"method": "edge", "edge": "Extrude1/end & Extrude1/side[1:2]"}),
            ),
            (
                "Axis of a hole",
                json!({"method": "cylinder", "face": "Hole1/rev[1:4]"}),
            ),
            (
                "Intersection of two planes",
                json!({"method": "planes", "planes": ["XZ", "Plane1"]}),
            ),
        ],
        |s, p: AxisParams| {
            recompute(s);
            let name = new_name(s, p.name.clone(), "Axis")?;
            let method = p
                .method
                .clone()
                .unwrap_or_else(|| "two_points".into())
                .trim()
                .to_ascii_lowercase();
            let mut o = Object::new(AXIS_KIND, name.clone()).with("method", Value::Text(method.clone()));
            match method.as_str() {
                "two_points" => {
                    if p.points.len() != 2 {
                        return Err(fail("`two_points` needs exactly 2 `points`"));
                    }
                    let pts = p
                        .points
                        .iter()
                        .map(|v| point_ref(s, v, "points"))
                        .collect::<Result<Vec<_>, _>>()?;
                    o = o.with("points", Value::List(pts));
                }
                "edge" => {
                    let e = p.edge.as_deref().ok_or_else(|| fail("missing `edge`"))?;
                    let tip = target_tip(s, p.body.as_deref(), "construction axis")?;
                    let built = shape(s, tip)?;
                    let sel = capture_named_edge(&built, e)?;
                    o = o
                        .with("edge", selection_json(&[sel])?)
                        .with("support", Value::Ref(tip));
                }
                "cylinder" => {
                    let f = p.face.as_deref().ok_or_else(|| fail("missing `face`"))?;
                    let (tip, sel) = capture_face(s, p.body.as_deref(), None, f)?;
                    o = o
                        .with("face", selection_json(&[sel])?)
                        .with("support", Value::Ref(tip));
                }
                "planes" => {
                    if p.planes.len() != 2 {
                        return Err(fail("`planes` needs exactly 2 planes"));
                    }
                    let pl = p
                        .planes
                        .iter()
                        .map(|t| plane_ref(s, t, "planes"))
                        .collect::<Result<Vec<_>, _>>()?;
                    o = o.with("planes", Value::List(pl));
                }
                other => {
                    return Err(fail(format!(
                        "unknown axis method `{other}` (expected two_points, edge, planes or cylinder)"
                    )));
                }
            }
            if p.flip {
                o = o.with("flip", Value::Bool(true));
            }
            let id = add_checked(s, o, format!("Axis {name}"))?;
            Ok(datum_created(s, id))
        },
    ));

    r.register(TypedOp::new(
        "design.point",
        "Construction point",
        "Creates a construction point (`design.point`) from coordinates (expressions \
         allowed, so it follows parameters), on a vertex of a body or on a sketch point \
         (`sketch_point`: `Sketch1/P3`, in the frame of the sketch support; it follows \
         the sketch). Points define planes (three points) and axes (two points).",
        Risk::Write,
        vec![
            ("Coordinates", json!({"x": 10, "y": "width / 2", "z": 0})),
            (
                "On a vertex",
                json!({"vertex": "Extrude1/end & Extrude1/side[1:1] & Extrude1/side[1:2]"}),
            ),
        ],
        |s, p: PointParams| {
            recompute(s);
            let name = new_name(s, p.name.clone(), "Point")?;
            let mut o = Object::new(POINT_KIND, name.clone());
            if let Some(sp) = &p.sketch_point {
                let (sk, id) = crate::sketch_place::parse_point_ref(sp).map_err(fail)?;
                let sk =
                    sk.ok_or_else(|| fail("`sketch_point` must name its sketch: `Sketch1/P3`"))?;
                o = o
                    .with("method", Value::Text("sketch_point".into()))
                    .with("sketch", Value::Ref(crate::ops::sketch_id(s, &sk)?))
                    .with("point", Value::Int(i64::from(id)));
            } else if let Some(v) = &p.vertex {
                let tip = target_tip(s, p.body.as_deref(), "construction point")?;
                let built = shape(s, tip)?;
                let id: VertexId = v.trim().parse().map_err(fail)?;
                let topo = built.solid.topology();
                let d = topo
                    .vertices
                    .iter()
                    .find(|x| x.descriptor.id == id)
                    .ok_or_else(|| {
                        fail(format!("no vertex `{id}` on body `{}`", body_name(s, tip)))
                    })?;
                let sel = crate::datum::vertex_selection(&d.descriptor);
                o = o
                    .with("method", Value::Text("vertex".into()))
                    .with("vertex", selection_json(&[sel])?)
                    .with("support", Value::Ref(tip));
            } else {
                o = o.with("method", Value::Text("coordinates".into()));
                for (k, v) in [("x", &p.x), ("y", &p.y), ("z", &p.z)] {
                    if let Some(v) = v {
                        o = o.with(k, expr_value(v, k, "mm")?);
                    }
                }
            }
            let id = add_checked(s, o, format!("Point {name}"))?;
            Ok(datum_created(s, id))
        },
    ));

    r.register(TypedOp::new(
        "design.shell",
        "Hollow a body (shell)",
        "Creates a `design.shell` feature: the body is hollowed with a uniform wall \
         `thickness`, the given faces being removed (open). Every planar facet is offset \
         inwards; curved faces (faceted) work when their facets meet regularly \
         (cylinders, spheres from a revolution). Refused, with the location, when the \
         walls would cross (thickness too large) or at a pointed vertex where more than \
         three faces meet. Inner faces are named `Shell1/offset(<face>)`; the other faces \
         keep their names. Nothing is created if the shell fails.",
        Risk::Write,
        vec![
            (
                "Open box, 2 mm walls",
                json!({"faces": ["Extrude1/end"], "thickness": "2 mm"}),
            ),
            ("Closed hollow body", json!({"thickness": 1.5})),
        ],
        |s, p: ShellParams| {
            recompute(s);
            let tip = target_tip(s, p.target.as_deref(), "shell")?;
            let mut sels = Vec::new();
            for f in &p.faces {
                sels.push(capture_face(s, None, Some(tip), f)?.1);
            }
            let name = new_name(s, p.name.clone(), "Shell")?;
            let o = Object::new(SHELL_KIND, name.clone())
                .with("target", Value::Ref(tip))
                .with("faces", selection_json(&sels)?)
                .with("thickness", expr_value(&p.thickness, "thickness", "mm")?);
            let id = add_checked(s, o, format!("Shell {}", body_name(s, tip)))?;
            Ok(body_op_created(s, id, "shell"))
        },
    ));

    r.register(TypedOp::new(
        "design.hole",
        "Hole wizard",
        "Creates a `design.hole` feature: ISO metric holes drilled into a planar face at \
         the given positions (or at the isolated points of a sketch). Three independent \
         choices combine freely: the entry (`entry`: simple, counterbore — ISO 4762 \
         screws, DIN 974-1 —, countersink — 90°, ISO 15065 / ISO 10642 —, counterbore \
         with a countersunk edge, or 45° chamfer), the hole (`hole_type`: simple, \
         clearance or tapped) and the bottom (`extent`: blind with a drill point or a \
         flat `bottom`, through all, or up to a planar face). A counterbored tapped hole \
         or a countersunk clearance hole is one feature. Clearance diameters follow \
         ISO 273 (`fit`). Tapped holes accept every thread family of design.thread \
         (ISO metric coarse / fine, UNC / UNF / UNEF, G, Rc / Rp, NPT, JIS / GB names): \
         the hole is drilled at the usual tap drill diameter (or reamed 1:16 for Rc / \
         NPT with `drill_practice` `taper_ream`) and carries a cosmetic thread \
         (designation, pitch, class, length, drilling practice…) recorded on its faces \
         for drawings, or, with `representation` `modeled`, a thread cut in each wall \
         (parallel threads; profile `print` with its `clearance` for 3D printing). \
         Positions are in \
         the face's canonical frame (for a face parallel to XY: u = X, v = Y).",
        Risk::Write,
        vec![
            (
                "Two M6 tapped holes, 12 mm deep",
                json!({"face": "Extrude1/end", "positions": [[10, 10], [40, 10]], "hole_type": "tapped", "size": "M6", "depth": "12 mm"}),
            ),
            (
                "1/2-14 NPT port, taper reamed",
                json!({"face": "Extrude1/end", "positions": [[20, 20]], "hole_type": "tapped", "size": "1/2-14 NPT", "depth": "25 mm", "drill_practice": "taper_ream"}),
            ),
            (
                "Counterbored M8, through",
                json!({"face": "Extrude1/end", "positions": [[25, 25]], "hole_type": "clearance", "entry": "counterbore", "size": "M8", "extent": "through_all"}),
            ),
            (
                "Counterbored M6 tapped hole, flat bottom",
                json!({"face": "Extrude1/end", "positions": [[15, 15]], "hole_type": "tapped", "entry": "counterbore", "size": "M6", "depth": "20 mm", "bottom": "flat"}),
            ),
            (
                "Countersunk M5 at sketch points",
                json!({"face": "Extrude1/end", "sketch": "HolePoints", "hole_type": "clearance", "entry": "countersink", "size": "M5", "extent": "through_all"}),
            ),
        ],
        |s, p: HoleParams| {
            recompute(s);
            let tip = target_tip(s, p.target.as_deref(), "hole")?;
            let (_, sel) = capture_face(s, None, Some(tip), &p.face)?;
            let built = shape(s, tip)?;
            let ids = [sel.id.parse::<TopoId>().map_err(fail)?];
            crate::placement::planar_faces(&built, &ids).map_err(fail)?;
            let name = new_name(s, p.name.clone(), "Hole")?;
            let mut o = Object::new(HOLE_KIND, name.clone())
                .with("target", Value::Ref(tip))
                .with("face", selection_json(&[sel])?);
            // Fond « jusqu'à une face » (lot K3) : face plane du même corps.
            if let Some(f) = p.up_to_face.as_deref().filter(|f| !f.trim().is_empty()) {
                let (_, up) = capture_face(s, None, Some(tip), f.trim())?;
                let ids = [up.id.parse::<TopoId>().map_err(fail)?];
                crate::placement::planar_faces(&built, &ids).map_err(fail)?;
                o = o.with("up_to_face", selection_json(&[up])?);
            }
            let (sketch, rule) = hole_sketch_points(s, &p.sketch, &p.sketch_points, &p.points)?;
            match (sketch, p.positions.is_empty()) {
                (Some(sk), true) => {
                    o = o.with("sketch", Value::Ref(sk));
                    if let Some(r) = rule {
                        o = o.with("sketch_points", r);
                    }
                }
                (None, false) => {
                    o = o.with("positions", Value::Json(json!(p.positions)));
                }
                _ => {
                    return Err(fail(
                        "give exactly one of `positions` ([[u, v], …] in mm) or `sketch` / \
                         `points` (sketch points)",
                    ));
                }
            }
            for (k, v) in [("hole_type", &p.hole_type), ("entry", &p.entry), ("bottom", &p.bottom), ("size", &p.size), ("fit", &p.fit), ("extent", &p.extent), ("tolerance_class", &p.tolerance_class), ("hand", &p.hand), ("drill_practice", &p.drill_practice), ("standard", &p.standard), ("base", &p.base), ("custom_name", &p.custom_name), ("representation", &p.representation), ("profile", &p.profile)] {
                if let Some(v) = v.as_ref().filter(|v| !v.trim().is_empty()) {
                    o = o.with(k, Value::Text(v.trim().to_string()));
                }
            }
            // Taraudage personnalisé (revue doc 19, lot H2, R-1551) : mêmes propriétés que
            // le perçage taraudé créé par design.thread aux points.
            for (k, v, unit) in [
                ("major_diameter", &p.major_diameter, "mm"),
                ("flank_angle", &p.flank_angle, "deg"),
                ("profile_depth", &p.profile_depth, "mm"),
                ("major_min", &p.major_min, "mm"),
                ("major_max", &p.major_max, "mm"),
                ("pitch_min", &p.pitch_min, "mm"),
                ("pitch_max", &p.pitch_max, "mm"),
                ("minor_min", &p.minor_min, "mm"),
                ("minor_max", &p.minor_max, "mm"),
            ] {
                if let Some(v) = v {
                    o = o.with(k, expr_value(v, k, unit)?);
                }
            }
            if let Some(v) = &p.pitch {
                o = o.with("pitch", expr_value(v, "pitch", "mm")?);
            }
            if let Some(v) = p.tpi {
                o = o.with("tpi", Value::Real(v));
            }
            if let Some(v) = &p.taper {
                o = o.with(
                    "taper",
                    match v {
                        serde_json::Value::String(t) => Value::Text(t.trim().to_string()),
                        serde_json::Value::Number(n) => Value::Real(
                            n.as_f64().ok_or_else(|| fail("`taper`: invalid number"))?,
                        ),
                        _ => return Err(fail("`taper`: give `none`, `1:16` or a ratio")),
                    },
                );
            }
            if let Some(n) = p.starts {
                o = o.with("starts", Value::Int(i64::from(n)));
            }
            for (k, v, unit) in [
                ("diameter", &p.diameter, "mm"),
                ("depth", &p.depth, "mm"),
                ("drill_point", &p.drill_point, "deg"),
                ("thread_depth", &p.thread_depth, "mm"),
                ("cbore_diameter", &p.cbore_diameter, "mm"),
                ("cbore_depth", &p.cbore_depth, "mm"),
                ("csink_diameter", &p.csink_diameter, "mm"),
                ("csink_angle", &p.csink_angle, "deg"),
                ("chamfer", &p.chamfer, "mm"),
                ("clearance", &p.clearance, "mm"),
            ] {
                if let Some(v) = v {
                    o = o.with(k, expr_value(v, k, unit)?);
                }
            }
            let id = add_checked(s, o, format!("Hole {}", body_name(s, tip)))?;
            Ok(body_op_created(s, id, "hole"))
        },
    ));

    r.register(TypedOp::new(
        "design.pattern",
        "Linear or circular pattern",
        "Creates a `design.pattern` feature: features (`seeds`: extrusions, revolutions, \
         holes — their tool is copied and applied with their own operation) or the \
         whole body are repeated along one or two directions (`linear`: count and \
         spacing) or about an axis (`circular`: count over 360° or over `angle`). \
         Copies are named `Pattern1/i<k>(<original face>)` (k = 1, 2…, row by row), so \
         every instance face has a stable name. Nothing is created if it fails.",
        Risk::Write,
        vec![
            (
                "Row of 5 holes every 15 mm",
                json!({"seeds": ["Hole1"], "direction": "X", "count": 5, "spacing": "15 mm"}),
            ),
            (
                "Grid 3 × 2",
                json!({"seeds": ["Pocket"], "direction": "X", "count": 3, "spacing": 20, "direction2": "Y", "count2": 2, "spacing2": 25}),
            ),
            (
                "6 bosses around Z",
                json!({"pattern": "circular", "seeds": ["Boss"], "axis": "Z", "count": 6}),
            ),
        ],
        |s, p: PatternParams| {
            recompute(s);
            let tip = target_tip(s, p.target.as_deref(), "pattern")?;
            let name = new_name(s, p.name.clone(), "Pattern")?;
            let kind = p.pattern.clone().unwrap_or_else(|| "linear".into()).trim().to_ascii_lowercase();
            let mut o = Object::new(PATTERN_KIND, name.clone())
                .with("target", Value::Ref(tip))
                .with("pattern", Value::Text(kind.clone()))
                .with("count", count_value(&p.count, "count")?);
            if let Some(v) = seeds_value(s, &p.seeds)? {
                o = o.with("seeds", v);
            }
            match kind.as_str() {
                "linear" => {
                    let d = p.direction.as_deref().ok_or_else(|| fail("missing `direction`"))?;
                    o = o.with("direction", axis_ref(s, d, "direction")?);
                    let sp = p.spacing.as_ref().ok_or_else(|| fail("missing `spacing`"))?;
                    o = o.with("spacing", expr_value(sp, "spacing", "mm")?);
                    if let Some(d2) = &p.direction2 {
                        o = o.with("direction2", axis_ref(s, d2, "direction2")?);
                        let c2 = p.count2.as_ref().ok_or_else(|| fail("missing `count2`"))?;
                        o = o.with("count2", count_value(c2, "count2")?);
                        let s2 = p.spacing2.as_ref().ok_or_else(|| fail("missing `spacing2`"))?;
                        o = o.with("spacing2", expr_value(s2, "spacing2", "mm")?);
                    }
                }
                "circular" => {
                    let a = p.axis.as_deref().ok_or_else(|| fail("missing `axis`"))?;
                    o = o.with("axis", axis_ref(s, a, "axis")?);
                    if let Some(a) = &p.angle {
                        o = o.with("angle", expr_value(a, "angle", "deg")?);
                    }
                }
                other => {
                    return Err(fail(format!(
                        "unknown pattern `{other}` (expected linear or circular)"
                    )));
                }
            }
            let id = add_checked(s, o, format!("Pattern {}", body_name(s, tip)))?;
            Ok(body_op_created(s, id, "pattern"))
        },
    ));

    r.register(TypedOp::new(
        "design.mirror",
        "Mirror features or a body",
        "Creates a `design.mirror` feature: features (`seeds`) or the whole body are \
         mirrored across a plane (`XY`, `XZ`, `YZ`, a construction plane) or a planar \
         face of the body, and combined with it. Mirrored faces are named \
         `Mirror1/i1(<original face>)`. Nothing is created if it fails.",
        Risk::Write,
        vec![
            ("Whole body across YZ", json!({"plane": "YZ"})),
            (
                "A boss across a face",
                json!({"seeds": ["Boss"], "face": "Extrude1/side[1:3]"}),
            ),
        ],
        |s, p: MirrorParams| {
            recompute(s);
            let tip = target_tip(s, p.target.as_deref(), "mirror")?;
            let name = new_name(s, p.name.clone(), "Mirror")?;
            let mut o = Object::new(MIRROR_KIND, name.clone()).with("target", Value::Ref(tip));
            match (&p.plane, &p.face) {
                (Some(pl), None) => o = o.with("plane", plane_ref(s, pl, "plane")?),
                (None, Some(f)) => {
                    let (_, sel) = capture_face(s, None, Some(tip), f)?;
                    o = o.with("face", selection_json(&[sel])?);
                }
                _ => return Err(fail("give exactly one of `plane` or `face`")),
            }
            if let Some(v) = seeds_value(s, &p.seeds)? {
                o = o.with("seeds", v);
            }
            let id = add_checked(s, o, format!("Mirror {}", body_name(s, tip)))?;
            Ok(body_op_created(s, id, "mirror"))
        },
    ));

    r.register(TypedOp::new(
        "design.delete",
        "Delete a feature",
        "Deletes a feature (or a sketch, a construction object…). When the next feature \
         of the same body builds on it, that feature is re-attached to the previous \
         version of the body (`reconnect`, default) — its references are then resolved \
         again by persistent naming, or it goes to \"needs repair\". Refused, naming the \
         dependants, when other objects use it otherwise (sketch used as a profile, \
         plane holding a sketch, seed of a pattern, first feature of a body that others \
         build on…). One undo step.",
        Risk::Destructive,
        vec![
            ("Delete a pocket", json!({"feature": "Extrude2"})),
            (
                "Refuse rather than reconnect",
                json!({"feature": "Fillet1", "reconnect": false}),
            ),
        ],
        |s, p: DeleteParams| {
            let o = s.doc.resolve(&p.feature)?.clone();
            let id = o.id;
            let previous = if is_design_kind(&o.kind) {
                chain_target(&o)
            } else {
                None
            };
            let mut reconnect = Vec::new();
            let mut blocking = Vec::new();
            // Objets supprimés avec lui (liaisons d'une occurrence, occurrences d'un
            // composant) : ils ne bloquent pas.
            let plan = s.features.plan_delete(&s.doc, id)?;
            for u in s.doc.dependants(id) {
                if plan.removed().contains(&u) {
                    continue;
                }
                let Some(uo) = s.doc.get(u) else { continue };
                let chained = is_design_kind(&uo.kind) && chain_target(uo) == Some(id);
                // Another reference to the deleted feature (support, seeds…) blocks.
                let other_use = uo
                    .props
                    .iter()
                    .filter(|(k, _)| k.as_str() != "target")
                    .any(|(_, v)| v.referenced_ids().contains(&id));
                if chained && !other_use && p.reconnect && previous.is_some() {
                    reconnect.push(u);
                } else {
                    blocking.push(uo.name.clone());
                }
            }
            if !blocking.is_empty() {
                let hint = if previous.is_none() && is_design_kind(&o.kind) {
                    " (it starts its body: delete the later features first)"
                } else if !p.reconnect {
                    " (or pass `reconnect: true`)"
                } else {
                    ""
                };
                return Err(fail(format!(
                    "cannot delete `{}`: used by {}{hint}",
                    o.name,
                    blocking
                        .iter()
                        .map(|n| format!("`{n}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
            }
            let origin = s.origin.clone();
            let mut reconnected = Vec::new();
            let prev = previous;
            let removed = s.doc.transact(format!("Delete {}", o.name), origin, |t| {
                if let Some(prev) = prev {
                    for u in &reconnect {
                        t.set(*u, "target", Some(Value::Ref(prev)))?;
                    }
                }
                t.remove_planned(&plan)
            })?;
            if let Some(prev) = prev {
                let pn = s.doc.get(prev).map(|x| x.name.clone()).unwrap_or_default();
                for u in reconnect {
                    if let Some(x) = s.doc.get(u) {
                        reconnected.push((x.name.clone(), pn.clone()));
                    }
                }
            }
            recompute(s);
            Ok(DeleteResult {
                deleted: removed.into_iter().map(|o| o.name).collect(),
                reconnected,
            })
        },
    ));
}
