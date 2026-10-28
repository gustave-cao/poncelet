//! Positioning solver of assemblies: rigid placements under mate constraints.
//!
//! Conception (français) : chaque occurrence libre a six inconnues — une translation
//! `δ` (mm) et une petite rotation `θ` autour de son centre, exprimée en « mm
//! équivalents » (`ω = θ / L`, `L` = longueur caractéristique de l'assemblage) pour
//! que translations et rotations pèsent autant. Les liaisons donnent des résidus
//! (mm, ou sans dimension × `L` pour les directions), dérivés **exactement** par une
//! différentiation automatique directe (nombres duaux à 12 composantes : les six
//! inconnues de chacune des deux occurrences liées). La résolution est un
//! Levenberg–Marquardt dense à amortissement minimal `1e-6` : dans les directions
//! laissées libres par les liaisons, le pas est nul, si bien que le solveur déplace
//! le moins possible (pas de norme minimale) et qu'un assemblage déjà résolu n'est pas
//! touché du tout (sortie immédiate, même résultat au bit près).
//!
//! Les degrés de liberté restants sont le noyau du jacobien à la solution : une
//! orthonormalisation de Gram–Schmidt modifiée des lignes, liaison par liaison dans
//! l'ordre du document, donne le rang, ce que retire chaque liaison (une liaison qui
//! retire moins que son nombre nominal est **redondante**), puis une base du noyau
//! complétée par les vecteurs unitaires ; restreinte aux six inconnues d'une occurrence,
//! elle donne ses ddl (rotations, translations). Une liaison dont le résidu reste non
//! nul après résolution est **en conflit** (sur-contrainte incompatible).
//!
//! Tout est séquentiel, dans l'ordre du document, sans hasard ni table de hachage :
//! le résultat est déterministe au bit près.

use super::pose::{Pose, rotation_between};
use kernel_api::gustave_math::{Point3, Vec3};

/// Residual norm under which an assembly counts as solved (mm).
pub const SOLVE_TOLERANCE: f64 = 1e-10;
/// Residual above which a mate is reported as not satisfied (mm).
pub const SATISFIED_TOLERANCE: f64 = 1e-6;
const MAX_ITERATIONS: usize = 200;
const MU_MIN: f64 = 1e-6;
const MU_MAX: f64 = 1e10;
const RANK_TOLERANCE: f64 = 1e-7;
/// Weight of the drag goal with respect to the mates.
const GOAL_WEIGHT: f64 = 1e-2;
/// Weight (relative to the drag goal, per unit of the characteristic length) of the
/// orientation kept during the first phase of a drag: a free occurrence is translated
/// rather than turned, a pivot still turns (revue doc 19, R-703).
const DRAG_ORIENTATION_WEIGHT: f64 = 0.1;

/// Geometric primitive referenced by a mate, in the local frame of its occurrence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Primitive {
    /// A plane: a point and its unit normal (outward for a face).
    Plane {
        /// Point of the plane.
        point: Point3,
        /// Unit normal.
        normal: Vec3,
    },
    /// An axis: a point and a unit direction.
    Axis {
        /// Point of the axis.
        point: Point3,
        /// Unit direction.
        direction: Vec3,
    },
    /// A point.
    Point {
        /// Position.
        point: Point3,
    },
}

impl Primitive {
    /// Point of the primitive.
    pub fn point(&self) -> Point3 {
        match *self {
            Primitive::Plane { point, .. }
            | Primitive::Axis { point, .. }
            | Primitive::Point { point } => point,
        }
    }

    /// Direction (normal of a plane, direction of an axis).
    pub fn direction(&self) -> Option<Vec3> {
        match *self {
            Primitive::Plane { normal, .. } => Some(normal),
            Primitive::Axis { direction, .. } => Some(direction),
            Primitive::Point { .. } => None,
        }
    }

    /// `plane`, `axis` or `point`.
    pub fn kind(&self) -> &'static str {
        match self {
            Primitive::Plane { .. } => "plane",
            Primitive::Axis { .. } => "axis",
            Primitive::Point { .. } => "point",
        }
    }

    /// The primitive moved by a placement.
    pub fn placed(&self, pose: &Pose) -> Primitive {
        match *self {
            Primitive::Plane { point, normal } => Primitive::Plane {
                point: pose.apply_point(point),
                normal: pose.apply_vec(normal),
            },
            Primitive::Axis { point, direction } => Primitive::Axis {
                point: pose.apply_point(point),
                direction: pose.apply_vec(direction),
            },
            Primitive::Point { point } => Primitive::Point {
                point: pose.apply_point(point),
            },
        }
    }

    /// JSON form (`geometry1` / `geometry2` outputs of a mate).
    pub fn to_json(&self) -> serde_json::Value {
        let p = self.point();
        let mut v = serde_json::json!({"kind": self.kind(), "point": [p.x, p.y, p.z]});
        if let Some(d) = self.direction() {
            v["direction"] = serde_json::json!([d.x, d.y, d.z]);
        }
        v
    }

    /// Reads the JSON form.
    pub fn from_json(v: &serde_json::Value) -> Option<Primitive> {
        let point = crate::placement::json_point(v.get("point")?)?;
        let dir = || crate::placement::json_vec(v.get("direction")?);
        Some(match v.get("kind")?.as_str()? {
            "plane" => Primitive::Plane {
                point,
                normal: dir()?,
            },
            "axis" => Primitive::Axis {
                point,
                direction: dir()?,
            },
            "point" => Primitive::Point { point },
            _ => return None,
        })
    }
}

/// Kind of mate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MateKind {
    /// Rigid link (relative placement captured at creation).
    Fixed,
    /// Pivot: coincident axes and axis points (rotation about the axis left).
    Revolute,
    /// Slider: coincident axis lines, relative rotation locked (translation left).
    Slider,
    /// Ball joint: coincident points (three rotations left).
    Ball,
    /// Plane on plane: opposed (or aligned) normals and a distance.
    Planar,
    /// Coaxial: coincident axis lines (rotation and translation along the axis left).
    Coaxial,
    /// Screw (helical) joint: coincident axis lines, the translation along the axis
    /// coupled to the rotation about it by the pitch (one degree of freedom left: screwing
    /// in). ADR-0033.
    Screw,
}

impl MateKind {
    /// All kinds.
    pub const ALL: [MateKind; 7] = [
        MateKind::Fixed,
        MateKind::Revolute,
        MateKind::Slider,
        MateKind::Ball,
        MateKind::Planar,
        MateKind::Coaxial,
        MateKind::Screw,
    ];

    /// Identifier stored in the document (`fixed`, `revolute`…).
    pub fn as_str(self) -> &'static str {
        match self {
            MateKind::Fixed => "fixed",
            MateKind::Revolute => "revolute",
            MateKind::Slider => "slider",
            MateKind::Ball => "ball",
            MateKind::Planar => "planar",
            MateKind::Coaxial => "coaxial",
            MateKind::Screw => "screw",
        }
    }

    /// Parses an identifier (French names accepted: `fixe`, `pivot`, `glissiere`,
    /// `rotule`, `plan`, `coaxial`, `helicoidale`, `vis_ecrou`).
    pub fn parse(text: &str) -> Option<MateKind> {
        Some(match text.trim().to_ascii_lowercase().as_str() {
            "fixed" | "fixe" | "rigid" => MateKind::Fixed,
            "revolute" | "pivot" | "hinge" => MateKind::Revolute,
            "slider" | "glissiere" | "glissière" | "prismatic" => MateKind::Slider,
            "ball" | "rotule" | "spherical" => MateKind::Ball,
            "planar" | "plane" | "plan" | "plan_sur_plan" | "coincident" => MateKind::Planar,
            "coaxial" | "concentric" => MateKind::Coaxial,
            "screw" | "helical" | "helicoidal" | "helicoidale" | "hélicoïdale" | "vis_ecrou"
            | "vis-ecrou" | "vis-écrou" | "vis_écrou" => MateKind::Screw,
            _ => return None,
        })
    }

    /// Degrees of freedom removed by the mate alone.
    pub fn nominal(self) -> usize {
        match self {
            MateKind::Fixed => 6,
            MateKind::Revolute | MateKind::Slider | MateKind::Screw => 5,
            MateKind::Coaxial => 4,
            MateKind::Ball | MateKind::Planar => 3,
        }
    }

    /// Kind of primitive the mate needs on each side (`None`: no reference needed).
    pub fn needs(self) -> Option<&'static str> {
        match self {
            MateKind::Fixed => None,
            MateKind::Revolute | MateKind::Slider | MateKind::Coaxial | MateKind::Screw => {
                Some("axis")
            }
            MateKind::Planar => Some("plane"),
            MateKind::Ball => Some("point"),
        }
    }

    /// `true` when the mate uses the stored relative placement.
    pub fn uses_relative(self) -> bool {
        matches!(self, MateKind::Fixed | MateKind::Slider | MateKind::Screw)
    }

    /// `true` when the mate uses `offset` (screw: axial position at the reference
    /// angle, captured at creation).
    pub fn uses_offset(self) -> bool {
        matches!(
            self,
            MateKind::Planar | MateKind::Revolute | MateKind::Screw
        )
    }

    /// `true` for the mates whose two references are axes.
    pub fn is_axial(self) -> bool {
        matches!(
            self,
            MateKind::Coaxial | MateKind::Revolute | MateKind::Slider | MateKind::Screw
        )
    }
}

/// An occurrence seen by the solver.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolverBody {
    /// Current placement (starting point of the solve).
    pub pose: Pose,
    /// Rotation centre in local coordinates (centre of the local bounding box).
    pub center: Point3,
    /// Fixed occurrences do not move.
    pub fixed: bool,
}

/// A mate seen by the solver.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Constraint {
    /// Kind.
    pub kind: MateKind,
    /// Indices of the two occurrences (different).
    pub bodies: [usize; 2],
    /// Local primitives on each occurrence.
    pub prims: [Primitive; 2],
    /// Distance (planar, mm) or axial offset (revolute, mm).
    pub offset: f64,
    /// Planar: aligned normals instead of opposed; axes: opposed directions.
    pub flip: bool,
    /// Relative placement `T1⁻¹·T2` (fixed, slider, screw: reference angle).
    pub relative: Pose,
    /// Screw: signed lead (mm per turn; negative for a left-hand thread). 0 elsewhere.
    pub pitch: f64,
}

/// A positioning problem.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    /// Occurrences.
    pub bodies: Vec<SolverBody>,
    /// Mates.
    pub constraints: Vec<Constraint>,
    /// Characteristic length (mm) scaling rotations.
    pub length: f64,
}

/// Soft target of a drag: the local point `local` of occurrence `body` should reach the
/// world point `target`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Goal {
    /// Dragged occurrence.
    pub body: usize,
    /// Grabbed point, local coordinates.
    pub local: Point3,
    /// Wanted world position.
    pub target: Point3,
}

/// Result of [`solve`].
#[derive(Debug, Clone, PartialEq)]
pub struct Solution {
    /// Placements after the solve (same order as the bodies).
    pub poses: Vec<Pose>,
    /// Residual norm of each mate (mm).
    pub residuals: Vec<f64>,
    /// Gauss–Newton iterations made.
    pub iterations: usize,
    /// Every mate is satisfied.
    pub converged: bool,
}

/// Degrees of freedom left to one occurrence.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyDof {
    /// Remaining degrees of freedom (0 for a fixed occurrence).
    pub dof: usize,
    /// Of which rotations.
    pub rotations: usize,
    /// Of which translations.
    pub translations: usize,
    /// Free rotation directions (unit, world).
    pub rotation_axes: Vec<Vec3>,
    /// Free translation directions (unit, world).
    pub translation_directions: Vec<Vec3>,
}

/// What one mate does at the current placements.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConstraintStatus {
    /// Residual norm (mm).
    pub residual: f64,
    /// Degrees of freedom actually removed (incremental, in document order).
    pub removed: usize,
    /// Degrees of freedom the mate removes alone.
    pub nominal: usize,
}

impl ConstraintStatus {
    /// Residual above [`SATISFIED_TOLERANCE`].
    pub fn conflicting(&self) -> bool {
        self.residual > SATISFIED_TOLERANCE
    }

    /// Removes no degree of freedom at all: every equation repeats earlier mates (a
    /// mate that removes some but not all of its nominal degrees of freedom — a coaxial
    /// mate after a plane-on-plane mate — is normal and only [`Self::partial`]).
    pub fn redundant(&self) -> bool {
        self.nominal > 0 && self.removed == 0
    }

    /// Removes fewer degrees of freedom than nominal (some are already removed).
    pub fn partial(&self) -> bool {
        self.removed > 0 && self.removed < self.nominal
    }
}

/// Result of [`analyze`].
#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    /// Rank of the constraint jacobian.
    pub rank: usize,
    /// Remaining degrees of freedom of the whole assembly.
    pub dof: usize,
    /// Per occurrence.
    pub bodies: Vec<BodyDof>,
    /// Per mate.
    pub constraints: Vec<ConstraintStatus>,
}

// ------------------------------------------------------------------ dual numbers

const NV: usize = 12;

#[derive(Clone, Copy)]
struct Ds {
    v: f64,
    d: [f64; NV],
}

#[derive(Clone, Copy)]
struct Dv {
    v: Vec3,
    d: [Vec3; NV],
}

impl Ds {
    fn constant(v: f64) -> Self {
        Self { v, d: [0.0; NV] }
    }
    fn scale(self, k: f64) -> Ds {
        let mut d = self.d;
        for a in &mut d {
            *a *= k;
        }
        Ds { v: self.v * k, d }
    }
    /// `atan2(self, x)` (angle of the vector `(x, self)`).
    fn atan2(self, x: Ds) -> Ds {
        let r2 = x.v * x.v + self.v * self.v;
        let mut d = [0.0; NV];
        if r2 > 0.0 {
            for (i, a) in d.iter_mut().enumerate() {
                *a = (x.v * self.d[i] - self.v * x.d[i]) / r2;
            }
        }
        Ds {
            v: self.v.atan2(x.v),
            d,
        }
    }
    fn sub(self, o: Ds) -> Ds {
        let mut d = self.d;
        for (a, b) in d.iter_mut().zip(o.d) {
            *a -= b;
        }
        Ds { v: self.v - o.v, d }
    }
}

impl Dv {
    fn add(self, o: Dv) -> Dv {
        let mut d = self.d;
        for (a, b) in d.iter_mut().zip(o.d) {
            *a += b;
        }
        Dv { v: self.v + o.v, d }
    }
    fn sub(self, o: Dv) -> Dv {
        let mut d = self.d;
        for (a, b) in d.iter_mut().zip(o.d) {
            *a -= b;
        }
        Dv { v: self.v - o.v, d }
    }
    fn scale(self, s: f64) -> Dv {
        let mut d = self.d;
        for a in &mut d {
            *a = *a * s;
        }
        Dv { v: self.v * s, d }
    }
    /// `self · s` for a dual scalar `s`.
    fn mul(self, s: Ds) -> Dv {
        let mut d = self.d;
        for (i, a) in d.iter_mut().enumerate() {
            *a = *a * s.v + self.v * s.d[i];
        }
        Dv { v: self.v * s.v, d }
    }
    fn dot(self, o: Dv) -> Ds {
        let mut d = [0.0; NV];
        for (i, a) in d.iter_mut().enumerate() {
            *a = self.d[i].dot(o.v) + self.v.dot(o.d[i]);
        }
        Ds {
            v: self.v.dot(o.v),
            d,
        }
    }
    fn cross(self, o: Dv) -> Dv {
        let mut d = [Vec3::ZERO; NV];
        for (i, a) in d.iter_mut().enumerate() {
            *a = self.d[i].cross(o.v) + self.v.cross(o.d[i]);
        }
        Dv {
            v: self.v.cross(o.v),
            d,
        }
    }
    fn components(self) -> [Ds; 3] {
        let pick = |f: fn(Vec3) -> f64| Ds {
            v: f(self.v),
            d: std::array::from_fn(|i| f(self.d[i])),
        };
        [pick(|v| v.x), pick(|v| v.y), pick(|v| v.z)]
    }
}

const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];

/// World point of local `p` on the occurrence in `slot` (0 or 1), with its tangents.
fn world_point(body: &SolverBody, slot: usize, p: Point3, length: f64) -> Dv {
    let w = body.pose.apply_point(p);
    let c = body.pose.apply_point(body.center);
    let mut d = [Vec3::ZERO; NV];
    if !body.fixed {
        for (j, e) in AXES.iter().enumerate() {
            d[6 * slot + j] = *e;
            d[6 * slot + 3 + j] = e.cross(w - c) * (1.0 / length);
        }
    }
    Dv { v: w.to_vec(), d }
}

/// World vector of local `v` on the occurrence in `slot`, with its tangents.
fn world_vec(body: &SolverBody, slot: usize, v: Vec3, length: f64) -> Dv {
    let w = body.pose.apply_vec(v);
    let mut d = [Vec3::ZERO; NV];
    if !body.fixed {
        for (j, e) in AXES.iter().enumerate() {
            d[6 * slot + 3 + j] = e.cross(w) * (1.0 / length);
        }
    }
    Dv { v: w, d }
}

fn constant_vec(v: Vec3) -> Dv {
    Dv {
        v,
        d: [Vec3::ZERO; NV],
    }
}

fn rows_of(c: &Constraint, bodies: &[SolverBody], length: f64) -> Vec<Ds> {
    let (b1, b2) = (&bodies[c.bodies[0]], &bodies[c.bodies[1]]);
    let l = length;
    let p1 = world_point(b1, 0, c.prims[0].point(), l);
    let p2 = world_point(b2, 1, c.prims[1].point(), l);
    let dir = |b: &SolverBody, slot: usize, prim: &Primitive| {
        world_vec(b, slot, prim.direction().unwrap_or(Vec3::Z), l)
    };
    let mut rows = Vec::with_capacity(9);
    let rotation_lock = |rows: &mut Vec<Ds>| {
        for e in [Vec3::X, Vec3::Y] {
            let v2 = world_vec(b2, 1, e, l);
            let v1 = world_vec(b1, 0, c.relative.apply_vec(e), l);
            rows.extend(v2.sub(v1).scale(l).components());
        }
    };
    match c.kind {
        MateKind::Planar => {
            let n1 = dir(b1, 0, &c.prims[0]);
            let n2 = dir(b2, 1, &c.prims[1]);
            let s = if c.flip { -1.0 } else { 1.0 };
            rows.extend(n2.add(n1.scale(s)).scale(l).components());
            rows.push(p2.sub(p1).dot(n1).sub(Ds::constant(c.offset)));
        }
        MateKind::Coaxial | MateKind::Revolute => {
            let d1 = dir(b1, 0, &c.prims[0]);
            let d2 = dir(b2, 1, &c.prims[1]);
            let s = if c.flip { -1.0 } else { 1.0 };
            rows.extend(d2.sub(d1.scale(s)).scale(l).components());
            let u = p2.sub(p1);
            if c.kind == MateKind::Coaxial {
                rows.extend(u.sub(d1.mul(u.dot(d1))).components());
            } else {
                rows.extend(u.sub(d1.scale(c.offset)).components());
            }
        }
        MateKind::Screw => {
            // Axes confondus (comme la liaison coaxiale), puis le couplage : position
            // axiale − décalage − pas × angle / 2π, ramenée à ± pas / 2 (toute position
            // le long du filet qui respecte l'angle convient : visser d'un tour avance
            // d'un pas). L'angle est celui du corps 2 autour de l'axe du corps 1, compté
            // depuis la position de référence capturée à la création (`relative`).
            let d1 = dir(b1, 0, &c.prims[0]);
            let d2 = dir(b2, 1, &c.prims[1]);
            let s = if c.flip { -1.0 } else { 1.0 };
            rows.extend(d2.sub(d1.scale(s)).scale(l).components());
            let u = p2.sub(p1);
            rows.extend(u.sub(d1.mul(u.dot(d1))).components());
            let e1 = super::pose::orthogonal(c.prims[0].direction().unwrap_or(Vec3::Z));
            let r1 = world_vec(b1, 0, e1, l);
            let r2 = world_vec(b2, 1, c.relative.inverse_vec(e1), l);
            let theta = r1.cross(r2).dot(d1).atan2(r1.dot(r2));
            let mut v = u
                .dot(d1)
                .sub(Ds::constant(c.offset))
                .sub(theta.scale(c.pitch / std::f64::consts::TAU));
            let lead = c.pitch.abs();
            if lead > 0.0 {
                v.v -= (v.v / lead).round() * lead;
            }
            rows.push(v);
        }
        MateKind::Slider => {
            rotation_lock(&mut rows);
            let d1 = dir(b1, 0, &c.prims[0]);
            let u = p2.sub(p1);
            rows.extend(u.sub(d1.mul(u.dot(d1))).components());
        }
        MateKind::Ball => rows.extend(p2.sub(p1).components()),
        MateKind::Fixed => {
            rotation_lock(&mut rows);
            let q = world_point(b1, 0, c.relative.origin, l);
            let t2 = world_point(b2, 1, Point3::ORIGIN, l);
            rows.extend(t2.sub(q).components());
        }
    }
    rows
}

/// A drag goal as used by one phase of the solve.
#[derive(Debug, Clone, Copy)]
struct DragPhase<'a> {
    /// The goal.
    goal: &'a Goal,
    /// Orientation of the dragged occurrence to keep softly (first phase).
    keep: Option<Pose>,
}

fn goal_rows(d: DragPhase<'_>, bodies: &[SolverBody], length: f64) -> Vec<Ds> {
    let g = d.goal;
    let body = &bodies[g.body];
    let p = world_point(body, 0, g.local, length);
    let mut rows = p
        .sub(constant_vec(g.target.to_vec()))
        .scale(GOAL_WEIGHT)
        .components()
        .to_vec();
    // Orientation gardée : les axes X et Y locaux restent proches de leur direction au
    // début du glisser (rotation parasite d'une pièce libre évitée).
    if let Some(keep) = d.keep {
        for e in [Vec3::X, Vec3::Y] {
            let v = world_vec(body, 0, e, length);
            rows.extend(
                v.sub(constant_vec(keep.apply_vec(e)))
                    .scale(length * GOAL_WEIGHT * DRAG_ORIENTATION_WEIGHT)
                    .components(),
            );
        }
    }
    rows
}

/// Column offset of each body in the unknown vector (`None` for fixed bodies).
fn columns(bodies: &[SolverBody]) -> (Vec<Option<usize>>, usize) {
    let mut n = 0;
    let cols = bodies
        .iter()
        .map(|b| {
            if b.fixed {
                None
            } else {
                n += 6;
                Some(n - 6)
            }
        })
        .collect();
    (cols, n)
}

/// Residual rows of every constraint (and of the goal), with their bodies.
fn all_rows(
    p: &Problem,
    bodies: &[SolverBody],
    goal: Option<DragPhase<'_>>,
) -> Vec<(Ds, [usize; 2])> {
    let mut out = Vec::new();
    for c in &p.constraints {
        for r in rows_of(c, bodies, p.length) {
            out.push((r, c.bodies));
        }
    }
    if let Some(d) = goal {
        for r in goal_rows(d, bodies, p.length) {
            out.push((r, [d.goal.body, d.goal.body]));
        }
    }
    out
}

/// Dense jacobian row of a dual residual.
fn jacobian_row(r: &Ds, pair: [usize; 2], cols: &[Option<usize>], n: usize) -> Vec<f64> {
    let mut row = vec![0.0; n];
    for (slot, b) in pair.iter().enumerate() {
        if let Some(c0) = cols[*b] {
            for j in 0..6 {
                row[c0 + j] += r.d[6 * slot + j];
            }
        }
        if pair[0] == pair[1] {
            break;
        }
    }
    row
}

fn cost_of(rows: &[(Ds, [usize; 2])]) -> f64 {
    rows.iter().map(|(r, _)| r.v * r.v).sum()
}

fn apply_step(
    p: &Problem,
    bodies: &[SolverBody],
    cols: &[Option<usize>],
    x: &[f64],
) -> Vec<SolverBody> {
    bodies
        .iter()
        .zip(cols)
        .map(|(b, c)| match c {
            None => *b,
            Some(c0) => {
                let delta = Vec3::new(x[*c0], x[c0 + 1], x[c0 + 2]);
                let w = Vec3::new(x[c0 + 3], x[c0 + 4], x[c0 + 5]) * (1.0 / p.length);
                let center = b.pose.apply_point(b.center);
                SolverBody {
                    pose: b.pose.moved(delta, w, center),
                    ..*b
                }
            }
        })
        .collect()
}

/// Solves `(A + mu·I) x = b` by Cholesky (`A` symmetric positive semi-definite, `n×n`
/// row-major). `None` when the matrix is not positive definite.
fn cholesky_solve(a: &[f64], n: usize, mu: f64, b: &[f64]) -> Option<Vec<f64>> {
    let mut l = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..=i {
            let mut s = a[i * n + j] + if i == j { mu } else { 0.0 };
            for k in 0..j {
                s -= l[i * n + k] * l[j * n + k];
            }
            if i == j {
                if !s.is_finite() || s <= 0.0 {
                    return None;
                }
                l[i * n + i] = s.sqrt();
            } else {
                l[i * n + j] = s / l[j * n + j];
            }
        }
    }
    let mut y = vec![0.0; n];
    for i in 0..n {
        let mut s = b[i];
        for k in 0..i {
            s -= l[i * n + k] * y[k];
        }
        y[i] = s / l[i * n + i];
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut s = y[i];
        for k in i + 1..n {
            s -= l[k * n + i] * x[k];
        }
        x[i] = s / l[i * n + i];
    }
    Some(x)
}

/// Levenberg–Marquardt from the current placements. Returns the bodies and the number
/// of iterations.
fn levenberg_marquardt(
    p: &Problem,
    start: Vec<SolverBody>,
    goal: Option<DragPhase<'_>>,
) -> (Vec<SolverBody>, usize) {
    let (cols, n) = columns(&start);
    let mut bodies = start;
    if n == 0 {
        return (bodies, 0);
    }
    let mut mu = MU_MIN;
    let mut iterations = 0;
    let mut rows = all_rows(p, &bodies, goal);
    let mut cost = cost_of(&rows);
    while iterations < MAX_ITERATIONS {
        // Les objectifs de glissement ne sont jamais « atteints » : seul le critère de
        // stagnation arrête la première phase.
        if goal.is_none() && cost.sqrt() <= SOLVE_TOLERANCE {
            break;
        }
        iterations += 1;
        let mut a = vec![0.0; n * n];
        let mut g = vec![0.0; n];
        for (r, pair) in &rows {
            let jr = jacobian_row(r, *pair, &cols, n);
            for i in 0..n {
                if jr[i] == 0.0 {
                    continue;
                }
                g[i] -= jr[i] * r.v;
                for j in 0..n {
                    a[i * n + j] += jr[i] * jr[j];
                }
            }
        }
        let mut accepted = None;
        while mu <= MU_MAX {
            if let Some(x) = cholesky_solve(&a, n, mu, &g) {
                let trial = apply_step(p, &bodies, &cols, &x);
                let trial_rows = all_rows(p, &trial, goal);
                let c = cost_of(&trial_rows);
                if c < cost {
                    accepted = Some((trial, trial_rows, c, x));
                    mu = (mu * 0.1).max(MU_MIN);
                    break;
                }
            }
            mu *= 10.0;
        }
        let Some((trial, trial_rows, c, x)) = accepted else {
            break; // plus de progrès possible (conflit ou minimum de l'objectif)
        };
        let step: f64 = x.iter().map(|v| v * v).sum::<f64>().sqrt();
        let gain = cost - c;
        bodies = trial;
        rows = trial_rows;
        cost = c;
        if step < 1e-13 || gain <= 1e-30 {
            break;
        }
    }
    (bodies, iterations)
}

/// Residual norm of each constraint.
pub fn residuals(p: &Problem, bodies: &[SolverBody]) -> Vec<f64> {
    p.constraints
        .iter()
        .map(|c| {
            rows_of(c, bodies, p.length)
                .iter()
                .map(|r| r.v * r.v)
                .sum::<f64>()
                .sqrt()
        })
        .collect()
}

/// Solves the placements: every mate satisfied, moving the occurrences as little as
/// possible. With a `goal` (drag), the grabbed point is first pulled towards its target
/// within the remaining degrees of freedom — first keeping the orientation of the
/// dragged occurrence softly (a free part is translated, not turned), then without —
/// and the mates are enforced exactly.
pub fn solve(p: &Problem, goal: Option<&Goal>) -> Solution {
    let mut bodies = p.bodies.clone();
    let mut iterations = 0;
    if let Some(g) = goal
        && !bodies[g.body].fixed
    {
        for keep in [Some(p.bodies[g.body].pose), None] {
            let (b, it) = levenberg_marquardt(p, bodies, Some(DragPhase { goal: g, keep }));
            bodies = b;
            iterations += it;
        }
    }
    let (bodies, it) = levenberg_marquardt(p, bodies, None);
    iterations += it;
    let residuals = residuals(p, &bodies);
    Solution {
        converged: residuals.iter().all(|r| *r <= SATISFIED_TOLERANCE),
        poses: bodies.iter().map(|b| b.pose).collect(),
        residuals,
        iterations,
    }
}

// ------------------------------------------------------------------ analysis

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Orthogonalises `v` against `basis` (twice, for stability); returns the remaining
/// norm.
fn reduce(v: &mut [f64], basis: &[Vec<f64>]) -> f64 {
    for _ in 0..2 {
        for b in basis {
            let k = dot(v, b);
            for (x, y) in v.iter_mut().zip(b) {
                *x -= k * y;
            }
        }
    }
    dot(v, v).sqrt()
}

/// Adds `v` to the orthonormal `basis` if it is independent; returns `true` if added.
fn push_independent(basis: &mut Vec<Vec<f64>>, mut v: Vec<f64>, tol: f64) -> bool {
    let scale = dot(&v, &v).sqrt();
    if scale == 0.0 {
        return false;
    }
    let rest = reduce(&mut v, basis);
    if rest <= tol * scale.max(1.0) {
        return false;
    }
    for x in &mut v {
        *x /= rest;
    }
    basis.push(v);
    true
}

/// Orthonormal basis of the span of `vectors` (in order).
fn span(vectors: impl IntoIterator<Item = Vec<f64>>, tol: f64) -> Vec<Vec<f64>> {
    let mut basis = Vec::new();
    for v in vectors {
        push_independent(&mut basis, v, tol);
    }
    basis
}

/// Orthonormal basis of the complement of `basis` in ℝⁿ (unit vectors completed).
fn complement(basis: &[Vec<f64>], n: usize) -> Vec<Vec<f64>> {
    let mut all: Vec<Vec<f64>> = basis.to_vec();
    let mut out = Vec::new();
    for j in 0..n {
        if all.len() == n {
            break;
        }
        let mut e = vec![0.0; n];
        e[j] = 1.0;
        let rest = reduce(&mut e, &all);
        if rest > 1e-6 {
            for x in &mut e {
                *x /= rest;
            }
            all.push(e.clone());
            out.push(e);
        }
    }
    out
}

fn vec3(v: &[f64]) -> Vec3 {
    Vec3::new(v[0] + 0.0, v[1] + 0.0, v[2] + 0.0)
}

/// Degrees of freedom of one body from the null space restricted to its columns.
fn body_dof(null: &[Vec<f64>], c0: usize) -> BodyDof {
    let tol = 1e-6;
    let six: Vec<Vec<f64>> = null.iter().map(|v| v[c0..c0 + 6].to_vec()).collect();
    let dof = span(six.iter().cloned(), tol).len();
    let rot = span(six.iter().map(|v| v[3..6].to_vec()), tol);
    let k = six.len();
    // Combinaisons sans rotation : noyau de la matrice 3×k des parties rotation.
    let theta_rows: Vec<Vec<f64>> = (0..3)
        .map(|r| six.iter().map(|v| v[3 + r]).collect())
        .collect();
    let row_space = span(theta_rows, tol);
    let pure = complement(&row_space, k);
    let trans = span(
        pure.iter().map(|c| {
            let mut d = vec![0.0; 3];
            for (j, cj) in c.iter().enumerate() {
                for (i, di) in d.iter_mut().enumerate() {
                    *di += cj * six[j][i];
                }
            }
            d
        }),
        tol,
    );
    BodyDof {
        dof,
        rotations: rot.len(),
        translations: dof.saturating_sub(rot.len()),
        rotation_axes: rot.iter().map(|v| vec3(v)).collect(),
        translation_directions: trans.iter().map(|v| vec3(v)).collect(),
    }
}

/// Rank, remaining degrees of freedom and redundant / conflicting mates at the current
/// placements (no solve).
pub fn analyze(p: &Problem) -> Analysis {
    let (cols, n) = columns(&p.bodies);
    let mut basis: Vec<Vec<f64>> = Vec::new();
    let mut constraints = Vec::with_capacity(p.constraints.len());
    for c in &p.constraints {
        let rows = rows_of(c, &p.bodies, p.length);
        let before = basis.len();
        for r in &rows {
            let jr = jacobian_row(r, c.bodies, &cols, n);
            push_independent(&mut basis, jr, RANK_TOLERANCE);
        }
        constraints.push(ConstraintStatus {
            residual: rows.iter().map(|r| r.v * r.v).sum::<f64>().sqrt(),
            removed: basis.len() - before,
            nominal: c.kind.nominal(),
        });
    }
    let rank = basis.len();
    let null = complement(&basis, n);
    let bodies = p
        .bodies
        .iter()
        .zip(&cols)
        .map(|(_, c)| match c {
            None => BodyDof {
                dof: 0,
                rotations: 0,
                translations: 0,
                rotation_axes: Vec::new(),
                translation_directions: Vec::new(),
            },
            Some(c0) => body_dof(&null, *c0),
        })
        .collect();
    Analysis {
        rank,
        dof: n - rank,
        bodies,
        constraints,
    }
}

/// Moves one occurrence of constraint `k` so that the mate is (nearly) satisfied on its
/// own: a good starting point for the solver when a mate is created (a half turn
/// between two faces would otherwise sit on a saddle point). The second occurrence moves
/// unless it is fixed. Returns `false` when both occurrences are fixed.
pub fn prealign(p: &mut Problem, k: usize) -> bool {
    let c = p.constraints[k];
    let moving_slot = if !p.bodies[c.bodies[1]].fixed {
        1
    } else if !p.bodies[c.bodies[0]].fixed {
        0
    } else {
        return false;
    };
    let other_slot = 1 - moving_slot;
    let mb = c.bodies[moving_slot];
    let ob = c.bodies[other_slot];
    let world = |b: usize, slot: usize| c.prims[slot].placed(&p.bodies[b].pose);
    let (wm, wo) = (world(mb, moving_slot), world(ob, other_slot));
    let center = p.bodies[mb].pose.apply_point(p.bodies[mb].center);
    // 1. Orientation.
    let mut pose = p.bodies[mb].pose;
    if let (Some(dm), Some(d_o)) = (wm.direction(), wo.direction())
        && c.kind != MateKind::Fixed
        && c.kind != MateKind::Ball
    {
        let sign = match c.kind {
            MateKind::Planar => {
                if c.flip {
                    1.0
                } else {
                    -1.0
                }
            }
            _ => {
                if c.flip {
                    -1.0
                } else {
                    1.0
                }
            }
        };
        let w = rotation_between(dm, d_o * sign);
        pose = pose.moved(Vec3::ZERO, w, center);
    }
    if c.kind == MateKind::Fixed {
        return true;
    }
    // 2. Position.
    let wm = c.prims[moving_slot].placed(&pose);
    let pm = wm.point();
    let po = wo.point();
    let d1 = if moving_slot == 0 { wm } else { wo }
        .direction()
        .unwrap_or(Vec3::Z);
    // Vecteur p2 − p1 voulu, selon la liaison.
    let (p1, p2) = if moving_slot == 0 { (pm, po) } else { (po, pm) };
    let u = p2 - p1;
    let correction_u = match c.kind {
        MateKind::Planar => d1 * (c.offset - u.dot(d1)),
        MateKind::Coaxial | MateKind::Slider | MateKind::Screw => -(u - d1 * u.dot(d1)),
        MateKind::Revolute => d1 * c.offset - u,
        MateKind::Ball => -u,
        MateKind::Fixed => Vec3::ZERO,
    };
    // Déplacer p2 de +correction, ou p1 de −correction.
    let delta = if moving_slot == 1 {
        correction_u
    } else {
        -correction_u
    };
    pose = pose.moved(delta, Vec3::ZERO, center);
    p.bodies[mb].pose = pose;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(pose: Pose, fixed: bool) -> SolverBody {
        SolverBody {
            pose,
            center: Point3::new(5.0, 5.0, 5.0),
            fixed,
        }
    }

    fn plane(p: [f64; 3], n: [f64; 3]) -> Primitive {
        Primitive::Plane {
            point: Point3::new(p[0], p[1], p[2]),
            normal: Vec3::new(n[0], n[1], n[2]),
        }
    }

    fn axis(p: [f64; 3], d: [f64; 3]) -> Primitive {
        Primitive::Axis {
            point: Point3::new(p[0], p[1], p[2]),
            direction: Vec3::new(d[0], d[1], d[2]),
        }
    }

    fn mate(kind: MateKind, prims: [Primitive; 2]) -> Constraint {
        Constraint {
            kind,
            bodies: [0, 1],
            prims,
            offset: 0.0,
            flip: false,
            relative: Pose::IDENTITY,
            pitch: 0.0,
        }
    }

    fn problem(constraints: Vec<Constraint>, second: Pose) -> Problem {
        Problem {
            bodies: vec![body(Pose::IDENTITY, true), body(second, false)],
            constraints,
            length: 100.0,
        }
    }

    fn skew() -> Pose {
        Pose::IDENTITY.moved(
            Vec3::new(30.0, -12.0, 8.0),
            Vec3::new(0.2, 0.1, -0.3),
            Point3::new(5.0, 5.0, 5.0),
        )
    }

    #[test]
    fn planar_then_coaxial_leaves_rotation_only() {
        // Cube 10 mm (fixed) and a second cube: top face on top face, then coaxial
        // axes through the face centres.
        let top = plane([5.0, 5.0, 10.0], [0.0, 0.0, 1.0]);
        let bottom = plane([5.0, 5.0, 0.0], [0.0, 0.0, -1.0]);
        let mut p = problem(vec![mate(MateKind::Planar, [top, bottom])], skew());
        let sol = solve(&p, None);
        assert!(sol.converged, "{:?}", sol.residuals);
        p.bodies[1].pose = sol.poses[1];
        let a = analyze(&p);
        assert_eq!(a.bodies[1].dof, 3);
        assert_eq!((a.bodies[1].rotations, a.bodies[1].translations), (1, 2));
        assert!((a.bodies[1].rotation_axes[0].z.abs() - 1.0).abs() < 1e-9);
        let z = axis([5.0, 5.0, 0.0], [0.0, 0.0, 1.0]);
        p.constraints.push(mate(MateKind::Coaxial, [z, z]));
        let sol = solve(&p, None);
        assert!(sol.converged, "{:?}", sol.residuals);
        p.bodies[1].pose = sol.poses[1];
        let a = analyze(&p);
        assert_eq!(a.bodies[1].dof, 1);
        assert_eq!(a.bodies[1].rotations, 1);
        // The second cube sits on the first one.
        let o = sol.poses[1].apply_point(Point3::new(5.0, 5.0, 0.0));
        assert!((o - Point3::new(5.0, 5.0, 10.0)).length() < 1e-8, "{o:?}");
        // Partly redundant: coaxial removes 2 of 4 (the tilts are already removed by
        // the plane-on-plane mate) — normal, not reported as a problem.
        assert_eq!(a.constraints[1].removed, 2);
        assert!(a.constraints[1].partial() && !a.constraints[1].redundant());
        // A second identical coaxial mate removes nothing: redundant.
        p.constraints.push(mate(MateKind::Coaxial, [z, z]));
        let a = analyze(&p);
        assert!(a.constraints[2].redundant(), "{:?}", a.constraints[2]);
    }

    #[test]
    fn solving_a_solved_assembly_changes_nothing_and_is_deterministic() {
        let z = axis([5.0, 5.0, 0.0], [0.0, 0.0, 1.0]);
        let mut p = problem(vec![mate(MateKind::Revolute, [z, z])], skew());
        let a = solve(&p, None);
        let b = solve(&p, None);
        assert_eq!(a, b, "bit-identical");
        assert!(a.converged);
        p.bodies[1].pose = a.poses[1];
        let again = solve(&p, None);
        assert_eq!(again.poses[1], a.poses[1]);
        assert_eq!(again.iterations, 0);
        let an = analyze(&p);
        assert_eq!(an.bodies[1].dof, 1);
        assert_eq!(an.bodies[1].rotations, 1);
    }

    #[test]
    fn each_mate_kind_removes_its_nominal_dof() {
        let pt = Primitive::Point {
            point: Point3::new(1.0, 2.0, 3.0),
        };
        let x = axis([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        let pl = plane([0.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        for (kind, prims, left) in [
            (MateKind::Fixed, [pt, pt], 0),
            (MateKind::Revolute, [x, x], 1),
            (MateKind::Slider, [x, x], 1),
            (MateKind::Ball, [pt, pt], 3),
            (MateKind::Planar, [pl, pl], 3),
            (MateKind::Coaxial, [x, x], 2),
        ] {
            let mut p = problem(vec![mate(kind, prims)], skew());
            if kind.uses_relative() {
                assert!(prealign(&mut p, 0));
                p.constraints[0].relative = p.bodies[0].pose.inverse().compose(&p.bodies[1].pose);
            }
            let sol = solve(&p, None);
            assert!(sol.converged, "{kind:?}: {:?}", sol.residuals);
            p.bodies[1].pose = sol.poses[1];
            let a = analyze(&p);
            assert_eq!(a.bodies[1].dof, left, "{kind:?}");
            assert_eq!(a.constraints[0].removed, kind.nominal(), "{kind:?}");
            assert!(!a.constraints[0].redundant());
        }
    }

    #[test]
    fn face_to_face_half_turn_needs_prealignment() {
        // Both normals +Z: the planar mate wants them opposed.
        let top = plane([5.0, 5.0, 10.0], [0.0, 0.0, 1.0]);
        let mut p = problem(
            vec![mate(MateKind::Planar, [top, top])],
            Pose::translation(Vec3::new(20.0, 0.0, 0.0)),
        );
        assert!(prealign(&mut p, 0));
        let sol = solve(&p, None);
        assert!(sol.converged, "{:?}", sol.residuals);
        let n = sol.poses[1].apply_vec(Vec3::Z);
        assert!((n + Vec3::Z).length() < 1e-9);
    }

    #[test]
    fn conflicting_mates_are_reported() {
        let top = plane([5.0, 5.0, 10.0], [0.0, 0.0, 1.0]);
        let bottom = plane([5.0, 5.0, 0.0], [0.0, 0.0, -1.0]);
        let mut second = mate(MateKind::Planar, [top, bottom]);
        second.offset = 5.0;
        let p = problem(vec![mate(MateKind::Planar, [top, bottom]), second], skew());
        let sol = solve(&p, None);
        assert!(!sol.converged);
        let mut q = p.clone();
        q.bodies[1].pose = sol.poses[1];
        let a = analyze(&q);
        assert!(a.constraints.iter().any(ConstraintStatus::conflicting));
    }

    /// Revue doc 19, R-703: a free occurrence pulled by a point far from its centre is
    /// translated, not turned.
    #[test]
    fn drag_translates_a_free_occurrence_without_turning_it() {
        let mut p = problem(Vec::new(), Pose::IDENTITY);
        p.bodies[1].center = Point3::new(0.0, 0.0, 0.0);
        let goal = Goal {
            body: 1,
            local: Point3::new(60.0, 0.0, 0.0),
            target: Point3::new(60.0, 40.0, 0.0),
        };
        let sol = solve(&p, Some(&goal));
        let pose = sol.poses[1];
        let at = pose.apply_point(goal.local);
        assert!((at - goal.target).length() < 1e-6, "{at:?}");
        assert!(
            (pose.apply_vec(Vec3::X) - Vec3::X).length() < 1e-6,
            "turned: {pose:?}"
        );
        assert!(
            (pose.apply_vec(Vec3::Y) - Vec3::Y).length() < 1e-6,
            "turned: {pose:?}"
        );
    }

    /// Lot L2 (ADR-0033) : liaison hélicoïdale — visser de 2,5 pas fait un demi-tour,
    /// et l'appui sous tête supprime le dernier degré de liberté.
    #[test]
    fn screw_mate_couples_rotation_and_translation() {
        let z = axis([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let mut screw = mate(MateKind::Screw, [z, z]);
        screw.pitch = 1.0;
        let mut p = problem(vec![screw], Pose::IDENTITY);
        p.bodies[1].center = Point3::ORIGIN;
        let an = analyze(&p);
        assert_eq!(an.constraints[0].removed, 5);
        assert_eq!(an.bodies[1].dof, 1, "screwing in is left");
        // Appui : le plan du corps 2 en z = 0 vient sur le plan z = 2,5 du corps 1.
        p.constraints.push(mate(
            MateKind::Planar,
            [
                plane([0.0, 0.0, 2.5], [0.0, 0.0, 1.0]),
                plane([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
            ],
        ));
        let sol = solve(&p, None);
        assert!(sol.converged, "{:?}", sol.residuals);
        let pose = sol.poses[1];
        assert!((pose.origin.z - 2.5).abs() < 1e-8, "{pose:?}");
        // 2,5 tours modulo un tour : un demi-tour.
        assert!((pose.x + Vec3::X).length() < 1e-6, "{pose:?}");
        p.bodies[1].pose = pose;
        assert_eq!(analyze(&p).bodies[1].dof, 0);
        let again = solve(&p, None);
        assert_eq!(
            again.poses[1], pose,
            "already solved: unchanged, bit for bit"
        );
        // Un quart de pas : un quart de tour, dans le sens de l'hélice.
        let mut q = problem(vec![screw], Pose::IDENTITY);
        q.bodies[1].center = Point3::ORIGIN;
        q.constraints.push(mate(
            MateKind::Planar,
            [
                plane([0.0, 0.0, 0.25], [0.0, 0.0, 1.0]),
                plane([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
            ],
        ));
        let sol = solve(&q, None);
        assert!(sol.converged);
        assert!(
            (sol.poses[1].x - Vec3::Y).length() < 1e-6,
            "{:?}",
            sol.poses[1]
        );
        q.constraints[0].pitch = -1.0;
        let sol = solve(&q, None);
        assert!(sol.converged);
        assert!(
            (sol.poses[1].x + Vec3::Y).length() < 1e-6,
            "left hand: {:?}",
            sol.poses[1]
        );
    }

    #[test]
    fn drag_follows_the_free_rotation_of_a_pivot() {
        let z = axis([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let mut p = problem(vec![mate(MateKind::Revolute, [z, z])], Pose::IDENTITY);
        p.bodies[1].center = Point3::new(0.0, 0.0, 0.0);
        // Grab the point (10, 0, 0) and pull it to (0, 10, 0): a quarter turn.
        let goal = Goal {
            body: 1,
            local: Point3::new(10.0, 0.0, 0.0),
            target: Point3::new(0.0, 10.0, 5.0),
        };
        let sol = solve(&p, Some(&goal));
        assert!(sol.converged);
        let at = sol.poses[1].apply_point(goal.local);
        assert!((at - Point3::new(0.0, 10.0, 0.0)).length() < 1e-6, "{at:?}");
    }
}
