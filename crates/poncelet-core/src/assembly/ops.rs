//! Assembly operations: `design.occurrence.*`, `design.mate*`, `design.component.reload`,
//! `design.assembly.*`, `design.interference`.
//!
//! Chaque opération d'écriture est **une** étape d'annulation : création, recalcul,
//! résolution des placements et écriture des nouveaux placements sont regroupés
//! (`Document::group`). Une liaison qui rendrait l'assemblage incompatible est refusée
//! sans rien créer, avec le nom des liaisons en conflit.

use super::analysis::{AssemblyStatus, assembly_status, doc_problem, solve_document};
use super::component::{
    COMPONENT_KIND, MATE_KIND, OCCURRENCE_KIND, component_of, is_fixed, occurrence_pose,
    occurrences, snapshot_key, snapshot_part, world_bbox,
};
use super::interference::{InterferenceOptions, InterferenceReport, interferences};
use super::mate::{capture_entity, check_compatible, face_primitive, resolve_entity};
use super::pose::Pose;
use super::solver::{Constraint, MateKind, Primitive, prealign};
use crate::ops::{expr_value, fail, new_name, recompute};
use gustave_api::{Created, OpError, Registry, Risk, TypedOp};
use gustave_document::{DocError, Document, EvalContext, Object, ObjectId, ObjectState, Value};
use kernel_api::gustave_math::{BBox3, Point3, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

// ------------------------------------------------------------------ helpers

fn occurrence<'a>(doc: &'a Document, name: &str) -> Result<&'a Object, OpError> {
    let o = doc.resolve(name)?;
    if o.kind != OCCURRENCE_KIND {
        return Err(fail(format!(
            "`{name}` is a {}, not an occurrence (insert parts with design.occurrence.insert)",
            o.kind
        )));
    }
    Ok(o)
}

fn mate_object<'a>(doc: &'a Document, name: &str) -> Result<&'a Object, OpError> {
    let o = doc.resolve(name)?;
    if o.kind != MATE_KIND {
        return Err(fail(format!("`{name}` is a {}, not a mate", o.kind)));
    }
    Ok(o)
}

fn v3(a: [f64; 3]) -> Vec3 {
    Vec3::new(a[0], a[1], a[2])
}

fn arr(p: Point3) -> [f64; 3] {
    [p.x + 0.0, p.y + 0.0, p.z + 0.0]
}

/// A valid object name derived from a file stem (`plaque-v2` → `plaque_v2`).
fn name_from_stem(path: &str) -> String {
    let stem = std::path::Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut n: String = stem
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(100)
        .collect();
    if !n.chars().next().is_some_and(char::is_alphabetic) {
        n.insert_str(0, "Part");
    }
    n
}

/// Writes the moved placements (inside the caller's group) and recomputes.
fn write_placements(
    doc: &mut Document,
    features: &gustave_document::FeatureRegistry,
    moved: &[(ObjectId, Pose)],
    label: &str,
    origin: &str,
) -> Result<(), OpError> {
    if moved.is_empty() {
        return Ok(());
    }
    doc.transact(label.to_string(), origin.to_string(), |t| {
        for (id, p) in moved {
            t.set(*id, "placement", Some(Value::Json(p.to_json())))?;
        }
        Ok::<_, DocError>(())
    })?;
    doc.recompute(features);
    Ok(())
}

/// Solves the assembly of `doc` (recomputed) and writes the new placements; fails,
/// naming the conflicting mates, when they cannot all be satisfied.
pub(super) fn solve_and_write(
    doc: &mut Document,
    features: &gustave_document::FeatureRegistry,
    drag: Option<(ObjectId, Vec3, Vec3)>,
    label: &str,
    origin: &str,
    refuse_conflicts: bool,
) -> Result<Vec<String>, OpError> {
    let sol = solve_document(doc, drag);
    if refuse_conflicts && !sol.solution.converged {
        let unsatisfied: Vec<(String, f64)> = sol
            .problem
            .mates
            .iter()
            .zip(&sol.solution.residuals)
            .filter(|(_, r)| **r > super::solver::SATISFIED_TOLERANCE)
            .filter_map(|(id, r)| doc.get(*id).map(|o| (o.name.clone(), *r)))
            .collect();
        let names: Vec<String> = unsatisfied
            .iter()
            .map(|(n, r)| format!("`{n}` (residual {r:.4} mm)"))
            .collect();
        let mate_names: Vec<String> = unsatisfied.into_iter().map(|(n, _)| n).collect();
        return Err(OpError::Failed(
            gustave_document::Fault::new(
                crate::codes::MATES_OVER_CONSTRAINED,
                format!(
                    "over-constrained: the mates cannot all be satisfied — {}; change the \
                     offset or the references, or delete one of them",
                    names.join(", ")
                ),
            )
            .with("mates", names)
            .with("mate_names", mate_names),
        ));
    }
    let moved_names = sol
        .moved
        .iter()
        .filter_map(|(id, _)| doc.get(*id).map(|o| o.name.clone()))
        .collect();
    write_placements(doc, features, &sol.moved, label, origin)?;
    Ok(moved_names)
}

#[derive(Deserialize, JsonSchema, Default)]
struct RotateArg {
    /// Rotation axis (world direction).
    axis: [f64; 3],
    /// Angle in degrees.
    angle: f64,
    /// A point of the axis (default: centre of the occurrence).
    #[serde(default)]
    point: Option<[f64; 3]>,
}

/// Placement from `placement` / `translate` / `rotate`, starting from `base`.
fn placement_from(
    base: Pose,
    center: Point3,
    placement: &Option<serde_json::Value>,
    translate: &Option<[f64; 3]>,
    rot: &Option<RotateArg>,
) -> Result<Pose, OpError> {
    let mut pose = match placement {
        Some(j) => Pose::from_json(j).ok_or_else(|| {
            fail("`placement` must be {\"origin\": [x, y, z], \"x\": [..], \"y\": [..]} with orthogonal axes")
        })?,
        None => base,
    };
    if let Some(r) = rot {
        let axis = v3(r.axis)
            .normalized()
            .ok_or_else(|| fail("`rotate.axis` must be a non-zero vector"))?;
        if !r.angle.is_finite() {
            return Err(fail("`rotate.angle` must be a number of degrees"));
        }
        let c = r.point.map_or_else(
            || pose.apply_point(center),
            |p| Point3::new(p[0], p[1], p[2]),
        );
        pose = pose.moved(Vec3::ZERO, axis * r.angle.to_radians(), c);
    }
    if let Some(t) = translate {
        pose = pose.moved(v3(*t), Vec3::ZERO, Point3::ORIGIN);
    }
    Ok(pose)
}

fn assembly_bbox(doc: &Document) -> BBox3 {
    let mut b = BBox3::EMPTY;
    for o in occurrences(doc) {
        if let (Ok(d), Ok(p)) = (component_of(doc, o.id), occurrence_pose(o)) {
            b = b.union(world_bbox(&d, &p));
        }
    }
    b
}

// ------------------------------------------------------------------ parameters

#[derive(Deserialize, JsonSchema)]
struct InsertParams {
    /// Part file (`.gustave` or `.gustaveproj`) to insert by reference. Optional when
    /// `component` names a component already in the assembly.
    #[serde(default)]
    path: Option<String>,
    /// Existing component to instantiate again (instead of `path`).
    #[serde(default)]
    component: Option<String>,
    /// Occurrence name (default: component name + number).
    #[serde(default)]
    name: Option<String>,
    /// Fixed in space (default: `true` for the first occurrence of the assembly).
    #[serde(default)]
    fixed: Option<bool>,
    /// Placement `{"origin": [x, y, z], "x": [..], "y": [..]}` (default: beside the
    /// existing occurrences, along +X).
    #[serde(default)]
    placement: Option<serde_json::Value>,
    /// Translation applied to the placement (mm).
    #[serde(default)]
    translate: Option<[f64; 3]>,
    /// Rotation applied to the placement.
    #[serde(default)]
    rotate: Option<RotateArg>,
}

#[derive(Serialize, JsonSchema)]
struct InsertResult {
    /// Occurrence created.
    occurrence: String,
    /// Its component.
    component: String,
    /// `true` when an existing component was reused (several occurrences of a part).
    reused_component: bool,
    /// Fixed in space.
    fixed: bool,
    /// Bodies of the part.
    bodies: usize,
    /// Placement.
    placement: serde_json::Value,
    /// Objects created by the call.
    created: Vec<Created>,
}

#[derive(Deserialize, JsonSchema, Clone)]
struct MateSide {
    /// Occurrence.
    occurrence: String,
    /// Face of the part, by persistent name (e.g. `Plate/end`, `Hole1/rev[1:4]`).
    #[serde(default)]
    face: Option<String>,
    /// Datum of the part: construction plane / axis / point, `Hole1.frame`,
    /// `Hole1.hole_axes[0]`, `Thread1.thread_axis`.
    #[serde(default)]
    datum: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct MateParams {
    /// Mate name (default `Mate1`, `Mate2`…).
    #[serde(default)]
    name: Option<String>,
    /// `fixed`, `revolute` (pivot), `slider`, `ball`, `planar` (plane on plane),
    /// `coaxial` — French names accepted (`pivot`, `glissiere`, `rotule`, `plan`).
    mate: String,
    /// First side.
    first: MateSide,
    /// Second side.
    second: MateSide,
    /// Planar: distance between the planes (default 0); revolute: axial offset. A
    /// number (mm) or an expression.
    #[serde(default)]
    offset: Option<serde_json::Value>,
    /// Planar: aligned normals (default: opposed, face against face). Axes: opposed
    /// directions (default: chosen from the current placements).
    #[serde(default)]
    flip: Option<bool>,
    /// Screw mate: lead per turn (mm, number or expression); default: read from the
    /// threads of the two references (lot L2, ADR-0033).
    #[serde(default)]
    pitch: Option<serde_json::Value>,
}

#[derive(Serialize, JsonSchema)]
struct MateResult {
    /// Mate name.
    name: String,
    /// Kind.
    mate: String,
    /// Occurrences moved by the solve.
    moved: Vec<String>,
    /// Remaining degrees of freedom of the two occurrences.
    dof: Vec<(String, usize)>,
    /// Assembly status after the call.
    status: String,
    /// Warnings (redundant mate, thread pairing…).
    warnings: Vec<String>,
    /// Thread pairing verdict when the mate links two threads.
    #[serde(skip_serializing_if = "Option::is_none")]
    thread_pairing: Option<serde_json::Value>,
    /// Objects created by the call.
    created: Vec<Created>,
}

#[derive(Deserialize, JsonSchema)]
struct MateSetParams {
    /// Mate to change.
    mate: String,
    /// New offset (number in mm or expression).
    #[serde(default)]
    offset: Option<serde_json::Value>,
    /// New flip.
    #[serde(default)]
    flip: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
struct MoveParams {
    /// Occurrence to move.
    occurrence: String,
    /// New placement `{"origin", "x", "y"}`.
    #[serde(default)]
    placement: Option<serde_json::Value>,
    /// Translation (mm).
    #[serde(default)]
    translate: Option<[f64; 3]>,
    /// Rotation.
    #[serde(default)]
    rotate: Option<RotateArg>,
}

#[derive(Deserialize, JsonSchema)]
struct DragParams {
    /// Occurrence dragged (must not be fixed).
    occurrence: String,
    /// Grabbed point, world coordinates (mm).
    grab: [f64; 3],
    /// Where the grabbed point should go, world coordinates (mm).
    target: [f64; 3],
}

#[derive(Serialize, JsonSchema)]
struct MoveResult {
    /// Occurrence asked for.
    occurrence: String,
    /// Its placement after the solve.
    placement: serde_json::Value,
    /// Every occurrence moved.
    moved: Vec<String>,
    /// Where the grabbed point ended (drag).
    #[serde(skip_serializing_if = "Option::is_none")]
    grabbed_at: Option<[f64; 3]>,
}

#[derive(Deserialize, JsonSchema)]
struct FixParams {
    /// Occurrences.
    occurrences: Vec<String>,
    /// Fix (`true`) or free (`false`).
    fixed: bool,
}

#[derive(Serialize, JsonSchema)]
struct FixResult {
    /// Occurrences changed.
    changed: Vec<String>,
    /// New state.
    fixed: bool,
}

#[derive(Deserialize, JsonSchema, Default)]
struct Empty {}

#[derive(Serialize, JsonSchema)]
struct SolveResult {
    /// Occurrences moved.
    moved: Vec<String>,
    /// Every mate is satisfied.
    converged: bool,
    /// Iterations of the solver.
    iterations: usize,
    /// Assembly state after the solve.
    status: AssemblyStatus,
}

#[derive(Deserialize, JsonSchema)]
struct ReloadParams {
    /// Only this component (default: every component).
    #[serde(default)]
    component: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct ReloadResult {
    /// Components whose part changed.
    reloaded: Vec<String>,
    /// Components whose part did not change.
    unchanged: Vec<String>,
    /// Components that could not be read (kept as they were).
    errors: Vec<(String, String)>,
    /// Occurrences moved by the solve.
    moved: Vec<String>,
    /// Mates needing repair after the reload.
    needs_repair: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
struct InterferenceParams {
    /// Only these occurrences (default: all).
    #[serde(default)]
    occurrences: Vec<String>,
    /// Contact tolerance (mm, default 0.01): thinner overlaps count as contact.
    #[serde(default)]
    tolerance: Option<f64>,
    /// Skip hidden occurrences.
    #[serde(default)]
    visible_only: bool,
}

#[derive(Deserialize, JsonSchema)]
struct EntitiesParams {
    /// Occurrence.
    occurrence: String,
}

#[derive(Serialize, JsonSchema)]
struct EntityInfo {
    /// Persistent name (face) or datum name.
    name: String,
    /// `face` or `datum`.
    select: String,
    /// `plane`, `axis`, `point` (or `other` for a face that is neither planar nor
    /// cylindrical).
    kind: String,
    /// Body of the part (faces).
    #[serde(skip_serializing_if = "Option::is_none")]
    body: Option<String>,
    /// Point (world, mm).
    #[serde(skip_serializing_if = "Option::is_none")]
    point: Option<[f64; 3]>,
    /// Normal or direction (world).
    #[serde(skip_serializing_if = "Option::is_none")]
    direction: Option<[f64; 3]>,
}

#[derive(Serialize, JsonSchema)]
struct EntitiesResult {
    /// Occurrence.
    occurrence: String,
    /// Faces and datums usable by mates.
    entities: Vec<EntityInfo>,
}

// ------------------------------------------------------------------ registration

fn evaluate_offset(doc: &Document, v: &Value) -> Result<f64, OpError> {
    match v {
        Value::Quantity(q) => Ok(q.base_value()),
        Value::Expr(e) => EvalContext::evaluate_in(doc, e)
            .map(|q| q.base_value())
            .map_err(|m| fail(format!("`offset`: {m}"))),
        _ => Ok(0.0),
    }
}

/// Registers the assembly operations.
pub(crate) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.occurrence.insert",
        "Insert a part in the assembly",
        "Inserts a part file (`.gustave` / `.gustaveproj`) by reference: a \
         `design.component` keeps the path and a frozen copy of the part (bodies with \
         their persistent face names, construction geometry, hole frames and axes, thread \
         axes and recorded threads), and a `design.occurrence` places it. Inserting the \
         same path again (or `component`) adds another occurrence of the same component. \
         The first occurrence of an assembly is fixed by default; others are placed beside \
         the existing ones. Sub-assemblies are not supported yet.",
        Risk::Write,
        vec![
            ("Insert a part", json!({"path": "plate.gustave"})),
            (
                "Second occurrence, moved",
                json!({"component": "plate", "translate": [0, 0, 40]}),
            ),
        ],
        |s, p: InsertParams| {
            recompute(s);
            let (comp_obj, reused) = match (&p.component, &p.path) {
                (Some(c), _) => {
                    let o = s.doc.resolve(c)?;
                    if o.kind != COMPONENT_KIND {
                        return Err(fail(format!("`{c}` is a {}, not a component", o.kind)));
                    }
                    (None, Some(o.id))
                }
                (None, Some(path)) => {
                    let existing = s.doc.objects().find(|o| {
                        o.kind == COMPONENT_KIND
                            && matches!(o.props.get("path"), Some(Value::Text(t)) if t == path)
                    });
                    match existing {
                        Some(o) => (None, Some(o.id)),
                        None => {
                            // Fichier absent : code stable, message court (R-708).
                            if !std::path::Path::new(path).is_file() {
                                return Err(OpError::Failed(
                                    gustave_document::Fault::new(
                                        crate::codes::PART_NOT_FOUND,
                                        format!("part file not found: {path}"),
                                    )
                                    .with("path", path.as_str()),
                                ));
                            }
                            let snapshot =
                                super::component::snapshot_part_coded(std::path::Path::new(path))
                                    .map_err(OpError::Failed)?;
                            let base = name_from_stem(path);
                            let name = if s.doc.by_name(&base).is_none() {
                                base
                            } else {
                                s.doc.unique_name(&format!("{base}_"))
                            };
                            let o = Object::new(COMPONENT_KIND, name)
                                .with("path", Value::Text(path.clone()))
                                .with("snapshot", Value::Json(snapshot));
                            (Some(o), None)
                        }
                    }
                }
                (None, None) => {
                    return Err(fail(
                        "give the `path` of a part file (or an existing `component`)",
                    ));
                }
            };
            let comp_name = match (&comp_obj, reused) {
                (Some(o), _) => o.name.clone(),
                (None, Some(id)) => s.doc.get(id).map(|o| o.name.clone()).unwrap_or_default(),
                _ => String::new(),
            };
            let data = match (&comp_obj, reused) {
                (Some(o), _) => super::component::component_data(o, None).map_err(fail)?,
                (None, Some(id)) => component_of(&s.doc, id).map_err(fail)?,
                _ => return Err(fail("no component")),
            };
            let name = new_name(s, p.name.clone(), &comp_name)?;
            let first = occurrences(&s.doc).is_empty();
            let fixed = p.fixed.unwrap_or(first);
            // Placement par défaut : à droite des occurrences existantes (10 mm d'écart).
            let base = if first || p.placement.is_some() {
                Pose::IDENTITY
            } else {
                let all = assembly_bbox(&s.doc);
                let x = if all.is_empty() || data.bbox.is_empty() {
                    0.0
                } else {
                    all.max.x + 10.0 - data.bbox.min.x
                };
                Pose::translation(Vec3::new(x, 0.0, 0.0))
            };
            let pose = placement_from(base, data.center(), &p.placement, &p.translate, &p.rotate)?;
            let comp_ref = comp_obj
                .as_ref()
                .map(|o| o.id)
                .or(reused)
                .ok_or_else(|| fail("no component"))?;
            let mut occ = Object::new(OCCURRENCE_KIND, name.clone())
                .with("component", Value::Ref(comp_ref))
                .with("placement", Value::Json(pose.to_json()));
            if fixed {
                occ = occ.with("fixed", Value::Bool(true));
            }
            let occ_id = occ.id;
            // L'occurrence d'abord : l'interface sélectionne le premier objet créé, et
            // c'est l'occurrence que l'on place ensuite (revue doc 19, R-708).
            let mut created = vec![Created::object(&occ)];
            if let Some(o) = &comp_obj {
                created.push(Created::object(o));
            }
            let origin = s.origin.clone();
            let features = &s.features;
            let label = format!("Insert {name}");
            s.doc.group(label.clone(), origin.clone(), |doc| {
                doc.transact(label, origin, |t| {
                    if let Some(o) = comp_obj {
                        t.add(o)?;
                    }
                    t.add(occ)
                })?;
                doc.recompute(features);
                match doc.state(occ_id) {
                    ObjectState::Error(m) | ObjectState::Blocked(m) => Err(fail(m)),
                    _ => Ok(()),
                }
            })?;
            Ok(InsertResult {
                occurrence: name,
                component: comp_name,
                reused_component: reused.is_some(),
                fixed,
                bodies: data.bodies.len(),
                placement: pose.to_json(),
                created,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.mate",
        "Add a mate between two occurrences",
        "Creates a `design.mate` between two occurrences and solves the placements \
         (moving the occurrences as little as possible; fixed occurrences never move). \
         Kinds: `fixed` (rigid, relative placement captured), `revolute` / pivot \
         (coincident axes and axis points, `offset` along the axis), `slider` (coincident \
         axis lines, rotation locked), `ball` (coincident points), `planar` (plane on \
         plane, opposed normals unless `flip`, `offset` = distance), `coaxial`. References \
         are persistent: a face of the part by name (a planar face is a plane, a \
         cylindrical or conical face an axis) or a datum (construction plane / axis / \
         point, `Hole1.frame`, `Hole1.hole_axes[k]`, `Thread1.thread_axis`). Refused, \
         naming the culprits, when the mates cannot all be satisfied. When both \
         references carry threads, their pairing is checked (`thread_pairing`).",
        Risk::Write,
        vec![
            (
                "Plate on plate",
                json!({"mate": "planar", "first": {"occurrence": "Base1", "face": "Base/end"}, "second": {"occurrence": "Cover1", "face": "Cover/start"}}),
            ),
            (
                "Bolt in a hole",
                json!({"mate": "coaxial", "first": {"occurrence": "Base1", "datum": "Hole1.hole_axes[0]"}, "second": {"occurrence": "Bolt1", "face": "Shank/side[1:1]"}}),
            ),
            (
                "Hinge",
                json!({"mate": "pivot", "first": {"occurrence": "Base1", "datum": "Axis1"}, "second": {"occurrence": "Lid1", "datum": "Axis1"}}),
            ),
        ],
        |s, p: MateParams| {
            recompute(s);
            let kind = MateKind::parse(&p.mate).ok_or_else(|| {
                fail(format!(
                    "unknown mate `{}` (expected fixed, revolute, slider, ball, planar, coaxial \
                     or screw)",
                    p.mate
                ))
            })?;
            let o1 = occurrence(&s.doc, &p.first.occurrence)?.clone();
            let o2 = occurrence(&s.doc, &p.second.occurrence)?.clone();
            if o1.id == o2.id {
                return Err(fail("a mate links two different occurrences"));
            }
            for o in [&o1, &o2] {
                if let ObjectState::Error(m) | ObjectState::Blocked(m) = s.doc.state(o.id) {
                    return Err(fail(format!("occurrence `{}` is in error: {m}", o.name)));
                }
            }
            let d1 = component_of(&s.doc, o1.id).map_err(fail)?;
            let d2 = component_of(&s.doc, o2.id).map_err(fail)?;
            let mut sels = Vec::new();
            let mut prims = Vec::new();
            for (side, data) in [(&p.first, &d1), (&p.second, &d2)] {
                if side.face.is_none() && side.datum.is_none() {
                    if kind.needs().is_some() {
                        return Err(fail(format!(
                            "`{}`: give the `face` or `datum` of the part to mate",
                            side.occurrence
                        )));
                    }
                    sels.push(None);
                    prims.push(Primitive::Point {
                        point: Point3::ORIGIN,
                    });
                    continue;
                }
                let sel = capture_entity(data, side.face.as_deref(), side.datum.as_deref())
                    .map_err(fail)?;
                let e = resolve_entity(data, &sel, 0).map_err(|e| fail(e.fault("mate", None)))?;
                check_compatible(kind, &e.primitive, &e.name).map_err(fail)?;
                prims.push(e.primitive);
                sels.push(Some(sel));
            }
            let offset_value = match &p.offset {
                Some(v) if kind.uses_offset() => Some(expr_value(v, "offset", "mm")?),
                Some(_) => {
                    return Err(fail(format!(
                        "a {} mate has no `offset` (only planar, revolute and screw mates)",
                        kind.as_str()
                    )));
                }
                None => None,
            };
            let pitch_value = match &p.pitch {
                Some(v) if kind == MateKind::Screw => Some(expr_value(v, "pitch", "mm")?),
                Some(_) => {
                    return Err(fail(format!(
                        "a {} mate has no `pitch` (only screw mates)",
                        kind.as_str()
                    )));
                }
                None => None,
            };
            let mut offset_value = offset_value;
            let offset = match &offset_value {
                Some(v) => evaluate_offset(&s.doc, v)?,
                None => 0.0,
            };
            let p1 = occurrence_pose(&o1).map_err(fail)?;
            let p2 = occurrence_pose(&o2).map_err(fail)?;
            let flip = match p.flip {
                Some(f) => f,
                None => match kind {
                    MateKind::Coaxial | MateKind::Revolute | MateKind::Slider | MateKind::Screw => {
                        let a = prims[0].placed(&p1).direction().unwrap_or(Vec3::Z);
                        let b = prims[1].placed(&p2).direction().unwrap_or(Vec3::Z);
                        a.dot(b) < 0.0
                    }
                    _ => false,
                },
            };
            // Pré-alignement de l'occurrence qui bouge, puis placement relatif capturé.
            let mut dp = doc_problem(&s.doc);
            let ia = dp.occurrences.iter().position(|x| *x == o1.id);
            let ib = dp.occurrences.iter().position(|x| *x == o2.id);
            let (Some(ia), Some(ib)) = (ia, ib) else {
                return Err(fail("the occurrences are not evaluated (suppressed or below the rollback bar?)"));
            };
            dp.problem.constraints.push(Constraint {
                kind,
                bodies: [ia, ib],
                prims: [prims[0], prims[1]],
                offset,
                flip,
                relative: Pose::IDENTITY,
                pitch: 0.0,
            });
            let k = dp.problem.constraints.len() - 1;
            prealign(&mut dp.problem, k);
            let (n1, n2) = (dp.problem.bodies[ia].pose, dp.problem.bodies[ib].pose);
            let relative = n1.inverse().compose(&n2);
            // Liaison hélicoïdale : sans décalage donné, la position axiale du moment est
            // la référence (angle 0) — créer la liaison ne fait pas tourner la pièce.
            if kind == MateKind::Screw && offset_value.is_none() {
                let w1 = prims[0].placed(&n1);
                let w2 = prims[1].placed(&n2);
                let d1 = w1.direction().unwrap_or(Vec3::Z);
                let s = (w2.point() - w1.point()).dot(d1);
                offset_value = Some(Value::Quantity(gustave_units::Quantity::from_base(
                    s + 0.0,
                    gustave_units::Dimension::LENGTH,
                )));
            }
            let name = new_name(s, p.name.clone(), "Mate")?;
            let mut mate = Object::new(MATE_KIND, name.clone())
                .with("mate", Value::Text(kind.as_str().into()))
                .with("occurrence1", Value::Ref(o1.id))
                .with("occurrence2", Value::Ref(o2.id));
            for (i, sel) in sels.iter().enumerate() {
                if let Some(sel) = sel {
                    mate = mate.with(
                        format!("entity{}", i + 1),
                        Value::Json(serde_json::to_value(vec![sel]).map_err(fail)?),
                    );
                }
            }
            if let Some(v) = offset_value {
                mate = mate.with("offset", v);
            }
            if let Some(v) = pitch_value {
                mate = mate.with("pitch", v);
            }
            if flip {
                mate = mate.with("flip", Value::Bool(true));
            }
            if kind.uses_relative() {
                mate = mate.with("relative", Value::Json(relative.to_json()));
            }
            let mate_id = mate.id;
            let created = vec![Created::object(&mate)];
            let mut seeds = Vec::new();
            if n1 != p1 {
                seeds.push((o1.id, n1));
            }
            if n2 != p2 {
                seeds.push((o2.id, n2));
            }
            let origin = s.origin.clone();
            let features = &s.features;
            let label = format!("Mate {} {} – {}", kind.as_str(), o1.name, o2.name);
            let moved = s.doc.group(label.clone(), origin.clone(), |doc| {
                doc.transact(label.clone(), origin.clone(), |t| {
                    t.add(mate)?;
                    for (id, pose) in &seeds {
                        t.set(*id, "placement", Some(Value::Json(pose.to_json())))?;
                    }
                    Ok::<_, DocError>(())
                })?;
                doc.recompute(features);
                if let ObjectState::Error(m) | ObjectState::Blocked(m) = doc.state(mate_id) {
                    return Err(fail(m));
                }
                solve_and_write(doc, features, None, &label, &origin, true)
            })?;
            let mut moved = moved;
            for (id, _) in &seeds {
                if let Some(o) = s.doc.get(*id)
                    && !moved.contains(&o.name)
                {
                    moved.push(o.name.clone());
                }
            }
            let st = assembly_status(&s.doc);
            let dof = st
                .occurrences
                .iter()
                .filter(|o| o.name == o1.name || o.name == o2.name)
                .map(|o| (o.name.clone(), o.dof))
                .collect();
            let ms = st.mates.iter().find(|m| m.name == name);
            let mut warnings = Vec::new();
            if let Some(m) = ms
                && m.state != "ok"
            {
                warnings.push(m.message.clone().unwrap_or_else(|| m.state.clone()));
            }
            let thread_pairing = ms.and_then(|m| m.thread_pairing.clone());
            if let Some(tp) = &thread_pairing
                && tp.get("verdict").and_then(serde_json::Value::as_str) != Some("ok")
            {
                warnings.push(format!(
                    "thread pairing: {}",
                    tp.get("message").and_then(serde_json::Value::as_str).unwrap_or("")
                ));
            }
            Ok(MateResult {
                name,
                mate: kind.as_str().into(),
                moved,
                dof,
                status: st.status,
                warnings,
                thread_pairing,
                created,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.mate.set",
        "Change a mate",
        "Changes the `offset` and / or `flip` of a mate and solves the placements again \
         (one undo step). Refused when the mates can no longer all be satisfied.",
        Risk::Write,
        vec![("New distance", json!({"mate": "Mate1", "offset": "2 mm"}))],
        |s, p: MateSetParams| {
            recompute(s);
            let o = mate_object(&s.doc, &p.mate)?.clone();
            let kind = super::mate::mate_kind(&o).map_err(fail)?;
            let offset = match &p.offset {
                Some(v) if kind.uses_offset() => Some(expr_value(v, "offset", "mm")?),
                Some(_) => {
                    return Err(fail(format!("a {} mate has no `offset`", kind.as_str())));
                }
                None => None,
            };
            if offset.is_none() && p.flip.is_none() {
                return Err(fail("give `offset` and / or `flip`"));
            }
            let origin = s.origin.clone();
            let features = &s.features;
            let label = format!("Change {}", o.name);
            let moved = s.doc.group(label.clone(), origin.clone(), |doc| {
                doc.transact(label.clone(), origin.clone(), |t| {
                    if let Some(v) = offset {
                        t.set(o.id, "offset", Some(v))?;
                    }
                    if let Some(f) = p.flip {
                        t.set(o.id, "flip", f.then_some(Value::Bool(true)))?;
                    }
                    Ok::<_, DocError>(())
                })?;
                doc.recompute(features);
                if let ObjectState::Error(m) | ObjectState::Blocked(m) = doc.state(o.id) {
                    return Err(fail(m));
                }
                solve_and_write(doc, features, None, &label, &origin, true)
            })?;
            Ok(SolveResult {
                moved,
                converged: true,
                iterations: 0,
                status: assembly_status(&s.doc),
            })
        },
    ));

    r.register(TypedOp::new(
        "design.occurrence.move",
        "Move an occurrence",
        "Moves an occurrence (new `placement`, `translate` in mm, `rotate` about an axis \
         in degrees), then solves the mates: a constrained occurrence only keeps the part \
         of the move its remaining degrees of freedom allow, and the occurrences mated to \
         it follow. A fixed occurrence can be moved this way (the solver never moves it).",
        Risk::Write,
        vec![
            (
                "Translate",
                json!({"occurrence": "Cover1", "translate": [0, 0, 20]}),
            ),
            (
                "Quarter turn about Z",
                json!({"occurrence": "Lid1", "rotate": {"axis": [0, 0, 1], "angle": 90}}),
            ),
        ],
        |s, p: MoveParams| {
            recompute(s);
            let o = occurrence(&s.doc, &p.occurrence)?.clone();
            let data = component_of(&s.doc, o.id).map_err(fail)?;
            let base = occurrence_pose(&o).map_err(fail)?;
            let pose = placement_from(base, data.center(), &p.placement, &p.translate, &p.rotate)?;
            let origin = s.origin.clone();
            let features = &s.features;
            let label = format!("Move {}", o.name);
            let mut moved = s.doc.group(label.clone(), origin.clone(), |doc| {
                write_placements(doc, features, &[(o.id, pose)], &label, &origin)?;
                solve_and_write(doc, features, None, &label, &origin, false)
            })?;
            if pose != base && !moved.contains(&o.name) {
                moved.insert(0, o.name.clone());
            }
            let now = s
                .doc
                .get(o.id)
                .map(occurrence_pose)
                .transpose()
                .map_err(fail)?;
            Ok(MoveResult {
                occurrence: o.name.clone(),
                placement: now.unwrap_or(pose).to_json(),
                moved,
                grabbed_at: None,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.occurrence.drag",
        "Drag an occurrence within its degrees of freedom",
        "Pulls the grabbed point of a free occurrence towards a target (world \
         coordinates): the occurrence moves as far as its mates allow (a pivot turns, a \
         slider slides), then every mate is enforced exactly. Used by the interface while \
         dragging (previews, the last request wins) and once on release.",
        Risk::Write,
        vec![(
            "Turn a lid on its hinge",
            json!({"occurrence": "Lid1", "grab": [50, 0, 10], "target": [50, 20, 30]}),
        )],
        |s, p: DragParams| {
            recompute(s);
            let o = occurrence(&s.doc, &p.occurrence)?.clone();
            if is_fixed(&o) {
                return Err(fail(format!(
                    "`{}` is fixed: free it (design.occurrence.fix) to drag it",
                    o.name
                )));
            }
            let pose = occurrence_pose(&o).map_err(fail)?;
            let grab = Point3::new(p.grab[0], p.grab[1], p.grab[2]);
            let local = pose.inverse_point(grab).to_vec();
            let target = v3(p.target);
            let origin = s.origin.clone();
            let features = &s.features;
            let label = format!("Drag {}", o.name);
            let moved = s.doc.group(label.clone(), origin.clone(), |doc| {
                solve_and_write(
                    doc,
                    features,
                    Some((o.id, local, target)),
                    &label,
                    &origin,
                    false,
                )
            })?;
            let now = s
                .doc
                .get(o.id)
                .map(occurrence_pose)
                .transpose()
                .map_err(fail)?
                .unwrap_or(pose);
            Ok(MoveResult {
                occurrence: o.name.clone(),
                placement: now.to_json(),
                moved,
                grabbed_at: Some(arr(now.apply_point(Point3::ORIGIN + local))),
            })
        },
    ));

    r.register(TypedOp::new(
        "design.occurrence.fix",
        "Fix or free occurrences",
        "Fixes occurrences in space (the solver never moves them) or frees them. One undo \
         step; occurrences already in the requested state are left alone.",
        Risk::Write,
        vec![(
            "Free an occurrence",
            json!({"occurrences": ["Base1"], "fixed": false}),
        )],
        |s, p: FixParams| {
            let mut ids = Vec::new();
            let mut changed = Vec::new();
            for n in &p.occurrences {
                let o = occurrence(&s.doc, n)?;
                if is_fixed(o) != p.fixed && !ids.contains(&o.id) {
                    ids.push(o.id);
                    changed.push(o.name.clone());
                }
            }
            if !ids.is_empty() {
                let origin = s.origin.clone();
                let label = format!(
                    "{} {}",
                    if p.fixed { "Fix" } else { "Free" },
                    changed.join(", ")
                );
                s.doc.transact(label, origin, |t| {
                    for id in &ids {
                        t.set(*id, "fixed", p.fixed.then_some(Value::Bool(true)))?;
                    }
                    Ok::<_, DocError>(())
                })?;
                recompute(s);
            }
            Ok(FixResult {
                changed,
                fixed: p.fixed,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.assembly.solve",
        "Solve the assembly",
        "Solves the placements so that every mate is satisfied (after a reload, a \
         parameter change or `core.property.set` on a mate). Moves the occurrences as \
         little as possible; nothing changes (and nothing is added to the history) when \
         the assembly is already solved. Conflicting mates are reported in `status`.",
        Risk::Write,
        vec![("Solve", json!({}))],
        |s, _p: Empty| {
            recompute(s);
            let origin = s.origin.clone();
            let features = &s.features;
            let sol = solve_document(&s.doc, None);
            let label = "Solve assembly".to_string();
            let moved = s.doc.group(label.clone(), origin.clone(), |doc| {
                solve_and_write(doc, features, None, &label, &origin, false)
            })?;
            Ok(SolveResult {
                moved,
                converged: sol.solution.converged,
                iterations: sol.solution.iterations,
                status: assembly_status(&s.doc),
            })
        },
    ));

    r.register(TypedOp::new(
        "design.assembly.status",
        "Assembly state and degrees of freedom",
        "Occurrences with their remaining degrees of freedom (rotations about, \
         translations along world directions), mates with their state (`ok`, \
         `redundant`, `conflicting`, `needs repair`…), the number of degrees of freedom \
         left and the problems to fix (over-constrained mates, lost references, refused \
         thread pairings).",
        Risk::Read,
        vec![("Status", json!({}))],
        |s, _p: Empty| {
            recompute(s);
            Ok(assembly_status(&s.doc))
        },
    ));

    r.register(TypedOp::new(
        "design.component.reload",
        "Reload the parts of the assembly",
        "Reads the part files again and updates the frozen copies that changed, then \
         solves the placements (one undo step). A mate whose reference disappeared goes \
         to \"needs repair\" (see design.repair.list). Unreadable files are reported and \
         their components kept as they were.",
        Risk::Write,
        vec![
            ("Every part", json!({})),
            ("One part", json!({"component": "plate"})),
        ],
        |s, p: ReloadParams| {
            recompute(s);
            let list: Vec<Object> = s
                .doc
                .objects()
                .filter(|o| o.kind == COMPONENT_KIND)
                .filter(|o| p.component.as_ref().is_none_or(|c| &o.name == c))
                .cloned()
                .collect();
            if let Some(c) = &p.component
                && list.is_empty()
            {
                return Err(fail(format!("no component named `{c}`")));
            }
            let mut updates = Vec::new();
            let (mut reloaded, mut unchanged, mut errors) = (Vec::new(), Vec::new(), Vec::new());
            for o in &list {
                // Visserie normalisée (lot L2) : pas de fichier, rien à relire.
                if super::component::is_standard_component(o) {
                    unchanged.push(o.name.clone());
                    continue;
                }
                let Some(Value::Text(path)) = o.props.get("path") else {
                    errors.push((o.name.clone(), "no `path`".to_string()));
                    continue;
                };
                match snapshot_part(std::path::Path::new(path)) {
                    Ok(snap) => {
                        let old = match o.props.get("snapshot") {
                            Some(Value::Json(j)) => Some(snapshot_key(j)),
                            _ => None,
                        };
                        if old == Some(snapshot_key(&snap)) {
                            unchanged.push(o.name.clone());
                        } else {
                            reloaded.push(o.name.clone());
                            updates.push((o.id, snap));
                        }
                    }
                    Err(e) => errors.push((o.name.clone(), e)),
                }
            }
            if p.component.is_some() && !errors.is_empty() && reloaded.is_empty() {
                return Err(fail(errors[0].1.clone()));
            }
            let mut moved = Vec::new();
            if !updates.is_empty() {
                let origin = s.origin.clone();
                let features = &s.features;
                let label = format!("Reload {}", reloaded.join(", "));
                moved = s.doc.group(label.clone(), origin.clone(), |doc| {
                    doc.transact(label.clone(), origin.clone(), |t| {
                        for (id, snap) in updates {
                            t.set(id, "snapshot", Some(Value::Json(snap)))?;
                        }
                        Ok::<_, DocError>(())
                    })?;
                    doc.recompute(features);
                    solve_and_write(doc, features, None, &label, &origin, false)
                })?;
            }
            let needs_repair = s
                .doc
                .objects()
                .filter(|o| o.kind == MATE_KIND)
                .filter(|o| {
                    matches!(s.doc.state(o.id), ObjectState::Error(m) if crate::dressup::is_needs_repair(&m))
                })
                .map(|o| o.name.clone())
                .collect();
            Ok(ReloadResult {
                reloaded,
                unchanged,
                errors,
                moved,
                needs_repair,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.interference",
        "Detect interferences between occurrences",
        "Finds the pairs of occurrences whose bodies overlap: bounding boxes first, then \
         the exact boolean intersection of the polyhedral kernel. Reports the volume, the \
         mean thickness and the box of each intersection; overlaps thinner than \
         `tolerance` (0.01 mm by default) count as contact. A pair mated on two compatible \
         threads is marked `threaded` (the overlap of cosmetic threads is expected).",
        Risk::Read,
        vec![
            ("Whole assembly", json!({})),
            (
                "Two occurrences, 0.05 mm contact tolerance",
                json!({"occurrences": ["Base1", "Cover1"], "tolerance": 0.05}),
            ),
        ],
        |s, p: InterferenceParams| -> Result<InterferenceReport, OpError> {
            recompute(s);
            interferences(
                &s.doc,
                &InterferenceOptions {
                    only: p.occurrences,
                    tolerance: p.tolerance,
                    visible_only: p.visible_only,
                    with_meshes: false,
                },
            )
            .map_err(fail)
        },
    ));

    super::fasten::register(r);

    r.register(TypedOp::new(
        "design.occurrence.entities",
        "Faces and datums of an occurrence",
        "Lists what a mate can reference on an occurrence: faces of its part by \
         persistent name (planar faces as planes, cylindrical / conical faces as axes) and \
         datums (construction planes, axes, points, hole frames and axes, thread axes), \
         with their position in the assembly.",
        Risk::Read,
        vec![("List", json!({"occurrence": "Base1"}))],
        |s, p: EntitiesParams| {
            recompute(s);
            let o = occurrence(&s.doc, &p.occurrence)?;
            let data = component_of(&s.doc, o.id).map_err(fail)?;
            let pose = occurrence_pose(o).map_err(fail)?;
            let mut entities = Vec::new();
            let info = |prim: &Primitive| {
                let w = prim.placed(&pose);
                (
                    w.kind().to_string(),
                    Some(arr(w.point())),
                    w.direction().map(|d| [d.x + 0.0, d.y + 0.0, d.z + 0.0]),
                )
            };
            for b in &data.bodies {
                for f in &b.shape.faces {
                    let (kind, point, direction) =
                        match face_primitive(&b.shape, std::slice::from_ref(&f.id)) {
                            Ok(prim) => info(&prim),
                            Err(_) => (
                                "other".into(),
                                Some(arr(pose.apply_point(f.centroid))),
                                None,
                            ),
                        };
                    entities.push(EntityInfo {
                        name: f.id.to_string(),
                        select: "face".into(),
                        kind,
                        body: Some(b.name.clone()),
                        point,
                        direction,
                    });
                }
            }
            for d in &data.datums {
                let (kind, point, direction) = info(&d.primitive);
                entities.push(EntityInfo {
                    name: d.name.clone(),
                    select: "datum".into(),
                    kind,
                    body: None,
                    point,
                    direction,
                });
            }
            Ok(EntitiesResult {
                occurrence: o.name.clone(),
                entities,
            })
        },
    ));
}
