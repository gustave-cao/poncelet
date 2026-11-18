//! Operations on edges, fillets and chamfers: `design.edge.list`, `design.fillet`,
//! `design.chamfer`, `design.repair.list`, `design.repair`.

use crate::body::{find_body, last_body_tip};
use crate::cache::BuiltShape;
use crate::dressup::{
    CHAMFER_KIND, EdgeSelection, FILLET_KIND, LostReference, SelectKind, SelectionError,
    SelectionStatus, is_dressup_kind, is_needs_repair, lost_references, selections_of, shape_edges,
};
use crate::ops::{expr_value, fail, new_name, recompute, shape};
use crate::placement::selections_at;
use gustave_api::{Created, OpError, Registry, Risk, Session, TypedOp};
use gustave_document::{Object, ObjectId, ObjectState, Value};
use kernel_api::{EdgeDescriptor, EdgeId, TopoId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Deserialize, JsonSchema)]
struct EdgeListParams {
    /// Body name (its current version) — or use `feature`.
    #[serde(default)]
    body: Option<String>,
    /// Feature name (that version of the body).
    #[serde(default)]
    feature: Option<String>,
    /// Only the edges of this face (e.g. `Extrude1/end`).
    #[serde(default)]
    face: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct EdgeInfo {
    /// Persistent edge name (`A & B`, `#k` for one of several pieces): pass it to
    /// design.fillet / design.chamfer.
    id: String,
    /// The two adjacent faces.
    faces: [String; 2],
    /// Length (mm).
    length: f64,
    /// Midpoint (mm).
    midpoint: [f64; 3],
    /// Unit chord direction (absent for a closed edge).
    #[serde(skip_serializing_if = "Option::is_none")]
    direction: Option<[f64; 3]>,
    /// Closed edge (e.g. the rim of a hole).
    closed: bool,
    /// `true` convex (a fillet removes material), `false` concave (adds material).
    #[serde(skip_serializing_if = "Option::is_none")]
    convex: Option<bool>,
    /// Number of straight pieces (facets) along the edge.
    segments: usize,
}

impl From<&EdgeDescriptor> for EdgeInfo {
    fn from(d: &EdgeDescriptor) -> Self {
        EdgeInfo {
            id: d.id.to_string(),
            faces: [d.id.faces[0].to_string(), d.id.faces[1].to_string()],
            length: d.length,
            midpoint: [d.midpoint.x, d.midpoint.y, d.midpoint.z],
            direction: d.direction().map(|v| [v.x, v.y, v.z]),
            closed: d.closed,
            convex: d.convex,
            segments: d.points.len().saturating_sub(1),
        }
    }
}

#[derive(Serialize, JsonSchema)]
struct EdgeList {
    /// Feature whose shape was listed.
    feature: String,
    /// Edges.
    edges: Vec<EdgeInfo>,
    /// Number of named vertices of the shape.
    vertices: usize,
}

/// Default of `tangent`: chains of tangent edges are taken whole (R-1603).
fn tangent_default() -> bool {
    true
}

#[derive(Deserialize, JsonSchema)]
struct FilletOpParams {
    /// Feature name (generated when omitted: `Fillet1`, `Fillet2`…).
    #[serde(default)]
    name: Option<String>,
    /// Body (or one of its features: its tip is used) to round; default: the latest
    /// body.
    #[serde(default)]
    target: Option<String>,
    /// Edges to round, by persistent name (see design.edge.list), e.g.
    /// `"Extrude1/end & Extrude1/side[0:1]"`.
    #[serde(default)]
    edges: Vec<String>,
    /// Faces whose every edge is rounded (robust selection: edges added later to the
    /// face are included), e.g. `"Extrude1/end"`.
    #[serde(default)]
    faces: Vec<String>,
    /// Radius: a number (mm) or an expression such as `"2 mm"` or `"wall / 4"`.
    radius: serde_json::Value,
    /// Maximum deviation of the facets from the exact round (mm; default 0.01).
    #[serde(default)]
    tolerance: Option<serde_json::Value>,
    /// Also round the edges continuing the chosen ones tangentially (around a rounded
    /// corner…); default `true`.
    #[serde(default = "tangent_default")]
    tangent: bool,
}

#[derive(Deserialize, JsonSchema)]
struct ChamferOpParams {
    /// Feature name (generated when omitted: `Chamfer1`…).
    #[serde(default)]
    name: Option<String>,
    /// Body (or one of its features) to bevel; default: the latest body.
    #[serde(default)]
    target: Option<String>,
    /// Edges to bevel, by persistent name (see design.edge.list).
    #[serde(default)]
    edges: Vec<String>,
    /// Faces whose every edge is bevelled.
    #[serde(default)]
    faces: Vec<String>,
    /// Distance from the edge: a number (mm) or an expression. Measured on both faces,
    /// or on `reference_face` when `angle` is given.
    distance: serde_json::Value,
    /// Angle between `reference_face` and the bevel: a number (degrees) or an
    /// expression such as `"30 deg"`; default: equal distances.
    #[serde(default)]
    angle: Option<serde_json::Value>,
    /// Face on which `distance` is measured when `angle` is given (default: the first
    /// face of each edge name).
    #[serde(default)]
    reference_face: Option<String>,
    /// Also bevel the edges continuing the chosen ones tangentially (around a rounded
    /// corner…); default `true`.
    #[serde(default = "tangent_default")]
    tangent: bool,
}

#[derive(Serialize, JsonSchema)]
struct DressupCreated {
    /// Name of the new feature.
    name: String,
    /// Body it modifies.
    body: String,
    /// `fillet` or `chamfer`.
    operation: String,
    /// Edges actually blended (current names).
    edges: Vec<String>,
    /// Objects created by the call (uniform form).
    created: Vec<Created>,
}

#[derive(Deserialize, JsonSchema)]
struct RepairListParams {
    /// Only this feature (default: every feature holding references).
    #[serde(default)]
    feature: Option<String>,
}

/// Repair state of one feature holding persistent references ([`repair_list`]).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct FeatureRepair {
    /// Feature name.
    pub feature: String,
    /// Object kind.
    pub kind: String,
    /// `ok`, `needs repair`, `error`, `blocked` or `rolled back`.
    pub state: String,
    /// Error message, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Stable code of the error (ADR-0021), with `message`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// How each stored reference resolves now.
    pub resolved: Vec<SelectionStatus>,
    /// References that need repair, with ranked candidates.
    pub lost: Vec<LostReference>,
    /// Thread features whose size no longer fits the face: candidate designations (best
    /// first), to set as `designation` (quick fix through `core.property.set`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub designations: Vec<String>,
}

/// Result of `design.repair.list` ([`repair_list`]).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct RepairList {
    /// Number of features that need repair.
    pub needs_repair: usize,
    /// Per feature holding references.
    pub features: Vec<FeatureRepair>,
}

/// How every feature holding persistent references (or only `feature`) resolves them on
/// the current document of `s` (recomputed first): the data of `design.repair.list`,
/// for applications that compute it off the interface thread (on a copy of the
/// document: nothing else changes).
///
/// Features set aside by the rollback bar are skipped unless named. Fails when
/// `feature` holds no persistent reference.
pub fn repair_list(s: &mut Session, feature: Option<&str>) -> Result<RepairList, OpError> {
    recompute(s);
    let list: Vec<Object> = s
        .doc
        .objects()
        .filter(|o| {
            (!reference_keys(o).is_empty() || o.kind == crate::assembly::MATE_KIND)
                && (!o.suppressed || disabled_reason(o).is_some())
        })
        .filter(|o| feature.is_some() || !s.doc.is_rolled_back(o.id))
        .filter(|o| feature.is_none_or(|f| o.name == f))
        .cloned()
        .collect();
    if let Some(f) = feature
        && list.is_empty()
    {
        return Err(fail(format!(
            "`{f}` holds no persistent reference to repair"
        )));
    }
    let mut out = Vec::new();
    for o in list {
        let (state, message) = state_of(s, o.id);
        let (mut resolved, mut lost) = (Vec::new(), Vec::new());
        if o.kind == crate::assembly::MATE_KIND {
            // Références d'une liaison : faces ou repères des pièces insérées.
            if let Ok((r, l)) = crate::assembly::mate::mate_references(&s.doc, &o) {
                resolved = r;
                lost = l;
            }
        }
        for (key, support) in reference_keys(&o) {
            let Some(support) = support else { continue };
            let Ok(target) = shape(s, live_support(s, support)) else {
                continue;
            };
            let (r, l) = check_key(&o, key, &target).map_err(fail)?;
            resolved.extend(r);
            lost.extend(l);
        }
        let designations = if o.kind == crate::thread_feature::THREAD_KIND {
            message
                .as_ref()
                .map(crate::thread_feature::designation_candidates)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let (message, code) = split(message);
        out.push(FeatureRepair {
            feature: o.name.clone(),
            kind: o.kind.clone(),
            state,
            message,
            code,
            resolved,
            lost,
            designations,
        });
    }
    Ok(RepairList {
        needs_repair: out.iter().filter(|f| f.state == "needs repair").count(),
        features: out,
    })
}

#[derive(Deserialize, JsonSchema)]
struct RepairParams {
    /// Feature to repair.
    feature: String,
    /// Property holding the reference: `edges` (fillet / chamfer, default), `faces`
    /// (shell, default), `face`, `up_to_face`, `edge`, `vertex` (see design.repair.list).
    #[serde(default)]
    key: Option<String>,
    /// Index of the stored reference (see design.repair.list); ignored with `add`.
    #[serde(default)]
    reference: usize,
    /// New edge (persistent name of an edge of the target body).
    #[serde(default)]
    edge: Option<String>,
    /// New face (every edge of this face) instead of an edge.
    #[serde(default)]
    face: Option<String>,
    /// New vertex (persistent name), for a `vertex` reference.
    #[serde(default)]
    vertex: Option<String>,
    /// New datum of the part (mates: construction geometry, `Hole1.hole_axes[0]`…).
    #[serde(default)]
    datum: Option<String>,
    /// Remove the reference instead of replacing it.
    #[serde(default)]
    remove: bool,
    /// Append the new edge, face or vertex as one more reference instead of replacing
    /// reference `reference` (editing a feature: one more edge to round, face to open…).
    #[serde(default)]
    add: bool,
}

#[derive(Serialize, JsonSchema)]
struct RepairResult {
    /// Feature repaired.
    feature: String,
    /// Stored references after the repair.
    references: Vec<EdgeSelection>,
    /// `ok`, `needs repair` or `error` after recompute.
    state: String,
    /// Message when not `ok`.
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    /// Stable code of the error (ADR-0021), with `message`.
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
}

/// Tip of the target body of a new dress-up feature.
fn target_tip(s: &Session, target: Option<&str>) -> Result<ObjectId, OpError> {
    match target {
        Some(t) => find_body(&s.doc, t)
            .map_err(fail)?
            .tip_id()
            .ok_or_else(|| fail("body without tip")),
        None => last_body_tip(&s.doc).ok_or_else(|| {
            fail("the part has no body yet: create one (design.extrude…) before rounding edges")
        }),
    }
}

/// Builds stored selections for edge and face names of a shape (signatures captured).
fn capture(
    built: &BuiltShape,
    body: &str,
    edges: &[String],
    faces: &[String],
) -> Result<Vec<EdgeSelection>, OpError> {
    let (descs, _) = shape_edges(built);
    let mut out = Vec::new();
    for text in edges {
        let id: EdgeId = text.trim().parse().map_err(fail)?;
        if let Some(d) = descs.iter().find(|d| d.id == id) {
            out.push(EdgeSelection::edge(d));
        } else if id.index.is_none() && descs.iter().any(|d| d.id.faces == id.faces) {
            // Several pieces: select them all, by name.
            out.push(EdgeSelection::by_name(SelectKind::Edge, id.to_string()));
        } else {
            let near: Vec<String> = descs
                .iter()
                .filter(|d| id.faces.iter().any(|f| d.id.touches(f)))
                .take(6)
                .map(|d| format!("`{}`", d.id))
                .collect();
            return Err(fail(format!(
                "body `{body}` has no edge `{id}`{} (list them with design.edge.list)",
                if near.is_empty() {
                    String::new()
                } else {
                    format!("; edges of the same faces: {}", near.join(", "))
                }
            )));
        }
    }
    for text in faces {
        let id: TopoId = text.trim().parse().map_err(fail)?;
        let d = built.faces.iter().find(|f| f.id == id).ok_or_else(|| {
            fail(format!(
                "body `{body}` has no face `{id}` (list them with design.face.list)"
            ))
        })?;
        out.push(EdgeSelection::face(d));
    }
    if out.is_empty() {
        return Err(fail("give `edges` and/or `faces` to select the edges"));
    }
    Ok(out)
}

/// Replaces the selection at `slot`, or appends it when `slot` is past the end.
fn put(sels: &mut Vec<EdgeSelection>, slot: usize, sel: EdgeSelection) {
    match sels.get_mut(slot) {
        Some(x) => *x = sel,
        None => sels.push(sel),
    }
}

/// The body version a reference resolves on: `support`, or the previous version when it
/// is disabled (a disabled feature is transparent in its body chain).
fn live_support(s: &Session, support: ObjectId) -> ObjectId {
    crate::feature::effective_body_feature(&s.doc, support).map_or(support, |(id, _)| id)
}

/// Why `design.remove` disabled a feature (`None` when it is not disabled that way).
fn disabled_reason(o: &Object) -> Option<gustave_document::Fault> {
    crate::rebuild::disabled_fault(o)
}

/// State of a feature (`ok`, `needs repair`, `disabled`, `error`, `blocked`, `rolled
/// back`, `dirty`) with its fault, decided on the fault's code (ADR-0021).
fn state_of(s: &Session, id: ObjectId) -> (String, Option<gustave_document::Fault>) {
    if let Some(r) = s.doc.get(id).and_then(disabled_reason) {
        // Désactivée par une suppression : « à réparer » si une référence est perdue.
        let state = if is_needs_repair(&r) {
            "needs repair"
        } else {
            "disabled"
        };
        return (state.into(), Some(r));
    }
    if s.doc.is_rolled_back(id) {
        return ("rolled back".into(), None);
    }
    match s.doc.state(id) {
        ObjectState::Ok => ("ok".into(), None),
        ObjectState::Error(m) if is_needs_repair(&m) => ("needs repair".into(), Some(m)),
        ObjectState::Error(m) => ("error".into(), Some(m)),
        ObjectState::Blocked(m) => ("blocked".into(), Some(m)),
        ObjectState::Dirty => ("dirty".into(), None),
    }
}

/// `(message, code)` of an optional fault, for the result structures.
fn split(f: Option<gustave_document::Fault>) -> (Option<String>, Option<String>) {
    match f {
        Some(f) => (Some(f.message), Some(f.code)),
        None => (None, None),
    }
}

/// Adds a dress-up feature after checking that it evaluates (all-or-nothing).
fn add_dressup(
    s: &mut Session,
    o: Object,
    label: String,
    what: &str,
) -> Result<DressupCreated, OpError> {
    let id = o.id;
    let name = o.name.clone();
    let created = vec![Created::object(&o)];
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
    let edges = match s.doc.outputs(id).and_then(|out| out.get("edges")) {
        Some(Value::List(l)) => l.iter().map(crate::feature::plain_text).collect(),
        _ => Vec::new(),
    };
    Ok(DressupCreated {
        body: find_body(&s.doc, &name).map(|b| b.name).unwrap_or_default(),
        name,
        operation: what.into(),
        edges,
        created,
    })
}

pub(crate) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.edge.list",
        "List the edges of a body",
        "Lists the edges of a body (current version) or of a given feature, with their \
         persistent names (`A & B`: the two adjacent faces; `#k` when they meet along \
         several pieces), length, midpoint, direction and convexity. Names derive from \
         the face names, so they survive dimension changes: pass them to design.fillet \
         and design.chamfer.",
        Risk::Read,
        vec![
            ("Edges of the only body", json!({})),
            (
                "Edges of the top face",
                json!({"body": "Extrude1", "face": "Extrude1/end"}),
            ),
        ],
        |s, p: EdgeListParams| {
            recompute(s);
            let id = crate::ops::select_feature_by(s, p.body.as_deref(), p.feature.as_deref())?;
            let sh = shape(s, id)?;
            let (edges, vertices) = shape_edges(&sh);
            let face = p
                .face
                .as_deref()
                .map(|f| f.trim().parse::<TopoId>().map_err(fail))
                .transpose()?;
            Ok(EdgeList {
                feature: s.doc.get(id).map(|o| o.name.clone()).unwrap_or_default(),
                edges: edges
                    .iter()
                    .filter(|e| face.as_ref().is_none_or(|f| e.id.touches(f)))
                    .map(EdgeInfo::from)
                    .collect(),
                vertices: vertices.len(),
            })
        },
    ));

    r.register(TypedOp::new(
        "design.fillet",
        "Round edges",
        "Creates a `design.fillet` feature: the given edges of a body (by persistent name, \
         or every edge of the given faces) are rounded with a constant radius — material \
         is removed on convex edges and added on concave ones. Chains of edges meeting \
         tangentially are rounded in one sweep; where three rounded edges meet at a \
         box-like corner, a spherical corner patch is built. The round is faceted within \
         `tolerance`. The references are re-resolved at every recompute (exact name → \
         lineage → geometry); if one is lost the feature is marked `needs repair` (see \
         design.repair.list). Nothing is created if the fillet fails (radius too large…).",
        Risk::Write,
        vec![
            (
                "Round one edge",
                json!({"edges": ["Extrude1/end & Extrude1/side[0:1]"], "radius": "2 mm"}),
            ),
            (
                "Round every edge of the top face",
                json!({"target": "Extrude1", "faces": ["Extrude1/end"], "radius": "fillet_r"}),
            ),
        ],
        |s, p: FilletOpParams| {
            recompute(s);
            let tip = target_tip(s, p.target.as_deref())?;
            let built = shape(s, tip)?;
            let body = find_body(
                &s.doc,
                &s.doc.get(tip).map(|o| o.name.clone()).unwrap_or_default(),
            )
            .map(|b| b.name)
            .unwrap_or_default();
            let sel = capture(&built, &body, &p.edges, &p.faces)?;
            let name = new_name(s, p.name.clone(), "Fillet")?;
            let mut o = Object::new(FILLET_KIND, name.clone())
                .with("target", Value::Ref(tip))
                .with(
                    "edges",
                    Value::Json(serde_json::to_value(&sel).map_err(fail)?),
                )
                .with("radius", expr_value(&p.radius, "radius", "mm")?);
            if let Some(t) = &p.tolerance {
                o = o.with("tolerance", expr_value(t, "tolerance", "mm")?);
            }
            if !p.tangent {
                o = o.with("tangent", Value::Bool(false));
            }
            add_dressup(s, o, format!("Fillet {body}"), "fillet")
        },
    ));

    r.register(TypedOp::new(
        "design.chamfer",
        "Bevel edges",
        "Creates a `design.chamfer` feature: the given edges (by persistent name, or every \
         edge of the given faces) are bevelled exactly, with equal distances on both \
         faces or a distance on `reference_face` and an `angle` from it. Convex edges \
         lose material, concave edges gain it. References are re-resolved at every \
         recompute; a lost reference marks the feature `needs repair`. Nothing is \
         created if the chamfer fails.",
        Risk::Write,
        vec![
            (
                "1 mm × 45° on two edges",
                json!({"edges": ["Extrude1/end & Extrude1/side[0:0]", "Extrude1/end & Extrude1/side[0:2]"], "distance": 1}),
            ),
            (
                "2 mm on the top face at 30°",
                json!({"edges": ["Extrude1/end & Extrude1/side[0:1]"], "distance": "2 mm", "angle": "30 deg", "reference_face": "Extrude1/end"}),
            ),
        ],
        |s, p: ChamferOpParams| {
            recompute(s);
            let tip = target_tip(s, p.target.as_deref())?;
            let built = shape(s, tip)?;
            let body = find_body(&s.doc, &s.doc.get(tip).map(|o| o.name.clone()).unwrap_or_default())
                .map(|b| b.name)
                .unwrap_or_default();
            let sel = capture(&built, &body, &p.edges, &p.faces)?;
            let name = new_name(s, p.name.clone(), "Chamfer")?;
            let mut o = Object::new(CHAMFER_KIND, name.clone())
                .with("target", Value::Ref(tip))
                .with("edges", Value::Json(serde_json::to_value(&sel).map_err(fail)?))
                .with("distance", expr_value(&p.distance, "distance", "mm")?);
            if let Some(a) = &p.angle {
                o = o.with("angle", expr_value(a, "angle", "deg")?);
            }
            if let Some(f) = &p.reference_face {
                let id: TopoId = f.trim().parse().map_err(fail)?;
                o = o.with("reference_face", Value::Text(id.to_string()));
            }
            if !p.tangent {
                o = o.with("tangent", Value::Bool(false));
            }
            add_dressup(s, o, format!("Chamfer {body}"), "chamfer")
        },
    ));

    r.register(TypedOp::new(
        "design.repair.list",
        "Which features need repair?",
        "Recomputes and, for every feature holding persistent references (fillets and \
         chamfers: edges; shells: open faces; holes, sketches on a face, `up_to_face` \
         extrusions, mirrors and construction geometry: faces, edges, vertices) — or one \
         feature — reports how each stored reference resolves on its body (exact, \
         lineage, geometric) and which ones are lost, with ranked replacement candidates \
         (closest first, those sharing a face with the lost entity first). Reconnect a \
         lost reference with design.repair (`key` names the property).",
        Risk::Read,
        vec![
            ("Every feature", json!({})),
            ("One feature", json!({"feature": "Fillet1"})),
        ],
        |s, p: RepairListParams| repair_list(s, p.feature.as_deref()),
    ));

    r.register(TypedOp::new(
        "design.repair",
        "Reconnect a lost reference",
        "Replaces (or removes) one stored reference of a feature — the reconnection step \
         of the \"needs repair\" state. `key` is the property holding it (default: \
         `edges` for fillets / chamfers, `faces` for shells, else `face`); the new edge or \
         face is taken from the current body, its geometric signature captured. With \
         `add`, the new edge, face or vertex is appended as one more reference (editing \
         a fillet, chamfer or shell). Returns the feature's state after recompute.",
        Risk::Write,
        vec![
            (
                "Reconnect reference 0 to another edge",
                json!({"feature": "Fillet1", "reference": 0, "edge": "Extrude1/end & Extrude1/side[0:4]"}),
            ),
            (
                "Drop a reference",
                json!({"feature": "Fillet1", "reference": 1, "remove": true}),
            ),
            (
                "Round one more edge",
                json!({"feature": "Fillet1", "add": true, "edge": "Extrude1/end & Extrude1/side[0:2]"}),
            ),
            (
                "Move a hole to another face",
                json!({"feature": "Hole1", "key": "face", "reference": 0, "face": "Extrude1/start"}),
            ),
        ],
        |s, p: RepairParams| {
            recompute(s);
            let o = s.doc.resolve(&p.feature)?.clone();
            if o.kind == crate::assembly::MATE_KIND {
                return repair_mate(s, &o, &p);
            }
            let keys = reference_keys(&o);
            if keys.is_empty() {
                return Err(fail(format!(
                    "`{}` is a {}: it holds no persistent reference to repair",
                    p.feature, o.kind
                )));
            }
            let (key, support) = match &p.key {
                Some(k) => *keys.iter().find(|(x, _)| x == k).ok_or_else(|| {
                    fail(format!(
                        "`{}` has no reference property `{k}` (it has: {})",
                        p.feature,
                        keys.iter().map(|(x, _)| *x).collect::<Vec<_>>().join(", ")
                    ))
                })?,
                None => keys[0],
            };
            let mut sels = selections_at(&o, key).map_err(fail)?;
            if p.add && p.remove {
                return Err(fail("give either `add` or `remove`, not both"));
            }
            if p.add && matches!(key, "face" | "face2" | "edge" | "vertex" | "up_to_face") {
                return Err(fail(format!(
                    "`{key}` holds a single reference: replace it instead of adding one"
                )));
            }
            // Ajout : l'index désigne la place après la dernière référence.
            let slot = if p.add { sels.len() } else { p.reference };
            if !p.add && p.reference >= sels.len() {
                return Err(fail(format!(
                    "`{}` has {} reference(s) in `{key}`: index {} does not exist",
                    p.feature,
                    sels.len(),
                    p.reference
                )));
            }
            if p.remove {
                if sels.len() == 1 && key != "faces" {
                    return Err(fail(
                        "cannot remove the only reference: delete the feature instead",
                    ));
                }
                sels.remove(p.reference);
            } else {
                let support =
                    support.ok_or_else(|| fail(format!("`{}` has no body", p.feature)))?;
                let target = shape(s, live_support(s, support))?;
                if key == "vertex" || p.vertex.is_some() {
                    let v = match (&p.vertex, key) {
                        (Some(v), "vertex") if p.edge.is_none() && p.face.is_none() => v,
                        (_, "vertex") => return Err(fail("`vertex` holds a vertex: give `vertex`")),
                        _ => return Err(fail(format!("`{key}` does not hold a vertex"))),
                    };
                    let id: kernel_api::VertexId = v.trim().parse().map_err(fail)?;
                    let d = target
                        .solid
                        .topology()
                        .vertex_descriptors()
                        .into_iter()
                        .find(|d| d.id == id)
                        .ok_or_else(|| fail(format!("the body has no vertex `{id}`")))?;
                    put(&mut sels, slot, crate::datum::vertex_selection(&d));
                } else {
                let edges: Vec<String> = p.edge.iter().cloned().collect();
                let faces: Vec<String> = p.face.iter().cloned().collect();
                if edges.len() + faces.len() != 1 {
                    return Err(fail("give exactly one of `edge`, `face` or `remove`"));
                }
                if key != "edges" && key != "edge" && !edges.is_empty() {
                    return Err(fail(format!("`{key}` holds faces: give `face`")));
                }
                if key == "edge" && !faces.is_empty() {
                    return Err(fail("`edge` holds an edge: give `edge`"));
                }
                let mut new = capture(&target, &p.feature, &edges, &faces)?;
                if p.add && sels.iter().any(|x| x.id == new[0].id) {
                    return Err(fail(format!(
                        "`{}` already holds `{}`",
                        p.feature, new[0].id
                    )));
                }
                put(&mut sels, slot, new.remove(0));
                }
            }
            let id = o.id;
            let origin = s.origin.clone();
            let json = serde_json::to_value(&sels).map_err(fail)?;
            // Désactivée par design.remove : réparer la réactive, avec les fonctions
            // désactivées seulement parce qu'elles l'utilisaient.
            let mut reenable: Vec<ObjectId> = Vec::new();
            if disabled_reason(&o).is_some() {
                reenable.push(id);
                let because = crate::rebuild::uses_disabled(&o.name);
                reenable.extend(
                    s.doc
                        .objects()
                        .filter(|x| {
                            disabled_reason(x).is_some_and(|f| {
                                f.is(&because.code) && f.params.get("input") == because.params.get("input")
                            })
                        })
                        .map(|x| x.id),
                );
            }
            s.doc
                .transact(format!("Repair {}", p.feature), origin, |t| {
                    t.set(id, key, Some(Value::Json(json)))?;
                    for x in &reenable {
                        t.set_suppressed(*x, false)?;
                        t.set(*x, crate::rebuild::DISABLED_REASON, None)?;
                        t.set(*x, crate::rebuild::DISABLED_FAULT, None)?;
                    }
                    Ok::<_, gustave_document::DocError>(())
                })?;
            recompute(s);
            let (state, message) = state_of(s, id);
            let (message, code) = split(message);
            Ok(RepairResult {
                feature: p.feature.clone(),
                references: sels,
                state,
                message,
                code,
            })
        },
    ));
}

/// `design.repair` on a mate: the reference of `entity1` / `entity2` is replaced by a
/// face or a datum of the occurrence's part, then the placements are solved again (one
/// undo step).
fn repair_mate(s: &mut Session, o: &Object, p: &RepairParams) -> Result<RepairResult, OpError> {
    let key = match p.key.as_deref() {
        Some(k @ ("entity1" | "entity2")) => k.to_string(),
        Some(k) => {
            return Err(fail(format!(
                "`{}` has no reference property `{k}` (a mate has `entity1` and `entity2`)",
                o.name
            )));
        }
        None => {
            let (_, lost) = crate::assembly::mate::mate_references(&s.doc, o).map_err(fail)?;
            lost.first()
                .map_or_else(|| "entity1".to_string(), |l| l.key.clone())
        }
    };
    if p.remove || p.edge.is_some() || p.vertex.is_some() {
        return Err(fail(
            "a mate reference is a face or a datum of the part: give `face` or `datum`",
        ));
    }
    let occ_key = if key == "entity1" {
        "occurrence1"
    } else {
        "occurrence2"
    };
    let occ = match o.props.get(occ_key) {
        Some(Value::Ref(id)) => *id,
        _ => return Err(fail(format!("`{}` has no `{occ_key}`", o.name))),
    };
    let data = crate::assembly::component_of(&s.doc, occ).map_err(fail)?;
    let sel = crate::assembly::mate::capture_entity(&data, p.face.as_deref(), p.datum.as_deref())
        .map_err(fail)?;
    let json = serde_json::to_value(vec![&sel]).map_err(fail)?;
    let id = o.id;
    let origin = s.origin.clone();
    let features = &s.features;
    let label = format!("Repair {}", o.name);
    s.doc.group(label.clone(), origin.clone(), |doc| {
        doc.transact(label.clone(), origin.clone(), |t| {
            t.set(id, &key, Some(Value::Json(json)))
        })?;
        doc.recompute(features);
        let sol = crate::assembly::solve_document(doc, None);
        if !sol.moved.is_empty() {
            doc.transact(label, origin, |t| {
                for (oid, pose) in &sol.moved {
                    t.set(*oid, "placement", Some(Value::Json(pose.to_json())))?;
                }
                Ok::<_, gustave_document::DocError>(())
            })?;
            doc.recompute(features);
        }
        Ok::<_, OpError>(())
    })?;
    let (state, message) = state_of(s, id);
    let (message, code) = split(message);
    Ok(RepairResult {
        feature: o.name.clone(),
        references: vec![sel],
        state,
        message,
        code,
    })
}

/// Properties of a feature holding persistent references, with the body feature they
/// refer to.
pub(crate) fn reference_keys(o: &Object) -> Vec<(&'static str, Option<ObjectId>)> {
    let target = match o.props.get("target") {
        Some(Value::Ref(id)) => Some(*id),
        _ => None,
    };
    if is_dressup_kind(&o.kind) {
        return vec![("edges", crate::feature::chain_target(o))];
    }
    let mut out = Vec::new();
    if o.kind == crate::bodyops::SHELL_KIND {
        out.push(("faces", target));
    }
    let support = crate::placement::support_of(o);
    let face_body = if crate::bodyops::is_body_op_kind(&o.kind) {
        target
    } else {
        support
    };
    let own = |k: &str| match o.props.get(k) {
        Some(Value::Ref(id)) => Some(*id),
        _ => None,
    };
    for key in ["face", "edge", "vertex"] {
        if o.props.contains_key(key) {
            // Arête d'un plan de construction (lot M1) : son corps propre.
            let body = match key {
                "edge" => own("edge_support").or(face_body),
                _ => face_body,
            };
            out.push((key, body));
        }
    }
    // Seconde face d'un plan médian (lot M1).
    if o.props.contains_key("face2") {
        out.push(("face2", own("support2")));
    }
    if o.props.contains_key("up_to_face") {
        out.push(("up_to_face", target));
    }
    out
}

/// Resolution of the references stored under `key` (statuses, lost references).
fn check_key(
    o: &Object,
    key: &'static str,
    target: &BuiltShape,
) -> Result<(Vec<SelectionStatus>, Vec<LostReference>), String> {
    let tag = |mut l: LostReference| {
        l.key = key.to_string();
        l
    };
    if key == "edges" {
        let sels = selections_of(o)?;
        return match crate::dressup::resolve_selections(target, &sels) {
            Ok((_, st)) => Ok((st, Vec::new())),
            Err(_) => Ok((Vec::new(), lost_references(target, &sels)?)),
        };
    }
    let sels = selections_at(o, key)?;
    let result = if key == "vertex" {
        sels.first()
            .map(|sel| crate::datum::resolve_vertex(target, sel).map(|(id, _)| vec![vec![id]]))
            .unwrap_or(Ok(Vec::new()))
    } else if key == "edge" {
        sels.first()
            .map(|sel| {
                crate::placement::resolve_edge(target, sel)
                    .map(|ids| vec![ids.iter().map(ToString::to_string).collect::<Vec<_>>()])
            })
            .unwrap_or(Ok(Vec::new()))
    } else {
        crate::placement::resolve_faces(target, &sels).map(|all| {
            all.iter()
                .map(|ids| ids.iter().map(ToString::to_string).collect())
                .collect()
        })
    };
    match result {
        Ok(all) => Ok((
            all.into_iter()
                .zip(&sels)
                .enumerate()
                .map(|(i, (ids, sel))| SelectionStatus {
                    key: key.to_string(),
                    index: i,
                    id: sel.id.clone(),
                    step: if ids.first() == Some(&sel.id) {
                        "exact".into()
                    } else {
                        "lineage or geometric".into()
                    },
                    edges: ids,
                })
                .collect(),
            Vec::new(),
        )),
        Err(SelectionError::Lost(l)) => Ok((Vec::new(), l.into_iter().map(tag).collect())),
        Err(SelectionError::Invalid(m)) => Err(m),
    }
}

/// Outcome of [`auto_repair`].
#[derive(Debug, Default)]
pub(crate) struct AutoRepair {
    /// New values of the reference properties.
    pub edits: Vec<(&'static str, Value)>,
    /// `lost → new` reconnections (unique related candidate).
    pub reconnected: Vec<String>,
    /// Lost references dropped (others of the same property still resolve).
    pub dropped: Vec<String>,
    /// Lost references left to the user (none or several candidates).
    pub unresolved: Vec<String>,
}

/// Repairs what can be repaired without asking after a deletion: in `edges` (fillets,
/// chamfers) and `faces` (shells), lost references are dropped while others still
/// resolve; any other lost reference (or the last ones of `edges` / `faces`) is
/// reconnected when exactly one candidate shares its lineage. Nothing is written: the
/// caller stores [`AutoRepair::edits`].
pub(crate) fn auto_repair(s: &mut Session, o: &Object) -> Result<AutoRepair, String> {
    let mut out = AutoRepair::default();
    for (key, support) in reference_keys(o) {
        let Some(support) = support else { continue };
        let Ok(target) = shape(s, live_support(s, support)) else {
            continue;
        };
        let (_, lost) = check_key(o, key, &target)?;
        if lost.is_empty() {
            continue;
        }
        let mut sels = if key == "edges" {
            selections_of(o)?
        } else {
            selections_at(o, key)?
        };
        // Congés, chanfreins, coques : on garde les références qui se résolvent encore.
        let multi = matches!(key, "edges" | "faces");
        let mut drop: Vec<usize> = Vec::new();
        let mut unresolved = Vec::new();
        for l in &lost {
            if multi && sels.len() > lost.len() {
                drop.push(l.index);
                out.dropped.push(l.id.clone());
                continue;
            }
            let want = if matches!(key, "edges" | "edge") {
                "edge"
            } else {
                "face"
            };
            let related: Vec<_> = l.candidates.iter().filter(|c| c.related).collect();
            let fixed = match related.as_slice() {
                [c] if key != "vertex" && c.kind == want => {
                    let (edges, faces) = if want == "edge" {
                        (vec![c.id.clone()], Vec::new())
                    } else {
                        (Vec::new(), vec![c.id.clone()])
                    };
                    capture(&target, &o.name, &edges, &faces)
                        .ok()
                        .and_then(|mut v| (!v.is_empty()).then(|| v.remove(0)))
                        .map(|sel| (sel, c.id.clone()))
                }
                _ => None,
            };
            match fixed {
                Some((sel, id)) if l.index < sels.len() => {
                    sels[l.index] = sel;
                    out.reconnected.push(format!("`{}` → `{id}`", l.id));
                }
                _ => unresolved.push(format!("`{}`", l.id)),
            }
        }
        if !unresolved.is_empty() {
            out.unresolved.extend(unresolved);
            continue;
        }
        drop.sort_unstable();
        for i in drop.into_iter().rev() {
            if i < sels.len() {
                sels.remove(i);
            }
        }
        let json = serde_json::to_value(&sels).map_err(|e| e.to_string())?;
        out.edits.push((key, Value::Json(json)));
    }
    Ok(out)
}
