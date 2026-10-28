//! Mates: references to part entities and the `design.mate` feature.
//!
//! Conception (français) : une liaison relie deux occurrences par deux références
//! persistantes (propriétés `entity1` / `entity2`, une sélection chacune, même forme
//! que les autres références de Poncelet) :
//! - une **face** de la pièce par son nom topologique (`Plaque/end`,
//!   `Hole1/rev[1:4]`…) avec sa signature géométrique en coordonnées de la pièce ; une
//!   face plane donne un plan (centre, normale sortante), une face cylindrique ou conique
//!   un axe (milieu de la face sur l'axe) ;
//! - une **référence de construction** (`select = datum`) : plan, axe ou point de
//!   construction de la pièce, repère `Hole1.frame` ou axe `Hole1.hole_axes[k]` d'un
//!   perçage, axe `Thread1.thread_axis` d'un filetage.
//!
//! Elles sont résolues à chaque recalcul sur la copie figée du composant (nom exact →
//! lignée → géométrie, comme les congés) ; une référence perdue (après
//! `design.component.reload`) met la liaison « à réparer » (`needs repair:`), et
//! `design.repair.list` / `design.repair` la traitent comme les autres fonctions.
//! L'évaluation publie la géométrie locale résolue (`geometry1` / `geometry2`, lue par
//! le solveur), le résidu aux placements actuels (`residual`, `satisfied`) et, si les
//! deux références portent un filetage, le verdict d'appariement (`thread_pairing`).

use super::component::{
    ComponentData, MATE_KIND, OCCURRENCE_KIND, component_data, occurrence_pose,
};
use super::pose::Pose;
use super::solver::{Constraint, MateKind, Primitive, Problem, SolverBody, residuals};
use crate::cache::key_from_text;
use crate::dressup::{
    EdgeSelection, LostReference, RepairChoice, SelectKind, SelectionError, SelectionStatus,
};
use crate::feature::{bool_prop, quantity_prop, text_prop};
use crate::placement::{planar_faces, selections_at};
use gustave_document::Fault;
use gustave_document::{Document, EvalContext, Feature, Object, ObjectId, Outputs, Value};
use gustave_units::Dimension;
use kernel_api::gustave_math::Point3;
use kernel_api::{FaceReference, Resolver, TopoId};

/// Characteristic length (mm) scaling rotations in residuals and in the solver: a
/// constant, so that a mate's residual only depends on its two occurrences.
pub const CHARACTERISTIC_LENGTH: f64 = 100.0;

/// A resolved mate reference.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedEntity {
    /// Geometry in part coordinates.
    pub primitive: Primitive,
    /// Current name (face name or datum name).
    pub name: String,
    /// `exact`, `lineage` or `geometric`.
    pub step: &'static str,
    /// Features of the part whose threads this entity carries.
    pub thread_features: Vec<String>,
    /// Faces of the entity (for threads recorded on faces).
    pub faces: Vec<String>,
}

/// Resolves one stored reference on a component.
pub fn resolve_entity(
    data: &ComponentData,
    sel: &EdgeSelection,
    index: usize,
) -> Result<ResolvedEntity, SelectionError> {
    match sel.select {
        SelectKind::Datum => {
            let id = sel.id.trim();
            if let Some(d) = data.datums.iter().find(|d| d.name == id) {
                return Ok(ResolvedEntity {
                    primitive: d.primitive,
                    name: d.name.clone(),
                    step: "exact",
                    thread_features: vec![d.feature.clone()],
                    faces: Vec::new(),
                });
            }
            // Candidats : mêmes sortes de références d'abord, puis les autres.
            let wanted = data
                .datums
                .iter()
                .find(|d| d.feature == id.split('.').next().unwrap_or(id))
                .map(|d| d.primitive.kind());
            let mut cands: Vec<&super::component::PartDatum> = data.datums.iter().collect();
            cands.sort_by_key(|d| Some(d.primitive.kind()) != wanted);
            Err(SelectionError::Lost(vec![LostReference {
                key: String::new(),
                index,
                id: id.to_string(),
                select: SelectKind::Datum,
                reason: "no longer exists in the part".into(),
                candidates: cands
                    .into_iter()
                    .take(6)
                    .map(|d| RepairChoice {
                        kind: "datum".into(),
                        id: d.name.clone(),
                        distance_mm: None,
                        angle_deg: None,
                        related: false,
                    })
                    .collect(),
            }]))
        }
        SelectKind::Face => {
            let id: TopoId = sel
                .id
                .parse()
                .map_err(|e: kernel_api::ParseIdError| SelectionError::Invalid(e.to_string()))?;
            let r = FaceReference {
                id: id.clone(),
                normal: sel
                    .dir
                    .map(|a| kernel_api::gustave_math::Vec3::new(a[0], a[1], a[2])),
                centroid: sel.at.map(|a| Point3::new(a[0], a[1], a[2])),
                area: sel.size,
            };
            // Corps qui porte exactement le nom d'abord, puis résolution par lignée ou
            // géométrie dans l'ordre des corps.
            let order: Vec<usize> = (0..data.bodies.len())
                .filter(|&i| data.bodies[i].shape.faces.iter().any(|f| f.id == id))
                .chain(
                    (0..data.bodies.len())
                        .filter(|&i| !data.bodies[i].shape.faces.iter().any(|f| f.id == id)),
                )
                .collect();
            let mut first_err = None;
            for i in order {
                let shape = &data.bodies[i].shape;
                let resolver =
                    Resolver::new(&shape.faces, &[], &[]).with_histories(&[&shape.history]);
                match resolver.resolve_face(&r) {
                    Ok(res) => {
                        let ids = res.ids;
                        let name = ids.first().map(ToString::to_string).unwrap_or_default();
                        let primitive =
                            face_primitive(shape, &ids).map_err(SelectionError::Invalid)?;
                        return Ok(ResolvedEntity {
                            primitive,
                            name,
                            step: res.step.as_str(),
                            thread_features: Vec::new(),
                            faces: ids.iter().map(ToString::to_string).collect(),
                        });
                    }
                    Err(e) => {
                        if first_err.is_none() {
                            first_err = Some(LostReference::from_repair(index, sel, &e));
                        }
                    }
                }
            }
            Err(SelectionError::Lost(first_err.into_iter().collect()))
        }
        _ => Err(SelectionError::Invalid(format!(
            "reference #{index} `{}` must be a face or a datum",
            sel.id
        ))),
    }
}

/// Geometry of a face: plane (planar face) or axis (cylindrical or conical face).
pub fn face_primitive(
    shape: &crate::cache::BuiltShape,
    ids: &[TopoId],
) -> Result<Primitive, String> {
    if let Ok((c, n)) = planar_faces(shape, ids) {
        return Ok(Primitive::Plane {
            point: c,
            normal: n,
        });
    }
    let name = ids.first().map(ToString::to_string).unwrap_or_default();
    let g = crate::thread_feature::analyse_face(shape, ids)
        .map_err(|_| format!("face `{name}` is neither planar nor cylindrical / conical"))?;
    let mid = 0.5 * (g.s_min + g.s_max);
    Ok(Primitive::Axis {
        point: g.origin + g.axis * mid,
        direction: g.axis,
    })
}

/// Stored references of a mate side (`entity1` / `entity2`): none or one selection.
pub fn entity_of(o: &Object, key: &str) -> Result<Option<EdgeSelection>, String> {
    let sels = selections_at(o, key)?;
    match sels.len() {
        0 => Ok(None),
        1 => Ok(sels.into_iter().next()),
        n => Err(format!("`{key}` must hold one reference, got {n}")),
    }
}

/// Primitive kind required by `kind`, checked against a resolved primitive. A ball
/// joint accepts any primitive (its point).
pub fn check_compatible(kind: MateKind, prim: &Primitive, name: &str) -> Result<(), String> {
    let needs = kind.needs();
    match (needs, prim) {
        (None, _) | (Some("point"), _) => Ok(()),
        (Some("axis"), Primitive::Axis { .. }) | (Some("plane"), Primitive::Plane { .. }) => Ok(()),
        (Some(n), p) => Err(format!(
            "`{name}` is {} {}, a {} mate needs {} {n} ({})",
            if p.kind() == "axis" { "an" } else { "a" },
            p.kind(),
            kind.as_str(),
            if n == "axis" { "an" } else { "a" },
            if n == "axis" {
                "cylindrical face, construction axis, hole or thread axis"
            } else {
                "planar face, construction plane or hole frame"
            }
        )),
    }
}

/// The occurrence referenced by `key` and its component data.
pub fn mate_side<'a>(
    doc: &'a Document,
    outputs_key: impl Fn(ObjectId) -> Option<u64>,
    o: &Object,
    key: &str,
) -> Result<(&'a Object, std::sync::Arc<ComponentData>), String> {
    let occ = match o.props.get(key) {
        Some(Value::Ref(id)) => doc
            .get(*id)
            .ok_or_else(|| format!("the occurrence of `{key}` no longer exists"))?,
        _ => return Err(format!("missing `{key}` (an occurrence)")),
    };
    if occ.kind != OCCURRENCE_KIND {
        return Err(format!(
            "`{}` is a {}, not an occurrence",
            occ.name, occ.kind
        ));
    }
    let comp = match occ.props.get("component") {
        Some(Value::Ref(c)) => doc
            .get(*c)
            .ok_or_else(|| format!("the component of `{}` no longer exists", occ.name))?,
        _ => return Err(format!("occurrence `{}` has no component", occ.name)),
    };
    let data = component_data(comp, outputs_key(comp.id))?;
    Ok((occ, data))
}

/// Mate kind of a `design.mate` object.
pub fn mate_kind(o: &Object) -> Result<MateKind, String> {
    let t = text_prop(o, "mate")?
        .ok_or("missing `mate` (fixed, revolute, slider, ball, planar, coaxial, screw)")?;
    MateKind::parse(&t).ok_or_else(|| {
        format!(
            "unknown mate `{t}` (expected fixed, revolute, slider, ball, planar, coaxial or \
             screw)"
        )
    })
}

/// Relative placement stored in a fixed or slider mate.
pub fn relative_of(o: &Object) -> Result<Pose, String> {
    match o.props.get("relative") {
        Some(Value::Json(j)) => {
            Pose::from_json(j).ok_or_else(|| "`relative` is not a rigid placement".into())
        }
        None => Err("missing `relative` (relative placement captured at creation)".into()),
        Some(other) => Err(format!(
            "`relative` must be JSON, got {}",
            other.type_name()
        )),
    }
}

/// Thread carried by a resolved reference (thread feature, tapped hole, standard
/// fastener), if any.
fn thread_of(d: &ComponentData, e: &ResolvedEntity) -> Option<crate::threads::Thread> {
    d.threads
        .iter()
        .find(|t| {
            e.thread_features.contains(&t.feature)
                || t.thread.faces.iter().any(|f| e.faces.contains(f))
        })
        .map(|t| t.thread.clone())
}

/// Signed lead of a thread (mm per turn: pitch × starts, negative for a left-hand
/// thread).
pub fn thread_lead(t: &crate::threads::Thread) -> Option<f64> {
    let pitch = t
        .pitch_mm
        .or_else(|| t.tpi.filter(|n| *n > 0.0).map(|n| 25.4 / n))?;
    let lead = pitch * f64::from(t.starts.max(1));
    Some(if t.hand == crate::threads::Hand::Left {
        -lead
    } else {
        lead
    })
}

/// Lead of a screw mate read from the threads of its references: the external thread
/// when both carry one, else the only one.
fn screw_lead(
    d1: &ComponentData,
    e1: &ResolvedEntity,
    d2: &ComponentData,
    e2: &ResolvedEntity,
) -> Option<f64> {
    match (thread_of(d1, e1), thread_of(d2, e2)) {
        (Some(a), Some(b)) => thread_lead(if a.is_internal() { &b } else { &a }),
        (Some(t), None) | (None, Some(t)) => thread_lead(&t),
        (None, None) => None,
    }
}

fn thread_pairing(
    d1: &ComponentData,
    e1: &ResolvedEntity,
    d2: &ComponentData,
    e2: &ResolvedEntity,
) -> Option<serde_json::Value> {
    let (a, b) = (thread_of(d1, e1)?, thread_of(d2, e2)?);
    let p = crate::threads::pairing(&a, &b);
    let mut v = serde_json::to_value(&p).ok()?;
    let (ext, int) = if a.is_internal() { (&b, &a) } else { (&a, &b) };
    v["external"] = ext.designation.clone().into();
    v["internal"] = int.designation.clone().into();
    Some(v)
}

/// Evaluator of `design.mate` objects.
#[derive(Debug, Clone, Copy, Default)]
pub struct MateFeature;

impl Feature for MateFeature {
    fn kind(&self) -> &'static str {
        MATE_KIND
    }

    fn evaluate(&self, ctx: &EvalContext<'_>, o: &Object) -> Result<Outputs, Fault> {
        let kind = mate_kind(o)?;
        let doc = ctx.doc();
        let key_of = |id: ObjectId| match ctx.output(id, "snapshot_key") {
            Some(Value::Text(k)) => key_from_text(k),
            _ => None,
        };
        let (o1, d1) = mate_side(doc, key_of, o, "occurrence1")?;
        let (o2, d2) = mate_side(doc, key_of, o, "occurrence2")?;
        if o1.id == o2.id {
            return Err("a mate links two different occurrences".into());
        }
        let mut resolved = Vec::new();
        for (key, data) in [("entity1", &d1), ("entity2", &d2)] {
            let sel = entity_of(o, key)?;
            match sel {
                None if kind.needs().is_some() => {
                    return Err(format!("missing `{key}` (a face or a datum of the part)").into());
                }
                None => resolved.push(None),
                Some(sel) => {
                    let e =
                        resolve_entity(data, &sel, 0).map_err(|e| e.fault(&o.name, Some(key)))?;
                    check_compatible(kind, &e.primitive, &e.name)?;
                    resolved.push(Some(e));
                }
            }
        }
        let offset = if kind.uses_offset() {
            quantity_prop(ctx, o, "offset", Dimension::LENGTH, "5 mm", true)?.unwrap_or(0.0)
        } else {
            0.0
        };
        let relative = if kind.uses_relative() {
            relative_of(o)?
        } else {
            Pose::IDENTITY
        };
        // Liaison hélicoïdale : pas donné (`pitch`), sinon lu sur les filetages des deux
        // références (ADR-0033) ; le sens d'hélice d'un filet à gauche le rend négatif.
        let pitch = if kind == MateKind::Screw {
            let given = quantity_prop(ctx, o, "pitch", Dimension::LENGTH, "1 mm", true)?;
            let from_threads = match (&resolved[0], &resolved[1]) {
                (Some(e1), Some(e2)) => screw_lead(&d1, e1, &d2, e2),
                _ => None,
            };
            let left = from_threads.is_some_and(|l| l < 0.0);
            match (given, from_threads) {
                (Some(p), _) if p != 0.0 => {
                    if left {
                        -p.abs()
                    } else {
                        p
                    }
                }
                (_, Some(l)) => l,
                _ => {
                    return Err(Fault::new(
                        crate::codes::SCREW_PITCH_MISSING,
                        "a screw mate needs a `pitch` (or two threaded references: a thread, \
                         a tapped hole or a standard fastener)",
                    ));
                }
            }
        } else {
            0.0
        };
        let origin = Primitive::Point {
            point: Point3::ORIGIN,
        };
        let prim = |i: usize| resolved[i].as_ref().map_or(origin, |e| e.primitive);
        let constraint = Constraint {
            kind,
            bodies: [0, 1],
            prims: [prim(0), prim(1)],
            offset,
            flip: bool_prop(o, "flip")?,
            relative,
            pitch,
        };
        let body = |occ: &Object, data: &ComponentData| -> Result<SolverBody, String> {
            Ok(SolverBody {
                pose: occurrence_pose(occ)?,
                center: data.center(),
                fixed: false,
            })
        };
        let problem = Problem {
            bodies: vec![body(o1, &d1)?, body(o2, &d2)?],
            constraints: vec![constraint],
            length: CHARACTERISTIC_LENGTH,
        };
        let residual = residuals(&problem, &problem.bodies)[0];
        let mut out = Outputs::new();
        out.insert("mate".into(), Value::Text(kind.as_str().into()));
        out.insert("occurrence1".into(), Value::Text(o1.name.clone()));
        out.insert("occurrence2".into(), Value::Text(o2.name.clone()));
        for (i, e) in resolved.iter().enumerate() {
            out.insert(format!("geometry{}", i + 1), Value::Json(prim(i).to_json()));
            if let Some(e) = e {
                out.insert(format!("entity{}", i + 1), Value::Text(e.name.clone()));
            }
        }
        out.insert("offset_mm".into(), Value::Real(offset));
        out.insert("residual".into(), Value::Real(residual));
        out.insert(
            "satisfied".into(),
            Value::Bool(residual <= super::solver::SATISFIED_TOLERANCE),
        );
        out.insert("removes".into(), Value::Int(kind.nominal() as i64));
        if kind == MateKind::Screw {
            out.insert("pitch_mm".into(), Value::Real(pitch));
        }
        if kind.is_axial()
            && let (Some(e1), Some(e2)) = (&resolved[0], &resolved[1])
            && let Some(p) = thread_pairing(&d1, e1, &d2, e2)
        {
            out.insert("thread_pairing".into(), Value::Json(p));
        }
        Ok(out)
    }
}

/// How the references of a mate resolve (for `design.repair.list`).
pub fn mate_references(
    doc: &Document,
    o: &Object,
) -> Result<(Vec<SelectionStatus>, Vec<LostReference>), Fault> {
    let key_of = |id: ObjectId| match doc.outputs(id).and_then(|out| out.get("snapshot_key")) {
        Some(Value::Text(k)) => key_from_text(k),
        _ => None,
    };
    let mut resolved = Vec::new();
    let mut lost = Vec::new();
    for (key, occ_key) in [("entity1", "occurrence1"), ("entity2", "occurrence2")] {
        let Some(sel) = entity_of(o, key)? else {
            continue;
        };
        let (_, data) = mate_side(doc, key_of, o, occ_key)?;
        match resolve_entity(&data, &sel, 0) {
            Ok(e) => resolved.push(SelectionStatus {
                key: key.into(),
                index: 0,
                id: sel.id.clone(),
                step: e.step.into(),
                edges: if e.faces.is_empty() {
                    vec![e.name.clone()]
                } else {
                    e.faces.clone()
                },
            }),
            Err(SelectionError::Lost(l)) => lost.extend(l.into_iter().map(|mut x| {
                x.key = key.into();
                x
            })),
            Err(SelectionError::Invalid(m)) => return Err(m.into()),
        }
    }
    Ok((resolved, lost))
}

/// New stored reference of a mate side: a face of the part (`face`, current name in
/// the component) or a datum (`datum`). Returns the selection to store.
pub fn capture_entity(
    data: &ComponentData,
    face: Option<&str>,
    datum: Option<&str>,
) -> Result<EdgeSelection, String> {
    match (face, datum) {
        (Some(f), None) => {
            let id: TopoId = f
                .trim()
                .parse()
                .map_err(|e: kernel_api::ParseIdError| e.to_string())?;
            for b in &data.bodies {
                if let Some(d) = b.shape.faces.iter().find(|d| d.id == id) {
                    return Ok(EdgeSelection::face(d));
                }
            }
            let names: Vec<String> = data
                .bodies
                .iter()
                .flat_map(|b| b.shape.faces.iter().map(|d| format!("`{}`", d.id)))
                .take(8)
                .collect();
            Err(format!(
                "the part has no face `{id}` (faces: {}…)",
                names.join(", ")
            ))
        }
        (None, Some(d)) => {
            if data.datums.iter().any(|x| x.name == d.trim()) {
                Ok(EdgeSelection::by_name(SelectKind::Datum, d.trim()))
            } else {
                let names: Vec<String> = data
                    .datums
                    .iter()
                    .map(|x| format!("`{}`", x.name))
                    .collect();
                Err(format!(
                    "the part has no datum `{d}` ({})",
                    if names.is_empty() {
                        "it has no construction geometry, hole or thread axis".to_string()
                    } else {
                        format!("datums: {}", names.join(", "))
                    }
                ))
            }
        }
        (Some(_), Some(_)) => Err("give a `face` or a `datum`, not both".into()),
        (None, None) => Err("give a `face` or a `datum` of the part".into()),
    }
}
