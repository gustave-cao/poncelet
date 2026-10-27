//! Sweep and loft features (revue doc 19, R-903).
//!
//! Conception (français) :
//! - `design.sweep` : le profil (esquisse `profile`, ses contours fermés ou ses régions
//!   `regions`) est balayé le long du chemin (esquisse `path`) : lignes et arcs reliés
//!   bout à bout en **une seule chaîne** (ouverte ou fermée), **continue en tangence** à
//!   chaque jonction. Le chemin part de son extrémité la plus proche du profil (pour un
//!   chemin fermé : de son échantillon le plus proche). Le noyau polyédrique transporte
//!   le repère du profil sans torsion (double réflexion, `kernel-mesh`).
//! - `design.loft` : faces réglées entre deux sections ou plus (`sections`, esquisses
//!   d'un seul contour fermé sans trou chacune), dans l'ordre donné.
//!
//! Les deux fonctions combinent leur solide avec un corps comme une extrusion
//! (`operation` : `new`, `join`, `cut`, `intersect`, `target`) ; mêmes noms de faces
//! que l'extrusion pour le balayage (`side[boucle:segment]`, `start`, `end`). Toute la
//! géométrie vient des esquisses résolues, clé de cache stable : résultat bit à bit
//! identique d'une reconstruction à l'autre.

use crate::cache::{BuiltShape, StableHasher};
use crate::codes;
use crate::feature::{
    Engine, Evaluated, Operation, SKETCH_KIND, SketchInput, boolean_fault, feature_kernel_fault,
    material_of, operation_of, sketch_input, target_input,
};
use crate::placement::Frame;
use crate::profile::{SketchCurves, SketchPlane, diagnose_curves};
use gustave_api::{OpError, Registry, Risk, Session, TypedOp};
use gustave_document::{EvalContext, Fault, Object, ObjectId, Value};
use gustave_geom::Curve2;
use gustave_math::{Point2, Point3, Vec2};
use kernel_api::{Kernel, Profile};
use kernel_mesh::PathSweepParams;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

/// Kind of sweep features.
pub const SWEEP_KIND: &str = "design.sweep";
/// Kind of loft features.
pub const LOFT_KIND: &str = "design.loft";

/// `true` for the sweep and loft kinds.
pub fn is_sweep_kind(kind: &str) -> bool {
    kind == SWEEP_KIND || kind == LOFT_KIND
}

/// Distance under which two path ends join (mm).
const JOIN: f64 = 1e-6;
/// Angle above which two path curves are not tangent (radians).
const TANGENT: f64 = 1e-3;

/// Solved sketch `id` (status checked like a profile).
fn sketch_at(ctx: &EvalContext<'_>, id: ObjectId) -> Result<SketchInput, Fault> {
    let probe = Object::new(SKETCH_KIND, "probe").with("profile", Value::Ref(id));
    sketch_input(ctx, &probe)
}

/// Frame of sketch `id` (its own support, else the XY plane).
fn frame_of(ctx: &EvalContext<'_>, id: ObjectId) -> Frame {
    match ctx.output(id, "frame") {
        Some(Value::Json(j)) => Frame::from_json(j).unwrap_or(Frame::base(SketchPlane::XY, 0.0)),
        _ => Frame::base(SketchPlane::XY, 0.0),
    }
}

fn sketch_ref(o: &Object, key: &str) -> Result<ObjectId, Fault> {
    match o.props.get(key) {
        Some(Value::Ref(id)) => Ok(*id),
        Some(other) => Err(format!(
            "`{key}` must be a reference to a sketch, got {}",
            other.type_name()
        )
        .into()),
        None => Err(format!("missing `{key}` (a reference to a sketch)").into()),
    }
}

/// Profiles of a sketch: its closed contours, or the regions `regions` of `o`.
fn profiles_of(o: &Object, sk: &SketchInput, frame: &Frame) -> Result<Vec<Profile>, Fault> {
    if let Some(names) = crate::regions::regions_prop(o)? {
        return crate::regions::Arrangement::new(&sk.curves).profiles(
            frame.transform(),
            &names,
            &sk.name,
        );
    }
    let d = diagnose_curves(&sk.curves, frame.transform());
    if !d.issues.is_empty() {
        return Err(d.region_fault(
            &sk.name,
            &format!("profile `{}` is not a valid region: ", sk.name),
        ));
    }
    if d.profiles.is_empty() {
        return Err(Fault::new(
            codes::PROFILE_NO_LOOP,
            format!("profile `{}` has no closed loop", sk.name),
        )
        .with("profile", sk.name.as_str()));
    }
    Ok(d.profiles)
}

fn path_invalid(path: &str, reason: &str, detail: &str) -> Fault {
    Fault::new(
        codes::SWEEP_PATH_INVALID,
        format!("path `{path}` is not one chain of lines and arcs: {detail}"),
    )
    .with("path", path)
    .with("reason", reason)
}

/// Exact unit tangent of `c` at its start (`end = false`) or its end, along its
/// direction of travel.
fn tangent(c: &Curve2, end: bool) -> Option<Vec2> {
    match c {
        Curve2::Line(l) => (l.end - l.start).normalized(),
        Curve2::Arc(a) => {
            let t = if end {
                a.start_angle + a.sweep()
            } else {
                a.start_angle
            };
            Some(Vec2::new(-t.sin(), t.cos()))
        }
        Curve2::ArcCw(a) => {
            // Parcouru de `end_angle` vers `start_angle`, dans le sens horaire.
            let t = if end {
                a.start_angle
            } else {
                a.start_angle + a.sweep()
            };
            Some(Vec2::new(t.sin(), -t.cos()))
        }
        other => {
            let t = other.tessellate(1e-6);
            let n = t.len();
            if n < 2 {
                return None;
            }
            if end {
                (t[n - 1] - t[n - 2]).normalized()
            } else {
                (t[1] - t[0]).normalized()
            }
        }
    }
}

/// Orders the path curves into one tangent-continuous chain: oriented curves and
/// whether the chain is closed.
fn chain(sc: &SketchCurves, path: &str) -> Result<(Vec<Curve2>, bool), Fault> {
    let n = sc.curves.len();
    if n == 0 {
        return Err(path_invalid(path, "empty", "it has no line or arc"));
    }
    if n == 1
        && let Curve2::Circle(c) = &sc.curves[0]
    {
        return Ok((
            vec![Curve2::Arc(gustave_geom::Arc2::full_circle(
                c.center, c.radius, 0.0,
            ))],
            true,
        ));
    }
    if sc.curves.iter().any(|c| matches!(c, Curve2::Circle(_))) {
        return Err(path_invalid(
            path,
            "branching",
            "a circle can only be a path on its own",
        ));
    }
    let ends: Vec<[Point2; 2]> = sc.curves.iter().map(|c| [c.start(), c.end()]).collect();
    let meet = |p: Point2| {
        ends.iter()
            .flat_map(|e| e.iter())
            .filter(|q| q.distance(p) <= JOIN)
            .count()
    };
    for e in &ends {
        for p in e {
            if meet(*p) > 2 {
                return Err(path_invalid(
                    path,
                    "branching",
                    "more than two curve ends meet at one point",
                ));
            }
        }
    }
    // Départ : une extrémité libre (la première dans l'ordre des entités), sinon la
    // première courbe (chemin fermé).
    let free = (0..n).find_map(|i| {
        if meet(ends[i][0]) == 1 {
            Some((i, false))
        } else if meet(ends[i][1]) == 1 {
            Some((i, true))
        } else {
            None
        }
    });
    let closed = free.is_none();
    let (first, flip) = free.unwrap_or((0, false));
    let mut used = vec![false; n];
    let mut out: Vec<(usize, Curve2)> = Vec::with_capacity(n);
    let orient = |i: usize, flip: bool| {
        if flip {
            sc.curves[i].reversed()
        } else {
            sc.curves[i].clone()
        }
    };
    used[first] = true;
    out.push((first, orient(first, flip)));
    while let Some((_, last)) = out.last() {
        let tip = last.end();
        let next = (0..n).find_map(|i| {
            if used[i] {
                None
            } else if ends[i][0].distance(tip) <= JOIN {
                Some((i, false))
            } else if ends[i][1].distance(tip) <= JOIN {
                Some((i, true))
            } else {
                None
            }
        });
        let Some((i, f)) = next else { break };
        used[i] = true;
        out.push((i, orient(i, f)));
    }
    if out.len() != n {
        return Err(path_invalid(
            path,
            "disconnected",
            "its curves do not all join end to end",
        ));
    }
    // Continuité en tangence à chaque jonction (et à la fermeture).
    let joints = if closed { n } else { n - 1 };
    for k in 0..joints {
        let (ia, a) = &out[k];
        let (ib, b) = &out[(k + 1) % n];
        let (Some(u), Some(v)) = (tangent(a, true), tangent(b, false)) else {
            continue;
        };
        if u.dot(v).clamp(-1.0, 1.0).acos() > TANGENT {
            let at = a.end();
            return Err(Fault::new(
                codes::SWEEP_NOT_TANGENT,
                format!(
                    "path `{path}` has a corner at ({:.3}, {:.3}): E{} and E{} are not tangent \
                     (add a fillet arc or a tangency constraint)",
                    at.x, at.y, sc.entities[*ia], sc.entities[*ib]
                ),
            )
            .with("path", path)
            .with("at", vec![at.x, at.y])
            .with("entities", vec![sc.entities[*ia], sc.entities[*ib]]));
        }
    }
    Ok((out.into_iter().map(|(_, c)| c).collect(), closed))
}

/// World samples of an oriented chain (no repeated joints; closed: no repeated start).
fn samples(curves: &[Curve2], closed: bool, frame: &Frame, chord: f64) -> Vec<Point3> {
    let t = frame.transform();
    let mut pts: Vec<Point2> = Vec::new();
    for c in curves {
        let s = c.tessellate(chord);
        let skip = usize::from(!pts.is_empty());
        pts.extend(s.into_iter().skip(skip));
    }
    if closed && pts.len() > 1 && pts[0].distance(pts[pts.len() - 1]) <= JOIN {
        pts.pop();
    }
    pts.iter()
        .map(|p| t.apply_point(Point3::new(p.x, p.y, 0.0)))
        .collect()
}

/// Centre of the profiles (world): mean of their outer loop points.
fn profile_centre(profiles: &[Profile], chord: f64) -> Option<Point3> {
    let mut sum = [0.0; 3];
    let mut n = 0.0;
    for p in profiles {
        if let Some(poly) = p.polygons(chord).into_iter().next() {
            for q in &poly.points {
                let w = p.to_world(*q);
                sum[0] += w.x;
                sum[1] += w.y;
                sum[2] += w.z;
                n += 1.0;
            }
        }
    }
    (n > 0.0).then(|| Point3::new(sum[0] / n, sum[1] / n, sum[2] / n))
}

impl Engine {
    /// Evaluates (or fetches from the cache) a sweep or loft feature.
    pub(crate) fn evaluate_sweep(
        &self,
        ctx: &EvalContext<'_>,
        o: &Object,
        depth: usize,
    ) -> Result<Evaluated, Fault> {
        let operation = operation_of(o)?;
        let target = target_input(ctx, o, operation)?;
        let merged = crate::feature::merge_inputs(ctx, o)?;
        let material = material_of(ctx, o, target.as_ref())?;
        let chord = self.kernel.approximation_tolerance();
        let mut h = StableHasher::new();
        h.str(&o.kind)
            .str(&o.id.to_string())
            .str(&o.name)
            .str(operation.as_str())
            .f64(chord);
        if let Some(names) = crate::regions::regions_prop(o)? {
            h.str("regions");
            for n in &names {
                h.str(n);
            }
        }
        enum Plan {
            Sweep(Vec<Profile>, PathSweepParams),
            Loft(Vec<Profile>),
        }
        let (plan, frame) = if o.kind == SWEEP_KIND {
            let pid = sketch_ref(o, "profile")?;
            let qid = sketch_ref(o, "path")?;
            let (profile, path) = (sketch_at(ctx, pid)?, sketch_at(ctx, qid)?);
            let (pf, qf) = (frame_of(ctx, pid), frame_of(ctx, qid));
            h.curves(&profile.curves).curves(&path.curves);
            pf.hash(&mut h);
            qf.hash(&mut h);
            let profiles = profiles_of(o, &profile, &pf)?;
            let (curves, closed) = chain(&path.curves, &path.name)?;
            let mut pts = samples(&curves, closed, &qf, chord);
            // Départ du chemin au plus près du profil.
            if let Some(c) = profile_centre(&profiles, chord) {
                if closed {
                    let k = (0..pts.len())
                        .min_by(|&a, &b| pts[a].distance(c).total_cmp(&pts[b].distance(c)))
                        .unwrap_or(0);
                    pts.rotate_left(k);
                } else if let (Some(a), Some(b)) = (pts.first(), pts.last())
                    && b.distance(c) < a.distance(c)
                {
                    pts.reverse();
                }
            }
            let params = PathSweepParams {
                feature: o.name.clone(),
                path: pts,
                closed,
            };
            (Plan::Sweep(profiles, params), pf)
        } else {
            let ids: Vec<ObjectId> = match o.props.get("sections") {
                Some(Value::Refs(l)) => l.clone(),
                Some(other) => {
                    return Err(format!(
                        "`sections` must be a list of sketch references, got {}",
                        other.type_name()
                    )
                    .into());
                }
                None => Vec::new(),
            };
            if ids.len() < 2 {
                return Err(Fault::new(
                    codes::LOFT_SECTION_INVALID,
                    "a loft needs at least two section sketches",
                )
                .with("reason", "count")
                .with("count", ids.len()));
            }
            let mut sections = Vec::with_capacity(ids.len());
            let mut first = None;
            for id in ids {
                let sk = sketch_at(ctx, id)?;
                let f = frame_of(ctx, id);
                h.curves(&sk.curves);
                f.hash(&mut h);
                let probe = Object::new(LOFT_KIND, "probe");
                let mut ps = profiles_of(&probe, &sk, &f)?;
                let bad = |reason: &str, detail: &str| {
                    Fault::new(
                        codes::LOFT_SECTION_INVALID,
                        format!("loft section `{}` {detail}", sk.name),
                    )
                    .with("section", sk.name.as_str())
                    .with("reason", reason)
                };
                if ps.len() != 1 {
                    return Err(bad("several_loops", "must be one closed contour"));
                }
                let p = ps.remove(0);
                if !p.holes().is_empty() {
                    return Err(bad("holes", "must not have holes"));
                }
                first.get_or_insert(f);
                sections.push(p);
            }
            let frame = first.unwrap_or(Frame::base(SketchPlane::XY, 0.0));
            (Plan::Loft(sections), frame)
        };
        h.u64(target.as_ref().map_or(0, |t| t.key));
        crate::auto_op::hash_merged(&mut h, &merged);
        let key = h.finish();
        let body = target
            .as_ref()
            .map_or_else(|| o.name.clone(), |t| t.body.clone());
        let extra = vec![("frame".to_string(), Value::Json(frame.to_json()))];
        if let Some(shape) = self.cache.get(o.id, key) {
            return Ok(Evaluated {
                shape,
                key,
                body,
                operation,
                material,
                cached: true,
                extra,
            });
        }
        let what = if o.kind == SWEEP_KIND {
            "sweep"
        } else {
            "loft"
        };
        let (tool, mut history) = match plan {
            Plan::Sweep(profiles, params) => {
                let mut parts = Vec::with_capacity(profiles.len());
                for p in &profiles {
                    let r = self
                        .kernel
                        .sweep_path(p, &params)
                        .map_err(|e| feature_kernel_fault(e, what, &body))?;
                    parts.push(r);
                }
                self.union_parts(parts, &o.name)
                    .map_err(|e| feature_kernel_fault(e, what, &body))?
            }
            Plan::Loft(sections) => {
                let r = self
                    .kernel
                    .loft(&sections, &o.name)
                    .map_err(|e| feature_kernel_fault(e, what, &body))?;
                (r.shape, r.history)
            }
        };
        let (solid, base) = match (operation.boolean(), &target) {
            (Some(kind), Some(t)) => {
                let base = self.target_shape(ctx, t, depth)?;
                let r = self
                    .kernel
                    .boolean(&base.solid, &tool, kind, &o.name)
                    .map_err(|e| {
                        boolean_fault(e, operation, &t.body, Some((&base.solid, &tool)))
                    })?;
                history.extend(r.history);
                let shape =
                    self.merge_bodies(ctx, r.shape, &mut history, &merged, &o.name, depth)?;
                (shape, Some(base))
            }
            _ => (tool, None),
        };
        let built = Arc::new(BuiltShape::new(&self.kernel, solid, history)?);
        if let (Operation::Cut, Some(base)) = (operation, &base) {
            crate::feature::check_material_removed(
                &base.unit_mass,
                &built.unit_mass,
                &o.name,
                &target,
            )?;
        }
        self.cache.insert(o.id, key, built.clone());
        Ok(Evaluated {
            shape: built,
            key,
            body,
            operation,
            material,
            cached: false,
            extra,
        })
    }

    /// Union of the solids of several profiles (one profile: unchanged).
    fn union_parts(
        &self,
        parts: Vec<kernel_api::Op<kernel_mesh::MeshSolid>>,
        feature: &str,
    ) -> Result<(kernel_mesh::MeshSolid, kernel_api::TopoHistory), kernel_api::KernelError> {
        let mut it = parts.into_iter();
        let Some(first) = it.next() else {
            return Err(kernel_api::KernelError::Degenerate(
                "no profile to sweep".into(),
            ));
        };
        let (mut solid, mut history) = (first.shape, first.history);
        for p in it {
            history.extend(p.history);
            let r =
                self.kernel
                    .boolean(&solid, &p.shape, kernel_api::BooleanKind::Union, feature)?;
            history.extend(r.history);
            solid = r.shape;
        }
        Ok((solid, history))
    }
}

// ------------------------------------------------------------------ operations

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SweepParams {
    /// Feature name (generated when omitted: `Sweep1`…).
    #[serde(default)]
    name: Option<String>,
    /// Sketch of the profile (its closed contours, or `regions`).
    profile: String,
    /// Sketch of the path: lines and arcs joined end to end in one tangent-continuous
    /// chain (open or closed), or one circle. It must cross the profile plane.
    path: String,
    /// Regions of the profile sketch (names from design.profile.regions).
    #[serde(default)]
    regions: Option<Vec<String>>,
    /// `auto` (default: joins every body the new volume touches or overlaps, else a
    /// new body), `new`, `join`, `cut` or `intersect`.
    #[serde(default)]
    operation: Option<String>,
    /// Body to combine with; default: the latest body (not used by `auto`).
    #[serde(default)]
    target: Option<String>,
    /// Material of a new body.
    #[serde(default)]
    material: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LoftParams {
    /// Feature name (generated when omitted: `Loft1`…).
    #[serde(default)]
    name: Option<String>,
    /// Section sketches, in order (at least two), each one closed contour without
    /// holes, in different planes.
    sections: Vec<String>,
    /// `auto` (default: joins every body the new volume touches or overlaps, else a
    /// new body), `new`, `join`, `cut` or `intersect`.
    #[serde(default)]
    operation: Option<String>,
    /// Body to combine with; default: the latest body (not used by `auto`).
    #[serde(default)]
    target: Option<String>,
    /// Material of a new body.
    #[serde(default)]
    material: Option<String>,
}

fn combine_props(
    s: &mut Session,
    mut o: Object,
    operation: Option<&str>,
    target: Option<&str>,
    material: &Option<String>,
) -> Result<Object, OpError> {
    let op = crate::ops::parse_op(operation)?;
    crate::ops::check_material(material)?;
    let t = crate::ops::resolve_target(&s.doc, op, target, None)?;
    o = o.with("operation", Value::Text(op.as_str().into()));
    if let Some(t) = t {
        o = o.with("target", Value::Ref(t));
    }
    if let Some(m) = material {
        o = o.with("material", Value::Text(m.clone()));
    }
    Ok(o)
}

/// Registers `design.sweep` and `design.loft`.
pub(crate) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        SWEEP_KIND,
        "Sweep a profile along a path",
        "Creates a `design.sweep` feature: the closed contours (or `regions`) of the \
         profile sketch are swept along the path sketch — lines and arcs joined end to \
         end in one tangent-continuous chain, open or closed, or a circle. The path \
         starts at its end nearest the profile and must cross the profile plane; the \
         profile keeps its orientation relative to the path (no twist). Faces are named \
         like an extrusion (`side[loop:segment]`, `start`, `end`). Operation and target \
         as design.extrude.",
        Risk::Write,
        vec![(
            "Pipe along a bent path",
            json!({"profile": "Section", "path": "Route"}),
        )],
        |s, p: SweepParams| {
            crate::ops::recompute(s);
            let name = crate::ops::new_name(s, p.name.clone(), "Sweep")?;
            let pid = crate::ops::sketch_id(s, &p.profile)?;
            let qid = crate::ops::sketch_id(s, &p.path)?;
            if pid == qid {
                return Err(crate::ops::fail(path_invalid(
                    &p.path,
                    "same_sketch",
                    "the path must be another sketch than the profile",
                )));
            }
            let mut o = Object::new(SWEEP_KIND, name)
                .with("profile", Value::Ref(pid))
                .with("path", Value::Ref(qid));
            o = combine_props(
                s,
                o,
                p.operation.as_deref(),
                p.target.as_deref(),
                &p.material,
            )?;
            let o = crate::regions::region_props(s, o, &p.regions, &None)?;
            crate::ops::add_object(s, o, format!("Sweep {} along {}", p.profile, p.path))
        },
    ));
    r.register(TypedOp::new(
        LOFT_KIND,
        "Loft between sections",
        "Creates a `design.loft` feature: ruled faces join two or more section sketches \
         in the given order (each one closed contour without holes, in different planes; \
         the start points are matched automatically). Faces: `start`, `end` and \
         `side[0:i]` between sections i-1 and i. Operation and target as design.extrude.",
        Risk::Write,
        vec![(
            "Square to circle transition",
            json!({"sections": ["Base", "Top"]}),
        )],
        |s, p: LoftParams| {
            crate::ops::recompute(s);
            let name = crate::ops::new_name(s, p.name.clone(), "Loft")?;
            if p.sections.len() < 2 {
                return Err(crate::ops::fail(
                    Fault::new(
                        codes::LOFT_SECTION_INVALID,
                        "a loft needs at least two section sketches",
                    )
                    .with("reason", "count")
                    .with("count", p.sections.len()),
                ));
            }
            let ids = p
                .sections
                .iter()
                .map(|n| crate::ops::sketch_id(s, n))
                .collect::<Result<Vec<_>, _>>()?;
            let mut o = Object::new(LOFT_KIND, name).with("sections", Value::Refs(ids));
            o = combine_props(
                s,
                o,
                p.operation.as_deref(),
                p.target.as_deref(),
                &p.material,
            )?;
            crate::ops::add_object(s, o, format!("Loft {}", p.sections.join(", ")))
        },
    ));
}
