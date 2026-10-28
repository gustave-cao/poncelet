//! Thread feature `design.thread`: a standard thread on a cylindrical or conical face.
//!
//! Conception (français) : la fonction référence une face cylindrique ou conique de son
//! corps cible par une **sélection persistante** (`face`) et produit la version
//! suivante du corps (comme un perçage : crochet `poncelet.chain`, état « à réparer »
//! si la face disparaît). La face est analysée sur le maillage : axe (direction propre
//! de plus petite valeur de la covariance des normales), point de l'axe (intersection
//! au sens des moindres carrés des normales projetées), rayon et conicité (régression
//! linéaire du rayon des sommets le long de l'axe), filetage intérieur si les normales
//! regardent l'axe. Le filetage part de l'extrémité **libre** de la face (sonde juste
//! au-delà de chaque extrémité ; à égalité, l'extrémité la plus haute le long de l'axe
//! normalisé ; `reverse` inverse ce choix).
//!
//! Propriétés : `designation` (ou `standard` + `size` + `pitch` / `tpi`),
//! `tolerance_class`, `hand`, `starts`, `kind` (`auto`, `internal`, `external`),
//! `extent` (`full` par défaut, `length` avec `length`, `up_to` avec `up_to_face`,
//! `taper_useful` : longueur utile d'ISO 7 / `L2` NPT, `L1 + L3` pour un taraudage NPT),
//! `start_offset`, `runout`, `chamfer`, `representation` (`cosmetic` par défaut ou
//! `modeled`), `profile` (`basic`, `mean`, `print`) et `clearance`, `create_taper`
//! (crée le cône 1:16 d'un filetage conique sur une face cylindrique), `reverse`.
//!
//! Doc 19, lot 10 (ADR-0020) : `sizing` (faux par défaut : documents existants
//! inchangés) met la face aux cotes du filetage avant de le construire — anneau de
//! révolution (boucle `SIZING_LOOP`, faces `Thread1/rev[90:k]`) sur l'étendue filetée,
//! soustrait (arbre trop gros, trou trop petit, depuis l'extrémité libre) ou uni (arbre
//! trop petit, trou trop grand) ; diamètre visé : nominal d'un arbre, avant-trou d'un
//! trou ; refus si l'enlèvement débouche ou si l'ajout rencontre une autre géométrie
//! (sondes sur le corps d'origine) ; sortie `face_sizing` (action, Ø avant / après,
//! volume analytique). Cosmétique comme modélisé, filetages cylindriques seulement.
//! `standard = "custom"` décrit un filetage personnalisé ([`crate::threads::custom`]) :
//! `major_diameter`, `pitch` ou `tpi`, `flank_angle` (nombre = degrés), `taper`
//! (`none`, `1:16`, rapport, ou demi-angle du cône), `depth`, `base` (informatif).
//! [`suggest_for_face`] propose les tailles d'une face (`design.thread.suggest`).
//!
//! Représentation cosmétique : le solide est inchangé (sauf `create_taper`), le
//! filetage est un attribut (sortie `threads`). Représentation modélisée : balayage
//! hélicoïdal exact du creux ([`kernel_mesh::helical_sweep`]) soustrait au corps par un
//! booléen BSP ; faces `Thread1/flank[+]`, `flank[-]`, `crest` (la partie filetée de
//! la face d'origine et les arrondis de sommet), `root`, `runout`. Sortie
//! `gauge_plane` (filetages coniques) : position, diamètre attendu et mesuré, écart en
//! tours.

use crate::bodyops::{history_of, unwrap_names};
use crate::cache::{BuiltShape, StableHasher};
use crate::feature::{
    Engine, Evaluated, Operation, bool_prop, kernel_error, material_of, quantity_prop,
    target_input, text_prop,
};
use crate::placement::{face_frame, resolve_faces, selections_at};
use crate::thread_stud::Stud;
use crate::threads::check::{FaceMeasure, accepted_diameters, candidates, check_thread};
use crate::threads::geometry::{ProfileMode, extra_half_width, groove};
use crate::threads::relief::{
    ReliefDims, ReliefIssue, max_print_clearance, relief_flank_length, relief_section,
    standard_relief,
};
use crate::threads::suggest::{FaceSizing, SizingAction, sizing_for_repr};
use crate::threads::{
    CustomInput, Family, Hand, Representation, Thread, ThreadIssue, ThreadKind, ThreadSpec,
    custom_spec, fmt_num, lookup, parse_designation,
};
use gustave_document::Fault;
use gustave_document::{EvalContext, Object, Value};
use gustave_geom::{Curve2, Line2};
use gustave_math::{Point2, Tolerance};
use gustave_units::Dimension;
use kernel_api::gustave_math::{Point3, Transform3, Vec3};
use kernel_api::{
    Axis, BooleanKind, FaceRole, Kernel, KernelError, Profile, ProfileLoop, ProfileSegment,
    RevolveParams, ThreadPart, TopoId,
};
use kernel_mesh::{
    ChamferRing, HelicalSweep, MeshSolid, ProfilePoint, chamfer_ring, helical_sweep,
};
use serde_json::json;
use std::sync::Arc;

/// Kind of thread features.
pub const THREAD_KIND: &str = "design.thread";

/// Loop tag of the revolved tool that brings a face to size (`sizing`): its faces are
/// named `Thread1/rev[90:k]`.
pub const SIZING_LOOP: u32 = 90;

/// Loop tag of the relief groove (lot K2): its faces are named `Thread1/rev[92:k]`.
pub const RELIEF_LOOP: u32 = 92;

/// Segment tag of the face of the sizing tool that carries the thread.
fn sizing_segment(action: SizingAction) -> u32 {
    match action {
        SizingAction::Remove | SizingAction::Fill => 4,
        SizingAction::Bore | SizingAction::Add => 2,
    }
}

/// Geometry of a cylindrical or conical face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceGeom {
    /// A point of the axis.
    pub origin: Point3,
    /// Unit axis (sign normalised: largest component positive).
    pub axis: Vec3,
    /// Radius at axial coordinate 0.
    pub r0: f64,
    /// Radius change per unit axial length.
    pub k: f64,
    /// Axial extent of the face.
    pub s_min: f64,
    /// Axial extent of the face.
    pub s_max: f64,
    /// The face looks at the axis (hole).
    pub internal: bool,
    /// Largest deviation of a vertex from the fitted cylinder / cone.
    pub fit_error: f64,
}

impl FaceGeom {
    /// Radius at axial coordinate `s`.
    pub fn radius(&self, s: f64) -> f64 {
        self.r0 + self.k * s
    }
}

/// Tolerance on a measured face diameter (mm) used to judge whether a thread fits it
/// in the suggestions: the faceting of the solid and the fit of the face analysis.
pub fn face_tolerance(diameter_mm: f64) -> f64 {
    0.02_f64.max(0.002 * diameter_mm)
}

/// Candidate threads for an analysed face, best first ([`crate::threads::suggest`]):
/// diameter at the middle of the face, its taper, hole or shaft; `family` is the
/// preferred family.
pub fn suggest_for_face(
    g: &FaceGeom,
    family: Option<Family>,
) -> Vec<crate::threads::suggest::ThreadSuggestion> {
    let d = 2.0 * g.radius(0.5 * (g.s_min + g.s_max));
    crate::threads::suggest::suggest(d, g.internal, 2.0 * g.k.abs(), family, face_tolerance(d))
}

/// The refusal of a thread **being created** on a face that does not suit its size
/// (lot J3, FIL4-5): the [`crate::codes::NEEDS_REPAIR`] fault of a thread
/// (`select` = `thread`) becomes [`crate::codes::THREAD_SIZE_MISMATCH`] with `kind` =
/// `face` (a new feature is not « to repair »: its dialog says what to change). Any
/// other fault is returned as it is.
pub fn creation_fault(f: Fault) -> Fault {
    if !f.is(crate::codes::NEEDS_REPAIR) || f.param_str("select") != Some("thread") {
        return f;
    }
    let p = |k: &str| f.params.get(k).cloned().unwrap_or(serde_json::Value::Null);
    let taper = p("taper").as_bool().unwrap_or(false);
    let mut out = Fault::new(crate::codes::THREAD_SIZE_MISMATCH, f.message.clone())
        .with("kind", "face")
        .with("designation", p("designation"))
        .with("internal", p("internal"))
        .with("issue", p("issue"))
        .with("diameter_mm", p("face_diameter_mm"))
        .with("expected_mm", p("expected_mm"))
        .with("fix", if taper { "designation" } else { "sizing" })
        .with("custom", p("custom").as_bool().unwrap_or(false));
    if let Some(c) = f.params.get("candidates") {
        out = out.with("candidates", c.clone());
    }
    out
}

/// Candidate designations of a thread whose size no longer fits its face (the
/// [`crate::codes::NEEDS_REPAIR`] fault with `select` = `thread`, or the refusal of a
/// thread being created, [`crate::codes::THREAD_SIZE_MISMATCH`] with `kind` = `face`),
/// best first; empty for any other fault. The quick fix sets one of them as
/// `designation`.
///
/// Conception (français) : lu dans les paramètres du défaut, jamais dans son message
/// (ADR-0021).
pub fn designation_candidates(fault: &Fault) -> Vec<String> {
    let repair =
        fault.is(crate::codes::NEEDS_REPAIR) && fault.param_str("select") == Some("thread");
    let creation =
        fault.is(crate::codes::THREAD_SIZE_MISMATCH) && fault.param_str("kind") == Some("face");
    if !repair && !creation {
        return Vec::new();
    }
    fault
        .params
        .get("candidates")
        .and_then(serde_json::Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(serde_json::Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// Eigenvector of the smallest eigenvalue of a symmetric 3×3 matrix (Jacobi), and the
/// eigenvalues sorted ascending.
fn smallest_eigen(m: [[f64; 3]; 3]) -> (Vec3, [f64; 3]) {
    let mut a = m;
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..64 {
        let mut off = 0.0;
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            off += a[p][q] * a[p][q];
        }
        if off < 1e-30 {
            break;
        }
        for (p, q) in [(0usize, 1usize), (0, 2), (1, 2)] {
            if a[p][q].abs() < 1e-300 {
                continue;
            }
            let theta = 0.5 * (a[q][q] - a[p][p]) / a[p][q];
            let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
            let t = if theta == 0.0 { 1.0 } else { t };
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for row in &mut a {
                let (akp, akq) = (row[p], row[q]);
                row[p] = c * akp - s * akq;
                row[q] = s * akp + c * akq;
            }
            let (rp, rq) = (a[p], a[q]);
            for k in 0..3 {
                a[p][k] = c * rp[k] - s * rq[k];
                a[q][k] = s * rp[k] + c * rq[k];
            }
            for row in &mut v {
                let vp = row[p];
                let vq = row[q];
                row[p] = c * vp - s * vq;
                row[q] = s * vp + c * vq;
            }
        }
    }
    let ev = [a[0][0], a[1][1], a[2][2]];
    let mut idx = [0usize, 1, 2];
    idx.sort_by(|&i, &j| ev[i].total_cmp(&ev[j]));
    let i = idx[0];
    (
        Vec3::new(v[0][i], v[1][i], v[2][i]),
        [ev[idx[0]], ev[idx[1]], ev[idx[2]]],
    )
}

/// Analyses a face (several mesh face ids) as a full cylinder or cone.
pub fn analyse_face(shape: &BuiltShape, ids: &[TopoId]) -> Result<FaceGeom, String> {
    let mesh = shape.solid.mesh();
    let name = ids.first().map(ToString::to_string).unwrap_or_default();
    let fidx: Vec<u32> = ids
        .iter()
        .filter_map(|id| mesh.faces.iter().position(|f| f == id).map(|i| i as u32))
        .collect();
    let tris: Vec<usize> = (0..mesh.triangles.len())
        .filter(|&t| fidx.contains(&mesh.face_ids[t]))
        .collect();
    if tris.is_empty() {
        return Err(format!("face `{name}` has no triangles"));
    }
    let mut cov = [[0.0; 3]; 3];
    let mut total = 0.0;
    let mut data: Vec<(Point3, Vec3, f64)> = Vec::with_capacity(tris.len());
    for &t in &tris {
        let [a, b, c] = mesh.triangle(t);
        let cr = (b - a).cross(c - a);
        let area = 0.5 * cr.length();
        let Some(n) = cr.normalized() else { continue };
        let nv = [n.x, n.y, n.z];
        for (i, row) in cov.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell += area * nv[i] * nv[j];
            }
        }
        total += area;
        let centroid = Point3::new(
            (a.x + b.x + c.x) / 3.0,
            (a.y + b.y + c.y) / 3.0,
            (a.z + b.z + c.z) / 3.0,
        );
        data.push((centroid, n, area));
    }
    if total <= 0.0 {
        return Err(format!("face `{name}` has no area"));
    }
    let (axis, ev) = smallest_eigen(cov);
    if ev[1] < 0.05 * total {
        return Err(format!(
            "face `{name}` is planar: a thread needs a cylindrical or conical face"
        ));
    }
    let mut axis = axis.normalized().ok_or("degenerate face normals")?;
    let comps = [axis.x, axis.y, axis.z];
    let big = comps
        .iter()
        .copied()
        .fold(0.0f64, |m, c| if c.abs() > m.abs() + 1e-12 { c } else { m });
    if big < 0.0 {
        axis = axis * -1.0;
    }
    let u = axis
        .any_orthogonal()
        .normalized()
        .ok_or("degenerate axis")?;
    let v = axis.cross(u);
    // Point de l'axe : moindres carrés des droites normales projetées.
    let (mut a11, mut a12, mut a22, mut b1, mut b2) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (c, n, w) in &data {
        let p = (c.to_vec().dot(u), c.to_vec().dot(v));
        let d = (n.dot(u), n.dot(v));
        let l = (d.0 * d.0 + d.1 * d.1).sqrt();
        if l < 1e-9 {
            continue;
        }
        let d = (d.0 / l, d.1 / l);
        // (I − d dᵀ)
        let m11 = 1.0 - d.0 * d.0;
        let m12 = -d.0 * d.1;
        let m22 = 1.0 - d.1 * d.1;
        a11 += w * m11;
        a12 += w * m12;
        a22 += w * m22;
        b1 += w * (m11 * p.0 + m12 * p.1);
        b2 += w * (m12 * p.0 + m22 * p.1);
    }
    let det = a11 * a22 - a12 * a12;
    if det.abs() < 1e-12 * (a11 + a22).powi(2).max(1e-300) {
        return Err(format!(
            "face `{name}` has no axis (is it a full cylinder?)"
        ));
    }
    let x = (b1 * a22 - b2 * a12) / det;
    let y = (a11 * b2 - a12 * b1) / det;
    let origin = Point3::ORIGIN + u * x + v * y;
    // Rayon et conicité : régression sur les sommets.
    let mut verts: Vec<u32> = tris.iter().flat_map(|&t| mesh.triangles[t]).collect();
    verts.sort_unstable();
    verts.dedup();
    let mut pts: Vec<(f64, f64, f64)> = Vec::with_capacity(verts.len());
    for i in &verts {
        let q = mesh.positions[*i as usize] - origin;
        let s = q.dot(axis);
        let radial = q - axis * s;
        let ang = radial.dot(v).atan2(radial.dot(u));
        pts.push((s, radial.length(), ang));
    }
    let n = pts.len() as f64;
    let (ms, mr) = (
        pts.iter().map(|p| p.0).sum::<f64>() / n,
        pts.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let sxx: f64 = pts.iter().map(|p| (p.0 - ms) * (p.0 - ms)).sum();
    let sxy: f64 = pts.iter().map(|p| (p.0 - ms) * (p.1 - mr)).sum();
    let k = if sxx > 1e-12 { sxy / sxx } else { 0.0 };
    let r0 = mr - k * ms;
    let fit_error = pts
        .iter()
        .map(|p| (p.1 - (r0 + k * p.0)).abs())
        .fold(0.0, f64::max);
    let (s_min, s_max) = pts
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
            (a.min(p.0), b.max(p.0))
        });
    // Couverture angulaire complète.
    let mut angles: Vec<f64> = pts.iter().map(|p| p.2).collect();
    angles.sort_by(f64::total_cmp);
    let mut gap = angles
        .first()
        .zip(angles.last())
        .map_or(std::f64::consts::TAU, |(f, l)| {
            f + std::f64::consts::TAU - l
        });
    for w in angles.windows(2) {
        gap = gap.max(w[1] - w[0]);
    }
    if gap > std::f64::consts::FRAC_PI_2 {
        // Cône très ouvert (chanfrein, lot J3, FIL4-7) : l'axe des normales non centrées
        // est faux ; on le dit pour ce qu'il est au lieu d'une « portion de cylindre ».
        if let Some(deg) = wide_cone_angle(&data, total) {
            return Err(format!(
                "face `{name}` is a wide cone (included angle {deg:.0}°, a chamfer?): too \
                 open for a thread"
            ));
        }
        return Err(format!(
            "face `{name}` is not a full cylinder or cone (a thread needs a whole revolution)"
        ));
    }
    if fit_error > 0.05 * r0.abs().max(1.0) {
        return Err(format!(
            "face `{name}` is not cylindrical or conical (deviation {:.3} mm)",
            fit_error
        ));
    }
    // Intérieur : normales vers l'axe.
    let mut inward = 0.0;
    for (c, n, w) in &data {
        let q = *c - origin;
        let radial = q - axis * q.dot(axis);
        if let Some(rd) = radial.normalized() {
            inward += w * n.dot(rd);
        }
    }
    Ok(FaceGeom {
        origin,
        axis,
        r0,
        k,
        s_min,
        s_max,
        internal: inward < 0.0,
        fit_error,
    })
}

/// Included angle (degrees) of a face that is a wide cone (a chamfer): the mean normal
/// has a large axial part and the centred normals are perpendicular to it (lot J3,
/// FIL4-7). `None` for any other face.
fn wide_cone_angle(data: &[(Point3, Vec3, f64)], total: f64) -> Option<f64> {
    if total <= 0.0 {
        return None;
    }
    let mut m = Vec3::new(0.0, 0.0, 0.0);
    for (_, n, w) in data {
        m += *n * *w;
    }
    let m = m * (1.0 / total);
    let ml = m.length();
    if ml < 0.2 {
        return None;
    }
    let mut cov = [[0.0; 3]; 3];
    for (_, n, w) in data {
        let d = *n - m;
        let dv = [d.x, d.y, d.z];
        for (i, row) in cov.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell += w * dv[i] * dv[j];
            }
        }
    }
    let (axis, ev) = smallest_eigen(cov);
    let axis = axis.normalized()?;
    let trace = ev.iter().sum::<f64>().max(1e-300);
    let small = ev.iter().copied().fold(f64::INFINITY, f64::min);
    (axis.dot(m).abs() / ml > 0.95 && small < 0.05 * trace)
        .then(|| 2.0 * ml.min(1.0).asin().to_degrees())
}

/// Drops the names of faces that no triangle uses any more.
fn compact_faces(mesh: &mut kernel_api::Mesh) {
    let mut used = vec![false; mesh.faces.len()];
    for f in &mesh.face_ids {
        used[*f as usize] = true;
    }
    let mut remap = vec![0u32; mesh.faces.len()];
    let mut table = Vec::with_capacity(mesh.faces.len());
    for (i, f) in mesh.faces.iter().enumerate() {
        if used[i] {
            remap[i] = table.len() as u32;
            table.push(f.clone());
        }
    }
    for f in &mut mesh.face_ids {
        *f = remap[*f as usize];
    }
    mesh.faces = table;
}

/// Thread of a modelled tapped hole (`design.hole`, `hole_type = tapped`,
/// `representation = modeled`, lot J3 of doc 19).
#[derive(Debug, Clone)]
pub(crate) struct HoleTap {
    /// Table row (or custom thread).
    pub(crate) spec: ThreadSpec,
    /// Tolerance class (empty: the default class).
    pub(crate) class: String,
    /// Hand.
    pub(crate) hand: Hand,
    /// Number of starts.
    pub(crate) starts: u32,
    /// Profile variant (`basic`, `mean`, `print`).
    pub(crate) mode: ProfileMode,
    /// Radial clearance of the printing profile (mm).
    pub(crate) clearance: f64,
}

/// One wall of a modelled tapped hole.
#[derive(Debug, Clone)]
pub(crate) struct TapWall {
    /// Centre of the hole on the face.
    pub(crate) start: Point3,
    /// Into the hole.
    pub(crate) dir: Vec3,
    /// Drill radius.
    pub(crate) radius: f64,
    /// Length of the wall (mm).
    pub(crate) wall: f64,
    /// Threaded length (mm).
    pub(crate) length: f64,
    /// The hole opens at its far end (through hole).
    pub(crate) through: bool,
    /// Name of the wall face (`Hole1/rev[k:4]`).
    pub(crate) face: TopoId,
}

/// Everything resolved from the properties of a thread feature.
struct Plan {
    spec: ThreadSpec,
    class: String,
    hand: Hand,
    starts: u32,
    internal: bool,
    /// Start point on the axis and direction into the face.
    start: Point3,
    dir: Vec3,
    /// Face radius at the start and its change per unit length along `dir`.
    r_start: f64,
    k_dir: f64,
    face_length: f64,
    offset: f64,
    length: f64,
    runout: f64,
    chamfer: f64,
    representation: Representation,
    mode: ProfileMode,
    clearance: f64,
    create_taper: bool,
    face_ids: Vec<TopoId>,
    /// The far end of the face is free (nothing beyond it).
    far_free: bool,
    /// Threaded stud created by the feature (male thread at a point, lot I4).
    stud: Option<Stud>,
    /// Relief groove after the thread (lot K2).
    relief: Option<ReliefPlan>,
}

/// A relief groove placed after the thread (lot K2, ADR-0027).
#[derive(Debug, Clone, Copy, PartialEq)]
struct ReliefPlan {
    /// Start of the groove along the thread (mm from the thread start end of the face):
    /// the end of the threaded length.
    t_start: f64,
    /// Dimensions.
    dims: ReliefDims,
    /// Every dimension comes from the table (none typed).
    standard: bool,
    /// Nothing beyond the groove (free end of the face): no fillet, no wall.
    open_end: bool,
}

/// Radial shift of the crests of a 3D printing profile (mm): the flanks moved by the
/// clearance `c` lower the screw crest and raise the nut crest by `c / sin β` (lot K2;
/// parallel and taper threads, 0 for the other profiles).
fn print_raise(spec: &ThreadSpec, mode: ProfileMode, clearance: f64) -> f64 {
    if mode != ProfileMode::Print {
        return 0.0;
    }
    let beta = (0.5 * spec.angle_deg()).to_radians();
    clearance.max(0.0) / beta.sin().max(1e-3)
}

/// `true` when a hole face is too wide for a modelled thread: `gap` is the face radius
/// minus the basic major radius. With the 3D printing profile (`raise` > 0) the hole may
/// reach the raised nut crest, up to 0.05 × the pitch under the major diameter (lot K2).
fn hole_too_wide(gap: f64, spec: &ThreadSpec, raise: f64) -> bool {
    let p = spec.pitch_mm;
    let base = 0.05 * p - 0.1 * spec.major_to_minor();
    let limit = if raise > 0.0 {
        (base + raise).min(-0.05 * p + 1e-6)
    } else {
        base
    };
    gap >= limit
}

/// The refusal `thread.clearance_too_large` when the clearance of the 3D printing
/// profile leaves no thread (lot K2).
fn check_print_clearance(
    spec: &ThreadSpec,
    mode: ProfileMode,
    clearance: f64,
) -> Result<(), Fault> {
    if mode != ProfileMode::Print {
        return Ok(());
    }
    let max = max_print_clearance(spec);
    if clearance <= max + 1e-9 {
        return Ok(());
    }
    Err(Fault::new(
        crate::codes::THREAD_CLEARANCE_TOO_LARGE,
        format!(
            "the clearance ({} mm) leaves no thread on {} (pitch {} mm): at most {} mm",
            fmt_num(crate::threads::family::round_to(clearance, 3)),
            spec.row_name(),
            fmt_num(spec.pitch_mm),
            fmt_num(max)
        ),
    )
    .with("designation", spec.row_name())
    .with(
        "clearance_mm",
        crate::threads::family::round_to(clearance, 3),
    )
    .with("max_mm", max)
    .with("pitch_mm", spec.pitch_mm))
}

/// Relief groove asked by the properties of `o` (`relief`, or the former `stud_relief`
/// = width), its table dimensions replaced by `relief_width`, `relief_diameter`,
/// `relief_radius` when given; the flag tells whether every value is the table's.
fn relief_of(
    ctx: &EvalContext<'_>,
    o: &Object,
    spec: &ThreadSpec,
    internal: bool,
) -> Result<Option<(ReliefDims, bool)>, Fault> {
    let len = |k: &str, ex: &str| quantity_prop(ctx, o, k, Dimension::LENGTH, ex, true);
    let legacy = len("stud_relief", "2 mm")?.filter(|w| *w > 0.0);
    if !bool_prop(o, "relief")? && legacy.is_none() {
        return Ok(None);
    }
    let fault = |issue: &str, message: String| {
        Fault::new(crate::codes::THREAD_RELIEF_INVALID, message)
            .with("feature", o.name.as_str())
            .with("issue", issue)
    };
    if spec.taper.is_some() {
        return Err(fault(
            "taper",
            format!(
                "{} is a taper thread: it takes no relief groove",
                spec.row_name()
            ),
        ));
    }
    let mut d = standard_relief(spec, internal);
    let mut standard = true;
    let width = len("relief_width", "3.5 mm")?.or(legacy);
    let diameter = len("relief_diameter", "4.4 mm")?;
    let radius = len("relief_radius", "0.6 mm")?;
    for (key, v) in [
        ("relief_width", width),
        ("relief_diameter", diameter),
        ("relief_radius", radius),
    ] {
        let Some(v) = v else { continue };
        if v < 0.0 || (v <= 0.0 && key != "relief_radius") {
            return Err(fault("negative", format!("`{key}` must be positive")).with("key", key));
        }
        standard = false;
        match key {
            "relief_width" => d.width = v,
            "relief_diameter" => d.diameter = v,
            _ => d.radius = v,
        }
    }
    Ok(Some((d, standard)))
}

/// Groove of a document made before lot K2 (`stud_relief`, a width only, often narrower
/// than the DIN 76 groove of the pitch): the fillet, then the depth, shrink so that the
/// groove fits its width instead of refusing the rebuild.
fn fit_legacy_relief(mut d: ReliefDims, face_r: f64) -> ReliefDims {
    let a = relief_flank_length(face_r, d.diameter);
    let depth = (face_r - 0.5 * d.diameter).abs();
    d.radius = d.radius.clamp(0.0, depth).min((d.width - a).max(0.0));
    if d.width < a {
        let tan = crate::threads::relief::RELIEF_FLANK_DEG.to_radians().tan();
        let shallow = 0.9 * d.width * tan;
        d.diameter = 2.0 * (face_r - shallow.min(depth));
        d.radius = 0.0;
    }
    d
}

/// The refusal `thread.relief_invalid` of a groove that cannot be cut.
fn relief_fault(feature: &str, issue: ReliefIssue, internal: bool, dims: &ReliefDims) -> Fault {
    let r3 = |v: f64| crate::threads::family::round_to(v, 3);
    match issue {
        ReliefIssue::Diameter { face_mm } => Fault::new(
            crate::codes::THREAD_RELIEF_INVALID,
            format!(
                "the relief groove (Ø{}) must be {} the face (Ø{})",
                fmt_num(r3(dims.diameter)),
                if internal {
                    "wider than"
                } else {
                    "narrower than"
                },
                fmt_num(r3(face_mm))
            ),
        )
        .with("feature", feature)
        .with("issue", "diameter")
        .with("internal", internal)
        .with("face_mm", r3(face_mm))
        .with("diameter_mm", r3(dims.diameter)),
        ReliefIssue::TooNarrow { min_mm } => Fault::new(
            crate::codes::THREAD_RELIEF_INVALID,
            format!(
                "the relief groove ({} mm) is narrower than its flank and fillet ({} mm)",
                fmt_num(r3(dims.width)),
                fmt_num(min_mm)
            ),
        )
        .with("feature", feature)
        .with("issue", "too_narrow")
        .with("width_mm", r3(dims.width))
        .with("min_mm", min_mm),
    }
}

fn len_or_zero(ctx: &EvalContext<'_>, o: &Object, key: &str, ex: &str) -> Result<f64, String> {
    let v = quantity_prop(ctx, o, key, Dimension::LENGTH, ex, true)
        .map_err(|f| f.message)?
        .unwrap_or(0.0);
    if v < 0.0 {
        return Err(format!("`{key}` must not be negative"));
    }
    Ok(v)
}

/// Number property given as a number, a quantity or a numeric text (`"1.25"`).
fn plain_number(o: &Object, k: &str) -> Result<Option<f64>, String> {
    match o.props.get(k) {
        None => Ok(None),
        Some(Value::Int(i)) => Ok(Some(*i as f64)),
        Some(Value::Real(r)) => Ok(Some(*r)),
        Some(Value::Text(t)) => t
            .trim()
            .trim_end_matches("mm")
            .trim()
            .parse()
            .map(Some)
            .map_err(|_| format!("`{k}` must be a number")),
        Some(Value::Quantity(q)) => Ok(Some(q.base_value())),
        Some(other) => Err(format!("`{k}` must be a number, got {}", other.type_name())),
    }
}

/// Length property of a custom thread: expression, quantity or numeric text (mm).
fn custom_length(
    ctx: &EvalContext<'_>,
    o: &Object,
    key: &str,
    ex: &str,
) -> Result<Option<f64>, String> {
    match o.props.get(key) {
        Some(Value::Text(_)) => plain_number(o, key),
        _ => quantity_prop(ctx, o, key, Dimension::LENGTH, ex, true).map_err(|f| f.message),
    }
}

/// Taper of a custom thread: `none`, `1:16`, a ratio, or an angle (half-angle of the
/// cone, between a generatrix and the axis).
fn custom_taper(ctx: &EvalContext<'_>, o: &Object) -> Result<Option<f64>, String> {
    let Some(raw) = o.props.get("taper") else {
        return Ok(None);
    };
    match raw {
        Value::Text(t) => crate::threads::custom::parse_taper(t),
        Value::Int(i) => Ok((*i != 0).then_some(*i as f64)),
        Value::Real(r) => Ok((*r != 0.0).then_some(*r)),
        _ => {
            let v = ctx.eval_value(raw).map_err(|e| format!("`taper`: {e}"))?;
            let q = v
                .as_quantity()
                .ok_or("`taper` must be `none`, a ratio such as `1:16`, or an angle")?;
            let x = q.base_value();
            let ratio = if q.dimension() == Dimension::ANGLE {
                2.0 * x.tan()
            } else if q.dimension().is_none() {
                x
            } else {
                return Err("`taper` must be `none`, a ratio such as `1:16`, or an angle".into());
            };
            Ok((ratio != 0.0).then_some(ratio))
        }
    }
}

/// Limits of sizes of a custom thread (`major_min` … `minor_max`, doc 19 R-1204);
/// `None` when no bound is given.
fn custom_limits(
    ctx: &EvalContext<'_>,
    o: &Object,
) -> Result<Option<crate::threads::custom::CustomLimits>, String> {
    use crate::threads::custom::{CustomLimits, LIMIT_KEYS};
    let mut v = [None; 6];
    for (slot, k) in v.iter_mut().zip(LIMIT_KEYS) {
        *slot = custom_length(ctx, o, k, "9.8 mm")?;
    }
    let l = CustomLimits::from_values(v);
    Ok((!l.is_empty()).then_some(l))
}

/// Row of a custom thread (`standard = "custom"`) from its properties.
pub(crate) fn custom_thread_spec(ctx: &EvalContext<'_>, o: &Object) -> Result<ThreadSpec, String> {
    custom_thread_spec_with(ctx, o, "depth")
}

/// [`custom_thread_spec`] reading the radial thread depth under `depth_key` (`depth` for
/// a thread, `profile_depth` for a tapped hole, whose `depth` is the drill depth).
pub(crate) fn custom_thread_spec_with(
    ctx: &EvalContext<'_>,
    o: &Object,
    depth_key: &str,
) -> Result<ThreadSpec, String> {
    let major = custom_length(ctx, o, "major_diameter", "10 mm")?
        .ok_or("a custom thread needs a `major_diameter` (e.g. `10 mm`)")?;
    let angle = match o.props.get("flank_angle") {
        None => None,
        Some(Value::Int(i)) => Some(*i as f64),
        Some(Value::Real(r)) => Some(*r),
        Some(Value::Text(_)) => plain_number(o, "flank_angle")?,
        Some(raw) => {
            // Nombre sans unité : degrés ; quantité d'angle : radians (base).
            let v = ctx
                .eval_value(raw)
                .map_err(|e| format!("`flank_angle`: {e}"))?;
            match v.as_quantity() {
                Some(q) if q.dimension() == Dimension::ANGLE => Some(q.base_value().to_degrees()),
                Some(q) if q.dimension().is_none() => Some(q.base_value()),
                _ => return Err("`flank_angle` must be an angle (e.g. `60 deg`)".into()),
            }
        }
    };
    custom_spec(&CustomInput {
        major_mm: major,
        pitch_mm: custom_length(ctx, o, "pitch", "1.25 mm")?,
        tpi: plain_number(o, "tpi")?,
        flank_angle_deg: angle,
        taper_ratio: custom_taper(ctx, o)?,
        depth_mm: custom_length(ctx, o, depth_key, "0.8 mm")?,
        base: text_prop(o, "base")?,
        limits: custom_limits(ctx, o)?,
        name: text_prop(o, "custom_name")?,
    })
}

/// `true` when the properties describe a custom thread (`standard = "custom"`).
pub(crate) fn is_custom(o: &Object) -> bool {
    matches!(o.props.get("standard"), Some(Value::Text(t)) if Family::parse(t) == Some(Family::Custom))
}

/// Table row (or custom row), class, hand and starts from the properties.
pub(crate) fn thread_spec(
    ctx: &EvalContext<'_>,
    o: &Object,
) -> Result<(ThreadSpec, String, Hand, u32), String> {
    let (spec, class, hand, starts) = match text_prop(o, "designation")? {
        _ if is_custom(o) => (custom_thread_spec(ctx, o)?, String::new(), Hand::Right, 1),
        Some(d) => {
            let p = parse_designation(&d)?;
            (p.spec.clone(), p.class, p.hand, p.starts)
        }
        None => {
            let std = text_prop(o, "standard")?
                .ok_or("give a `designation` (e.g. `M10x1.25-6g`) or a `standard` and a `size`")?;
            let fam = Family::parse(&std).ok_or_else(|| {
                format!(
                    "unknown thread standard `{std}` (metric-coarse, metric-fine, unc, unf, \
                     unef, g, r, rc, rp, npt, custom)"
                )
            })?;
            let size = text_prop(o, "size")?.ok_or("missing thread `size`")?;
            let spec = lookup(
                fam,
                &size,
                plain_number(o, "pitch")?,
                plain_number(o, "tpi")?,
            )?;
            (spec.clone(), String::new(), Hand::Right, 1)
        }
    };
    let class = text_prop(o, "tolerance_class")?.unwrap_or(class);
    let hand = match text_prop(o, "hand")? {
        Some(h) => Hand::parse(&h)?,
        None => hand,
    };
    let starts = match o.props.get("starts") {
        None => starts,
        Some(Value::Int(i)) if *i >= 1 && *i <= 16 => *i as u32,
        Some(Value::Real(r)) if r.fract() == 0.0 && *r >= 1.0 && *r <= 16.0 => *r as u32,
        Some(_) => return Err("`starts` must be a whole number from 1 to 16".into()),
    };
    Ok((spec, class, hand, starts))
}

/// A hole of a modelled thread with the 3D printing profile may be drilled up to the
/// basic minor diameter raised by the clearance on the flanks (`2·c / sin β`, the nut
/// crest keeps its width; lot I4, R-1857).
fn print_hole_fits(
    spec: &ThreadSpec,
    internal: bool,
    mode: ProfileMode,
    clearance: f64,
    d: f64,
    tol: f64,
) -> bool {
    if !internal || mode != ProfileMode::Print || spec.taper.is_some() {
        return false;
    }
    let beta = (0.5 * spec.angle_deg()).to_radians();
    let lo = spec.minor_diameter_mm();
    let hi = lo + 2.0 * clearance.max(0.0) / beta.sin().max(1e-3);
    d >= lo - tol && d <= hi.max(spec.tap_drill_mm) + tol
}

/// Fits a taper row to the modelled cone (`keep_cone`, lot I4, R-1855): same pitch,
/// profile and gauge distance, taper and gauge diameter of the face (external: its
/// diameter; internal: its diameter plus the thread depth). Returns the warning
/// `cone_kept` (taper and gauge diameter expected and kept).
fn adapt_to_cone(spec: &mut ThreadSpec, plan: &Plan, internal: bool, gauge_t: f64) -> ThreadIssue {
    let face_taper = 2.0 * plan.k_dir.abs();
    let expected = spec.taper.map_or(0.0, |t| t.ratio);
    let expected_d = spec.taper.map_or(spec.major_mm, |t| t.gauge_major_mm);
    let r_face = plan.r_start + plan.k_dir * gauge_t;
    let minor = spec.major_to_minor();
    let kept_d = if internal {
        2.0 * r_face + minor
    } else {
        2.0 * r_face
    };
    if let Some(t) = spec.taper.as_mut() {
        t.ratio = face_taper;
        t.gauge_major_mm = kept_d;
    }
    let r = |v: f64| crate::threads::family::round_to(v, 3);
    ThreadIssue {
        severity: crate::threads::check::Severity::Warning,
        code: "cone_kept",
        params: Default::default(),
        message: format!(
            "the cone (taper 1:{:.1}, gauge Ø{} mm) does not match the row (taper 1:{:.1}, \
             gauge Ø{} mm): the thread follows the modelled cone",
            1.0 / face_taper.max(1e-9),
            fmt_num(r(kept_d)),
            1.0 / expected.max(1e-9),
            fmt_num(r(expected_d))
        ),
    }
    .with(
        "face_taper",
        crate::threads::family::round_to(face_taper, 5),
    )
    .with(
        "expected_taper",
        crate::threads::family::round_to(expected, 5),
    )
    .with("gauge_mm", r(kept_d))
    .with("expected_gauge_mm", r(expected_d))
}

/// Diameter a face is brought to for its thread (mm): tap drill of a hole, major
/// diameter of a shaft (gauge diameters of a taper thread, minor side for a hole).
fn expected_target(spec: &ThreadSpec, internal: bool) -> f64 {
    match (spec.taper, internal) {
        (Some(t), true) => t.gauge_major_mm - spec.major_to_minor(),
        (Some(t), false) => t.gauge_major_mm,
        (None, true) => spec.tap_drill_mm,
        (None, false) => spec.major_mm,
    }
}

/// Expected face radius of the thread at distance `t` from its start (mm): major
/// diameter (external) or minor diameter (internal), following the taper.
fn spec_radius(spec: &ThreadSpec, internal: bool, t: f64, gauge_t: f64) -> f64 {
    let major = match spec.taper {
        Some(tp) => {
            if internal {
                tp.gauge_major_mm - (t - gauge_t) * tp.ratio
            } else {
                tp.gauge_major_mm - (gauge_t - t) * tp.ratio
            }
        }
        None => spec.major_mm,
    };
    0.5 * major
}

impl Engine {
    fn thread_plan(
        &self,
        ctx: &EvalContext<'_>,
        o: &Object,
        base: &BuiltShape,
        target: gustave_document::ObjectId,
        depth: usize,
    ) -> Result<(Plan, FaceGeom), Fault> {
        let (mut spec, mut class, hand, starts) = thread_spec(ctx, o)?;
        // Jeu d'impression trop grand : refus clair, avec la limite (lot K2), avant toute
        // géométrie (la tige amincie en dépend).
        let mode = ProfileMode::parse(&text_prop(o, "profile")?.unwrap_or_default())?;
        let clearance = len_or_zero(ctx, o, "clearance", "0.1 mm")?;
        let clearance = if mode == ProfileMode::Print && !o.props.contains_key("clearance") {
            0.1
        } else {
            clearance
        };
        check_print_clearance(&spec, mode, clearance)?;
        // Tige filetée (lot I4, R-1853) : la face filetée est le cylindre de la tige,
        // connu analytiquement ; `face` est sa face d'appui plane.
        let stud = Stud::of(self, ctx, o, &spec, base, target, depth)?;
        let (face_ids, g) = match &stud {
            Some(st) => (vec![Stud::face_id(&o.name)], st.geom()),
            None => {
                let sels = selections_at(o, "face")?;
                let sel = match sels.as_slice() {
                    [one] => one,
                    [] => return Err("`face` names no face".into()),
                    _ => return Err("`face` must name exactly one face".into()),
                };
                let face_ids = resolve_faces(base, std::slice::from_ref(sel))
                    .map_err(|e| e.fault(&o.name, Some("face")))?
                    .into_iter()
                    .next()
                    .unwrap_or_default();
                let g = analyse_face(base, &face_ids)?;
                (face_ids, g)
            }
        };
        let internal = match text_prop(o, "kind")?
            .map(|t| t.trim().to_ascii_lowercase())
            .as_deref()
        {
            None | Some("") | Some("auto") => g.internal,
            Some("internal") | Some("female") => {
                if !g.internal {
                    return Err("the face is an outer cylinder: the thread is external".into());
                }
                true
            }
            Some("external") | Some("male") => {
                if g.internal {
                    return Err("the face is a hole: the thread is internal".into());
                }
                false
            }
            Some(other) => {
                return Err(format!("unknown kind `{other}` (auto, internal or external)").into());
            }
        };
        if internal && spec.family == Family::R {
            // Taraudage gaz ISO 7 : Rp par défaut (EN 10226-1), Rc si la désignation
            // dit conique des deux côtés (R2, BSPT, PT).
            let text = text_prop(o, "designation")?.unwrap_or_default();
            spec = lookup(
                crate::threads::iso7_internal_family(&text),
                &spec.size,
                None,
                None,
            )?
            .clone();
            class.clear();
        }
        if !spec.family.allows(internal) {
            return Err(format!(
                "{} is an {} thread only: this face needs {}",
                spec.row_name(),
                if internal { "external" } else { "internal" },
                match (spec.family, internal) {
                    (Family::R, true) => "Rc (taper) or Rp (parallel)",
                    (Family::Rc | Family::Rp, false) => "R",
                    _ => "another family",
                }
            )
            .into());
        }
        // Extrémité de départ : la plus libre.
        let len = g.s_max - g.s_min;
        let probe = |s: f64, out: f64| {
            let q = s + out * (0.02 * len).clamp(0.05, 0.5);
            let rr = 0.9 * g.radius(s).max(1e-3);
            let radial = g
                .axis
                .any_orthogonal()
                .normalized()
                .unwrap_or(Vec3::new(1.0, 0.0, 0.0));
            let p = g.origin + g.axis * q + radial * rr;
            !kernel_mesh::point_in_solid(base.solid.mesh(), p)
        };
        // Tige : le bout est libre, le pied est posé sur la face (la gorge éventuelle y
        // est taillée comme au pied d'un épaulement, lot K2).
        let (free_max, free_min) = match &stud {
            Some(_) => (true, false),
            None => (probe(g.s_max, 1.0), probe(g.s_min, -1.0)),
        };
        let mut at_max = free_max || !free_min;
        if bool_prop(o, "reverse")? {
            at_max = !at_max;
        }
        let (s0, dir, k_dir) = if at_max {
            (g.s_max, g.axis * -1.0, -g.k)
        } else {
            (g.s_min, g.axis, g.k)
        };
        let start = g.origin + g.axis * s0;
        let r_start = g.radius(s0);
        let offset = len_or_zero(ctx, o, "start_offset", "1 mm")?;
        // Gorge de dégagement (lot K2) : elle suit le filet ; la sortie de filet
        // (`runout`) n'a plus d'objet, le filet vient mourir dans la gorge.
        let relief_dims = relief_of(ctx, o, &spec, internal)?;
        let w = relief_dims.map_or(0.0, |(d, _)| d.width);
        let runout = if relief_dims.is_some() {
            0.0
        } else {
            len_or_zero(ctx, o, "runout", "2 mm")?
        };
        // Le chanfrein d'une tige est dans son profil (cosmétique comme modélisé).
        let chamfer = if stud.is_some() {
            0.0
        } else {
            len_or_zero(ctx, o, "chamfer", "1 mm")?
        };
        // Chanfrein d'entrée (lot K2) : à l'extrémité de départ de la face, qui doit être
        // libre ; jamais ignoré sans le dire.
        if chamfer > 0.0 {
            let start_free = if at_max { free_max } else { free_min };
            let chamfer_fault = |issue: &str, message: String| {
                Fault::new(crate::codes::THREAD_CHAMFER_INVALID, message)
                    .with("feature", o.name.as_str())
                    .with("issue", issue)
                    .with("chamfer_mm", chamfer)
            };
            if !start_free {
                return Err(chamfer_fault(
                    "not_free",
                    "the thread starts at an end of the face that touches other matter: \
                     no entry chamfer there (use `reverse`, or remove the chamfer)"
                        .into(),
                ));
            }
            let max = if g.internal {
                len
            } else {
                (0.9 * r_start).min(len)
            };
            if chamfer >= max - 1e-9 {
                return Err(chamfer_fault(
                    "too_large",
                    format!(
                        "the entry chamfer ({} mm) is too large for the face (at most {} mm)",
                        fmt_num(chamfer),
                        fmt_num(crate::threads::family::round_to(max, 2))
                    ),
                )
                .with("max_mm", crate::threads::family::round_to(max, 2)));
            }
        }
        let extent = text_prop(o, "extent")?
            .map(|t| t.trim().to_ascii_lowercase().replace([' ', '-'], "_"))
            .unwrap_or_else(|| {
                if o.props.contains_key("length") {
                    "length".into()
                } else if o.props.contains_key("up_to_face") {
                    "up_to".into()
                } else {
                    "full".into()
                }
            });
        let length = match extent.as_str() {
            "full" | "" => len - offset - w,
            "length" | "blind" => {
                quantity_prop(ctx, o, "length", Dimension::LENGTH, "12 mm", true)?
                    .ok_or("extent `length` needs `length` (e.g. `12 mm`)")?
            }
            "up_to" | "up_to_face" | "to_face" => {
                let plane = face_frame(self, ctx, o, "up_to_face", target, depth)?;
                (plane.origin - start).dot(dir) - offset
            }
            "taper_useful" | "useful" | "gauge" => {
                let tp = spec.taper.ok_or_else(|| {
                    format!("extent `{extent}` applies to taper threads (R, Rc, NPT)")
                })?;
                if internal && spec.family == Family::Npt {
                    tp.gauge_length_mm + tp.wrench_mm
                } else {
                    tp.useful_length_mm
                }
            }
            other => {
                return Err(format!(
                    "unknown thread extent `{other}` (full, length, up_to or taper_useful)"
                )
                .into());
            }
        };
        let tol = self.kernel.approximation_tolerance().max(1e-3);
        // Longueur limitée par la face (ou la tige), gorge comprise (lot K2) : refus codé.
        if offset + length + w > len + 2.0 * tol || (length <= 1e-6 && w > 0.0) {
            let r3 = |v: f64| crate::threads::family::round_to(v, 3);
            return Err(Fault::new(
                crate::codes::THREAD_TOO_LONG,
                format!(
                    "the thread ({} mm from {} mm{}) is longer than the {} ({} mm)",
                    fmt_num(r3(length.max(0.0))),
                    fmt_num(r3(offset)),
                    if w > 0.0 {
                        format!(", then a relief groove of {} mm", fmt_num(r3(w)))
                    } else {
                        String::new()
                    },
                    if stud.is_some() { "stud" } else { "face" },
                    fmt_num(r3(len))
                ),
            )
            .with("feature", o.name.as_str())
            .with("kind", if stud.is_some() { "stud" } else { "face" })
            .with("length_mm", r3(length.max(0.0)))
            .with("offset_mm", r3(offset))
            .with("relief_mm", r3(w))
            .with("room_mm", r3(len)));
        }
        if length <= 1e-6 {
            return Err("the thread has no length".into());
        }
        if runout > length {
            return Err("`runout` exceeds the thread length".into());
        }
        let representation = match text_prop(o, "representation")?
            .map(|t| t.trim().to_ascii_lowercase())
            .as_deref()
        {
            None | Some("") | Some("cosmetic") => Representation::Cosmetic,
            Some("modeled") | Some("modelled") | Some("model") => Representation::Modeled,
            Some(other) => {
                return Err(
                    format!("unknown representation `{other}` (cosmetic or modeled)").into(),
                );
            }
        };
        let far_free = if at_max { free_min } else { free_max };
        let legacy_only = relief_dims.is_some()
            && o.props.contains_key("stud_relief")
            && !["relief_width", "relief_diameter", "relief_radius"]
                .iter()
                .any(|k| o.props.contains_key(*k));
        let relief = relief_dims.map(|(dims, standard)| {
            let t_start = offset + length;
            let dims = if legacy_only {
                fit_legacy_relief(dims, r_start + k_dir * t_start)
            } else {
                dims
            };
            ReliefPlan {
                t_start,
                dims,
                standard,
                open_end: far_free && offset + length + w >= len - 2.0 * tol,
            }
        });
        Ok((
            Plan {
                spec,
                class,
                hand,
                starts,
                internal,
                start,
                dir,
                r_start,
                k_dir,
                face_length: len,
                offset,
                length,
                runout,
                chamfer,
                representation,
                mode,
                clearance,
                create_taper: bool_prop(o, "create_taper")?,
                face_ids,
                far_free,
                stud,
                relief,
            },
            g,
        ))
    }

    /// Evaluates a `design.thread` feature.
    pub(crate) fn evaluate_thread(
        &self,
        ctx: &EvalContext<'_>,
        o: &Object,
        depth: usize,
    ) -> Result<Evaluated, Fault> {
        if !matches!(o.props.get("target"), Some(Value::Ref(_))) {
            return Err("a thread needs a `target` body".into());
        }
        let target =
            target_input(ctx, o, Operation::Join)?.ok_or("the target body feature is missing")?;
        let material = material_of(ctx, o, Some(&target))?;
        let base = self.target_shape(ctx, &target, depth)?;
        let (mut plan, _geom) = self.thread_plan(ctx, o, &base, target.id, depth)?;
        let mut spec_owned = plan.spec.clone();
        let internal = plan.internal;
        let tol = self.kernel.approximation_tolerance().max(1e-3);
        // Conicité : celle de la ligne (1:16 des tables) exigée sur un cône (ou créée
        // sur un cylindre).
        let face_taper = 2.0 * plan.k_dir.abs();
        let needs_taper = spec_owned.taper.is_some();
        let taper_ok = match spec_owned.taper {
            Some(tp) => (face_taper - tp.ratio).abs() <= 0.004,
            None => face_taper <= 0.004,
        };
        // Tige d'un filetage conique : le cône est toujours taillé sur son cylindre.
        let make_cone =
            needs_taper && (plan.create_taper || plan.stud.is_some()) && face_taper <= 0.004;
        // Cône modélisé conservé (lot I4, R-1855) : le filetage suit le cône tel qu'il
        // est, avec un avertissement `cone_kept`, au lieu d'un refus.
        let keep_cone = bool_prop(o, "keep_cone")? && needs_taper && face_taper > 0.004;
        if !taper_ok && !make_cone && !keep_cone {
            let spec = &spec_owned;
            let issue = if !needs_taper {
                "parallel"
            } else if face_taper <= 0.004 {
                "no_cone"
            } else {
                "taper"
            };
            let message = if needs_taper {
                format!(
                    "{} needs a {} conical face (this face has {}): set `create_taper` to \
                     cut the cone on a cylinder, or `keep_cone` to fit the thread to the cone",
                    spec.row_name(),
                    crate::threads::custom::taper_text(spec.taper.map_or(1.0 / 16.0, |t| t.ratio)),
                    if face_taper <= 0.004 {
                        "no taper".to_string()
                    } else {
                        format!("1:{:.1}", 1.0 / face_taper)
                    }
                )
            } else {
                format!(
                    "{} is a parallel thread: the face is conical (1:{:.1})",
                    spec.row_name(),
                    1.0 / face_taper
                )
            };
            return Err(Fault::new(crate::codes::THREAD_CONE_MISMATCH, message)
                .with("feature", o.name.as_str())
                .with("designation", spec.row_name())
                .with("issue", issue)
                .with(
                    "face_taper",
                    crate::threads::family::round_to(face_taper, 5),
                )
                .with(
                    "expected_taper",
                    spec.taper
                        .map_or(0.0, |t| crate::threads::family::round_to(t.ratio, 5)),
                ));
        }
        // Plan de jauge (le long du filet, depuis son départ) : la conicité adaptée ne
        // change pas sa distance au départ.
        let gauge_t = match spec_owned.taper {
            Some(tp) if !internal => plan.offset + tp.gauge_length_mm,
            Some(_) => plan.offset,
            None => 0.0,
        };
        let mut cone_kept: Option<ThreadIssue> = None;
        if keep_cone {
            let fits = taper_ok && {
                let spec = &spec_owned;
                let d_face = 2.0 * (plan.r_start + plan.k_dir * plan.offset);
                let expected = 2.0 * spec_radius(spec, internal, plan.offset, gauge_t);
                let minor = if internal { spec.major_to_minor() } else { 0.0 };
                let dev = (d_face - (expected - minor)) / spec.taper.map_or(1.0, |t| t.ratio);
                let tol_mm = spec.taper.map_or(0.0, |t| {
                    if internal {
                        t.internal_gauge_tolerance_mm
                    } else {
                        t.gauge_tolerance_mm
                    }
                });
                dev.abs() <= tol_mm + spec.pitch_mm + 1e-6
            };
            if !fits {
                cone_kept = Some(adapt_to_cone(&mut spec_owned, &plan, internal, gauge_t));
            }
        }
        let spec = &spec_owned;
        if needs_taper && (taper_ok || keep_cone) {
            // Sens : un mâle s'élargit depuis le petit bout, un taraudage se rétrécit
            // depuis l'entrée.
            let widening = plan.k_dir > 0.0;
            if widening == internal {
                return Err(format!(
                    "the cone runs the wrong way for {}: a taper {} thread must {} from its \
                     start (use `reverse`)",
                    spec.row_name(),
                    if internal { "internal" } else { "external" },
                    if internal { "narrow" } else { "widen" }
                )
                .into());
            }
        }
        // Diamètre de la face au départ du filet comparé à la ligne de la table.
        let mut d_face = 2.0 * (plan.r_start + plan.k_dir * plan.offset);
        let class = if plan.class.trim().is_empty() {
            spec.family.default_class(internal).to_string()
        } else {
            plan.class.clone()
        };
        // Mise aux cotes (R-1002, ADR-0020) : la face est ramenée au diamètre du
        // filetage (nominal d'un arbre, avant-trou d'un trou) avant le filetage.
        let sizing_wanted = bool_prop(o, "sizing")?;
        let face_before = (plan.r_start, plan.k_dir);
        // Filet modélisé dans un trou au nominal : rempli puis percé au Ø de taraudage
        // (lot J3, FIL4-2 ; le trou d'un profil d'impression accepté tel quel reste).
        let modeled_repr = plan.representation == Representation::Modeled;
        let sizing = if sizing_wanted
            && !make_cone
            && plan.stud.is_none()
            && !print_hole_fits(spec, internal, plan.mode, plan.clearance, d_face, tol)
        {
            sizing_for_repr(spec, internal, d_face, tol, modeled_repr)
        } else {
            None
        };
        if let Some(z) = sizing {
            d_face = z.to_diameter_mm;
            plan.r_start = 0.5 * z.to_diameter_mm;
            plan.k_dir = 0.0;
        }
        if !make_cone && cone_kept.is_none() && plan.stud.is_none() {
            let expected = if spec.taper.is_some() {
                2.0 * spec_radius(spec, internal, plan.offset, gauge_t)
            } else {
                d_face
            };
            let fits = if spec.taper.is_some() {
                // Écart de position du plan de jauge en tours.
                let minor = if internal { spec.major_to_minor() } else { 0.0 };
                let dev = (d_face - (expected - minor)) / spec.taper.map_or(1.0, |t| t.ratio);
                let tol_mm = spec.taper.map_or(0.0, |t| {
                    if internal {
                        t.internal_gauge_tolerance_mm
                    } else {
                        t.gauge_tolerance_mm
                    }
                });
                // Tolérance : jaugeage + un tour (face modélisée au nominal ou à
                // l'avant-trou).
                dev.abs() <= tol_mm + spec.pitch_mm + 1e-6
                    || crate::threads::check::diameter_fits(spec, internal, &class, d_face, tol)
            } else {
                crate::threads::check::diameter_fits(spec, internal, &class, d_face, tol)
                    || print_hole_fits(spec, internal, plan.mode, plan.clearance, d_face, tol)
            };
            if !fits {
                let zones: Vec<String> = accepted_diameters(spec, internal, &class)
                    .iter()
                    .map(|(a, b)| {
                        if (a - b).abs() < 1e-9 {
                            format!("Ø{}", fmt_num(*a))
                        } else {
                            format!("Ø{}–{}", fmt_num(*a), fmt_num(*b))
                        }
                    })
                    .collect();
                let c: Vec<String> = candidates(d_face, internal, spec.taper.is_some(), tol)
                    .iter()
                    .take(4)
                    .map(|s| s.row_name())
                    .collect();
                let face_mm = crate::threads::family::round_to(d_face, 3);
                return Err(Fault::new(
                    crate::codes::NEEDS_REPAIR,
                    format!(
                        "needs repair: thread {} does not fit face Ø{} mm (expected {}){}; \
                         change the `designation` (or `size`) of `{}`{}",
                        spec.row_name(),
                        fmt_num(face_mm),
                        zones.join(" or "),
                        if c.is_empty() {
                            String::new()
                        } else {
                            format!(" — candidates: {}", c.join(", "))
                        },
                        o.name,
                        if spec.taper.is_some() {
                            ""
                        } else {
                            ", or set `sizing` to bring the face to the size of the thread"
                        }
                    ),
                )
                .with("feature", o.name.as_str())
                .with("select", "thread")
                .with("designation", spec.row_name())
                .with("face_diameter_mm", face_mm)
                .with("candidates", c)
                // Lot J3 (FIL4-5) : de quoi formuler le refus à la création (trou trop
                // petit ou trop grand, diamètre visé, mise aux cotes possible ou non).
                .with("internal", internal)
                .with(
                    "expected_mm",
                    crate::threads::family::round_to(expected_target(spec, internal), 3),
                )
                .with(
                    "issue",
                    if d_face < expected_target(spec, internal) {
                        "too_small"
                    } else {
                        "too_large"
                    },
                )
                .with("taper", spec.taper.is_some())
                .with("custom", spec.family == Family::Custom));
            }
        }
        // Trou trop large pour un filet modélisé (lot I4, R-1854) : refus codé, la mise aux
        // cotes (remplir puis percer au Ø de taraudage) est proposée.
        if plan.representation == Representation::Modeled && internal && !make_cone {
            let r_face = |t: f64| plan.r_start + plan.k_dir * t;
            let r_spec = |t: f64| spec_radius(spec, internal, t, gauge_t);
            let (t0, t1) = (plan.offset, plan.offset + plan.length);
            let gap = (r_face(t0) - r_spec(t0)).min(r_face(t1) - r_spec(t1));
            // Profil d'impression : le trou peut aller jusqu'au sommet relevé de l'écrou
            // (lot K2).
            if hole_too_wide(gap, spec, print_raise(spec, plan.mode, plan.clearance)) {
                let d = crate::threads::family::round_to(2.0 * r_face(t0), 3);
                return Err(Fault::new(
                    crate::codes::THREAD_SIZE_MISMATCH,
                    format!(
                        "the hole (Ø{}) is too wide for a modelled {}: model it at the tap \
                         drill diameter (Ø{}), or set `sizing`",
                        fmt_num(d),
                        spec.row_name(),
                        fmt_num(spec.tap_drill_mm)
                    ),
                )
                .with("designation", spec.row_name())
                .with("kind", "hole")
                .with("issue", "too_large")
                .with("diameter_mm", d)
                .with("expected_mm", spec.tap_drill_mm)
                .with("fix", "sizing"));
            }
        }
        let mut thread = Thread::from_spec(
            spec,
            if internal {
                ThreadKind::Internal
            } else {
                ThreadKind::External
            },
            &class,
            plan.hand,
            plan.starts,
        )?;
        thread.length_mm = Some(plan.length);
        thread.start_offset_mm = (plan.offset > 0.0).then_some(plan.offset);
        thread.runout_mm = (plan.runout > 0.0).then_some(plan.runout);
        thread.representation = plan.representation;
        if let Some(t) = thread.taper.as_mut() {
            t.gauge_plane_mm = gauge_t;
        }
        // Clé du cache.
        let mut h = StableHasher::new();
        h.str(&format!("{:?}", spec.custom))
            .str(&format!("{:?}", sizing))
            .str(&o.kind)
            .str(&o.id.to_string())
            .str(&o.name)
            .u64(target.key)
            .f64(self.kernel.approximation_tolerance())
            .str(&spec.row_name())
            .str(&class)
            .u64(u64::from(plan.hand == Hand::Left))
            .u64(u64::from(plan.starts))
            .u64(u64::from(internal))
            .f64(plan.offset)
            .f64(plan.length)
            .f64(plan.runout)
            .f64(plan.chamfer)
            .u64(u64::from(plan.representation == Representation::Modeled))
            .str(&format!("{:?}", plan.mode))
            .f64(plan.clearance)
            .u64(u64::from(make_cone))
            .f64(plan.start.x)
            .f64(plan.start.y)
            .f64(plan.start.z)
            .f64(plan.dir.x)
            .f64(plan.dir.y)
            .f64(plan.dir.z);
        for id in &plan.face_ids {
            h.str(&id.to_string());
        }
        if let Some(st) = &plan.stud {
            st.hash(&mut h);
        }
        if let Some(rp) = &plan.relief {
            h.str("relief")
                .f64(rp.t_start)
                .f64(rp.dims.width)
                .f64(rp.dims.diameter)
                .f64(rp.dims.radius)
                .u64(u64::from(rp.open_end));
        }
        if let Some(tp) = spec.taper.filter(|_| cone_kept.is_some()) {
            h.str("cone_kept").f64(tp.ratio).f64(tp.gauge_major_mm);
        }
        let key = h.finish();
        // Face du filet après une mise aux cotes : la face cylindrique de l'outil.
        let sizing_face = sizing.map(|z| {
            TopoId::new(
                &o.name,
                FaceRole::Revolved {
                    loop_index: SIZING_LOOP,
                    segment_index: sizing_segment(z.action),
                },
            )
        });
        let face_names: Vec<String> = match &sizing_face {
            Some(f) => vec![f.to_string()],
            None => plan.face_ids.iter().map(ToString::to_string).collect(),
        };
        thread.faces = if plan.representation == Representation::Modeled {
            [
                ThreadPart::FlankPlus,
                ThreadPart::FlankMinus,
                ThreadPart::Crest,
                ThreadPart::Root,
            ]
            .iter()
            .map(|p| format!("{}/{}", o.name, p.as_str()))
            .collect()
        } else {
            face_names.clone()
        };
        let measure = FaceMeasure {
            diameter_mm: if make_cone {
                2.0 * spec_radius(spec, internal, plan.offset, gauge_t)
                    - if internal { spec.major_to_minor() } else { 0.0 }
            } else {
                d_face
            },
            taper: if make_cone { 1.0 / 16.0 } else { face_taper },
            length_mm: plan.length,
            tolerance_mm: tol,
        };
        let mut issues = check_thread(&thread, Some(&measure));
        if let Some(w) = cone_kept {
            issues.push(w.with("designation", spec.row_name()));
        }
        // Tige en partie hors de sa face (lot J3, FIL4-1) : avertissement.
        if let Some(st) = plan
            .stud
            .filter(|st| st.support == crate::thread_stud::StudSupport::Partial)
        {
            issues.push(
                ThreadIssue {
                    severity: crate::threads::check::Severity::Warning,
                    code: "stud_overhang",
                    params: Default::default(),
                    message: format!(
                        "the foot of the stud (Ø{} mm) overhangs its face: part of it is \
                         not supported",
                        fmt_num(crate::threads::family::round_to(2.0 * st.radius, 3))
                    ),
                }
                .with("designation", spec.row_name())
                .with(
                    "diameter",
                    crate::threads::family::round_to(2.0 * st.radius, 3),
                ),
            );
        }
        let mut extra: Vec<(String, Value)> = vec![
            (
                "threads".into(),
                Value::Json(serde_json::to_value(vec![&thread]).unwrap_or_default()),
            ),
            (
                "face_measure".into(),
                Value::Json(serde_json::to_value(measure).unwrap_or_default()),
            ),
            (
                "thread_check".into(),
                Value::Json(serde_json::to_value(&issues).unwrap_or_default()),
            ),
            (
                "thread_axis".into(),
                Value::Json(json!({
                    "start": [plan.start.x + 0.0, plan.start.y + 0.0, plan.start.z + 0.0],
                    "direction": [plan.dir.x + 0.0, plan.dir.y + 0.0, plan.dir.z + 0.0],
                    "face_length_mm": plan.face_length,
                })),
            ),
        ];
        if let Some(tp) = spec.taper {
            let o_g = plan.start + plan.dir * gauge_t;
            let measured = if make_cone {
                tp.gauge_major_mm
            } else {
                2.0 * (plan.r_start + plan.k_dir * gauge_t)
                    + if internal { spec.major_to_minor() } else { 0.0 }
            };
            let standoff = (measured - tp.gauge_major_mm) / tp.ratio / spec.pitch_mm;
            extra.push((
                "gauge_plane".into(),
                Value::Json(json!({
                    "origin": [o_g.x + 0.0, o_g.y + 0.0, o_g.z + 0.0],
                    "normal": [plan.dir.x + 0.0, plan.dir.y + 0.0, plan.dir.z + 0.0],
                    "distance_from_start_mm": gauge_t,
                    "gauge_diameter_mm": tp.gauge_major_mm,
                    "measured_diameter_mm": measured,
                    "standoff_turns": standoff,
                    "tolerance_mm": if internal { tp.internal_gauge_tolerance_mm } else { tp.gauge_tolerance_mm },
                })),
            ));
        }
        if let Some(rp) = &plan.relief {
            let face_r = plan.r_start + plan.k_dir * rp.t_start;
            if let Err(issue) = relief_section(
                face_r,
                internal,
                rp.t_start,
                &rp.dims,
                0.1,
                rp.open_end,
                tol,
            ) {
                return Err(relief_fault(&o.name, issue, internal, &rp.dims));
            }
            extra.push((
                "thread_relief".into(),
                Value::Json(json!({
                    "width_mm": rp.dims.width,
                    "diameter_mm": rp.dims.diameter,
                    "radius_mm": rp.dims.radius,
                    "start_mm": rp.t_start,
                    "flank_deg": crate::threads::relief::RELIEF_FLANK_DEG,
                    "standard": rp.standard,
                    "table_pitch": crate::threads::relief::is_table_pitch(spec.pitch_mm),
                })),
            ));
        }
        if let Some(z) = sizing {
            let l = plan.length;
            let (r_from, r_to) = (0.5 * z.from_diameter_mm, 0.5 * z.to_diameter_mm);
            // Volume analytique (positif : matière ajoutée) ; l'enlèvement va de
            // l'extrémité libre à la fin du filet.
            let span = if z.action.removes() {
                plan.offset + l
            } else {
                l
            };
            let volume = std::f64::consts::PI * (r_to * r_to - r_from * r_from).abs() * span;
            let signed = if z.action.removes() { -volume } else { volume };
            extra.push((
                "face_sizing".into(),
                Value::Json(json!({
                    "action": z.action.as_str(),
                    "from_diameter_mm": z.from_diameter_mm,
                    "to_diameter_mm": z.to_diameter_mm,
                    "volume_mm3": signed,
                    "face": sizing_face.as_ref().map(ToString::to_string),
                })),
            ));
        }
        if let Some(shape) = self.cache.get(o.id, key) {
            return Ok(Evaluated {
                shape,
                key,
                body: target.body,
                operation: Operation::Join,
                material,
                cached: true,
                extra,
            });
        }
        let fail = |e: String| format!("thread on body `{}` failed: {e}", target.body);
        let mut cur: MeshSolid = base.solid.clone();
        let mut changed = false;
        // Profil arrondi modélisé : sommets tronqués de `trunc` (ni contact rasant
        // avec la face, ni copeau mince entre deux tours de l'outil).
        let modeled = plan.representation == Representation::Modeled;
        let trunc = if modeled && spec.family.form() == crate::threads::Form::Whitworth55 {
            if internal {
                // Taraudage : face au-dessus de l'arrondi de sommet de l'écrou.
                crate::threads::geometry::crest_clearance(
                    spec.pitch_mm,
                    self.kernel.approximation_tolerance(),
                )
            } else {
                (0.03 * spec.pitch_mm).max(4.0 * tol)
            }
        } else {
            0.0
        };
        if let Some(st) = &plan.stud {
            cur = st.join(self, &cur, &o.name).map_err(fail)?;
            changed = true;
        }
        if let Some(z) = sizing {
            cur = self
                .size_face(&cur, &base, &plan, face_before, z, &o.name)
                .map_err(fail)?;
            changed = true;
        }
        let mut cone = None;
        if make_cone {
            // Profil d'impression (lot K2) : le cône est taillé au niveau des crêtes
            // décalées du jeu (plus la troncature d'un sommet arrondi), comme la face
            // cylindrique d'un filetage parallèle ; taillé au sommet de base, les flancs
            // écartés se rejoignaient au-dessus de lui.
            let shrink = if modeled {
                trunc + print_raise(spec, plan.mode, plan.clearance)
            } else {
                trunc
            };
            cur = self
                .cone_cut(&cur, &plan, spec, internal, gauge_t, shrink, &o.name)
                .map_err(fail)?;
            cone = Some(shrink);
            changed = true;
        }
        if let Some(rp) = plan.relief {
            let face_r = plan.r_start + plan.k_dir * rp.t_start;
            cur = self
                .relief_cut(&cur, &plan, &rp, face_r, internal, &o.name)
                .map_err(fail)?;
            changed = true;
        }
        if !modeled && plan.chamfer > 0.0 {
            // Filetage dessiné : le chanfrein est une vraie géométrie (lot K2).
            let r0 = plan.r_start;
            cur = self
                .entry_chamfer(&cur, &plan, r0, internal, &o.name)
                .map_err(fail)?;
            changed = true;
        }
        if modeled {
            if let Some(f) = &sizing_face {
                plan.face_ids.push(f.clone());
            }
            cur = self
                .modeled_thread(
                    &cur, &plan, spec, internal, &class, gauge_t, cone, trunc, &o.name,
                )
                .map_err(fail)?;
            changed = true;
        }
        if !changed {
            // Cosmétique : même solide.
            self.cache.insert(o.id, key, base.clone());
            return Ok(Evaluated {
                shape: base,
                key,
                body: target.body,
                operation: Operation::Join,
                material,
                cached: false,
                extra,
            });
        }
        let mut history = history_of(&base, &cur);
        if plan.stud.is_some() {
            // Faces de la tige : nouvelles, rien à suivre depuis le corps d'origine.
        } else if plan.representation == Representation::Modeled {
            let crest = TopoId::new(
                &o.name,
                FaceRole::Thread {
                    part: ThreadPart::Crest,
                },
            );
            for f in &plan.face_ids {
                history.modified.push((f.clone(), crest.clone()));
            }
        } else if let Some(f) = &sizing_face {
            for old in &plan.face_ids {
                history.modified.push((old.clone(), f.clone()));
            }
        }
        let built = Arc::new(BuiltShape::new(&self.kernel, cur, history)?);
        self.cache.insert(o.id, key, built.clone());
        Ok(Evaluated {
            shape: built,
            key,
            body: target.body,
            operation: Operation::Join,
            material,
            cached: false,
            extra,
        })
    }

    /// Brings the face to the size of the thread (`sizing`): a revolved ring on the
    /// threaded extent, cut from the body (shaft too big, hole too small — from the free
    /// end) or joined to it (shaft too small, hole too big). `before` is the face
    /// radius at the start and its change per unit length; `base` the body before.
    #[allow(clippy::too_many_arguments)]
    fn size_face(
        &self,
        solid: &MeshSolid,
        base: &BuiltShape,
        plan: &Plan,
        before: (f64, f64),
        z: FaceSizing,
        feature: &str,
    ) -> Result<MeshSolid, String> {
        let (r0, k0) = before;
        let r_from = |t: f64| r0 + k0 * t;
        let r_to = 0.5 * z.to_diameter_mm;
        let p = plan.spec.pitch_mm;
        let m = 0.05 * p + 0.1;
        let (t0, t1) = (plan.offset, plan.offset + plan.length);
        let lo = r_from(-m).min(r_from(t1)).min(r_from(t0));
        let hi = r_from(-m).max(r_from(t1)).max(r_from(t0));
        if r_to <= 1e-3 {
            return Err("the face cannot be brought to a zero diameter".into());
        }
        // Contrôles sur le corps d'origine : sondes sur 12 génératrices × 5 sections.
        let radial = plan
            .dir
            .any_orthogonal()
            .normalized()
            .ok_or("degenerate axis")?;
        let other = plan.dir.cross(radial);
        let probe = |r: f64, inside: bool, from: f64| -> bool {
            (0..12).all(|i| {
                let a = f64::from(i) * std::f64::consts::TAU / 12.0;
                [0.05, 0.25, 0.5, 0.75, 0.95].iter().all(|f| {
                    let t = from + (t1 - from) * f;
                    let q = plan.start + plan.dir * t + (radial * a.cos() + other * a.sin()) * r;
                    kernel_mesh::point_in_solid(base.solid.mesh(), q) == inside
                })
            })
        };
        let delta = (0.1f64).min(0.25 * r_to);
        let d_to = fmt_num(crate::threads::family::round_to(z.to_diameter_mm, 3));
        let (sec, kind) = match z.action {
            SizingAction::Remove => {
                if !probe(r_to - delta, true, 0.0) {
                    return Err(format!(
                        "turning the face down to Ø{d_to} breaks into a hollow (wall too thin)"
                    ));
                }
                let r_hi = hi + m;
                (
                    vec![
                        Point2::new(r_to, -m),
                        Point2::new(r_hi, -m),
                        Point2::new(r_hi, t1),
                        Point2::new(r_to, t1),
                    ],
                    BooleanKind::Difference,
                )
            }
            SizingAction::Bore => {
                if !probe(r_to + delta, true, 0.0) {
                    return Err(format!(
                        "boring the hole to Ø{d_to} breaks through the wall (wall too thin)"
                    ));
                }
                let r_lo = (lo - m).max(0.5 * lo);
                (
                    vec![
                        Point2::new(r_lo, -m),
                        Point2::new(r_to, -m),
                        Point2::new(r_to, t1),
                        Point2::new(r_lo, t1),
                    ],
                    BooleanKind::Difference,
                )
            }
            SizingAction::Add => {
                if !probe(0.5 * (hi + r_to), false, t0) {
                    return Err(format!(
                        "adding material up to Ø{d_to} runs into other geometry of the part"
                    ));
                }
                let r_in = (lo - m).max(0.5 * lo);
                (
                    vec![
                        Point2::new(r_in, t0),
                        Point2::new(r_to, t0),
                        Point2::new(r_to, t1),
                        Point2::new(r_in, t1),
                    ],
                    BooleanKind::Union,
                )
            }
            SizingAction::Fill => {
                if !probe(0.5 * (lo + r_to), false, t0) {
                    return Err(format!(
                        "filling the hole down to Ø{d_to} runs into other geometry of the part"
                    ));
                }
                let r_hi = hi + m;
                (
                    vec![
                        Point2::new(r_to, t0),
                        Point2::new(r_hi, t0),
                        Point2::new(r_hi, t1),
                        Point2::new(r_to, t1),
                    ],
                    BooleanKind::Union,
                )
            }
        };
        let frame =
            Transform3::from_frame(plan.start, radial, plan.dir).ok_or("degenerate frame")?;
        let n = sec.len();
        let segs: Vec<ProfileSegment> = (0..n)
            .map(|i| {
                ProfileSegment::new(
                    Curve2::Line(Line2 {
                        start: sec[i],
                        end: sec[(i + 1) % n],
                    }),
                    i as u32 + 1,
                )
            })
            .collect();
        let tol = Tolerance {
            linear: 1e-7,
            ..Tolerance::default()
        };
        let profile = Profile::new(frame, ProfileLoop::new(segs, SIZING_LOOP), Vec::new(), &tol)
            .map_err(kernel_error)?;
        let op = self
            .kernel
            .revolve(
                &profile,
                &RevolveParams {
                    feature: feature.to_string(),
                    axis: Axis::new(plan.start, plan.dir),
                    angle: std::f64::consts::TAU,
                },
            )
            .map_err(kernel_error)?;
        let r = self
            .kernel
            .boolean(solid, &op.shape, kind, feature)
            .map_err(kernel_error)?;
        unwrap_names(&r.shape, feature)
    }

    /// Cuts the 1:16 cone of a taper thread on a cylindrical face, or (`shrink` > 0)
    /// truncates the crests of a rounded profile `shrink` below the basic crest.
    #[allow(clippy::too_many_arguments)]
    fn cone_cut(
        &self,
        solid: &MeshSolid,
        plan: &Plan,
        spec: &ThreadSpec,
        internal: bool,
        gauge_t: f64,
        shrink: f64,
        feature: &str,
    ) -> Result<MeshSolid, String> {
        let minor = if internal { spec.major_to_minor() } else { 0.0 };
        // Rayon du cône (diamètre extérieur du mâle, intérieur du taraudage).
        let rc = |t: f64| {
            if internal {
                spec_radius(spec, internal, t, gauge_t) - 0.5 * minor + shrink
            } else {
                spec_radius(spec, internal, t, gauge_t) - shrink
            }
        };
        let r_face = |t: f64| plan.r_start + plan.k_dir * t;
        let m = 0.05 * spec.pitch_mm + 0.1;
        let (t0, t1) = (plan.offset, plan.offset + plan.length);
        // Fin de la coupe : bout du filet, ou rencontre du cône et de la face.
        let slope = (rc(t1) - rc(t0)) / (t1 - t0) - plan.k_dir;
        let meet = |gap0: f64| {
            if slope.abs() < 1e-12 {
                t1
            } else {
                (t0 + gap0 / slope).min(t1)
            }
        };
        // Section (rayon, t) du volume enlevé, débordant de m au départ.
        let mut sec: Vec<Point2> = Vec::new();
        if internal {
            // Taraudage : enlève entre la face et le cône (plus large).
            if rc(t0) <= r_face(t0) + 1e-6 {
                return Err(format!(
                    "the hole (Ø{}) is already wider than the cone of {} at its entry: drill \
                     it at Ø{} or less",
                    fmt_num(crate::threads::family::round_to(2.0 * r_face(t0), 3)),
                    spec.row_name(),
                    fmt_num(spec.tap_drill_mm)
                ));
            }
            let t_end = if rc(t1) > r_face(t1) {
                t1
            } else {
                meet(r_face(t0) - rc(t0))
            };
            let r_lo = r_face(t0 - m).min(r_face(t1)) - m;
            sec.push(Point2::new(r_lo, t0 - m));
            sec.push(Point2::new(rc(t0 - m), t0 - m));
            sec.push(Point2::new(rc(t_end), t_end));
            if rc(t_end) > r_lo + 1e-9 {
                sec.push(Point2::new(r_lo, t_end));
            }
        } else {
            if rc(t0) >= r_face(t0) - 1e-6 {
                return Err(format!(
                    "the cylinder (Ø{}) is smaller than the small end of the cone of {}",
                    fmt_num(crate::threads::family::round_to(2.0 * r_face(t0), 3)),
                    spec.row_name()
                ));
            }
            let t_end = if rc(t1) < r_face(t1) {
                t1
            } else {
                meet(r_face(t0) - rc(t0))
            };
            let r_hi = r_face(t0 - m).max(r_face(t1)) + m;
            sec.push(Point2::new(rc(t0 - m), t0 - m));
            sec.push(Point2::new(r_hi, t0 - m));
            if rc(t_end) < r_hi - 1e-9 {
                sec.push(Point2::new(r_hi, t_end));
            }
            sec.push(Point2::new(rc(t_end), t_end));
        }
        let radial = plan
            .dir
            .any_orthogonal()
            .normalized()
            .ok_or("degenerate axis")?;
        let frame =
            Transform3::from_frame(plan.start, radial, plan.dir).ok_or("degenerate frame")?;
        let n = sec.len();
        let segs: Vec<ProfileSegment> = (0..n)
            .map(|i| {
                ProfileSegment::new(
                    Curve2::Line(Line2 {
                        start: sec[i],
                        end: sec[(i + 1) % n],
                    }),
                    i as u32 + 1,
                )
            })
            .collect();
        let tol = Tolerance {
            linear: 1e-7,
            ..Tolerance::default()
        };
        let profile = Profile::new(frame, ProfileLoop::new(segs, 1), Vec::new(), &tol)
            .map_err(kernel_error)?;
        let op = self
            .kernel
            .revolve(
                &profile,
                &RevolveParams {
                    feature: feature.to_string(),
                    axis: Axis::new(plan.start, plan.dir),
                    angle: std::f64::consts::TAU,
                },
            )
            .map_err(kernel_error)?;
        let r = self
            .kernel
            .boolean(solid, &op.shape, BooleanKind::Difference, feature)
            .map_err(kernel_error)?;
        unwrap_names(&r.shape, feature)
    }

    /// Modelled threads of the walls of a tapped hole feature (lot J3 of doc 19, ENV4-1
    /// and FIL4-4): each wall is threaded from the face into the hole, over `length`
    /// (the whole wall at most), as a modelled thread on a hole face would be. Parallel
    /// threads only (a taper tapping is cut by the thread tool on a cone).
    pub(crate) fn tap_walls(
        &self,
        solid: &MeshSolid,
        tap: &HoleTap,
        walls: &[TapWall],
        feature: &str,
    ) -> Result<MeshSolid, Fault> {
        let spec = &tap.spec;
        if spec.taper.is_some() {
            return Err(format!(
                "a modelled tapped hole takes a parallel thread, not {} (thread the hole \
                 with the thread tool and « create the cone »)",
                spec.row_name()
            )
            .into());
        }
        check_print_clearance(spec, tap.mode, tap.clearance)?;
        let chord = self.kernel.approximation_tolerance();
        let trunc = if spec.family.form() == crate::threads::Form::Whitworth55 {
            crate::threads::geometry::crest_clearance(spec.pitch_mm, chord)
        } else {
            0.0
        };
        let raise = print_raise(spec, tap.mode, tap.clearance);
        let mut cur = solid.clone();
        for w in walls {
            // Trou trop large pour le filet (diamètre saisi) : refus codé.
            if hole_too_wide(w.radius - 0.5 * spec.major_mm, spec, raise) {
                let d = crate::threads::family::round_to(2.0 * w.radius, 3);
                return Err(Fault::new(
                    crate::codes::THREAD_SIZE_MISMATCH,
                    format!(
                        "the drill (Ø{}) is too wide for a modelled {}: leave the diameter \
                         empty to drill at the tap drill (Ø{})",
                        fmt_num(d),
                        spec.row_name(),
                        fmt_num(spec.tap_drill_mm)
                    ),
                )
                .with("designation", spec.row_name())
                .with("kind", "drill")
                .with("issue", "too_large")
                .with("diameter_mm", d)
                .with("expected_mm", spec.tap_drill_mm)
                .with("fix", "drill"));
            }
            let plan = Plan {
                spec: spec.clone(),
                class: tap.class.clone(),
                hand: tap.hand,
                starts: tap.starts,
                internal: true,
                start: w.start,
                dir: w.dir,
                r_start: w.radius,
                k_dir: 0.0,
                face_length: w.wall,
                offset: 0.0,
                length: w.length.min(w.wall),
                runout: 0.0,
                chamfer: 0.0,
                representation: Representation::Modeled,
                mode: tap.mode,
                clearance: tap.clearance,
                create_taper: false,
                face_ids: vec![w.face.clone()],
                far_free: w.through,
                stud: None,
                relief: None,
            };
            cur = self
                .modeled_thread(
                    &cur, &plan, spec, true, &tap.class, 0.0, None, trunc, feature,
                )
                .map_err(|e| format!("tapped hole `{feature}`: {e}"))?;
        }
        Ok(cur)
    }

    /// Cuts the relief groove `rp` after the thread (lot K2, ADR-0027): the revolved
    /// section of [`relief_section`], subtracted from the body.
    fn relief_cut(
        &self,
        solid: &MeshSolid,
        plan: &Plan,
        rp: &ReliefPlan,
        face_r: f64,
        internal: bool,
        feature: &str,
    ) -> Result<MeshSolid, String> {
        let chord = self.kernel.approximation_tolerance();
        let m = 0.05 * plan.spec.pitch_mm + 0.1;
        let sec = relief_section(
            face_r,
            internal,
            rp.t_start,
            &rp.dims,
            m,
            rp.open_end,
            chord,
        )
        .map_err(|e| format!("relief groove: {e:?}"))?;
        let radial = plan
            .dir
            .any_orthogonal()
            .normalized()
            .ok_or("degenerate axis")?;
        let frame =
            Transform3::from_frame(plan.start, radial, plan.dir).ok_or("degenerate frame")?;
        let n = sec.len();
        let segs: Vec<ProfileSegment> = (0..n)
            .map(|i| {
                ProfileSegment::new(
                    Curve2::Line(Line2 {
                        start: sec[i],
                        end: sec[(i + 1) % n],
                    }),
                    i as u32 + 1,
                )
            })
            .collect();
        let tol = Tolerance {
            linear: 1e-7,
            ..Tolerance::default()
        };
        let profile = Profile::new(frame, ProfileLoop::new(segs, RELIEF_LOOP), Vec::new(), &tol)
            .map_err(kernel_error)?;
        let op = self
            .kernel
            .revolve(
                &profile,
                &RevolveParams {
                    feature: feature.to_string(),
                    axis: Axis::new(plan.start, plan.dir),
                    angle: std::f64::consts::TAU,
                },
            )
            .map_err(kernel_error)?;
        let r = self
            .kernel
            .boolean(solid, &op.shape, BooleanKind::Difference, feature)
            .map_err(kernel_error)?;
        unwrap_names(&r.shape, feature)
    }

    /// Cuts the 45° entry chamfer of `plan` at the start end of the face, of radius
    /// `radius` there (lot K2: every representation).
    fn entry_chamfer(
        &self,
        solid: &MeshSolid,
        plan: &Plan,
        radius: f64,
        internal: bool,
        feature: &str,
    ) -> Result<MeshSolid, String> {
        let ring = chamfer_ring(&ChamferRing {
            feature: feature.to_string(),
            origin: plan.start,
            axis: plan.dir,
            radius,
            depth: if internal {
                plan.chamfer
            } else {
                plan.chamfer.min(0.9 * radius)
            },
            length: plan.chamfer,
            internal,
            chord_tolerance: self.kernel.approximation_tolerance(),
        })
        .map_err(kernel_error)?;
        let r = self
            .kernel
            .boolean(solid, &ring, BooleanKind::Difference, feature)
            .map_err(kernel_error)?;
        unwrap_names(&r.shape, feature)
    }

    /// Helical sweep of the thread groove and boolean with the body.
    #[allow(clippy::too_many_arguments)]
    fn modeled_thread(
        &self,
        solid: &MeshSolid,
        plan: &Plan,
        spec: &ThreadSpec,
        internal: bool,
        class: &str,
        gauge_t: f64,
        cone: Option<f64>,
        trunc: f64,
        feature: &str,
    ) -> Result<MeshSolid, String> {
        let p = spec.pitch_mm;
        let chord = self.kernel.approximation_tolerance();
        let r_spec = |t: f64| spec_radius(spec, internal, t, gauge_t);
        let minor = spec.major_to_minor();
        let (t0, t1) = (plan.offset, plan.offset + plan.length);
        // Troncature des sommets arrondis quand la face est trop près du sommet.
        let crest_gap = |t: f64| {
            let f = plan.r_start + plan.k_dir * t;
            if internal {
                f - (r_spec(t) - 0.5 * minor)
            } else {
                r_spec(t) - f
            }
        };
        let mut cur = solid.clone();
        let mut cone = cone;
        // Profil d'impression (lot K2) : la crête de la vis descend, celle de l'écrou
        // monte de c / sin β ; une face restée au nominal (arbre existant) ou au diamètre
        // de taraudage (trou existant) est d'abord tournée ou alésée à ce niveau, sinon
        // les flancs écartés du jeu se rejoignent au-dessus de la face (« gorge aussi
        // large que le pas »).
        let raise = print_raise(spec, plan.mode, plan.clearance);
        // Sommet arrondi (Whitworth) : la troncature s'ajoute au relèvement, la crête
        // décalée garde son arrondi sous la face.
        let shrink = trunc + raise;
        let slack = if raise > 0.0 { 0.004 * p } else { 1e-9 };
        if cone.is_none() && shrink > 0.0 && crest_gap(t0).min(crest_gap(t1)) < shrink - slack {
            cur = self.cone_cut(&cur, plan, spec, internal, gauge_t, shrink, feature)?;
            cone = Some(shrink);
        }
        // Rayon de la face au point t (après le cône ou la troncature éventuels).
        let r_face = |t: f64| match cone {
            Some(sh) if internal => r_spec(t) - 0.5 * minor + sh,
            Some(sh) => r_spec(t) - sh,
            None => plan.r_start + plan.k_dir * t,
        };
        let margin = 0.05 * p;
        let outer = if internal {
            (r_face(t0) - r_spec(t0)).min(r_face(t1) - r_spec(t1)) - margin
        } else {
            (r_face(t0) - r_spec(t0)).max(r_face(t1) - r_spec(t1)) + margin
        };
        if internal && hole_too_wide(outer + margin, spec, raise) {
            return Err(format!(
                "the hole (Ø{}) is too wide for a modelled {}: model it at the tap drill \
                 diameter (Ø{})",
                fmt_num(2.0 * r_face(t0)),
                spec.row_name(),
                fmt_num(spec.tap_drill_mm)
            ));
        }
        let extra = extra_half_width(spec, internal, class, plan.mode, plan.clearance)?;
        let mut pts = groove(spec, internal, extra, outer, chord)?;
        // Aucun sommet du profil sur la face elle-même : une arête hélicoïdale posée
        // sur les arêtes des facettes est un cas dégénéré du booléen (écart ≤ 2 µm).
        let gap = 2e-3;
        for f in [r_face(t0) - r_spec(t0), r_face(t1) - r_spec(t1)] {
            for q in &mut pts {
                if (q.1 - f).abs() < gap {
                    q.1 = if q.1 >= f { f + gap } else { f - gap };
                }
            }
        }
        let profile: Vec<ProfilePoint> = pts
            .iter()
            .map(|&(dz, dr, part)| ProfilePoint { dz, dr, part })
            .collect();
        let depth = pts.iter().map(|q| q.1).fold(f64::INFINITY, f64::min);
        let height = pts.iter().map(|q| q.1).fold(f64::NEG_INFINITY, f64::max);
        let taper = match spec.taper {
            Some(tp) => {
                if internal {
                    -0.5 * tp.ratio
                } else {
                    0.5 * tp.ratio
                }
            }
            None => 0.0,
        };
        // Départ hors matière d'un pas si le filet commence à l'extrémité.
        let z_start = if plan.offset <= 1e-9 { -p } else { t0 };
        let runout = (plan.runout > 0.0).then(|| {
            let shift = if internal {
                -(height - outer) - margin
            } else {
                -depth + margin
            };
            (t1 - plan.runout, shift)
        });
        // Départ de l'hélice décalé d'une fraction irrationnelle de pas angulaire : les
        // sommets de l'outil ne tombent pas sur les arêtes des facettes de la face
        // (même tolérance de corde, donc souvent même découpage), cas dégénéré du
        // booléen.
        let x0 = plan
            .dir
            .any_orthogonal()
            .normalized()
            .ok_or("degenerate axis")?;
        let y0 = plan.dir.cross(x0);
        let per_turn = kernel_mesh::segments_per_turn(r_spec(0.0), chord, 24);
        let reaches_end = plan.far_free && t1 >= plan.face_length - 1e-6 && plan.runout <= 0.0;
        // Gorge de dégagement (lot K2) : le filet vient mourir dans le fond de la gorge,
        // déjà creusée ; l'extrémité de l'outil y est dans le vide.
        let relief_end = plan.relief.map(|rp| {
            let face_r = plan.r_start + plan.k_dir * rp.t_start;
            let a = relief_flank_length(face_r, rp.dims.diameter);
            let depth = (face_r - 0.5 * rp.dims.diameter).abs();
            let fillet = if rp.open_end {
                0.0
            } else {
                rp.dims.radius.clamp(0.0, depth)
            };
            let bottom = (rp.dims.width - a - fillet).max(0.0);
            rp.t_start + a + (0.5 * p).min(0.5 * bottom)
        });
        let sweep_at = |phase: f64, over: f64, fine: f64| HelicalSweep {
            feature: feature.to_string(),
            origin: plan.start,
            axis: plan.dir,
            x_dir: {
                let phi = phase * std::f64::consts::TAU / f64::from(per_turn);
                x0 * phi.cos() + y0 * phi.sin()
            },
            // Départ (et fin, si le filet atteint une extrémité libre) hors matière
            // d'environ un pas.
            z_start: if z_start < 0.0 { -over * p } else { z_start },
            z_end: match relief_end {
                Some(z) => z,
                None if reaches_end => t1 + over * p,
                None => t1,
            },
            pitch: p,
            starts: plan.starts,
            left_hand: plan.hand == Hand::Left,
            radius: r_spec(0.0),
            taper,
            profile: profile.clone(),
            runout,
            chord_tolerance: chord * fine,
            min_segments_per_turn: 24,
        };
        if plan.chamfer > 0.0 {
            // Chanfrein à l'extrémité de la face (lot K2 : aussi après un décalage du
            // départ) ; rayon de la face tronquée quand la troncature couvre l'extrémité.
            let m = 0.05 * p + 0.1;
            let r0 = if cone.is_some() && t0 - m <= 0.0 {
                r_face(0.0)
            } else {
                plan.r_start
            };
            cur = self.entry_chamfer(&cur, plan, r0, internal, feature)?;
        }
        // Le booléen BSP (à epsilon) échoue parfois sur des contacts presque
        // dégénérés : nouvel essai avec un autre décalage angulaire de l'hélice
        // (suite fixe : le résultat reste déterministe).
        let mut last_err = String::new();
        let mut result = None;
        for (phase, over, fine) in [
            (0.381_966, 1.0, 1.0),
            (0.763_932, 1.236, 1.0),
            (0.145_898, 0.854, 0.618),
            (0.527_864, 1.618, 0.809),
            (0.909_830, 1.382, 0.5),
        ] {
            let tool = helical_sweep(&sweep_at(phase, over, fine)).map_err(kernel_error)?;
            match self
                .kernel
                .boolean(&cur, &tool, BooleanKind::Difference, feature)
            {
                Ok(r) => {
                    result = Some(r);
                    break;
                }
                Err(KernelError::EmptyResult) => {
                    return Err("the thread removes the whole body".to_string());
                }
                Err(e) => last_err = kernel_error(e),
            }
        }
        let r = result.ok_or(last_err)?;
        let cur = unwrap_names(&r.shape, feature)?;
        // La partie filetée de la face d'origine devient le sommet du filet.
        let mut mesh = cur.mesh().clone();
        let crest = TopoId::new(
            feature,
            FaceRole::Thread {
                part: ThreadPart::Crest,
            },
        );
        let crest_id = match mesh.faces.iter().position(|f| *f == crest) {
            Some(i) => i as u32,
            None => {
                mesh.faces.push(crest.clone());
                (mesh.faces.len() - 1) as u32
            }
        };
        let olds: Vec<u32> = plan
            .face_ids
            .iter()
            .filter_map(|id| mesh.faces.iter().position(|f| f == id).map(|i| i as u32))
            .collect();
        for t in 0..mesh.triangles.len() {
            if !olds.contains(&mesh.face_ids[t]) {
                continue;
            }
            let [a, b, c] = mesh.triangle(t);
            let cen = Point3::new(
                (a.x + b.x + c.x) / 3.0,
                (a.y + b.y + c.y) / 3.0,
                (a.z + b.z + c.z) / 3.0,
            );
            let s = (cen - plan.start).dot(plan.dir);
            if s >= t0 - 1e-6 && s <= t1 + 1e-6 {
                mesh.face_ids[t] = crest_id;
            }
        }
        compact_faces(&mut mesh);
        MeshSolid::from_mesh(mesh).map_err(kernel_error)
    }
}
