//! `design.element*` operations: save a body as an element, list a library, insert an
//! element, update an inserted element from its library.

use super::anchors::{self, AnchorRule};
use super::library::{self, ElementEntry};
use super::template::PARAM_PREFIX;
use super::{
    ANCHOR_ORIGIN, Anchor, ELEMENT_KIND, ElementDef, FORMAT, FORMAT_FROZEN, FROZEN_KEY,
    NATURE_FROZEN, NATURE_TEMPLATE,
};
use crate::body::find_body;
use crate::ops::{
    PlacementArgs, add_object, check_material, expr_value, fail, missing_value, parse_op,
    resolve_target, shape,
};
use gustave_api::{OpError, Registry, Risk, Session, TypedOp};
use gustave_document::{DocError, Fault, Object, ObjectId, Value};
use kernel_api::Mesh;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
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
    /// Edge of the body for `anchor = edge` (persistent name `A & B`): centre of a closed
    /// edge (hole rim), or middle of an open edge with X along it (lot L3).
    #[serde(default)]
    anchor_edge: Option<String>,
    /// Point for `anchor = point`: a vertex of the body (`A & B & C`), a construction
    /// point of the part, or `[x, y, z]` in mm (lot L3).
    #[serde(default)]
    anchor_point: Option<serde_json::Value>,
    /// Normal of a point anchor (into the element): `+Z` (default), `-Z`, `+X`… or
    /// `[x, y, z]` (lot L3).
    #[serde(default)]
    anchor_normal: Option<serde_json::Value>,
    /// More anchors, each chosen at insertion (lot L3): `{"kind": "edge", "edge": …,
    /// "name": "Axe"}`, kinds as `anchor`. Without `anchor`, the first one is the
    /// default anchor.
    #[serde(default)]
    anchors: Vec<AnchorSpec>,
    /// `frozen` (default: the exact current shape) or `template`: the features of the
    /// body are kept and replayed at insertion with the `parameters` given then (lot L3).
    #[serde(default)]
    nature: Option<String>,
    /// Parameters of the part exposed by a template (names of `core.parameter`
    /// objects the bodies depend on), or `{"name", "description", "min", "max"}`.
    #[serde(default)]
    parameters: Vec<ParamChoice>,
    /// Category in the library (free text, e.g. `Attaches`), lot L3.
    #[serde(default)]
    category: Option<String>,
}

/// An anchor asked when saving (lot L3).
#[derive(Deserialize, JsonSchema, Default)]
pub(crate) struct AnchorSpec {
    /// `base`, `origin`, `face`, `edge` or `point`.
    #[serde(default)]
    kind: Option<String>,
    /// Name shown at insertion (default `Base`, `Origin`, `Face`, `Edge`, `Point`).
    #[serde(default)]
    name: Option<String>,
    /// Planar face (`kind = face`).
    #[serde(default)]
    face: Option<String>,
    /// Edge (`kind = edge`).
    #[serde(default)]
    edge: Option<String>,
    /// Vertex, construction point or `[x, y, z]` (`kind = point`).
    #[serde(default)]
    point: Option<serde_json::Value>,
    /// Normal of a point anchor (default `+Z`).
    #[serde(default)]
    normal: Option<serde_json::Value>,
}

/// An exposed parameter of a template: its name, or its name with a description and
/// bounds.
#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
enum ParamChoice {
    /// Name of the parameter.
    Name(String),
    /// Name, description and bounds (literals such as `2 mm`).
    Full {
        name: String,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        min: Option<serde_json::Value>,
        #[serde(default)]
        max: Option<serde_json::Value>,
    },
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
    /// `frozen` or `template`.
    nature: String,
    /// Exposed parameters of a template, with their default values.
    parameters: Vec<super::template::TemplateParam>,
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
    /// Keep the elements of this category only (case and accents ignored), lot L3.
    #[serde(default)]
    category: Option<String>,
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
    /// Categories of the elements of the folders (before the `query` and `category`
    /// filters), sorted, lot L3.
    categories: Vec<String>,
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
    /// Values of the parameters of a template (name → number in the parameter's unit,
    /// quantity or expression of the host part, e.g. `{"width": "12 mm"}`), lot L3;
    /// absent: the default value.
    #[serde(default)]
    parameters: BTreeMap<String, serde_json::Value>,
    /// `param_<name>` keys (as the feature stores them) are read like `parameters`.
    #[serde(flatten)]
    #[schemars(skip)]
    extra: BTreeMap<String, serde_json::Value>,
}

#[derive(Deserialize, JsonSchema)]
struct UpdateParams {
    /// Inserted element (`design.element` feature).
    feature: String,
    /// Package to read (default: the one it was inserted from, `source`).
    #[serde(default)]
    element: Option<String>,
    /// Library folders where to look for the element by its id when `source` is gone
    /// (renamed or moved since), lot L3.
    #[serde(default)]
    dirs: Vec<String>,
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
    /// Package read (found by id in `dirs` when the element was renamed or moved).
    source: String,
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

/// Normal given as `+Z`, `-X`… or `[x, y, z]` (default +Z).
fn normal_of(v: Option<&serde_json::Value>) -> Result<[f64; 3], OpError> {
    let Some(v) = v.filter(|v| !v.is_null()) else {
        return Ok([0.0, 0.0, 1.0]);
    };
    if let Some(a) = v.as_array() {
        let n: Option<Vec<f64>> = a.iter().map(serde_json::Value::as_f64).collect();
        if let Some([x, y, z]) = n.as_deref() {
            return Ok([*x, *y, *z]);
        }
    }
    let t = v.as_str().unwrap_or_default().trim().to_ascii_uppercase();
    let (sign, axis) = match t.strip_prefix('-') {
        Some(rest) => (-1.0, rest.to_string()),
        None => (1.0, t.trim_start_matches('+').to_string()),
    };
    match axis.as_str() {
        "X" => Ok([sign, 0.0, 0.0]),
        "Y" => Ok([0.0, sign, 0.0]),
        "Z" => Ok([0.0, 0.0, sign]),
        _ => Err(fail(format!(
            "unknown normal `{v}` (expected +X, -X, +Y, -Y, +Z, -Z or [x, y, z])"
        ))),
    }
}

fn xyz(v: &serde_json::Value) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    let n: Option<Vec<f64>> = a.iter().map(serde_json::Value::as_f64).collect();
    match n.as_deref() {
        Some([x, y, z]) => Some([*x, *y, *z]),
        _ => None,
    }
}

/// Rule of a point anchor: a vertex name, a construction point, or coordinates.
fn point_rule(
    s: &Session,
    v: Option<&serde_json::Value>,
    normal: Option<&serde_json::Value>,
) -> Result<AnchorRule, OpError> {
    let normal = normal_of(normal)?;
    let v = v
        .filter(|v| !v.is_null())
        .ok_or_else(|| missing_value("anchor_point", "missing `anchor_point`"))?;
    if v.is_array() {
        let at = xyz(v).ok_or_else(|| fail("`anchor_point` must be [x, y, z] in mm"))?;
        return Ok(AnchorRule::Point {
            vertex: None,
            at: Some(at),
            normal,
        });
    }
    let t = v.as_str().unwrap_or_default().trim();
    if let Some(o) = s.doc.by_name(t).filter(|o| o.kind == crate::POINT_KIND) {
        let at = s
            .doc
            .outputs(o.id)
            .and_then(|out| out.get("position"))
            .and_then(|p| match p {
                Value::Json(j) => xyz(j),
                _ => None,
            })
            .ok_or_else(|| fail(format!("construction point `{t}` has no position")))?;
        return Ok(AnchorRule::Point {
            vertex: None,
            at: Some(at),
            normal,
        });
    }
    if t.is_empty() {
        return Err(missing_value("anchor_point", "missing `anchor_point`"));
    }
    Ok(AnchorRule::Point {
        vertex: Some(t.to_string()),
        at: None,
        normal,
    })
}

/// Rule of one anchor asked when saving.
fn rule_of(s: &Session, spec: &AnchorSpec) -> Result<AnchorRule, OpError> {
    let kind = spec
        .kind
        .as_deref()
        .map(|k| k.trim().to_ascii_lowercase())
        .unwrap_or_else(|| {
            if spec.face.is_some() {
                "face".into()
            } else if spec.edge.is_some() {
                "edge".into()
            } else if spec.point.is_some() {
                "point".into()
            } else {
                "base".into()
            }
        });
    let text = |v: &Option<String>, key: &str| -> Result<String, OpError> {
        v.as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(String::from)
            .ok_or_else(|| missing_value(key, format!("missing `{key}`")))
    };
    Ok(match kind.as_str() {
        "base" => AnchorRule::Base,
        "origin" => AnchorRule::Origin,
        "face" => AnchorRule::Face {
            face: text(&spec.face, "anchor_face")?,
        },
        "edge" => AnchorRule::Edge {
            edge: text(&spec.edge, "anchor_edge")?,
        },
        "point" => point_rule(s, spec.point.as_ref(), spec.normal.as_ref())?,
        other => {
            return Err(fail(format!(
                "unknown anchor `{other}` (expected base, origin, face, edge or point)"
            )));
        }
    })
}

/// Anchors of a saved element: the one of `anchor`/`anchor_face`/`anchor_edge`/
/// `anchor_point` (or the first of `anchors`, or `Base`), the others of `anchors`, and
/// always `Origin`. Default names are numbered (`Face 2`); a name given twice fails
/// ([`crate::codes::ELEMENT_ANCHOR_DUPLICATE`]).
fn anchors_of(s: &mut Session, p: &SaveParams, tip: ObjectId) -> Result<Vec<Anchor>, OpError> {
    let legacy = p.anchor.is_some()
        || p.anchor_face.is_some()
        || p.anchor_edge.is_some()
        || p.anchor_point.is_some();
    let mut specs: Vec<(AnchorRule, Option<String>)> = Vec::new();
    if legacy || p.anchors.is_empty() {
        let first = AnchorSpec {
            kind: p.anchor.clone(),
            name: p.anchor_name.clone(),
            face: p.anchor_face.clone(),
            edge: p.anchor_edge.clone(),
            point: p.anchor_point.clone(),
            normal: p.anchor_normal.clone(),
        };
        specs.push((rule_of(s, &first)?, first.name));
    }
    for spec in &p.anchors {
        specs.push((rule_of(s, spec)?, spec.name.clone()));
    }
    let built = shape(s, tip)?;
    let mut out: Vec<Anchor> = Vec::new();
    for (rule, name) in specs {
        let given = name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(String::from);
        let name = match given {
            Some(n) => {
                if out.iter().any(|a| a.name == n) {
                    return Err(OpError::Failed(
                        Fault::new(
                            crate::codes::ELEMENT_ANCHOR_DUPLICATE,
                            format!("two anchors are named `{n}`"),
                        )
                        .with("anchor", n.as_str()),
                    ));
                }
                n
            }
            None => {
                let base = anchors::default_name(&rule);
                let mut n = base.to_string();
                let mut k = 2;
                while out.iter().any(|a| a.name == n) {
                    n = format!("{base} {k}");
                    k += 1;
                }
                n
            }
        };
        out.push(anchors::resolve(&rule, &name, &built).map_err(OpError::Failed)?);
    }
    if !out
        .iter()
        .any(|a| a.rule == Some(AnchorRule::Origin) || a.name == ANCHOR_ORIGIN)
    {
        out.push(
            anchors::resolve(&AnchorRule::Origin, ANCHOR_ORIGIN, &built)
                .map_err(OpError::Failed)?,
        );
    }
    Ok(out)
}

/// Objects of the document that the features `tips` depend on (themselves included),
/// in document order: the replayable copy of a template.
fn closure(s: &Session, tips: &[ObjectId]) -> Vec<ObjectId> {
    let deps = s.doc.dependency_map();
    let mut seen: std::collections::HashSet<ObjectId> = std::collections::HashSet::new();
    let mut stack: Vec<ObjectId> = tips.to_vec();
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        if let Some(d) = deps.get(&id) {
            stack.extend(d.iter().copied());
        }
    }
    s.doc
        .objects()
        .filter(|o| seen.contains(&o.id))
        .map(|o| o.id)
        .collect()
}

fn literal_text(v: &serde_json::Value, unit: &str) -> Result<String, OpError> {
    let src = match v {
        serde_json::Value::Number(n) => format!("{n} {unit}"),
        serde_json::Value::String(t) => t.trim().to_string(),
        other => {
            return Err(fail(format!(
                "bound `{other}` must be a number or a quantity"
            )));
        }
    };
    let q = super::template::literal_quantity(&src).map_err(fail)?;
    gustave_document::quantity_literal(q)
        .map(|e| e.to_string())
        .ok_or_else(|| fail(format!("bound `{src}` is not finite")))
}

/// Template of the saved bodies: their dependency closure and the exposed parameters.
fn template_of(
    s: &mut Session,
    add_tip: ObjectId,
    remove_tip: Option<ObjectId>,
    params: &[ParamChoice],
) -> Result<super::template::Template, OpError> {
    use super::template::{Template, TemplateParam};
    let mut tips = vec![add_tip];
    tips.extend(remove_tip);
    let ids = closure(s, &tips);
    let available: Vec<String> = ids
        .iter()
        .filter_map(|id| s.doc.get(*id))
        .filter(|o| o.kind == "core.parameter")
        .map(|o| o.name.clone())
        .collect();
    crate::ops::recompute(s);
    let mut parameters: Vec<TemplateParam> = Vec::new();
    for choice in params {
        let (name, description, min, max) = match choice {
            ParamChoice::Name(n) => (n.trim().to_string(), None, None, None),
            ParamChoice::Full {
                name,
                description,
                min,
                max,
            } => (
                name.trim().to_string(),
                description.clone(),
                min.clone(),
                max.clone(),
            ),
        };
        if !available.contains(&name) {
            return Err(OpError::Failed(
                Fault::new(
                    crate::codes::ELEMENT_PARAM_UNKNOWN,
                    format!(
                        "`{name}` is not a parameter of the saved bodies (parameters: {})",
                        available.join(", ")
                    ),
                )
                .with("parameter", name.as_str())
                .with("parameters", available.clone()),
            ));
        }
        if parameters.iter().any(|p| p.name == name) {
            continue;
        }
        let q = gustave_document::EvalContext::evaluate_in(&s.doc, &name).map_err(fail)?;
        let default = gustave_document::quantity_literal(q)
            .map(|e| e.to_string())
            .ok_or_else(|| fail(format!("parameter `{name}` has no finite value")))?;
        let unit = q.default_unit().unwrap_or("").to_string();
        let expression = match s.doc.by_name(&name).and_then(|o| o.props.get("value")) {
            Some(Value::Expr(e)) => e.clone(),
            _ => String::new(),
        };
        let bound = |v: Option<serde_json::Value>| -> Result<Option<String>, OpError> {
            v.filter(|v| !v.is_null() && v.as_str().is_none_or(|t| !t.trim().is_empty()))
                .map(|v| literal_text(&v, &unit))
                .transpose()
        };
        let min = bound(min)?;
        let max = bound(max)?;
        parameters.push(TemplateParam {
            name,
            default,
            expression,
            unit: unit.clone(),
            description: description.unwrap_or_default().trim().to_string(),
            min,
            max,
        });
    }
    let mut objects = Vec::with_capacity(ids.len());
    for id in &ids {
        if let Some(o) = s.doc.get(*id) {
            objects.push(serde_json::to_value(o).map_err(fail)?);
        }
    }
    let name_of = |id: ObjectId| s.doc.get(id).map(|o| o.name.clone()).unwrap_or_default();
    Ok(Template {
        objects,
        add: name_of(add_tip),
        remove: remove_tip.map(name_of),
        parameters,
    })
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

/// Feature properties of the parameter values given at insertion (`parameters` and
/// `param_<name>` keys): `param_<name>` = expression, a plain number in the unit of the
/// parameter. A parameter the template does not expose fails
/// ([`crate::codes::ELEMENT_PARAM_UNKNOWN`]), as any parameter of a frozen element.
fn param_values(def: &ElementDef, p: &InsertParams) -> Result<Vec<(String, Value)>, OpError> {
    let given = p.parameters.iter().map(|(k, v)| (k.as_str(), v)).chain(
        p.extra
            .iter()
            .filter_map(|(k, v)| k.strip_prefix(PARAM_PREFIX).map(|n| (n, v))),
    );
    let mut out: Vec<(String, Value)> = Vec::new();
    for (name, v) in given {
        if v.is_null() || v.as_str().is_some_and(|t| t.trim().is_empty()) {
            continue;
        }
        let param = def
            .template
            .as_ref()
            .and_then(|t| t.parameters.iter().find(|x| x.name == name));
        let Some(param) = param else {
            let empty = super::template::Template {
                objects: Vec::new(),
                add: String::new(),
                remove: None,
                parameters: Vec::new(),
            };
            return Err(OpError::Failed(super::template::unknown_param(
                name,
                def.template.as_ref().unwrap_or(&empty),
            )));
        };
        let key = format!("{PARAM_PREFIX}{name}");
        if out.iter().any(|(k, _)| *k == key) {
            continue;
        }
        out.push((key.clone(), expr_value(v, &key, &param.unit)?));
    }
    Ok(out)
}

fn read_element(path: &str) -> Result<ElementDef, OpError> {
    library::read_package(std::path::Path::new(path)).map_err(OpError::Failed)
}

/// Registers the `design.element*` operations.
pub(crate) fn register(r: &mut Registry) {
    register_manage(r);
    super::share::register(r);
    r.register(TypedOp::new(
        "design.element.save",
        "Save a body as a reusable element",
        "Saves the current shape of a body in an element library folder (`dir`) as an \
         element package `<slug>.cuvpkg/` (Cuvier package layout: `cuvpkg.toml`, \
         `geometry/model.gustave`, `thumbnails/iso.png`), to insert it later in any part \
         with design.element. `remove_body` names another body: the part removed from \
         the host when the element is inserted (a clearance slot, a housing). The \
         anchor tells how the element is posed: `base` (default: bottom centre, normal \
         +Z), `origin`, `face` (`anchor_face`, normal into the body), `edge` \
         (`anchor_edge`: centre of a hole rim, or middle of an open edge with X along \
         it) or `point` (`anchor_point`: vertex, construction point or [x, y, z], with \
         `anchor_normal`); `anchors` adds more named anchors; an `Origin` anchor is \
         always added. `nature = template` keeps the features of the bodies instead of \
         their frozen shape: the `parameters` named (core.parameter objects the bodies \
         depend on, with optional bounds) are asked at insertion and the features are \
         replayed with them. The package stays private (licence \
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
            (
                "A parametric clip: width and gap asked at insertion",
                json!({"body": "Clip", "remove_body": "Slot", "name": "Clip", "dir": "elements", "nature": "template", "parameters": ["width", {"name": "gap", "min": "0.1 mm", "max": "1 mm"}]}),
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
            let (remove, remove_tip) =
                match p.remove_body.as_deref().map(str::trim).filter(|b| !b.is_empty()) {
                    None => (None, None),
                    Some(r) => {
                        let (rbody, rtip, rmesh) = body_mesh(s, r)?;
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
                        (Some(crate::mesh_to_json(&rmesh)), Some(rtip))
                    }
                };
            let anchors = anchors_of(s, &p, tip)?;
            let nature = match p.nature.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                None | Some(NATURE_FROZEN) => NATURE_FROZEN,
                Some(NATURE_TEMPLATE) => NATURE_TEMPLATE,
                Some(other) => {
                    return Err(fail(format!(
                        "unknown nature `{other}` (expected frozen or template)"
                    )));
                }
            };
            if nature == NATURE_FROZEN && !p.parameters.is_empty() {
                return Err(fail(
                    "only a template (`nature = template`) exposes parameters",
                ));
            }
            let template = match nature {
                NATURE_TEMPLATE => Some(template_of(s, tip, remove_tip, &p.parameters)?),
                _ => None,
            };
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
                format: if template.is_some() {
                    FORMAT
                } else {
                    FORMAT_FROZEN
                },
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
                nature: nature.into(),
                category: p
                    .category
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or_default()
                    .to_string(),
                add: crate::mesh_to_json(&mesh),
                remove,
                anchors,
                template,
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
                nature: def.nature.clone(),
                parameters: def
                    .template
                    .as_ref()
                    .map(|t| t.parameters.clone())
                    .unwrap_or_default(),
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
            let (all, problems) = library::list(&dirs, "");
            let categories = library::categories(&all);
            let query = p.query.as_deref().unwrap_or("");
            let category = p.category.as_deref().unwrap_or("");
            let elements = all
                .into_iter()
                .filter(|e| library::matches(e, query) && library::in_category(e, category))
                .collect();
            Ok(ListResult {
                categories,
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
         target body, then adds itself, in the same feature (one undo step). A template \
         takes `parameters` (name → number in the parameter's unit, or an expression of \
         the host part), stored as `param_<name>` and replayed in an isolated copy of \
         its features at every recompute. The whole element is frozen in the document: \
         it rebuilds without the library; design.element.update reads the library \
         again.",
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
                "A template with its width set from a parameter of the host",
                json!({"element": "elements/clip.cuvpkg", "face": "Plate/end", "parameters": {"width": "wall * 2", "gap": 0.3}}),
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
            for (key, v) in param_values(&def, &p)? {
                o = o.with(&key, v);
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
            // Paquet renommé ou déplacé (lot L3) : retrouvé par son id dans `dirs`.
            let source = match (&p.element, &old) {
                (None, Some(d)) if !library::is_package(std::path::Path::new(&source)) => {
                    let dirs: Vec<PathBuf> = p.dirs.iter().map(PathBuf::from).collect();
                    library::find_by_id(&dirs, &d.id)
                        .map_or(source, |found| found.display().to_string())
                }
                _ => source,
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
            // Les valeurs de paramètres que la nouvelle version n'expose plus sont
            // retirées (lot L3) ; les autres sont gardées.
            let stale: Vec<String> = s
                .doc
                .get(id)
                .map(|o| {
                    o.props
                        .keys()
                        .filter(|k| {
                            k.strip_prefix(PARAM_PREFIX).is_some_and(|n| {
                                def.template
                                    .as_ref()
                                    .is_none_or(|t| !t.parameters.iter().any(|x| x.name == n))
                            })
                        })
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            let origin = s.origin.clone();
            s.doc
                .transact(format!("Update {}", p.feature), origin, |t| {
                    for k in &stale {
                        t.set(id, k, None)?;
                    }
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
                source: source.clone(),
            })
        },
    ));
}

// --- Lot L3 : gestion de la bibliothèque.

#[derive(Deserialize, JsonSchema)]
struct DescribeParams {
    /// Element package folder.
    element: String,
    /// New name (the folder is renamed `<slug>.cuvpkg`; the id does not change, so
    /// inserted elements still find it with design.element.update `dirs`).
    #[serde(default)]
    name: Option<String>,
    /// New description.
    #[serde(default)]
    description: Option<String>,
    /// New keywords (replace the old ones).
    #[serde(default)]
    keywords: Option<Vec<String>>,
    /// New category (empty text: none).
    #[serde(default)]
    category: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct DescribeResult {
    /// Package folder (new one when renamed).
    path: String,
    /// Name.
    name: String,
    /// Version written (patch version + 1).
    version: String,
    /// `true` when the folder was renamed.
    renamed: bool,
    /// `true` when nothing was written (dry run).
    dry_run: bool,
}

#[derive(Deserialize, JsonSchema)]
struct PathParams {
    /// Element package folder.
    element: String,
}

#[derive(Serialize, JsonSchema)]
struct DeleteResult {
    /// Package folder removed (kept during a dry run).
    path: String,
    /// Name of the element.
    name: String,
    /// `true` when nothing was removed (dry run).
    dry_run: bool,
}

#[derive(Deserialize, JsonSchema)]
struct CopyParams {
    /// Element package folder.
    element: String,
    /// Library folder to copy it into (created if needed).
    dir: String,
    /// Move instead of copy (the original package is removed).
    #[serde(default, rename = "move")]
    move_it: bool,
    /// Replace an element of the same name in `dir`.
    #[serde(default)]
    overwrite: bool,
}

#[derive(Serialize, JsonSchema)]
struct CopyResult {
    /// New package folder.
    path: String,
    /// `true` when the original was removed.
    moved: bool,
    /// `true` when nothing was written (dry run).
    dry_run: bool,
}

/// Registers the library management operations (lot L3).
fn register_manage(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.element.describe",
        "Rename, describe or classify a saved element",
        "Changes the name, description, keywords or category of an element package \
         (patch version + 1; geometry, anchors and id unchanged). A new name renames the \
         folder `<slug>.cuvpkg` (refused with `element.exists` if taken). Inserted \
         elements are not changed; design.element.update with `dirs` finds a renamed \
         element by its id. Nothing is written during a dry run.",
        Risk::Write,
        vec![
            (
                "Rename a clip and put it in a category",
                json!({"element": "elements/clip-12.cuvpkg", "name": "Clip de façade", "category": "Attaches"}),
            ),
        ],
        |s, p: DescribeParams| {
            let old = PathBuf::from(p.element.trim());
            let mut def = library::read_package(&old).map_err(OpError::Failed)?;
            if let Some(n) = p.name.as_deref().map(str::trim) {
                if n.is_empty() {
                    return Err(missing_value("name", "missing `name` (name of the element)"));
                }
                def.name = n.to_string();
            }
            if let Some(d) = &p.description {
                def.description = d.trim().to_string();
            }
            if let Some(k) = &p.keywords {
                def.keywords = k
                    .iter()
                    .map(|k| k.trim().to_string())
                    .filter(|k| !k.is_empty())
                    .collect();
            }
            if let Some(c) = &p.category {
                def.category = c.trim().to_string();
            }
            def.version = library::bump_patch(&def.version);
            let dir = old.parent().map(PathBuf::from).unwrap_or_default();
            let new = library::package_dir(&dir, &def.name);
            let renamed = new != old;
            if renamed && new.exists() {
                return Err(OpError::Failed(library::exists_fault(&def.name, &new)));
            }
            if !s.dry_run {
                // La licence et les auteurs choisis au partage sont gardés.
                let sharing = library::read_sharing(&old);
                library::write_package_with(&dir, &def, true, &sharing)
                    .map_err(OpError::Failed)?;
                if renamed {
                    library::remove_package(&old).map_err(OpError::Failed)?;
                }
            }
            Ok(DescribeResult {
                path: new.display().to_string(),
                name: def.name,
                version: def.version,
                renamed,
                dry_run: s.dry_run,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.element.delete",
        "Delete a saved element from its library",
        "Removes an element package folder from its library. Parts where the element is \
         inserted keep it (it is frozen in them); design.element.update then says it is \
         missing. Nothing is removed during a dry run.",
        Risk::Destructive,
        vec![(
            "Delete a clip",
            json!({"element": "elements/clip-12.cuvpkg"}),
        )],
        |s, p: PathParams| {
            let path = PathBuf::from(p.element.trim());
            let def = library::read_package(&path).map_err(OpError::Failed)?;
            if !s.dry_run {
                library::remove_package(&path).map_err(OpError::Failed)?;
            }
            Ok(DeleteResult {
                path: path.display().to_string(),
                name: def.name,
                dry_run: s.dry_run,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.element.copy",
        "Copy or move a saved element to another library",
        "Copies an element package into another library folder (`dir`: from « My \
         elements » to the project library, or back), or moves it (`move`). The same \
         name in `dir` is refused (`element.exists`) unless `overwrite`. Nothing is \
         written during a dry run.",
        Risk::Write,
        vec![(
            "Put a clip in the project library",
            json!({"element": "/home/me/.config/gustave/poncelet/elements/clip-12.cuvpkg", "dir": "elements"}),
        )],
        |s, p: CopyParams| {
            let old = PathBuf::from(p.element.trim());
            let def = library::read_package(&old).map_err(OpError::Failed)?;
            let dir = PathBuf::from(p.dir.trim());
            let new = library::package_dir(&dir, &def.name);
            let same = std::fs::canonicalize(&new)
                .ok()
                .zip(std::fs::canonicalize(&old).ok())
                .is_some_and(|(a, b)| a == b);
            if same {
                return Err(fail("the element is already in this library"));
            }
            if new.exists() && !p.overwrite {
                return Err(OpError::Failed(library::exists_fault(&def.name, &new)));
            }
            if !s.dry_run {
                library::copy_package(&old, &new).map_err(OpError::Failed)?;
                if p.move_it {
                    library::remove_package(&old).map_err(OpError::Failed)?;
                }
            }
            Ok(CopyResult {
                path: new.display().to_string(),
                moved: p.move_it,
                dry_run: s.dry_run,
            })
        },
    ));
}
