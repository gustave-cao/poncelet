//! `design.element*` operations: save a body as an element, list a library, insert an
//! element, update an inserted element from its library.

use super::library::{self, ElementEntry};
use super::{ANCHOR_BASE, ANCHOR_ORIGIN, Anchor, ELEMENT_KIND, ElementDef, FORMAT, FROZEN_KEY};
use crate::body::find_body;
use crate::ops::{
    PlacementArgs, add_object, check_material, expr_value, fail, missing_value, parse_op,
    resolve_target, shape,
};
use gustave_api::{OpError, Registry, Risk, Session, TypedOp};
use gustave_document::{DocError, Fault, Object, ObjectId, Value};
use gustave_math::Vec3;
use kernel_api::Mesh;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::PathBuf;

#[derive(Deserialize, JsonSchema)]
struct SaveParams {
    /// Body to save (its current version): the part to add when the element is
    /// inserted.
    body: String,
    /// Name of the element (also gives its folder `<slug>.cuvpkg`).
    #[serde(default)]
    name: Option<String>,
    /// Library folder (the user's folder, or `elements/` of a project), created if
    /// needed.
    #[serde(default)]
    dir: Option<String>,
    /// Description (free text).
    #[serde(default)]
    description: Option<String>,
    /// Search keywords.
    #[serde(default)]
    keywords: Vec<String>,
    /// Another body of the part: the part to remove from the host when inserted (the
    /// clearance slot of a clip, the housing of a fastener).
    #[serde(default)]
    remove_body: Option<String>,
    /// Anchor: `base` (default: bottom of the body, centre of its bounding box, normal
    /// +Z), `origin` (origin of the part, normal +Z), or `face` with `anchor_face`.
    #[serde(default)]
    anchor: Option<String>,
    /// Planar face of the body: the anchor lies at its centre, its normal pointing
    /// into the body (posed on a face, this face lies against it).
    #[serde(default)]
    anchor_face: Option<String>,
    /// Name of the anchor (default `Base`, `Origin` or `Face`).
    #[serde(default)]
    anchor_name: Option<String>,
    /// Replace an element of the same name (its version goes up).
    #[serde(default)]
    overwrite: bool,
}

#[derive(Serialize, JsonSchema)]
struct SaveResult {
    /// Package folder (nothing is written during a dry run).
    path: String,
    /// Package id.
    id: String,
    /// Version written.
    version: String,
    /// Name of the element.
    name: String,
    /// Anchors, first one used by default.
    anchors: Vec<String>,
    /// The element has a part to remove.
    removal: bool,
    /// Volume of the part to add (mm³).
    volume_mm3: f64,
    /// Triangles of the part to add.
    triangles: usize,
    /// `true` when nothing was written (dry run).
    dry_run: bool,
}

#[derive(Deserialize, JsonSchema)]
struct ListParams {
    /// Library folders to search (missing folders are skipped).
    dirs: Vec<String>,
    /// Words that must all appear in the name, description or keywords (case and
    /// accents ignored); empty: every element.
    #[serde(default)]
    query: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct ListProblem {
    /// Package folder.
    path: String,
    /// Why it cannot be read (`element.unreadable`).
    error: Fault,
}

#[derive(Serialize, JsonSchema)]
struct ListResult {
    /// Elements found, sorted by name.
    elements: Vec<ElementEntry>,
    /// Packages that could not be read.
    problems: Vec<ListProblem>,
}

#[derive(Deserialize, JsonSchema)]
struct InsertParams {
    /// Element package folder (`…/clip.cuvpkg`, see design.element.list).
    #[serde(default)]
    element: Option<String>,
    /// Feature name (default: from the element name).
    #[serde(default)]
    name: Option<String>,
    /// Anchor of the element posed on the plane or face (default: its first anchor).
    #[serde(default)]
    anchor: Option<String>,
    /// Plane: `XY` (default), `XZ`, `YZ` or a construction plane.
    #[serde(default)]
    plane: Option<String>,
    /// Planar face of a body to pose the element on (persistent name).
    #[serde(default)]
    face: Option<String>,
    /// Body holding `face` (default: found from the face name).
    #[serde(default)]
    body: Option<String>,
    /// Position in the plane or face frame, mm or expression (default: centre of the
    /// face, origin of the plane).
    #[serde(default)]
    x: Option<serde_json::Value>,
    /// See `x`.
    #[serde(default)]
    y: Option<serde_json::Value>,
    /// Distance along the normal (mm or expression).
    #[serde(default)]
    plane_offset: Option<serde_json::Value>,
    /// Rotation about the normal (degrees or expression).
    #[serde(default)]
    angle: Option<serde_json::Value>,
    /// Turn the element over (it goes into the face instead of standing on it).
    #[serde(default)]
    flip: bool,
    /// `auto` (default: join the bodies the element touches, else a new body), `new`,
    /// `join`, `cut`, `intersect`.
    #[serde(default)]
    operation: Option<String>,
    /// Body to combine with (`join`, `cut`, `intersect`; default: the latest body).
    #[serde(default)]
    target: Option<String>,
    /// Material (see design.material.list).
    #[serde(default)]
    material: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct UpdateParams {
    /// Inserted element (`design.element` feature).
    feature: String,
    /// Package to read (default: the one it was inserted from, `source`).
    #[serde(default)]
    element: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct UpdateResult {
    /// Feature updated.
    feature: String,
    /// `true` when the geometry or the anchors changed.
    changed: bool,
    /// Version read.
    version: String,
    /// Geometry hash now frozen in the feature.
    hash: String,
}

/// Tip shape of a body for saving (a body in error: [`crate::codes::ELEMENT_NO_BODY`]).
fn body_mesh(s: &mut Session, name: &str) -> Result<(String, ObjectId, Mesh), OpError> {
    let no_body = || {
        OpError::Failed(
            Fault::new(
                crate::codes::ELEMENT_NO_BODY,
                format!("body `{name}` has no valid solid to save (is it in error?)"),
            )
            .with("body", name),
        )
    };
    let b = find_body(&s.doc, name).map_err(|_| no_body())?;
    let tip = b.tip_id().ok_or_else(no_body)?;
    let built = shape(s, tip).map_err(|_| no_body())?;
    if !built.validity.is_valid() {
        return Err(no_body());
    }
    Ok((b.name, tip, built.solid.mesh().clone()))
}

fn arr(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn anchor_of(
    s: &mut Session,
    p: &SaveParams,
    tip: ObjectId,
    mesh: &Mesh,
) -> Result<Vec<Anchor>, OpError> {
    let kind = p
        .anchor
        .as_deref()
        .map(|a| a.trim().to_ascii_lowercase())
        .unwrap_or_else(|| {
            if p.anchor_face.is_some() {
                "face".into()
            } else {
                "base".into()
            }
        });
    let origin = Anchor {
        name: ANCHOR_ORIGIN.into(),
        origin: [0.0; 3],
        x: [1.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
    };
    let first = match kind.as_str() {
        "base" => {
            let b = mesh.bbox();
            Anchor {
                name: ANCHOR_BASE.into(),
                origin: [
                    0.5 * (b.min.x + b.max.x),
                    0.5 * (b.min.y + b.max.y),
                    b.min.z,
                ],
                ..origin.clone()
            }
        }
        "origin" => origin.clone(),
        "face" => {
            let face = p
                .anchor_face
                .as_deref()
                .ok_or_else(|| missing_value("anchor_face", "missing `anchor_face`"))?;
            let built = shape(s, tip)?;
            let id: kernel_api::TopoId = face.trim().parse().map_err(fail)?;
            let ids: Vec<kernel_api::TopoId> = built
                .faces
                .iter()
                .filter(|f| f.id == id || f.id.descends_from(&id))
                .map(|f| f.id.clone())
                .collect();
            if ids.is_empty() {
                return Err(fail(format!("face `{face}` is not on body `{}`", p.body)));
            }
            let (c, n) = crate::placement::planar_faces(&built, &ids[..1]).map_err(fail)?;
            let inward = -n;
            let f = crate::placement::Frame::canonical(c, inward)
                .ok_or_else(|| fail(format!("face `{face}` has no normal")))?;
            Anchor {
                name: "Face".into(),
                origin: [c.x, c.y, c.z],
                x: arr(f.x),
                normal: arr(inward),
            }
        }
        other => {
            return Err(fail(format!(
                "unknown anchor `{other}` (expected base, origin or face)"
            )));
        }
    };
    let mut first = first;
    if let Some(n) = p
        .anchor_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        first.name = n.to_string();
    }
    let mut out = vec![first];
    if kind != "origin" && out[0].name != ANCHOR_ORIGIN {
        out.push(origin);
    }
    Ok(out)
}

fn next_version(path: &std::path::Path) -> String {
    library::read_package(path)
        .ok()
        .and_then(|d| {
            let mut parts = d.version.split('.').map(|x| x.parse::<u64>().ok());
            Some((parts.next()??, parts.next()??))
        })
        .map_or_else(
            || "1.0.0".into(),
            |(major, minor)| format!("{major}.{}.0", minor + 1),
        )
}

fn read_element(path: &str) -> Result<ElementDef, OpError> {
    library::read_package(std::path::Path::new(path)).map_err(OpError::Failed)
}

/// Registers the `design.element*` operations.
pub(crate) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.element.save",
        "Save a body as a reusable element",
        "Saves the current shape of a body in an element library folder (`dir`) as an \
         element package `<slug>.cuvpkg/` (Cuvier package layout: `cuvpkg.toml`, \
         `geometry/model.gustave`, `thumbnails/iso.png`), to insert it later in any part \
         with design.element. `remove_body` names another body: the part removed from \
         the host when the element is inserted (a clearance slot, a housing). The \
         anchor tells how the element is posed: `base` (default: bottom centre, normal \
         +Z), `origin`, or `face` (`anchor_face`, normal into the body); an `Origin` \
         anchor is always added. The package stays private (licence \
         `LicenseRef-proprietary`). Nothing is written during a dry run; the document \
         is not changed.",
        Risk::Write,
        vec![
            (
                "Save a clip in the user's library",
                json!({"body": "Clip", "name": "Clip 12", "dir": "/home/me/.config/gustave/poncelet/elements", "keywords": ["clip", "attache"]}),
            ),
            (
                "A fastener with its housing, posed by a face",
                json!({"body": "Insert", "remove_body": "Housing", "name": "Insert M3", "dir": "elements", "anchor_face": "Insert/start"}),
            ),
        ],
        |s, p: SaveParams| {
            let name = p
                .name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .ok_or_else(|| missing_value("name", "missing `name` (name of the element)"))?
                .to_string();
            let dir = p
                .dir
                .as_deref()
                .map(str::trim)
                .filter(|d| !d.is_empty())
                .ok_or_else(|| missing_value("dir", "missing `dir` (library folder)"))?;
            let dir = PathBuf::from(dir);
            let (body, tip, mesh) = body_mesh(s, &p.body)?;
            let remove = match p.remove_body.as_deref().map(str::trim).filter(|b| !b.is_empty()) {
                None => None,
                Some(r) => {
                    let (rbody, _, rmesh) = body_mesh(s, r)?;
                    if rbody == body {
                        return Err(OpError::Failed(
                            Fault::new(
                                crate::codes::ELEMENT_SAME_BODY,
                                format!(
                                    "the part to remove must be another body than `{body}`"
                                ),
                            )
                            .with("body", body.as_str()),
                        ));
                    }
                    Some(crate::mesh_to_json(&rmesh))
                }
            };
            let anchors = anchor_of(s, &p, tip, &mesh)?;
            let path = library::package_dir(&dir, &name);
            if path.exists() && !p.overwrite {
                return Err(OpError::Failed(library::exists_fault(&name, &path)));
            }
            let version = if path.exists() {
                next_version(&path)
            } else {
                "1.0.0".into()
            };
            let mut def = ElementDef {
                format: FORMAT,
                id: format!("{}/{}", library::LOCAL_NAMESPACE, library::slug(&name)),
                version: version.clone(),
                name: name.clone(),
                description: p.description.clone().unwrap_or_default(),
                keywords: p
                    .keywords
                    .iter()
                    .map(|k| k.trim().to_string())
                    .filter(|k| !k.is_empty())
                    .collect(),
                nature: "frozen".into(),
                add: crate::mesh_to_json(&mesh),
                remove,
                anchors,
                hash: String::new(),
            };
            def.hash = def.geometry_hash();
            if !s.dry_run {
                library::write_package(&dir, &def, p.overwrite).map_err(OpError::Failed)?;
            }
            Ok(SaveResult {
                path: path.display().to_string(),
                id: def.id.clone(),
                version,
                name,
                anchors: def.anchor_names(),
                removal: def.remove.is_some(),
                volume_mm3: mesh.volume(),
                triangles: mesh.triangle_count(),
                dry_run: s.dry_run,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.element.list",
        "List the saved elements of libraries",
        "Lists the element packages (`*.cuvpkg` folders) of the given library folders, \
         with their name, description, keywords, anchors, whether they remove material, \
         and their thumbnail; `query` keeps the elements whose name, description or \
         keywords contain every word (case and accents ignored). Unreadable packages \
         are listed apart with their error (`element.unreadable`).",
        Risk::Read,
        vec![(
            "Clips of the user's library",
            json!({"dirs": ["/home/me/.config/gustave/poncelet/elements"], "query": "clip"}),
        )],
        |_s, p: ListParams| {
            let dirs: Vec<PathBuf> = p.dirs.iter().map(PathBuf::from).collect();
            let (elements, problems) = library::list(&dirs, p.query.as_deref().unwrap_or(""));
            Ok(ListResult {
                elements,
                problems: problems
                    .into_iter()
                    .map(|(path, error)| ListProblem { path, error })
                    .collect(),
            })
        },
    ));

    r.register(TypedOp::new(
        "design.element",
        "Insert a saved element",
        "Inserts a saved element (package folder from design.element.list) as a \
         `design.element` feature: its anchor is posed on a plane (`plane`, default XY) \
         or on a planar face (`face`, `body`) at `x`, `y` (default: centre of the face), \
         moved by `plane_offset` along the normal, turned by `angle` about it, or \
         turned over (`flip`). `operation` = `auto` (default) joins every body the \
         element touches, else starts a new body; `new`, `join`, `cut`, `intersect` as \
         for an extrusion. An element with a part to remove first removes it from the \
         target body, then adds itself, in the same feature (one undo step). The whole \
         element is frozen in the document: it rebuilds without the library; \
         design.element.update reads the library again.",
        Risk::Write,
        vec![
            (
                "A clip on the top face of a plate",
                json!({"element": "elements/clip-12.cuvpkg", "face": "Plate/end", "x": 20, "y": 10}),
            ),
            (
                "Turned by 90° and set 2 mm lower",
                json!({"element": "elements/clip-12.cuvpkg", "face": "Plate/end", "angle": "90 deg", "plane_offset": "-2 mm"}),
            ),
            (
                "As a separate body on XY",
                json!({"element": "elements/foot.cuvpkg", "operation": "new"}),
            ),
        ],
        |s, p: InsertParams| {
            // Absent : valeur manquante désignée (code et clé), le dialogue le dit sans rouge.
            let element = p
                .element
                .as_deref()
                .map(str::trim)
                .filter(|e| !e.is_empty())
                .ok_or_else(|| missing_value("element", "missing `element` (package folder)"))?
                .to_string();
            let def = read_element(&element)?;
            def.anchor(p.anchor.as_deref()).map_err(OpError::Failed)?;
            let name = match &p.name {
                Some(n) => crate::ops::new_name(s, Some(n.clone()), "Element")?,
                None => crate::import::object_name(&s.doc, &def.name, &[]),
            };
            let op = parse_op(p.operation.as_deref())?;
            check_material(&p.material)?;
            let target_id = resolve_target(&s.doc, op, p.target.as_deref(), None)?;
            let label = format!("Insert {}", def.name);
            let mut o = Object::new(ELEMENT_KIND, name)
                .with(
                    FROZEN_KEY,
                    Value::Json(serde_json::to_value(&def).map_err(fail)?),
                )
                .with("source", Value::Text(element.clone()));
            if let Some(a) = p.anchor.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
                o = o.with("anchor", Value::Text(a.into()));
            }
            let place = PlacementArgs {
                plane: &p.plane,
                plane_offset: &p.plane_offset,
                face: &p.face,
                body: &p.body,
            };
            o = crate::feature_ops::placement_props(s, o, &place, target_id)?;
            for (key, v, unit) in [("x", &p.x, "mm"), ("y", &p.y, "mm"), ("angle", &p.angle, "deg")] {
                if let Some(v) = v {
                    o = o.with(key, expr_value(v, key, unit)?);
                }
            }
            if p.flip {
                o = o.with("flip", Value::Bool(true));
            }
            o = o.with("operation", Value::Text(op.as_str().into()));
            if let Some(t) = target_id {
                o = o.with("target", Value::Ref(t));
            }
            if let Some(m) = &p.material {
                o = o.with("material", Value::Text(m.clone()));
            }
            add_object(s, o, label)
        },
    ));

    r.register(TypedOp::new(
        "design.element.update",
        "Update an inserted element from its library",
        "Reads the element package again (by default the one the feature was inserted \
         from) and freezes its new geometry and anchors in the `design.element` feature \
         (one undo step); its placement and operation are kept. Fails with \
         `element.unreadable` when the package is missing or damaged — the feature \
         keeps its frozen element.",
        Risk::Write,
        vec![(
            "Take the new version of a clip",
            json!({"feature": "Clip_12"}),
        )],
        |s, p: UpdateParams| {
            let o = s.doc.resolve(&p.feature)?;
            if o.kind != ELEMENT_KIND {
                return Err(fail(format!(
                    "`{}` is a {}, not an inserted element",
                    p.feature, o.kind
                )));
            }
            let id = o.id;
            let old = super::element_def(o).ok();
            let source = match (&p.element, o.props.get("source")) {
                (Some(e), _) => e.clone(),
                (None, Some(Value::Text(t))) => t.clone(),
                _ => {
                    return Err(missing_value(
                        "element",
                        "the feature does not say which package it comes from (`element`)",
                    ));
                }
            };
            let def = read_element(&source)?;
            if let Some(a) = s.doc.get(id).and_then(|o| match o.props.get("anchor") {
                Some(Value::Text(t)) => Some(t.clone()),
                _ => None,
            }) {
                def.anchor(Some(&a)).map_err(OpError::Failed)?;
            }
            let changed = old.as_ref().is_none_or(|d| d.hash != def.hash);
            let json = serde_json::to_value(&def).map_err(fail)?;
            let origin = s.origin.clone();
            s.doc
                .transact(format!("Update {}", p.feature), origin, |t| {
                    t.set(id, FROZEN_KEY, Some(Value::Json(json)))?;
                    t.set(id, "source", Some(Value::Text(source.clone())))?;
                    Ok::<(), DocError>(())
                })?;
            crate::ops::recompute(s);
            Ok(UpdateResult {
                feature: p.feature.clone(),
                changed,
                version: def.version.clone(),
                hash: def.hash.clone(),
            })
        },
    ));
}
