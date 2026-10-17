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
//! - `operation` (`text`: `new` default, `join`, `cut`, `intersect`) and `target`
//!   (`ref` to the previous feature of the body, required unless `new`);
//! - `material` (`text`, see [`crate::MATERIALS`]) or `density` (density expression,
//!   e.g. `7.9 g/cm^3`); inherited from the target when absent, steel by default.
//!
//! `design.extrude`: `distance` (length expression), `symmetric` (`bool`), `direction`
//! (`normal` default or `reverse`).
//! `design.revolve`: `axis` (`X`, `Y` or a sketch line entity id such as `E5` or `5`),
//! `angle` (angle expression, default `360 deg`).

use crate::cache::{BuiltShape, ShapeCache, StableHasher, key_from_text, key_to_text};
use crate::material::{DEFAULT_MATERIAL, material, unknown_material};
use crate::profile::{SketchCurves, SketchPlane, diagnose_curves, sketch_curves, snapped_line};
use gustave_document::{EvalContext, Feature, Object, ObjectId, Outputs, Value};
use gustave_math::{Point2, Point3, Vec3};
use gustave_sketch::{EntityId, EntityKind, LineId, Sketch};
use gustave_units::{Dimension, Quantity};
use kernel_api::{Axis, BooleanKind, ExtrudeParams, Kernel, KernelError, Profile, RevolveParams};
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
        || crate::dressup::is_dressup_kind(kind)
}

/// The previous version of the body that a design feature modifies (`target` of a
/// join/cut/intersect, always for a fillet or chamfer).
pub(crate) fn chain_target(o: &Object) -> Option<ObjectId> {
    let modifies = crate::dressup::is_dressup_kind(&o.kind)
        || operation_of(o).is_ok_and(|op| op != Operation::New);
    match o.props.get("target") {
        Some(Value::Ref(id)) if modifies => Some(*id),
        _ => None,
    }
}

/// What a feature does with its tool solid.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    /// Start a new body.
    #[default]
    New,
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
            Operation::Join => Some(BooleanKind::Union),
            Operation::Cut => Some(BooleanKind::Difference),
            Operation::Intersect => Some(BooleanKind::Intersection),
        }
    }

    /// Text form stored in documents.
    pub fn as_str(self) -> &'static str {
        match self {
            Operation::New => "new",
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
            "join" | "union" | "add" => Ok(Operation::Join),
            "cut" | "difference" | "subtract" => Ok(Operation::Cut),
            "intersect" | "intersection" => Ok(Operation::Intersect),
            other => Err(format!(
                "unknown operation `{other}` (expected new, join, cut or intersect)"
            )),
        }
    }
}

impl fmt::Display for Operation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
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

fn bool_prop(o: &Object, key: &str) -> Result<bool, String> {
    match o.props.get(key) {
        None => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(other) => Err(format!(
            "`{key}` must be true or false, got {}",
            other.type_name()
        )),
    }
}

/// Reads the `operation` property.
pub fn operation_of(o: &Object) -> Result<Operation, String> {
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
/// in base units when `plain_ok` (mm for lengths).
pub(crate) fn quantity_prop(
    ctx: &EvalContext<'_>,
    o: &Object,
    key: &str,
    expected: Dimension,
    example: &str,
    plain_ok: bool,
) -> Result<Option<f64>, String> {
    let Some(raw) = o.props.get(key) else {
        return Ok(None);
    };
    let v = ctx.eval_value(raw).map_err(|e| format!("`{key}`: {e}"))?;
    let q = v.as_quantity().ok_or_else(|| {
        format!(
            "`{key}` must be {} (e.g. `{example}`), got {}",
            describe_dimension(expected),
            v.type_name()
        )
    })?;
    let d = q.dimension();
    if d != expected && !(plain_ok && d.is_none()) {
        return Err(format!(
            "`{key}` must be {} (e.g. `{example}`), got `{}`, which is {}",
            describe_dimension(expected),
            source_text(raw),
            describe_dimension(d)
        ));
    }
    let x = q.base_value();
    if !x.is_finite() {
        return Err(format!("`{key}` is not a finite number"));
    }
    Ok(Some(x))
}

/// Solved sketch used as profile.
struct SketchInput {
    name: String,
    solved: Sketch,
    curves: SketchCurves,
}

fn sketch_input(ctx: &EvalContext<'_>, o: &Object) -> Result<SketchInput, String> {
    let id = match o.props.get("profile") {
        Some(Value::Ref(id)) => *id,
        Some(Value::Text(t)) => {
            return Err(format!(
                "`profile` must be a reference to a sketch, not the text `{t}` (use the \
                 design.extrude / design.revolve operations, which store references)"
            ));
        }
        Some(other) => {
            return Err(format!(
                "`profile` must be a reference to a sketch, got {}",
                other.type_name()
            ));
        }
        None => return Err("missing `profile` (a reference to a sketch)".into()),
    };
    let sk = ctx
        .doc()
        .get(id)
        .ok_or("the profile sketch no longer exists")?;
    if sk.kind != SKETCH_KIND {
        return Err(format!(
            "profile `{}` is a {}, not a sketch",
            sk.name, sk.kind
        ));
    }
    if let Some(Value::Text(status)) = ctx.output(id, "status") {
        if status.starts_with("over-constrained") {
            return Err(format!(
                "profile `{}` is {status}; remove the redundant constraints",
                sk.name
            ));
        }
    }
    let json = match ctx.output(id, "solved") {
        Some(Value::Json(j)) => j,
        _ => {
            return Err(format!(
                "profile sketch `{}` has no solution (is it suppressed?)",
                sk.name
            ));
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
) -> Result<Option<TargetInput>, String> {
    if op == Operation::New {
        return Ok(None);
    }
    let id = match o.props.get("target") {
        Some(Value::Ref(id)) => *id,
        Some(other) => {
            return Err(format!(
                "`target` must be a reference to a body feature, got {}",
                other.type_name()
            ));
        }
        None => {
            return Err(format!(
                "operation `{op}` needs a `target` body (set it with design.set_operation)"
            ));
        }
    };
    let t = ctx
        .doc()
        .get(id)
        .ok_or("the target body feature no longer exists")?;
    if !is_design_kind(&t.kind) {
        return Err(format!(
            "target `{}` is a {}, not a body feature",
            t.name, t.kind
        ));
    }
    let key = match ctx.output(id, "shape_key") {
        Some(Value::Text(k)) => key_from_text(k),
        _ => None,
    }
    .ok_or_else(|| format!("target `{}` has no shape (suppressed?)", t.name))?;
    let text = |k: &str| match ctx.output(id, k) {
        Some(Value::Text(s)) => Some(s.clone()),
        _ => None,
    };
    Ok(Some(TargetInput {
        id,
        name: t.name.clone(),
        key,
        body: text("body").unwrap_or_else(|| t.name.clone()),
        material: text("material"),
        density: ctx
            .output(id, "density")
            .and_then(Value::as_quantity)
            .map(|q| q.base_value()),
    }))
}

/// Kind-specific parameters.
enum Tool {
    Extrude {
        distance: f64,
        symmetric: bool,
    },
    Revolve {
        origin: Point2,
        direction: Point2,
        angle: f64,
    },
}

fn extrude_tool(ctx: &EvalContext<'_>, o: &Object) -> Result<Tool, String> {
    let distance = quantity_prop(ctx, o, "distance", Dimension::LENGTH, "10 mm", true)?
        .ok_or("missing `distance` (e.g. `10 mm` or `thickness`)")?;
    if distance.abs() < 1e-9 {
        return Err("`distance` must not be zero".into());
    }
    let symmetric = bool_prop(o, "symmetric")?;
    let reverse = match text_prop(o, "direction")?.as_deref().map(str::trim) {
        None | Some("") | Some("normal") => false,
        Some("reverse") | Some("reversed") => true,
        Some(other) => {
            return Err(format!(
                "unknown direction `{other}` (expected `normal` or `reverse`)"
            ));
        }
    };
    Ok(Tool::Extrude {
        distance: if reverse { -distance } else { distance },
        symmetric,
    })
}

/// Parses an axis designation: `X`, `Y`, `E12` or `12`.
fn axis_entity(text: &str) -> Option<u32> {
    let t = text.trim();
    t.strip_prefix(['E', 'e']).unwrap_or(t).parse().ok()
}

fn revolve_tool(ctx: &EvalContext<'_>, o: &Object, sketch: &SketchInput) -> Result<Tool, String> {
    let angle = quantity_prop(ctx, o, "angle", Dimension::ANGLE, "360 deg", false)?
        .unwrap_or(std::f64::consts::TAU);
    if angle.abs() < 1e-9 {
        return Err("`angle` must not be zero".into());
    }
    if angle.abs() > std::f64::consts::TAU + 1e-9 {
        return Err("`angle` must not exceed a full turn (360 deg)".into());
    }
    let axis = match o.props.get("axis") {
        None => "Y".to_string(),
        Some(Value::Text(t)) => t.clone(),
        Some(Value::Int(i)) => i.to_string(),
        Some(other) => {
            return Err(format!(
                "`axis` must be `X`, `Y` or a sketch line id, got {}",
                other.type_name()
            ));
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
                ));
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
        origin,
        direction,
        angle,
    })
}

/// Placement of the sketch.
fn placement(ctx: &EvalContext<'_>, o: &Object) -> Result<(SketchPlane, f64), String> {
    let plane = text_prop(o, "plane")?.map_or(Ok(SketchPlane::XY), |t| t.parse::<SketchPlane>())?;
    let offset =
        quantity_prop(ctx, o, "plane_offset", Dimension::LENGTH, "5 mm", true)?.unwrap_or(0.0);
    Ok((plane, offset))
}

/// Material id (or `custom`) and density (kg/mm³) of a feature.
pub(crate) fn material_of(
    ctx: &EvalContext<'_>,
    o: &Object,
    target: Option<&TargetInput>,
) -> Result<(String, f64), String> {
    if let Some(d) = quantity_prop(ctx, o, "density", Dimension::DENSITY, "7.85 g/cm^3", false)? {
        if d <= 0.0 {
            return Err("`density` must be positive".into());
        }
        let name = text_prop(o, "material")?.unwrap_or_else(|| "custom".into());
        return Ok((name, d));
    }
    if let Some(m) = text_prop(o, "material")? {
        let mat = material(&m).ok_or_else(|| unknown_material(&m))?;
        return Ok((mat.id.to_string(), mat.density()));
    }
    if let Some(t) = target {
        if let (Some(m), Some(d)) = (&t.material, t.density) {
            return Ok((m.clone(), d));
        }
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
        plane: SketchPlane,
        offset: f64,
    ) -> Result<(MeshSolid, kernel_api::TopoHistory), String> {
        let mut parts = Vec::with_capacity(profiles.len());
        for p in profiles {
            let op = match tool {
                Tool::Extrude {
                    distance,
                    symmetric,
                } => self.kernel.extrude(
                    p,
                    &ExtrudeParams {
                        feature: o.name.clone(),
                        distance: *distance,
                        symmetric: *symmetric,
                        direction: None,
                        draft_angle: None,
                    },
                ),
                Tool::Revolve {
                    origin,
                    direction,
                    angle,
                } => {
                    let frame = plane.frame(offset);
                    let axis = Axis::new(
                        frame.apply_point(Point3::new(origin.x, origin.y, 0.0)),
                        frame.apply_vec(Vec3::new(direction.x, direction.y, 0.0)),
                    );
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

    /// Evaluates (or fetches from the cache) the solid of a design feature.
    pub(crate) fn evaluate(
        &self,
        ctx: &EvalContext<'_>,
        o: &Object,
        depth: usize,
    ) -> Result<Evaluated, String> {
        if depth > MAX_CHAIN {
            return Err("body history is too deep to rebuild".into());
        }
        if o.kind == crate::import::IMPORT_KIND {
            return self.evaluate_import(ctx, o);
        }
        if crate::dressup::is_dressup_kind(&o.kind) {
            return self.evaluate_dressup(ctx, o, depth);
        }
        let operation = operation_of(o)?;
        let (plane, offset) = placement(ctx, o)?;
        let sketch = sketch_input(ctx, o)?;
        let tool = match o.kind.as_str() {
            EXTRUDE_KIND => extrude_tool(ctx, o)?,
            REVOLVE_KIND => revolve_tool(ctx, o, &sketch)?,
            other => return Err(format!("`{other}` is not a design feature")),
        };
        let target = target_input(ctx, o, operation)?;
        let material = material_of(ctx, o, target.as_ref())?;

        let mut h = StableHasher::new();
        h.str(&o.kind)
            .str(&o.id.to_string())
            .str(&o.name)
            .curves(&sketch.curves)
            .str(&plane.to_string())
            .f64(offset)
            .str(operation.as_str())
            .f64(self.kernel.approximation_tolerance());
        match &tool {
            Tool::Extrude {
                distance,
                symmetric,
            } => {
                h.str("extrude").f64(*distance).u64(u64::from(*symmetric));
            }
            Tool::Revolve {
                origin,
                direction,
                angle,
            } => {
                h.str("revolve")
                    .f64(origin.x)
                    .f64(origin.y)
                    .f64(direction.x)
                    .f64(direction.y)
                    .f64(*angle);
            }
        }
        h.u64(target.as_ref().map_or(0, |t| t.key));
        let key = h.finish();
        let body = target
            .as_ref()
            .map_or_else(|| o.name.clone(), |t| t.body.clone());

        if let Some(shape) = self.cache.get(o.id, key) {
            return Ok(Evaluated {
                shape,
                key,
                body,
                operation,
                material,
                cached: true,
                extra: Vec::new(),
            });
        }

        let d = diagnose_curves(&sketch.curves, plane.frame(offset));
        if !d.issues.is_empty() {
            return Err(format!(
                "profile `{}` is not a valid region: {}",
                sketch.name,
                d.issues.join("; ")
            ));
        }
        if d.profiles.is_empty() {
            return Err(format!("profile `{}` has no closed loop", sketch.name));
        }
        let (tool_solid, mut history) =
            self.tool_solid(o, &sketch, &d.profiles, &tool, plane, offset)?;
        let solid = match (operation.boolean(), &target) {
            (Some(kind), Some(t)) => {
                let base = match self.cache.get(t.id, t.key) {
                    Some(s) => s,
                    None => {
                        let tobj = ctx
                            .doc()
                            .get(t.id)
                            .ok_or("the target body feature no longer exists")?;
                        self.evaluate(ctx, tobj, depth + 1)
                            .map_err(|e| format!("rebuilding target `{}`: {e}", t.name))?
                            .shape
                    }
                };
                let r = self
                    .kernel
                    .boolean(&base.solid, &tool_solid, kind, &o.name)
                    .map_err(|e| match e {
                        KernelError::EmptyResult => match operation {
                            Operation::Cut => {
                                format!("the cut removes the whole body `{}`", t.body)
                            }
                            _ => format!("the {operation} with body `{}` leaves nothing", t.body),
                        },
                        KernelError::BooleanFailed(m) => format!(
                            "{operation} with body `{}` failed: {m} (bodies touching only \
                             along an edge or at a point are not supported; adjust a \
                             dimension slightly)",
                            t.body
                        ),
                        other => kernel_error(other),
                    })?;
                history.extend(r.history);
                r.shape
            }
            _ => tool_solid,
        };
        let built = Arc::new(BuiltShape::new(&self.kernel, solid, history)?);
        self.cache.insert(o.id, key, built.clone());
        Ok(Evaluated {
            shape: built,
            key,
            body,
            operation,
            material,
            cached: false,
            extra: Vec::new(),
        })
    }

    /// Full evaluation with outputs.
    pub(crate) fn outputs(&self, ctx: &EvalContext<'_>, o: &Object) -> Result<Outputs, String> {
        let t0 = Instant::now();
        let ev = self.evaluate(ctx, o, 0)?;
        let s = &ev.shape;
        let m = &s.unit_mass;
        let density = ev.material.1;
        let mut out = Outputs::new();
        out.insert("shape_key".into(), Value::Text(key_to_text(ev.key)));
        out.insert("body".into(), Value::Text(ev.body));
        let operation = crate::dressup::operation_label(&o.kind).unwrap_or(ev.operation.as_str());
        out.insert("operation".into(), Value::Text(operation.into()));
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

    fn evaluate(&self, ctx: &EvalContext<'_>, object: &Object) -> Result<Outputs, String> {
        self.engine.outputs(ctx, object)
    }
}

impl Feature for RevolveFeature {
    fn kind(&self) -> &'static str {
        REVOLVE_KIND
    }

    fn evaluate(&self, ctx: &EvalContext<'_>, object: &Object) -> Result<Outputs, String> {
        self.engine.outputs(ctx, object)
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
