//! Body features: `design.shell`, `design.hole`, `design.pattern`, `design.mirror`.
//!
//! Conception (français) : comme un congé, chacune de ces fonctions produit la version
//! suivante de son corps cible (`target`, toujours présent) ; elles n'ont donc pas de
//! propriété `operation` et la barre de reprise les insère dans la chaîne du corps
//! (crochet `poncelet.chain`, voir [`crate::splice_into_chain`]).
//!
//! - **Coque** (`design.shell`) : `thickness` (expression de longueur), `faces`
//!   (sélections persistantes des faces ouvertes ; vide = corps creux fermé). Faces
//!   intérieures : `Shell1/offset(<face>)`.
//! - **Perçage** (`design.hole`) : assistant ISO sur une face plane (`face`), aux
//!   positions `positions` (`[[u, v], …]` en mm dans le repère canonique de la face, voir
//!   [`crate::placement`]) ou aux points isolés d'une esquisse `sketch` dessinée dans ce
//!   même repère. Trois choix cumulables (lot K3, ADR-0028, [`crate::hole_model`]) :
//!   l'entrée `entry` (`simple` / `counterbore` / `countersink` /
//!   `counterbore_countersink` / `chamfer`), la nature `hole_type` (`simple` /
//!   `clearance` / `tapped` ; les anciens `counterbore` / `countersink` restent lus),
//!   `size` (`M6`…, tables de [`crate::hole_std`] et [`crate::threads`]) ou `diameter`,
//!   `fit`, et le fond `extent` (`blind` avec `depth`, `through_all`, ou `up_to_face`
//!   avec la face `up_to_face`), `bottom` (`point` : pointe de foret `drill_point`, 118°
//!   par défaut, ou `flat`). Faces : `Hole1/rev[k:s]` pour le trou n° `k`
//!   (1, 2…) et le rôle `s` : 2 = paroi du lamage / cône de fraisure / chanfrein,
//!   3 = fond du lamage, 4 = paroi du trou, 5 = fond (pointe), 7 = fraisure de l'arête du
//!   lamage. Un taraudage enregistre un filetage cosmétique structuré
//!   ([`crate::threads::Thread`], sortie `threads`) ; sa longueur se compte depuis le bas
//!   de l'entrée.
//! - **Répétition** (`design.pattern`) : `pattern` = `linear` (`direction`, `count`,
//!   `spacing`, et facultativement `direction2`, `count2`, `spacing2`) ou `circular`
//!   (`axis`, `count`, `angle` : 360° par défaut, réparti sur `count` ; un angle
//!   inférieur est réparti sur `count − 1` intervalles). `seeds` : fonctions répétées
//!   (extrusions, révolutions, perçages : leur outil est copié et appliqué avec leur
//!   opération) ; sans `seeds`, tout le corps est répété.
//! - **Symétrie** (`design.mirror`) : plan `plane` (`XY`/`XZ`/`YZ` ou plan de
//!   construction) ou face plane `face` du corps ; `seeds` comme ci-dessus.
//!
//! Noms des copies : `Pattern1/i<k>(<nom d'origine>)`, `k` = numéro d'instance (1, 2…,
//! ligne par ligne pour deux directions ; la graine garde ses noms). Les booléens
//! internes ne laissent pas d'enveloppe `in<k>(…)` : les faces existantes du corps
//! gardent leur nom.

use crate::cache::{BuiltShape, StableHasher};
use crate::feature::{
    Engine, Evaluated, Operation, SketchInput, kernel_error, material_of, quantity_prop,
    target_input, text_prop,
};
use crate::hole_model::{Entry, Extent, HoleModel, Nature, Tip};
use crate::hole_std::{CsinkHead, Fit, screw_holes, size_names};
use crate::placement::{Frame, axis_value, face_frame, plane_value, resolve_faces, selections_at};
use crate::threads::{Hand, Thread, ThreadKind};
use gustave_document::Fault;
use gustave_document::{EvalContext, Feature, Object, ObjectId, Outputs, Value};
use gustave_geom::{Curve2, Line2};
use gustave_math::{Point2, Tolerance};
use gustave_units::Dimension;
use kernel_api::gustave_math::{BBox3, Point3, Transform3, Vec3};
use kernel_api::{
    Axis, BooleanKind, FaceRole, Kernel, KernelError, Mesh, Profile, ProfileLoop, ProfileSegment,
    RevolveParams, TopoHistory, TopoId,
};
use kernel_mesh::MeshSolid;
use std::sync::Arc;

/// Kind of shell features.
pub const SHELL_KIND: &str = "design.shell";
/// Kind of hole features.
pub const HOLE_KIND: &str = "design.hole";
/// Kind of pattern features.
pub const PATTERN_KIND: &str = "design.pattern";
/// Kind of mirror features.
pub const MIRROR_KIND: &str = "design.mirror";

/// Maximum number of instances of a pattern.
pub const MAX_INSTANCES: usize = 1000;

/// Returns `true` for shell, hole, pattern, mirror and thread features.
pub fn is_body_op_kind(kind: &str) -> bool {
    matches!(
        kind,
        SHELL_KIND | HOLE_KIND | PATTERN_KIND | MIRROR_KIND | crate::thread_feature::THREAD_KIND
    )
}

/// `shell` / `hole` / `pattern` / `mirror` (the `operation` output).
pub(crate) fn operation_label(kind: &str) -> Option<&'static str> {
    match kind {
        SHELL_KIND => Some("shell"),
        HOLE_KIND => Some("hole"),
        PATTERN_KIND => Some("pattern"),
        MIRROR_KIND => Some("mirror"),
        crate::thread_feature::THREAD_KIND => Some("thread"),
        _ => None,
    }
}

/// Removes the `in<k>(…)` wrappers added by the feature's own booleans.
pub(crate) fn unwrap_names(solid: &MeshSolid, feature: &str) -> Result<MeshSolid, String> {
    let mut mesh = solid.mesh().clone();
    mesh.rename_faces(|f| f.unwrapped_from(feature));
    MeshSolid::from_mesh(mesh).map_err(kernel_error)
}

/// Copy of a mesh with every face renamed `<feature>/i<k>(<name>)`.
fn instance_mesh(mesh: &Mesh, t: &Transform3, feature: &str, k: u32) -> Mesh {
    let mut m = mesh.transformed(t);
    m.rename_faces(|f| {
        TopoId::new(
            feature,
            FaceRole::Instance {
                index: k,
                original: Box::new(f.clone()),
            },
        )
    });
    m
}

fn disjoint(a: &BBox3, b: &BBox3) -> bool {
    let gap = 1e-6;
    a.max.x + gap < b.min.x
        || b.max.x + gap < a.min.x
        || a.max.y + gap < b.min.y
        || b.max.y + gap < a.min.y
        || a.max.z + gap < b.min.z
        || b.max.z + gap < a.min.z
}

/// One solid made of several closed meshes: concatenated when their boxes are
/// disjoint, united otherwise.
fn combine(engine: &Engine, meshes: Vec<Mesh>, feature: &str) -> Result<MeshSolid, String> {
    let boxes: Vec<BBox3> = meshes.iter().map(Mesh::bbox).collect();
    let all_disjoint =
        (0..boxes.len()).all(|i| (i + 1..boxes.len()).all(|j| disjoint(&boxes[i], &boxes[j])));
    let mut it = meshes.into_iter();
    let first = it.next().ok_or("nothing to combine")?;
    if all_disjoint {
        let mut m = first;
        for x in it {
            m.append(&x);
        }
        return MeshSolid::from_mesh(m).map_err(kernel_error);
    }
    let mut cur = MeshSolid::from_mesh(first).map_err(kernel_error)?;
    for x in it {
        let s = MeshSolid::from_mesh(x).map_err(kernel_error)?;
        let r = engine
            .kernel
            .boolean(&cur, &s, BooleanKind::Union, feature)
            .map_err(|e| format!("joining the instances failed: {}", kernel_error(e)))?;
        cur = unwrap_names(&r.shape, feature)?;
    }
    Ok(cur)
}

/// History of a feature that keeps the names of the faces it does not create.
pub(crate) fn history_of(before: &BuiltShape, after: &MeshSolid) -> TopoHistory {
    let mut h = TopoHistory::default();
    for f in &after.mesh().faces {
        if before.faces.iter().any(|d| &d.id == f) {
            h.modified.push((f.clone(), f.clone()));
        } else {
            h.generated.push(f.clone());
        }
    }
    for d in &before.faces {
        if !after.mesh().faces.contains(&d.id) {
            h.deleted.push(d.id.clone());
        }
    }
    h
}

fn count_prop(
    ctx: &EvalContext<'_>,
    o: &Object,
    key: &str,
    default: Option<usize>,
) -> Result<usize, String> {
    let n = match o.props.get(key) {
        None => return default.ok_or_else(|| format!("missing `{key}` (number of instances)")),
        Some(Value::Int(i)) => *i as f64,
        Some(_) => quantity_prop(ctx, o, key, Dimension::NONE, "4", true)
            .map_err(|f| f.message)?
            .unwrap_or(0.0),
    };
    if !(n.fract() == 0.0 && n >= 1.0) {
        return Err(format!(
            "`{key}` must be a whole number of at least 1, got {n}"
        ));
    }
    if n as usize > MAX_INSTANCES {
        return Err(format!("`{key}` is limited to {MAX_INSTANCES} instances"));
    }
    Ok(n as usize)
}

fn seeds_of(o: &Object) -> Result<Vec<ObjectId>, String> {
    match o.props.get("seeds") {
        None => Ok(Vec::new()),
        Some(Value::Refs(ids)) => Ok(ids.clone()),
        Some(Value::Ref(id)) => Ok(vec![*id]),
        Some(other) => Err(format!(
            "`seeds` must be references to features, got {}",
            other.type_name()
        )),
    }
}

/// Instances (number, transform) of a pattern or mirror, the seed excluded.
fn instances(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
    base: &BuiltShape,
    target: ObjectId,
    depth: usize,
) -> Result<Vec<(u32, Transform3)>, Fault> {
    if o.kind == MIRROR_KIND {
        let plane = if o.props.contains_key("face") {
            face_frame(engine, ctx, o, "face", target, depth)?
        } else {
            match o.props.get("plane") {
                Some(v) => plane_value(ctx, "plane", v)?,
                None => return Err("missing mirror `plane` (or `face`)".into()),
            }
        };
        return Ok(vec![(1, reflection(&plane))]);
    }
    let _ = base;
    let kind = text_prop(o, "pattern")?
        .map(|t| t.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "linear".into());
    let mut out = Vec::new();
    match kind.as_str() {
        "linear" => {
            let dir = |key: &str| -> Result<Option<Vec3>, String> {
                o.props
                    .get(key)
                    .map(|v| axis_value(ctx, key, v).map(|a| a.direction))
                    .transpose()
            };
            let d1 =
                dir("direction")?.ok_or("missing `direction` (X, Y, Z or a construction axis)")?;
            let c1 = count_prop(ctx, o, "count", None)?;
            let s1 = quantity_prop(ctx, o, "spacing", Dimension::LENGTH, "20 mm", true)?
                .ok_or("missing `spacing` (distance between instances, e.g. `20 mm`)")?;
            let d2 = dir("direction2")?;
            let c2 = if d2.is_some() {
                count_prop(ctx, o, "count2", None)?
            } else {
                1
            };
            let s2 = if d2.is_some() {
                quantity_prop(ctx, o, "spacing2", Dimension::LENGTH, "20 mm", true)?
                    .ok_or("missing `spacing2`")?
            } else {
                0.0
            };
            if c1 * c2 > MAX_INSTANCES {
                return Err(format!("a pattern is limited to {MAX_INSTANCES} instances").into());
            }
            if s1.abs() < 1e-9 || (d2.is_some() && s2.abs() < 1e-9) {
                return Err(crate::dressup::zero_value("spacing"));
            }
            if let Some(d2) = d2
                && d1.cross(d2).length() < 1e-9
            {
                return Err("`direction2` must not be parallel to `direction`".into());
            }
            let d2 = d2.unwrap_or(Vec3::ZERO);
            for j in 0..c2 {
                for i in 0..c1 {
                    if i == 0 && j == 0 {
                        continue;
                    }
                    let v = d1 * (s1 * i as f64) + d2 * (s2 * j as f64);
                    out.push(((j * c1 + i) as u32, Transform3::translation(v)));
                }
            }
        }
        "circular" => {
            let axis = match o.props.get("axis") {
                Some(v) => axis_value(ctx, "axis", v)?,
                None => return Err("missing `axis` (X, Y, Z or a construction axis)".into()),
            };
            let c = count_prop(ctx, o, "count", None)?;
            let angle = quantity_prop(ctx, o, "angle", Dimension::ANGLE, "360 deg", false)?
                .unwrap_or(std::f64::consts::TAU);
            if angle.abs() < 1e-9 || angle.abs() > std::f64::consts::TAU + 1e-9 {
                return Err("`angle` must be between 0 and 360 deg".into());
            }
            let full = (angle.abs() - std::f64::consts::TAU).abs() < 1e-9;
            let step = if full {
                angle / c as f64
            } else if c > 1 {
                angle / (c - 1) as f64
            } else {
                0.0
            };
            let o3 = axis.origin.to_vec();
            for k in 1..c {
                let t = Transform3::translation(-o3)
                    .then(&Transform3::rotation(axis.direction, step * k as f64))
                    .then(&Transform3::translation(o3));
                out.push((k as u32, t));
            }
        }
        other => {
            return Err(format!("unknown pattern `{other}` (expected linear or circular)").into());
        }
    }
    if out.is_empty() {
        return Err("the pattern has a single instance (count = 1): nothing to repeat".into());
    }
    Ok(out)
}

/// Reflection about a plane.
fn reflection(p: &Frame) -> Transform3 {
    let n = p.normal;
    let h = 2.0 * n.dot(p.origin.to_vec());
    let a = [n.x, n.y, n.z];
    let mut m = [[0.0; 4]; 3];
    for (r, row) in m.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().take(3).enumerate() {
            *cell = if r == c { 1.0 } else { 0.0 } - 2.0 * a[r] * a[c];
        }
        row[3] = h * a[r];
    }
    Transform3 { m }
}

fn hash_transform(h: &mut StableHasher, t: &Transform3) {
    for row in &t.m {
        for v in row {
            h.f64(*v);
        }
    }
}

// ------------------------------------------------------------------------- holes

/// Hole geometry and thread of a hole feature.
pub(crate) struct HoleSpec {
    /// Points `(r, z)` of the half section (z = 0 on the face, material at z < 0),
    /// with the tag of the segment ending at each point.
    section: Vec<(Point2, u32)>,
    /// Drill diameter.
    pub(crate) diameter: f64,
    /// Depth of the entry (counterbore, countersink, chamfer) below the face: the
    /// drilled (and tapped) bore starts there (lot K3 of doc 19).
    entry_depth: f64,
    thread: Option<Thread>,
    /// Modelled tapping (`representation = modeled`, lot J3 of doc 19).
    tap: Option<crate::thread_feature::HoleTap>,
    /// What an assembly needs to screw into the hole (lot L2 of doc 19, ADR-0033).
    info: HoleInfo,
}

/// Description of a hole published for assemblies (`hole_info` output, lot L2 of doc
/// 19, ADR-0033): where a screw head sits, how deep the hole goes, its screw size.
#[derive(Debug, Clone, PartialEq)]
struct HoleInfo {
    entry: Entry,
    nature: Nature,
    /// Screw size or thread designation (`size`), when given.
    size: Option<String>,
    /// Depth from the face (blind) or length cut (open).
    depth: f64,
    /// The hole opens at the far end (through all, up to an exit face).
    open: bool,
    /// Diameter of the counterbore or countersink.
    entry_diameter: Option<f64>,
}

/// Row of a tapped hole: a table row or a custom thread (doc 19 R-1202).
struct TappedRow<'a> {
    spec: &'a crate::threads::ThreadSpec,
}

/// How far a hole goes: blind (`depth`), or a computed length (`through_all`, or
/// `up_to_face` on a face the hole opens into), or a computed blind depth (`up_to_face`
/// on a face inside the matter).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Reach {
    /// Blind hole of depth `depth`.
    Blind,
    /// Open at the far end: length to go past (flat end, a margin further).
    Open(f64),
    /// Blind hole of this computed depth (its bottom follows `bottom`).
    Depth(f64),
}

fn hole_model(o: &Object) -> Result<HoleModel, String> {
    HoleModel::read(
        text_prop(o, "hole_type")?.as_deref(),
        text_prop(o, "entry")?.as_deref(),
    )
}

/// Threaded length longer than the bore below the entry (code `hole.thread_too_long`).
fn thread_too_long(thread_mm: f64, max_mm: f64, entry_mm: f64) -> Fault {
    Fault::new(
        crate::codes::HOLE_THREAD_TOO_LONG,
        format!(
            "the threaded length ({thread_mm} mm) exceeds the hole depth below its entry \
             ({max_mm} mm)"
        ),
    )
    .with("thread_mm", mm_param(thread_mm))
    .with("max_mm", mm_param(max_mm))
    .with("entry_mm", mm_param(entry_mm))
}

/// A hole that cannot go « up to » its face (code `hole.up_to_face`).
fn up_to_face_fault(issue: &str) -> Fault {
    let text = match issue {
        "parallel_axis" => "the face « up to » is parallel to the hole axis",
        "not_parallel" => {
            "the face « up to » is not parallel to the start face: the holes would get \
             different depths (use one hole per feature)"
        }
        _ => "the face « up to » is not below the start face",
    };
    Fault::new(crate::codes::HOLE_UP_TO_FACE, text).with("issue", issue)
}

fn len_prop(ctx: &EvalContext<'_>, o: &Object, key: &str, ex: &str) -> Result<Option<f64>, Fault> {
    let v = quantity_prop(ctx, o, key, Dimension::LENGTH, ex, true)?;
    if v.is_some_and(|x| x <= 0.0) {
        return Err(crate::dressup::not_positive(key));
    }
    Ok(v)
}

/// Distance from `origin` (on the surface of the solid) along `dir` to the nearest point
/// where the ray leaves the matter (a triangle facing `dir`), if any.
fn exit_distance(mesh: &kernel_api::Mesh, origin: Point3, dir: Vec3) -> Option<f64> {
    let mut best: Option<f64> = None;
    for (i, tri) in mesh.triangles.iter().enumerate() {
        let n = mesh.normals[i];
        if n.x * dir.x + n.y * dir.y + n.z * dir.z <= 1e-9 {
            continue;
        }
        let [a, b, c] = tri.map(|k| mesh.positions[k as usize]);
        let e1 = b - a;
        let e2 = c - a;
        let p = dir.cross(e2);
        let det = e1.dot(p);
        if det.abs() < 1e-12 {
            continue;
        }
        let s = origin - a;
        let u = s.dot(p) / det;
        if !(-1e-9..=1.0 + 1e-9).contains(&u) {
            continue;
        }
        let q = s.cross(e1);
        let v = dir.dot(q) / det;
        if v < -1e-9 || u + v > 1.0 + 1e-9 {
            continue;
        }
        let t = e2.dot(q) / det;
        if t > 1e-6 && best.is_none_or(|b| t < b) {
            best = Some(t);
        }
    }
    best
}

/// Missing value of a hole (code `object.missing_property`, param `key`): the dialog
/// says which field to fill (revue doc 19, lot H2, R-1554).
fn missing(key: &str, message: impl Into<String>) -> Fault {
    Fault::new(gustave_document::codes::OBJECT_MISSING_PROPERTY, message).with("key", key)
}

/// Rounded millimetres of a fault parameter.
fn mm_param(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Counterbore or countersink not wider than the hole (code `hole.recess_too_small`).
fn recess_too_small(recess: &str, recess_mm: f64, hole_mm: f64) -> Fault {
    Fault::new(
        crate::codes::HOLE_RECESS_TOO_SMALL,
        format!("the {recess} (Ø{recess_mm} mm) must be wider than the hole (Ø{hole_mm} mm)"),
    )
    .with("recess", recess)
    .with("recess_mm", mm_param(recess_mm))
    .with("hole_mm", mm_param(hole_mm))
}

/// Counterbore or countersink as deep as the hole (code `hole.recess_too_deep`).
fn recess_too_deep(recess: &str, depth_mm: f64, hole_depth_mm: f64) -> Fault {
    Fault::new(
        crate::codes::HOLE_RECESS_TOO_DEEP,
        format!("the {recess} is deeper than the hole"),
    )
    .with("recess", recess)
    .with("recess_depth_mm", mm_param(depth_mm))
    .with("hole_depth_mm", mm_param(hole_depth_mm))
}

/// Hole section and thread from the properties; `reach`: how far the hole goes.
fn hole_spec(ctx: &EvalContext<'_>, o: &Object, reach: Reach) -> Result<HoleSpec, Fault> {
    let model = hole_model(o)?;
    let explicit_clearance =
        text_prop(o, "hole_type")?.is_some_and(|t| t.trim().eq_ignore_ascii_case("clearance"));
    let size = text_prop(o, "size")?;
    let fit = text_prop(o, "fit")?.map_or(Ok(Fit::Normal), |f| f.parse::<Fit>())?;
    let mut thread = None;
    let mut tap = None;
    let mut taper_ream: Option<f64> = None;
    let diameter = match model.nature {
        Nature::Tapped => {
            // Taraudage personnalisé (doc 19 R-1202) : même description que la fonction
            // filetage (`standard = "custom"`, ADR-0020) ; sinon une désignation.
            let (spec, s, d_hand, d_class, d_starts) = if crate::thread_feature::is_custom(o) {
                let spec = crate::thread_feature::custom_thread_spec_with(ctx, o, "profile_depth")
                    .map_err(|e| format!("tapped hole: {e}"))?;
                let s = spec.row_name();
                (spec, s, Hand::Right, String::new(), 1)
            } else {
                let s = size.clone().ok_or_else(|| {
                    missing(
                        "size",
                        "a tapped hole needs a `size` (e.g. `M6`, `1/4-20 UNC`, `Rc 1/2`)",
                    )
                })?;
                // R (extérieur) : le taraudage est Rp par défaut (EN 10226-1), Rc si
                // demandé.
                let (d, _) = crate::threads::internal_designation(&s)
                    .map_err(|e| format!("tapped hole: {e}"))?;
                (d.spec.clone(), s, d.hand, d.class.clone(), 1)
            };
            let s = s.as_str();
            if !spec.family.allows(true) {
                return Err(format!(
                    "`{s}` is an external thread: tap the matching internal thread instead"
                )
                .into());
            }
            let hand = match text_prop(o, "hand")? {
                Some(h) => Hand::parse(&h)?,
                None => d_hand,
            };
            let class = text_prop(o, "tolerance_class")?.unwrap_or(d_class);
            let starts = match o.props.get("starts") {
                None => d_starts,
                Some(Value::Int(i)) if (1..=16).contains(i) => *i as u32,
                Some(Value::Real(r)) if r.fract() == 0.0 && (1.0..=16.0).contains(r) => *r as u32,
                Some(_) => return Err("`starts` must be a whole number from 1 to 16".into()),
            };
            let d = TappedRow { spec: &spec };
            let mut t = Thread::from_spec(d.spec, ThreadKind::Internal, &class, hand, starts)?;
            // Taraudage conique (Rc, NPT) : foret droit (défaut) ou alésoir conique 1:16.
            let practice = text_prop(o, "drill_practice")?
                .map(|t| t.trim().to_ascii_lowercase().replace([' ', '-'], "_"));
            let drill = match (d.spec.taper, practice.as_deref()) {
                (_, None | Some("") | Some("straight") | Some("straight_drill")) => {
                    t.drill_practice =
                        Some(format!("straight drill: {}", d.spec.tap_drill_practice));
                    d.spec.tap_drill_mm
                }
                (Some(tp), Some("taper_ream") | Some("tapered_ream") | Some("ream")) => {
                    // Alésage conique au diamètre intérieur, plan de jauge sur la face.
                    let top = tp.gauge_major_mm - d.spec.major_to_minor();
                    taper_ream = Some(top);
                    t.drill_practice = Some(
                        "taper ream 1:16 at the minor diameter (gauge plane on the face)".into(),
                    );
                    top
                }
                (None, Some(_)) => {
                    return Err(format!(
                        "`drill_practice` applies to taper threads (Rc, NPT), not to `{s}`"
                    )
                    .into());
                }
                (_, Some(other)) => {
                    return Err(format!(
                        "unknown drill practice `{other}` (straight or taper_ream)"
                    )
                    .into());
                }
            };
            // Taraudage modélisé (lot J3, ENV4-1 / FIL4-4) : les filets sont taillés dans
            // chaque paroi après le perçage ; profil d'impression : perçage au moins au
            // petit diamètre de base augmenté de 2c / sin β (comme depuis des points).
            let modeled = matches!(
                text_prop(o, "representation")?
                    .map(|t| t.trim().to_ascii_lowercase())
                    .as_deref(),
                Some("modeled") | Some("modelled") | Some("model")
            );
            let mut drill = drill;
            if modeled {
                let mode = crate::threads::geometry::ProfileMode::parse(
                    &text_prop(o, "profile")?.unwrap_or_default(),
                )?;
                let clearance = if mode == crate::threads::geometry::ProfileMode::Print {
                    quantity_prop(ctx, o, "clearance", Dimension::LENGTH, "0.1 mm", true)?
                        .unwrap_or(0.1)
                        .max(0.0)
                } else {
                    0.0
                };
                if mode == crate::threads::geometry::ProfileMode::Print {
                    let beta = (0.5 * d.spec.angle_deg()).to_radians();
                    let raised =
                        d.spec.minor_diameter_mm() + 2.0 * clearance / beta.sin().max(1e-3);
                    drill = crate::threads::family::round_to(drill.max(raised), 3);
                }
                t.representation = crate::threads::Representation::Modeled;
                tap = Some(crate::thread_feature::HoleTap {
                    spec: d.spec.clone(),
                    class: class.clone(),
                    hand,
                    starts,
                    mode,
                    clearance,
                });
            }
            thread = Some(t);
            len_prop(ctx, o, "diameter", "5 mm")?.unwrap_or(drill)
        }
        Nature::Simple | Nature::Clearance => match len_prop(ctx, o, "diameter", "6.6 mm")? {
            Some(d) => d,
            None => {
                // Ni diamètre ni taille de vis : la valeur manquante est le diamètre
                // (revue doc 19, lot H2, R-1554), la taille pour un trou de passage
                // explicite (lot K3).
                let s = size.as_deref().ok_or_else(|| {
                    if explicit_clearance {
                        missing(
                            "size",
                            "a clearance hole needs a screw `size` (e.g. `M6`) or a `diameter`",
                        )
                    } else {
                        missing(
                            "diameter",
                            "a hole needs a `diameter` or a screw `size` (e.g. `M6`)",
                        )
                    }
                })?;
                screw_holes(s)
                    .ok_or_else(|| {
                        Fault::from(format!(
                            "unknown ISO metric size `{s}` (available: {})",
                            size_names()
                        ))
                    })?
                    .clearance(fit)
            }
        },
    };
    let r = 0.5 * diameter;
    let (length, open) = match reach {
        Reach::Open(l) => (l, true),
        Reach::Depth(d) => (d, false),
        Reach::Blind => (
            len_prop(ctx, o, "depth", "10 mm")?.ok_or_else(|| {
                missing(
                    "depth",
                    "missing `depth` (e.g. `10 mm`) or use extent `through_all`",
                )
            })?,
            false,
        ),
    };
    let tip = Tip::parse(&text_prop(o, "bottom")?.unwrap_or_default())?;
    let point = quantity_prop(ctx, o, "drill_point", Dimension::ANGLE, "118 deg", false)?
        .unwrap_or(118f64.to_radians());
    let flat = open || tip == Tip::Flat || point <= 1e-9 || point >= std::f64::consts::PI - 1e-9;
    let margin = 0.5_f64;
    // Rayon du perçage à la cote z (alésage conique 1:16 : le rayon diminue de 1/32 par
    // unité de profondeur).
    let r_at = |z: f64| taper_ream.map_or(r, |top| 0.5 * top + z / 32.0);
    let screw = size.as_deref().and_then(screw_holes);
    let csink_angle = || -> Result<f64, Fault> {
        let ang = quantity_prop(ctx, o, "csink_angle", Dimension::ANGLE, "90 deg", false)?
            .unwrap_or(std::f64::consts::FRAC_PI_2);
        if !(ang > 0.0 && ang < std::f64::consts::PI) {
            return Err("`csink_angle` must be between 0 and 180 deg".into());
        }
        Ok(ang)
    };
    // Section depuis le haut de l'axe, vers l'extérieur puis vers le bas : l'entrée
    // (lamage, fraisure, chanfrein), puis le perçage, puis le fond (lot K3 : l'entrée et
    // la nature du trou se cumulent).
    let mut sec: Vec<(Point2, u32)> = vec![(Point2::new(0.0, margin), 6)];
    let mut entry_depth = 0.0;
    match model.entry {
        Entry::Simple => match taper_ream {
            Some(top) => sec.push((Point2::new(0.5 * top + margin / 32.0, margin), 1)),
            None => sec.push((Point2::new(r, margin), 1)),
        },
        Entry::Counterbore | Entry::CounterboreCountersink => {
            let cd = len_prop(ctx, o, "cbore_diameter", "11 mm")?
                .or(screw.map(|t| t.cbore_diameter))
                .ok_or_else(|| {
                    missing("cbore_diameter", "give `cbore_diameter` (no standard size)")
                })?;
            let ch = len_prop(ctx, o, "cbore_depth", "6 mm")?
                .or(screw.map(|t| t.cbore_depth()))
                .ok_or_else(|| missing("cbore_depth", "give `cbore_depth` (no standard size)"))?;
            if cd <= diameter {
                return Err(recess_too_small("counterbore", cd, diameter));
            }
            if ch >= length {
                return Err(recess_too_deep("counterbore", ch, length));
            }
            if model.entry == Entry::CounterboreCountersink {
                // Fraisure de l'arête du lamage : pas de valeur normalisée.
                let sd = len_prop(ctx, o, "csink_diameter", "14 mm")?.ok_or_else(|| {
                    missing(
                        "csink_diameter",
                        "give `csink_diameter` (countersink of the counterbore edge)",
                    )
                })?;
                let ang = csink_angle()?;
                if sd <= cd {
                    return Err(recess_too_small("cbore_countersink", sd, cd));
                }
                let tan = (0.5 * ang).tan();
                let hc = (0.5 * sd - 0.5 * cd) / tan;
                if hc >= ch {
                    return Err(recess_too_deep("cbore_countersink", hc, ch));
                }
                sec.push((Point2::new(0.5 * sd + margin * tan, margin), 1));
                sec.push((Point2::new(0.5 * cd, -hc), 7));
            } else {
                sec.push((Point2::new(0.5 * cd, margin), 1));
            }
            sec.push((Point2::new(0.5 * cd, -ch), 2));
            sec.push((Point2::new(r_at(-ch), -ch), 3));
            entry_depth = ch;
        }
        Entry::Countersink => {
            // Famille de tête fraisée (vérification du 2026-11-18) : ISO 10642 (DIN 74 F,
            // défaut) ou ISO 7721 (ISO 15065).
            let head = text_prop(o, "csink_head")?
                .map_or(Ok(CsinkHead::DEFAULT), |h| h.parse::<CsinkHead>())?;
            let cd = len_prop(ctx, o, "csink_diameter", "12.4 mm")?
                .or(screw.and_then(|t| t.csink_diameter(head)))
                .ok_or_else(|| {
                    missing(
                        "csink_diameter",
                        format!(
                            "no standard countersink for `{}` with `{}` heads: give \
                             `csink_diameter` or another `csink_head`",
                            size.clone().unwrap_or_default(),
                            head.as_str()
                        ),
                    )
                })?;
            let ang = csink_angle()?;
            if cd <= diameter {
                return Err(recess_too_small("countersink", cd, diameter));
            }
            let tan = (0.5 * ang).tan();
            let h = (0.5 * cd - r) / tan;
            if h >= length {
                return Err(recess_too_deep("countersink", h, length));
            }
            sec.push((Point2::new(0.5 * cd + margin * tan, margin), 1));
            sec.push((Point2::new(r_at(-h), -h), 2));
            entry_depth = h;
        }
        Entry::Chamfer => {
            // Chanfrein d'entrée à 45° : longueur radiale = longueur axiale.
            let c = len_prop(ctx, o, "chamfer", "0.5 mm")?
                .ok_or_else(|| missing("chamfer", "give the entry `chamfer` (e.g. `0.5 mm`)"))?;
            if c >= length {
                return Err(recess_too_deep("chamfer", c, length));
            }
            sec.push((Point2::new(r + c + margin, margin), 1));
            sec.push((Point2::new(r_at(-c), -c), 2));
            entry_depth = c;
        }
    }
    let bottom = if open { -(length + margin) } else { -length };
    let rb = r_at(bottom);
    sec.push((Point2::new(rb, bottom), 4));
    if flat {
        sec.push((Point2::new(0.0, bottom), 5));
    } else {
        let tip = rb / (0.5 * point).tan();
        sec.push((Point2::new(0.0, bottom - tip), 5));
    }
    if let Some(t) = thread.as_mut() {
        // Longueur filetée comptée depuis le bas de l'entrée (lot K3) : elle tient dans
        // le perçage sous le lamage, la fraisure ou le chanfrein.
        let td = len_prop(ctx, o, "thread_depth", "12 mm")?;
        let avail = length - entry_depth;
        t.length_mm = match (open, td) {
            (true, None) => None,
            (_, Some(d)) => {
                if d > avail + 1e-9 {
                    return Err(thread_too_long(d, avail, entry_depth));
                }
                Some(d)
            }
            (false, None) => {
                // Default thread length: bore depth minus 3 pitches (tap run-out,
                // ISO 4753 / DIN 76), at least one pitch.
                let p = t.pitch_mm.unwrap_or(1.0);
                Some((avail - 3.0 * p).max(p))
            }
        };
    }
    let entry_diameter = sec
        .iter()
        .find(|(_, tag)| *tag == 2)
        .map(|(p, _)| 2.0 * p.x)
        .filter(|_| {
            matches!(
                model.entry,
                Entry::Counterbore | Entry::CounterboreCountersink
            )
        })
        .or_else(|| {
            (model.entry == Entry::Countersink)
                .then(|| sec.iter().find(|(_, tag)| *tag == 1).map(|(p, _)| p.x))
                .flatten()
                .map(|x| 2.0 * x)
        });
    Ok(HoleSpec {
        section: sec,
        diameter,
        entry_depth,
        thread,
        tap,
        info: HoleInfo {
            entry: model.entry,
            nature: model.nature,
            size,
            depth: length,
            open,
            entry_diameter,
        },
    })
}

/// Hole positions in the face frame: `positions`, or the points of `sketch` chosen by
/// `sketch_points` ([`crate::sketch_place::PointRule`], isolated points by default).
///
/// A sketch with its own support (plane, face) gives world points, projected on the
/// face; a sketch without support is read in the face frame (historical behaviour).
pub(crate) fn hole_positions(
    ctx: &EvalContext<'_>,
    o: &Object,
    face: &Frame,
) -> Result<Vec<Point2>, Fault> {
    if let Some(v) = o.props.get("positions") {
        let Value::Json(j) = v else {
            return Err("`positions` must be a JSON list of [u, v] (mm)".into());
        };
        let list = j
            .as_array()
            .ok_or("`positions` must be a list of [u, v] (mm)")?;
        let mut out = Vec::new();
        for p in list {
            let a = p.as_array().filter(|a| a.len() == 2);
            let (Some(u), Some(w)) = (a.and_then(|a| a[0].as_f64()), a.and_then(|a| a[1].as_f64()))
            else {
                return Err(format!("hole position {p} must be [u, v] in mm").into());
            };
            out.push(Point2::new(u, w));
        }
        if out.is_empty() {
            return Err("`positions` is empty".into());
        }
        return Ok(out);
    }
    if let Some(Value::Ref(sk_id)) = o.props.get("sketch") {
        let mut tmp = o.clone();
        tmp.props.insert("profile".into(), Value::Ref(*sk_id));
        let sk: SketchInput = crate::feature::sketch_input(ctx, &tmp)?;
        let rule = crate::sketch_place::PointRule::of(o)?;
        let pts = crate::sketch_place::rule_points(&sk.solved, &rule);
        if pts.is_empty() {
            use crate::sketch_place::PointRule as R;
            let code = match &rule {
                R::Isolated => "isolated",
                R::Centers => "centers",
                R::IsolatedAndCenters => "isolated_and_centers",
                R::All => "all",
                R::Ids(_) => "ids",
            };
            return Err(Fault::new(
                crate::codes::HOLE_NO_POINTS,
                format!(
                    "sketch `{}` has no {} to place holes on (add points with \
                     sketch.add_point, or change `sketch_points`)",
                    sk.name,
                    rule.describe()
                ),
            )
            .with("sketch", sk.name.as_str())
            .with("rule", code));
        }
        let own = match ctx.output(*sk_id, "frame") {
            Some(Value::Json(j)) => Frame::from_json(j),
            _ => None,
        };
        let snap = |v: f64| {
            let r = (v / crate::SNAP).round() * crate::SNAP;
            if r == 0.0 { 0.0 } else { r }
        };
        return Ok(pts
            .into_iter()
            .map(|(_, p)| match &own {
                None => p,
                Some(f) => {
                    // Point de l'esquisse dans la pièce, projeté sur la face d'appui.
                    let w = f.origin + f.x * p.x + f.y * p.y;
                    let d = w - face.origin;
                    Point2::new(snap(d.dot(face.x)), snap(d.dot(face.y)))
                }
            })
            .collect());
    }
    Err("give the hole `positions` ([[u, v], …] in mm) or a `sketch` with points".into())
}

impl Engine {
    /// Tool solid of a hole feature (every hole), its spec and the face frame.
    pub(crate) fn hole_tool(
        &self,
        ctx: &EvalContext<'_>,
        o: &Object,
        depth: usize,
    ) -> Result<(MeshSolid, HoleSpec, Frame, Vec<Point2>), Fault> {
        let target = target_input(ctx, o, Operation::Cut)?.ok_or("a hole needs a `target` body")?;
        let frame = face_frame(self, ctx, o, "face", target.id, depth)?;
        let positions = hole_positions(ctx, o, &frame)?;
        let extent = Extent::parse(&text_prop(o, "extent")?.unwrap_or_default())?;
        let reach = match extent {
            Extent::Blind => Reach::Blind,
            Extent::ThroughAll => {
                let shape = self.target_shape(ctx, &target, depth)?;
                let bb = shape.unit_mass.bbox;
                let mut deep = 0.0f64;
                for i in 0..8 {
                    let c = Point3::new(
                        if i & 1 == 0 { bb.min.x } else { bb.max.x },
                        if i & 2 == 0 { bb.min.y } else { bb.max.y },
                        if i & 4 == 0 { bb.min.z } else { bb.max.z },
                    );
                    deep = deep.max(-frame.distance(c));
                }
                if deep <= 1e-9 {
                    return Err("through all: the body lies above the face".into());
                }
                Reach::Open(deep + 1.0)
            }
            Extent::UpToFace => {
                // Jusqu'à une face plane (lot K3) : profondeur mesurée le long de l'axe
                // jusqu'au plan de la face. Une face qui regarde dans le sens du perçage
                // est une sortie de matière : le trou s'y ouvre (fond plat, un peu au-delà,
                // comme « à travers tout ») ; sinon le trou s'arrête à son niveau, avec le
                // fond choisi.
                let to = face_frame(self, ctx, o, "up_to_face", target.id, depth)?;
                let down = Vec3::new(-frame.normal.x, -frame.normal.y, -frame.normal.z);
                let along = down.dot(to.normal);
                if along.abs() < 1e-6 {
                    return Err(up_to_face_fault("parallel_axis"));
                }
                let depths: Vec<f64> = positions
                    .iter()
                    .map(|p| {
                        let c = frame.origin + frame.x * p.x + frame.y * p.y;
                        (to.origin - c).dot(to.normal) / along
                    })
                    .collect();
                let d = depths.first().copied().unwrap_or(0.0);
                if depths.iter().any(|x| *x <= 1e-6) {
                    return Err(up_to_face_fault("behind"));
                }
                if depths.iter().any(|x| (x - d).abs() > 1e-6) {
                    return Err(up_to_face_fault("not_parallel"));
                }
                if along > 0.0 {
                    Reach::Open(d)
                } else {
                    Reach::Depth(d)
                }
            }
        };
        let spec = hole_spec(ctx, o, reach)?;
        let tol = Tolerance {
            linear: 1e-7,
            ..Tolerance::default()
        };
        let mut meshes = Vec::with_capacity(positions.len());
        for (k, p) in positions.iter().enumerate() {
            let centre = frame.origin + frame.x * p.x + frame.y * p.y;
            let section_frame = Transform3::from_frame(centre, frame.x, frame.normal)
                .ok_or("degenerate face frame")?;
            let n = spec.section.len();
            let segs: Vec<ProfileSegment> = (0..n)
                .map(|i| {
                    let (a, _) = spec.section[i];
                    let (b, tag) = spec.section[(i + 1) % n];
                    ProfileSegment::new(Curve2::Line(Line2 { start: a, end: b }), tag)
                })
                .collect();
            let tag = k as u32 + 1;
            let profile =
                Profile::new(section_frame, ProfileLoop::new(segs, tag), Vec::new(), &tol)
                    .map_err(|e| format!("hole {tag}: {}", kernel_error(e)))?;
            let op = self
                .kernel
                .revolve(
                    &profile,
                    &RevolveParams {
                        feature: o.name.clone(),
                        axis: Axis::new(centre, frame.normal),
                        angle: std::f64::consts::TAU,
                    },
                )
                .map_err(|e| format!("hole {tag}: {}", kernel_error(e)))?;
            meshes.push(op.shape.mesh().clone());
        }
        let tool = combine(self, meshes, &o.name)?;
        Ok((tool, spec, frame, positions))
    }

    /// Evaluates a shell, hole, pattern or mirror feature.
    pub(crate) fn evaluate_body_op(
        &self,
        ctx: &EvalContext<'_>,
        o: &Object,
        depth: usize,
    ) -> Result<Evaluated, Fault> {
        let what = operation_label(&o.kind).unwrap_or("feature");
        if !matches!(o.props.get("target"), Some(Value::Ref(_))) {
            return Err(format!("a {what} needs a `target` body").into());
        }
        let target =
            target_input(ctx, o, Operation::Join)?.ok_or("the target body feature is missing")?;
        let material = material_of(ctx, o, Some(&target))?;
        let base = self.target_shape(ctx, &target, depth)?;
        let mut h = StableHasher::new();
        h.str(&o.kind)
            .str(&o.id.to_string())
            .str(&o.name)
            .u64(target.key)
            .f64(self.kernel.approximation_tolerance());
        let mut extra: Vec<(String, Value)> = Vec::new();
        // Inputs are resolved first (cheap), the solid is built on a cache miss only.
        enum Plan {
            Shell(Vec<TopoId>, f64),
            Hole,
            Repeat(Vec<(u32, Transform3)>, Vec<ObjectId>),
        }
        let plan = match o.kind.as_str() {
            SHELL_KIND => {
                let t = len_prop(ctx, o, "thickness", "2 mm")?
                    .ok_or("missing `thickness` (e.g. `2 mm`)")?;
                let sels = selections_at(o, "faces")?;
                let ids: Vec<TopoId> = resolve_faces(&base, &sels)
                    .map_err(|e| e.fault(&o.name, None))?
                    .into_iter()
                    .flatten()
                    .collect();
                h.str("shell").f64(t);
                for id in &ids {
                    h.str(&id.to_string());
                }
                extra.push((
                    "open_faces".into(),
                    Value::List(ids.iter().map(|f| Value::Text(f.to_string())).collect()),
                ));
                Plan::Shell(ids, t)
            }
            HOLE_KIND => Plan::Hole,
            _ => {
                let inst = instances(self, ctx, o, &base, target.id, depth)?;
                let seeds = seeds_of(o)?;
                h.str("repeat").u64(inst.len() as u64);
                for (k, t) in &inst {
                    h.u64(u64::from(*k));
                    hash_transform(&mut h, t);
                }
                for s in &seeds {
                    let key = match ctx.output(*s, "shape_key") {
                        Some(Value::Text(k)) => k.clone(),
                        _ => {
                            let name = ctx
                                .doc()
                                .get(*s)
                                .map(|x| x.name.clone())
                                .unwrap_or_default();
                            return Err(
                                format!("seed feature `{name}` has no shape (in error?)").into()
                            );
                        }
                    };
                    h.str(&key);
                }
                extra.push(("instances".into(), Value::Int(inst.len() as i64 + 1)));
                Plan::Repeat(inst, seeds)
            }
        };
        // Holes: the tool is part of the key (positions, sizes…).
        let mut hole: Option<(MeshSolid, HoleSpec, Frame, Vec<Point2>)> = None;
        if let Plan::Hole = plan {
            let (tool, mut spec, frame, positions) = self.hole_tool(ctx, o, depth)?;
            h.str("hole");
            frame.hash(&mut h);
            for (p, tag) in &spec.section {
                h.f64(p.x).f64(p.y).u64(u64::from(*tag));
            }
            for p in &positions {
                h.f64(p.x).f64(p.y);
            }
            let modeled = spec.tap.is_some();
            if let Some(tp) = &spec.tap {
                // Taraudage modélisé : le filet fait partie de la forme.
                h.str("tap")
                    .str(&tp.spec.row_name())
                    .str(&format!("{:?}", tp.spec.custom))
                    .str(&tp.class)
                    .u64(u64::from(tp.hand == Hand::Left))
                    .u64(u64::from(tp.starts))
                    .str(&format!("{:?}", tp.mode))
                    .f64(tp.clearance)
                    .f64(
                        spec.thread
                            .as_ref()
                            .and_then(|t| t.length_mm)
                            .unwrap_or(-1.0),
                    );
            }
            if let Some(t) = spec.thread.as_mut() {
                t.faces = if modeled {
                    use kernel_api::ThreadPart as P;
                    [P::FlankPlus, P::FlankMinus, P::Crest, P::Root]
                        .iter()
                        .map(|p| format!("{}/{}", o.name, p.as_str()))
                        .collect()
                } else {
                    (1..=positions.len())
                        .map(|k| format!("{}/rev[{k}:4]", o.name))
                        .collect()
                };
            }
            extra.push(("holes".into(), Value::Int(positions.len() as i64)));
            // Trou borgne plus profond que la matière sous lui : il débouche (revue doc 19,
            // lot H2, R-1559). Le dialogue le dit au lieu d'annoncer une profondeur.
            let blind = matches!(
                text_prop(o, "extent")?.as_deref(),
                None | Some("") | Some("blind")
            );
            if blind
                && let Some(drill) = spec
                    .section
                    .iter()
                    .find(|(_, tag)| *tag == 4)
                    .map(|(p, _)| -p.y)
            {
                let down = Vec3::new(-frame.normal.x, -frame.normal.y, -frame.normal.z);
                let through = positions
                    .iter()
                    .map(|p| frame.origin + frame.x * p.x + frame.y * p.y)
                    .filter(|c| {
                        exit_distance(base.solid.mesh(), *c, down)
                            .is_some_and(|t| drill >= t - 1e-6)
                    })
                    .count();
                extra.push(("breaks_through".into(), Value::Int(through as i64)));
            }
            // Repère du trou : origine au centre du premier trou sur la face, axes x / y
            // de la face, normale sortante (le perçage descend selon −normale) ; un axe
            // par trou, orienté vers la matière.
            let centres: Vec<Point3> = positions
                .iter()
                .map(|p| frame.origin + frame.x * p.x + frame.y * p.y)
                .collect();
            if let Some(first) = centres.first() {
                let hole_frame = Frame {
                    origin: *first,
                    ..frame
                };
                extra.push(("frame".into(), Value::Json(hole_frame.to_json())));
            }
            extra.push((
                "hole_axes".into(),
                Value::Json(serde_json::Value::Array(
                    centres
                        .iter()
                        .map(|c| {
                            crate::placement::WorldAxis {
                                origin: *c,
                                direction: Vec3::new(
                                    0.0 - frame.normal.x,
                                    0.0 - frame.normal.y,
                                    0.0 - frame.normal.z,
                                ),
                            }
                            .to_json()
                        })
                        .collect(),
                )),
            ));
            extra.push((
                "hole_diameter".into(),
                Value::Quantity(gustave_units::Quantity::from_base(
                    spec.diameter,
                    Dimension::LENGTH,
                )),
            ));
            // Lot L2 (ADR-0033) : ce qu'un assemblage doit savoir pour visser dans ces
            // trous — appui de la tête (profondeur de l'entrée), profondeur, débouchant ou
            // non, taille de vis, épaisseur de matière traversée sous chaque trou.
            let down = Vec3::new(-frame.normal.x, -frame.normal.y, -frame.normal.z);
            let exits: Vec<serde_json::Value> = centres
                .iter()
                .map(|c| {
                    exit_distance(base.solid.mesh(), *c, down)
                        .map_or(serde_json::Value::Null, serde_json::Value::from)
                })
                .collect();
            let info = &spec.info;
            extra.push((
                "hole_info".into(),
                Value::Json(serde_json::json!({
                    "entry": info.entry.as_str(),
                    "nature": info.nature.as_str(),
                    "size": info.size,
                    "diameter": spec.diameter,
                    "entry_depth": spec.entry_depth,
                    "entry_diameter": info.entry_diameter,
                    "depth": info.depth,
                    "open": info.open,
                    "exits": exits,
                })),
            ));
            let threads: Vec<&Thread> = spec.thread.iter().collect();
            extra.push((
                "threads".into(),
                Value::Json(serde_json::to_value(&threads).unwrap_or_default()),
            ));
            hole = Some((tool, spec, frame, positions));
        }
        let key = h.finish();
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
        let fail = |e: String| format!("{what} of body `{}` failed: {e}", target.body);
        let solid = match plan {
            Plan::Shell(ids, t) => {
                // Revue doc 19, lot J2 (PIE4-2) : une coque plus épaisse que la pièce peut
                // « réussir » sans rien enlever (l'intérieur décalé passe entièrement
                // au-delà de la face ouverte) ; elle ne doit jamais être annoncée comme
                // appliquée. Un échec qui disparaît avec une paroi plus fine est expliqué
                // par l'épaisseur, avec le maximum estimé.
                let before = base.solid.mesh().volume();
                match self.kernel.shell(&base.solid, &ids, t, &o.name) {
                    Ok(r) if !crate::feature::same_volume(before, r.shape.mesh().volume()) => {
                        r.shape
                    }
                    res => {
                        let max = self.max_shell_thickness(&base.solid, &ids, t, &o.name);
                        return Err(match (res, max) {
                            (_, Some(max)) => shell_too_thick(&o.name, &target.body, t, max),
                            (Err(e), None) => {
                                crate::feature::feature_kernel_fault(e, what, &target.body)
                            }
                            (Ok(_), None) => Fault::new(
                                crate::codes::SHELL_TOO_THICK,
                                format!(
                                    "the shell of body `{}` removes no material: the wall \
                                     thickness {t} mm is too large for this part",
                                    target.body
                                ),
                            )
                            .with("feature", o.name.as_str())
                            .with("body", target.body.as_str())
                            .with("thickness_mm", t),
                        });
                    }
                }
            }
            Plan::Hole => {
                let (tool, spec, frame, positions) = hole.ok_or("hole tool missing")?;
                let r = self
                    .kernel
                    .boolean(&base.solid, &tool, BooleanKind::Difference, &o.name)
                    .map_err(|e| match e {
                        KernelError::EmptyResult => {
                            Fault::from(fail("the holes remove the whole body".into()))
                        }
                        e => crate::feature::feature_kernel_fault(e, what, &target.body),
                    })?;
                let drilled = unwrap_names(&r.shape, &o.name)?;
                match &spec.tap {
                    None => drilled,
                    Some(tap) => {
                        let walls = tap_walls_of(&base, &spec, &frame, &positions, &o.name);
                        self.tap_walls(&drilled, tap, &walls, &o.name)?
                    }
                }
            }
            Plan::Repeat(inst, seeds) => {
                if seeds.is_empty() {
                    let mut meshes = vec![base.solid.mesh().clone()];
                    for (k, t) in &inst {
                        meshes.push(instance_mesh(base.solid.mesh(), t, &o.name, *k));
                    }
                    combine(self, meshes, &o.name).map_err(fail)?
                } else {
                    let mut cur = base.solid.clone();
                    for s in seeds {
                        let so = ctx.doc().get(s).ok_or("a seed feature no longer exists")?;
                        let (tool, op) = self
                            .feature_tool(ctx, so, depth + 1)
                            .map_err(|e| format!("seed `{}`: {e}", so.name))?;
                        let kind = op.boolean().ok_or_else(|| {
                            format!(
                                "seed `{}` starts a new body: pattern that body instead",
                                so.name
                            )
                        })?;
                        let copies: Vec<Mesh> = inst
                            .iter()
                            .map(|(k, t)| instance_mesh(tool.mesh(), t, &o.name, *k))
                            .collect();
                        let tools = combine(self, copies, &o.name).map_err(fail)?;
                        let r = self
                            .kernel
                            .boolean(&cur, &tools, kind, &o.name)
                            .map_err(|e| {
                                crate::feature::boolean_fault(
                                    e,
                                    op,
                                    &target.body,
                                    Some((&cur, &tools)),
                                )
                                .map_message(fail)
                            })?;
                        cur = unwrap_names(&r.shape, &o.name)?;
                    }
                    cur
                }
            }
        };
        let history = history_of(&base, &solid);
        let built = Arc::new(BuiltShape::new(&self.kernel, solid, history)?);
        if o.kind == HOLE_KIND
            && crate::feature::same_volume(base.unit_mass.volume, built.unit_mass.volume)
        {
            // Perçage hors de la face, ou dans une poche vide : rien n'est retiré (R-008).
            return Err(Fault::new(
                crate::codes::NO_EFFECT,
                format!(
                    "the hole has no effect: it removes no material from body `{}` (check \
                     its positions: they must lie on the face)",
                    target.body
                ),
            )
            .with("feature", o.name.as_str())
            .with("body", target.body.as_str()));
        }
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
}

/// Walls of the holes of a modelled tapped hole feature (lot J3 of doc 19): from the
/// face into the matter, over the drill depth of a blind hole or the thickness of the
/// body under a hole that breaks through; threaded over the thread length (the whole
/// wall by default for a through hole).
fn tap_walls_of(
    base: &BuiltShape,
    spec: &HoleSpec,
    frame: &Frame,
    positions: &[Point2],
    feature: &str,
) -> Vec<crate::thread_feature::TapWall> {
    let down = Vec3::new(-frame.normal.x, -frame.normal.y, -frame.normal.z);
    let drill = spec
        .section
        .iter()
        .find(|(_, tag)| *tag == 4)
        .map_or(0.0, |(p, _)| -p.y);
    let length = spec.thread.as_ref().and_then(|t| t.length_mm);
    positions
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let start = frame.origin + frame.x * p.x + frame.y * p.y;
            // Paroi : profondeur du perçage, bornée par l'épaisseur de matière sous le
            // trou quand il débouche.
            let thick = exit_distance(base.solid.mesh(), start, down);
            let opens = thick.is_some_and(|t| drill >= t - 1e-6);
            let wall = match thick {
                Some(t) if opens => t,
                _ => drill,
            };
            // Sous un lamage, une fraisure ou un chanfrein (lot K3), la paroi taraudée
            // commence au bas de l'entrée.
            let e = spec.entry_depth.min(wall);
            let wall = wall - e;
            crate::thread_feature::TapWall {
                start: start + down * e,
                dir: down,
                radius: 0.5 * spec.diameter,
                wall,
                length: length.unwrap_or(wall).min(wall),
                through: opens,
                face: TopoId::new(
                    feature,
                    FaceRole::Revolved {
                        loop_index: k as u32 + 1,
                        segment_index: 4,
                    },
                ),
            }
        })
        .collect()
}

/// The error of a shell whose wall is thicker than the part allows (PIE4-2).
fn shell_too_thick(feature: &str, body: &str, thickness: f64, max: f64) -> Fault {
    Fault::new(
        crate::codes::SHELL_TOO_THICK,
        format!(
            "the shell thickness {thickness} mm is too large for body `{body}`: at most \
             about {max} mm"
        ),
    )
    .with("feature", feature)
    .with("body", body)
    .with("thickness_mm", thickness)
    .with("max_mm", max)
}

impl Engine {
    /// Largest wall thickness (rounded down to 0.1 mm, or 0.01 mm under 1 mm) for which
    /// the shell of `solid` succeeds and removes material, when a much thinner wall does;
    /// `None` when even a thin wall fails (the cause is not the thickness) or the body is
    /// too heavy to search.
    ///
    /// Conception (français) : recherche par dichotomie sur le noyau lui-même, ce qui
    /// tient compte de toutes ses règles (parois qui se croisent, intérieur qui sort de la
    /// pièce) sans en dupliquer aucune. Elle ne tourne qu'en cas d'échec et reste bornée
    /// (14 essais, corps de moins de 20 000 triangles) ; déterministe.
    fn max_shell_thickness(
        &self,
        solid: &MeshSolid,
        open: &[TopoId],
        thickness: f64,
        feature: &str,
    ) -> Option<f64> {
        const MAX_TRIANGLES: usize = 20_000;
        if solid.mesh().triangles.len() > MAX_TRIANGLES || thickness.is_nan() || thickness <= 0.0 {
            return None;
        }
        let before = solid.mesh().volume();
        let works = |t: f64| {
            self.kernel
                .shell(solid, open, t, feature)
                .is_ok_and(|r| !crate::feature::same_volume(before, r.shape.mesh().volume()))
        };
        let mut lo = (thickness * 1e-3).max(1e-3);
        if lo >= thickness || !works(lo) {
            return None;
        }
        let mut hi = thickness;
        for _ in 0..14 {
            let mid = 0.5 * (lo + hi);
            if works(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        // Arrondi par défaut au dixième (au centième sous 1 mm) : `n / 10` plutôt que
        // `n * 0.1`, pour garder la valeur décimale la plus proche (11.9, pas 11.900…02).
        let per_mm = if lo < 1.0 { 100.0 } else { 10.0 };
        let max = (lo * per_mm).floor() / per_mm;
        Some(if max > 0.0 { max } else { lo })
    }
}

/// Evaluator of shell, hole, pattern and mirror features.
#[derive(Debug, Clone)]
pub struct BodyOpFeature {
    kind: &'static str,
    engine: Engine,
}

impl BodyOpFeature {
    /// Evaluator of `kind` using the given shape cache.
    pub fn new(kind: &'static str, cache: crate::ShapeCache) -> Self {
        Self {
            kind,
            engine: Engine::with_cache(cache),
        }
    }

    /// Evaluator of `kind` using the global shape cache.
    pub fn global(kind: &'static str) -> Self {
        Self::new(kind, crate::ShapeCache::global().clone())
    }
}

impl Feature for BodyOpFeature {
    fn kind(&self) -> &'static str {
        self.kind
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflection_is_an_involution() {
        let p = Frame::canonical(Point3::new(0.0, 0.0, 5.0), Vec3::new(0.0, 1.0, 1.0)).expect("p");
        let r = reflection(&p);
        let q = Point3::new(1.0, 2.0, 3.0);
        let back = r.apply_point(r.apply_point(q));
        assert!(back.distance(q) < 1e-12);
        assert!(r.determinant() < 0.0);
        // Points of the plane are fixed.
        assert!(r.apply_point(p.origin).distance(p.origin) < 1e-12);
    }
}
