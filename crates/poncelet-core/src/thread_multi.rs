//! `design.thread` on several faces and at points, in one step (doc 19 R-1202, R-1203).
//!
//! Conception (français) : ADR-0023. L'opération `design.thread` accepte, en plus de
//! `face`, une liste `faces` (une fonction de filetage par face, avec au besoin sa propre
//! désignation quand les diamètres diffèrent) et une liste `points` : à chaque point, un
//! **perçage taraudé** (`design.hole`, `hole_type = tapped`) au diamètre de taraudage de
//! la désignation, profondeur de filet puis marge de trois pas, filetage cosmétique
//! enregistré sur la paroi. Les points d'une même face et d'une même esquisse forment un
//! seul perçage (associatif : il suit l'esquisse) ; un sommet, un point de construction
//! ou des coordonnées donnent des positions fixes sur la face. Tout est fait dans **un**
//! groupe de transactions : une seule étape d'annulation, tout ou rien.
//!
//! Face de départ d'un point : `points_face` si elle est donnée, sinon la face de
//! l'esquisse, sinon la face plane du corps qui contient le point (à l'intérieur d'abord,
//! puis la plus tournée vers +Z, puis l'ordre du maillage : déterministe).
//!
//! Lot I4 du doc 19 (ADR-0025) : un filetage **modélisé** depuis des points perce des
//! trous simples au Ø de taraudage puis file chaque paroi (une fonction de filetage par
//! trou, `Perçage1/rev[k:4]`) ; un filetage **mâle** (`kind` = `external`, ou
//! `stud_length`) crée à chaque point, ou au centre d'une face plane de `faces`, une
//! tige filetée ([`crate::thread_stud`]). Toujours un seul groupe de transactions.

use crate::bodyops::HOLE_KIND;
use crate::feature_ops::{
    BodyOpCreated, add_checked, body_name, body_op_created, capture_face, selection_json,
    target_tip,
};
use crate::ops::{expr_value, fail, new_name, recompute, shape};
use crate::placement::{Frame, POINT_KIND, planar_faces};
use crate::thread_feature::{THREAD_KIND, analyse_face};
use crate::thread_ops::ThreadParams;
use crate::threads::{CustomInput, Family, ThreadSpec, custom_spec, family::round_to};
use gustave_api::{OpError, Session};
use gustave_document::{EvalContext, Object, ObjectId, Value};
use kernel_api::TopoId;
use kernel_api::gustave_math::{Point3, Vec3};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

/// A face of `faces`: a name (same settings as the operation), or a face with its own
/// designation and sizing option (faces of different diameters).
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum FaceItem {
    /// Persistent face name.
    Name(String),
    /// A face and its own size.
    Item {
        /// Persistent face name.
        face: String,
        /// Designation of this face (replaces the operation's size).
        #[serde(default)]
        designation: Option<String>,
        /// Bring this face to the size of its thread.
        #[serde(default)]
        sizing: Option<bool>,
    },
}

impl FaceItem {
    fn parts(&self) -> (String, Option<String>, Option<bool>) {
        match self {
            FaceItem::Name(f) => (f.clone(), None, None),
            FaceItem::Item {
                face,
                designation,
                sizing,
            } => (face.clone(), designation.clone(), *sizing),
        }
    }
}

/// Default thread length and drill depth of a tapped hole made at a point (mm): the
/// thread length given (else 1.5 × the nominal diameter, rounded to 0.1 mm) and the
/// drill depth = thread length + 3 pitches (tap run-out, same rule as the default
/// thread length of a tapped hole).
pub fn point_depths(major_mm: f64, pitch_mm: f64, length: Option<f64>) -> (f64, f64) {
    let thread = length.unwrap_or_else(|| round_to(1.5 * major_mm, 1));
    (thread, round_to(thread + 3.0 * pitch_mm, 3))
}

/// Refusal of a point (code `thread.point_refused`, params `point`, `reason`:
/// `unknown`, `no_face`, `modeled`).
fn refused(point: &str, reason: &str, message: String) -> OpError {
    OpError::failed(
        gustave_document::Fault::new(crate::codes::THREAD_POINT_REFUSED, message)
            .with("point", point)
            .with("reason", reason),
    )
}

/// Value of a length given as a number (mm) or a text (quantity, expression), in mm.
fn length_mm(doc: &gustave_document::Document, v: &serde_json::Value) -> Option<f64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(t) => {
            let t = t.trim().strip_prefix('=').unwrap_or(t.trim());
            if let Some(x) = gustave_units::parse_number(t) {
                return Some(x);
            }
            EvalContext::evaluate_in(doc, t)
                .ok()
                .map(|q| q.base_value())
        }
        _ => None,
    }
}

/// Runs `design.thread` (see the module documentation).
pub(crate) fn run(s: &mut Session, p: &ThreadParams) -> Result<BodyOpCreated, OpError> {
    recompute(s);
    let mut faces: Vec<(String, Option<String>, Option<bool>)> = Vec::new();
    if let Some(f) = p.face.as_deref().filter(|f| !f.trim().is_empty()) {
        faces.push((f.trim().to_string(), None, None));
    }
    for it in &p.faces {
        let (f, d, z) = it.parts();
        if !f.trim().is_empty() && !faces.iter().any(|x| x.0 == f.trim()) {
            faces.push((f.trim().to_string(), d, z));
        }
    }
    if faces.is_empty() && p.points.is_empty() {
        return Err(fail(
            "give a `face` (or `faces`) to thread, or `points` to drill and tap",
        ));
    }
    let male = is_male(p);
    let mark = s.doc.begin_group();
    let out = (|| -> Result<BodyOpCreated, OpError> {
        let mut made: Vec<BodyOpCreated> = Vec::new();
        for (i, (face, designation, sizing)) in faces.iter().enumerate() {
            // Le nom donné vaut pour la première fonction ; les suivantes reprennent son
            // préfixe (`Filetage1`, `Filetage2` dans l'interface française).
            let name = if i == 0 {
                p.name.clone()
            } else {
                Some(new_name(
                    s,
                    None,
                    &name_prefix(p.name.as_deref(), "Thread"),
                )?)
            };
            // Face plane d'un filetage mâle : une tige filetée en son centre (R-1853).
            if male && is_planar_face(s, p, face)? {
                made.push(stud_on_face_centre(s, p, face, name)?);
                continue;
            }
            made.push(thread_one(
                s,
                p,
                face,
                designation.as_deref(),
                *sizing,
                name,
            )?);
        }
        if !p.points.is_empty() {
            let name = if made.is_empty() {
                p.name.clone()
            } else {
                None
            };
            made.extend(at_points(s, p, name, male)?);
        }
        let mut first = made.remove(0);
        first.merge(made);
        Ok(first)
    })();
    let label = "Thread".to_string();
    let origin = s.origin.clone();
    match out {
        Ok(r) => {
            s.doc.commit_group(mark, label, origin).map_err(fail)?;
            Ok(r)
        }
        Err(e) => {
            s.doc.abort_group(mark).map_err(fail)?;
            Err(e)
        }
    }
}

/// Name prefix of `name` (`Filetage1` → `Filetage`), else `default`.
fn name_prefix(name: Option<&str>, default: &str) -> String {
    name.map(|n| n.trim_end_matches(|c: char| c.is_ascii_digit()))
        .filter(|n| !n.is_empty())
        .unwrap_or(default)
        .to_string()
}

fn point_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(t) => t.clone(),
        other => other.to_string(),
    }
}

/// Custom thread properties shared by threads and tapped holes; `depth_key` is where the
/// radial thread depth goes (`depth` on a thread, `profile_depth` on a hole).
fn custom_props(p: &ThreadParams, mut o: Object, depth_key: &str) -> Result<Object, OpError> {
    let custom = p
        .standard
        .as_deref()
        .and_then(Family::parse)
        .is_some_and(|f| f == Family::Custom);
    if let Some(v) = &p.major_diameter {
        o = o.with("major_diameter", expr_value(v, "major_diameter", "mm")?);
    }
    if let Some(v) = &p.depth {
        o = o.with(depth_key, expr_value(v, "depth", "mm")?);
    }
    if let Some(v) = &p.flank_angle {
        o = o.with("flank_angle", expr_value(v, "flank_angle", "deg")?);
    }
    if let Some(v) = &p.pitch {
        o = o.with(
            "pitch",
            if custom {
                expr_value(v, "pitch", "mm")?
            } else {
                crate::thread_ops::num_or_text(v, "pitch")?
            },
        );
    }
    if let Some(v) = p.tpi {
        o = o.with("tpi", Value::Real(v));
    }
    if let Some(v) = &p.taper {
        o = o.with(
            "taper",
            match v {
                serde_json::Value::Number(n) => {
                    Value::Real(n.as_f64().ok_or_else(|| fail("`taper`: invalid number"))?)
                }
                serde_json::Value::String(t)
                    if crate::threads::custom::parse_taper(t.as_str()).is_ok() =>
                {
                    Value::Text(t.trim().to_string())
                }
                other => expr_value(&other.clone(), "taper", "deg")?,
            },
        );
    }
    for (k, v) in [
        ("major_min", &p.major_min),
        ("major_max", &p.major_max),
        ("pitch_min", &p.pitch_min),
        ("pitch_max", &p.pitch_max),
        ("minor_min", &p.minor_min),
        ("minor_max", &p.minor_max),
    ] {
        if let Some(v) = v {
            o = o.with(k, expr_value(v, k, "mm")?);
        }
    }
    if let Some(n) = p.custom_name.as_deref().filter(|n| !n.trim().is_empty()) {
        o = o.with("custom_name", Value::Text(n.trim().to_string()));
    }
    if let Some(n) = p.starts {
        o = o.with("starts", Value::Int(i64::from(n)));
    }
    Ok(o)
}

/// Relief groove properties (lot K2): `relief` and the values typed instead of the
/// table's.
fn relief_props(p: &ThreadParams, mut o: Object) -> Result<Object, OpError> {
    if p.relief {
        o = o.with("relief", Value::Bool(true));
    }
    for (k, v) in [
        ("relief_width", &p.relief_width),
        ("relief_diameter", &p.relief_diameter),
        ("relief_radius", &p.relief_radius),
    ] {
        if let Some(v) = v {
            o = o.with(k, expr_value(v, k, "mm")?);
        }
    }
    Ok(o)
}

/// One thread feature on `face` (`designation` / `sizing` of the face item override the
/// operation's).
fn thread_one(
    s: &mut Session,
    p: &ThreadParams,
    face: &str,
    designation: Option<&str>,
    sizing: Option<bool>,
    name: Option<String>,
) -> Result<BodyOpCreated, OpError> {
    // Sans corps cible, chaque face trouve son corps (faces de plusieurs corps).
    let (tip, sel) = match p.target.as_deref() {
        Some(t) => {
            let tip = target_tip(s, Some(t), "thread")?;
            capture_face(s, None, Some(tip), face)?
        }
        None => capture_face(s, None, None, face)?,
    };
    let built = shape(s, tip)?;
    let ids = [sel.id.parse::<TopoId>().map_err(fail)?];
    analyse_face(&built, &ids).map_err(fail)?;
    let name = new_name(s, name, "Thread")?;
    let mut o = Object::new(THREAD_KIND, name.clone())
        .with("target", Value::Ref(tip))
        .with("face", selection_json(&[sel])?);
    if let Some(f) = &p.up_to_face {
        let (_, up) = capture_face(s, None, Some(tip), f)?;
        o = o.with("up_to_face", selection_json(&[up])?);
    }
    // Désignation propre à la face : une taille normalisée (sans propriétés libres).
    let own = designation.map(str::trim).filter(|d| !d.is_empty());
    let texts: [(&str, Option<String>); 10] = [
        (
            "designation",
            own.map(String::from).or(p.designation.clone()),
        ),
        (
            "standard",
            if own.is_some() {
                None
            } else {
                p.standard.clone()
            },
        ),
        ("size", if own.is_some() { None } else { p.size.clone() }),
        ("base", if own.is_some() { None } else { p.base.clone() }),
        (
            "tolerance_class",
            if own.is_some() {
                None
            } else {
                p.tolerance_class.clone()
            },
        ),
        ("hand", p.hand.clone()),
        ("kind", p.kind.clone()),
        ("extent", p.extent.clone()),
        ("representation", p.representation.clone()),
        ("profile", p.profile.clone()),
    ];
    for (k, v) in texts {
        if let Some(v) = v {
            o = o.with(k, Value::Text(v.trim().to_string()));
        }
    }
    if own.is_none() {
        o = custom_props(p, o, "depth")?;
    } else if let Some(n) = p.starts {
        o = o.with("starts", Value::Int(i64::from(n)));
    }
    if sizing.unwrap_or(p.sizing) {
        o = o.with("sizing", Value::Bool(true));
    }
    for (k, v) in [
        ("length", &p.length),
        ("start_offset", &p.start_offset),
        ("runout", &p.runout),
        ("chamfer", &p.chamfer),
        ("clearance", &p.clearance),
    ] {
        if let Some(v) = v {
            o = o.with(k, expr_value(v, k, "mm")?);
        }
    }
    o = relief_props(p, o)?;
    if p.create_taper {
        o = o.with("create_taper", Value::Bool(true));
    }
    if p.keep_cone {
        o = o.with("keep_cone", Value::Bool(true));
    }
    if p.reverse {
        o = o.with("reverse", Value::Bool(true));
    }
    // Création : une face hors cotes n'est pas « à réparer » (lot J3, FIL4-5).
    let id = add_checked(s, o, format!("Thread {}", body_name(s, tip)))
        .map_err(|e| OpError::failed(crate::thread_feature::creation_fault(e.fault())))?;
    Ok(body_op_created(s, id, "thread"))
}

/// Points drilled together: (face, sketch, indices in `points`).
type PointGroup = (String, Option<(String, ObjectId)>, Vec<usize>);

/// A point of `points`, resolved.
struct PointAt {
    /// As given.
    text: String,
    /// World position (mm).
    at: Point3,
    /// Sketch and point id, for a sketch point.
    sketch: Option<(String, ObjectId, u32)>,
}

/// Resolves a point: a sketch point, a construction point, a vertex of the target body
/// or `[x, y, z]`.
fn resolve_point(
    s: &Session,
    shape: &crate::BuiltShape,
    v: &serde_json::Value,
) -> Result<PointAt, OpError> {
    let text = point_text(v);
    if let Some(p) = crate::placement::json_point(v) {
        return Ok(PointAt {
            text,
            at: p,
            sketch: None,
        });
    }
    let unknown = || {
        refused(
            &text,
            "unknown",
            format!(
                "`{text}` is not a point: give a sketch point (`Sketch1/P3`), a vertex of \
                 the body, a construction point or [x, y, z]"
            ),
        )
    };
    let t = text.trim();
    if t.is_empty() {
        return Err(unknown());
    }
    // Point d'esquisse.
    if let Ok((Some(sk), id)) = crate::sketch_place::parse_point_ref(t)
        && let Some(o) = s.doc.by_name(&sk)
        && o.kind == crate::feature::SKETCH_KIND
    {
        let pts = crate::sketch_place::sketch_points(&s.doc, o.id).map_err(fail)?;
        let p = pts.iter().find(|p| p.id == id).ok_or_else(unknown)?;
        return Ok(PointAt {
            text: text.clone(),
            at: Point3::new(p.position[0], p.position[1], p.position[2]),
            sketch: Some((sk, o.id, id)),
        });
    }
    // Point de construction.
    if let Some(o) = s.doc.by_name(t)
        && o.kind == POINT_KIND
    {
        let at = match s.doc.outputs(o.id).and_then(|out| out.get("position")) {
            Some(Value::Json(j)) => crate::placement::json_point(j),
            _ => None,
        }
        .ok_or_else(unknown)?;
        return Ok(PointAt {
            text: text.clone(),
            at,
            sketch: None,
        });
    }
    // Sommet du corps.
    let topo = shape.solid.topology();
    if let Some(d) = topo
        .vertex_descriptors()
        .into_iter()
        .find(|d| d.id.to_string() == t)
    {
        return Ok(PointAt {
            text: text.clone(),
            at: d.position,
            sketch: None,
        });
    }
    Err(unknown())
}

/// Planar face of `shape` containing `p`: inside first, then the one facing +Z most,
/// then the mesh order.
fn planar_face_at(shape: &crate::BuiltShape, p: Point3) -> Option<TopoId> {
    let mesh = shape.solid.mesh();
    let scale = mesh.positions.iter().fold(1.0_f64, |m, q| {
        m.max(q.x.abs()).max(q.y.abs()).max(q.z.abs())
    });
    let tol = 1e-6 * scale.max(1.0) + 1e-6;
    let mut best: Option<(bool, f64, usize, TopoId)> = None;
    for (fi, id) in mesh.faces.iter().enumerate() {
        let Ok((c, n)) = planar_faces(shape, std::slice::from_ref(id)) else {
            continue;
        };
        if ((p - c).dot(n)).abs() > tol.max(1e-4) {
            continue;
        }
        // Dans un triangle de la face (projeté sur son plan) ; distance au bord.
        let mut inside = false;
        let mut on = false;
        for (t, f) in mesh.face_ids.iter().enumerate() {
            if *f as usize != fi {
                continue;
            }
            let [a, b, d] = mesh.triangle(t);
            if let Some(margin) = triangle_margin(a, b, d, n, p) {
                if margin > 1e-4 {
                    inside = true;
                }
                if margin >= -1e-4 {
                    on = true;
                }
            }
        }
        if !on {
            continue;
        }
        let key = (inside, n.dot(Vec3::Z), fi);
        let better = match &best {
            None => true,
            Some((bi, bz, bf, _)) => {
                (key.0 && !bi)
                    || (key.0 == *bi && key.1 > bz + 1e-9)
                    || (key.0 == *bi && (key.1 - bz).abs() <= 1e-9 && key.2 < *bf)
            }
        };
        if better {
            best = Some((key.0, key.1, key.2, id.clone()));
        }
    }
    best.map(|b| b.3)
}

/// Smallest signed distance of `p` to the edges of triangle `a b d` (positive inside),
/// in the plane of normal `n`; `None` for a degenerate triangle.
fn triangle_margin(a: Point3, b: Point3, d: Point3, n: Vec3, p: Point3) -> Option<f64> {
    let tri = (b - a).cross(d - a);
    if tri.length() < 1e-12 {
        return None;
    }
    let sign = if tri.dot(n) >= 0.0 { 1.0 } else { -1.0 };
    let mut m = f64::INFINITY;
    for (u, v) in [(a, b), (b, d), (d, a)] {
        let e = v - u;
        let len = e.length();
        if len < 1e-12 {
            return None;
        }
        let dist = sign * e.cross(p - u).dot(n) / len;
        m = m.min(dist);
    }
    Some(m)
}

/// `true` for a male thread at points or on planar faces: `kind` `external` (`male`),
/// or a `stud_length`.
fn is_male(p: &ThreadParams) -> bool {
    p.stud_length.is_some()
        || p.kind
            .as_deref()
            .map(|k| k.trim().to_ascii_lowercase())
            .is_some_and(|k| k == "external" || k == "male")
}

/// `true` when `p.representation` asks for a modelled thread.
fn is_modeled(p: &ThreadParams) -> bool {
    p.representation
        .as_deref()
        .is_some_and(|r| r.trim().to_ascii_lowercase().starts_with("model"))
}

/// `true` when `face` is a planar face of its body.
fn is_planar_face(s: &mut Session, p: &ThreadParams, face: &str) -> Result<bool, OpError> {
    let (tip, sel) = match p.target.as_deref() {
        Some(t) => {
            let tip = target_tip(s, Some(t), "thread")?;
            capture_face(s, None, Some(tip), face)?
        }
        None => capture_face(s, None, None, face)?,
    };
    let built = shape(s, tip)?;
    let id = sel.id.parse::<TopoId>().map_err(fail)?;
    Ok(planar_faces(&built, std::slice::from_ref(&id)).is_ok()
        && analyse_face(&built, std::slice::from_ref(&id)).is_err())
}

/// Default stud length of a male thread at a point (mm): 2 × the nominal diameter,
/// rounded to 0.1 mm.
pub fn default_stud_length(major_mm: f64) -> f64 {
    round_to(2.0 * major_mm, 1)
}

/// Thread properties shared by the studs and the threads of modelled holes made at
/// points: size, hand, class, representation, profile, clearance, thread length.
fn common_props(p: &ThreadParams, mut o: Object) -> Result<Object, OpError> {
    for (k, v) in [
        ("designation", &p.designation),
        ("standard", &p.standard),
        ("size", &p.size),
        ("base", &p.base),
        ("tolerance_class", &p.tolerance_class),
        ("hand", &p.hand),
        ("representation", &p.representation),
        ("profile", &p.profile),
    ] {
        if let Some(v) = v {
            o = o.with(k, Value::Text(v.trim().to_string()));
        }
    }
    o = custom_props(p, o, "depth")?;
    if let Some(v) = &p.clearance {
        o = o.with("clearance", expr_value(v, "clearance", "mm")?);
    }
    Ok(o)
}

/// A stud thread feature on the planar face `sel` of `tip` at `place` (`positions` or
/// `sketch` + `sketch_points`).
fn stud_feature(
    s: &mut Session,
    p: &ThreadParams,
    tip: ObjectId,
    sel: &crate::dressup::EdgeSelection,
    place: Vec<(&'static str, Value)>,
    name: Option<String>,
) -> Result<BodyOpCreated, OpError> {
    // Tiges suivantes : préfixe du nom donné (`Filetage2` après `Filetage1`, lot J3).
    let name = new_name(s, name, &name_prefix(p.name.as_deref(), "Thread"))?;
    let mut o = Object::new(THREAD_KIND, name)
        .with("target", Value::Ref(tip))
        .with("face", selection_json(std::slice::from_ref(sel))?)
        .with("kind", Value::Text("external".into()));
    for (k, v) in place {
        o = o.with(k, v);
    }
    o = common_props(p, o)?;
    let major = point_spec(s, p)?.major_mm;
    let mm = |x: f64| json!(format!("{} mm", crate::threads::fmt_num(x)));
    o = o.with(
        "stud_length",
        match &p.stud_length {
            Some(v) => expr_value(v, "stud_length", "mm")?,
            None => expr_value(&mm(default_stud_length(major)), "stud_length", "mm")?,
        },
    );
    for (k, v) in [
        ("stud_relief", &p.stud_relief),
        ("chamfer", &p.chamfer),
        ("runout", &p.runout),
    ] {
        if let Some(v) = v {
            o = o.with(k, expr_value(v, k, "mm")?);
        }
    }
    o = relief_props(p, o)?;
    if let Some(v) = &p.length {
        o = o
            .with("extent", Value::Text("length".into()))
            .with("length", expr_value(v, "length", "mm")?);
    }
    let id = add_checked(s, o, format!("Thread {}", body_name(s, tip)))?;
    Ok(body_op_created(s, id, "thread"))
}

/// A stud at the centre of the planar face `face` (R-1853).
fn stud_on_face_centre(
    s: &mut Session,
    p: &ThreadParams,
    face: &str,
    name: Option<String>,
) -> Result<BodyOpCreated, OpError> {
    let tip = target_tip(s, p.target.as_deref(), "thread")?;
    let (_, sel) = capture_face(s, None, Some(tip), face)?;
    // Centre de gravité de la surface de la face, recalculé à chaque reconstruction
    // (lot J3, FIL4-1 : l'origine du repère de la face n'est pas son centre).
    stud_feature(
        s,
        p,
        tip,
        &sel,
        vec![("at_centre", Value::Bool(true))],
        name,
    )
}

/// Axial length of the cylindrical wall `face` of a hole just made (mm), `None` when it
/// cannot be measured.
fn wall_length(s: &mut Session, face: &str) -> Option<f64> {
    let (tip, sel) = capture_face(s, None, None, face).ok()?;
    let built = shape(s, tip).ok()?;
    let id = sel.id.parse::<TopoId>().ok()?;
    analyse_face(&built, std::slice::from_ref(&id))
        .ok()
        .map(|g| g.s_max - g.s_min)
}

/// Holes or studs at `p.points` (one hole per face and sketch; one stud per point).
fn at_points(
    s: &mut Session,
    p: &ThreadParams,
    name: Option<String>,
    male: bool,
) -> Result<Vec<BodyOpCreated>, OpError> {
    let tip = target_tip(s, p.target.as_deref(), "thread")?;
    let built = shape(s, tip)?;
    let mut pts = Vec::new();
    for v in &p.points {
        pts.push(resolve_point(s, &built, v)?);
    }
    // Face de chaque point, puis groupes (face, esquisse) dans l'ordre d'apparition.
    let forced = match p.points_face.as_deref().filter(|f| !f.trim().is_empty()) {
        Some(f) => Some(capture_face(s, None, Some(tip), f)?.1.id),
        None => None,
    };
    let mut groups: Vec<PointGroup> = Vec::new();
    for (i, pt) in pts.iter().enumerate() {
        let face = match &forced {
            Some(f) => f.clone(),
            None => {
                let of_sketch = pt.sketch.as_ref().and_then(|(sk, _, _)| {
                    match s.doc.by_name(sk).and_then(|o| o.props.get("face")) {
                        Some(Value::Json(j)) => j.get(0)?.get("id")?.as_str().map(String::from),
                        _ => None,
                    }
                });
                match of_sketch {
                    Some(f) => f,
                    None => planar_face_at(&built, pt.at)
                        .map(|f| f.to_string())
                        .ok_or_else(|| {
                            refused(
                                &pt.text,
                                "no_face",
                                format!(
                                    "point `{}` lies on no planar face of the body: give \
                                     `points_face`",
                                    pt.text
                                ),
                            )
                        })?,
                }
            }
        };
        let sk = pt.sketch.as_ref().map(|(n, id, _)| (n.clone(), *id));
        match groups.iter_mut().find(|g| g.0 == face && g.1 == sk) {
            Some(g) => g.2.push(i),
            None => groups.push((face, sk, vec![i])),
        }
    }
    // Profondeurs par défaut : d'après la taille (désignation ou propriétés libres).
    let spec = point_spec(s, p)?;
    let (major, pitch) = (spec.major_mm, spec.pitch_mm);
    let length = p.length.as_ref().and_then(|v| length_mm(&s.doc, v));
    let (thread_depth, drill_depth) = point_depths(major, pitch, length);
    let modeled = is_modeled(p);
    if !male && let Some(d) = p.hole_diameter.as_ref().and_then(|v| length_mm(&s.doc, v)) {
        check_drill(&spec, p, d, modeled)?;
    }
    // Taraudage modélisé : un seul perçage taraudé modélisé par groupe de points (lot J3,
    // FIL4-4) ; un filetage conique garde le perçage simple puis un filetage par paroi.
    let split = modeled && spec.taper.is_some();
    let mut out = Vec::new();
    if male {
        // Une tige par point (R-1853) : sur la face du point, à sa position (associative
        // pour un point d'esquisse).
        let mut first = name;
        for (face, sketch, idx) in groups {
            for i in idx {
                let tip = target_tip(s, p.target.as_deref(), "thread")?;
                let (_, sel) = capture_face(s, None, Some(tip), &face)?;
                let place = match (&sketch, &pts[i].sketch) {
                    (Some((_, sk_id)), Some(x)) => vec![
                        ("sketch", Value::Ref(*sk_id)),
                        (
                            "sketch_points",
                            Value::List(vec![Value::Int(i64::from(x.2))]),
                        ),
                    ],
                    _ => {
                        let built = shape(s, tip)?;
                        let fid = sel.id.parse::<TopoId>().map_err(fail)?;
                        let (c, n) =
                            planar_faces(&built, std::slice::from_ref(&fid)).map_err(fail)?;
                        let stored = sel.dir.map(|a| Vec3::new(a[0], a[1], a[2]));
                        let frame = Frame::following(c, n, stored)
                            .ok_or_else(|| fail("face without normal"))?;
                        let d = pts[i].at - frame.origin;
                        let r = |x: f64| (x * 1e6).round() / 1e6 + 0.0;
                        vec![(
                            "positions",
                            Value::Json(json!([[r(d.dot(frame.x)), r(d.dot(frame.y))]])),
                        )]
                    }
                };
                out.push(stud_feature(s, p, tip, &sel, place, first.take())?);
            }
        }
        return Ok(out);
    }
    for (gi, (face, sketch, idx)) in groups.into_iter().enumerate() {
        let tip = target_tip(s, p.target.as_deref(), "thread")?;
        let (_, sel) = capture_face(s, None, Some(tip), &face)?;
        let built = shape(s, tip)?;
        let fid = sel.id.parse::<TopoId>().map_err(fail)?;
        let (c, n) = planar_faces(&built, std::slice::from_ref(&fid)).map_err(fail)?;
        let stored = sel.dir.map(|a| Vec3::new(a[0], a[1], a[2]));
        let frame = Frame::following(c, n, stored).ok_or_else(|| fail("face without normal"))?;
        let prefix = p.hole_prefix.as_deref().unwrap_or("Hole");
        // Filetage conique modélisé : le nom donné va au premier filetage, les perçages
        // prennent leur préfixe.
        let given = if gi == 0 && !split {
            name.clone()
        } else {
            None
        };
        let hname = new_name(s, given, prefix)?;
        let count = idx.len();
        let mut o = Object::new(HOLE_KIND, hname.clone())
            .with("target", Value::Ref(tip))
            .with("face", selection_json(&[sel])?)
            .with(
                "hole_type",
                Value::Text(if split { "simple" } else { "tapped" }.into()),
            );
        match sketch {
            Some((_, sk_id)) => {
                let ids: Vec<Value> = idx
                    .iter()
                    .filter_map(|i| pts[*i].sketch.as_ref().map(|x| Value::Int(i64::from(x.2))))
                    .collect();
                o = o
                    .with("sketch", Value::Ref(sk_id))
                    .with("sketch_points", Value::List(ids));
            }
            None => {
                let uv: Vec<serde_json::Value> = idx
                    .iter()
                    .map(|i| {
                        let d = pts[*i].at - frame.origin;
                        let r = |x: f64| (x * 1e6).round() / 1e6 + 0.0;
                        json!([r(d.dot(frame.x)), r(d.dot(frame.y))])
                    })
                    .collect();
                o = o.with("positions", Value::Json(json!(uv)));
            }
        }
        let custom = p
            .standard
            .as_deref()
            .and_then(Family::parse)
            .is_some_and(|f| f == Family::Custom);
        if split {
            // Trou simple au Ø de taraudage, filets modélisés ensuite sur sa paroi.
            let mm = |x: f64| json!(format!("{} mm", crate::threads::fmt_num(x)));
            o = o
                .with(
                    "diameter",
                    match &p.hole_diameter {
                        Some(v) => expr_value(v, "hole_diameter", "mm")?,
                        None => {
                            expr_value(&mm(print_drill(&s.doc, p, &spec)), "hole_diameter", "mm")?
                        }
                    },
                )
                .with(
                    "depth",
                    match &p.hole_depth {
                        Some(v) => expr_value(v, "hole_depth", "mm")?,
                        None => expr_value(&mm(drill_depth), "hole_depth", "mm")?,
                    },
                );
            let id = add_checked(s, o, format!("Hole {}", body_name(s, tip)))?;
            out.push(body_op_created(s, id, "hole"));
            let mut tp = p.clone();
            tp.points.clear();
            tp.faces.clear();
            tp.face = None;
            tp.target = Some(hname.clone());
            tp.extent = Some("length".into());
            tp.length = Some(match &p.length {
                Some(v) => v.clone(),
                None => mm(thread_depth),
            });
            tp.sizing = false;
            tp.up_to_face = None;
            tp.kind = Some("internal".into());
            for k in 1..=count {
                let face = format!("{hname}/rev[{k}:4]");
                let first = (gi == 0 && k == 1).then(|| name.clone()).flatten();
                let tname = match first {
                    Some(n) => n,
                    None => new_name(s, None, &name_prefix(p.name.as_deref(), "Thread"))?,
                };
                // Paroi plus courte que la longueur par défaut (trou débouchant d'une
                // plaque mince) : toute la paroi est filetée. Une longueur saisie reste.
                let mut tk = tp.clone();
                if p.length.is_none()
                    && let Some(wall) = wall_length(s, &face)
                    && wall < thread_depth - 1e-6
                {
                    tk.extent = Some("full".into());
                    tk.length = None;
                }
                out.push(thread_one(s, &tk, &face, None, None, Some(tname))?);
            }
            continue;
        }
        if custom {
            o = o.with("standard", Value::Text("custom".into()));
            if let Some(b) = &p.base {
                o = o.with("base", Value::Text(b.trim().to_string()));
            }
            o = custom_props(p, o, "profile_depth")?;
        } else {
            let size = p
                .designation
                .clone()
                .or_else(|| p.size.clone())
                .ok_or_else(|| {
                    crate::ops::missing_value(
                        "designation",
                        "give the `designation` of the tapped holes (e.g. `M6`)",
                    )
                })?;
            o = o.with("size", Value::Text(size.trim().to_string()));
            if let Some(n) = p.starts {
                o = o.with("starts", Value::Int(i64::from(n)));
            }
        }
        for (k, v) in [("tolerance_class", &p.tolerance_class), ("hand", &p.hand)] {
            if let Some(v) = v {
                o = o.with(k, Value::Text(v.trim().to_string()));
            }
        }
        let mm = |x: f64| json!(format!("{} mm", crate::threads::fmt_num(x)));
        o = o.with(
            "thread_depth",
            match &p.length {
                Some(v) => expr_value(v, "length", "mm")?,
                None => expr_value(&mm(thread_depth), "length", "mm")?,
            },
        );
        o = o.with(
            "depth",
            match &p.hole_depth {
                Some(v) => expr_value(v, "hole_depth", "mm")?,
                None => expr_value(&mm(drill_depth), "hole_depth", "mm")?,
            },
        );
        if let Some(v) = &p.hole_diameter {
            o = o.with("diameter", expr_value(v, "hole_diameter", "mm")?);
        }
        if modeled {
            // Filets taillés par le perçage lui-même (lot J3, FIL4-4) : un objet, qui se
            // rouvre avec ses points dans le dialogue Perçage.
            o = o.with("representation", Value::Text("modeled".into()));
            if let Some(v) = &p.profile {
                o = o.with("profile", Value::Text(v.trim().to_string()));
            }
            if let Some(v) = &p.clearance {
                o = o.with("clearance", expr_value(v, "clearance", "mm")?);
            }
        }
        let id = add_checked(s, o, format!("Hole {}", body_name(s, tip)))?;
        out.push(body_op_created(s, id, "hole"));
    }
    Ok(out)
}

/// Thread row of the operation (designation or custom properties, the taper of a
/// custom thread left aside), to compute the default depths, drill and stud of the
/// features made at points.
fn point_spec(s: &Session, p: &ThreadParams) -> Result<ThreadSpec, OpError> {
    let custom = p
        .standard
        .as_deref()
        .and_then(Family::parse)
        .is_some_and(|f| f == Family::Custom);
    if custom {
        let major = p
            .major_diameter
            .as_ref()
            .and_then(|v| length_mm(&s.doc, v))
            .ok_or_else(|| fail("a custom thread needs a `major_diameter` (e.g. `10 mm`)"))?;
        let pitch = match (p.tpi, p.pitch.as_ref().and_then(|v| length_mm(&s.doc, v))) {
            (Some(n), _) if n > 0.0 => None,
            (_, Some(x)) => Some(x),
            _ => return Err(fail("a custom thread needs a `pitch` (or a `tpi`)")),
        };
        // Angle : nombre en degrés, quantité d'angle en radians (base).
        let angle = match &p.flank_angle {
            Some(serde_json::Value::Number(n)) => n.as_f64(),
            Some(v @ serde_json::Value::String(t)) => match gustave_units::parse_number(t.trim()) {
                Some(x) => Some(x),
                None => length_mm(&s.doc, v).map(f64::to_degrees),
            },
            _ => None,
        };
        return custom_spec(&CustomInput {
            major_mm: major,
            pitch_mm: pitch,
            tpi: p.tpi.filter(|n| *n > 0.0),
            flank_angle_deg: angle,
            taper_ratio: None,
            depth_mm: p.depth.as_ref().and_then(|v| length_mm(&s.doc, v)),
            base: None,
            limits: None,
            name: None,
        })
        .map_err(fail);
    }
    let text = p
        .designation
        .clone()
        .or_else(|| p.size.clone())
        .ok_or_else(|| {
            crate::ops::missing_value(
                "designation",
                "give the `designation` of the tapped holes (e.g. `M6`)",
            )
        })?;
    let d = if is_male(p) {
        crate::threads::parse_designation(&text).map_err(fail)?
    } else {
        crate::threads::internal_designation(&text).map_err(fail)?.0
    };
    Ok(d.spec.clone())
}

/// Drill of a modelled tapped hole made at a point: the tap drill; with the 3D printing
/// profile, at least the basic minor diameter raised by the clearance on the flanks
/// (`2·c / sin β`: the nut crest keeps its width, lot I4, R-1857).
fn print_drill(doc: &gustave_document::Document, p: &ThreadParams, spec: &ThreadSpec) -> f64 {
    let print = p
        .profile
        .as_deref()
        .and_then(|t| crate::threads::geometry::ProfileMode::parse(t).ok())
        == Some(crate::threads::geometry::ProfileMode::Print);
    if !print {
        return spec.tap_drill_mm;
    }
    let c = p
        .clearance
        .as_ref()
        .and_then(|v| length_mm(doc, v))
        .unwrap_or(0.1)
        .max(0.0);
    let beta = (0.5 * spec.angle_deg()).to_radians();
    let raised = spec.minor_diameter_mm() + 2.0 * c / beta.sin().max(1e-3);
    round_to(spec.tap_drill_mm.max(raised), 3)
}

/// Checks the drill diameter typed for the holes made at points (R-1854): from the
/// smallest minor diameter to the tap drill (or the nominal diameter of a cosmetic
/// tapped hole modelled at its nominal size); else `thread.size_mismatch`.
fn check_drill(spec: &ThreadSpec, p: &ThreadParams, d: f64, modeled: bool) -> Result<(), OpError> {
    let class = p
        .tolerance_class
        .clone()
        .unwrap_or_else(|| spec.family.default_class(true).to_string());
    let zones = crate::threads::check::accepted_diameters(spec, true, &class);
    let (lo, hi) = zones
        .first()
        .copied()
        .unwrap_or((spec.minor_diameter_mm(), spec.tap_drill_mm));
    let tol = 1e-3;
    let nominal = !modeled && (d - spec.major_mm).abs() <= tol;
    let issue = if d < lo - tol {
        "too_small"
    } else if d > hi + tol && !nominal {
        "too_large"
    } else {
        return Ok(());
    };
    let r = |v: f64| round_to(v, 3);
    Err(OpError::failed(
        gustave_document::Fault::new(
            crate::codes::THREAD_SIZE_MISMATCH,
            format!(
                "a hole of Ø{} mm is {} for {} (Ø{}–{} mm): leave `hole_diameter` empty to \
                 drill at the tap drill (Ø{} mm)",
                crate::threads::fmt_num(r(d)),
                if issue == "too_small" {
                    "too small"
                } else {
                    "too large"
                },
                spec.row_name(),
                crate::threads::fmt_num(r(lo)),
                crate::threads::fmt_num(r(hi)),
                crate::threads::fmt_num(spec.tap_drill_mm)
            ),
        )
        .with("designation", spec.row_name())
        .with("kind", "drill")
        .with("issue", issue)
        .with("diameter_mm", r(d))
        .with("expected_mm", spec.tap_drill_mm)
        .with("fix", "drill"),
    ))
}
