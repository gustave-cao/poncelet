//! Screwing in assemblies: `design.fasten` (« Visser »), `design.fastener.insert` and the
//! bill of materials `design.assembly.bom` (lot L2 of doc 19, ADR-0033).
//!
//! Conception (français) : « visser dans ce trou » part d'un trou d'une occurrence (une
//! fonction Perçage de la pièce, modèle de l'ADR-0028 : entrée, nature, fond) et suit
//! son axe dans l'assemblage :
//!
//! 1. **la pile** : les trous des autres occurrences sur le même axe, percés dans le même
//!    sens, sont rangés par position le long de l'axe ; on remonte de plaque en plaque
//!    tant que la sortie d'un trou débouchant touche l'entrée du suivant (tolérance
//!    0,05 mm), et l'on descend de même jusqu'à un trou taraudé ou jusqu'au dernier trou
//!    débouchant ;
//! 2. **la vis** : la tête s'appuie sur le plan d'appui du trou du haut (fond du lamage,
//!    sinon la face percée), éventuellement par une rondelle ; dans un trou taraudé, la
//!    vis est liée par une **liaison hélicoïdale** (pas lu sur les deux filetages) ; sinon
//!    par une liaison coaxiale, avec, si demandé, rondelle et écrou de l'autre côté
//!    (écrou lié à la vis par une liaison hélicoïdale) ;
//! 3. **les propositions** : la taille vient du taraudage, sinon de la taille du trou de
//!    passage, sinon du diamètre ; la longueur est choisie dans la série usuelle de
//!    Cuvier — en prise d'au moins 1 × d (1,5 × d visés) sans toucher le fond d'un trou
//!    borgne, ou dépassant l'écrou d'un pas. Toute valeur donnée l'emporte ;
//! 4. **les vérifications** : vis trop longue pour le trou borgne, trop courte pour la
//!    longueur de prise minimale ou pour l'écrou, écrou demandé sur un trou qui ne
//!    débouche pas, tête cylindrique sur une fraisure : des avertissements codés
//!    (ADR-0021), jamais un refus.
//!
//! Les poses des nouvelles occurrences sont calculées exactement (les liaisons sont
//! satisfaites dès la création, le solveur n'a rien à faire : résultat déterministe au
//! bit près). Visser dans tous les trous d'une fonction de perçage est **une** opération
//! et **une** étape d'annulation, comme un seul trou.

use super::analysis::assembly_status;
use super::component::{
    COMPONENT_KIND, ComponentData, MATE_KIND, OCCURRENCE_KIND, PartHole, component_of,
    is_standard_component, occurrence_pose, occurrences,
};
use super::fastener::{
    self, AXIS_DATUM, DEFAULT_SCREW, FastenerKind, NUT_FAMILY, SEAT_DATUM, TOP_DATUM, WASHER_FAMILY,
};
use super::pose::{Pose, orthogonal};
use super::solver::MateKind;
use crate::dressup::{EdgeSelection, SelectKind};
use crate::ops::{fail, recompute};
use gustave_api::{Created, OpError, Registry, Risk, TypedOp};
use gustave_document::{DocError, Document, Fault, Object, ObjectId, ObjectState, Value};
use gustave_units::{Dimension, Quantity};
use kernel_api::gustave_math::{Point3, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;

/// Tolerance on the axis line of two holes of a stack (mm, and its sine for directions).
const AXIS_TOLERANCE: f64 = 0.01;
/// Gap allowed between the exit of a hole and the entry of the next one of a stack (mm).
const STACK_GAP: f64 = 0.05;
/// Minimum engagement in a tapped hole, as a multiple of the diameter.
const MIN_ENGAGEMENT: f64 = 1.0;
/// Engagement aimed at by the length proposal, as a multiple of the diameter.
const AIM_ENGAGEMENT: f64 = 1.5;

// ------------------------------------------------------------------ the stack

/// A hole of an occurrence, in world coordinates.
#[derive(Debug, Clone)]
struct WorldHole {
    occurrence: ObjectId,
    occurrence_name: String,
    hole: PartHole,
    /// Thread recorded on the hole (tapped holes).
    thread: Option<crate::threads::Thread>,
    /// Entry centre (world).
    centre: Point3,
    /// Position of the entry along the axis of the stack (mm).
    t: f64,
}

impl WorldHole {
    fn tapped(&self) -> bool {
        self.hole.nature == "tapped"
    }
    /// End of the matter below the entry (open holes).
    fn exit_t(&self) -> Option<f64> {
        if self.hole.open {
            self.hole.exit.map(|e| self.t + e)
        } else {
            None
        }
    }
    fn label(&self) -> String {
        format!(
            "{} · {} n°{}",
            self.occurrence_name,
            self.hole.feature,
            self.hole.index + 1
        )
    }
}

/// Holes of every evaluated occurrence (document order).
fn world_holes(doc: &Document) -> Vec<(WorldHole, Vec3)> {
    let mut out = Vec::new();
    for o in occurrences(doc) {
        if doc.state(o.id) != ObjectState::Ok {
            continue;
        }
        let (Ok(data), Ok(pose)) = (component_of(doc, o.id), occurrence_pose(o)) else {
            continue;
        };
        for h in &data.holes {
            let thread = data
                .threads
                .iter()
                .find(|t| t.feature == h.feature)
                .map(|t| t.thread.clone());
            out.push((
                WorldHole {
                    occurrence: o.id,
                    occurrence_name: o.name.clone(),
                    hole: h.clone(),
                    thread,
                    centre: pose.apply_point(h.axis_point),
                    t: 0.0,
                },
                pose.apply_vec(h.direction),
            ));
        }
    }
    out
}

/// The holes on the axis of `picked` (same direction), sorted along the axis, with the
/// position of each entry (`t`, 0 at the picked hole).
fn stack(all: &[(WorldHole, Vec3)], picked: &WorldHole, d: Vec3) -> Vec<WorldHole> {
    let mut list: Vec<WorldHole> = all
        .iter()
        .filter(|(h, dir)| {
            let u = h.centre - picked.centre;
            dir.dot(d) > 1.0 - 1e-9 && (u - d * u.dot(d)).length() < AXIS_TOLERANCE
        })
        .map(|(h, _)| {
            let mut h = h.clone();
            h.t = (h.centre - picked.centre).dot(d);
            h
        })
        .collect();
    list.sort_by(|a, b| a.t.total_cmp(&b.t));
    list
}

/// What a screw goes through and into, along the axis of a hole.
#[derive(Debug, Clone)]
struct Route {
    /// Hole whose seat carries the head (top of the stack).
    top: WorldHole,
    /// Tapped hole the screw is screwed into.
    tapped: Option<WorldHole>,
    /// Last open hole of the stack (the nut side), when no tapped hole is reached.
    bottom: Option<WorldHole>,
    /// The picked hole.
    picked: WorldHole,
}

fn same(a: &WorldHole, b: &WorldHole) -> bool {
    a.occurrence == b.occurrence && a.hole.feature == b.hole.feature && a.hole.index == b.hole.index
}

fn route(list: &[WorldHole], picked: &WorldHole) -> Route {
    let Some(start) = list.iter().find(|h| same(h, picked)).cloned() else {
        return Route {
            top: picked.clone(),
            tapped: picked.tapped().then(|| picked.clone()),
            bottom: None,
            picked: picked.clone(),
        };
    };
    // Vers le haut : la sortie d'un trou débouchant touche l'entrée de la plaque du dessous.
    let mut top = start.clone();
    for _ in 0..list.len() {
        let next = list.iter().find(|h| {
            !same(h, &top)
                && !h.tapped()
                && h.exit_t().is_some_and(|e| (e - top.t).abs() <= STACK_GAP)
        });
        match next {
            Some(h) => top = h.clone(),
            None => break,
        }
    }
    // Vers le bas : jusqu'à un trou taraudé, ou jusqu'au dernier trou débouchant.
    let mut tapped = start.tapped().then(|| start.clone());
    let mut bottom = None;
    if tapped.is_none() {
        let mut cur = start.clone();
        for _ in 0..list.len() {
            let Some(e) = cur.exit_t() else { break };
            let next = list
                .iter()
                .find(|h| !same(h, &cur) && (h.t - e).abs() <= STACK_GAP);
            match next {
                Some(h) if h.tapped() => {
                    tapped = Some(h.clone());
                    break;
                }
                Some(h) => cur = h.clone(),
                None => break,
            }
        }
        if tapped.is_none() {
            bottom = Some(cur);
        }
    }
    Route {
        top,
        tapped,
        bottom,
        picked: start,
    }
}

// ------------------------------------------------------------------ the plan

/// What `design.fasten` is asked (also the dialog's request for its proposals).
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct FastenRequest {
    /// Occurrence carrying the hole.
    pub occurrence: String,
    /// Hole feature of its part (`Hole1`); default: the only one, else the first.
    #[serde(default)]
    pub hole: Option<String>,
    /// Hole number in the feature, from 1; absent: every hole of the feature.
    #[serde(default)]
    pub index: Option<usize>,
    /// Face of the hole clicked in the 3D view (`Hole1/rev[2:4]`), instead of `hole`
    /// and `index`.
    #[serde(default)]
    pub face: Option<String>,
    /// Screw family: `iso4762` (socket head cap screw, default) or `iso4017` (hexagon
    /// head screw).
    #[serde(default)]
    pub screw: Option<String>,
    /// Size (`M6`); default: from the hole (tapping, clearance size, diameter).
    #[serde(default)]
    pub size: Option<String>,
    /// Length under head (mm, a number or a quantity text); default: proposed from the
    /// depth of the hole.
    #[serde(default)]
    pub length: Option<serde_json::Value>,
    /// Plain washer under the head (and under the nut).
    #[serde(default)]
    pub washer: bool,
    /// Nut on the other side of a through hole (stack screw + washer + nut).
    #[serde(default)]
    pub nut: bool,
    /// Prefix of the names of the mates created (default `Mate`).
    #[serde(default)]
    pub mate_name: Option<String>,
}

/// One screw of a plan.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct PlannedScrew {
    /// The hole (« Base1 · Hole1 n°2 »).
    pub hole: String,
    /// Tapped hole the screw is screwed into.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub into: Option<String>,
    /// Hole whose seat carries the head.
    pub seat: String,
    /// Nut on the other side.
    pub nut: bool,
    /// Thickness clamped under the head (seat to the thread or to the exit, mm).
    pub grip_mm: f64,
    /// Threaded length engaged (tapped hole or nut), mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engagement_mm: Option<f64>,
    /// Room from the head seat to the bottom of a blind hole (mm).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room_mm: Option<f64>,
    #[serde(skip)]
    #[schemars(skip)]
    route: Option<Route>,
}

/// Proposals and checks of `design.fasten` (no change to the document).
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct FastenPlan {
    /// Screw family.
    pub family: String,
    /// Size used.
    pub size: String,
    /// Size proposed from the hole.
    pub proposed_size: String,
    /// Length used (mm).
    pub length_mm: f64,
    /// Length proposed (mm).
    pub proposed_length_mm: f64,
    /// Usual lengths of the size (mm).
    pub lengths_mm: Vec<f64>,
    /// Designation of the screw (bill of materials).
    pub designation: String,
    /// Washers asked.
    pub washer: bool,
    /// One entry per screw.
    pub screws: Vec<PlannedScrew>,
    /// Coded warnings (`assembly.screw_too_long`, `assembly.screw_too_short`,
    /// `assembly.nut_needs_through`, `assembly.countersink_head`).
    pub warnings: Vec<Fault>,
}

fn no_hole(occ: &str, hole: &str, index: usize, data: &ComponentData) -> Fault {
    let mut avail: Vec<serde_json::Value> = Vec::new();
    for h in &data.holes {
        match avail.iter_mut().find(|a| a["hole"] == h.feature.as_str()) {
            Some(a) => a["count"] = json!(a["count"].as_u64().unwrap_or(0) + 1),
            None => avail.push(json!({"hole": h.feature, "count": 1})),
        }
    }
    let list: Vec<String> = avail
        .iter()
        .map(|a| a["hole"].as_str().unwrap_or("").to_string())
        .collect();
    Fault::new(
        crate::codes::FASTEN_NO_HOLE,
        if data.holes.is_empty() {
            format!(
                "`{occ}` has no hole to screw into (make one with design.hole in the part, \
                 or reload the component if its part has holes)"
            )
        } else if hole.is_empty() {
            format!("`{occ}`: no such hole (holes: {})", list.join(", "))
        } else {
            format!(
                "`{occ}` has no hole `{hole}`{} (holes: {})",
                if index > 0 {
                    format!(" n°{index}")
                } else {
                    String::new()
                },
                list.join(", ")
            )
        },
    )
    .with("occurrence", occ)
    .with("hole", hole)
    .with("index", index)
    .with("available", serde_json::Value::Array(avail))
}

/// Hole feature and index (from 1) of a picked face name (`Hole1/rev[2:4]` → `Hole1`,
/// 2).
pub fn hole_of_face(face: &str) -> Option<(String, Option<usize>)> {
    let face = face.rsplit_once('·').map_or(face, |(_, f)| f).trim();
    let (feature, rest) = face.split_once('/')?;
    let k = rest
        .strip_prefix("rev[")
        .and_then(|r| r.split_once(':'))
        .and_then(|(k, _)| k.parse::<usize>().ok());
    Some((feature.to_string(), k))
}

fn length_arg(v: &serde_json::Value) -> Result<f64, Fault> {
    let bad = || Fault::from("`length` must be a length in mm (e.g. `20` or `20 mm`)".to_string());
    let x = match v {
        serde_json::Value::Number(n) => n.as_f64().ok_or_else(bad)?,
        serde_json::Value::String(t) => {
            let t = t.trim().replace(',', ".");
            match t.parse::<f64>() {
                Ok(x) => x,
                Err(_) => {
                    let q: Quantity = t.parse().map_err(|_| bad())?;
                    if q.dimension() != Dimension::LENGTH {
                        return Err(bad());
                    }
                    q.base_value()
                }
            }
        }
        _ => return Err(bad()),
    };
    if !(x.is_finite() && x > 0.0) {
        return Err(crate::dressup::not_positive("length"));
    }
    Ok(x)
}

/// Picks a length in the usual series: in `[min, max]`, as close below `aim` as
/// possible; else the smallest above `min`; else the largest below `max`.
fn pick_length(series: &[f64], min: f64, aim: f64, max: f64) -> Option<f64> {
    let eps = 1e-9;
    let ok: Vec<f64> = series
        .iter()
        .copied()
        .filter(|l| *l >= min - eps && *l <= max + eps)
        .collect();
    ok.iter()
        .copied()
        .rfind(|l| *l <= aim + eps)
        .or_else(|| ok.first().copied())
        .or_else(|| series.iter().copied().rfind(|l| *l <= max + eps))
        .or_else(|| series.first().copied())
}

/// Size proposed for the screw of a route.
fn proposed_size(family: &str, r: &Route) -> Result<String, Fault> {
    let from_text = |s: &str| crate::threads::find_size(s).map(|spec| spec.size.clone());
    if let Some(t) = &r.tapped {
        if let Some(th) = &t.thread {
            return Ok(fastener::normalize_size(&th.size));
        }
        if let Some(s) = t.hole.size.as_deref().and_then(from_text) {
            return Ok(fastener::normalize_size(&s));
        }
    }
    for h in [&r.top, &r.picked] {
        if let Some(s) = h.hole.size.as_deref().and_then(from_text) {
            return Ok(fastener::normalize_size(&s));
        }
    }
    let d = r.top.hole.diameter;
    fastener::size_for_diameter(family, d).ok_or_else(|| {
        Fault::new(
            crate::codes::FASTEN_NO_SIZE,
            format!("no standard screw passes through a hole of Ø{d} mm"),
        )
        .with("diameter_mm", (d * 1000.0).round() / 1000.0)
    })
}

/// Heights of the parts of a stack for a size.
#[derive(Debug, Clone, Copy)]
struct Heights {
    d: f64,
    pitch: f64,
    washer: f64,
    nut: f64,
}

fn heights(size: &str, washer: bool) -> Heights {
    Heights {
        d: fastener::nominal_diameter(DEFAULT_SCREW, size).unwrap_or(0.0),
        pitch: fastener::table_value(DEFAULT_SCREW, size, "pitch").unwrap_or(1.0),
        washer: if washer {
            fastener::table_value(WASHER_FAMILY, size, "h").unwrap_or(0.0)
        } else {
            0.0
        },
        nut: fastener::table_value(NUT_FAMILY, size, "m").unwrap_or(0.0),
    }
}

/// Positions along the axis of a screw of length `l` on route `r`.
#[derive(Debug, Clone, Copy)]
struct Layout {
    /// Seat of the hole (top of the stack).
    seat: f64,
    /// Under-head face (seat minus the washer).
    head: f64,
    /// Start of the thread of the tapped hole.
    thread: Option<f64>,
    /// Bottom of the bore of a blind tapped hole.
    bottom: Option<f64>,
    /// Exit of the stack (nut side).
    exit: Option<f64>,
}

fn layout(r: &Route, h: &Heights) -> Layout {
    let seat = r.top.t + r.top.hole.seat_depth;
    let head = seat - h.washer;
    let thread = r.tapped.as_ref().map(|t| t.t + t.hole.entry_depth);
    let bottom = r
        .tapped
        .as_ref()
        .filter(|t| !t.hole.open)
        .map(|t| t.t + t.hole.depth);
    let exit = match (&r.tapped, &r.bottom) {
        (None, Some(b)) => b.exit_t(),
        _ => None,
    };
    Layout {
        seat,
        head,
        thread,
        bottom,
        exit,
    }
}

/// Length proposed for route `r` (mm).
fn propose_length(r: &Route, h: &Heights, nut: bool, series: &[f64]) -> f64 {
    let lay = layout(r, h);
    let (min, aim, max) = match (lay.thread, lay.exit) {
        (Some(ts), _) => (
            ts + MIN_ENGAGEMENT * h.d - lay.head,
            ts + AIM_ENGAGEMENT * h.d - lay.head,
            lay.bottom.map_or(f64::INFINITY, |b| b - lay.head),
        ),
        (None, Some(e)) if nut => {
            let need = e + h.washer + h.nut + h.pitch - lay.head;
            (need, need, f64::INFINITY)
        }
        (None, Some(e)) => (e - lay.head, e - lay.head, f64::INFINITY),
        (None, None) => {
            // Trou borgne lisse : la vis remplit le trou.
            let room = r.top.t + r.top.hole.depth - lay.head;
            (0.0, room, room)
        }
    };
    pick_length(series, min, aim, max).unwrap_or(aim.max(min))
}

/// Proposals and checks for `req` on a recomputed document (nothing is changed).
pub fn plan(doc: &Document, req: &FastenRequest) -> Result<FastenPlan, Fault> {
    let occ = doc
        .by_name(&req.occurrence)
        .filter(|o| o.kind == OCCURRENCE_KIND)
        .ok_or_else(|| Fault::from(format!("no occurrence named `{}`", req.occurrence)))?;
    let data = component_of(doc, occ.id).map_err(Fault::from)?;
    let (feature, index) = match (&req.face, &req.hole) {
        (Some(f), _) if !f.trim().is_empty() => match hole_of_face(f) {
            Some((feat, k)) => (Some(feat), k.or(req.index)),
            None => (None, req.index),
        },
        _ => (req.hole.clone(), req.index),
    };
    let feature = match feature {
        Some(f) if !f.trim().is_empty() => f.trim().to_string(),
        _ => data
            .holes
            .first()
            .map(|h| h.feature.clone())
            .ok_or_else(|| no_hole(&occ.name, "", 0, &data))?,
    };
    let chosen: Vec<&PartHole> = data
        .holes
        .iter()
        .filter(|h| h.feature == feature && index.is_none_or(|k| h.index + 1 == k))
        .collect();
    if chosen.is_empty() {
        return Err(no_hole(&occ.name, &feature, index.unwrap_or(0), &data));
    }
    let family = fastener::normalize_family(req.screw.as_deref().unwrap_or(DEFAULT_SCREW));
    if fastener::family_kind(&family) != Some(FastenerKind::Screw) {
        return Err(Fault::new(
            crate::codes::FASTENER_UNKNOWN,
            format!("`{family}` is not a screw family (iso4762 or iso4017)"),
        )
        .with("family", family.as_str())
        .with("size", "")
        .with("length_mm", 0.0)
        .with("issue", "family"));
    }
    let all = world_holes(doc);
    let pose = occurrence_pose(occ).map_err(Fault::from)?;
    let mut routes = Vec::new();
    for h in chosen {
        let d = pose.apply_vec(h.direction);
        let picked = all
            .iter()
            .find(|(w, _)| {
                w.occurrence == occ.id && w.hole.feature == h.feature && w.hole.index == h.index
            })
            .map(|(w, _)| w.clone())
            .ok_or_else(|| no_hole(&occ.name, &feature, h.index + 1, &data))?;
        let list = stack(&all, &picked, d);
        routes.push(route(&list, &picked));
    }
    let proposed_size = proposed_size(&family, &routes[0])?;
    let size = match req.size.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() => fastener::normalize_size(s),
        _ => proposed_size.clone(),
    };
    if fastener::nominal_diameter(&family, &size).is_none() {
        return Err(Fault::new(
            crate::codes::FASTENER_UNKNOWN,
            format!(
                "unknown size `{size}` for {family} (available: {})",
                fastener::sizes(&family).join(", ")
            ),
        )
        .with("family", family.as_str())
        .with("size", size.as_str())
        .with("length_mm", 0.0)
        .with("issue", "size")
        .with("available", fastener::sizes(&family).join(", ")));
    }
    let hts = heights(&size, req.washer);
    let series = fastener::screw_lengths(&family, &size);
    let proposed_length = propose_length(&routes[0], &hts, req.nut, &series);
    let length = match &req.length {
        Some(v) if !(v.is_null() || v.as_str().is_some_and(|t| t.trim().is_empty())) => {
            length_arg(v)?
        }
        _ => proposed_length,
    };
    let mut warnings = Vec::new();
    let mut screws = Vec::new();
    for r in routes {
        let lay = layout(&r, &hts);
        let tip = lay.head + length;
        let hole = r.picked.label();
        let mut engagement = None;
        let mut room = None;
        let nut = req.nut && r.tapped.is_none() && lay.exit.is_some();
        if req.nut && !nut {
            warnings.push(
                Fault::new(
                    crate::codes::NUT_NEEDS_THROUGH,
                    format!("{hole}: no nut, the hole does not open on the other side"),
                )
                .with("hole", hole.as_str()),
            );
        }
        if r.top.hole.entry == "countersink" {
            warnings.push(
                Fault::new(
                    crate::codes::COUNTERSINK_HEAD,
                    format!(
                        "{}: no countersunk screw in the tables yet, the head sits on the face",
                        r.top.label()
                    ),
                )
                .with("hole", r.top.label()),
            );
        }
        let grip;
        if let Some(ts) = lay.thread {
            grip = ts - lay.seat;
            let e = (tip - ts).max(0.0);
            engagement = Some(e);
            if let Some(b) = lay.bottom {
                room = Some(b - lay.head);
                if tip > b + 1e-6 {
                    warnings.push(
                        Fault::new(
                            crate::codes::SCREW_TOO_LONG,
                            format!(
                                "{hole}: the screw ({length} mm) is longer than the room in \
                                 the blind hole ({:.3} mm)",
                                b - lay.head
                            ),
                        )
                        .with("hole", hole.as_str())
                        .with("length_mm", length)
                        .with("room_mm", round3(b - lay.head)),
                    );
                }
            }
            let min = MIN_ENGAGEMENT * hts.d;
            if e < min - 1e-6 {
                warnings.push(
                    Fault::new(
                        crate::codes::SCREW_TOO_SHORT,
                        format!(
                            "{hole}: the screw engages {:.3} mm of thread, at least {min} mm \
                             are needed",
                            e
                        ),
                    )
                    .with("hole", hole.as_str())
                    .with("engagement_mm", round3(e))
                    .with("min_mm", round3(min)),
                );
            }
        } else if let Some(x) = lay.exit {
            grip = x - lay.seat;
            if nut {
                let seat = x + hts.washer;
                let e = (tip - seat).max(0.0);
                engagement = Some(e.min(hts.nut));
                if tip < seat + hts.nut - 1e-6 {
                    warnings.push(
                        Fault::new(
                            crate::codes::SCREW_TOO_SHORT,
                            format!(
                                "{hole}: the screw does not go through the nut ({:.3} of \
                                 {} mm engaged)",
                                e, hts.nut
                            ),
                        )
                        .with("hole", hole.as_str())
                        .with("engagement_mm", round3(e))
                        .with("min_mm", round3(hts.nut)),
                    );
                }
            }
        } else {
            let b = r.top.t + r.top.hole.depth;
            grip = b - lay.seat;
            room = Some(b - lay.head);
            if tip > b + 1e-6 {
                warnings.push(
                    Fault::new(
                        crate::codes::SCREW_TOO_LONG,
                        format!(
                            "{hole}: the screw ({length} mm) is longer than the blind hole \
                             ({:.3} mm)",
                            b - lay.head
                        ),
                    )
                    .with("hole", hole.as_str())
                    .with("length_mm", length)
                    .with("room_mm", round3(b - lay.head)),
                );
            }
        }
        screws.push(PlannedScrew {
            hole,
            into: r.tapped.as_ref().map(WorldHole::label),
            seat: r.top.label(),
            nut,
            grip_mm: round3(grip),
            engagement_mm: engagement.map(round3),
            room_mm: room.map(round3),
            route: Some(r),
        });
    }
    let designation = fastener::generate(&family, &size, Some(length))
        .ok()
        .and_then(|g| {
            g.snapshot["standard"]["designation"]
                .as_str()
                .map(str::to_string)
        })
        .unwrap_or_else(|| format!("{family} {size}x{length}"));
    Ok(FastenPlan {
        family,
        size,
        proposed_size,
        length_mm: length,
        proposed_length_mm: proposed_length,
        lengths_mm: series,
        designation,
        washer: req.washer,
        screws,
        warnings,
    })
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0 + 0.0
}

// ------------------------------------------------------------------ building objects

/// Pose whose local −Z points along `down` and whose origin is `origin`.
fn pose_down(origin: Point3, down: Vec3) -> Pose {
    let z = Vec3::new(0.0 - down.x, 0.0 - down.y, 0.0 - down.z);
    pose_z(origin, z)
}

/// Pose whose local +Z is `z`.
fn pose_z(origin: Point3, z: Vec3) -> Pose {
    let x = orthogonal(z);
    Pose {
        origin,
        x,
        y: z.cross(x),
    }
}

/// Objects to add, built before the transaction.
struct Batch<'a> {
    doc: &'a Document,
    objects: Vec<Object>,
    created: Vec<Created>,
    names: Vec<String>,
    /// Standard components already in the document or in the batch.
    components: Vec<(serde_json::Value, ObjectId, String, Arc<ComponentData>)>,
    mate_prefix: String,
    /// Screw occurrences created.
    screws: Vec<String>,
}

impl Batch<'_> {
    fn unique(&mut self, prefix: &str) -> String {
        let name = (1..)
            .map(|i| format!("{prefix}{i}"))
            .find(|n| self.doc.by_name(n).is_none() && !self.names.contains(n))
            .unwrap_or_else(|| prefix.to_string());
        self.names.push(name.clone());
        name
    }

    /// The component of a standard part: reused when the document already has it.
    fn component(
        &mut self,
        family: &str,
        size: &str,
        length: Option<f64>,
    ) -> Result<(ObjectId, Arc<ComponentData>), Fault> {
        if let Some((_, id, _, d)) = self
            .components
            .iter()
            .find(|(v, ..)| fastener::same_request(v, family, size, length))
        {
            return Ok((*id, d.clone()));
        }
        for o in self.doc.objects() {
            if is_standard_component(o)
                && !o.suppressed
                && let Some(Value::Json(v)) = o.props.get("standard")
                && fastener::same_request(v, family, size, length)
            {
                let d = component_of(self.doc, o.id).map_err(Fault::from)?;
                self.components
                    .push((v.clone(), o.id, o.name.clone(), d.clone()));
                return Ok((o.id, d));
            }
        }
        let g = fastener::generate(family, size, length)?;
        let name = if self.doc.by_name(&g.name).is_none() && !self.names.contains(&g.name) {
            self.names.push(g.name.clone());
            g.name.clone()
        } else {
            self.unique(&format!("{}_", g.name))
        };
        let o = Object::new(COMPONENT_KIND, name.clone())
            .with("standard", Value::Json(g.standard.clone()))
            .with("snapshot", Value::Json(g.snapshot));
        let data = super::component::component_data(&o, None).map_err(Fault::from)?;
        let id = o.id;
        self.created.push(Created::object(&o));
        self.objects.push(o);
        self.components.push((g.standard, id, name, data.clone()));
        Ok((id, data))
    }

    fn component_name(&self, id: ObjectId) -> String {
        self.components
            .iter()
            .find(|(_, c, ..)| *c == id)
            .map(|(_, _, n, _)| n.clone())
            .unwrap_or_default()
    }

    fn occurrence(&mut self, comp: ObjectId, pose: Pose) -> (ObjectId, String) {
        let prefix = format!("{}_", self.component_name(comp));
        let name = self.unique(&prefix);
        let o = Object::new(OCCURRENCE_KIND, name.clone())
            .with("component", Value::Ref(comp))
            .with("placement", Value::Json(pose.to_json()));
        let id = o.id;
        self.created.push(Created::object(&o));
        self.objects.push(o);
        (id, name)
    }

    #[allow(clippy::too_many_arguments)]
    fn mate(
        &mut self,
        kind: MateKind,
        side1: (ObjectId, &str),
        side2: (ObjectId, &str),
        flip: bool,
        offset: Option<f64>,
        relative: Option<Pose>,
    ) -> Result<(), Fault> {
        let prefix = self.mate_prefix.clone();
        let name = self.unique(&prefix);
        let sel = |d: &str| {
            serde_json::to_value(vec![EdgeSelection::by_name(SelectKind::Datum, d)])
                .map_err(|e| Fault::from(e.to_string()))
        };
        let mut o = Object::new(MATE_KIND, name)
            .with("mate", Value::Text(kind.as_str().into()))
            .with("occurrence1", Value::Ref(side1.0))
            .with("occurrence2", Value::Ref(side2.0))
            .with("entity1", Value::Json(sel(side1.1)?))
            .with("entity2", Value::Json(sel(side2.1)?));
        if flip {
            o = o.with("flip", Value::Bool(true));
        }
        if let Some(x) = offset {
            o = o.with(
                "offset",
                Value::Quantity(Quantity::from_base(x + 0.0, Dimension::LENGTH)),
            );
        }
        if let Some(r) = relative {
            o = o.with("relative", Value::Json(r.to_json()));
        }
        self.created.push(Created::object(&o));
        self.objects.push(o);
        Ok(())
    }
}

/// Builds every object of a plan.
fn build<'a>(doc: &'a Document, plan: &FastenPlan, mate_prefix: &str) -> Result<Batch<'a>, Fault> {
    let mut b = Batch {
        doc,
        objects: Vec::new(),
        created: Vec::new(),
        names: Vec::new(),
        components: Vec::new(),
        mate_prefix: mate_prefix.to_string(),
        screws: Vec::new(),
    };
    let size = plan.size.as_str();
    for ps in &plan.screws {
        let Some(r) = &ps.route else { continue };
        let pose_of = |id: ObjectId| {
            doc.get(id)
                .map(occurrence_pose)
                .transpose()
                .map_err(Fault::from)?
                .ok_or_else(|| Fault::from("the occurrence no longer exists".to_string()))
        };
        let top_pose = pose_of(r.top.occurrence)?;
        let d = top_pose.apply_vec(r.top.hole.direction);
        let base = r.picked.centre;
        let at = |t: f64| base + d * t;
        let hts = heights(size, plan.washer);
        let lay = layout(r, &hts);
        // Rondelle sous la tête.
        let head_seat = if plan.washer {
            let (wc, _) = b.component(WASHER_FAMILY, size, None)?;
            let (wid, _) = b.occurrence(wc, pose_down(at(lay.seat), d));
            b.mate(
                MateKind::Coaxial,
                (r.top.occurrence, &r.top.hole.axis),
                (wid, AXIS_DATUM),
                false,
                None,
                None,
            )?;
            b.mate(
                MateKind::Planar,
                (r.top.occurrence, &r.top.hole.seat),
                (wid, SEAT_DATUM),
                false,
                None,
                None,
            )?;
            Some(wid)
        } else {
            None
        };
        // La vis.
        let (sc, _) = b.component(&plan.family, size, Some(plan.length_mm))?;
        let screw_pose = pose_down(at(lay.head), d);
        let (sid, screw_name) = b.occurrence(sc, screw_pose);
        b.screws.push(screw_name);
        match &r.tapped {
            Some(t) => {
                let tp = pose_of(t.occurrence)?;
                let s = (screw_pose.origin - t.centre).dot(d);
                b.mate(
                    MateKind::Screw,
                    (t.occurrence, &t.hole.axis),
                    (sid, AXIS_DATUM),
                    false,
                    Some(s),
                    Some(tp.inverse().compose(&screw_pose)),
                )?;
            }
            None => b.mate(
                MateKind::Coaxial,
                (r.top.occurrence, &r.top.hole.axis),
                (sid, AXIS_DATUM),
                false,
                None,
                None,
            )?,
        }
        match head_seat {
            Some(w) => b.mate(
                MateKind::Planar,
                (w, TOP_DATUM),
                (sid, SEAT_DATUM),
                false,
                None,
                None,
            )?,
            None => b.mate(
                MateKind::Planar,
                (r.top.occurrence, &r.top.hole.seat),
                (sid, SEAT_DATUM),
                false,
                None,
                None,
            )?,
        }
        // Écrou (et rondelle) de l'autre côté.
        if ps.nut
            && let (Some(bottom), Some(exit)) = (&r.bottom, lay.exit)
            && let Some(exit_plane) = &bottom.hole.exit_plane
        {
            let mut nut_t = exit;
            let below = if plan.washer {
                let (wc, _) = b.component(WASHER_FAMILY, size, None)?;
                let (wid, _) = b.occurrence(wc, pose_z(at(exit), d));
                b.mate(
                    MateKind::Coaxial,
                    (bottom.occurrence, &bottom.hole.axis),
                    (wid, AXIS_DATUM),
                    true,
                    None,
                    None,
                )?;
                b.mate(
                    MateKind::Planar,
                    (bottom.occurrence, exit_plane),
                    (wid, SEAT_DATUM),
                    false,
                    None,
                    None,
                )?;
                nut_t += hts.washer;
                (wid, TOP_DATUM)
            } else {
                (bottom.occurrence, exit_plane.as_str())
            };
            let (nc, _) = b.component(NUT_FAMILY, size, None)?;
            let nut_pose = pose_z(at(nut_t), d);
            let (nid, _) = b.occurrence(nc, nut_pose);
            let s = (nut_pose.origin - screw_pose.origin).dot(d);
            b.mate(
                MateKind::Screw,
                (sid, AXIS_DATUM),
                (nid, AXIS_DATUM),
                true,
                Some(s),
                Some(screw_pose.inverse().compose(&nut_pose)),
            )?;
            b.mate(
                MateKind::Planar,
                (below.0, below.1),
                (nid, SEAT_DATUM),
                false,
                None,
                None,
            )?;
        }
    }
    Ok(b)
}

// ------------------------------------------------------------------ bill of materials

/// A line of the bill of materials.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct BomLine {
    /// Item number (from 1).
    pub item: usize,
    /// Component name.
    pub component: String,
    /// Designation: the standard designation of a standard part, else the title of the
    /// part (or the component name).
    pub designation: String,
    /// Number of occurrences.
    pub quantity: usize,
    /// `part` (inserted part file) or `standard` (generated standard part).
    pub kind: String,
    /// Standard family (`iso4762`), size and length of a standard part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    /// Size of a standard part (`M6`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    /// Length of a standard screw (mm).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<f64>,
    /// Part file of an inserted part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// Bill of materials of `design.assembly.bom`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Bom {
    /// Lines: parts in document order, then standard parts by family, size, length.
    pub lines: Vec<BomLine>,
    /// Total number of occurrences.
    pub total: usize,
}

/// Bill of materials of a document (components with at least one occurrence).
pub fn bill_of_materials(doc: &Document) -> Bom {
    let occs = occurrences(doc);
    let mut parts = Vec::new();
    let mut standard = Vec::new();
    for c in doc
        .objects()
        .filter(|o| o.kind == COMPONENT_KIND && !o.suppressed && !doc.is_rolled_back(o.id))
    {
        let quantity = occs
            .iter()
            .filter(|o| matches!(o.props.get("component"), Some(Value::Ref(r)) if *r == c.id))
            .count();
        if quantity == 0 {
            continue;
        }
        let data = component_of(doc, c.id).ok();
        let st = data.as_ref().and_then(|d| d.standard.clone());
        let line = BomLine {
            item: 0,
            component: c.name.clone(),
            designation: match (&st, &data) {
                (Some(s), _) => s.designation.clone(),
                (None, Some(d)) if !d.title.trim().is_empty() => d.title.clone(),
                _ => c.name.clone(),
            },
            quantity,
            kind: if st.is_some() { "standard" } else { "part" }.into(),
            family: st.as_ref().map(|s| s.family.clone()),
            size: st.as_ref().map(|s| s.size.clone()),
            length_mm: st.as_ref().and_then(|s| s.length),
            path: match c.props.get("path") {
                Some(Value::Text(p)) => Some(p.clone()),
                _ => None,
            },
        };
        if st.is_some() {
            standard.push(line);
        } else {
            parts.push(line);
        }
    }
    let diameter = |l: &BomLine| {
        l.size
            .as_deref()
            .and_then(|s| s.trim_start_matches('M').parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    standard.sort_by(|a, b| {
        a.family
            .cmp(&b.family)
            .then(diameter(a).total_cmp(&diameter(b)))
            .then(
                a.length_mm
                    .unwrap_or(0.0)
                    .total_cmp(&b.length_mm.unwrap_or(0.0)),
            )
    });
    let mut lines = parts;
    lines.extend(standard);
    for (i, l) in lines.iter_mut().enumerate() {
        l.item = i + 1;
    }
    Bom {
        total: lines.iter().map(|l| l.quantity).sum(),
        lines,
    }
}

// ------------------------------------------------------------------ operations

#[derive(Serialize, JsonSchema)]
struct FastenResult {
    /// Proposals and checks used.
    plan: FastenPlan,
    /// Screws inserted (occurrence names).
    screws: Vec<String>,
    /// Objects created (components, occurrences, mates).
    created: Vec<Created>,
    /// Assembly status after the call.
    status: String,
}

#[derive(Deserialize, JsonSchema)]
struct InsertStandardParams {
    /// Family: `iso4762` (socket head cap screw), `iso4017` (hexagon head screw),
    /// `iso4032` (hexagon nut), `iso7089` (plain washer).
    family: String,
    /// Size (`M6`).
    size: String,
    /// Length under head of a screw (mm, number or quantity text).
    #[serde(default)]
    length: Option<serde_json::Value>,
    /// Placement `{"origin": [..], "x": [..], "y": [..]}` (default: beside the
    /// existing occurrences, along +X).
    #[serde(default)]
    placement: Option<serde_json::Value>,
}

#[derive(Serialize, JsonSchema)]
struct InsertStandardResult {
    /// Occurrence created.
    occurrence: String,
    /// Its component (reused when the assembly already has the same part).
    component: String,
    /// Designation (bill of materials).
    designation: String,
    /// Objects created.
    created: Vec<Created>,
}

#[derive(Deserialize, JsonSchema, Default)]
struct Empty {}

/// Registers `design.fasten`, `design.fasten.plan`, `design.fastener.insert` and
/// `design.assembly.bom`.
pub(crate) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.fasten.plan",
        "Propose a screw for a hole",
        "What `design.fasten` would do, without changing anything: the size proposed from \
         the hole (tapping, clearance size, diameter), the length proposed from the depth \
         (engagement of at least 1 × d, 1.5 × d aimed at, without touching the bottom of a \
         blind hole; through the nut by one pitch), the stack followed along the axis and \
         the coded warnings.",
        Risk::Read,
        vec![(
            "Proposal",
            json!({"occurrence": "Base1", "hole": "Hole1", "index": 1}),
        )],
        |s, p: FastenRequest| {
            recompute(s);
            plan(&s.doc, &p).map_err(OpError::Failed)
        },
    ));

    r.register(TypedOp::new(
        "design.fasten",
        "Screw into a hole",
        "Inserts a standard screw (Cuvier tables: `iso4762` socket head cap screw by \
         default, `iso4017` hexagon head screw) in a hole of an occurrence, or in every hole \
         of a hole feature when `index` is absent — one undo step. The axis of the hole is \
         followed through the assembly: plates stacked on it are clamped (the head sits on \
         the seat of the top hole: counterbore bottom, else the face), a tapped hole below \
         receives the screw through a screw (helical) mate whose pitch is read from both \
         threads; otherwise the screw is coaxial and, with `nut`, a nut (and a washer with \
         `washer`) is added on the other side. Size and length are proposed from the hole \
         when not given; too long, too short, nut on a blind hole give coded warnings. A \
         tapped hole and its screw never count as an interference.",
        Risk::Write,
        vec![
            (
                "Every hole of a feature",
                json!({"occurrence": "Base1", "hole": "Hole1"}),
            ),
            (
                "One hole, M5 x 16 with a washer",
                json!({"occurrence": "Cover1", "hole": "Hole1", "index": 2, "size": "M5", "length": 16, "washer": true}),
            ),
            (
                "Bolt, washers and nut",
                json!({"occurrence": "Plate1", "hole": "Hole1", "index": 1, "screw": "iso4017", "washer": true, "nut": true}),
            ),
        ],
        |s, p: FastenRequest| {
            recompute(s);
            let fp = plan(&s.doc, &p).map_err(OpError::Failed)?;
            let prefix = p.mate_name.clone().unwrap_or_else(|| "Mate".into());
            if !gustave_document::Object::is_valid_name(&format!("{prefix}1")) {
                return Err(fail(format!("`{prefix}` is not a valid name prefix")));
            }
            let batch = build(&s.doc, &fp, &prefix).map_err(OpError::Failed)?;
            let Batch {
                objects,
                created,
                screws,
                ..
            } = batch;
            let mate_ids: Vec<ObjectId> = objects
                .iter()
                .filter(|o| o.kind == MATE_KIND)
                .map(|o| o.id)
                .collect();
            let origin = s.origin.clone();
            let features = &s.features;
            let label = format!("Fasten {} ({} x {})", fp.designation, screws.len(), fp.size);
            s.doc.group(label.clone(), origin.clone(), |doc| {
                doc.transact(label.clone(), origin.clone(), |t| {
                    for o in objects {
                        t.add(o)?;
                    }
                    Ok::<_, DocError>(())
                })?;
                doc.recompute(features);
                for id in &mate_ids {
                    if let ObjectState::Error(m) | ObjectState::Blocked(m) = doc.state(*id) {
                        return Err(fail(m));
                    }
                }
                super::ops::solve_and_write(doc, features, None, &label, &origin, true)
            })?;
            Ok(FastenResult {
                plan: fp,
                screws,
                created,
                status: assembly_status(&s.doc).status,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.fastener.insert",
        "Insert a standard fastener",
        "Inserts a standard screw, nut or washer generated from the Cuvier tables \
         (`iso4762`, `iso4017`, `iso4032`, `iso7089`) as a component without part file: \
         its frozen copy carries the axis, the seat and the opposite face as datums \
         (`Fastener.axis`, `Fastener.seat`, `Fastener.top`, `Fastener.tip`) and its thread, \
         so that mates (screw mate included) can use them. The same part inserted again \
         reuses its component. One undo step.",
        Risk::Write,
        vec![
            (
                "A screw",
                json!({"family": "iso4762", "size": "M6", "length": 20}),
            ),
            ("A nut", json!({"family": "iso4032", "size": "M6"})),
        ],
        |s, p: InsertStandardParams| {
            recompute(s);
            let length = p.length.as_ref().map(length_arg).transpose()?;
            let mut b = Batch {
                doc: &s.doc,
                objects: Vec::new(),
                created: Vec::new(),
                names: Vec::new(),
                components: Vec::new(),
                mate_prefix: String::new(),
                screws: Vec::new(),
            };
            let (comp, data) = b
                .component(&p.family, &p.size, length)
                .map_err(OpError::Failed)?;
            let pose = match &p.placement {
                Some(j) => Pose::from_json(j).ok_or_else(|| {
                    fail("`placement` must be {\"origin\": [x, y, z], \"x\": [..], \"y\": [..]}")
                })?,
                None => {
                    let mut all = kernel_api::gustave_math::BBox3::EMPTY;
                    for o in occurrences(&s.doc) {
                        if let (Ok(d), Ok(p)) = (component_of(&s.doc, o.id), occurrence_pose(o)) {
                            all = all.union(super::component::world_bbox(&d, &p));
                        }
                    }
                    if all.is_empty() || data.bbox.is_empty() {
                        Pose::IDENTITY
                    } else {
                        Pose::translation(Vec3::new(all.max.x + 10.0 - data.bbox.min.x, 0.0, 0.0))
                    }
                }
            };
            let (_, occurrence) = b.occurrence(comp, pose);
            let component = b.component_name(comp);
            let designation = data
                .standard
                .as_ref()
                .map(|st| st.designation.clone())
                .unwrap_or_default();
            let Batch {
                objects, created, ..
            } = b;
            let origin = s.origin.clone();
            let features = &s.features;
            let label = format!("Insert {designation}");
            s.doc.group(label.clone(), origin.clone(), |doc| {
                doc.transact(label, origin, |t| {
                    for o in objects {
                        t.add(o)?;
                    }
                    Ok::<_, DocError>(())
                })?;
                doc.recompute(features);
                Ok::<_, OpError>(())
            })?;
            Ok(InsertStandardResult {
                occurrence,
                component,
                designation,
                created,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.assembly.bom",
        "Bill of materials",
        "Lines of the bill of materials of the assembly: each component with its number \
         of occurrences; inserted parts by their title, standard fasteners by their \
         designation (`Vis CHC M6x20 (type ISO 4762)`), family, size and length.",
        Risk::Read,
        vec![("Bill of materials", json!({}))],
        |s, _p: Empty| {
            recompute(s);
            Ok(bill_of_materials(&s.doc))
        },
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hole_of_a_picked_face() {
        assert_eq!(
            hole_of_face("Hole1/rev[2:4]"),
            Some(("Hole1".into(), Some(2)))
        );
        assert_eq!(
            hole_of_face("Base1 · Hole2/rev[1:3]").map(|h| h.0),
            Some("Hole2".into())
        );
        assert_eq!(hole_of_face("Hole1/end"), Some(("Hole1".into(), None)));
        assert_eq!(hole_of_face("Plate"), None);
    }

    #[test]
    fn length_picked_in_the_series() {
        let s = [6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 25.0];
        // Au plus près sous la visée, dans [min, max].
        assert_eq!(pick_length(&s, 12.0, 15.0, 18.0), Some(12.0));
        // Rien sous la visée : la plus courte au-dessus du minimum.
        assert_eq!(pick_length(&s, 13.0, 13.5, 30.0), Some(16.0));
        // Rien dans l'intervalle : la plus longue sous le maximum.
        assert_eq!(pick_length(&s, 13.0, 14.0, 14.5), Some(12.0));
    }
}
