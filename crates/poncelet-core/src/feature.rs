//! Design features: `design.extrude` and `design.revolve`.
//!
//! Each feature turns the solved geometry of a `sketch.sketch` object into kernel
//! profiles, builds a tool solid with the polyhedral kernel and, depending on its
//! `operation`, either starts a new body (`new`) or produces a new version of its
//! `target` body (`join`, `cut`, `intersect`). Solids are kept in a [`ShapeCache`];
//! outputs only carry lightweight data (volume, mass, bounding box, face names…) and
//! the `shape_key` used to fetch the solid.
//!
//! Common properties:
//! - `profile` (`ref`): the sketch;
//! - `plane` (`text`, `XY` default, `XZ`, `YZ`) and `plane_offset` (length expression);
//! - `operation` (`text`: `new` when absent, `auto`, `join`, `cut`, `intersect`) and
//!   `target` (`ref` to the previous feature of the body, required unless `new`);
//!   `auto` (lot K1, ADR-0026) is resolved when the feature is created or edited (see
//!   [`crate::auto_op`]): with a `target` it joins it — and the other bodies listed in
//!   `merge` (`refs` to their tips) — otherwise it starts a new body;
//! - `material` (`text`, see [`crate::MATERIALS`]) or `density` (density expression,
//!   e.g. `7.9 g/cm^3`); inherited from the target when absent, steel by default.
//!
//! `design.extrude`: `distance` (length expression), `symmetric` (`bool`), `direction`
//! (`normal` default or `reverse`).
//! `design.revolve`: `axis` (`X`, `Y` or a sketch line entity id such as `E5` or `5`),
//! `angle` (angle expression, default `360 deg`).

use crate::cache::{BuiltShape, ShapeCache, StableHasher, key_from_text, key_to_text};
use crate::codes;
use crate::material::{DEFAULT_MATERIAL, material, unknown_material};
use crate::placement::{Frame, WorldAxis};
use crate::profile::{SketchCurves, diagnose_curves, sketch_curves, snapped_line};
use gustave_document::{EvalContext, Fault, Feature, Object, ObjectId, Outputs, Value};
use gustave_math::{Point2, Point3, Vec3};
use gustave_sketch::{EntityId, EntityKind, LineId, Sketch};
use gustave_units::{Dimension, Quantity};
use kernel_api::{
    Axis, BooleanKind, ExtrudeParams, Kernel, KernelError, Profile, RevolveParams, point_in_polygon,
};
use kernel_mesh::{MeshKernel, MeshSolid};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Instant;

/// Kind of extrusion features.
pub const EXTRUDE_KIND: &str = "design.extrude";
/// Kind of revolution features.
pub const REVOLVE_KIND: &str = "design.revolve";
/// Kind of sketch objects (from `gustave-features`).
pub const SKETCH_KIND: &str = "sketch.sketch";

/// Maximum length of a chain of body versions rebuilt recursively on a cache miss.
const MAX_CHAIN: usize = 256;

/// Returns `true` for object kinds that produce a solid.
pub fn is_design_kind(kind: &str) -> bool {
    kind == EXTRUDE_KIND
        || kind == REVOLVE_KIND
        || kind == crate::import::IMPORT_KIND
        || kind == crate::element::ELEMENT_KIND
        || crate::jewelry::is_jewelry_kind(kind)
        || crate::sweep::is_sweep_kind(kind)
        || always_modifies(kind)
}

/// Returns `true` for features that always produce the next version of their target
/// body (fillet, chamfer, shell, hole, pattern, mirror): they have no `operation`.
pub fn always_modifies(kind: &str) -> bool {
    crate::dressup::is_dressup_kind(kind) || crate::bodyops::is_body_op_kind(kind)
}

/// The previous version of the body that a design feature modifies (`target` of a
/// join/cut/intersect, always for a fillet, chamfer, shell, hole, pattern or mirror).
pub fn chain_target(o: &Object) -> Option<ObjectId> {
    let modifies = always_modifies(&o.kind) || operation_of(o).is_ok_and(|op| op != Operation::New);
    match o.props.get("target") {
        Some(Value::Ref(id)) if modifies => Some(*id),
        _ => None,
    }
}

/// Tips of the other bodies a join merges into its target (`merge`, lot K1): empty
/// unless the feature joins a target.
///
/// Conception (français) : une fonction « Automatique » qui touche plusieurs corps les
/// fusionne tous ; le plus ancien est sa `target` (il garde son nom), les autres sont
/// listés dans `merge` et cessent d'être des corps séparés (leurs pointes ne sont plus
/// des pointes).
pub fn merged_of(o: &Object) -> Vec<ObjectId> {
    if chain_target(o).is_none() || operation_of(o) != Ok(Operation::Join) {
        return Vec::new();
    }
    match o.props.get(MERGE_KEY) {
        Some(Value::Refs(ids)) => ids.clone(),
        Some(Value::Ref(id)) => vec![*id],
        _ => Vec::new(),
    }
}

/// Property listing the other bodies merged by a join (see [`merged_of`]).
pub const MERGE_KEY: &str = "merge";

/// What a feature does with its tool solid.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    /// Start a new body.
    #[default]
    New,
    /// Join every body the new volume touches or overlaps, or start a new body when it
    /// touches none (lot K1, ADR-0026). Resolved when the feature is created or edited:
    /// the stored `target` (and `merge`) say what it does; [`operation_of`] reports the
    /// resolved operation (`join` or `new`).
    Auto,
    /// Add material to the target body (union).
    Join,
    /// Remove material from the target body (difference).
    Cut,
    /// Keep only the common part with the target body.
    Intersect,
}

impl Operation {
    /// Boolean applied to the target, if any.
    pub fn boolean(self) -> Option<BooleanKind> {
        match self {
            Operation::New => None,
            Operation::Join | Operation::Auto => Some(BooleanKind::Union),
            Operation::Cut => Some(BooleanKind::Difference),
            Operation::Intersect => Some(BooleanKind::Intersection),
        }
    }

    /// Text form stored in documents.
    pub fn as_str(self) -> &'static str {
        match self {
            Operation::New => "new",
            Operation::Auto => "auto",
            Operation::Join => "join",
            Operation::Cut => "cut",
            Operation::Intersect => "intersect",
        }
    }
}

impl FromStr for Operation {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "new" | "" => Ok(Operation::New),
            "auto" | "automatic" => Ok(Operation::Auto),
            "join" | "union" | "add" => Ok(Operation::Join),
            "cut" | "difference" | "subtract" => Ok(Operation::Cut),
            "intersect" | "intersection" => Ok(Operation::Intersect),
            other => Err(format!(
                "unknown operation `{other}` (expected auto, new, join, cut or intersect)"
            )),
        }
    }
}

impl fmt::Display for Operation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Text of a value for a result: a text as is (no quotes — revue R-805: edge names
/// returned by `design.fillet` must be usable as selections), anything else displayed.
pub(crate) fn plain_text(v: &Value) -> String {
    match v {
        Value::Text(t) => t.clone(),
        other => other.to_string(),
    }
}

/// Reads an optional text property.
pub(crate) fn text_prop(o: &Object, key: &str) -> Result<Option<String>, String> {
    match o.props.get(key) {
        None => Ok(None),
        Some(Value::Text(t)) => Ok(Some(t.clone())),
        Some(other) => Err(format!("`{key}` must be text, got {}", other.type_name())),
    }
}

pub(crate) fn bool_prop(o: &Object, key: &str) -> Result<bool, String> {
    match o.props.get(key) {
        None => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(other) => Err(format!(
            "`{key}` must be true or false, got {}",
            other.type_name()
        )),
    }
}

/// Reads the `operation` property, resolved: `auto` (lot K1) is `join` when the
/// feature has a `target`, `new` otherwise. See [`requested_operation`].
pub fn operation_of(o: &Object) -> Result<Operation, String> {
    match requested_operation(o)? {
        Operation::Auto if matches!(o.props.get("target"), Some(Value::Ref(_))) => {
            Ok(Operation::Join)
        }
        Operation::Auto => Ok(Operation::New),
        op => Ok(op),
    }
}

/// Reads the `operation` property as stored (`auto` kept; `new` when absent).
pub fn requested_operation(o: &Object) -> Result<Operation, String> {
    text_prop(o, "operation")?.map_or(Ok(Operation::New), |t| t.parse::<Operation>())
}

fn describe_dimension(d: Dimension) -> String {
    if d == Dimension::ANGLE {
        "an angle".into()
    } else if d == Dimension::LENGTH {
        "a length".into()
    } else if d.is_none() {
        "a plain number".into()
    } else if d == Dimension::MASS {
        "a mass".into()
    } else {
        format!("a quantity of dimension {d}")
    }
}

fn source_text(v: &Value) -> String {
    match v {
        Value::Expr(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Evaluates a quantity property and checks its dimension. Plain numbers are accepted
/// in base units when `plain_ok` (mm for lengths); for an angle, a plain number is
/// always read in **degrees** (`90` = `90 deg`), the single rule shared with sketch
/// dimensions (review R-010).
pub(crate) fn quantity_prop(
    ctx: &EvalContext<'_>,
    o: &Object,
    key: &str,
    expected: Dimension,
    example: &str,
    plain_ok: bool,
) -> Result<Option<f64>, Fault> {
    let Some(raw) = o.props.get(key) else {
        return Ok(None);
    };
    // Erreur d'expression codée (`expr.*`, R-1127) : l'interface la rédige elle-même.
    let v = ctx.eval_value_fault(raw).map_err(|f| f.with("key", key))?;
    let q = v.as_quantity().ok_or_else(|| {
        Fault::from(format!(
            "`{key}` must be {} (e.g. `{example}`), got {}",
            describe_dimension(expected),
            v.type_name()
        ))
    })?;
    let d = q.dimension();
    if expected == Dimension::ANGLE && d.is_none() {
        let x = q.base_value().to_radians();
        if !x.is_finite() {
            return Err(format!("`{key}` is not a finite number").into());
        }
        return Ok(Some(x));
    }
    if d != expected && !(plain_ok && d.is_none()) {
        return Err(format!(
            "`{key}` must be {} (e.g. `{example}`), got `{}`, which is {}",
            describe_dimension(expected),
            source_text(raw),
            describe_dimension(d)
        )
        .into());
    }
    let x = q.base_value();
    if !x.is_finite() {
        return Err(format!("`{key}` is not a finite number").into());
    }
    Ok(Some(x))
}

/// Solved sketch used as profile.
pub(crate) struct SketchInput {
    pub(crate) name: String,
    pub(crate) solved: Sketch,
    pub(crate) curves: SketchCurves,
}

pub(crate) fn sketch_input(ctx: &EvalContext<'_>, o: &Object) -> Result<SketchInput, Fault> {
    let id = match o.props.get("profile") {
        Some(Value::Ref(id)) => *id,
        Some(Value::Text(t)) => {
            return Err(format!(
                "`profile` must be a reference to a sketch, not the text `{t}` (use the \
                 design.extrude / design.revolve operations, which store references)"
            )
            .into());
        }
        Some(other) => {
            return Err(format!(
                "`profile` must be a reference to a sketch, got {}",
                other.type_name()
            )
            .into());
        }
        None => return Err("missing `profile` (a reference to a sketch)".into()),
    };
    let sk = ctx
        .doc()
        .get(id)
        .ok_or("the profile sketch no longer exists")?;
    if sk.kind != SKETCH_KIND {
        return Err(format!("profile `{}` is a {}, not a sketch", sk.name, sk.kind).into());
    }
    // Contraintes redondantes mais cohérentes : la géométrie est juste, le profil sert
    // (revue R-803 ; l'esquisse garde son état « surcontrainte » pour avertir). Seul un
    // conflit arrête la fonction.
    let conflicting = matches!(ctx.output(id, "conflicting"),
        Some(Value::Json(serde_json::Value::Array(l))) if !l.is_empty());
    if let Some(Value::Text(code)) = ctx.output(id, "status_code")
        && code == "over_constrained"
        && conflicting
    {
        let status = match ctx.output(id, "status") {
            Some(Value::Text(t)) => t.as_str(),
            _ => "over-constrained",
        };
        return Err(Fault::new(
            crate::codes::PROFILE_OVER_CONSTRAINED,
            format!(
                "profile `{}` is {status}; remove the redundant constraints",
                sk.name
            ),
        )
        .with("profile", sk.name.as_str()));
    }
    let json = match ctx.output(id, "solved") {
        Some(Value::Json(j)) => j,
        _ => {
            return Err(format!(
                "profile sketch `{}` has no solution (is it suppressed?)",
                sk.name
            )
            .into());
        }
    };
    let solved: Sketch = serde_json::from_value(json.clone())
        .map_err(|e| format!("profile sketch `{}` is unreadable: {e}", sk.name))?;
    let curves =
        sketch_curves(&solved).map_err(|e| format!("profile sketch `{}`: {e}", sk.name))?;
    Ok(SketchInput {
        name: sk.name.clone(),
        solved,
        curves,
    })
}

/// The previous version of the body a feature modifies.
pub(crate) struct TargetInput {
    pub(crate) id: ObjectId,
    pub(crate) name: String,
    pub(crate) key: u64,
    pub(crate) body: String,
    pub(crate) material: Option<String>,
    pub(crate) density: Option<f64>,
}

pub(crate) fn target_input(
    ctx: &EvalContext<'_>,
    o: &Object,
    op: Operation,
) -> Result<Option<TargetInput>, Fault> {
    if op == Operation::New {
        return Ok(None);
    }
    let id = match o.props.get("target") {
        Some(Value::Ref(id)) => *id,
        Some(other) => {
            return Err(format!(
                "`target` must be a reference to a body feature, got {}",
                other.type_name()
            )
            .into());
        }
        None => {
            return Err(format!(
                "operation `{op}` needs a `target` body (set it with design.set_operation)"
            )
            .into());
        }
    };
    body_input(ctx, id).map(Some)
}

/// The bodies a join merges besides its target (`merge`, lot K1), each at its
/// effective version (see [`effective_body_feature`]).
pub(crate) fn merge_inputs(ctx: &EvalContext<'_>, o: &Object) -> Result<Vec<TargetInput>, Fault> {
    merged_of(o)
        .into_iter()
        .map(|id| body_input(ctx, id))
        .collect()
}

/// The body version a reference to the body feature `id` designates.
fn body_input(ctx: &EvalContext<'_>, id: ObjectId) -> Result<TargetInput, Fault> {
    let (id, t) = effective_body_feature(ctx.doc(), id)?;
    let key = match ctx.output(id, "shape_key") {
        Some(Value::Text(k)) => key_from_text(k),
        _ => None,
    }
    .ok_or_else(|| format!("target `{}` has no shape (suppressed?)", t.name))?;
    let text = |k: &str| match ctx.output(id, k) {
        Some(Value::Text(s)) => Some(s.clone()),
        _ => None,
    };
    Ok(TargetInput {
        id,
        name: t.name.clone(),
        key,
        body: text("body").unwrap_or_else(|| t.name.clone()),
        material: text("material"),
        density: ctx
            .output(id, "density")
            .and_then(Value::as_quantity)
            .map(|q| q.base_value()),
    })
}

/// The body feature a reference to `id` designates: `id` itself, or — when it is
/// disabled (`suppressed`), in error or blocked — the previous version of its body,
/// walking back through every such feature of the chain.
///
/// Conception (français) : une fonction désactivée est **transparente** dans la chaîne
/// de son corps : la suivante se construit sur la version d'avant (« passage » de la
/// forme). C'est ce qui permet à la suppression avec reconstruction (ADR-0019) de
/// mettre une fonction « à réparer » sans bloquer le reste de l'arbre. Une fonction en
/// erreur (ou bloquée) l'est aussi (revue R-801) : la suite est « calculée sans elle »
/// (sortie `bypassed`) au lieu d'être bloquée en cascade. Une fonction désactivée ou en
/// erreur qui commence son corps n'a pas de version précédente : erreur claire.
pub(crate) fn effective_body_feature(
    doc: &gustave_document::Document,
    id: ObjectId,
) -> Result<(ObjectId, &Object), Fault> {
    let mut id = id;
    let mut t = doc
        .get(id)
        .ok_or("the target body feature no longer exists")?;
    let mut hops = 0;
    loop {
        if !is_design_kind(&t.kind) {
            return Err(format!("target `{}` is a {}, not a body feature", t.name, t.kind).into());
        }
        let failed = !t.suppressed && doc.is_failed(id);
        if !t.suppressed && !failed {
            return Ok((id, t));
        }
        let prev = chain_target(t).ok_or_else(|| {
            if failed {
                Fault::new(
                    gustave_document::codes::OBJECT_BLOCKED_INPUT,
                    format!("input `{}` is in error", t.name),
                )
                .with("input", t.name.as_str())
            } else {
                Fault::new(
                    crate::codes::BASE_DISABLED,
                    format!(
                        "the body feature `{}` it builds on is disabled and starts its body \
                         (re-enable or repair it, or delete the features built on it)",
                        t.name
                    ),
                )
                .with("base", t.name.as_str())
            }
        })?;
        hops += 1;
        if hops > MAX_CHAIN {
            return Err("body history is too deep to rebuild".into());
        }
        id = prev;
        t = doc
            .get(id)
            .ok_or("the target body feature no longer exists")?;
    }
}

/// Names of the features in error (or blocked) that a reference to the body feature
/// `id` walks past to reach its effective version (see [`effective_body_feature`]),
/// nearest first. Suppressed features are not listed: disabling is deliberate.
pub(crate) fn bypassed_failures(doc: &gustave_document::Document, id: ObjectId) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = Some(id);
    let mut hops = 0;
    while let Some(c) = cur {
        let Some(t) = doc.get(c) else { break };
        let failed = !t.suppressed && doc.is_failed(c);
        if !t.suppressed && !failed {
            break;
        }
        if failed {
            out.push(t.name.clone());
        }
        hops += 1;
        if hops > MAX_CHAIN {
            break;
        }
        cur = chain_target(t);
    }
    out
}

/// R-801 : `o` may be evaluated although its input `input` failed when `input` is the
/// body version it builds on (`target` of the chain, or `support` / `target` holding a
/// face) and an earlier valid version of that body exists. Shared by every Poncelet
/// feature ([`gustave_document::Feature::passes_failed_input`]).
pub(crate) fn passes_failed_body(
    doc: &gustave_document::Document,
    o: &Object,
    input: ObjectId,
) -> bool {
    let refers = chain_target(o) == Some(input)
        || merged_of(o).contains(&input)
        || crate::placement::support_of(o) == Some(input);
    refers && effective_body_feature(doc, input).is_ok()
}

/// Revolution axis: in sketch coordinates, or a construction axis (world).
enum RevolveAxis {
    Sketch { origin: Point2, direction: Point2 },
    World(WorldAxis),
}

/// Kind-specific parameters.
enum Tool {
    Extrude {
        distance: f64,
        symmetric: bool,
        /// Draft angle (radians, 0 = none).
        draft: f64,
        /// Extent other than `blind` (hashed).
        extent: Option<&'static str>,
    },
    Revolve {
        axis: RevolveAxis,
        angle: f64,
    },
}

/// Extent of an extrusion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Extent {
    Blind,
    ThroughAll,
    UpTo,
    UpToNext,
}

fn extent_of(o: &Object) -> Result<Extent, String> {
    Ok(
        match text_prop(o, "extent")?
            .map(|t| t.trim().to_ascii_lowercase().replace([' ', '-'], "_"))
            .as_deref()
        {
            None | Some("") | Some("blind") => Extent::Blind,
            Some("through_all") | Some("through") => Extent::ThroughAll,
            Some("up_to") | Some("up_to_face") | Some("up_to_plane") => Extent::UpTo,
            Some("up_to_next") | Some("next") => Extent::UpToNext,
            Some(other) => {
                return Err(format!(
                    "unknown extent `{other}` (expected blind, through_all, up_to or up_to_next)"
                ));
            }
        },
    )
}

/// First intersection (`t > eps`) of the ray `p + t d` with a mesh, Möller–Trumbore.
fn first_hit(mesh: &kernel_api::Mesh, p: Point3, d: Vec3) -> Option<f64> {
    let mut best: Option<f64> = None;
    for i in 0..mesh.triangles.len() {
        let [a, b, c] = mesh.triangle(i);
        let e1 = b - a;
        let e2 = c - a;
        let h = d.cross(e2);
        let det = e1.dot(h);
        if det.abs() < 1e-14 {
            continue;
        }
        let f = 1.0 / det;
        let sv = p - a;
        let u = f * sv.dot(h);
        if !(-1e-12..=1.0 + 1e-12).contains(&u) {
            continue;
        }
        let q = sv.cross(e1);
        let v = f * d.dot(q);
        if v < -1e-12 || u + v > 1.0 + 1e-12 {
            continue;
        }
        let t = f * e2.dot(q);
        if t > 1e-6 && best.is_none_or(|b| t < b) {
            best = Some(t);
        }
    }
    best
}

/// Number of intersections (`t > eps`) of the ray `p + t d` with a mesh.
fn ray_hits(mesh: &kernel_api::Mesh, p: Point3, d: Vec3) -> usize {
    let mut n = 0;
    for i in 0..mesh.triangles.len() {
        let [a, b, c] = mesh.triangle(i);
        let e1 = b - a;
        let e2 = c - a;
        let h = d.cross(e2);
        let det = e1.dot(h);
        if det.abs() < 1e-14 {
            continue;
        }
        let f = 1.0 / det;
        let sv = p - a;
        let u = f * sv.dot(h);
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = sv.cross(e1);
        let v = f * d.dot(q);
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        if f * e2.dot(q) > 1e-9 {
            n += 1;
        }
    }
    n
}

/// `true` when a point is inside a closed mesh (ray parity along a skewed direction,
/// unlikely to graze an edge of a CAD-like mesh).
fn point_inside(mesh: &kernel_api::Mesh, p: Point3) -> bool {
    let d = Vec3::new(0.512_345_678_9, 0.312_457_913_7, 0.761_928_374_6);
    let d = d.normalized().unwrap_or(Vec3::Z);
    ray_hits(mesh, p, d) % 2 == 1
}

/// A point strictly inside the region of a profile (sketch coordinates): the centroid
/// of a triangle-like corner of the outer loop that lies outside every hole.
fn interior_point(p: &Profile, tol: f64) -> Option<Point2> {
    let polys = p.polygons(tol);
    let (outer, holes) = polys.split_first()?;
    let pts = &outer.points;
    let n = pts.len();
    let inside = |q: Point2| {
        point_in_polygon(q, &outer.points) && !holes.iter().any(|h| point_in_polygon(q, &h.points))
    };
    let area: f64 = outer.signed_area();
    if area.abs() > 0.0 {
        // Centroïde de l'aire d'abord (cas le plus courant : rectangle, disque).
        let (mut cx, mut cy) = (0.0, 0.0);
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let cr = a.x * b.y - b.x * a.y;
            cx += (a.x + b.x) * cr;
            cy += (a.y + b.y) * cr;
        }
        let c = Point2::new(cx / (6.0 * area), cy / (6.0 * area));
        if inside(c) {
            return Some(c);
        }
    }
    (0..n)
        .map(|i| {
            let (a, b, c) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            Point2::new((a.x + b.x + c.x) / 3.0, (a.y + b.y + c.y) / 3.0)
        })
        .find(|q| inside(*q))
}

/// `true` when the material of `mesh` lies behind the sketch plane (against its normal)
/// under the profile and not in front of it: the natural direction of a cut.
///
/// Conception (français) : d'abord la matière collée au plan (esquisse sur une face,
/// R-008) ; sinon, plan hors de la matière (plan de construction au-dessus de la pièce,
/// revue doc 19, lot H3, R-1602), le côté que rencontre la matière sous le profil — le
/// plus proche si les deux la rencontrent ; enfin, profil en face d'aucune matière, le
/// côté où se trouve le corps. Ordre des profils et rayons fixes : choix déterministe.
fn material_is_behind(mesh: &kernel_api::Mesh, frame: &Frame, sketch: &SketchInput) -> bool {
    let d = diagnose_curves(&sketch.curves, frame.transform());
    let eps = 1e-3;
    let mut points = Vec::new();
    for p in &d.profiles {
        let Some(q) = interior_point(p, 1e-3) else {
            continue;
        };
        let w = p.to_world(q);
        let front = point_inside(mesh, w + frame.normal * eps);
        let back = point_inside(mesh, w - frame.normal * eps);
        if front != back {
            return back;
        }
        if front {
            // Plan dans la matière des deux côtés : sens normal, comme avant.
            return false;
        }
        points.push(w);
    }
    for w in points {
        match (
            first_hit(mesh, w, frame.normal),
            first_hit(mesh, w, frame.normal * -1.0),
        ) {
            (None, Some(_)) => return true,
            (Some(f), Some(b)) => return b < f,
            (Some(_), None) => return false,
            (None, None) => {}
        }
    }
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for v in &mesh.positions {
        let s = (*v - frame.origin).dot(frame.normal);
        lo = lo.min(s);
        hi = hi.max(s);
    }
    hi <= 1e-9 && lo < -1e-9
}

/// [`codes::EXTENT_MISSES_BODY`]: in that direction, the extrusion up to the body
/// (`through_all`, `up_to_next`) meets none of it (revue doc 19, lot H3, R-1602).
fn misses_body(extent: &str, body: &str, reverse: bool) -> Fault {
    let what = if extent == "through_all" {
        "through all"
    } else {
        "up to next"
    };
    let other = if reverse { "normal" } else { "reverse" };
    Fault::new(
        codes::EXTENT_MISSES_BODY,
        format!(
            "{what}: the profile meets no material of body `{body}` in that direction (use \
             direction `{other}`)"
        ),
    )
    .with("extent", extent)
    .with("body", body)
    .with("direction", if reverse { "reverse" } else { "normal" })
}

/// Signed distance along the sketch normal from the sketch plane to a plane parallel
/// to it.
fn distance_to_plane(frame: &Frame, plane: &Frame, what: &str) -> Result<f64, String> {
    if plane.normal.cross(frame.normal).length() > 1e-9 {
        return Err(format!(
            "{what} is not parallel to the sketch plane (only parallel planes and faces \
             are supported as extrusion limits)"
        ));
    }
    let s = (plane.origin - frame.origin).dot(plane.normal) / frame.normal.dot(plane.normal);
    if s.abs() < 1e-9 {
        return Err(format!(
            "{what} is the sketch plane itself: nothing to extrude"
        ));
    }
    Ok(s)
}

#[allow(clippy::too_many_arguments)]
fn extrude_tool(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
    frame: &Frame,
    sketch: &SketchInput,
    target: Option<&TargetInput>,
    depth: usize,
) -> Result<Tool, Fault> {
    let extent = extent_of(o)?;
    let symmetric = bool_prop(o, "symmetric")?;
    let reverse = match text_prop(o, "direction")?.as_deref().map(str::trim) {
        // Sens par défaut d'un enlèvement : vers la matière (R-008). Une esquisse posée
        // sur une face a pour normale la normale sortante : sans cela, l'enlèvement
        // partirait dans le vide.
        None | Some("") => match target {
            Some(t) if !symmetric && operation_of(o)? == Operation::Cut => {
                let shape = engine.target_shape(ctx, t, depth)?;
                material_is_behind(shape.solid.mesh(), frame, sketch)
            }
            _ => false,
        },
        Some("normal") => false,
        Some("reverse") | Some("reversed") => true,
        Some(other) => {
            return Err(
                format!("unknown direction `{other}` (expected `normal` or `reverse`)").into(),
            );
        }
    };
    let draft = quantity_prop(ctx, o, "draft", Dimension::ANGLE, "3 deg", false)?.unwrap_or(0.0);
    if draft.abs() >= 89f64.to_radians() {
        return Err("`draft` must be between -89 deg and 89 deg".into());
    }
    let sign = if reverse { -1.0 } else { 1.0 };
    let dir = frame.normal * sign;
    let need_target = |what: &str| -> Result<&TargetInput, String> {
        target.ok_or_else(|| {
            format!("extent `{what}` needs a target body (operation join, cut or intersect)")
        })
    };
    let (distance, label) = match extent {
        Extent::Blind => {
            let distance = quantity_prop(ctx, o, "distance", Dimension::LENGTH, "10 mm", true)?
                .ok_or("missing `distance` (e.g. `10 mm` or `thickness`)")?;
            if distance.abs() < 1e-9 {
                return Err(crate::dressup::zero_value("distance"));
            }
            (distance * sign, None)
        }
        Extent::ThroughAll => {
            let t = need_target("through_all")?;
            let shape = engine.target_shape(ctx, t, depth)?;
            let bb = shape.unit_mass.bbox;
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for i in 0..8 {
                let c = Point3::new(
                    if i & 1 == 0 { bb.min.x } else { bb.max.x },
                    if i & 2 == 0 { bb.min.y } else { bb.max.y },
                    if i & 4 == 0 { bb.min.z } else { bb.max.z },
                );
                let p = (c - frame.origin).dot(dir);
                lo = lo.min(p);
                hi = hi.max(p);
            }
            let margin = 1.0;
            let d = if symmetric {
                2.0 * (hi.max(-lo) + margin)
            } else {
                if hi <= 1e-9 {
                    return Err(misses_body("through_all", &t.body, reverse));
                }
                hi + margin
            };
            (d * sign, Some("through_all"))
        }
        Extent::UpTo => {
            if symmetric {
                return Err("extent `up_to` cannot be symmetric".into());
            }
            let plane = if o.props.contains_key("up_to_face") {
                let t = need_target("up_to")?;
                crate::placement::face_frame(engine, ctx, o, "up_to_face", t.id, depth)?
            } else {
                match o.props.get("up_to") {
                    Some(v) => crate::placement::plane_value(ctx, "up_to", v)?,
                    None => {
                        return Err(
                            "extent `up_to` needs `up_to` (a plane) or `up_to_face` (a face)"
                                .into(),
                        );
                    }
                }
            };
            (
                distance_to_plane(frame, &plane, "the limit plane")?,
                Some("up_to"),
            )
        }
        Extent::UpToNext => {
            if symmetric {
                return Err("extent `up_to_next` cannot be symmetric".into());
            }
            let t = need_target("up_to_next")?;
            let shape = engine.target_shape(ctx, t, depth)?;
            let d = diagnose_curves(&sketch.curves, frame.transform());
            let mesh = shape.solid.mesh();
            let mut far: f64 = 0.0;
            for p in &d.profiles {
                for poly in p.polygons(engine.kernel.approximation_tolerance()) {
                    for q in &poly.points {
                        let w = p.to_world(*q);
                        let hit = first_hit(mesh, w, dir)
                            .ok_or_else(|| misses_body("up_to_next", &t.body, reverse))?;
                        far = far.max(hit);
                    }
                }
            }
            if far <= 0.0 {
                return Err(format!("profile `{}` has no closed loop", sketch.name).into());
            }
            (far * sign, Some("up_to_next"))
        }
    };
    Ok(Tool::Extrude {
        distance,
        symmetric,
        draft,
        extent: label,
    })
}

/// Parses an axis designation: `X`, `Y`, `E12` or `12`.
fn axis_entity(text: &str) -> Option<u32> {
    let t = text.trim();
    t.strip_prefix(['E', 'e']).unwrap_or(t).parse().ok()
}

fn revolve_tool(ctx: &EvalContext<'_>, o: &Object, sketch: &SketchInput) -> Result<Tool, Fault> {
    let angle = quantity_prop(ctx, o, "angle", Dimension::ANGLE, "360 deg", false)?
        .unwrap_or(std::f64::consts::TAU);
    if angle.abs() < 1e-9 {
        return Err(crate::dressup::zero_value("angle"));
    }
    if angle.abs() > std::f64::consts::TAU + 1e-9 {
        return Err("`angle` must not exceed a full turn (360 deg)".into());
    }
    let axis = match o.props.get("axis") {
        None => "Y".to_string(),
        Some(Value::Text(t)) => t.clone(),
        Some(Value::Int(i)) => i.to_string(),
        Some(v @ Value::Ref(_)) => {
            return Ok(Tool::Revolve {
                axis: RevolveAxis::World(crate::placement::axis_value(ctx, "axis", v)?),
                angle,
            });
        }
        Some(other) => {
            return Err(format!(
                "`axis` must be `X`, `Y` or a sketch line id, got {}",
                other.type_name()
            )
            .into());
        }
    };
    let (origin, direction) = match axis.trim().to_ascii_uppercase().as_str() {
        "X" => (Point2::new(0.0, 0.0), Point2::new(1.0, 0.0)),
        "Y" => (Point2::new(0.0, 0.0), Point2::new(0.0, 1.0)),
        _ => {
            let id = axis_entity(&axis).ok_or_else(|| {
                format!("`axis` must be `X`, `Y` or a sketch line id like `E5`, got `{axis}`")
            })?;
            let e = sketch
                .solved
                .entity(EntityId(id))
                .ok_or_else(|| format!("axis: sketch `{}` has no entity E{id}", sketch.name))?;
            if !matches!(e.kind, EntityKind::Line { .. }) {
                return Err(format!(
                    "axis: entity E{id} of sketch `{}` is a {}, not a line",
                    sketch.name,
                    e.kind_name()
                )
                .into());
            }
            let (a, b) = snapped_line(&sketch.solved, LineId(EntityId(id)))
                .map_err(|e| format!("axis: {e}"))?;
            (a, Point2::new(b.x - a.x, b.y - a.y))
        }
    };
    if (direction.x * direction.x + direction.y * direction.y).sqrt() < 1e-9 {
        return Err("the axis line has zero length".into());
    }
    Ok(Tool::Revolve {
        axis: RevolveAxis::Sketch { origin, direction },
        angle,
    })
}

/// Offset of the sketch plane.
pub(crate) fn plane_offset(ctx: &EvalContext<'_>, o: &Object) -> Result<f64, String> {
    Ok(
        quantity_prop(ctx, o, "plane_offset", Dimension::LENGTH, "5 mm", true)
            .map_err(|f| f.message)?
            .unwrap_or(0.0),
    )
}

/// Material id (or `custom`) and density (kg/mm³) of a feature.
pub(crate) fn material_of(
    ctx: &EvalContext<'_>,
    o: &Object,
    target: Option<&TargetInput>,
) -> Result<(String, f64), Fault> {
    if let Some(d) = quantity_prop(ctx, o, "density", Dimension::DENSITY, "7.85 g/cm^3", false)? {
        if d <= 0.0 {
            return Err(crate::dressup::not_positive("density"));
        }
        let name = text_prop(o, "material")?.unwrap_or_else(|| "custom".into());
        return Ok((name, d));
    }
    if let Some(m) = text_prop(o, "material")? {
        let mat = material(&m).ok_or_else(|| unknown_material(&m))?;
        return Ok((mat.id.to_string(), mat.density()));
    }
    if let Some(t) = target
        && let (Some(m), Some(d)) = (&t.material, t.density)
    {
        return Ok((m.clone(), d));
    }
    let steel = material(DEFAULT_MATERIAL).ok_or("default material missing")?;
    Ok((steel.id.to_string(), steel.density()))
}

/// Result of evaluating a design feature.
pub(crate) struct Evaluated {
    pub(crate) shape: Arc<BuiltShape>,
    pub(crate) key: u64,
    pub(crate) body: String,
    pub(crate) operation: Operation,
    pub(crate) material: (String, f64),
    pub(crate) cached: bool,
    /// Additional outputs (resolved edge references of a fillet / chamfer).
    pub(crate) extra: Vec<(String, Value)>,
}

pub(crate) fn kernel_error(e: KernelError) -> String {
    match e {
        KernelError::InvalidProfile(m) => {
            format!("invalid profile: {m} (loop and segment numbers are sketch entity ids)")
        }
        other => other.to_string(),
    }
}

/// Inputs of an extrude / revolve evaluation.
struct Prepared {
    operation: Operation,
    frame: Frame,
    sketch: SketchInput,
    tool: Tool,
    target: Option<TargetInput>,
    /// Other bodies merged by a join (`merge`, lot K1).
    merged: Vec<TargetInput>,
    material: (String, f64),
    key: u64,
    /// `contours = "closed"`: keep the closed loops of the profile and ignore its open
    /// curves (set by `design.remove` when a deletion opens one contour of several).
    closed_only: bool,
    /// Regions of the sketch to use (`regions` property, R-902); `None`: the whole
    /// sketch.
    regions: Option<Vec<String>>,
}

/// `true` when the boxes of two solids only touch: in at least one axis their overlap
/// has no thickness (bodies meeting along a face, an edge or a point).
fn boxes_only_touch(a: &MeshSolid, b: &MeshSolid) -> bool {
    let (p, q) = (a.mesh().bbox(), b.mesh().bbox());
    let size = (p.max - p.min)
        .length()
        .max((q.max - q.min).length())
        .max(1.0);
    let overlap = |lo1: f64, hi1: f64, lo2: f64, hi2: f64| hi1.min(hi2) - lo1.max(lo2);
    [
        overlap(p.min.x, p.max.x, q.min.x, q.max.x),
        overlap(p.min.y, p.max.y, q.min.y, q.max.y),
        overlap(p.min.z, p.max.z, q.min.z, q.max.z),
    ]
    .iter()
    .any(|o| o.abs() <= 1e-6 * size)
}

/// Error of a failed boolean with a target body: [`crate::codes::KERNEL_EMPTY_RESULT`]
/// when nothing is left, [`crate::codes::KERNEL_BODIES_TOUCHING`] when the kernel fails
/// on operands (`base`, `tool`) that only touch (revue R-806 ; décidé sur la géométrie,
/// jamais sur le texte du noyau), [`crate::codes::KERNEL_BOOLEAN_FAILED`] for another
/// kernel failure (params `operation`, `body`), a generic fault for other errors.
pub(crate) fn boolean_fault(
    e: KernelError,
    operation: Operation,
    body: &str,
    operands: Option<(&MeshSolid, &MeshSolid)>,
) -> Fault {
    if matches!(e, KernelError::BooleanFailed(_))
        && operands.is_some_and(|(a, b)| boxes_only_touch(a, b))
    {
        return Fault::new(
            crate::codes::KERNEL_BODIES_TOUCHING,
            format!(
                "{operation} with body `{body}` failed: the volumes only touch along an edge \
                 or at a point, which the kernel does not support yet ({e})"
            ),
        )
        .with("operation", operation.as_str())
        .with("body", body);
    }
    match e {
        KernelError::EmptyResult => Fault::new(
            crate::codes::KERNEL_EMPTY_RESULT,
            match operation {
                Operation::Cut => format!("the cut removes the whole body `{body}`"),
                _ => format!("the {operation} with body `{body}` leaves nothing"),
            },
        )
        .with("operation", operation.as_str())
        .with("body", body),
        KernelError::BooleanFailed(m) => Fault::new(
            crate::codes::KERNEL_BOOLEAN_FAILED,
            format!(
                "{operation} with body `{body}` failed: {m} (bodies touching only along an \
                 edge or at a point are not supported; adjust a dimension slightly)"
            ),
        )
        .with("operation", operation.as_str())
        .with("body", body),
        other => Fault::generic(kernel_error(other)),
    }
}

/// Error of a dress-up or body feature the kernel could not build:
/// [`crate::codes::KERNEL_FEATURE_FAILED`] (params `operation`, `body`, `reason`), with
/// the English detail of the kernel in the message.
pub(crate) fn feature_kernel_fault(e: KernelError, operation: &str, body: &str) -> Fault {
    // R-1145 : l'arête en échec d'un congé ou d'un chanfrein est remontée en paramètre
    // (`edge`), pour la désigner dans l'interface.
    let edge = match &e {
        KernelError::BlendFailed { edge, .. } => Some(edge.clone()),
        _ => None,
    };
    let reason = match &e {
        KernelError::InvalidParameter(_) | KernelError::BlendFailed { .. } => "invalid_parameter",
        KernelError::Degenerate(_) => "degenerate",
        KernelError::Unsupported { .. } => "unsupported",
        KernelError::InvalidShape(_) => "invalid_shape",
        KernelError::EmptyResult => "empty_result",
        _ => "other",
    };
    let f = Fault::new(
        crate::codes::KERNEL_FEATURE_FAILED,
        format!("{operation} of body `{body}` failed: {}", kernel_error(e)),
    )
    .with("operation", operation)
    .with("body", body)
    .with("reason", reason);
    match edge {
        Some(edge) => f.with("edge", edge),
        None => f,
    }
}

/// `true` when two volumes are equal within round-off (relative 1e-9).
pub(crate) fn same_volume(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

/// Fails when a cut left its target unchanged (R-008): the tool does not reach the body,
/// e.g. a pocket extruded away from the face it is sketched on. A feature with no effect
/// must not be reported as a success.
pub(crate) fn check_material_removed(
    before: &kernel_api::MassProperties,
    after: &kernel_api::MassProperties,
    feature: &str,
    target: &Option<TargetInput>,
) -> Result<(), Fault> {
    if !same_volume(before.volume, after.volume) {
        return Ok(());
    }
    let body = target.as_ref().map_or(feature, |t| t.body.as_str());
    Err(Fault::new(
        crate::codes::NO_EFFECT,
        format!(
            "the cut has no effect: the tool does not remove any material from body `{body}` \
             (check the direction — `reverse` — and the distance)"
        ),
    )
    .with("feature", feature)
    .with("body", body))
}

/// Builds solids for design features (shared by the extrude and revolve features).
#[derive(Debug, Clone)]
pub(crate) struct Engine {
    pub(crate) cache: ShapeCache,
    pub(crate) kernel: MeshKernel,
}

impl Engine {
    /// Engine on a shape cache with the default polyhedral kernel.
    pub(crate) fn with_cache(cache: ShapeCache) -> Self {
        Self {
            cache,
            kernel: MeshKernel::new(),
        }
    }

    fn tool_solid(
        &self,
        o: &Object,
        sketch: &SketchInput,
        profiles: &[Profile],
        tool: &Tool,
        frame: &Frame,
    ) -> Result<(MeshSolid, kernel_api::TopoHistory), Fault> {
        let mut parts = Vec::with_capacity(profiles.len());
        for p in profiles {
            let op = match tool {
                Tool::Extrude {
                    distance,
                    symmetric,
                    draft,
                    ..
                } => self.kernel.extrude(
                    p,
                    &ExtrudeParams {
                        feature: o.name.clone(),
                        distance: *distance,
                        symmetric: *symmetric,
                        direction: None,
                        draft_angle: (*draft != 0.0).then_some(*draft),
                    },
                ),
                Tool::Revolve { axis, angle } => {
                    let axis = match axis {
                        RevolveAxis::Sketch { origin, direction } => {
                            let t = frame.transform();
                            Axis::new(
                                t.apply_point(Point3::new(origin.x, origin.y, 0.0)),
                                t.apply_vec(Vec3::new(direction.x, direction.y, 0.0)),
                            )
                        }
                        RevolveAxis::World(w) => Axis::new(w.origin, w.direction),
                    };
                    // Même test que le noyau, fait ici pour avoir un code stable
                    // (ADR-0021) au lieu de lire le texte de son erreur.
                    let normal = p.normal();
                    let off_plane = axis.direction.normalized().is_some_and(|u| {
                        u.dot(normal).abs() > 1e-9
                            || (axis.origin - p.to_world(Point2::ORIGIN)).dot(normal).abs() > 1e-6
                    });
                    if off_plane {
                        return Err(Fault::new(
                            crate::codes::REVOLVE_AXIS_OFF_PLANE,
                            format!(
                                "profile `{}`: the revolution axis must lie in the sketch plane",
                                sketch.name
                            ),
                        )
                        .with("profile", sketch.name.as_str()));
                    }
                    self.kernel.revolve(
                        p,
                        &RevolveParams {
                            feature: o.name.clone(),
                            axis,
                            angle: *angle,
                        },
                    )
                }
            }
            .map_err(|e| format!("profile `{}`: {}", sketch.name, kernel_error(e)))?;
            parts.push(op);
        }
        let mut it = parts.into_iter();
        let first = it.next().ok_or("the profile is empty")?;
        let mut history = first.history;
        let rest: Vec<_> = it.collect();
        if rest.is_empty() {
            return Ok((first.shape, history));
        }
        // Disjoint regions give disjoint solids: concatenating them keeps a closed mesh
        // and keeps every face name direct (no boolean needed).
        let mut mesh = first.shape.mesh().clone();
        for r in rest {
            mesh.append(r.shape.mesh());
            history.extend(r.history);
        }
        let solid = MeshSolid::from_mesh(mesh).map_err(kernel_error)?;
        Ok((solid, history))
    }

    /// Everything that determines the solid of an extrude / revolve feature.
    fn prepare(&self, ctx: &EvalContext<'_>, o: &Object, depth: usize) -> Result<Prepared, Fault> {
        let operation = operation_of(o)?;
        let offset = plane_offset(ctx, o)?;
        let (frame, base) = match crate::sketch_place::profile_frame(ctx, o) {
            // Esquisse avec son propre support, fonction sans placement : on le reprend.
            Some(f) => (f.offset(offset), None),
            None => crate::placement::feature_frame(self, ctx, o, offset, depth)?,
        };
        let sketch = sketch_input(ctx, o)?;
        let target = target_input(ctx, o, operation)?;
        let merged = merge_inputs(ctx, o)?;
        let tool = match o.kind.as_str() {
            EXTRUDE_KIND => extrude_tool(self, ctx, o, &frame, &sketch, target.as_ref(), depth)?,
            REVOLVE_KIND => {
                let mut t = revolve_tool(ctx, o, &sketch)?;
                // Axe sur une arête droite d'un corps (revue doc 19, R-903).
                if let (Some(w), Tool::Revolve { axis, .. }) =
                    (crate::revolve_axis::edge_axis(self, ctx, o, depth)?, &mut t)
                {
                    *axis = RevolveAxis::World(w);
                }
                t
            }
            other => return Err(format!("`{other}` is not a design feature").into()),
        };
        let material = material_of(ctx, o, target.as_ref())?;
        let mut h = StableHasher::new();
        h.str(&o.kind)
            .str(&o.id.to_string())
            .str(&o.name)
            .curves(&sketch.curves);
        match base {
            // Historical key layout for the base planes.
            Some(p) => {
                h.str(&p.to_string()).f64(offset);
            }
            None => {
                h.str("frame");
                frame.hash(&mut h);
            }
        }
        h.str(operation.as_str())
            .f64(self.kernel.approximation_tolerance());
        match &tool {
            Tool::Extrude {
                distance,
                symmetric,
                draft,
                extent,
            } => {
                h.str("extrude").f64(*distance).u64(u64::from(*symmetric));
                if *draft != 0.0 {
                    h.str("draft").f64(*draft);
                }
                if let Some(e) = extent {
                    h.str(e);
                }
            }
            Tool::Revolve { axis, angle } => {
                h.str("revolve");
                match axis {
                    RevolveAxis::Sketch { origin, direction } => {
                        h.f64(origin.x)
                            .f64(origin.y)
                            .f64(direction.x)
                            .f64(direction.y)
                            .f64(*angle);
                    }
                    RevolveAxis::World(w) => {
                        h.str("world");
                        w.hash(&mut h);
                        h.f64(*angle);
                    }
                }
            }
        }
        h.u64(target.as_ref().map_or(0, |t| t.key));
        // Corps fusionnés (lot K1) : seulement si présents, clés historiques inchangées.
        crate::auto_op::hash_merged(&mut h, &merged);
        // Régions choisies (R-902) : seulement si présentes, clés historiques inchangées.
        let closed_only = crate::regions::contours_closed(o)?;
        let regions = crate::regions::regions_prop(o)?;
        if let Some(names) = &regions {
            h.str("regions");
            for n in names {
                h.str(n);
            }
        }
        Ok(Prepared {
            operation,
            frame,
            sketch,
            tool,
            target,
            merged,
            material,
            key: h.finish(),
            closed_only,
            regions,
        })
    }

    /// Tool solid of an extrude / revolve feature (before its boolean) and its
    /// operation: used by patterns and mirrors of features.
    pub(crate) fn feature_tool(
        &self,
        ctx: &EvalContext<'_>,
        o: &Object,
        depth: usize,
    ) -> Result<(MeshSolid, Operation), Fault> {
        if o.kind == crate::bodyops::HOLE_KIND {
            return Ok((self.hole_tool(ctx, o, depth)?.0, Operation::Cut));
        }
        if o.kind != EXTRUDE_KIND && o.kind != REVOLVE_KIND {
            return Err(format!(
                "`{}` is a {}: only extrusions, revolutions and holes can be repeated as \
                 features (pattern the whole body instead)",
                o.name, o.kind
            )
            .into());
        }
        let p = self.prepare(ctx, o, depth)?;
        let profiles = self.profiles(&p)?;
        Ok((
            self.tool_solid(o, &p.sketch, &profiles, &p.tool, &p.frame)?
                .0,
            p.operation,
        ))
    }

    fn profiles(&self, p: &Prepared) -> Result<Vec<Profile>, Fault> {
        if let Some(names) = &p.regions {
            return crate::regions::Arrangement::new(&p.sketch.curves).profiles(
                p.frame.transform(),
                names,
                &p.sketch.name,
            );
        }
        let d = diagnose_curves(&p.sketch.curves, p.frame.transform());
        if p.closed_only && !d.profiles.is_empty() {
            // Contours ouverts par une suppression : on garde les contours fermés.
            return Ok(d.profiles);
        }
        if !d.issues.is_empty() {
            return Err(d.region_fault(
                &p.sketch.name,
                &format!("profile `{}` is not a valid region: ", p.sketch.name),
            ));
        }
        if d.profiles.is_empty() {
            return Err(Fault::new(
                crate::codes::PROFILE_NO_LOOP,
                format!("profile `{}` has no closed loop", p.sketch.name),
            )
            .with("profile", p.sketch.name.as_str()));
        }
        Ok(d.profiles)
    }

    /// Evaluates (or fetches from the cache) the solid of a design feature.
    pub(crate) fn evaluate(
        &self,
        ctx: &EvalContext<'_>,
        o: &Object,
        depth: usize,
    ) -> Result<Evaluated, Fault> {
        if depth > MAX_CHAIN {
            return Err("body history is too deep to rebuild".into());
        }
        if o.kind == crate::import::IMPORT_KIND {
            return self.evaluate_import(ctx, o);
        }
        // Élément enregistré (lot L1, ADR-0032).
        if o.kind == crate::element::ELEMENT_KIND {
            return self.evaluate_element(ctx, o, depth);
        }
        // Bijouterie : pierres et sertis (doc 22).
        if o.kind == crate::jewelry::GEM_KIND {
            return self.evaluate_gem(ctx, o, depth);
        }
        if o.kind == crate::jewelry::SETTING_KIND {
            return self.evaluate_setting(ctx, o, depth);
        }
        if o.kind == crate::jewelry::RING_KIND {
            return self.evaluate_ring(ctx, o);
        }
        if o.kind == crate::jewelry::FINDING_KIND {
            return self.evaluate_finding(ctx, o, depth);
        }
        if crate::dressup::is_dressup_kind(&o.kind) {
            return self.evaluate_dressup(ctx, o, depth);
        }
        // Balayage et lissage (revue doc 19, R-903).
        if crate::sweep::is_sweep_kind(&o.kind) {
            return self.evaluate_sweep(ctx, o, depth);
        }
        if o.kind == crate::thread_feature::THREAD_KIND {
            return self.evaluate_thread(ctx, o, depth);
        }
        if crate::bodyops::is_body_op_kind(&o.kind) {
            return self.evaluate_body_op(ctx, o, depth);
        }
        let p = self.prepare(ctx, o, depth)?;
        let key = p.key;
        let operation = p.operation;
        let body = p
            .target
            .as_ref()
            .map_or_else(|| o.name.clone(), |t| t.body.clone());
        let extra = vec![("frame".to_string(), Value::Json(p.frame.to_json()))];
        if let Some(shape) = self.cache.get(o.id, key) {
            return Ok(Evaluated {
                shape,
                key,
                body,
                operation,
                material: p.material,
                cached: true,
                extra,
            });
        }
        let profiles = self.profiles(&p)?;
        let (tool_solid, mut history) =
            self.tool_solid(o, &p.sketch, &profiles, &p.tool, &p.frame)?;
        let solid = match (operation.boolean(), &p.target) {
            (Some(kind), Some(t)) => {
                let base = self.target_shape(ctx, t, depth)?;
                let r = self
                    .kernel
                    .boolean(&base.solid, &tool_solid, kind, &o.name)
                    .map_err(|e| {
                        boolean_fault(e, operation, &t.body, Some((&base.solid, &tool_solid)))
                    })?;
                history.extend(r.history);
                let shape =
                    self.merge_bodies(ctx, r.shape, &mut history, &p.merged, &o.name, depth)?;
                Some((shape, base))
            }
            _ => None,
        };
        let (solid, base) = match solid {
            Some((s, base)) => (s, Some(base)),
            None => (tool_solid, None),
        };
        let built = Arc::new(BuiltShape::new(&self.kernel, solid, history)?);
        if let (Operation::Cut, Some(base)) = (operation, &base) {
            check_material_removed(&base.unit_mass, &built.unit_mass, &o.name, &p.target)?;
        }
        self.cache.insert(o.id, key, built.clone());
        Ok(Evaluated {
            shape: built,
            key,
            body,
            operation,
            material: p.material,
            cached: false,
            extra,
        })
    }

    /// Full evaluation with outputs.
    pub(crate) fn outputs(&self, ctx: &EvalContext<'_>, o: &Object) -> Result<Outputs, Fault> {
        let t0 = Instant::now();
        let ev = self.evaluate(ctx, o, 0)?;
        let s = &ev.shape;
        let m = &s.unit_mass;
        let density = ev.material.1;
        let mut out = Outputs::new();
        out.insert("shape_key".into(), Value::Text(key_to_text(ev.key)));
        out.insert("body".into(), Value::Text(ev.body));
        let operation = crate::dressup::operation_label(&o.kind)
            .or_else(|| crate::bodyops::operation_label(&o.kind))
            .unwrap_or(ev.operation.as_str());
        out.insert("operation".into(), Value::Text(operation.into()));
        // Opération automatique (lot K1) : ce qu'elle a fait, pour le panneau.
        if requested_operation(o) == Ok(Operation::Auto) {
            let report = crate::auto_op::report_of(ctx.doc(), o);
            out.insert("auto".into(), Value::Text(report.result));
            out.insert(
                "merged_bodies".into(),
                Value::List(report.bodies.into_iter().map(Value::Text).collect()),
            );
        }
        crate::sketch_place::insert_bypassed(&mut out, ctx.doc(), o);
        for (k, v) in ev.extra.clone() {
            out.insert(k, v);
        }
        out.insert(
            "volume".into(),
            Value::Quantity(Quantity::from_base(m.volume, Dimension::VOLUME)),
        );
        out.insert(
            "area".into(),
            Value::Quantity(Quantity::from_base(m.area, Dimension::AREA)),
        );
        out.insert(
            "mass".into(),
            Value::Quantity(Quantity::from_base(m.volume * density, Dimension::MASS)),
        );
        out.insert(
            "density".into(),
            Value::Quantity(Quantity::from_base(density, Dimension::DENSITY)),
        );
        out.insert("material".into(), Value::Text(ev.material.0));
        out.insert(
            "centroid".into(),
            Value::Json(serde_json::json!([
                m.centroid.x,
                m.centroid.y,
                m.centroid.z
            ])),
        );
        out.insert(
            "bbox".into(),
            Value::Json(serde_json::json!({
                "min": [m.bbox.min.x, m.bbox.min.y, m.bbox.min.z],
                "max": [m.bbox.max.x, m.bbox.max.y, m.bbox.max.z],
            })),
        );
        out.insert("faces".into(), Value::Int(s.faces.len() as i64));
        out.insert(
            "triangles".into(),
            Value::Int(s.solid.mesh().triangle_count() as i64),
        );
        out.insert(
            "topo_ids".into(),
            Value::List(
                s.faces
                    .iter()
                    .map(|f| Value::Text(f.id.to_string()))
                    .collect(),
            ),
        );
        out.insert("valid".into(), Value::Bool(s.validity.is_valid()));
        out.insert("cached".into(), Value::Bool(ev.cached));
        out.insert(
            "eval_ms".into(),
            Value::Real(t0.elapsed().as_secs_f64() * 1e3),
        );
        Ok(out)
    }
}

/// Evaluator of `design.extrude` objects.
#[derive(Debug, Clone)]
pub struct ExtrudeFeature {
    engine: Engine,
}

/// Evaluator of `design.revolve` objects.
#[derive(Debug, Clone)]
pub struct RevolveFeature {
    engine: Engine,
}

impl ExtrudeFeature {
    /// Feature using the given shape cache and the default polyhedral kernel.
    pub fn new(cache: ShapeCache) -> Self {
        Self {
            engine: Engine {
                cache,
                kernel: MeshKernel::new(),
            },
        }
    }
}

impl RevolveFeature {
    /// Feature using the given shape cache and the default polyhedral kernel.
    pub fn new(cache: ShapeCache) -> Self {
        Self {
            engine: Engine {
                cache,
                kernel: MeshKernel::new(),
            },
        }
    }
}

impl Default for ExtrudeFeature {
    /// Feature using [`ShapeCache::global`].
    fn default() -> Self {
        Self::new(ShapeCache::global().clone())
    }
}

impl Default for RevolveFeature {
    /// Feature using [`ShapeCache::global`].
    fn default() -> Self {
        Self::new(ShapeCache::global().clone())
    }
}

impl Feature for ExtrudeFeature {
    fn kind(&self) -> &'static str {
        EXTRUDE_KIND
    }

    fn evaluate(&self, ctx: &EvalContext<'_>, object: &Object) -> Result<Outputs, Fault> {
        self.engine.outputs(ctx, object)
    }

    fn passes_failed_input(
        &self,
        doc: &gustave_document::Document,
        object: &Object,
        input: ObjectId,
    ) -> bool {
        passes_failed_body(doc, object, input)
    }
}

impl Feature for RevolveFeature {
    fn kind(&self) -> &'static str {
        REVOLVE_KIND
    }

    fn evaluate(&self, ctx: &EvalContext<'_>, object: &Object) -> Result<Outputs, Fault> {
        self.engine.outputs(ctx, object)
    }

    fn passes_failed_input(
        &self,
        doc: &gustave_document::Document,
        object: &Object,
        input: ObjectId,
    ) -> bool {
        passes_failed_body(doc, object, input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operations_parse() {
        assert_eq!("Cut".parse::<Operation>(), Ok(Operation::Cut));
        assert_eq!("union".parse::<Operation>(), Ok(Operation::Join));
        assert!("melt".parse::<Operation>().is_err());
        assert_eq!(Operation::Intersect.to_string(), "intersect");
        assert_eq!(Operation::New.boolean(), None);
        assert_eq!(axis_entity("E12"), Some(12));
        assert_eq!(axis_entity("7"), Some(7));
        assert_eq!(axis_entity("Z"), None);
    }
}
