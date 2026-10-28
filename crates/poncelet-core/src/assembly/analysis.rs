//! Solving a document's assembly and reporting its state.

use super::component::{
    MATE_KIND, OCCURRENCE_KIND, component_of, is_fixed, occurrence_pose, occurrences,
};
use super::mate::{CHARACTERISTIC_LENGTH, mate_kind, relative_of};
use super::pose::Pose;
use super::solver::{self, Constraint, Goal, MateKind, Primitive, Problem, SolverBody};
use crate::feature::bool_prop;
use gustave_document::{Document, ObjectId, ObjectState, Value};
use kernel_api::gustave_math::Vec3;
use schemars::JsonSchema;
use serde::Serialize;

/// The positioning problem of a recomputed document, with the ids behind its bodies
/// and constraints. Mates in error, suppressed or below the rollback bar are left out.
#[derive(Debug, Clone)]
pub struct DocProblem {
    /// Solver input.
    pub problem: Problem,
    /// Occurrence id of each body.
    pub occurrences: Vec<ObjectId>,
    /// Mate id of each constraint.
    pub mates: Vec<ObjectId>,
}

fn json_out<'a>(doc: &'a Document, id: ObjectId, key: &str) -> Option<&'a serde_json::Value> {
    match doc.outputs(id)?.get(key)? {
        Value::Json(j) => Some(j),
        _ => None,
    }
}

/// Builds the positioning problem of a recomputed document.
pub fn doc_problem(doc: &Document) -> DocProblem {
    let mut ids = Vec::new();
    let mut bodies = Vec::new();
    for o in occurrences(doc) {
        if doc.state(o.id) != ObjectState::Ok {
            continue;
        }
        let Ok(pose) = occurrence_pose(o) else {
            continue;
        };
        let center = json_out(doc, o.id, "center")
            .and_then(crate::placement::json_point)
            .unwrap_or_default();
        ids.push(o.id);
        bodies.push(SolverBody {
            pose,
            center,
            fixed: is_fixed(o),
        });
    }
    let mut mates = Vec::new();
    let mut constraints = Vec::new();
    for o in doc.objects() {
        if o.kind != MATE_KIND
            || o.suppressed
            || doc.is_rolled_back(o.id)
            || doc.state(o.id) != ObjectState::Ok
        {
            continue;
        }
        let side = |k: &str| match o.props.get(k) {
            Some(Value::Ref(r)) => ids.iter().position(|x| x == r),
            _ => None,
        };
        let (Some(a), Some(b)) = (side("occurrence1"), side("occurrence2")) else {
            continue;
        };
        let Ok(kind) = mate_kind(o) else { continue };
        let prim = |k: &str| json_out(doc, o.id, k).and_then(Primitive::from_json);
        let (Some(p1), Some(p2)) = (prim("geometry1"), prim("geometry2")) else {
            continue;
        };
        let offset = match doc.outputs(o.id).and_then(|out| out.get("offset_mm")) {
            Some(Value::Real(x)) => *x,
            _ => 0.0,
        };
        let relative = if kind.uses_relative() {
            relative_of(o).unwrap_or(Pose::IDENTITY)
        } else {
            Pose::IDENTITY
        };
        let pitch = match doc.outputs(o.id).and_then(|out| out.get("pitch_mm")) {
            Some(Value::Real(x)) if kind == MateKind::Screw => *x,
            _ => 0.0,
        };
        mates.push(o.id);
        constraints.push(Constraint {
            kind,
            bodies: [a, b],
            prims: [p1, p2],
            offset,
            flip: bool_prop(o, "flip").unwrap_or(false),
            relative,
            pitch,
        });
    }
    DocProblem {
        problem: Problem {
            bodies,
            constraints,
            length: CHARACTERISTIC_LENGTH,
        },
        occurrences: ids,
        mates,
    }
}

/// New placements computed by [`solve_document`].
#[derive(Debug, Clone)]
pub struct DocSolution {
    /// Problem that was solved.
    pub problem: DocProblem,
    /// Solver result.
    pub solution: solver::Solution,
    /// Occurrences whose placement changed, with the new placement.
    pub moved: Vec<(ObjectId, Pose)>,
}

/// Solves the assembly of a recomputed document (does not modify it): optionally
/// dragging the local point `grab` of occurrence `drag` towards `target`.
pub fn solve_document(doc: &Document, drag: Option<(ObjectId, Vec3, Vec3)>) -> DocSolution {
    let problem = doc_problem(doc);
    let goal = drag.and_then(|(id, local, target)| {
        problem
            .occurrences
            .iter()
            .position(|x| *x == id)
            .map(|body| Goal {
                body,
                local: kernel_api::gustave_math::Point3::ORIGIN + local,
                target: kernel_api::gustave_math::Point3::ORIGIN + target,
            })
    });
    let solution = solver::solve(&problem.problem, goal.as_ref());
    let moved = problem
        .occurrences
        .iter()
        .zip(&problem.problem.bodies)
        .zip(&solution.poses)
        .filter(|((_, b), p)| b.pose != **p)
        .map(|((id, _), p)| (*id, *p))
        .collect();
    DocSolution {
        problem,
        solution,
        moved,
    }
}

/// Degrees of freedom of an occurrence ([`AssemblyStatus`]).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct OccurrenceStatus {
    /// Occurrence name.
    pub name: String,
    /// Component (part) name.
    pub component: String,
    /// Fixed in space.
    pub fixed: bool,
    /// Hidden in the 3D view.
    pub hidden: bool,
    /// `ok`, `error`, `blocked`, `suppressed`, `rolled back`.
    pub state: String,
    /// Error message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Remaining degrees of freedom.
    pub dof: usize,
    /// Of which rotations.
    pub rotations: usize,
    /// Of which translations.
    pub translations: usize,
    /// Free rotation directions (world, unit).
    pub rotation_axes: Vec<[f64; 3]>,
    /// Free translation directions (world, unit).
    pub translation_directions: Vec<[f64; 3]>,
}

/// State of a mate ([`AssemblyStatus`]).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct MateStatus {
    /// Mate name.
    pub name: String,
    /// Kind (`fixed`, `revolute`, `slider`, `ball`, `planar`, `coaxial`).
    pub mate: String,
    /// The two occurrences.
    pub occurrences: [String; 2],
    /// `ok`, `redundant`, `conflicting`, `needs repair`, `error`, `blocked`,
    /// `suppressed`, `rolled back`.
    pub state: String,
    /// Explanation when not `ok`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Residual at the current placements (mm).
    pub residual_mm: f64,
    /// Degrees of freedom actually removed.
    pub removed: usize,
    /// Degrees of freedom the mate removes alone.
    pub nominal: usize,
    /// Thread pairing verdict when the mate links two threads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_pairing: Option<serde_json::Value>,
}

/// State of the assembly of a document: `design.assembly.status`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct AssemblyStatus {
    /// Occurrences, in document order.
    pub occurrences: Vec<OccurrenceStatus>,
    /// Mates, in document order.
    pub mates: Vec<MateStatus>,
    /// Remaining degrees of freedom of the whole assembly.
    pub dof: usize,
    /// `empty`, `fully constrained`, `under-constrained`, `over-constrained`, with the
    /// details (English text, for people and the AI).
    pub status: String,
    /// Stable code of the status (ADR-0021): `empty`, `fully_constrained`,
    /// `under_constrained`, `over_constrained`. Interfaces decide on this, never on
    /// `status`.
    pub status_code: String,
    /// Problems to fix (conflicting or redundant mates, references to repair, thread
    /// pairing errors).
    pub problems: Vec<String>,
}

fn arr(v: &Vec3) -> [f64; 3] {
    [v.x + 0.0, v.y + 0.0, v.z + 0.0]
}

fn state_text(doc: &Document, id: ObjectId) -> (String, Option<String>) {
    let o = doc.get(id);
    if o.is_some_and(|o| o.suppressed) {
        return ("suppressed".into(), None);
    }
    if doc.is_rolled_back(id) {
        return ("rolled back".into(), None);
    }
    match doc.state(id) {
        ObjectState::Ok => ("ok".into(), None),
        ObjectState::Dirty => ("dirty".into(), None),
        ObjectState::Error(m) if crate::dressup::is_needs_repair(&m) => {
            ("needs repair".into(), Some(m.message))
        }
        ObjectState::Error(m) => ("error".into(), Some(m.message)),
        ObjectState::Blocked(m) => ("blocked".into(), Some(m.message)),
    }
}

/// Describes a rotation axis or translation direction for messages.
fn dir_text(v: &[f64; 3]) -> String {
    format!("({:.3}, {:.3}, {:.3})", v[0] + 0.0, v[1] + 0.0, v[2] + 0.0)
}

/// State of the assembly of a recomputed document (no solve: the current placements
/// are analysed).
pub fn assembly_status(doc: &Document) -> AssemblyStatus {
    let dp = doc_problem(doc);
    let analysis = solver::analyze(&dp.problem);
    let mut problems = Vec::new();
    let mut occs = Vec::new();
    for o in doc.objects().filter(|o| o.kind == OCCURRENCE_KIND) {
        let (state, message) = state_text(doc, o.id);
        let component = component_of(doc, o.id)
            .map(|_| ())
            .ok()
            .and_then(|()| match o.props.get("component") {
                Some(Value::Ref(c)) => doc.get(*c).map(|c| c.name.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let dof = dp
            .occurrences
            .iter()
            .position(|x| *x == o.id)
            .map(|i| &analysis.bodies[i]);
        if let Some(m) = &message {
            problems.push(format!("occurrence `{}`: {m}", o.name));
        }
        occs.push(OccurrenceStatus {
            name: o.name.clone(),
            component,
            fixed: is_fixed(o),
            hidden: crate::body::is_hidden(o),
            state,
            message,
            dof: dof.map_or(0, |d| d.dof),
            rotations: dof.map_or(0, |d| d.rotations),
            translations: dof.map_or(0, |d| d.translations),
            rotation_axes: dof.map_or_else(Vec::new, |d| d.rotation_axes.iter().map(arr).collect()),
            translation_directions: dof.map_or_else(Vec::new, |d| {
                d.translation_directions.iter().map(arr).collect()
            }),
        });
    }
    let mut mates = Vec::new();
    let mut conflicting = Vec::new();
    for o in doc.objects().filter(|o| o.kind == MATE_KIND) {
        let (mut state, mut message) = state_text(doc, o.id);
        let side = |k: &str| match o.props.get(k) {
            Some(Value::Ref(r)) => doc.get(*r).map(|x| x.name.clone()).unwrap_or_default(),
            _ => String::new(),
        };
        let kind = mate_kind(o)
            .map(MateKind::as_str)
            .unwrap_or("?")
            .to_string();
        let idx = dp.mates.iter().position(|x| *x == o.id);
        let st = idx.map(|i| analysis.constraints[i]);
        let pairing = match doc.outputs(o.id).and_then(|out| out.get("thread_pairing")) {
            Some(Value::Json(j)) => Some(j.clone()),
            _ => None,
        };
        if let Some(st) = st {
            if st.conflicting() {
                state = "conflicting".into();
                conflicting.push(o.name.clone());
                message = Some(format!(
                    "not satisfied (residual {:.4} mm): it contradicts other mates",
                    st.residual
                ));
            } else if st.redundant() {
                state = "redundant".into();
                message = Some(format!(
                    "redundant: the earlier mates already remove the {} degrees of freedom \
                     it would remove (delete it or replace it)",
                    st.nominal
                ));
                problems.push(format!(
                    "mate `{}`: {}",
                    o.name,
                    message.clone().unwrap_or_default()
                ));
            }
        } else if let Some(m) = &message {
            problems.push(format!("mate `{}`: {m}", o.name));
        }
        if let Some(p) = &pairing
            && p.get("verdict").and_then(serde_json::Value::as_str) == Some("error")
        {
            problems.push(format!(
                "mate `{}`: thread pairing {} × {} refused: {}",
                o.name,
                p.get("external")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("?"),
                p.get("internal")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("?"),
                p.get("message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
            ));
        }
        mates.push(MateStatus {
            name: o.name.clone(),
            mate: kind,
            occurrences: [side("occurrence1"), side("occurrence2")],
            state,
            message,
            residual_mm: st.map_or(0.0, |s| s.residual),
            removed: st.map_or(0, |s| s.removed),
            nominal: st.map_or(0, |s| s.nominal),
            thread_pairing: pairing,
        });
    }
    if !conflicting.is_empty() {
        problems.insert(
            0,
            format!(
                "over-constrained: mates {} cannot all be satisfied; change or delete one of \
                 them",
                conflicting
                    .iter()
                    .map(|n| format!("`{n}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
    }
    let (status_code, status) = if occs.is_empty() {
        ("empty", "empty".to_string())
    } else if !conflicting.is_empty() || mates.iter().any(|m| m.state == "redundant") {
        ("over_constrained", "over-constrained".to_string())
    } else if analysis.dof == 0 {
        ("fully_constrained", "fully constrained".to_string())
    } else {
        let free: Vec<String> = occs
            .iter()
            .filter(|o| o.dof > 0)
            .map(|o| {
                let mut parts = Vec::new();
                for a in &o.rotation_axes {
                    parts.push(format!("rotation about {}", dir_text(a)));
                }
                for d in &o.translation_directions {
                    parts.push(format!("translation along {}", dir_text(d)));
                }
                format!("`{}` {} ({})", o.name, o.dof, parts.join(", "))
            })
            .collect();
        (
            "under_constrained",
            format!("under-constrained: {}", free.join("; ")),
        )
    };
    AssemblyStatus {
        occurrences: occs,
        mates,
        dof: analysis.dof,
        status,
        status_code: status_code.to_string(),
        problems,
    }
}
