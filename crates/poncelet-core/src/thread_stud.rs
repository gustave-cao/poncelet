//! Threaded stud of a male thread made at a point or on a planar face (lot I4 of
//! doc 19, R-1853).
//!
//! Conception (français) : ADR-0025. Un filetage mâle « depuis un point » crée une tige
//! filetée : la fonction `design.thread` porte alors `stud_length` (longueur de la tige,
//! hors de la face), sa face d'appui plane (`face`) et la position de la tige sur cette
//! face (`positions` `[[u, v]]` dans le repère de la face, ou `sketch` + `sketch_points`
//! d'un point d'esquisse : la tige suit l'esquisse). La tige est une révolution unie au
//! corps : cylindre au diamètre nominal du filetage, chanfrein d'entrée facultatif
//! (`chamfer`) au bout, gorge de dégagement facultative (`stud_relief`, largeur) au pied,
//! où le filet vient mourir. Le filetage se fait ensuite sur le cylindre, du bout vers le
//! pied, en cosmétique ou modélisé, comme sur une face d'arbre.
//!
//! Faces : boucle `STUD_LOOP` (`Filetage1/rev[91:k]`) ; `k` = 1 pied noyé dans le corps,
//! 2 fond de gorge, 3 épaulement de gorge, 4 cylindre fileté, 5 chanfrein, 6 bout,
//! 7 axe.
//!
//! Lot J3 du doc 19 (FIL4-1) : une tige posée « au centre d'une face plane » porte
//! `at_centre = true` ; sa position est le **centre de gravité de la surface** de la
//! face (barycentre des triangles pondérés par leur aire), recalculé à chaque
//! reconstruction, et non l'origine du repère de la face (projection de l'origine du
//! monde, qui tombait au coin de la pièce). Le pied de toute tige est contrôlé : un
//! disque hors de la face (sur un trou, au-delà d'un bord) est refusé
//! (`thread.stud_off_face`), un disque en partie hors de la face donne l'avertissement
//! `stud_overhang` du contrôle des filetages.

use crate::bodyops::unwrap_names;
use crate::cache::{BuiltShape, StableHasher};
use crate::feature::{Engine, kernel_error, quantity_prop};
use crate::placement::{Frame, face_frame};
use crate::thread_feature::FaceGeom;
use crate::threads::ThreadSpec;
use gustave_document::{EvalContext, Fault, Object, ObjectId};
use gustave_geom::{Curve2, Line2};
use gustave_math::{Point2, Tolerance};
use gustave_units::Dimension;
use kernel_api::gustave_math::{Point3, Transform3, Vec3};
use kernel_api::{
    Axis, BooleanKind, FaceRole, Kernel, Profile, ProfileLoop, ProfileSegment, RevolveParams,
    TopoId,
};
use kernel_mesh::MeshSolid;

/// Loop tag of the revolved stud: its faces are named `Thread1/rev[91:k]`.
pub const STUD_LOOP: u32 = 91;
/// Segment tag of the threaded cylinder of the stud.
pub const STUD_CYLINDER: u32 = 4;

/// `true` when `face` is a planar face (not a cylinder or a cone) of the current
/// version of body `body` (any body holding the face when `body` is empty or unknown),
/// read from the shape cache: a male thread grows a stud from its centre (R-1853).
/// `false` when the shape is not computed yet.
pub fn is_planar_face(doc: &gustave_document::Document, face: &str, body: &str) -> bool {
    let Ok(id) = crate::body::parse_topo_id(face) else {
        return false;
    };
    let shapes: Vec<std::sync::Arc<crate::BuiltShape>> = crate::body::bodies(doc)
        .into_iter()
        .filter(|b| body.is_empty() || b.name == body || b.tip == body)
        .filter_map(|b| {
            let tip = b.tip_id()?;
            let key = match doc.outputs(tip)?.get("shape_key")? {
                gustave_document::Value::Text(k) => crate::key_from_text(k)?,
                _ => return None,
            };
            crate::ShapeCache::global().get(tip, key)
        })
        .collect();
    shapes.iter().any(|shape| {
        shape.solid.mesh().faces.contains(&id)
            && crate::placement::planar_faces(shape, std::slice::from_ref(&id)).is_ok()
            && crate::thread_feature::analyse_face(shape, std::slice::from_ref(&id)).is_err()
    })
}

/// How the foot of a stud sits on its support face (lot J3, FIL4-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudSupport {
    /// The whole foot disc lies on the face.
    Full,
    /// Part of the foot disc overhangs the face (warning `stud_overhang`).
    Partial,
    /// The foot disc is off the face (over a hole, beyond an edge): refused.
    Off,
}

/// Smallest signed distance of `p` to the edges of triangle `a b d` (positive inside),
/// in the plane of normal `n`; `None` for a degenerate triangle.
fn triangle_margin(a: Point3, b: Point3, d: Point3, n: Vec3, p: Point3) -> Option<f64> {
    let tri = (b - a).cross(d - a);
    if tri.length() < 1e-12 {
        return None;
    }
    let sign = if tri.dot(n) >= 0.0 { 1.0 } else { -1.0 };
    let mut m = f64::INFINITY;
    for (u, v) in [(a, b), (b, d), (d, a)] {
        let e = v - u;
        let len = e.length();
        if len < 1e-12 {
            return None;
        }
        m = m.min(sign * e.cross(p - u).dot(n) / len);
    }
    Some(m)
}

/// Support of a foot disc (`centre`, `radius`, in the plane of normal `normal` and axes
/// `x`, `y`) on the faces `ids` of `shape`: 24 points of its rim (at 98 % of the radius:
/// a stud as wide as its face stays supported) and its centre, each inside a triangle
/// of the faces or not.
pub(crate) fn foot_support(
    shape: &BuiltShape,
    ids: &[TopoId],
    centre: Point3,
    frame: (Vec3, Vec3, Vec3),
    radius: f64,
) -> StudSupport {
    let (x, y, normal) = frame;
    let mesh = shape.solid.mesh();
    let idx: Vec<u32> = ids
        .iter()
        .filter_map(|id| mesh.faces.iter().position(|f| f == id).map(|i| i as u32))
        .collect();
    let tris: Vec<[Point3; 3]> = mesh
        .face_ids
        .iter()
        .enumerate()
        .filter(|(_, f)| idx.contains(f))
        .map(|(t, _)| mesh.triangle(t))
        .collect();
    let on_face = |p: Point3| {
        tris.iter()
            .any(|[a, b, d]| triangle_margin(*a, *b, *d, normal, p).is_some_and(|m| m >= -1e-6))
    };
    let mut samples = vec![centre];
    for k in 0..24 {
        let a = std::f64::consts::TAU * f64::from(k) / 24.0;
        samples.push(centre + (x * a.cos() + y * a.sin()) * (0.98 * radius));
    }
    let inside = samples.iter().filter(|p| on_face(**p)).count();
    if inside == samples.len() {
        StudSupport::Full
    } else if inside == 0 {
        StudSupport::Off
    } else {
        StudSupport::Partial
    }
}

/// Centre of a stud placed at the centre of the planar face `face` of the body `body`
/// (area centroid, lot J3, FIL4-1) and the support of its foot of radius `radius`, read
/// from the shape cache; `None` when the face is not a planar face of a computed shape.
pub fn centre_support(
    doc: &gustave_document::Document,
    face: &str,
    body: &str,
    radius: f64,
) -> Option<(Point3, StudSupport)> {
    let id = crate::body::parse_topo_id(face).ok()?;
    crate::body::bodies(doc)
        .into_iter()
        .filter(|b| body.is_empty() || b.name == body || b.tip == body)
        .filter_map(|b| {
            let tip = b.tip_id()?;
            let key = match doc.outputs(tip)?.get("shape_key")? {
                gustave_document::Value::Text(k) => crate::key_from_text(k)?,
                _ => return None,
            };
            crate::ShapeCache::global().get(tip, key)
        })
        .find(|shape| shape.solid.mesh().faces.contains(&id))
        .and_then(|shape| {
            let ids = std::slice::from_ref(&id);
            let (c, n) = crate::placement::planar_faces(&shape, ids).ok()?;
            let f = Frame::canonical(c, n)?;
            Some((
                c,
                foot_support(&shape, ids, c, (f.x, f.y, f.normal), radius),
            ))
        })
}

/// A stud resolved from the properties of a thread feature.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Stud {
    /// Centre of the foot of the stud, on the support face.
    pub(crate) centre: Point3,
    /// Outward normal of the support face (axis of the stud, foot to tip).
    pub(crate) normal: Vec3,
    /// A unit vector of the face plane (start of the revolution).
    pub(crate) radial: Vec3,
    /// Radius of the cylinder (mm).
    pub(crate) radius: f64,
    /// Length out of the face (mm).
    pub(crate) length: f64,
    /// Entry chamfer at the tip (axial = radial, mm; 0: none).
    pub(crate) chamfer: f64,
    /// Width of the relief groove at the foot (mm; 0: none).
    pub(crate) relief: f64,
    /// Radius of the bottom of the relief groove (mm).
    pub(crate) relief_radius: f64,
    /// Depth of the foot sunk into the body (union overlap, mm).
    pub(crate) embed: f64,
    /// How the foot sits on the support face (never [`StudSupport::Off`]: refused).
    pub(crate) support: StudSupport,
}

impl Stud {
    /// Reads the stud of `o` (`stud_length` present), `None` otherwise; `spec` gives the
    /// diameter (nominal; for a taper thread, its largest diameter on the stud), `base`
    /// is the shape of the body before the feature.
    pub(crate) fn of(
        engine: &Engine,
        ctx: &EvalContext<'_>,
        o: &Object,
        spec: &ThreadSpec,
        base: &BuiltShape,
        target: ObjectId,
        depth: usize,
    ) -> Result<Option<Stud>, Fault> {
        let Some(length) = quantity_prop(ctx, o, "stud_length", Dimension::LENGTH, "20 mm", true)?
        else {
            return Ok(None);
        };
        if length <= 1e-6 {
            return Err(
                Fault::new(crate::codes::NOT_POSITIVE, "`stud_length` must be positive")
                    .with("key", "stud_length"),
            );
        }
        let frame: Frame = face_frame(engine, ctx, o, "face", target, depth)?;
        // Faces d'appui (la sélection résolue) : centre de gravité et contrôle du pied.
        let sels = crate::placement::selections_at(o, "face")?;
        let face_ids: Vec<TopoId> = crate::placement::resolve_faces(base, &sels)
            .map_err(|e| e.fault(&o.name, Some("face")))?
            .into_iter()
            .flatten()
            .collect();
        let at_centre = crate::feature::bool_prop(o, "at_centre")?;
        let centre = if at_centre {
            // Centre de gravité de la surface, projeté sur le plan du repère.
            let (c, _) = crate::placement::planar_faces(base, &face_ids)?;
            c - frame.normal * (c - frame.origin).dot(frame.normal)
        } else {
            let positions = crate::bodyops::hole_positions(ctx, o, &frame)?;
            let p = positions
                .first()
                .copied()
                .ok_or("a stud needs one position")?;
            frame.origin + frame.x * p.x + frame.y * p.y
        };
        let major = match spec.taper {
            // Tige d'un filetage conique : au plus grand diamètre du cône sur la tige.
            Some(tp) => tp.gauge_major_mm + (length - tp.gauge_length_mm).max(0.0) * tp.ratio,
            None => spec.major_mm,
        };
        // Profil d'impression : la tige est le filet décalé du jeu (flancs et sommet),
        // son sommet descend de jeu / sin(β) pour garder sa largeur (lot I4, R-1857).
        let print = crate::threads::geometry::ProfileMode::parse(
            &crate::feature::text_prop(o, "profile")?.unwrap_or_default(),
        )? == crate::threads::geometry::ProfileMode::Print;
        let clearance = if print {
            quantity_prop(ctx, o, "clearance", Dimension::LENGTH, "0.1 mm", true)?
                .unwrap_or(0.1)
                .max(0.0)
        } else {
            0.0
        };
        let beta = (0.5 * spec.angle_deg()).to_radians();
        let radius = 0.5 * major - clearance / beta.sin().max(1e-3);
        let chamfer =
            quantity_prop(ctx, o, "chamfer", Dimension::LENGTH, "1 mm", true)?.unwrap_or(0.0);
        let relief =
            quantity_prop(ctx, o, "stud_relief", Dimension::LENGTH, "2 mm", true)?.unwrap_or(0.0);
        if chamfer < 0.0 || relief < 0.0 {
            return Err("`chamfer` and `stud_relief` must not be negative".into());
        }
        if chamfer >= 0.9 * radius || chamfer + relief >= length - 1e-3 {
            return Err(format!(
                "the stud ({} mm long, Ø{}) has no room for its chamfer and relief",
                crate::threads::fmt_num(length),
                crate::threads::fmt_num(2.0 * radius)
            )
            .into());
        }
        // Fond de gorge : sous le diamètre mineur, le filet y débouche entièrement.
        let relief_radius =
            (radius - 0.5 * spec.major_to_minor() - 0.05 * spec.pitch_mm).max(0.3 * radius);
        // Pied de la tige sur la face (lot J3, FIL4-1) : hors de la matière, refusé.
        let support = foot_support(
            base,
            &face_ids,
            centre,
            (frame.x, frame.y, frame.normal),
            radius,
        );
        if support == StudSupport::Off {
            return Err(Fault::new(
                crate::codes::THREAD_STUD_OFF_FACE,
                format!(
                    "the stud (Ø{} mm) {} lies off its face (over a hole or beyond an edge): \
                     place it at a sketch point on the face",
                    crate::threads::fmt_num(crate::threads::family::round_to(2.0 * radius, 3)),
                    if at_centre {
                        "at the centre of the face"
                    } else {
                        "at its point"
                    }
                ),
            )
            .with("feature", o.name.as_str())
            .with("at", if at_centre { "centre" } else { "point" })
            .with(
                "diameter_mm",
                crate::threads::family::round_to(2.0 * radius, 3),
            ));
        }
        Ok(Some(Stud {
            centre,
            normal: frame.normal,
            radial: frame.x,
            radius,
            length,
            chamfer,
            relief,
            relief_radius,
            embed: (0.1 * radius).clamp(0.05, 0.5),
            support,
        }))
    }

    /// Name of the threaded cylinder of the stud of feature `feature`.
    pub(crate) fn face_id(feature: &str) -> TopoId {
        TopoId::new(
            feature,
            FaceRole::Revolved {
                loop_index: STUD_LOOP,
                segment_index: STUD_CYLINDER,
            },
        )
    }

    /// The threaded cylinder as an analysed face: axis along the normal, from the top of
    /// the relief to the start of the chamfer.
    pub(crate) fn geom(&self) -> FaceGeom {
        FaceGeom {
            origin: self.centre,
            axis: self.normal,
            r0: self.radius,
            k: 0.0,
            s_min: self.relief,
            s_max: self.length - self.chamfer,
            internal: false,
            fit_error: 0.0,
        }
    }

    /// Feeds the cache key.
    pub(crate) fn hash(&self, h: &mut StableHasher) {
        h.str("stud")
            .f64(self.centre.x)
            .f64(self.centre.y)
            .f64(self.centre.z)
            .f64(self.normal.x)
            .f64(self.normal.y)
            .f64(self.normal.z)
            .f64(self.radial.x)
            .f64(self.radial.y)
            .f64(self.radial.z)
            .f64(self.radius)
            .f64(self.length)
            .f64(self.chamfer)
            .f64(self.relief)
            .f64(self.relief_radius)
            .f64(self.embed);
    }

    /// Half section `(r, t)` of the stud and the tag of each segment (from a point to
    /// the next one).
    fn section(&self) -> Vec<(Point2, u32)> {
        let (r, l, c, w) = (self.radius, self.length, self.chamfer, self.relief);
        let foot = if w > 0.0 { self.relief_radius } else { r };
        let mut sec = vec![(Point2::new(0.0, -self.embed), 1)];
        sec.push((Point2::new(foot, -self.embed), if w > 0.0 { 2 } else { 4 }));
        if w > 0.0 {
            sec.push((Point2::new(foot, w), 3));
            sec.push((Point2::new(r, w), STUD_CYLINDER));
        }
        if c > 0.0 {
            sec.push((Point2::new(r, l - c), 5));
            sec.push((Point2::new(r - c, l), 6));
        } else {
            sec.push((Point2::new(r, l), 6));
        }
        sec.push((Point2::new(0.0, l), 7));
        sec
    }

    /// Joins the stud to `solid`.
    pub(crate) fn join(
        &self,
        engine: &Engine,
        solid: &MeshSolid,
        feature: &str,
    ) -> Result<MeshSolid, String> {
        let frame = Transform3::from_frame(self.centre, self.radial, self.normal)
            .ok_or("degenerate stud frame")?;
        let sec = self.section();
        let n = sec.len();
        let segs: Vec<ProfileSegment> = (0..n)
            .map(|i| {
                let (a, tag) = sec[i];
                let (b, _) = sec[(i + 1) % n];
                ProfileSegment::new(Curve2::Line(Line2 { start: a, end: b }), tag)
            })
            .collect();
        let tol = Tolerance {
            linear: 1e-7,
            ..Tolerance::default()
        };
        let profile = Profile::new(frame, ProfileLoop::new(segs, STUD_LOOP), Vec::new(), &tol)
            .map_err(kernel_error)?;
        let op = engine
            .kernel
            .revolve(
                &profile,
                &RevolveParams {
                    feature: feature.to_string(),
                    axis: Axis::new(self.centre, self.normal),
                    angle: std::f64::consts::TAU,
                },
            )
            .map_err(kernel_error)?;
        let r = engine
            .kernel
            .boolean(solid, &op.shape, BooleanKind::Union, feature)
            .map_err(kernel_error)?;
        unwrap_names(&r.shape, feature)
    }
}
