//! `design.*` operations.

use crate::body::{bodies, feature_shape, find_body, last_body_tip, parse_topo_id};
use crate::cache::{BuiltShape, ShapeCache};
use crate::feature::{
    EXTRUDE_KIND, Operation, REVOLVE_KIND, SKETCH_KIND, is_design_kind, operation_of,
};
use crate::material::{
    DEFAULT_MATERIAL, MATERIALS, Material, base_to_g_cm3, g_cm3_to_base, material, unknown_material,
};
use crate::profile::{ProfileSummary, SketchPlane, diagnose};
use gustave_api::{Created, OpError, Registry, Risk, Session, TypedOp};
use gustave_document::{
    DocError, Document, EvalContext, Fault, Object, ObjectId, ObjectState, Value,
};
use gustave_math::Point2;
use gustave_sketch::{CircularId, Constraint, PointId, Sketch};
use gustave_units::{Dimension, Quantity};
use kernel_api::io::{
    GlbOptions, write_3mf, write_glb, write_obj, write_stl_ascii, write_stl_binary,
};
use kernel_api::{FaceDescriptor, FaceRef, MatchTolerance, Mesh, Resolution, resolve};
use kernel_step::{
    BrepKind, ExportOptions as StepOptions, ExportSolid, ImportOptions, Schema, read_step,
    write_step,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;

/// An operation failure from any error: a [`gustave_document::Fault`] keeps its code and
/// parameters (ADR-0021), anything else becomes a generic failure with its text.
pub(crate) fn fail<E: std::fmt::Display + 'static>(e: E) -> OpError {
    let any: &dyn std::any::Any = &e;
    match any.downcast_ref::<gustave_document::Fault>() {
        Some(f) => OpError::Failed(f.clone()),
        None => OpError::failed(e.to_string()),
    }
}

/// A required value left empty or absent (`object.missing_property`, parameter `key`):
/// the interface names the field to fill in (revue doc 19, lot F, R-1301).
pub(crate) fn missing_value(key: &str, message: impl Into<String>) -> OpError {
    OpError::Failed(
        gustave_document::Fault::new(gustave_document::codes::OBJECT_MISSING_PROPERTY, message)
            .with("key", key),
    )
}

/// Converts a caller value into a document value: numbers get `unit`; strings are
/// expressions (a leading `=` is optional), e.g. `"12 mm"`, `"thickness * 2"`.
pub(crate) fn expr_value(v: &serde_json::Value, what: &str, unit: &str) -> Result<Value, OpError> {
    match v {
        serde_json::Value::Number(n) => {
            let x = n
                .as_f64()
                .ok_or_else(|| fail(format!("`{what}`: invalid number")))?;
            Ok(Value::Quantity(Quantity::new(x, unit).map_err(fail)?))
        }
        serde_json::Value::String(s) => {
            let e = s.trim().strip_prefix('=').unwrap_or(s.trim()).trim();
            if e.is_empty() {
                return Err(missing_value(what, format!("`{what}` is empty")));
            }
            Ok(Value::Expr(e.to_string()))
        }
        _ => Err(fail(format!(
            "`{what}` must be a number ({unit}) or an expression such as \"12 {unit}\""
        ))),
    }
}

/// Source text of an expression value (for parameters).
fn expr_source(v: &serde_json::Value, what: &str, unit: &str) -> Result<String, OpError> {
    Ok(match expr_value(v, what, unit)? {
        Value::Quantity(_) => format!("{} {unit}", v),
        Value::Expr(e) => e,
        other => other.to_string(),
    })
}

pub(crate) fn recompute(s: &mut Session) {
    s.doc.recompute(&s.features);
}

pub(crate) fn sketch_id(s: &Session, name: &str) -> Result<ObjectId, OpError> {
    let o = s.doc.resolve(name)?;
    if o.kind != SKETCH_KIND {
        return Err(fail(format!(
            "`{name}` is a {}, not a sketch (create one with sketch.create)",
            o.kind
        )));
    }
    Ok(o.id)
}

pub(crate) fn new_name(
    s: &Session,
    given: Option<String>,
    prefix: &str,
) -> Result<String, OpError> {
    match given {
        Some(n) => {
            if s.doc.by_name(&n).is_some() {
                return Err(fail(format!("an object named `{n}` already exists")));
            }
            if !Object::is_valid_name(&n) {
                return Err(fail(format!(
                    "`{n}` is not a valid name (letters, digits and `_`, starting with a letter)"
                )));
            }
            Ok(n)
        }
        None => Ok(s.doc.unique_name(prefix)),
    }
}

/// Operation given to a creation operation; `auto` when absent (lot K1, ADR-0026).
pub(crate) fn parse_op(text: Option<&str>) -> Result<Operation, OpError> {
    text.map_or(Ok(Operation::Auto), |t| {
        t.parse::<Operation>().map_err(fail)
    })
}

/// Resolves the target of a join/cut/intersect: a body or one of its features (its tip
/// is used), or the most recent body.
pub(crate) fn resolve_target(
    doc: &Document,
    op: Operation,
    target: Option<&str>,
    exclude: Option<ObjectId>,
) -> Result<Option<ObjectId>, OpError> {
    // `auto` : la cible se décide après la création, au contact (lot K1).
    if matches!(op, Operation::New | Operation::Auto) {
        return Ok(None);
    }
    let tip = match target {
        Some(name) => find_body(doc, name).map_err(fail)?.tip_id(),
        None => match exclude {
            None => last_body_tip(doc),
            Some(x) => bodies(doc)
                .iter()
                .rev()
                .find(|b| b.tip_id() != Some(x))
                .and_then(|b| b.tip_id()),
        },
    };
    let tip = tip.ok_or_else(|| {
        fail(format!(
            "operation `{op}` needs a target body, but the part has none: create one with \
             operation `new` first"
        ))
    })?;
    if let Some(x) = exclude {
        // Walking the chain from the target must not reach the feature itself.
        let mut cur = Some(tip);
        let mut steps = 0;
        while let Some(id) = cur {
            if id == x {
                return Err(fail(
                    "the target is the feature itself or comes after it in its body (cycle)",
                ));
            }
            steps += 1;
            if steps > 10_000 {
                break;
            }
            cur = doc.get(id).and_then(crate::feature::chain_target);
        }
    }
    Ok(Some(tip))
}

pub(crate) fn check_material(m: &Option<String>) -> Result<(), OpError> {
    if let Some(m) = m {
        material(m).ok_or_else(|| fail(unknown_material(m)))?;
    }
    Ok(())
}

fn check_plane(p: &Option<String>) -> Result<(), OpError> {
    if let Some(p) = p {
        p.parse::<SketchPlane>().map_err(fail)?;
    }
    Ok(())
}

/// Sketch placement given to an operation.
pub(crate) struct PlacementArgs<'a> {
    pub(crate) plane: &'a Option<String>,
    pub(crate) plane_offset: &'a Option<serde_json::Value>,
    pub(crate) face: &'a Option<String>,
    pub(crate) body: &'a Option<String>,
}

/// Common placement / combination properties of a new feature.
fn common_props(
    s: &mut Session,
    mut o: Object,
    profile: &str,
    operation: Option<&str>,
    target: Option<&str>,
    place: &PlacementArgs<'_>,
    material_name: &Option<String>,
) -> Result<Object, OpError> {
    let op = parse_op(operation)?;
    check_material(material_name)?;
    o = o.with("profile", Value::Ref(sketch_id(s, profile)?));
    // Étendue liée à un corps : `auto` y vise d'emblée le corps choisi (lot K1).
    let target_op = if op == Operation::Auto && crate::auto_op::needs_target(&o) {
        Operation::Join
    } else {
        op
    };
    let target_id = resolve_target(&s.doc, target_op, target, None)?;
    o = crate::feature_ops::placement_props(s, o, place, target_id)?;
    o = o.with("operation", Value::Text(op.as_str().into()));
    if let Some(t) = target_id {
        o = o.with("target", Value::Ref(t));
    }
    if let Some(m) = material_name {
        o = o.with("material", Value::Text(m.clone()));
    }
    Ok(o)
}

pub(crate) fn add_object(
    s: &mut Session,
    o: Object,
    label: String,
) -> Result<FeatureCreated, OpError> {
    let name = o.name.clone();
    let created = vec![Created::object(&o)];
    let origin = s.origin.clone();
    let auto = crate::auto_op::add_resolved(&mut s.doc, &s.features, o, label, origin)?;
    let body = find_body(&s.doc, &name).map(|b| b.name).unwrap_or_default();
    let operation = s
        .doc
        .by_name(&name)
        .and_then(|o| operation_of(o).ok())
        .unwrap_or_default()
        .as_str()
        .to_string();
    Ok(FeatureCreated {
        name,
        body,
        operation,
        created,
        auto,
    })
}

#[derive(Deserialize, JsonSchema)]
struct ExtrudeOpParams {
    /// Feature name (generated when omitted: `Extrude1`, `Extrude2`…).
    #[serde(default)]
    name: Option<String>,
    /// Name of the sketch to extrude (its closed loops; circles inside become holes).
    profile: String,
    /// Distance (extent `blind`): a number (mm) or an expression such as `"12 mm"`,
    /// `"thickness"` or `"thickness + 2 mm"`.
    #[serde(default)]
    distance: Option<serde_json::Value>,
    /// Extent: `blind` (default, `distance`), `through_all` (through the whole target
    /// body), `up_to` (up to the plane `up_to` or the planar face `up_to_face`) or
    /// `up_to_next` (up to the next face of the target body met by the whole profile).
    #[serde(default)]
    extent: Option<String>,
    /// Limit plane of extent `up_to`: `XY`, `XZ`, `YZ` or a construction plane name.
    #[serde(default)]
    up_to: Option<String>,
    /// Limit face of extent `up_to`: persistent name of a planar face of the target
    /// body (parallel to the sketch plane).
    #[serde(default)]
    up_to_face: Option<String>,
    /// Draft (taper) angle: a number (degrees) or an expression such as `"3 deg"`;
    /// positive narrows the solid away from the sketch plane.
    #[serde(default)]
    draft: Option<serde_json::Value>,
    /// Extrude half the distance on each side of the sketch plane.
    #[serde(default)]
    symmetric: bool,
    /// `normal` (default, along the sketch normal) or `reverse`.
    #[serde(default)]
    direction: Option<String>,
    /// `auto` (default: joins every body the new volume touches or overlaps, else a
    /// new body), `new`, `join`, `cut` or `intersect`.
    #[serde(default)]
    operation: Option<String>,
    /// Body (or one of its features) to join/cut/intersect; default: the latest body
    /// (not used by `auto`, which finds the bodies it touches).
    #[serde(default)]
    target: Option<String>,
    /// Sketch plane: `XY` (default), `XZ`, `YZ` or a construction plane name.
    #[serde(default)]
    plane: Option<String>,
    /// Offset of the sketch plane along its normal: number (mm) or expression.
    #[serde(default)]
    plane_offset: Option<serde_json::Value>,
    /// Sketch on this planar face instead of `plane` (persistent face name, see
    /// design.face.list); the sketch uses the face's canonical frame.
    #[serde(default)]
    face: Option<String>,
    /// Body holding `face` (default: the target, else the body that has the face).
    #[serde(default)]
    body: Option<String>,
    /// Material of a new body (see design.material.list); inherited otherwise.
    #[serde(default)]
    material: Option<String>,
    /// Regions of the sketch to use (names from design.profile.regions; several are
    /// merged); default: every closed loop of the sketch.
    #[serde(default)]
    regions: Option<Vec<String>>,
    /// `all` (default) or `closed` (keep the closed loops, ignore open curves).
    #[serde(default)]
    contours: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub(crate) struct FeatureCreated {
    /// Name of the new feature.
    pub(crate) name: String,
    /// Body it belongs to.
    pub(crate) body: String,
    /// Operation (`new`, `join`, `cut`, `intersect`).
    pub(crate) operation: String,
    /// Objects created by the call (uniform form; empty when an existing feature was
    /// changed).
    pub(crate) created: Vec<Created>,
    /// What the automatic operation did (operation `auto` only, lot K1): bodies merged,
    /// or a new body because it touches none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) auto: Option<crate::auto_op::AutoReport>,
}

#[derive(Deserialize, JsonSchema)]
struct RevolveOpParams {
    /// Feature name (generated when omitted: `Revolve1`…).
    #[serde(default)]
    name: Option<String>,
    /// Name of the sketch to revolve (must lie on one side of the axis).
    profile: String,
    /// `X`, `Y` (default: the sketch axes through its origin), the id of a sketch line
    /// (e.g. `5` or `"E5"`; construction lines are allowed) or the name of a
    /// construction axis (`design.axis`) lying in the sketch plane.
    #[serde(default)]
    axis: Option<serde_json::Value>,
    /// Angle: a number (degrees) or an expression such as `"180 deg"`; default 360 deg.
    #[serde(default)]
    angle: Option<serde_json::Value>,
    /// `auto` (default: joins every body the new volume touches or overlaps, else a
    /// new body), `new`, `join`, `cut` or `intersect`.
    #[serde(default)]
    operation: Option<String>,
    /// Body (or one of its features) to combine with; default: the latest body.
    #[serde(default)]
    target: Option<String>,
    /// Sketch plane: `XY` (default), `XZ`, `YZ` or a construction plane name.
    #[serde(default)]
    plane: Option<String>,
    /// Offset of the sketch plane along its normal.
    #[serde(default)]
    plane_offset: Option<serde_json::Value>,
    /// Sketch on this planar face instead of `plane`.
    #[serde(default)]
    face: Option<String>,
    /// Body holding `face`.
    #[serde(default)]
    body: Option<String>,
    /// Material of a new body.
    #[serde(default)]
    material: Option<String>,
    /// Axis on a straight edge of a body instead of `axis` (persistent edge name, see
    /// design.edge.list); the axis follows the edge when the body changes.
    #[serde(default)]
    axis_edge: Option<String>,
    /// Body holding `axis_edge` (default: the latest body).
    #[serde(default)]
    axis_body: Option<String>,
    /// Regions of the sketch to use (names from design.profile.regions; several are
    /// merged); default: every closed loop of the sketch.
    #[serde(default)]
    regions: Option<Vec<String>>,
    /// `all` (default) or `closed` (keep the closed loops, ignore open curves).
    #[serde(default)]
    contours: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct SetOperationParams {
    /// Feature to change.
    feature: String,
    /// `new`, `join`, `cut` or `intersect`.
    operation: String,
    /// Body to combine with (default: the latest other body).
    #[serde(default)]
    target: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct ShapeSelector {
    /// Body name (its current version is used).
    #[serde(default)]
    body: Option<String>,
    /// Feature name (that exact version of the body).
    #[serde(default)]
    feature: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct FaceInfo {
    /// Persistent face name, e.g. `Extrude1/side[2:2]`.
    id: String,
    /// Area (mm²).
    area: f64,
    /// Area-weighted mean unit normal (shorter than 1 on curved faces).
    normal: [f64; 3],
    /// Area centroid (mm).
    centroid: [f64; 3],
}

impl From<&FaceDescriptor> for FaceInfo {
    fn from(f: &FaceDescriptor) -> Self {
        FaceInfo {
            id: f.id.to_string(),
            area: f.area,
            normal: [f.normal.x, f.normal.y, f.normal.z],
            centroid: [f.centroid.x, f.centroid.y, f.centroid.z],
        }
    }
}

#[derive(Serialize, JsonSchema)]
struct FaceList {
    /// Feature whose shape was listed.
    feature: String,
    /// Faces.
    faces: Vec<FaceInfo>,
}

#[derive(Deserialize, JsonSchema)]
struct ResolveParams {
    /// Body name (current version) — or use `feature`.
    #[serde(default)]
    body: Option<String>,
    /// Feature name.
    #[serde(default)]
    feature: Option<String>,
    /// Stored face name, e.g. `Extrude1/side[2:2]`.
    face: String,
    /// Normal captured with the reference (enables the geometric fallback).
    #[serde(default)]
    normal: Option<[f64; 3]>,
    /// Centroid captured with the reference (enables the geometric fallback).
    #[serde(default)]
    centroid: Option<[f64; 3]>,
}

#[derive(Serialize, JsonSchema)]
struct Resolved {
    /// `exact`, `descendants`, `geometric` or `failed`.
    resolution: String,
    /// Matching faces of the current shape.
    faces: Vec<FaceInfo>,
    /// Explanation when the resolution failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct MassParams {
    /// Body name (default: every body).
    #[serde(default)]
    body: Option<String>,
    /// Material override for this computation (see design.material.list).
    #[serde(default)]
    material: Option<String>,
    /// Density override: a number (g/cm³) or a quantity such as `"2.7 g/cm^3"`.
    #[serde(default)]
    density: Option<serde_json::Value>,
}

#[derive(Serialize, JsonSchema)]
struct BodyMass {
    /// Body name.
    body: String,
    /// Feature holding the version measured: the tip, or — when the tip is in error —
    /// the last valid version of the body (revue R-801).
    feature: String,
    /// Features in error walked past to reach that version (empty when none).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    bypassed: Vec<String>,
    /// Material id (or `custom`).
    material: String,
    /// Density (g/cm³).
    density_g_cm3: f64,
    /// Volume (mm³).
    volume_mm3: f64,
    /// Surface area (mm²).
    area_mm2: f64,
    /// Mass (kg).
    mass_kg: f64,
    /// Mass (g).
    mass_g: f64,
    /// Centre of mass (mm).
    centroid: [f64; 3],
    /// Inertia tensor about the centre of mass, world axes (kg·mm²).
    inertia_kg_mm2: [[f64; 3]; 3],
    /// Bounding box `[[xmin, ymin, zmin], [xmax, ymax, zmax]]` (mm).
    bbox: [[f64; 3]; 2],
}

#[derive(Serialize, JsonSchema)]
struct MassResult {
    /// Per body.
    bodies: Vec<BodyMass>,
    /// Sum of the masses (kg).
    total_mass_kg: f64,
}

#[derive(Deserialize, JsonSchema)]
struct ExportParams {
    /// Output path.
    path: String,
    /// `stl` (binary), `stl-ascii`, `obj`, `glb` or `3mf`; inferred from the extension
    /// when omitted.
    #[serde(default)]
    format: Option<String>,
    /// Body to export (default: every body, in one file).
    #[serde(default)]
    body: Option<String>,
    /// STEP only: write `FACETED_BREP` (poly loops) instead of `MANIFOLD_SOLID_BREP`
    /// with planar advanced faces.
    #[serde(default)]
    faceted: bool,
    /// Jewellery (doc 22): state written for every setting, without changing the part —
    /// `open` (before setting, as cast: what a casting house usually wants) or `set`
    /// (the finished piece); absent: each setting as it is in the part.
    #[serde(default)]
    setting_state: Option<String>,
    /// Jewellery: leave the stones (design.gem bodies) out, to export the metal alone.
    #[serde(default)]
    exclude_stones: bool,
    /// Jewellery (doc 23, A-01, A-06; doc 24, F-07): export for a caster. Settings open
    /// and stones left out, and the file is refused when design.casting.check finds an
    /// error (open or split body, separate metal bodies, thin metal, stone not held…),
    /// unless `force`.
    #[serde(default)]
    for_casting: bool,
    /// Jewellery: casting shrinkage to compensate (%, 0 to 5; default 0; ask your casting
    /// house whether it compensates it itself). The model is enlarged by
    /// 1 / (1 − shrinkage).
    #[serde(default)]
    shrink_pct: Option<f64>,
    /// Jewellery: finishing allowance added on the outer surfaces (mm, 0 to 0.3; default
    /// 0; 0.1 to 0.2 mm is removed by clean-up and polishing). The inside of a ring (its
    /// size) and the seats of the stones are left as they are, and the clean-up allowance
    /// of the open settings is reduced by as much.
    #[serde(default)]
    finish_allowance: Option<f64>,
    /// Jewellery: preset of the casting check run before a casting export (`standard`
    /// default, `fine`, `robust`; see design.casting.check).
    #[serde(default)]
    casting_preset: Option<String>,
    /// Write the casting file even when the casting check finds an error.
    #[serde(default)]
    force: bool,
}

#[derive(Serialize, JsonSchema)]
struct ExportResult {
    /// Written file.
    path: String,
    /// Format used.
    format: String,
    /// File size.
    bytes: usize,
    /// Triangles written.
    triangles: usize,
    /// Bodies written.
    bodies: Vec<String>,
    /// Jewellery: state imposed on the settings (`open`, `set`), if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    setting_state: Option<String>,
    /// Jewellery: stones left out (`exclude_stones`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    stones_left_out: Vec<String>,
    /// Jewellery: scale applied to compensate the casting shrinkage.
    #[serde(skip_serializing_if = "Option::is_none")]
    shrink_scale: Option<f64>,
    /// Jewellery: finishing allowance added (mm), outside the finger side of the rings
    /// and the seats of the stones.
    #[serde(skip_serializing_if = "Option::is_none")]
    finish_allowance: Option<f64>,
    /// Jewellery, casting export: volume of the metal written (mm³), allowance and
    /// shrinkage included (doc 24, F-11).
    #[serde(skip_serializing_if = "Option::is_none")]
    volume_mm3: Option<f64>,
    /// STEP only: B-rep faces written (coplanar triangles of a face are merged).
    #[serde(skip_serializing_if = "Option::is_none")]
    brep_faces: Option<usize>,
    /// STEP only: faces written as exact cylinders (holes, extruded circles, fillets of
    /// straight edges).
    #[serde(skip_serializing_if = "Option::is_none")]
    cylindrical_faces: Option<usize>,
    /// STEP only: faces written as exact cones (drill points, countersinks, chamfers of
    /// round edges; revue doc 19 R-1137).
    #[serde(skip_serializing_if = "Option::is_none")]
    conical_faces: Option<usize>,
    /// STEP only: curved surfaces written as planar facets (spheres, tori, threads…):
    /// the file approximates them (revue doc 19 R-605).
    #[serde(skip_serializing_if = "Option::is_none")]
    faceted_curved: Option<usize>,
    /// Cosmetic threads (thread features and tapped holes) that the file does not carry:
    /// neither mesh formats nor STEP write them (revue doc 19, lot H2, R-1563).
    #[serde(skip_serializing_if = "Option::is_none")]
    cosmetic_threads: Option<usize>,
}

/// Cosmetic threads of the document (thread features not modelled, tapped holes) in a
/// valid state: an export leaves them out (R-1563).
pub fn cosmetic_threads(doc: &gustave_document::Document) -> usize {
    let text = |o: &gustave_document::Object, k: &str| match o.props.get(k) {
        Some(Value::Text(t)) => t.trim().to_ascii_lowercase(),
        _ => String::new(),
    };
    doc.objects()
        .filter(|o| doc.state(o.id) == ObjectState::Ok)
        .filter(|o| match o.kind.as_str() {
            "design.thread" => !text(o, "representation").starts_with("model"),
            "design.hole" => text(o, "hole_type") == "tapped",
            _ => false,
        })
        .count()
}

#[derive(Deserialize, JsonSchema)]
struct ImportParams {
    /// File to read: STEP (`.step` / `.stp`, AP203/AP214/AP242) or mesh (`.stl`, `.obj`,
    /// `.3mf`, `.glb`, `.gltf`).
    path: String,
    /// Format (`step`, `stl`, `obj`, `3mf`, `glb`, `gltf`); inferred from the extension
    /// when omitted.
    #[serde(default)]
    format: Option<String>,
    /// Length unit of STL and OBJ files, which have none: `mm` (default), `cm`, `m`,
    /// `in` or `um`. 3MF, glTF and STEP carry their unit.
    #[serde(default)]
    unit: Option<String>,
    /// Name of the created body (with several solids: base name, numbered); default:
    /// the product names of the file.
    #[serde(default)]
    name: Option<String>,
    /// Maximum distance between the imported mesh and curved surfaces, in mm (default
    /// 0.01).
    #[serde(default)]
    tolerance: Option<f64>,
    /// Material of the imported bodies (see design.material.list; default steel).
    #[serde(default)]
    material: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct ImportedBody {
    /// Body (object) name in the document.
    name: String,
    /// Product name in the file.
    product: String,
    /// Assembly occurrence path in the file (empty for a single part).
    occurrence: String,
    /// STEP faces.
    faces: usize,
    /// Triangles of the imported mesh.
    triangles: usize,
    /// Volume (mm³).
    volume_mm3: f64,
}

/// Geometry of a solid read from a file: a finished STEP mesh, or a mesh-format part to
/// close and segment once its object name is known.
enum SolidMesh {
    Ready(kernel_api::Mesh),
    Part(kernel_api::io::MeshPart, f64),
}

struct ImportedSolid {
    name: String,
    occurrence: String,
    faces: usize,
    mesh: SolidMesh,
}

struct ReadOut {
    solids: Vec<ImportedSolid>,
    skipped: Vec<String>,
    schemas: Vec<String>,
    length_unit_mm: f64,
    unsupported: std::collections::BTreeMap<String, usize>,
    issues: Vec<String>,
}

struct ReadSummary {
    schemas: Vec<String>,
    length_unit_mm: f64,
    unsupported: std::collections::BTreeMap<String, usize>,
    issues: Vec<String>,
}

/// Closed solids of a STEP file (others reported in `skipped`).
fn read_step_solids(bytes: &[u8], tolerance: f64) -> Result<ReadOut, String> {
    let rep = read_step(
        bytes,
        &ImportOptions {
            chordal_tolerance: tolerance,
            ..ImportOptions::default()
        },
    )
    .map_err(|e| e.to_string())?;
    let mut skipped = Vec::new();
    let mut solids = Vec::new();
    for sol in rep.solids {
        if sol.closed {
            solids.push(ImportedSolid {
                name: sol.name,
                occurrence: sol.occurrence,
                faces: sol.faces,
                mesh: SolidMesh::Ready(sol.mesh),
            });
        } else {
            skipped.push(format!(
                "{} (#{}): not a closed solid after tessellation ({} of {} faces failed)",
                sol.name, sol.step_id, sol.failed_faces, sol.faces
            ));
        }
    }
    Ok(ReadOut {
        solids,
        skipped,
        schemas: rep.schemas,
        length_unit_mm: rep.length_unit_mm,
        unsupported: rep.unsupported,
        issues: rep.issues,
    })
}

/// Parts of a mesh file (STL, OBJ, 3MF, glTF), in mm.
fn read_mesh_solids(
    path: &str,
    bytes: &[u8],
    format: &str,
    unit: Option<&str>,
) -> Result<ReadOut, String> {
    use kernel_api::io::{MeshPart, StlLimits, read_3mf, read_gltf, read_obj, read_stl};
    let limits = StlLimits::default();
    let stem = std::path::Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Import".into());
    let unitless = matches!(format, "stl" | "obj");
    let scale = match (unit.map(|u| u.trim().to_ascii_lowercase()), unitless) {
        (None, _) => 1.0,
        (Some(_), false) => {
            return Err(format!(
                "`unit` is only for STL and OBJ files ({format} carries its unit)"
            ));
        }
        (Some(u), true) => match u.as_str() {
            "mm" => 1.0,
            "cm" => 10.0,
            "m" => 1000.0,
            "in" | "inch" => 25.4,
            "um" | "µm" => 0.001,
            _ => return Err(format!("unknown unit `{u}` (mm, cm, m, in or um)")),
        },
    };
    let parts: Vec<MeshPart> = match format {
        "stl" => {
            let m = read_stl(bytes, "stl", &limits).map_err(|e| e.to_string())?;
            vec![MeshPart {
                name: stem.clone(),
                positions: m.positions.clone(),
                triangles: m.triangles.clone(),
            }]
        }
        "obj" => read_obj(bytes, &limits).map_err(|e| e.to_string())?,
        "3mf" => read_3mf(bytes, &limits).map_err(|e| e.to_string())?,
        _ => {
            // Tampons externes d'un .gltf : fichiers du même dossier seulement.
            let dir = std::path::Path::new(path)
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_default();
            let mut resolve = |uri: &str| -> kernel_api::KResult<Vec<u8>> {
                let ok = !uri.is_empty()
                    && !uri.contains("..")
                    && !uri.contains(':')
                    && !uri.starts_with('/')
                    && !uri.contains('\\');
                if !ok {
                    return Err(kernel_api::KernelError::Format(format!(
                        "glTF buffer `{uri}` must be a file next to the .gltf"
                    )));
                }
                let target = dir.join(uri);
                let len = std::fs::metadata(&target)
                    .map_err(|e| kernel_api::KernelError::Io(format!("{uri}: {e}")))?
                    .len();
                if len > limits.max_bytes as u64 {
                    return Err(kernel_api::KernelError::LimitExceeded(format!(
                        "glTF buffer `{uri}` is {len} bytes"
                    )));
                }
                std::fs::read(&target)
                    .map_err(|e| kernel_api::KernelError::Io(format!("{uri}: {e}")))
            };
            read_gltf(bytes, &mut resolve, &limits).map_err(|e| e.to_string())?
        }
    };
    let solids = parts
        .into_iter()
        .enumerate()
        .map(|(i, part)| {
            let name = if part.name.trim().is_empty() {
                format!("{stem}{}", i + 1)
            } else {
                part.name.clone()
            };
            ImportedSolid {
                name,
                occurrence: String::new(),
                faces: 0,
                mesh: SolidMesh::Part(part, scale),
            }
        })
        .collect();
    Ok(ReadOut {
        solids,
        skipped: Vec::new(),
        schemas: Vec::new(),
        length_unit_mm: scale,
        unsupported: std::collections::BTreeMap::new(),
        issues: Vec::new(),
    })
}

#[derive(Serialize, JsonSchema)]
struct ImportResult {
    /// File read.
    path: String,
    /// Schemas declared by the file.
    schemas: Vec<String>,
    /// Length unit of the file, in mm.
    length_unit_mm: f64,
    /// Bodies created (non-parametric `design.import` objects).
    bodies: Vec<ImportedBody>,
    /// Solids that could not be imported as closed bodies, with the reason.
    skipped: Vec<String>,
    /// Entities met in the file and not supported, with their count.
    unsupported: std::collections::BTreeMap<String, usize>,
    /// Approximations and problems met while reading.
    issues: Vec<String>,
    /// Objects created (uniform form).
    created: Vec<Created>,
}

/// Parameters of `design.check` (revue doc 19, lot H2, R-1552: the male / female pairing
/// chosen in the dialog is part of the check).
#[derive(Deserialize, JsonSchema)]
struct CheckParams {
    /// Body name (default: every body).
    #[serde(default)]
    body: Option<String>,
    /// Male / female pairing to check too: `[external, internal]` (feature names or
    /// designations, as design.thread.check); a refused pairing makes `ok` false.
    #[serde(default)]
    pair: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct BodyCheck {
    /// Body name.
    body: String,
    /// Feature holding the current version.
    feature: String,
    /// Watertight boundary.
    closed: bool,
    /// 2-manifold boundary.
    manifold: bool,
    /// Consistent outward orientation.
    oriented: bool,
    /// All of the above.
    valid: bool,
    /// Problems found.
    issues: Vec<String>,
    /// Triangle count.
    triangles: usize,
}

#[derive(Serialize, JsonSchema)]
struct CheckResult {
    /// No body problem and no feature or sketch in error.
    ok: bool,
    /// Per body.
    bodies: Vec<BodyCheck>,
    /// Objects in error: `[name, fault]` (code, parameters, English message).
    errors: Vec<(String, gustave_document::Fault)>,
    /// Recorded threads (`design.thread`, tapped holes) and their findings (see
    /// design.thread.check); an `error` makes `ok` false.
    threads: Vec<crate::thread_ops::ThreadCheckEntry>,
    /// Assembly problems (conflicting or redundant mates, references to repair,
    /// refused thread pairings — see design.assembly.status); any makes `ok` false.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    assembly: Vec<String>,
    /// Occurrences of the assembly checked (0 for a part).
    #[serde(skip_serializing_if = "is_zero")]
    occurrences: usize,
    /// Interfering occurrences (visible ones; expected thread overlaps left out, see
    /// design.interference); any makes `ok` false.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    interferences: Vec<crate::assembly::Interference>,
    /// Components whose part file is missing; any makes `ok` false.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing_parts: Vec<crate::assembly::MissingPart>,
    /// Verdict of the pairing asked with `pair` (an `error` verdict makes `ok` false).
    #[serde(skip_serializing_if = "Option::is_none")]
    pairing: Option<PairingCheck>,
}

/// Pairing checked by `design.check` (`pair`).
#[derive(Serialize, JsonSchema)]
struct PairingCheck {
    /// External (male) side, as given.
    external: String,
    /// Internal (female) side, as given.
    internal: String,
    /// The verdict (see design.thread.check).
    #[serde(flatten)]
    verdict: crate::threads::Pairing,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Deserialize, JsonSchema)]
struct ProfileCheckParams {
    /// Sketch name.
    sketch: String,
}

#[derive(Serialize, JsonSchema)]
struct ProfileCheck {
    /// The sketch makes at least one valid profile and has no problem.
    ok: bool,
    /// Solver status (`fully constrained`, `under-constrained (n DOF)`…).
    status: String,
    /// Stable solver status code (`fully_constrained`, `under_constrained`,
    /// `over_constrained`, `error`; ADR-0021).
    status_code: String,
    /// Profiles found (entity ids of their loops, area).
    profiles: Vec<ProfileSummary>,
    /// Problems: code (`profile.*`, `sketch.*`), parameters and English message.
    issues: Vec<gustave_document::Fault>,
    /// What to do next.
    advice: String,
}

#[derive(Deserialize, JsonSchema)]
struct MaterialSetParams {
    /// Body (or one of its features).
    body: String,
    /// Material id or alias (see design.material.list).
    #[serde(default)]
    material: Option<String>,
    /// Custom density instead: number (g/cm³) or quantity such as `"7.9 g/cm^3"`.
    #[serde(default)]
    density: Option<serde_json::Value>,
}

#[derive(Serialize, JsonSchema)]
struct MaterialSet {
    /// Feature that holds the material (the first feature of the body).
    feature: String,
    /// Material id (or `custom`).
    material: String,
    /// Density (g/cm³).
    density_g_cm3: f64,
}

#[derive(Deserialize, JsonSchema)]
struct Empty {}

#[derive(Serialize, JsonSchema)]
struct BodyInfo {
    /// Body name.
    name: String,
    /// Feature holding the current version.
    tip: String,
    /// Features, first to last.
    features: Vec<String>,
    /// State of the tip (`ok`, or the error).
    state: String,
    /// Volume (mm³), when evaluated.
    volume_mm3: Option<f64>,
    /// Mass (kg), when evaluated.
    mass_kg: Option<f64>,
    /// Material.
    material: Option<String>,
    /// Hidden in the 3D view (`design.visibility.set`).
    hidden: bool,
}

#[derive(Deserialize, JsonSchema)]
struct VisibilityParams {
    /// Objects to hide or show: bodies (or any of their features: the whole body),
    /// sketches, construction planes / axes / points.
    objects: Vec<String>,
    /// `true` to hide, `false` to show again.
    hidden: bool,
}

#[derive(Serialize, JsonSchema)]
struct VisibilityResult {
    /// Objects whose `hidden` property changed (a body is represented by its first
    /// feature).
    changed: Vec<String>,
    /// New visibility.
    hidden: bool,
}

#[derive(Deserialize, JsonSchema)]
struct RebuildParams {
    /// Clear the shape cache and recompute everything (default `true`); `false` only
    /// recomputes what is dirty (cached shapes are reused).
    #[serde(default = "yes")]
    cold: bool,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, JsonSchema)]
struct FeatureTime {
    /// Object name.
    name: String,
    /// Object kind.
    kind: String,
    /// Evaluation time (ms).
    ms: f64,
    /// Share of the summed evaluation times (0–1).
    share: f64,
}

#[derive(Serialize, JsonSchema)]
struct RebuildProfile {
    /// Wall-clock time of the recompute (ms; independent objects run in parallel).
    total_ms: f64,
    /// Objects by decreasing evaluation time.
    features: Vec<FeatureTime>,
    /// Advice.
    hints: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
struct PlateParams {
    /// Base name (default `Plate`, then `Plate2`…): the body; parameters are
    /// `<name>_width`, `<name>_height`, `<name>_thickness`, `<name>_hole_d`,
    /// `<name>_hole_margin` and the sketch `<name>_sketch`.
    #[serde(default)]
    name: Option<String>,
    /// Width along X: number (mm) or expression.
    width: serde_json::Value,
    /// Height along Y: number (mm) or expression.
    height: serde_json::Value,
    /// Thickness: number (mm) or expression.
    thickness: serde_json::Value,
    /// Diameter of the four corner holes (omit or 0 for no hole).
    #[serde(default)]
    hole_diameter: Option<serde_json::Value>,
    /// Distance from the hole centres to the plate edges (default: 1.5 × the hole
    /// diameter).
    #[serde(default)]
    hole_margin: Option<serde_json::Value>,
    /// Material (default steel).
    #[serde(default)]
    material: Option<String>,
    /// Sketch plane: `XY` (default), `XZ` or `YZ`.
    #[serde(default)]
    plane: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct PlateResult {
    /// Body (extrusion) name.
    body: String,
    /// Sketch name.
    sketch: String,
    /// Parameters created (edit them with core.parameter.set).
    parameters: Vec<String>,
    /// Number of holes.
    holes: usize,
    /// Objects created: parameters, sketch and extrusion (uniform form).
    created: Vec<Created>,
}

/// Picks the feature whose shape is wanted: `feature`, else the tip of `body`.
fn select_feature(s: &Session, sel: &ShapeSelector) -> Result<ObjectId, OpError> {
    if let Some(f) = &sel.feature {
        let o = s.doc.resolve(f)?;
        if !is_design_kind(&o.kind) {
            return Err(fail(format!("`{f}` is a {}, not a body feature", o.kind)));
        }
        return Ok(o.id);
    }
    match &sel.body {
        Some(b) => find_body(&s.doc, b)
            .map_err(fail)?
            .tip_id()
            .ok_or_else(|| fail("body without tip")),
        None => {
            let all = bodies(&s.doc);
            match all.as_slice() {
                [one] => one.tip_id().ok_or_else(|| fail("body without tip")),
                [] => Err(fail("the part has no body yet")),
                _ => Err(fail(format!(
                    "several bodies exist ({}): pass `body` or `feature`",
                    all.iter()
                        .map(|b| b.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ))),
            }
        }
    }
}

/// Feature whose shape is wanted: `feature`, else the tip of `body` (or of the only body).
pub(crate) fn select_feature_by(
    s: &Session,
    body: Option<&str>,
    feature: Option<&str>,
) -> Result<ObjectId, OpError> {
    select_feature(
        s,
        &ShapeSelector {
            body: body.map(str::to_string),
            feature: feature.map(str::to_string),
        },
    )
}

pub(crate) fn shape(s: &mut Session, id: ObjectId) -> Result<Arc<BuiltShape>, OpError> {
    feature_shape(&mut s.doc, &s.features, id).map_err(fail)
}

/// Bodies selected by an optional name, with their tip shapes.
///
/// With `last_valid`, a body whose tip is in error (or blocked) is taken at its last
/// valid version — the failed features are transparent, as in the rebuild (R-801).
fn selected_bodies(
    s: &mut Session,
    body: Option<&str>,
    last_valid: bool,
) -> Result<Vec<(String, ObjectId, Arc<BuiltShape>)>, OpError> {
    recompute(s);
    let list = match body {
        Some(b) => vec![find_body(&s.doc, b).map_err(fail)?],
        None => bodies(&s.doc),
    };
    if list.is_empty() {
        return Err(fail("the part has no body yet"));
    }
    let mut out = Vec::new();
    for b in list {
        let mut id = b.tip_id().ok_or_else(|| fail("body without tip"))?;
        if last_valid {
            id = crate::feature::effective_body_feature(&s.doc, id)
                .map(|(id, _)| id)
                .map_err(|f| OpError::from(f.prefixed(&format!("body `{}`: ", b.name))))?;
        }
        out.push((b.name.clone(), id, shape(s, id)?));
    }
    Ok(out)
}

fn density_value(v: &serde_json::Value) -> Result<f64, OpError> {
    let d = match v {
        serde_json::Value::Number(n) => {
            g_cm3_to_base(n.as_f64().ok_or_else(|| fail("invalid density"))?)
        }
        serde_json::Value::String(t) => {
            let q: Quantity = t
                .trim()
                .parse()
                .map_err(|e: gustave_units::UnitError| fail(format!("density: {e}")))?;
            if q.dimension().is_none() {
                g_cm3_to_base(q.base_value())
            } else if q.dimension() == Dimension::DENSITY {
                q.base_value()
            } else {
                return Err(fail(format!(
                    "density must be a density such as \"7.85 g/cm^3\", got `{t}`"
                )));
            }
        }
        _ => return Err(fail("density must be a number (g/cm³) or a quantity")),
    };
    if !(d.is_finite() && d > 0.0) {
        return Err(fail("density must be positive"));
    }
    Ok(d)
}

fn output_text(doc: &Document, id: ObjectId, key: &str) -> Option<String> {
    match doc.outputs(id)?.get(key)? {
        Value::Text(t) => Some(t.clone()),
        _ => None,
    }
}

fn output_base(doc: &Document, id: ObjectId, key: &str) -> Option<f64> {
    doc.outputs(id)?
        .get(key)?
        .as_quantity()
        .map(|q| q.base_value())
}

fn state_text(doc: &Document, id: ObjectId) -> String {
    if doc.is_rolled_back(id) {
        return "rolled back".into();
    }
    match doc.state(id) {
        ObjectState::Ok => "ok".into(),
        ObjectState::Dirty => "dirty".into(),
        ObjectState::Error(m) => format!("error: {m}"),
        ObjectState::Blocked(m) => format!("blocked: {m}"),
    }
}

fn export_format(p: &ExportParams) -> Result<&'static str, OpError> {
    let f = match &p.format {
        Some(f) => f.trim().to_ascii_lowercase(),
        None => std::path::Path::new(&p.path)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default(),
    };
    Ok(match f.as_str() {
        "stl" | "stl-binary" => "stl",
        "stl-ascii" => "stl-ascii",
        "obj" => "obj",
        "glb" | "gltf" => "glb",
        "3mf" => "3mf",
        "step" | "stp" | "step-ap214" | "p21" => "step",
        "step-ap242" => "step-ap242",
        other => {
            return Err(fail(format!(
                "unknown export format `{other}` (expected stl, stl-ascii, obj, glb, 3mf, \
                 step or step-ap242)"
            )));
        }
    })
}

fn write_mesh(mesh: &Mesh, name: &str, format: &str) -> Result<Vec<u8>, OpError> {
    let mut buf: Vec<u8> = Vec::new();
    match format {
        "stl" => write_stl_binary(mesh, &mut buf),
        "stl-ascii" => write_stl_ascii(mesh, name, &mut buf),
        "obj" => write_obj(mesh, name, &mut buf),
        "glb" => write_glb(mesh, name, &GlbOptions::default(), &mut buf),
        _ => {
            let mut cur = std::io::Cursor::new(Vec::new());
            write_3mf(mesh, name, &mut cur).map_err(fail)?;
            buf = cur.into_inner();
            Ok(())
        }
    }
    .map_err(fail)?;
    Ok(buf)
}

/// Plate sketch, its `dim_<n>` properties and the hole count.
type PlateSketch = (Sketch, Vec<(String, Value)>, usize);

/// Builds the plate sketch; returns the sketch, its dimension properties and the hole
/// count.
#[allow(clippy::too_many_arguments)]
fn plate_sketch(
    w: f64,
    h: f64,
    hole: Option<(f64, f64)>,
    width: &str,
    height: &str,
    hole_d: &str,
    margin: &str,
) -> Result<PlateSketch, OpError> {
    let sk = |e: gustave_sketch::SketchError| fail(e);
    let mut s = Sketch::new();
    let mut dims = Vec::new();
    let corners = [
        Point2::new(0.0, 0.0),
        Point2::new(w, 0.0),
        Point2::new(w, h),
        Point2::new(0.0, h),
    ];
    let mut lines = Vec::new();
    let mut ends: Vec<(PointId, PointId)> = Vec::new();
    for i in 0..4 {
        let l = s.add_line_xy(corners[i], corners[(i + 1) % 4]);
        ends.push(s.line_points(l).map_err(sk)?);
        lines.push(l);
    }
    for i in 0..4 {
        s.add_constraint(Constraint::Coincident {
            a: ends[i].1,
            b: ends[(i + 1) % 4].0,
        })
        .map_err(sk)?;
    }
    s.add_constraint(Constraint::Horizontal { line: lines[0] })
        .map_err(sk)?;
    s.add_constraint(Constraint::Horizontal { line: lines[2] })
        .map_err(sk)?;
    s.add_constraint(Constraint::Vertical { line: lines[1] })
        .map_err(sk)?;
    s.add_constraint(Constraint::Vertical { line: lines[3] })
        .map_err(sk)?;
    let c = [ends[0].0, ends[1].0, ends[2].0, ends[3].0];
    let mut dim = |s: &mut Sketch, c: Constraint, expr: &str| -> Result<(), OpError> {
        let id = s.add_constraint(c).map_err(sk)?;
        dims.push((format!("dim_{}", id.0), Value::Expr(expr.to_string())));
        Ok(())
    };
    dim(
        &mut s,
        Constraint::HorizontalDistance {
            a: c[0],
            b: c[1],
            value: w,
        },
        width,
    )?;
    dim(
        &mut s,
        Constraint::VerticalDistance {
            a: c[1],
            b: c[2],
            value: h,
        },
        height,
    )?;
    s.add_constraint(Constraint::Fixed {
        point: c[0],
        at: Point2::ORIGIN,
    })
    .map_err(sk)?;
    let mut holes = 0;
    if let Some((d, m)) = hole {
        // (corner, sign of x offset, sign of y offset)
        let spec = [
            (0, 1.0, 1.0),
            (1, -1.0, 1.0),
            (2, -1.0, -1.0),
            (3, 1.0, -1.0),
        ];
        for (k, sx, sy) in spec {
            let at = Point2::new(corners[k].x + sx * m, corners[k].y + sy * m);
            let p = s.add_point(at);
            let circle = s.add_circle(p, d / 2.0).map_err(sk)?;
            // Signed distances `b - a`, positive towards the inside of the plate.
            let (hx, hy) = if sx > 0.0 { (c[k], p) } else { (p, c[k]) };
            let (vx, vy) = if sy > 0.0 { (c[k], p) } else { (p, c[k]) };
            dim(
                &mut s,
                Constraint::HorizontalDistance {
                    a: hx,
                    b: hy,
                    value: m,
                },
                margin,
            )?;
            dim(
                &mut s,
                Constraint::VerticalDistance {
                    a: vx,
                    b: vy,
                    value: m,
                },
                margin,
            )?;
            dim(
                &mut s,
                Constraint::Diameter {
                    circle: CircularId::Circle(circle),
                    value: d,
                },
                hole_d,
            )?;
            holes += 1;
        }
    }
    let _ = s.solve();
    Ok((s, dims, holes))
}

/// Registers the `design.*` operations.
pub fn register_design_ops(r: &mut Registry) {
    crate::dressup_ops::register(r);
    crate::feature_ops::register(r);
    crate::thread_ops::register(r);
    crate::assembly::ops::register(r);
    crate::sketch_ops::register(r);
    crate::sketch_refs::register(r);
    crate::rebuild::register(r);
    // Revue doc 19, lot 9 : mesure, régions, balayage, lissage.
    crate::measure::register(r);
    crate::regions::register(r);
    crate::sweep::register(r);
    // Éléments enregistrés (lot L1, ADR-0032).
    crate::element::ops::register(r);
    // Bijouterie (doc 22, ADR-0040).
    crate::jewelry::ops::register(r);
    r.register(TypedOp::new(
        "design.extrude",
        "Extrude a sketch",
        "Creates a `design.extrude` feature: the closed loops of a sketch (circles inside \
         a contour become holes) are swept along the sketch normal. `operation` = \
         `auto` (default) joins every body the new volume touches or overlaps (face \
         contact included; the oldest keeps its name) and starts a new body when it \
         touches none — the result says which (`auto`); `new` always starts a body; \
         `join`, `cut` and `intersect` combine with a `target` body (default: the latest \
         body). The distance can be a parameter expression, so the \
         solid follows parameter changes. Face names (`design.face.list`) are derived \
         from sketch entity ids and stay stable when dimensions change.",
        Risk::Write,
        vec![
            (
                "Plate from a sketch",
                json!({"profile": "Sketch1", "distance": "thickness"}),
            ),
            (
                "Through-cut 2 mm beyond both faces",
                json!({"profile": "Slot", "distance": "thickness + 4 mm", "plane_offset": "-2 mm", "operation": "cut", "target": "Extrude1"}),
            ),
            (
                "Wall on the XZ plane, extruded towards +Y",
                json!({"profile": "Wall", "distance": 8, "plane": "XZ", "direction": "reverse", "operation": "join"}),
            ),
        ],
        |s, p: ExtrudeOpParams| {
            let name = new_name(s, p.name.clone(), "Extrude")?;
            let mut o = Object::new(EXTRUDE_KIND, name.clone());
            o = crate::feature_ops::extent_props(s, o, &p.extent, &p.distance, &p.up_to, &p.up_to_face, p.target.as_deref(), p.operation.as_deref())?;
            if let Some(d) = &p.draft {
                o = o.with("draft", expr_value(d, "draft", "deg")?);
            }
            if p.symmetric {
                o = o.with("symmetric", Value::Bool(true));
            }
            if let Some(d) = &p.direction {
                match d.trim() {
                    "normal" | "reverse" => {
                        o = o.with("direction", Value::Text(d.trim().into()));
                    }
                    other => {
                        return Err(fail(format!(
                            "unknown direction `{other}` (expected `normal` or `reverse`)"
                        )));
                    }
                }
            }
            let place = PlacementArgs {
                plane: &p.plane,
                plane_offset: &p.plane_offset,
                face: &p.face,
                body: &p.body,
            };
            let o = common_props(
                s,
                o,
                &p.profile,
                p.operation.as_deref(),
                p.target.as_deref(),
                &place,
                &p.material,
            )?;
            let o = crate::regions::region_props(s, o, &p.regions, &p.contours)?;
            add_object(s, o, format!("Extrude {}", p.profile))
        },
    ));

    r.register(TypedOp::new(
        "design.revolve",
        "Revolve a sketch",
        "Creates a `design.revolve` feature: the sketch's closed loops are swept about an \
         axis lying in the sketch plane — `X`, `Y` or a sketch line given by its entity \
         id. The profile must stay on one side of the axis (touching it is fine). Angle \
         as a number of degrees or an expression (default 360 deg).",
        Risk::Write,
        vec![
            (
                "Cylinder from a rectangle touching the Y axis",
                json!({"profile": "Section", "axis": "Y"}),
            ),
            (
                "Half revolution about a sketch line",
                json!({"profile": "Section", "axis": "E5", "angle": "180 deg"}),
            ),
        ],
        |s, p: RevolveOpParams| {
            let name = new_name(s, p.name.clone(), "Revolve")?;
            let mut o = Object::new(REVOLVE_KIND, name.clone());
            match &p.axis {
                None => {}
                Some(serde_json::Value::String(a)) => {
                    o = o.with("axis", crate::feature_ops::revolve_axis_value(s, a)?);
                }
                Some(serde_json::Value::Number(n)) => {
                    let i = n
                        .as_i64()
                        .ok_or_else(|| fail("`axis` must be an entity id"))?;
                    o = o.with("axis", Value::Int(i));
                }
                Some(_) => {
                    return Err(fail("`axis` must be `X`, `Y` or a sketch line id"));
                }
            }
            if let Some(e) = &p.axis_edge {
                let tip =
                    crate::feature_ops::target_tip(s, p.axis_body.as_deref(), "revolution axis")?;
                let built = shape(s, tip)?;
                o = crate::revolve_axis::edge_props(o, tip, &built, e)?;
            }
            if let Some(a) = &p.angle {
                o = o.with("angle", expr_value(a, "angle", "deg")?);
            }
            let place = PlacementArgs {
                plane: &p.plane,
                plane_offset: &p.plane_offset,
                face: &p.face,
                body: &p.body,
            };
            let o = common_props(
                s,
                o,
                &p.profile,
                p.operation.as_deref(),
                p.target.as_deref(),
                &place,
                &p.material,
            )?;
            let o = crate::regions::region_props(s, o, &p.regions, &p.contours)?;
            add_object(s, o, format!("Revolve {}", p.profile))
        },
    ));

    r.register(TypedOp::new(
        "design.set_operation",
        "Change what a feature does",
        "Sets the operation of an extrude/revolve feature (`auto`, `new`, `join`, `cut`, \
         `intersect`) and the body it combines with (default: the latest other body). \
         Switching to `new` makes the feature start its own body; `auto` decides again \
         from the contact of its volume with the bodies before it.",
        Risk::Write,
        vec![(
            "Turn a boss into a pocket",
            json!({"feature": "Extrude2", "operation": "cut", "target": "Extrude1"}),
        )],
        |s, p: SetOperationParams| {
            let o = s.doc.resolve(&p.feature)?;
            if crate::feature::always_modifies(&o.kind) {
                return Err(fail(format!(
                    "`{}` is a {}: it always modifies its target body (no operation to set)",
                    p.feature, o.kind
                )));
            }
            if !is_design_kind(&o.kind) {
                return Err(fail(format!(
                    "`{}` is a {}, not a body feature",
                    p.feature, o.kind
                )));
            }
            let id = o.id;
            let op = parse_op(Some(&p.operation))?;
            // Étendue liée à un corps : `auto` garde une cible (lot K1).
            let target_op = if op == Operation::Auto && crate::auto_op::needs_target(o) {
                Operation::Join
            } else {
                op
            };
            let target = resolve_target(&s.doc, target_op, p.target.as_deref(), Some(id))?;
            let origin = s.origin.clone();
            let label = format!("Set operation of {}", p.feature);
            let features = &s.features;
            let auto = s.doc.group(label.clone(), origin.clone(), |doc| {
                doc.transact(label, origin.clone(), |t| {
                    t.set(id, "operation", Some(Value::Text(op.as_str().into())))?;
                    t.set(id, "target", target.map(Value::Ref))?;
                    // Un choix explicite ne fusionne que sa cible.
                    t.set(id, crate::feature::MERGE_KEY, None)
                })?;
                crate::auto_op::resolve(doc, features, id, &origin)
            })?;
            let operation = s
                .doc
                .get(id)
                .and_then(|o| operation_of(o).ok())
                .unwrap_or(op);
            Ok(FeatureCreated {
                name: p.feature.clone(),
                body: find_body(&s.doc, &p.feature)
                    .map(|b| b.name)
                    .unwrap_or_default(),
                operation: operation.as_str().into(),
                created: Vec::new(),
                auto,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.face.list",
        "List the faces of a body",
        "Lists the faces of a body (current version) or of a given feature, with their \
         persistent names, area, mean normal and centroid. Names are derived from the \
         creating feature and sketch entity ids (`Extrude1/side[2:5]`, `Extrude1/end`, \
         `Cut1/in0(Extrude1/side[2:5])`), so they survive dimension changes: store them \
         to reference faces.",
        Risk::Read,
        vec![
            ("Faces of the only body", json!({})),
            ("Faces of a body", json!({"body": "Extrude1"})),
        ],
        |s, p: ShapeSelector| {
            recompute(s);
            let id = select_feature(s, &p)?;
            let sh = shape(s, id)?;
            Ok(FaceList {
                feature: s.doc.get(id).map(|o| o.name.clone()).unwrap_or_default(),
                faces: sh.faces.iter().map(FaceInfo::from).collect(),
            })
        },
    ));

    r.register(TypedOp::new(
        "design.face.resolve",
        "Find a stored face reference",
        "Resolves a stored face name against the current shape of a body: exact name, \
         then descendants (the face was carried through join/cut/intersect), then a \
         geometric match (needs `normal` and `centroid`), else an explicit failure.",
        Risk::Read,
        vec![(
            "Bottom face of the plate",
            json!({"body": "Extrude1", "face": "Extrude1/side[2:2]"}),
        )],
        |s, p: ResolveParams| {
            recompute(s);
            let id = select_feature(
                s,
                &ShapeSelector {
                    body: p.body.clone(),
                    feature: p.feature.clone(),
                },
            )?;
            let sh = shape(s, id)?;
            let tid = parse_topo_id(&p.face).map_err(fail)?;
            let v3 = |a: [f64; 3]| kernel_api::gustave_math::Vec3::new(a[0], a[1], a[2]);
            let reference = FaceRef {
                id: tid,
                normal: p.normal.map(v3),
                centroid: p
                    .centroid
                    .map(|c| kernel_api::gustave_math::Point3::new(c[0], c[1], c[2])),
            };
            let tol = MatchTolerance {
                angle: 1e-2,
                distance: 0.5,
            };
            let r = resolve(&reference, &sh.faces, &[&sh.history], &tol);
            let faces = r
                .faces()
                .iter()
                .filter_map(|f| sh.faces.iter().find(|d| &d.id == f))
                .map(FaceInfo::from)
                .collect();
            let (kind, message) = match &r {
                Resolution::Exact(_) => ("exact", None),
                Resolution::Descendants(_) => ("descendants", None),
                Resolution::Geometric(_) => ("geometric", None),
                Resolution::Failed(m) => ("failed", Some(m.clone())),
            };
            Ok(Resolved {
                resolution: kind.into(),
                faces,
                message,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.mass_properties",
        "Mass properties",
        "Volume, area, mass, centre of mass, inertia tensor and bounding box of each body \
         (or one), from its material (default steel 7.85 g/cm³). `material` or `density` \
         override the body materials for this computation only. The polyhedral kernel \
         is exact for its facets; curved faces are approximated within 0.01 mm.",
        Risk::Read,
        vec![
            ("All bodies", json!({})),
            (
                "As aluminium",
                json!({"body": "Extrude1", "material": "aluminium-6061"}),
            ),
            ("Custom density", json!({"density": "7.9 g/cm^3"})),
        ],
        |s, p: MassParams| {
            let override_density = match (&p.material, &p.density) {
                (_, Some(d)) => Some((
                    p.material.clone().unwrap_or_else(|| "custom".into()),
                    density_value(d)?,
                )),
                (Some(m), None) => {
                    let mat = material(m).ok_or_else(|| fail(unknown_material(m)))?;
                    Some((mat.id.to_string(), mat.density()))
                }
                (None, None) => None,
            };
            let shapes = selected_bodies(s, p.body.as_deref(), true)?;
            let mut out = Vec::new();
            for (body, id, sh) in &shapes {
                let (mat, density) = match &override_density {
                    Some(o) => o.clone(),
                    None => (
                        output_text(&s.doc, *id, "material")
                            .unwrap_or_else(|| DEFAULT_MATERIAL.into()),
                        output_base(&s.doc, *id, "density").unwrap_or_else(|| g_cm3_to_base(7.85)),
                    ),
                };
                let m = &sh.unit_mass;
                let mut inertia = m.inertia;
                for row in &mut inertia {
                    for v in row.iter_mut() {
                        *v *= density;
                    }
                }
                let bypassed = crate::find_body(&s.doc, body)
                    .ok()
                    .and_then(|b| b.tip_id())
                    .map(|tip| crate::feature::bypassed_failures(&s.doc, tip))
                    .unwrap_or_default();
                out.push(BodyMass {
                    body: body.clone(),
                    feature: s.doc.get(*id).map(|o| o.name.clone()).unwrap_or_default(),
                    bypassed,
                    material: mat,
                    density_g_cm3: base_to_g_cm3(density),
                    volume_mm3: m.volume,
                    area_mm2: m.area,
                    mass_kg: m.volume * density,
                    mass_g: m.volume * density * 1e3,
                    centroid: [m.centroid.x, m.centroid.y, m.centroid.z],
                    inertia_kg_mm2: inertia,
                    bbox: [
                        [m.bbox.min.x, m.bbox.min.y, m.bbox.min.z],
                        [m.bbox.max.x, m.bbox.max.y, m.bbox.max.z],
                    ],
                });
            }
            let total_mass_kg = out.iter().map(|b| b.mass_kg).sum();
            Ok(MassResult {
                bodies: out,
                total_mass_kg,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.export",
        "Export bodies to a mesh or STEP file",
        "Writes one body or every body (merged in one file) as binary STL, ASCII STL, \
         OBJ (one group per named face), binary glTF (.glb, scaled to metres), 3MF or STEP \
         (.step/.stp: AP214 by default, `step-ap242` for AP242; one B-rep solid per body, \
         planar faces rebuilt from the named faces, holes, extruded circles and fillets of \
         straight edges written as exact cylinders, drill points, countersinks and \
         chamfers of round edges as exact cones, other curved faces as facets (counted \
         in `faceted_curved`), several bodies as an assembly; `faceted` writes \
         FACETED_BREP). In an assembly, every visible occurrence is \
         written too (bodies placed, named `<occurrence>/<body>`; STEP: one solid each \
         under the assembly product). The format is inferred from the extension when \
         `format` is omitted. Units: mm. Nothing is written during a dry run.",
        Risk::Write,
        vec![
            ("Everything to 3MF", json!({"path": "part.3mf"})),
            (
                "One body as ASCII STL",
                json!({"path": "bracket.stl", "format": "stl-ascii", "body": "Base"}),
            ),
            ("Everything to STEP AP214", json!({"path": "part.step"})),
            (
                "AP242, faceted B-rep",
                json!({"path": "part.stp", "format": "step-ap242", "faceted": true}),
            ),
        ],
        |s, p: ExportParams| {
            let format = export_format(&p)?;
            // Corps de la pièce, puis (sans `body`) les corps des occurrences visibles
            // d'un assemblage, placés dans le repère de l'assemblage.
            recompute(s);
            let occs: Vec<ObjectId> = crate::assembly::occurrences(&s.doc)
                .into_iter()
                .filter(|o| !crate::body::is_hidden(o) && s.doc.state(o.id) == ObjectState::Ok)
                .map(|o| o.id)
                .collect();
            let mut items: Vec<(String, Mesh)> = Vec::new();
            let state = p
                .setting_state
                .as_deref()
                .map(crate::jewelry::setting_state_of)
                .transpose()?;
            // Export pour la fonte : sertis ouverts et pierres dehors par défaut.
            let state = if p.for_casting {
                state.or(Some(crate::jewelry::setting::State::Open))
            } else {
                state
            };
            let mut p = p;
            if p.for_casting {
                p.exclude_stones = true;
            }
            let shrink = p.shrink_pct.unwrap_or(0.0);
            let allowance = p.finish_allowance.unwrap_or(0.0);
            // Doc 24, F-17 : un code et la plage, rédigés par l'interface.
            let range = |key: &str, max: f64, message: &str| {
                OpError::Failed(
                    Fault::new(crate::codes::JEWEL_INVALID, message)
                        .with("key", key)
                        .with("min", 0.0)
                        .with("max", max),
                )
            };
            if !(shrink.is_finite() && (0.0..=5.0).contains(&shrink)) {
                return Err(range(
                    "shrink_pct",
                    5.0,
                    "the casting shrinkage is between 0 and 5 %",
                ));
            }
            if !(allowance.is_finite() && (0.0..=0.3).contains(&allowance)) {
                return Err(range(
                    "finish_allowance",
                    0.3,
                    "the finishing allowance is between 0 and 0.3 mm",
                ));
            }
            let mut stones_left_out = Vec::new();
            if p.body.is_some() || !bodies(&s.doc).is_empty() || occs.is_empty() {
                // État imposé aux sertis : le document est copié, ses sertis basculés,
                // la copie recalculée ; la pièce elle-même ne change pas.
                let original = state.map(|st| {
                    let mut copy = crate::jewelry::with_setting_state(&s.doc, st);
                    // La surépaisseur de finition couvre déjà la reprise des griffes et
                    // des parois ouvertes : elles ne la cumulent pas (doc 24, F-11).
                    if p.for_casting && allowance > 0.0 {
                        crate::jewelry::reduce_open_allowance(&mut copy, allowance);
                    }
                    std::mem::replace(&mut s.doc, copy)
                });
                let picked = selected_bodies(s, p.body.as_deref(), false);
                let picked = picked.map(|list| {
                    list.into_iter()
                        .filter(|(b, id, _)| {
                            let stone = p.exclude_stones
                                && s.doc
                                    .get(*id)
                                    .is_some_and(|o| o.kind == crate::jewelry::GEM_KIND);
                            if stone {
                                stones_left_out.push(b.clone());
                            }
                            !stone
                        })
                        .map(|(b, _, sh)| (b, sh.solid.mesh().clone()))
                        .collect::<Vec<_>>()
                });
                if let Some(doc) = original {
                    s.doc = doc;
                }
                items.extend(picked?);
                if items.is_empty() && !stones_left_out.is_empty() {
                    return Err(fail("only stones were selected: nothing left to export"));
                }
            }
            if p.body.is_none() {
                for id in occs {
                    let Some(o) = s.doc.get(id) else { continue };
                    let data = crate::assembly::component_of(&s.doc, id).map_err(fail)?;
                    let pose = crate::assembly::occurrence_pose(o).map_err(fail)?;
                    for (b, m) in data.world_meshes(&pose) {
                        items.push((format!("{}/{b}", o.name), m));
                    }
                }
            }
            // Contrôle de la fonte (doc 24, F-07) : l'export suit `design.casting.check`,
            // sur les mêmes corps et dans le même état des sertis.
            if p.for_casting && !p.force {
                let preset = p.casting_preset.as_deref().unwrap_or("standard");
                let t = crate::jewelry::casting::preset(preset)
                    .ok_or_else(|| fail(format!("unknown casting preset `{preset}`")))?;
                let c = crate::jewelry::casting::casting_check(s, p.body.as_deref(), state, t);
                if let Some(first) = c.issues.iter().find(|i| i.severity == "error") {
                    let mut f = Fault::new(
                        crate::codes::CASTING_BLOCKED,
                        format!(
                            "{} error(s) before casting, first: {}; run design.casting.check                              (or `force`)",
                            c.errors, first.message
                        ),
                    )
                    .with("errors", c.errors as i64)
                    .with("kind", first.kind.as_str());
                    if let Some(b) = &first.body {
                        f = f.with("body", b.as_str());
                    }
                    if let Some(d) = &first.detail {
                        f = f.with("detail", d.as_str());
                    }
                    if let Some(x) = &first.feature {
                        f = f.with("feature", x.as_str());
                    }
                    if let Some(x) = &first.other {
                        f = f.with("other", x.as_str());
                    }
                    for (k, v) in &first.values {
                        f = f.with(k, *v);
                    }
                    return Err(OpError::Failed(f));
                }
            }
            // Un corps ouvert ou en plusieurs morceaux est refusé par le fondeur (doc 23,
            // A-01) ; vaut aussi pour les occurrences d'un assemblage.
            if p.for_casting && !p.force {
                for (b, m) in &items {
                    let closed = m.edge_stats().is_closed_manifold();
                    let shells = crate::jewelry::inspect::shells(m).len();
                    if !closed || shells > 1 {
                        return Err(OpError::Failed(
                            Fault::new(
                                crate::codes::CASTING_BLOCKED,
                                if closed {
                                    format!(
                                        "`{b}` has {shells} separate pieces (a floating bead?): \
                                         a caster refuses it; run design.casting.check"
                                    )
                                } else {
                                    format!(
                                        "`{b}` is not a closed solid: a caster refuses it; run \
                                         design.casting.check"
                                    )
                                },
                            )
                            .with("body", b.as_str())
                            .with("shells", shells as i64)
                            .with("closed", closed),
                        ));
                    }
                }
            }
            // Surépaisseur puis retrait, autour du centre de l'ensemble (doc 23, A-06).
            let k = crate::jewelry::casting::shrink_scale(shrink);
            if allowance > 0.0 || shrink > 0.0 {
                let mut all = Mesh::default();
                for (_, m) in &items {
                    all.append(m);
                }
                let bb = all.bbox();
                let c = kernel_api::gustave_math::Point3::new(
                    0.5 * (bb.min.x + bb.max.x),
                    0.5 * (bb.min.y + bb.max.y),
                    0.5 * (bb.min.z + bb.max.z),
                );
                // L'intérieur de l'anneau (sa taille) et les sièges des pierres ne
                // bougent pas (doc 24, F-11).
                let keep = crate::jewelry::casting::allowance_keep(s);
                for (_, m) in &mut items {
                    let grown = crate::jewelry::casting::grow_except(m, allowance, &keep);
                    *m = crate::jewelry::casting::scale_about(&grown, c, k);
                }
            }
            let mut mesh = Mesh::default();
            for (_, m) in &items {
                mesh.append(m);
            }
            let name = match &p.body {
                Some(b) => b.clone(),
                None => s.doc.meta.title.clone(),
            };
            let name = if name.trim().is_empty() {
                "part".to_string()
            } else {
                name
            };
            let (bytes, brep_faces) = if format.starts_with("step") {
                let solids: Vec<ExportSolid<'_>> = items
                    .iter()
                    .map(|(b, m)| ExportSolid {
                        name: b,
                        mesh: m,
                        colour: None,
                    })
                    .collect();
                let file_name = std::path::Path::new(&p.path)
                    .file_name()
                    .map_or_else(|| p.path.clone(), |f| f.to_string_lossy().to_string());
                let opts = StepOptions {
                    schema: if format == "step-ap242" {
                        Schema::Ap242
                    } else {
                        Schema::Ap214
                    },
                    brep: if p.faceted {
                        BrepKind::Faceted
                    } else {
                        BrepKind::Advanced
                    },
                    file_name,
                    product_name: name.clone(),
                    originating_system: "Gustave Poncelet".into(),
                    // Cylindres exacts (R-605, ADR-0022) ; le reste en facettes, compté.
                    analytic_surfaces: !p.faceted,
                    ..StepOptions::default()
                };
                let (text, stats) = write_step(&solids, &opts).map_err(fail)?;
                (text.into_bytes(), Some(stats))
            } else {
                (write_mesh(&mesh, &name, format)?, None)
            };
            if !s.dry_run {
                std::fs::write(&p.path, &bytes).map_err(|e| fail(format!("{}: {e}", p.path)))?;
            }
            Ok(ExportResult {
                path: p.path.clone(),
                format: format.into(),
                bytes: bytes.len(),
                triangles: mesh.triangle_count(),
                bodies: items.iter().map(|(b, _)| b.clone()).collect(),
                setting_state: state.map(|st| st.id().to_string()),
                stones_left_out,
                shrink_scale: (shrink > 0.0).then_some(k),
                finish_allowance: (allowance > 0.0).then_some(allowance),
                volume_mm3: p.for_casting.then(|| mesh.volume().abs()),
                brep_faces: brep_faces.map(|s| s.faces),
                cylindrical_faces: brep_faces.map(|s| s.cylindrical_faces),
                conical_faces: brep_faces.map(|s| s.conical_faces),
                faceted_curved: brep_faces.map(|s| s.faceted_curved),
                cosmetic_threads: Some(cosmetic_threads(&s.doc)).filter(|n| *n > 0),
            })
        },
    ));

    r.register(TypedOp::new(
        "design.import",
        "Import a STEP or mesh file as bodies",
        "Reads a STEP file (.step/.stp, AP203/AP214/AP242) or a mesh file (.stl, .obj, .3mf, \
         .glb, .gltf) and creates one non-parametric body (`design.import` object) per \
         placed solid. STEP: planar faces are kept exactly, cylindrical, conical, spherical, \
         toroidal and B-spline faces are tessellated within `tolerance` (mm, default 0.01); \
         units are converted to mm and assembly instances are placed. Meshes: one body per \
         STL file, OBJ object, 3MF build item or glTF mesh instance; identical vertices are \
         merged, adjacent coplanar triangles form one planar face; 3MF and glTF units are \
         converted, STL and OBJ are read in `unit` (default mm); a part that is not a \
         closed solid is skipped with the reason. The geometry is stored in the document \
         (the file is no longer needed). Imported bodies can be cut, joined or intersected \
         by later features.",
        Risk::Write,
        vec![
            ("Import a part", json!({"path": "bracket.step"})),
            (
                "Import as aluminium, finer tessellation",
                json!({"path": "housing.stp", "name": "Housing", "tolerance": 0.002, "material": "aluminium-6061"}),
            ),
            ("Import a mesh", json!({"path": "bracket.3mf"})),
            (
                "STL drawn in inches, as PLA",
                json!({"path": "knob.stl", "unit": "in", "material": "pla"}),
            ),
        ],
        |s, p: ImportParams| {
            // Dans un assemblage, un import serait une fonction hors composants, ignorée
            // par les interférences : on insère le fichier comme composant (revue doc 19,
            // lot H1, R-1506).
            if !crate::assembly::occurrences(&s.doc).is_empty() {
                return Err(OpError::Failed(
                    Fault::new(
                        crate::codes::IMPORT_IN_ASSEMBLY,
                        "the document is an assembly: insert the file as a component with \
                         design.occurrence.insert (STEP and mesh files are accepted)",
                    )
                    .with("path", p.path.as_str()),
                ));
            }
            let format = match &p.format {
                Some(f) => f.trim().to_ascii_lowercase(),
                None => std::path::Path::new(&p.path)
                    .extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default(),
            };
            let format = match format.as_str() {
                "step" | "stp" | "p21" => "step",
                "stl" => "stl",
                "obj" => "obj",
                "3mf" => "3mf",
                "glb" | "gltf" => "gltf",
                _ => {
                    return Err(OpError::Failed(
                        Fault::new(
                            crate::codes::IMPORT_UNKNOWN_FORMAT,
                            format!(
                                "unknown import format `{format}` (expected .step/.stp, .stl, \
                                 .obj, .3mf, .glb or .gltf)"
                            ),
                        )
                        .with("path", p.path.as_str())
                        .with("format", format.as_str()),
                    ));
                }
            };
            // Erreurs de lecture codées (ADR-0021 ; revue doc 19, lot H1, R-1505) :
            // l'interface dit « fichier STL illisible » au lieu d'un message générique.
            let unreadable = |reason: &str, detail: String| {
                OpError::Failed(
                    Fault::new(
                        crate::codes::IMPORT_UNREADABLE,
                        format!("{}: {detail}", p.path),
                    )
                    .with("path", p.path.as_str())
                    .with("format", format)
                    .with("reason", reason)
                    .with("detail", detail),
                )
            };
            check_material(&p.material)?;
            let tolerance = p.tolerance.unwrap_or(0.01);
            if !(tolerance.is_finite() && tolerance > 0.0) {
                return Err(fail("`tolerance` must be a positive length in mm"));
            }
            let bytes = std::fs::read(&p.path).map_err(|e| {
                let reason = if e.kind() == std::io::ErrorKind::NotFound {
                    "missing"
                } else {
                    "read"
                };
                unreadable(reason, e.to_string())
            })?;
            let read = if format == "step" {
                if p.unit.is_some() {
                    return Err(fail("`unit` is only for STL and OBJ files (STEP carries its unit)"));
                }
                read_step_solids(&bytes, tolerance)
                    .map_err(|e| unreadable("invalid", e.to_string()))?
            } else {
                read_mesh_solids(&p.path, &bytes, format, p.unit.as_deref())
                    .map_err(|e| unreadable("invalid", e.to_string()))?
            };
            let no_solid = |reasons: Vec<String>| {
                OpError::Failed(
                    Fault::new(
                        crate::codes::IMPORT_NO_SOLID,
                        format!(
                            "{}: no closed solid could be imported ({})",
                            p.path,
                            reasons.join("; ")
                        ),
                    )
                    .with("path", p.path.as_str())
                    .with("format", format)
                    .with("skipped", reasons),
                )
            };
            let mut skipped = read.skipped;
            let mut objects = Vec::new();
            let mut bodies_out = Vec::new();
            let mut taken: Vec<String> = Vec::new();
            if read.solids.is_empty() {
                return Err(no_solid(
                    skipped
                        .iter()
                        .chain(read.issues.iter())
                        .take(5)
                        .cloned()
                        .collect(),
                ));
            }
            let several = read.solids.len() + skipped.len() > 1;
            // Un seul solide sans nom donné : nom du fichier, quel que soit le format
            // (revue doc 19, lot H1, R-1501 : un STEP prenait le nom de son produit,
            // « Extrusion12 ») ; plusieurs solides : noms de leurs produits.
            let stem = std::path::Path::new(&p.path)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            for sol in read.solids {
                let wanted = match (&p.name, several) {
                    (Some(n), false) => n.clone(),
                    (Some(n), true) => format!("{n}1"),
                    (None, false) if !stem.trim().is_empty() => stem.clone(),
                    (None, _) => sol.name.clone(),
                };
                if let Some(n) = &p.name
                    && !several
                    && s.doc.by_name(n).is_some()
                {
                    return Err(fail(format!("an object named `{n}` already exists")));
                }
                let name = crate::import::object_name(&s.doc, &wanted, &taken);
                taken.push(name.clone());
                // Les noms de face suivent le nom de l'objet (`<objet>/imported[i]`).
                let mesh = match &sol.mesh {
                    SolidMesh::Ready(m) => m.clone(),
                    SolidMesh::Part(part, scale) => {
                        match crate::import::mesh_from_part(part, *scale, &name) {
                            Ok(m) => m,
                            Err(e) => {
                                skipped.push(format!("{}: {e}", sol.name));
                                taken.pop();
                                continue;
                            }
                        }
                    }
                };
                let mut o = Object::new(crate::import::IMPORT_KIND, name.clone())
                    .with("mesh", Value::Json(crate::import::mesh_to_json(&mesh)))
                    .with("source", Value::Text(p.path.clone()))
                    .with("source_format", Value::Text(format.into()))
                    .with("product", Value::Text(sol.name.clone()))
                    .with("operation", Value::Text(Operation::New.as_str().into()));
                if !sol.occurrence.is_empty() {
                    o = o.with("occurrence", Value::Text(sol.occurrence.clone()));
                }
                if let Some(m) = &p.material {
                    o = o.with("material", Value::Text(m.clone()));
                }
                bodies_out.push(ImportedBody {
                    name,
                    product: sol.name.clone(),
                    occurrence: sol.occurrence.clone(),
                    faces: if matches!(sol.mesh, SolidMesh::Ready(_)) {
                        sol.faces
                    } else {
                        mesh.faces.len()
                    },
                    triangles: mesh.triangle_count(),
                    volume_mm3: mesh.volume(),
                });
                objects.push(o);
            }
            if objects.is_empty() {
                return Err(no_solid(skipped.iter().take(5).cloned().collect()));
            }
            let rep = ReadSummary {
                schemas: read.schemas,
                length_unit_mm: read.length_unit_mm,
                unsupported: read.unsupported,
                issues: read.issues,
            };
            let created: Vec<Created> = objects.iter().map(Created::object).collect();
            let origin = s.origin.clone();
            let label = format!("Import {}", p.path);
            s.doc.transact(label, origin, |t| {
                for o in objects {
                    t.add(o)?;
                }
                Ok::<(), DocError>(())
            })?;
            recompute(s);
            Ok(ImportResult {
                path: p.path.clone(),
                schemas: rep.schemas,
                length_unit_mm: rep.length_unit_mm,
                bodies: bodies_out,
                skipped,
                unsupported: rep.unsupported,
                issues: rep.issues,
                created,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.check",
        "Check the part or the assembly",
        "Recomputes and checks every body (or one): closed, 2-manifold and consistently \
         oriented boundary; also lists design features and sketches in error with their \
         messages, and checks the recorded threads (see design.thread.check). In an \
         assembly, also checks the mates (conflicting, redundant, to repair), the \
         interferences between visible occurrences and the part files of the components. \
         With `pair` ([external, internal]), the male / female pairing is checked too. \
         `ok` is false if anything is wrong.",
        Risk::Read,
        vec![
            ("Whole part", json!({})),
            (
                "Part and a pairing",
                json!({"pair": ["Thread2", "Thread1"]}),
            ),
        ],
        |s, p: CheckParams| {
            recompute(s);
            let errors: Vec<(String, gustave_document::Fault)> = s
                .doc
                .objects()
                .filter_map(|o| match s.doc.state(o.id) {
                    ObjectState::Error(m) | ObjectState::Blocked(m) => Some((o.name.clone(), m)),
                    _ => None,
                })
                .collect();
            let list = match &p.body {
                Some(b) => vec![find_body(&s.doc, b).map_err(fail)?],
                None => bodies(&s.doc),
            };
            let mut out = Vec::new();
            for b in list {
                let Some(id) = b.tip_id() else { continue };
                if !matches!(s.doc.state(id), ObjectState::Ok) {
                    continue; // reported in `errors`
                }
                let sh = shape(s, id)?;
                let v = &sh.validity;
                out.push(BodyCheck {
                    body: b.name.clone(),
                    feature: b.tip.clone(),
                    closed: v.closed,
                    manifold: v.manifold,
                    oriented: v.oriented,
                    valid: v.is_valid(),
                    issues: v.issues.clone(),
                    triangles: sh.solid.mesh().triangle_count(),
                });
            }
            let threads = crate::thread_ops::thread_checks(&s.doc, &[]).map_err(fail)?;
            let threads_ok = threads.iter().all(|t| {
                t.issues
                    .iter()
                    .all(|i| i.severity != crate::threads::check::Severity::Error)
            });
            let assembly = crate::assembly::assembly_status(&s.doc).problems;
            // Assemblage (revue doc 19, R-707) : interférences et fichiers des pièces.
            let occurrences = crate::assembly::occurrences(&s.doc).len();
            let interferences = if occurrences > 1 && p.body.is_none() {
                crate::assembly::interferences(
                    &s.doc,
                    &crate::assembly::InterferenceOptions {
                        visible_only: true,
                        ..crate::assembly::InterferenceOptions::default()
                    },
                )
                .map(|r| r.interferences)
                .unwrap_or_default()
                .into_iter()
                .filter(|i| !i.threaded)
                .collect()
            } else {
                Vec::new()
            };
            let missing_parts = crate::assembly::missing_parts(&s.doc);
            // Appariement choisi dans Vérifier : même verdict que design.thread.check
            // (revue doc 19, lot H2, R-1552).
            let pairing = match p.pair.as_slice() {
                [] => None,
                [ext, int] if !ext.trim().is_empty() && !int.trim().is_empty() => {
                    Some(PairingCheck {
                        external: ext.clone(),
                        internal: int.clone(),
                        verdict: crate::thread_ops::thread_pairing(&s.doc, ext.trim(), int.trim())
                            .map_err(fail)?,
                    })
                }
                _ => None,
            };
            let pairing_ok = pairing
                .as_ref()
                .is_none_or(|c| c.verdict.verdict != crate::threads::PairingVerdict::Error);
            Ok(CheckResult {
                ok: errors.is_empty()
                    && out.iter().all(|b| b.valid)
                    && threads_ok
                    && assembly.is_empty()
                    && interferences.is_empty()
                    && missing_parts.is_empty()
                    && pairing_ok,
                bodies: out,
                errors,
                threads,
                assembly,
                occurrences,
                interferences,
                missing_parts,
                pairing,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.profile.check",
        "Can this sketch be extruded?",
        "Explains whether a sketch makes valid profiles and why not: solver failure or \
         over-constraint, open loops (with the location of the loose end), branching \
         points, self-intersections, holes crossing the contour. Lists the profiles \
         found with their loops (sketch entity ids) and areas.",
        Risk::Read,
        vec![("Check a sketch", json!({"sketch": "Sketch1"}))],
        |s, p: ProfileCheckParams| {
            recompute(s);
            let id = sketch_id(s, &p.sketch)?;
            let mut issues = Vec::new();
            let status = output_text(&s.doc, id, "status").unwrap_or_default();
            let status_code = output_text(&s.doc, id, "status_code").unwrap_or_default();
            let over = status_code == "over_constrained";
            if let ObjectState::Error(m) = s.doc.state(id) {
                issues.push(m.prefixed("the sketch cannot be solved: "));
                return Ok(ProfileCheck {
                    ok: false,
                    status: "error".into(),
                    status_code: "error".into(),
                    profiles: Vec::new(),
                    issues,
                    advice: "remove or change the conflicting constraints (sketch.status \
                             lists them), then check again"
                        .into(),
                });
            }
            if over {
                issues.push(
                    gustave_document::Fault::new(
                        gustave_document::codes::SKETCH_OVER_CONSTRAINED,
                        format!("the sketch is {status}"),
                    )
                    .with("sketch", p.sketch.as_str()),
                );
            }
            let solved: Sketch = match s.doc.outputs(id).and_then(|o| o.get("solved")) {
                Some(Value::Json(j)) => serde_json::from_value(j.clone()).map_err(fail)?,
                _ => return Err(fail("the sketch has no solution (suppressed?)")),
            };
            let d = diagnose(&solved, SketchPlane::XY.frame(0.0));
            issues.extend(d.issues.iter().cloned());
            let ok = issues.is_empty() && !d.profiles.is_empty();
            let advice = if ok {
                "the sketch can be extruded or revolved".to_string()
            } else if d.has_issue(crate::codes::PROFILE_FREE_CURVE) {
                "delete the curves connected to no contour, or make them construction \
                 geometry"
                    .to_string()
            } else if d.has_issue(crate::codes::PROFILE_REGIONS_AVAILABLE) {
                "the curves bound several regions: choose the ones to extrude or revolve \
                 (property `regions`, names from design.profile.regions)"
                    .to_string()
            } else if d.has_issue(crate::codes::PROFILE_OPEN) {
                "close the loop: add the missing segment or a Coincident constraint between \
                 the loose ends"
                    .to_string()
            } else if d.has_issue(crate::codes::PROFILE_BRANCHING) {
                "split the sketch so that each point joins exactly two curves, or mark the \
                 extra lines as construction"
                    .to_string()
            } else if over {
                "remove the redundant constraints listed in the status".to_string()
            } else {
                "fix the problems listed in `issues`".to_string()
            };
            Ok(ProfileCheck {
                ok,
                status,
                status_code,
                profiles: d.summaries(),
                issues,
                advice,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.material.set",
        "Set the material of a body",
        "Sets the material (see design.material.list) or a custom density of a whole \
         body: stored on its first feature, overrides on later features are removed so \
         that every version inherits it. Affects mass properties.",
        Risk::Write,
        vec![
            (
                "Aluminium",
                json!({"body": "Extrude1", "material": "aluminium-6061"}),
            ),
            (
                "Custom density",
                json!({"body": "Extrude1", "density": "7.9 g/cm^3"}),
            ),
        ],
        |s, p: MaterialSetParams| {
            let b = find_body(&s.doc, &p.body).map_err(fail)?;
            let root = s
                .doc
                .by_name(&b.features[0])
                .map(|o| o.id)
                .ok_or_else(|| fail("body feature not found"))?;
            let later: Vec<ObjectId> = b.features[1..]
                .iter()
                .filter_map(|n| s.doc.by_name(n).map(|o| o.id))
                .collect();
            let (mat_value, density_value_opt, mat_id, density) = match (&p.material, &p.density) {
                (_, Some(d)) => {
                    let dv = density_value(d)?;
                    (
                        p.material.clone(),
                        Some(Value::Quantity(Quantity::from_base(dv, Dimension::DENSITY))),
                        p.material.clone().unwrap_or_else(|| "custom".into()),
                        dv,
                    )
                }
                (Some(m), None) => {
                    let mat = material(m).ok_or_else(|| fail(unknown_material(m)))?;
                    (
                        Some(mat.id.to_string()),
                        None,
                        mat.id.to_string(),
                        mat.density(),
                    )
                }
                (None, None) => return Err(fail("pass `material` or `density`")),
            };
            let origin = s.origin.clone();
            s.doc
                .transact(format!("Set material of {}", b.name), origin, |t| {
                    t.set(root, "material", mat_value.clone().map(Value::Text))?;
                    t.set(root, "density", density_value_opt.clone())?;
                    for id in &later {
                        t.set(*id, "material", None)?;
                        t.set(*id, "density", None)?;
                    }
                    Ok::<_, DocError>(())
                })?;
            Ok(MaterialSet {
                feature: b.features[0].clone(),
                material: mat_id,
                density_g_cm3: base_to_g_cm3(density),
            })
        },
    ));

    r.register(TypedOp::new(
        "design.material.list",
        "List built-in materials",
        "Materials of the built-in table with their densities (g/cm³) and accepted \
         aliases. Use their id with design.material.set or the `material` option.",
        Risk::Read,
        vec![("List", json!({}))],
        |_s, _p: Empty| -> Result<Vec<Material>, OpError> { Ok(MATERIALS.to_vec()) },
    ));

    r.register(TypedOp::new(
        "design.visibility.set",
        "Hide or show bodies and construction geometry",
        "Hides (or shows again) objects in the 3D view: a body (named by any of its \
         features), a sketch or construction geometry. The `hidden` property is saved in \
         the document (on the first feature of a body) and the change is one undo step; \
         solids and their shape keys do not change. Objects already in the requested \
         state are left alone (nothing to undo if none changes).",
        Risk::Write,
        vec![
            (
                "Hide a body",
                json!({"objects": ["Extrude1"], "hidden": true}),
            ),
            (
                "Show a plane and a sketch",
                json!({"objects": ["Plane1", "Sketch1"], "hidden": false}),
            ),
        ],
        |s, p: VisibilityParams| {
            if p.objects.is_empty() {
                return Err(fail("give the `objects` to hide or show"));
            }
            let mut ids: Vec<ObjectId> = Vec::new();
            for n in &p.objects {
                let o = s.doc.resolve(n)?;
                let id = if is_design_kind(&o.kind) {
                    let b = find_body(&s.doc, &o.name).map_err(fail)?;
                    s.doc
                        .by_name(&b.features[0])
                        .map(|r| r.id)
                        .ok_or_else(|| fail(format!("body `{}` has no first feature", b.name)))?
                } else if o.kind == "core.parameter" {
                    return Err(fail(format!(
                        "`{n}` is a parameter: it is not shown in the 3D view"
                    )));
                } else {
                    o.id
                };
                let already = s.doc.get(id).is_some_and(crate::body::is_hidden) == p.hidden;
                if !already && !ids.contains(&id) {
                    ids.push(id);
                }
            }
            let changed: Vec<String> = ids
                .iter()
                .filter_map(|id| s.doc.get(*id).map(|o| o.name.clone()))
                .collect();
            if !ids.is_empty() {
                let label = format!(
                    "{} {}",
                    if p.hidden { "Hide" } else { "Show" },
                    changed.join(", ")
                );
                let origin = s.origin.clone();
                let value = p.hidden.then_some(Value::Bool(true));
                s.doc.transact(label, origin, |t| {
                    for id in &ids {
                        t.set(*id, crate::body::HIDDEN_KEY, value.clone())?;
                    }
                    Ok::<_, DocError>(())
                })?;
                recompute(s);
            }
            Ok(VisibilityResult {
                changed,
                hidden: p.hidden,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.body.list",
        "List bodies",
        "Bodies of the part: name, current feature (tip), features in order, state, \
         volume, mass and material.",
        Risk::Read,
        vec![("List", json!({}))],
        |s, _p: Empty| {
            recompute(s);
            let out: Vec<BodyInfo> = bodies(&s.doc)
                .into_iter()
                .map(|b| {
                    let id = b.tip_id();
                    BodyInfo {
                        volume_mm3: id.and_then(|i| output_base(&s.doc, i, "volume")),
                        mass_kg: id.and_then(|i| output_base(&s.doc, i, "mass")),
                        material: id.and_then(|i| output_text(&s.doc, i, "material")),
                        state: id.map_or_else(String::new, |i| state_text(&s.doc, i)),
                        hidden: b.hidden,
                        name: b.name,
                        tip: b.tip,
                        features: b.features,
                    }
                })
                .collect();
            Ok(out)
        },
    ));

    r.register(TypedOp::new(
        "design.profile_rebuild",
        "Rebuild profiler",
        "Recomputes the document (cold by default: shape cache cleared, everything \
         re-evaluated) and lists objects by evaluation time with their share, plus \
         advice on the costly ones. Independent features are evaluated in parallel, so \
         `total_ms` can be smaller than the sum.",
        Risk::Read,
        vec![
            ("Cold rebuild", json!({})),
            ("Only what changed", json!({"cold": false})),
        ],
        |s, p: RebuildParams| {
            if p.cold {
                ShapeCache::global().clear();
                s.doc.mark_all_dirty();
            }
            let report = s.doc.recompute(&s.features);
            let sum: f64 = report
                .timings_us
                .iter()
                .map(|(_, us)| *us as f64 / 1e3)
                .sum();
            let mut features: Vec<FeatureTime> = report
                .timings_us
                .iter()
                .map(|(name, us)| {
                    let ms = *us as f64 / 1e3;
                    FeatureTime {
                        name: name.clone(),
                        kind: s
                            .doc
                            .by_name(name)
                            .map(|o| o.kind.clone())
                            .unwrap_or_default(),
                        ms,
                        share: if sum > 0.0 { ms / sum } else { 0.0 },
                    }
                })
                .collect();
            features.sort_by(|a, b| b.ms.total_cmp(&a.ms).then(a.name.cmp(&b.name)));
            let mut hints = Vec::new();
            if let Some(top) = features.first()
                && top.share > 0.5
                && top.ms > 5.0
            {
                hints.push(format!(
                    "`{}` takes {:.0}% of the rebuild ({:.1} ms)",
                    top.name,
                    top.share * 100.0,
                    top.ms
                ));
            }
            let booleans = s
                .doc
                .objects()
                .filter(|o| {
                    is_design_kind(&o.kind) && operation_of(o).is_ok_and(|op| op != Operation::New)
                })
                .count();
            if booleans >= 3 {
                hints.push(format!(
                    "{booleans} join/cut/intersect features each recompute a boolean on the \
                     whole body: draw several holes in one sketch to cut them in one feature"
                ));
            }
            if !report.errors.is_empty() {
                hints.push(format!(
                    "{} object(s) in error or blocked: see design.check",
                    report.errors.len()
                ));
            }
            Ok(RebuildProfile {
                total_ms: report.total_us as f64 / 1e3,
                features,
                hints,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.plate",
        "Parametric plate in one call",
        "Creates parameters (`<name>_width`, `<name>_height`, `<name>_thickness`, \
         `<name>_hole_d`, `<name>_hole_margin`), a fully constrained sketch (rectangle \
         with its corner at the origin and four corner holes driven by the parameters) \
         and its extrusion. Change a parameter with core.parameter.set and the plate \
         follows. Handy for demos and as a starting point.",
        Risk::Write,
        vec![
            (
                "100 × 50 × 10 plate with Ø8 holes",
                json!({"width": 100, "height": 50, "thickness": 10, "hole_diameter": 8}),
            ),
            (
                "Aluminium plate from existing parameters",
                json!({"name": "Base", "width": "= length", "height": "40 mm", "thickness": "6 mm", "material": "aluminium-6061"}),
            ),
        ],
        |s, p: PlateParams| {
            check_material(&p.material)?;
            check_plane(&p.plane)?;
            let base = match &p.name {
                Some(n) => n.clone(),
                None => {
                    let free = |n: &String| {
                        ["", "_width", "_height", "_thickness", "_sketch"]
                            .iter()
                            .all(|suffix| s.doc.by_name(&format!("{n}{suffix}")).is_none())
                    };
                    std::iter::once("Plate".to_string())
                        .chain((2..).map(|i| format!("Plate{i}")))
                        .find(free)
                        .unwrap_or_else(|| "Plate".into())
                }
            };
            let pw = format!("{base}_width");
            let ph = format!("{base}_height");
            let pt = format!("{base}_thickness");
            let pd = format!("{base}_hole_d");
            let pm = format!("{base}_hole_margin");
            let sketch_name = format!("{base}_sketch");
            let with_holes = match &p.hole_diameter {
                None => false,
                Some(serde_json::Value::Number(n)) => n.as_f64().unwrap_or(0.0) > 0.0,
                Some(_) => true,
            };
            let mut params: Vec<(String, String)> = vec![
                (pw.clone(), expr_source(&p.width, "width", "mm")?),
                (ph.clone(), expr_source(&p.height, "height", "mm")?),
                (pt.clone(), expr_source(&p.thickness, "thickness", "mm")?),
            ];
            if with_holes {
                let d = p
                    .hole_diameter
                    .as_ref()
                    .ok_or_else(|| fail("hole_diameter"))?;
                params.push((pd.clone(), expr_source(d, "hole_diameter", "mm")?));
                params.push((
                    pm.clone(),
                    match &p.hole_margin {
                        Some(m) => expr_source(m, "hole_margin", "mm")?,
                        None => format!("1.5 * {pd}"),
                    },
                ));
            }
            for n in params
                .iter()
                .map(|(n, _)| n)
                .chain([&sketch_name, &base])
            {
                if s.doc.by_name(n).is_some() {
                    return Err(fail(format!("an object named `{n}` already exists")));
                }
                if !Object::is_valid_name(n) {
                    return Err(fail(format!("`{n}` is not a valid name")));
                }
            }
            let param_objects: Vec<Object> = params
                .iter()
                .map(|(n, v)| {
                    Object::new("core.parameter", n.clone())
                        .with("value", Value::Expr(v.clone()))
                        .with("unit", Value::Text("mm".into()))
                })
                .collect();
            // Evaluate the parameters on a scratch copy to place the geometry.
            let mut scratch = s.doc.clone();
            scratch
                .transact("scratch", "plate", |t| {
                    for o in &param_objects {
                        t.add(o.clone())?;
                    }
                    Ok::<_, DocError>(())
                })
                .map_err(fail)?;
            scratch.recompute(&s.features);
            let val = |n: &str| -> Result<f64, OpError> {
                if let ObjectState::Error(m) =
                    scratch.state(scratch.by_name(n).map(|o| o.id).unwrap_or_else(ObjectId::new))
                {
                    return Err(fail(format!("{n}: {m}")));
                }
                let q = EvalContext::evaluate_in(&scratch, n).map_err(|e| fail(format!("{n}: {e}")))?;
                Ok(q.base_value())
            };
            let (w, h, t) = (val(&pw)?, val(&ph)?, val(&pt)?);
            for (n, v) in [(&pw, w), (&ph, h), (&pt, t)] {
                if !(v.is_finite() && v > 0.0) {
                    return Err(fail(format!("{n} must be positive, got {v} mm")));
                }
            }
            let hole = if with_holes {
                let (d, m) = (val(&pd)?, val(&pm)?);
                if !(d.is_finite() && d > 0.0) {
                    return Err(fail(format!("{pd} must be positive")));
                }
                if m - d / 2.0 <= 0.0 || w - 2.0 * m <= d || h - 2.0 * m <= d {
                    return Err(fail(format!(
                        "the holes (Ø{d} mm at {m} mm from the edges) do not fit in a \
                         {w} × {h} mm plate"
                    )));
                }
                Some((d, m))
            } else {
                None
            };
            let (sketch, dims, holes) = plate_sketch(w, h, hole, &pw, &ph, &pd, &pm)?;
            let mut sk = Object::new(SKETCH_KIND, sketch_name.clone()).with(
                "sketch",
                Value::Json(serde_json::to_value(&sketch).map_err(fail)?),
            );
            for (k, v) in dims {
                sk = sk.with(k, v);
            }
            let sketch_id = sk.id;
            let mut ex = Object::new(EXTRUDE_KIND, base.clone())
                .with("profile", Value::Ref(sketch_id))
                .with("distance", Value::Expr(pt.clone()))
                .with("operation", Value::Text("new".into()));
            if let Some(pl) = &p.plane {
                ex = ex.with("plane", Value::Text(pl.trim().to_ascii_uppercase()));
            }
            if let Some(m) = &p.material {
                ex = ex.with("material", Value::Text(m.clone()));
            }
            let created: Vec<Created> = param_objects
                .iter()
                .chain([&sk, &ex])
                .map(Created::object)
                .collect();
            let origin = s.origin.clone();
            s.doc.transact(format!("Plate {base}"), origin, |t| {
                for o in param_objects {
                    t.add(o)?;
                }
                t.add(sk)?;
                t.add(ex)?;
                Ok::<_, DocError>(())
            })?;
            Ok(PlateResult {
                body: base,
                sketch: sketch_name,
                parameters: params.into_iter().map(|(n, _)| n).collect(),
                holes,
                created,
            })
        },
    ));
}
