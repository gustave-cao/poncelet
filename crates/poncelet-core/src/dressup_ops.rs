//! Operations on edges, fillets and chamfers: `design.edge.list`, `design.fillet`,
//! `design.chamfer`, `design.repair.list`, `design.repair`.

use crate::body::{find_body, last_body_tip};
use crate::cache::BuiltShape;
use crate::dressup::{
    CHAMFER_KIND, EdgeSelection, FILLET_KIND, LostReference, SelectKind, SelectionStatus,
    is_dressup_kind, is_repair_message, lost_references, selections_of, shape_edges,
};
use crate::ops::{expr_value, fail, new_name, recompute, shape};
use gustave_api::{Created, OpError, Registry, Risk, Session, TypedOp};
use gustave_document::{Object, ObjectId, ObjectState, Value};
use kernel_api::{EdgeDescriptor, EdgeId, TopoId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;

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
    /// Only this feature (default: every fillet and chamfer).
    #[serde(default)]
    feature: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct FeatureRepair {
    /// Feature name.
    feature: String,
    /// Object kind.
    kind: String,
    /// `ok`, `needs repair`, `error` or `blocked`.
    state: String,
    /// Error message, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    /// How each stored reference resolves now.
    resolved: Vec<SelectionStatus>,
    /// References that need repair, with ranked candidates.
    lost: Vec<LostReference>,
}

#[derive(Serialize, JsonSchema)]
struct RepairList {
    /// Number of features that need repair.
    needs_repair: usize,
    /// Per fillet / chamfer.
    features: Vec<FeatureRepair>,
}

#[derive(Deserialize, JsonSchema)]
struct RepairParams {
    /// Fillet or chamfer to repair.
    feature: String,
    /// Index of the stored reference (see design.repair.list).
    reference: usize,
    /// New edge (persistent name of an edge of the target body).
    #[serde(default)]
    edge: Option<String>,
    /// New face (every edge of this face) instead of an edge.
    #[serde(default)]
    face: Option<String>,
    /// Remove the reference instead of replacing it.
    #[serde(default)]
    remove: bool,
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

fn state_of(s: &Session, id: ObjectId) -> (String, Option<String>) {
    if s.doc.is_rolled_back(id) {
        return ("rolled back".into(), None);
    }
    match s.doc.state(id) {
        ObjectState::Ok => ("ok".into(), None),
        ObjectState::Error(m) if is_repair_message(&m) => ("needs repair".into(), Some(m)),
        ObjectState::Error(m) => ("error".into(), Some(m)),
        ObjectState::Blocked(m) => ("blocked".into(), Some(m)),
        ObjectState::Dirty => ("dirty".into(), None),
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
        Some(Value::List(l)) => l.iter().map(ToString::to_string).collect(),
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

/// Target feature and current shape of a dress-up feature.
fn dressup_target(s: &mut Session, o: &Object) -> Result<(ObjectId, Arc<BuiltShape>), OpError> {
    let t = crate::feature::chain_target(o)
        .ok_or_else(|| fail(format!("`{}` has no target body", o.name)))?;
    Ok((t, shape(s, t)?))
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
            add_dressup(s, o, format!("Chamfer {body}"), "chamfer")
        },
    ));

    r.register(TypedOp::new(
        "design.repair.list",
        "Which fillets / chamfers need repair?",
        "Recomputes and, for every fillet and chamfer (or one), reports how each stored \
         edge reference resolves on the current target body (exact, lineage, geometric) \
         and which ones are lost, with ranked replacement candidates (closest first, \
         those sharing a face with the lost edge first). Reconnect a lost reference with \
         design.repair.",
        Risk::Read,
        vec![
            ("Every fillet and chamfer", json!({})),
            ("One feature", json!({"feature": "Fillet1"})),
        ],
        |s, p: RepairListParams| {
            recompute(s);
            let list: Vec<Object> = s
                .doc
                .objects()
                .filter(|o| is_dressup_kind(&o.kind) && !o.suppressed)
                .filter(|o| p.feature.is_some() || !s.doc.is_rolled_back(o.id))
                .filter(|o| p.feature.as_ref().is_none_or(|f| &o.name == f))
                .cloned()
                .collect();
            if let Some(f) = &p.feature
                && list.is_empty()
            {
                return Err(fail(format!("`{f}` is not a fillet or chamfer")));
            }
            let mut out = Vec::new();
            for o in list {
                let (state, message) = state_of(s, o.id);
                let sels = selections_of(&o).map_err(fail)?;
                let (mut resolved, mut lost) = (Vec::new(), Vec::new());
                if let Ok((_, target)) = dressup_target(s, &o) {
                    match crate::dressup::resolve_selections(&target, &sels) {
                        Ok((_, st)) => resolved = st,
                        Err(_) => lost = lost_references(&target, &sels).map_err(fail)?,
                    }
                }
                out.push(FeatureRepair {
                    feature: o.name.clone(),
                    kind: o.kind.clone(),
                    state,
                    message,
                    resolved,
                    lost,
                });
            }
            Ok(RepairList {
                needs_repair: out.iter().filter(|f| f.state == "needs repair").count(),
                features: out,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.repair",
        "Reconnect a lost edge reference",
        "Replaces (or removes) one stored edge reference of a fillet or chamfer — the \
         reconnection step of the \"needs repair\" state. The new edge or face is taken \
         from the current target body, its geometric signature captured. Returns the \
         feature's state after recompute.",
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
        ],
        |s, p: RepairParams| {
            recompute(s);
            let o = s.doc.resolve(&p.feature)?.clone();
            if !is_dressup_kind(&o.kind) {
                return Err(fail(format!(
                    "`{}` is a {}, not a fillet or chamfer",
                    p.feature, o.kind
                )));
            }
            let mut sels = selections_of(&o).map_err(fail)?;
            if p.reference >= sels.len() {
                return Err(fail(format!(
                    "`{}` has {} reference(s): index {} does not exist",
                    p.feature,
                    sels.len(),
                    p.reference
                )));
            }
            if p.remove {
                if sels.len() == 1 {
                    return Err(fail(
                        "cannot remove the only reference: delete the feature instead",
                    ));
                }
                sels.remove(p.reference);
            } else {
                let (_, target) = dressup_target(s, &o)?;
                let edges: Vec<String> = p.edge.iter().cloned().collect();
                let faces: Vec<String> = p.face.iter().cloned().collect();
                if edges.len() + faces.len() != 1 {
                    return Err(fail("give exactly one of `edge`, `face` or `remove`"));
                }
                let mut new = capture(&target, &p.feature, &edges, &faces)?;
                sels[p.reference] = new.remove(0);
            }
            let id = o.id;
            let origin = s.origin.clone();
            let json = serde_json::to_value(&sels).map_err(fail)?;
            s.doc
                .transact(format!("Repair {}", p.feature), origin, |t| {
                    t.set(id, "edges", Some(Value::Json(json)))
                })?;
            recompute(s);
            let (state, message) = state_of(s, id);
            Ok(RepairResult {
                feature: p.feature.clone(),
                references: sels,
                state,
                message,
            })
        },
    ));
}
