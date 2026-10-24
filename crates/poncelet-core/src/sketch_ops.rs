//! Operations on sketch supports and sketch points (doc 17, E-10 / E-15):
//! `design.sketch.create`, `design.sketch.place`, `design.sketch.support`,
//! `design.sketch.points`.

use crate::feature::SKETCH_KIND;
use crate::feature_ops::{add_checked, capture_face, placement_props, plane_ref};
use crate::ops::{PlacementArgs, fail, new_name, recompute, shape, sketch_id};
use crate::placement::{Frame, planar_faces};
use crate::profile::SketchPlane;
use crate::sketch_place::{SketchPoint, display_frame, has_placement, sketch_points};
use gustave_api::{Created, OpError, Registry, Risk, Session, TypedOp};
use gustave_document::{Object, ObjectId, ObjectState, Value};
use kernel_api::TopoId;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Deserialize, JsonSchema)]
struct SupportArgs {
    /// Base plane `XY`, `XZ`, `YZ` or a construction plane name.
    #[serde(default)]
    plane: Option<String>,
    /// Or a planar face of a body (persistent name, e.g. `Extrude1/end`).
    #[serde(default)]
    face: Option<String>,
    /// Body holding `face` (default: the latest body that has it).
    #[serde(default)]
    body: Option<String>,
    /// Offset along the normal: number (mm) or expression.
    #[serde(default)]
    plane_offset: Option<serde_json::Value>,
}

#[derive(Deserialize, JsonSchema)]
struct CreateParams {
    /// Sketch name (generated when omitted: `Sketch1`…).
    #[serde(default)]
    name: Option<String>,
    /// Support (default: the base plane `XY`).
    #[serde(flatten)]
    support: SupportArgs,
    /// Also add the reference geometry (origin, axes, edges of the support face), as
    /// design.sketch.references does, in the same undo step.
    #[serde(default)]
    references: bool,
}

#[derive(Deserialize, JsonSchema)]
struct PlaceParams {
    /// Sketch to move to another support.
    sketch: String,
    /// New support.
    #[serde(flatten)]
    support: SupportArgs,
}

#[derive(Deserialize, JsonSchema)]
struct SupportQuery {
    /// An existing sketch: its current support and frame.
    #[serde(default)]
    sketch: Option<String>,
    /// Or a candidate support (as for design.sketch.create).
    #[serde(flatten)]
    support: SupportArgs,
}

/// Frame of a support, in mm.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct FrameInfo {
    /// Origin of the sketch coordinates.
    pub origin: [f64; 3],
    /// Sketch X axis.
    pub x: [f64; 3],
    /// Sketch Y axis.
    pub y: [f64; 3],
    /// Normal (`x × y`): the sketch is seen from this side.
    pub normal: [f64; 3],
}

impl From<Frame> for FrameInfo {
    fn from(f: Frame) -> Self {
        let a = |v: kernel_api::gustave_math::Vec3| [v.x, v.y, v.z];
        Self {
            origin: [f.origin.x, f.origin.y, f.origin.z],
            x: a(f.x),
            y: a(f.y),
            normal: a(f.normal),
        }
    }
}

/// Answer of `design.sketch.support`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct SupportInfo {
    /// The support can hold a sketch.
    pub valid: bool,
    /// Why not (or the "needs repair" message of a sketch whose face was lost).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Stable code of `message` (ADR-0021; `feature.needs_repair` for a lost face).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// `base_plane`, `construction_plane`, `face`, `feature` (a sketch without support
    /// placed by the feature using it) or `default` (`XY`).
    pub kind: String,
    /// `XY`, the construction plane name or the face name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub support: Option<String>,
    /// Body holding the face.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Sketch frame.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<FrameInfo>,
    /// View direction to look at the sketch face on (= −normal).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view_direction: Option<[f64; 3]>,
    /// Up direction of that view (= sketch Y axis).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view_up: Option<[f64; 3]>,
}

impl SupportInfo {
    fn invalid(
        kind: &str,
        support: Option<String>,
        why: impl Into<gustave_document::Fault>,
    ) -> Self {
        let why = why.into();
        Self {
            valid: false,
            message: Some(why.message),
            code: Some(why.code),
            kind: kind.into(),
            support,
            body: None,
            frame: None,
            view_direction: None,
            view_up: None,
        }
    }

    fn with_frame(kind: &str, support: Option<String>, body: Option<String>, f: Frame) -> Self {
        Self {
            valid: true,
            message: None,
            code: None,
            kind: kind.into(),
            support,
            body,
            view_direction: Some([-f.normal.x, -f.normal.y, -f.normal.z]),
            view_up: Some([f.y.x, f.y.y, f.y.z]),
            frame: Some(f.into()),
        }
    }
}

#[derive(Serialize, JsonSchema)]
struct SketchPlaced {
    /// Sketch name.
    name: String,
    /// Its support and frame.
    support: SupportInfo,
    /// Features using the sketch that keep a placement of their own (they ignore the
    /// sketch support).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    overridden_by: Vec<String>,
    /// Objects created (uniform form; empty for design.sketch.place).
    created: Vec<Created>,
}

#[derive(Deserialize, JsonSchema)]
struct PointsParams {
    /// Sketch name.
    sketch: String,
}

#[derive(Serialize, JsonSchema)]
struct PointsResult {
    /// Sketch name.
    sketch: String,
    /// Frame used for the 3D positions.
    frame: FrameInfo,
    /// Points (`<sketch>/P<id>`), in entity order.
    points: Vec<SketchPoint>,
}

/// Placement properties of a support (`plane: XY` when nothing is given). `avoid`: the
/// sketch being placed — a face is then taken on the latest body version that does not
/// depend on it (a hole made from the sketch cannot hold it: that would be a cycle).
fn support_object(
    s: &mut Session,
    o: Object,
    a: &SupportArgs,
    avoid: Option<ObjectId>,
) -> Result<Object, OpError> {
    let plane = if a.plane.is_none() && a.face.is_none() {
        Some("XY".to_string())
    } else {
        a.plane.clone()
    };
    let place = PlacementArgs {
        plane: &plane,
        plane_offset: &a.plane_offset,
        face: &a.face,
        body: &a.body,
    };
    let (Some(sketch), Some(face)) = (avoid, a.face.as_deref()) else {
        return placement_props(s, o, &place, None);
    };
    let users = dependants_of(&s.doc, sketch);
    let tips: Vec<ObjectId> = match a.body.as_deref() {
        Some(b) => vec![crate::feature_ops::body_tip(s, b)?],
        None => crate::body::bodies(&s.doc)
            .iter()
            .rev()
            .filter_map(|b| b.tip_id())
            .collect(),
    };
    let mut last = None;
    for tip in tips {
        // Version du corps la plus récente qui n'utilise pas l'esquisse.
        let mut cur = Some(tip);
        while let Some(c) = cur.filter(|c| users.contains(c)) {
            cur = s.doc.get(c).and_then(crate::feature::chain_target);
        }
        let Some(cur) = cur else { continue };
        let unplaced = PlacementArgs {
            body: &None,
            ..place
        };
        match capture_face(s, None, Some(cur), face) {
            Ok(_) => return placement_props(s, o, &unplaced, Some(cur)),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| {
        fail(format!(
            "no body version without `{}` has the face `{face}`",
            s.doc
                .get(sketch)
                .map(|x| x.name.clone())
                .unwrap_or_default()
        ))
    }))
}

/// Every object depending, directly or not, on `id`.
fn dependants_of(doc: &gustave_document::Document, id: ObjectId) -> Vec<ObjectId> {
    let mut out: Vec<ObjectId> = Vec::new();
    let mut queue = vec![id];
    while let Some(x) = queue.pop() {
        for u in doc.dependants(x) {
            if !out.contains(&u) {
                out.push(u);
                queue.push(u);
            }
        }
    }
    out
}

/// Support of a sketch object after recompute.
fn sketch_support(s: &Session, id: ObjectId) -> SupportInfo {
    let Some(o) = s.doc.get(id) else {
        return SupportInfo::invalid("default", None, "the sketch no longer exists");
    };
    let name = |r: ObjectId| s.doc.get(r).map(|x| x.name.clone());
    let (kind, support, body) = match (o.props.get("face"), o.props.get("plane")) {
        (Some(Value::Json(j)), _) => (
            "face",
            j.get(0)
                .and_then(|f| f.get("id"))
                .and_then(|v| v.as_str())
                .map(str::to_string),
            match o.props.get("support") {
                Some(Value::Ref(b)) => {
                    name(*b).map(|n| crate::find_body(&s.doc, &n).map(|b| b.name).unwrap_or(n))
                }
                _ => None,
            },
        ),
        (_, Some(Value::Text(t))) => ("base_plane", Some(t.clone()), None),
        (_, Some(Value::Ref(p))) => ("construction_plane", name(*p), None),
        _ => {
            return match crate::placement::sketch_frame(&s.doc, id) {
                Some(f) => SupportInfo::with_frame("feature", None, None, f),
                None => SupportInfo::with_frame(
                    "default",
                    Some("XY".into()),
                    None,
                    Frame::base(SketchPlane::XY, 0.0),
                ),
            };
        }
    };
    match s.doc.state(id) {
        ObjectState::Error(m) | ObjectState::Blocked(m) => {
            let mut info = SupportInfo::invalid(kind, support, m);
            info.body = body;
            info
        }
        _ => match crate::placement::sketch_frame(&s.doc, id) {
            Some(f) => SupportInfo::with_frame(kind, support, body, f),
            None => SupportInfo::invalid(kind, support, "the sketch has no frame yet"),
        },
    }
}

/// Validity and frame of a candidate support (nothing is created).
fn candidate_support(s: &mut Session, a: &SupportArgs) -> Result<SupportInfo, OpError> {
    let offset = match &a.plane_offset {
        None => 0.0,
        Some(v) => {
            let e = crate::ops::expr_value(v, "plane_offset", "mm")?;
            let q = match e {
                Value::Quantity(q) => q,
                Value::Expr(src) => gustave_document::EvalContext::evaluate_in(&s.doc, &src)
                    .map_err(|m| fail(format!("`plane_offset`: {m}")))?,
                _ => return Err(fail("`plane_offset` must be a length")),
            };
            q.base_value()
        }
    };
    match (&a.plane, &a.face) {
        (Some(_), Some(_)) => Err(fail("give either `plane` or `face`, not both")),
        (Some(p), None) => {
            if let Ok(bp) = p.parse::<SketchPlane>() {
                return Ok(SupportInfo::with_frame(
                    "base_plane",
                    Some(bp.to_string()),
                    None,
                    Frame::base(bp, offset),
                ));
            }
            let v = match plane_ref(s, p, "plane") {
                Ok(v) => v,
                Err(e) => {
                    return Ok(SupportInfo::invalid(
                        "construction_plane",
                        Some(p.clone()),
                        e.to_string(),
                    ));
                }
            };
            let Value::Ref(id) = v else {
                return Err(fail("unexpected plane value"));
            };
            match s.doc.outputs(id).and_then(|out| out.get("frame")) {
                Some(Value::Json(j)) => match Frame::from_json(j) {
                    Some(f) => Ok(SupportInfo::with_frame(
                        "construction_plane",
                        Some(p.clone()),
                        None,
                        f.offset(offset),
                    )),
                    None => Err(fail("unreadable construction plane")),
                },
                _ => Ok(SupportInfo::invalid(
                    "construction_plane",
                    Some(p.clone()),
                    format!("construction plane `{p}` has no geometry (is it in error?)"),
                )),
            }
        }
        (None, Some(face)) => {
            let (support, sel) = match capture_face(s, a.body.as_deref(), None, face) {
                Ok(x) => x,
                Err(e) => {
                    return Ok(SupportInfo::invalid(
                        "face",
                        Some(face.clone()),
                        e.to_string(),
                    ));
                }
            };
            let built = shape(s, support)?;
            let ids = [sel.id.parse::<TopoId>().map_err(fail)?];
            let body = s
                .doc
                .get(support)
                .map(|o| o.name.clone())
                .map(|n| crate::find_body(&s.doc, &n).map(|b| b.name).unwrap_or(n));
            match planar_faces(&built, &ids) {
                Ok((c, n)) => match Frame::canonical(c, n) {
                    Some(f) => Ok(SupportInfo::with_frame(
                        "face",
                        Some(sel.id.clone()),
                        body,
                        f.offset(offset),
                    )),
                    None => Ok(SupportInfo::invalid(
                        "face",
                        Some(sel.id),
                        format!("face `{face}` has no normal"),
                    )),
                },
                Err(m) => {
                    let mut info = SupportInfo::invalid("face", Some(sel.id), m);
                    info.body = body;
                    Ok(info)
                }
            }
        }
        (None, None) => Ok(SupportInfo::with_frame(
            "base_plane",
            Some("XY".into()),
            None,
            Frame::base(SketchPlane::XY, offset),
        )),
    }
}

/// Features using the sketch as profile with a placement of their own.
fn overridden_by(s: &Session, sketch: ObjectId) -> Vec<String> {
    s.doc
        .objects()
        .filter(|o| {
            crate::is_design_kind(&o.kind)
                && matches!(o.props.get("profile"), Some(Value::Ref(r)) if *r == sketch)
                && has_placement(o)
        })
        .map(|o| o.name.clone())
        .collect()
}

pub(crate) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.sketch.create",
        "New sketch on a support",
        "Creates an empty sketch on a support: a base plane (`plane`: `XY` default, `XZ`, \
         `YZ`), a construction plane (`plane`: its name) or a PLANAR FACE of a body \
         (`face`, persistent name; `body` if several bodies have it), optionally offset \
         (`plane_offset`). The sketch frame is derived deterministically from the \
         support (canonical frame of a face: origin = projection of the world origin, x = \
         projection of X). The sketch follows its face when the body changes; if the \
         face disappears, the sketch needs repair (design.repair.list / design.repair). \
         Features using the sketch take its support unless they have a placement of \
         their own. Returns the frame and the view direction (normal to the sketch).",
        Risk::Write,
        vec![
            (
                "On the base plane XZ",
                json!({"name": "Side", "plane": "XZ"}),
            ),
            (
                "On the top face of a block",
                json!({"name": "Pocket", "face": "Extrude1/end"}),
            ),
            (
                "On a construction plane, offset",
                json!({"plane": "Plane1", "plane_offset": "2 mm"}),
            ),
        ],
        |s, p: CreateParams| {
            recompute(s);
            let name = new_name(s, p.name.clone(), "Sketch")?;
            let mut o = Object::new(SKETCH_KIND, name.clone()).with(
                "sketch",
                Value::Json(serde_json::to_value(gustave_sketch::Sketch::new()).map_err(fail)?),
            );
            o = support_object(s, o, &p.support, None)?;
            let created = vec![Created::object(&o)];
            // Références dans la même étape d'annulation que la création (R-102).
            let mark = s.doc.begin_group();
            let id = match add_checked(s, o, format!("Create sketch {name}")).and_then(|id| {
                if p.references {
                    s.doc.recompute(&s.features);
                    crate::sketch_refs::sync_references(s, id)?;
                }
                Ok(id)
            }) {
                Ok(id) => {
                    s.doc.commit_group_merged(mark)?;
                    id
                }
                Err(e) => {
                    s.doc.abort_group(mark)?;
                    return Err(e);
                }
            };
            Ok(SketchPlaced {
                name,
                support: sketch_support(s, id),
                overridden_by: Vec::new(),
                created,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.sketch.place",
        "Move a sketch to another support",
        "Changes the support of a sketch (base plane, construction plane or planar face, \
         as design.sketch.create), in one undo step; the features using it follow \
         (except those with a placement of their own, listed in `overridden_by`). \
         Refused, without change, if the new support cannot hold the sketch.",
        Risk::Write,
        vec![(
            "Move a sketch onto a face",
            json!({"sketch": "Sketch2", "face": "Extrude1/end"}),
        )],
        |s, p: PlaceParams| {
            recompute(s);
            let id = sketch_id(s, &p.sketch)?;
            let probe = support_object(s, Object::new(SKETCH_KIND, "probe"), &p.support, Some(id))?;
            let origin = s.origin.clone();
            let features = &s.features;
            let label = format!("Place sketch {}", p.sketch);
            s.doc.group(label.clone(), origin.clone(), |doc| {
                doc.transact(label, origin, |t| {
                    for k in ["plane", "face", "support", "plane_offset"] {
                        t.set(id, k, probe.props.get(k).cloned())?;
                    }
                    Ok::<_, gustave_document::DocError>(())
                })?;
                doc.recompute(features);
                match doc.state(id) {
                    ObjectState::Error(m) | ObjectState::Blocked(m) => Err(fail(m)),
                    _ => Ok(()),
                }
            })?;
            Ok(SketchPlaced {
                name: p.sketch,
                support: sketch_support(s, id),
                overridden_by: overridden_by(s, id),
                created: Vec::new(),
            })
        },
    ));

    r.register(TypedOp::new(
        "design.sketch.support",
        "Can this hold a sketch? (frame and view)",
        "Without changing anything: for an existing `sketch`, its support (base plane, \
         construction plane, face and body, or the feature placing it), state and frame; \
         for a candidate support (`plane` or `face` [+ `body`], `plane_offset`), whether \
         it can hold a sketch (a curved face cannot) and the frame it would get. Gives the \
         view direction (−normal) and up vector to orient the view normal to the sketch.",
        Risk::Read,
        vec![
            (
                "Is this face planar?",
                json!({"face": "Extrude1/side[1:3]"}),
            ),
            ("Where is this sketch?", json!({"sketch": "Sketch2"})),
        ],
        |s, p: SupportQuery| {
            recompute(s);
            match &p.sketch {
                Some(name) => {
                    let id = sketch_id(s, name)?;
                    Ok(sketch_support(s, id))
                }
                None => candidate_support(s, &p.support),
            }
        },
    ));

    r.register(TypedOp::new(
        "design.sketch.points",
        "Points of a sketch (3D references)",
        "Lists the points of a sketch as persistent references `<sketch>/P<id>`: role \
         (`isolated`, `center` of a circle or arc, `endpoint` of a line or arc), \
         construction flag, position in the sketch and in the part (mm). Use them as hole \
         positions (design.hole `points`, or `sketch` + `sketch_points`) or to place \
         construction points (design.point `sketch_point`); they follow the sketch.",
        Risk::Read,
        vec![("Points of a sketch", json!({"sketch": "HolePoints"}))],
        |s, p: PointsParams| {
            recompute(s);
            let id = sketch_id(s, &p.sketch)?;
            let points = sketch_points(&s.doc, id).map_err(fail)?;
            Ok(PointsResult {
                sketch: p.sketch,
                frame: display_frame(&s.doc, id).into(),
                points,
            })
        },
    ));
}
