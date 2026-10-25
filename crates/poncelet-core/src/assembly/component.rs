//! Components (parts inserted by reference) and occurrences.
//!
//! Conception (français) : un `design.component` désigne un fichier de pièce
//! (`path`, `.gustave` ou `.gustaveproj`) et en garde une **copie figée** (`snapshot`) :
//! le maillage nommé de chaque corps (noms topologiques persistants de la pièce,
//! `Plaque/side[2:2]`…), sa densité, la géométrie de construction (plans, axes,
//! points), les sorties `frame` / `hole_axes` des perçages, `thread_axis` des filetages
//! et les filetages enregistrés (pour les contrôles d'appariement). Le recalcul ne lit
//! donc jamais de fichier : il est pur et déterministe, l'assemblage se rouvre sans les
//! pièces, et l'aperçu à blanc fonctionne. `design.component.reload` relit les fichiers
//! (une étape d'annulation) ; une référence de liaison qui disparaît alors passe
//! « à réparer ». Plusieurs occurrences partagent le même composant.

use super::pose::Pose;
use super::solver::Primitive;
use crate::body::{bodies, feature_shape};
use crate::bodyops::HOLE_KIND;
use crate::cache::{BuiltShape, StableHasher, key_from_text, key_to_text};
use crate::placement::{AXIS_KIND, Frame, PLANE_KIND, POINT_KIND, json_point, json_vec};
use crate::thread_feature::THREAD_KIND;
use crate::threads::Thread;
use gustave_document::Fault;
use gustave_document::{
    DeletePlan, Document, EvalContext, Feature, Object, ObjectId, ObjectState, Outputs, Value,
};
use gustave_units::{Dimension, Quantity};
use kernel_api::gustave_math::{BBox3, Point3, Vec3};
use kernel_api::{Kernel, Mesh, TopoHistory, TopoId};
use kernel_mesh::{MeshKernel, MeshSolid};
use schemars::JsonSchema;
use serde::Serialize;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

/// Kind of components: a part file inserted by reference (with a frozen copy).
pub const COMPONENT_KIND: &str = "design.component";
/// Kind of occurrences: a placed instance of a component.
pub const OCCURRENCE_KIND: &str = "design.occurrence";
/// Kind of mates between two occurrences.
pub const MATE_KIND: &str = "design.mate";

/// Returns `true` for the assembly kinds (components, occurrences, mates).
pub fn is_assembly_kind(kind: &str) -> bool {
    kind == COMPONENT_KIND || kind == OCCURRENCE_KIND || kind == MATE_KIND
}

/// A body of a component.
#[derive(Debug, Clone)]
pub struct ComponentBody {
    /// Body name in the part.
    pub name: String,
    /// Solid in part coordinates (faces carry the part's persistent names).
    pub shape: Arc<BuiltShape>,
    /// Density (base units).
    pub density: f64,
    /// Material id.
    pub material: String,
    /// Hidden in the part.
    pub hidden: bool,
}

/// Construction geometry or a geometric output of the part.
#[derive(Debug, Clone, PartialEq)]
pub struct PartDatum {
    /// Name (`Axis1`, `Hole1.frame`, `Hole1.hole_axes[0]`, `Thread1.thread_axis`).
    pub name: String,
    /// Feature of the part it comes from (`Hole1`).
    pub feature: String,
    /// Geometry, part coordinates.
    pub primitive: Primitive,
}

/// A thread recorded in the part (thread feature or tapped hole).
#[derive(Debug, Clone)]
pub struct PartThread {
    /// Feature of the part.
    pub feature: String,
    /// The recorded thread (its `faces` name the threaded faces).
    pub thread: Thread,
}

/// Parsed content of a component.
#[derive(Debug, Clone)]
pub struct ComponentData {
    /// Title of the part document.
    pub title: String,
    /// Bodies, in the part's order.
    pub bodies: Vec<ComponentBody>,
    /// Construction geometry and geometric outputs.
    pub datums: Vec<PartDatum>,
    /// Recorded threads.
    pub threads: Vec<PartThread>,
    /// Bounding box in part coordinates.
    pub bbox: BBox3,
    /// Hash of the snapshot.
    pub key: u64,
}

impl ComponentData {
    /// Centre of the local bounding box (rotation centre of the solver).
    pub fn center(&self) -> Point3 {
        if self.bbox.is_empty() {
            Point3::ORIGIN
        } else {
            self.bbox.center()
        }
    }

    /// Bodies moved by a placement (world meshes).
    pub fn world_meshes(&self, pose: &Pose) -> Vec<(String, Mesh)> {
        let t = pose.transform();
        self.bodies
            .iter()
            .map(|b| (b.name.clone(), b.shape.solid.mesh().transformed(&t)))
            .collect()
    }
}

// ------------------------------------------------------------------ snapshot

fn mesh_json(mesh: &Mesh) -> serde_json::Value {
    let mut v = crate::import::mesh_to_json(mesh);
    v["names"] = serde_json::Value::Array(
        mesh.faces
            .iter()
            .map(|f| serde_json::Value::String(f.to_string()))
            .collect(),
    );
    v
}

fn mesh_from(v: &serde_json::Value) -> Result<Mesh, String> {
    let mut mesh = crate::import::mesh_from_json(v, "part")?;
    let names = v
        .get("names")
        .and_then(serde_json::Value::as_array)
        .ok_or("the stored part mesh has no face names")?;
    if names.len() != mesh.faces.len() {
        return Err("the stored part mesh is unreadable (face names)".into());
    }
    mesh.faces = names
        .iter()
        .map(|n| {
            n.as_str()
                .and_then(|t| t.parse::<TopoId>().ok())
                .ok_or_else(|| format!("the stored part mesh has a bad face name: {n}"))
        })
        .collect::<Result<_, _>>()?;
    Ok(mesh)
}

fn p3(p: Point3) -> serde_json::Value {
    serde_json::json!([p.x, p.y, p.z])
}

fn datum_json(name: &str, feature: &str, prim: &Primitive) -> serde_json::Value {
    let mut v = prim.to_json();
    v["name"] = name.into();
    v["feature"] = feature.into();
    v
}

/// `true` for a `.gustaveproj` folder (text project).
fn is_project(path: &Path) -> bool {
    path.is_dir() || path.extension().is_some_and(|e| e == "gustaveproj")
}

/// Extensions of the exchange files (STEP, meshes) that can be inserted as components:
/// the file is imported into a part document in memory (revue doc 19, lot H1, R-1506).
pub const EXCHANGE_EXTENSIONS: &[&str] = &["step", "stp", "stl", "obj", "3mf", "glb", "gltf"];

/// `true` for an exchange file ([`EXCHANGE_EXTENSIONS`]).
pub fn is_exchange_file(path: &Path) -> bool {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .is_some_and(|e| EXCHANGE_EXTENSIONS.contains(&e.as_str()))
}

/// Loads a part document (`.gustave` file or `.gustaveproj` folder, or an exchange file
/// imported in memory).
pub fn load_part_document(path: &Path) -> Result<Document, String> {
    load_part_document_coded(path).map_err(|f| f.message)
}

/// [`load_part_document`] with a coded fault: `assembly.part_unreadable` for a Gustave
/// file, the fault of `design.import` (`import.*`) for an exchange file.
fn load_part_document_coded(path: &Path) -> Result<Document, Fault> {
    let shown = path.display().to_string();
    let unreadable = |e: String| {
        let message = format!("{shown}: {e}");
        Fault::new(crate::codes::PART_UNREADABLE, message)
            .with("path", shown.as_str())
            .with("detail", e)
    };
    if is_exchange_file(path) {
        // Import dans une pièce en mémoire : un STEP ou un STL inséré dans un assemblage
        // devient un composant comme une pièce Gustave (R-1506). Le nom de la pièce est
        // celui du fichier ; rien n'est écrit.
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut s = crate::session(Document::new(&stem), "assembly");
        return match crate::registry().execute(
            &mut s,
            "design.import",
            serde_json::json!({"path": shown}),
            gustave_api::ExecOptions::default(),
        ) {
            Ok(_) => Ok(s.doc),
            Err(gustave_api::OpError::Failed(f)) => Err(f),
            Err(e) => Err(unreadable(e.to_string())),
        };
    }
    if is_project(path) {
        gustave_vcs::read_project(path).map_err(|e| unreadable(e.to_string()))
    } else {
        gustave_storage::load(path).map_err(|e| unreadable(e.to_string()))
    }
}

/// Builds the frozen copy (`snapshot` property) of a part document: recomputes it with
/// the Poncelet features and records its bodies, construction geometry, hole and
/// thread outputs.
pub fn snapshot_document(mut doc: Document) -> Result<serde_json::Value, String> {
    if doc.objects().any(|o| o.kind == OCCURRENCE_KIND) {
        return Err(
            "the file is itself an assembly: sub-assemblies are not supported yet (insert \
             its parts one by one)"
                .into(),
        );
    }
    let features = crate::features();
    doc.recompute(&features);
    let mut out_bodies = Vec::new();
    for b in bodies(&doc) {
        let Some(tip) = b.tip_id() else { continue };
        let shape = match feature_shape(&mut doc, &features, tip) {
            Ok(s) => s,
            Err(e) => return Err(format!("body `{}` of the part: {e}", b.name)),
        };
        let out = doc.outputs(tip);
        let density = out
            .and_then(|o| o.get("density"))
            .and_then(Value::as_quantity)
            .map_or_else(
                || {
                    crate::material::material(crate::material::DEFAULT_MATERIAL)
                        .map_or(0.0, |m| m.density())
                },
                |q| q.base_value(),
            );
        let material = match out.and_then(|o| o.get("material")) {
            Some(Value::Text(t)) => t.clone(),
            _ => String::new(),
        };
        out_bodies.push(serde_json::json!({
            "name": b.name,
            "hidden": b.hidden,
            "material": material,
            "density": density,
            "mesh": mesh_json(shape.solid.mesh()),
        }));
    }
    if out_bodies.is_empty() {
        return Err("the part has no valid body to insert".into());
    }
    let mut datums = Vec::new();
    let mut threads = Vec::new();
    for o in doc.objects() {
        if o.suppressed || doc.is_rolled_back(o.id) || doc.state(o.id) != ObjectState::Ok {
            continue;
        }
        let Some(out) = doc.outputs(o.id) else {
            continue;
        };
        let json = |k: &str| match out.get(k) {
            Some(Value::Json(j)) => Some(j.clone()),
            _ => None,
        };
        match o.kind.as_str() {
            PLANE_KIND => {
                if let Some(f) = json("frame").as_ref().and_then(Frame::from_json) {
                    let prim = Primitive::Plane {
                        point: f.origin,
                        normal: f.normal,
                    };
                    datums.push(datum_json(&o.name, &o.name, &prim));
                }
            }
            AXIS_KIND => {
                let origin = json("origin").as_ref().and_then(json_point);
                let dir = json("direction").as_ref().and_then(json_vec);
                if let (Some(point), Some(d)) = (origin, dir.and_then(Vec3::normalized)) {
                    let prim = Primitive::Axis {
                        point,
                        direction: d,
                    };
                    datums.push(datum_json(&o.name, &o.name, &prim));
                }
            }
            POINT_KIND => {
                if let Some(point) = json("position").as_ref().and_then(json_point) {
                    datums.push(datum_json(&o.name, &o.name, &Primitive::Point { point }));
                }
            }
            HOLE_KIND => {
                if let Some(f) = json("frame").as_ref().and_then(Frame::from_json) {
                    let prim = Primitive::Plane {
                        point: f.origin,
                        normal: f.normal,
                    };
                    datums.push(datum_json(&format!("{}.frame", o.name), &o.name, &prim));
                }
                if let Some(serde_json::Value::Array(axes)) = json("hole_axes") {
                    for (k, a) in axes.iter().enumerate() {
                        let origin = a.get("origin").and_then(json_point);
                        let dir = a.get("direction").and_then(json_vec);
                        if let (Some(point), Some(d)) = (origin, dir.and_then(Vec3::normalized)) {
                            let prim = Primitive::Axis {
                                point,
                                direction: d,
                            };
                            datums.push(datum_json(
                                &format!("{}.hole_axes[{k}]", o.name),
                                &o.name,
                                &prim,
                            ));
                        }
                    }
                }
            }
            THREAD_KIND => {
                if let Some(a) = json("thread_axis") {
                    let start = a.get("start").and_then(json_point);
                    let dir = a.get("direction").and_then(json_vec);
                    if let (Some(point), Some(d)) = (start, dir.and_then(Vec3::normalized)) {
                        let prim = Primitive::Axis {
                            point,
                            direction: d,
                        };
                        datums.push(datum_json(
                            &format!("{}.thread_axis", o.name),
                            &o.name,
                            &prim,
                        ));
                    }
                }
            }
            _ => {}
        }
        if (o.kind == THREAD_KIND || o.kind == HOLE_KIND)
            && let Some(serde_json::Value::Array(list)) = json("threads")
        {
            for t in list {
                threads.push(serde_json::json!({"feature": o.name, "thread": t}));
            }
        }
    }
    Ok(serde_json::json!({
        "title": doc.meta.title,
        "bodies": out_bodies,
        "datums": datums,
        "threads": threads,
    }))
}

/// Builds the frozen copy of the part file at `path` (see [`snapshot_document`]).
pub fn snapshot_part(path: &Path) -> Result<serde_json::Value, String> {
    snapshot_document(load_part_document(path)?)
}

/// [`snapshot_part`] with a coded fault (ADR-0021; revue doc 19, lot H1, R-1505):
/// `assembly.part_unreadable` (not a readable Gustave document), `assembly.subassembly`
/// (the file is an assembly), `assembly.part_unusable` (no valid body).
pub fn snapshot_part_coded(path: &Path) -> Result<serde_json::Value, Fault> {
    let shown = path.display().to_string();
    let doc = load_part_document_coded(path)?;
    if doc.objects().any(|o| o.kind == OCCURRENCE_KIND) {
        return Err(Fault::new(
            crate::codes::SUBASSEMBLY,
            format!(
                "{shown}: the file is itself an assembly: sub-assemblies are not supported \
                 yet (insert its parts one by one)"
            ),
        )
        .with("path", shown.as_str()));
    }
    snapshot_document(doc).map_err(|e| {
        Fault::new(crate::codes::PART_UNUSABLE, format!("{shown}: {e}"))
            .with("path", shown.as_str())
            .with("detail", e)
    })
}

/// Hash of a snapshot (the `snapshot_key` output).
pub fn snapshot_key(snapshot: &serde_json::Value) -> u64 {
    let mut h = StableHasher::new();
    h.str(COMPONENT_KIND);
    crate::import::hash_json(&mut h, snapshot);
    h.finish()
}

fn parse_snapshot(v: &serde_json::Value, key: u64) -> Result<ComponentData, String> {
    let kernel = MeshKernel::new();
    let list = |k: &str| {
        v.get(k)
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let mut bodies = Vec::new();
    let mut bbox = BBox3::EMPTY;
    for b in list("bodies") {
        let name = b
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("body")
            .to_string();
        let mesh = mesh_from(
            b.get("mesh")
                .ok_or("the stored part has a body without mesh")?,
        )?;
        let history = TopoHistory {
            generated: mesh.faces.clone(),
            ..TopoHistory::default()
        };
        let solid = MeshSolid::from_mesh(mesh).map_err(|e| format!("body `{name}`: {e}"))?;
        let shape = BuiltShape::new(&kernel, solid, history)?;
        if let Ok(bb) = kernel.bbox(&shape.solid) {
            bbox = bbox.union(bb);
        }
        bodies.push(ComponentBody {
            name,
            shape: Arc::new(shape),
            density: b
                .get("density")
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0),
            material: b
                .get("material")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            hidden: b
                .get("hidden")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        });
    }
    if bodies.is_empty() {
        return Err("the stored part has no body (reload the component)".into());
    }
    let datums = list("datums")
        .iter()
        .filter_map(|d| {
            Some(PartDatum {
                name: d.get("name")?.as_str()?.to_string(),
                feature: d.get("feature")?.as_str()?.to_string(),
                primitive: Primitive::from_json(d)?,
            })
        })
        .collect();
    let threads = list("threads")
        .iter()
        .filter_map(|t| {
            Some(PartThread {
                feature: t.get("feature")?.as_str()?.to_string(),
                thread: serde_json::from_value(t.get("thread")?.clone()).ok()?,
            })
        })
        .collect();
    Ok(ComponentData {
        title: v
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        bodies,
        datums,
        threads,
        bbox,
        key,
    })
}

type DataCache = Mutex<Vec<((ObjectId, u64), Arc<ComponentData>)>>;

fn data_cache() -> &'static DataCache {
    static CACHE: OnceLock<DataCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

/// Number of parsed components kept in memory.
const DATA_CACHE_SIZE: usize = 32;

/// Parsed content of a component object (cached by object id and snapshot hash;
/// `key` is the known hash, computed when `None`).
pub fn component_data(o: &Object, key: Option<u64>) -> Result<Arc<ComponentData>, String> {
    if o.kind != COMPONENT_KIND {
        return Err(format!("`{}` is a {}, not a component", o.name, o.kind));
    }
    let snapshot = match o.props.get("snapshot") {
        Some(Value::Json(j)) => j,
        _ => {
            return Err(format!(
                "component `{}` has no stored part (reload it with design.component.reload)",
                o.name
            ));
        }
    };
    let key = key.unwrap_or_else(|| snapshot_key(snapshot));
    let cache = data_cache();
    if let Ok(list) = cache.lock()
        && let Some((_, d)) = list.iter().find(|(k, _)| *k == (o.id, key))
    {
        return Ok(d.clone());
    }
    let data = Arc::new(parse_snapshot(snapshot, key)?);
    if let Ok(mut list) = cache.lock() {
        list.retain(|(k, _)| k.0 != o.id);
        if list.len() >= DATA_CACHE_SIZE {
            list.remove(0);
        }
        list.push(((o.id, key), data.clone()));
    }
    Ok(data)
}

/// Data of the component behind a component or occurrence id, using the evaluated
/// `snapshot_key` output when available.
pub fn component_of(doc: &Document, id: ObjectId) -> Result<Arc<ComponentData>, String> {
    let o = doc.get(id).ok_or("the component no longer exists")?;
    let comp = if o.kind == OCCURRENCE_KIND {
        match o.props.get("component") {
            Some(Value::Ref(c)) => doc
                .get(*c)
                .ok_or_else(|| format!("the component of `{}` no longer exists", o.name))?,
            _ => return Err(format!("occurrence `{}` has no `component`", o.name)),
        }
    } else {
        o
    };
    let key = match doc.outputs(comp.id).and_then(|out| out.get("snapshot_key")) {
        Some(Value::Text(k)) => key_from_text(k),
        _ => None,
    };
    component_data(comp, key)
}

/// Placement of an occurrence (`placement` property; identity when absent).
pub fn occurrence_pose(o: &Object) -> Result<Pose, String> {
    match o.props.get("placement") {
        None => Ok(Pose::IDENTITY),
        Some(Value::Json(j)) => Pose::from_json(j)
            .ok_or_else(|| format!("`placement` of `{}` is not a valid rigid placement", o.name)),
        Some(other) => Err(format!(
            "`placement` must be JSON {{origin, x, y}}, got {}",
            other.type_name()
        )),
    }
}

/// `true` when the occurrence carries `fixed = true`.
pub fn is_fixed(o: &Object) -> bool {
    matches!(o.props.get("fixed"), Some(Value::Bool(true)))
}

fn bbox_json(b: &BBox3) -> serde_json::Value {
    serde_json::json!({"min": p3(b.min), "max": p3(b.max)})
}

/// World bounding box of an occurrence.
pub fn world_bbox(data: &ComponentData, pose: &Pose) -> BBox3 {
    if data.bbox.is_empty() {
        return BBox3::EMPTY;
    }
    let (a, b) = (data.bbox.min, data.bbox.max);
    BBox3::from_points((0..8).map(|i| {
        pose.apply_point(Point3::new(
            if i & 1 == 0 { a.x } else { b.x },
            if i & 2 == 0 { a.y } else { b.y },
            if i & 4 == 0 { a.z } else { b.z },
        ))
    }))
}

// ------------------------------------------------------------------ features

/// Evaluator of `design.component` objects. Outputs: `snapshot_key`, `title`,
/// `bodies`, `faces`, `datums` (names), `threads`, `bbox` (part coordinates), `path`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ComponentFeature;

impl Feature for ComponentFeature {
    fn kind(&self) -> &'static str {
        COMPONENT_KIND
    }

    fn evaluate(&self, _ctx: &EvalContext<'_>, o: &Object) -> Result<Outputs, Fault> {
        let data = component_data(o, None)?;
        let mut out = Outputs::new();
        out.insert("snapshot_key".into(), Value::Text(key_to_text(data.key)));
        out.insert("title".into(), Value::Text(data.title.clone()));
        out.insert("bodies".into(), Value::Int(data.bodies.len() as i64));
        out.insert(
            "faces".into(),
            Value::Int(data.bodies.iter().map(|b| b.shape.faces.len() as i64).sum()),
        );
        out.insert(
            "datums".into(),
            Value::List(
                data.datums
                    .iter()
                    .map(|d| Value::Text(d.name.clone()))
                    .collect(),
            ),
        );
        out.insert("threads".into(), Value::Int(data.threads.len() as i64));
        out.insert("bbox".into(), Value::Json(bbox_json(&data.bbox)));
        if let Some(Value::Text(p)) = o.props.get("path") {
            out.insert("path".into(), Value::Text(p.clone()));
        }
        Ok(out)
    }

    fn before_delete(&self, doc: &Document, o: &Object, plan: &mut DeletePlan) {
        // Supprimer un composant supprime ses occurrences (et, par elles, leurs liaisons).
        for u in doc.dependants(o.id) {
            if doc.get(u).is_some_and(|x| x.kind == OCCURRENCE_KIND) {
                plan.also_remove(u);
            }
        }
    }
}

/// Evaluator of `design.occurrence` objects. Outputs: `transform` (placement JSON),
/// `component`, `bodies`, `bbox` (world), `center` (local rotation centre), `volume`,
/// `mass`, `fixed`.
#[derive(Debug, Clone, Copy, Default)]
pub struct OccurrenceFeature;

impl Feature for OccurrenceFeature {
    fn kind(&self) -> &'static str {
        OCCURRENCE_KIND
    }

    fn evaluate(&self, ctx: &EvalContext<'_>, o: &Object) -> Result<Outputs, Fault> {
        let comp = match o.props.get("component") {
            Some(Value::Ref(id)) => ctx
                .doc()
                .get(*id)
                .ok_or("the component of this occurrence no longer exists")?,
            Some(other) => {
                return Err(format!(
                    "`component` must reference a component, got {}",
                    other.type_name()
                )
                .into());
            }
            None => return Err("missing `component`".into()),
        };
        let key = match ctx.output(comp.id, "snapshot_key") {
            Some(Value::Text(k)) => key_from_text(k),
            _ => None,
        };
        let data = component_data(comp, key)?;
        let pose = occurrence_pose(o)?;
        let mut volume = 0.0;
        let mut mass = 0.0;
        for b in &data.bodies {
            volume += b.shape.unit_mass.volume;
            mass += b.shape.unit_mass.volume * b.density;
        }
        let mut out = Outputs::new();
        out.insert("transform".into(), Value::Json(pose.to_json()));
        out.insert("component".into(), Value::Text(comp.name.clone()));
        out.insert("bodies".into(), Value::Int(data.bodies.len() as i64));
        out.insert(
            "bbox".into(),
            Value::Json(bbox_json(&world_bbox(&data, &pose))),
        );
        out.insert("center".into(), Value::Json(p3(data.center())));
        out.insert(
            "volume".into(),
            Value::Quantity(Quantity::from_base(volume, Dimension::VOLUME)),
        );
        out.insert(
            "mass".into(),
            Value::Quantity(Quantity::from_base(mass, Dimension::MASS)),
        );
        out.insert("fixed".into(), Value::Bool(is_fixed(o)));
        Ok(out)
    }

    fn before_delete(&self, doc: &Document, o: &Object, plan: &mut DeletePlan) {
        // Les liaisons d'une occurrence supprimée n'ont plus de sens : supprimées avec.
        for u in doc.dependants(o.id) {
            if doc.get(u).is_some_and(|x| x.kind == MATE_KIND) {
                plan.also_remove(u);
            }
        }
    }
}

/// A component whose part file cannot be found any more (revue doc 19, R-707): the
/// frozen copy still works, but the part can no longer be reloaded nor opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct MissingPart {
    /// Component name.
    pub component: String,
    /// Stored path of its part file.
    pub path: String,
}

/// Components of the assembly whose part file is missing (paths relative to the
/// current folder, as for `design.occurrence.insert` and `design.component.reload`).
pub fn missing_parts(doc: &Document) -> Vec<MissingPart> {
    doc.objects()
        .filter(|o| o.kind == COMPONENT_KIND && !o.suppressed && !doc.is_rolled_back(o.id))
        .filter_map(|o| match o.props.get("path") {
            Some(Value::Text(p)) if !Path::new(p).is_file() => Some(MissingPart {
                component: o.name.clone(),
                path: p.clone(),
            }),
            _ => None,
        })
        .collect()
}

/// Occurrences of the document in order (not suppressed, not rolled back).
pub fn occurrences(doc: &Document) -> Vec<&Object> {
    doc.objects()
        .filter(|o| o.kind == OCCURRENCE_KIND && !o.suppressed && !doc.is_rolled_back(o.id))
        .collect()
}
