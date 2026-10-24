//! From solved sketches to kernel profiles.
//!
//! Non-construction lines, arcs and circles of a solved [`Sketch`] become
//! [`gustave_geom::Curve2`]s; closed loops are detected, nested (even depth = outer
//! loop, odd depth = hole) and validated as [`Profile`]s. Segment tags are the sketch
//! **entity ids** and a loop's tag is its smallest entity id, so the persistent face
//! names of the features (`Extrude1/side[2:5]`) survive any dimension change of the
//! sketch. Problems are reported in words with a location in sketch coordinates.

use crate::codes;
use gustave_document::Fault;
use gustave_geom::{Arc2, Circle2, Curve2, Line2};
use gustave_math::{BBox2, Point2, Point3, Tolerance, Transform3, Vec3};
use gustave_sketch::{ArcId, CircleId, EntityKind, LineId, Sketch};
use kernel_api::{
    LoopPolygon, Profile, ProfileLoop, detect_loops, point_in_polygon, segments_intersect,
};
use serde::Serialize;
use std::fmt;
use std::str::FromStr;

/// Linear tolerance used to match sketch end points (mm).
pub const PROFILE_TOLERANCE: f64 = 1e-5;

fn tolerance() -> Tolerance {
    Tolerance {
        linear: PROFILE_TOLERANCE,
        ..Tolerance::default()
    }
}

/// Placement of a sketch in the part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, schemars::JsonSchema)]
pub enum SketchPlane {
    /// Sketch X → world X, sketch Y → world Y, normal +Z (default).
    #[default]
    XY,
    /// Sketch X → world X, sketch Y → world Z, normal −Y.
    XZ,
    /// Sketch X → world Y, sketch Y → world Z, normal +X.
    YZ,
}

impl FromStr for SketchPlane {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_uppercase().as_str() {
            "XY" | "" => Ok(SketchPlane::XY),
            "XZ" => Ok(SketchPlane::XZ),
            "YZ" => Ok(SketchPlane::YZ),
            other => Err(format!(
                "unknown sketch plane `{other}` (expected XY, XZ or YZ)"
            )),
        }
    }
}

impl fmt::Display for SketchPlane {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SketchPlane::XY => "XY",
            SketchPlane::XZ => "XZ",
            SketchPlane::YZ => "YZ",
        })
    }
}

impl SketchPlane {
    /// World axes `(x, y)` of the sketch axes.
    pub fn axes(self) -> (Vec3, Vec3) {
        match self {
            SketchPlane::XY => (Vec3::X, Vec3::Y),
            SketchPlane::XZ => (Vec3::X, Vec3::Z),
            SketchPlane::YZ => (Vec3::Y, Vec3::Z),
        }
    }

    /// Unit normal (sketch X × sketch Y).
    pub fn normal(self) -> Vec3 {
        let (x, y) = self.axes();
        x.cross(y)
    }

    /// Sketch-plane frame (local → world), moved by `offset` along the normal.
    pub fn frame(self, offset: f64) -> Transform3 {
        let (x, y) = self.axes();
        let n = self.normal();
        let o = Point3::new(n.x * offset, n.y * offset, n.z * offset);
        Transform3::from_frame(o, x, y).unwrap_or(Transform3::IDENTITY)
    }
}

/// Profile curves of a sketch with the entity id of each curve.
#[derive(Debug, Clone, Default)]
pub struct SketchCurves {
    /// Curves (sketch coordinates, mm).
    pub curves: Vec<Curve2>,
    /// Entity id of each curve.
    pub entities: Vec<u32>,
    /// Entity kind name of each curve (`line`, `arc`, `circle`).
    pub kinds: Vec<&'static str>,
}

/// Grid on which sketch coordinates are snapped before building solids (mm).
///
/// The solver leaves round-off noise of a few ulps that depends on its starting point;
/// snapping makes the solids — and their `shape_key` — bit-identical whenever the
/// geometry is the same within a nanometre (e.g. after saving and reloading).
pub const SNAP: f64 = 1e-9;

fn snap(v: f64) -> f64 {
    let r = (v / SNAP).round() * SNAP;
    if r == 0.0 { 0.0 } else { r }
}

fn snap_point(p: Point2) -> Point2 {
    Point2::new(snap(p.x), snap(p.y))
}

/// Extracts the non-construction lines, arcs and circles of a solved sketch, with
/// coordinates snapped to [`SNAP`].
pub fn sketch_curves(sketch: &Sketch) -> Result<SketchCurves, String> {
    let mut out = SketchCurves::default();
    for (id, e) in sketch.entities() {
        if e.construction {
            continue;
        }
        let err = |m: gustave_sketch::SketchError| format!("entity E{}: {m}", id.0);
        let curve = match e.kind {
            EntityKind::Point { .. } => continue,
            EntityKind::Line { .. } => {
                let (start, end) = sketch.line(LineId(id)).map_err(err)?;
                Curve2::Line(Line2 {
                    start: snap_point(start),
                    end: snap_point(end),
                })
            }
            EntityKind::Circle { .. } => {
                let (center, radius) = sketch.circle(CircleId(id)).map_err(err)?;
                Curve2::Circle(Circle2 {
                    center: snap_point(center),
                    radius: snap(radius),
                })
            }
            EntityKind::Arc { .. } => {
                let g = sketch.arc(ArcId(id)).map_err(err)?;
                let (c, a, b) = (snap_point(g.center), snap_point(g.start), snap_point(g.end));
                let start_angle = (a - c).angle();
                let mut sweep = (b - c).angle() - start_angle;
                while sweep <= 0.0 {
                    sweep += std::f64::consts::TAU;
                }
                Curve2::Arc(Arc2 {
                    center: c,
                    radius: c.distance(a),
                    start_angle,
                    end_angle: start_angle + sweep,
                })
            }
        };
        out.curves.push(curve);
        out.entities.push(id.0);
        out.kinds.push(e.kind_name());
    }
    Ok(out)
}

/// Snapped end points of a sketch line (used for revolution axes).
pub(crate) fn snapped_line(sketch: &Sketch, id: LineId) -> Result<(Point2, Point2), String> {
    let (a, b) = sketch.line(id).map_err(|e| e.to_string())?;
    Ok((snap_point(a), snap_point(b)))
}

/// Summary of one profile (for diagnostics).
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct ProfileSummary {
    /// Entity ids of the outer loop.
    pub outer: Vec<u32>,
    /// Entity ids of each hole loop.
    pub holes: Vec<Vec<u32>>,
    /// Area (mm²).
    pub area: f64,
}

/// Result of analysing a sketch as a profile.
#[derive(Debug, Clone, Default)]
pub struct Diagnosis {
    /// Valid profiles (one per outer loop).
    pub profiles: Vec<Profile>,
    /// Problems (empty when the sketch makes valid profiles): codes `profile.*` of
    /// [`crate::codes`] with their parameters, and an English message.
    pub issues: Vec<Fault>,
}

impl Diagnosis {
    /// Summaries of the profiles.
    pub fn summaries(&self) -> Vec<ProfileSummary> {
        self.profiles
            .iter()
            .map(|p| ProfileSummary {
                outer: p.outer().segments.iter().map(|s| s.tag).collect(),
                holes: p
                    .holes()
                    .iter()
                    .map(|h| h.segments.iter().map(|s| s.tag).collect())
                    .collect(),
                area: p.area(),
            })
            .collect()
    }
}

fn fmt_point(p: Point2) -> String {
    format!("({:.1}, {:.1}) mm", p.x, p.y)
}

/// Analyses a solved sketch: builds every profile it defines and lists every problem
/// (open loops with their location, branching points, degenerate or intersecting
/// loops).
pub fn diagnose(sketch: &Sketch, frame: Transform3) -> Diagnosis {
    match sketch_curves(sketch) {
        Ok(sc) => diagnose_curves(&sc, frame),
        Err(e) => Diagnosis {
            profiles: Vec::new(),
            issues: vec![Fault::new(codes::PROFILE_BAD_ENTITY, e)],
        },
    }
}

/// Same as [`diagnose`], from already extracted curves.
///
/// When the curves cross or branch but bound closed regions (R-902), the issues caused
/// by the crossings (ends on another curve, branching points) give way to one
/// [`codes::PROFILE_REGIONS_AVAILABLE`] issue naming the regions to choose from.
pub fn diagnose_curves(sc: &SketchCurves, frame: Transform3) -> Diagnosis {
    let mut d = diagnose_curves_raw(sc, frame);
    crate::regions::refine_issues(sc, &mut d.issues);
    d
}

fn diagnose_curves_raw(sc: &SketchCurves, frame: Transform3) -> Diagnosis {
    let mut d = Diagnosis::default();
    if sc.curves.is_empty() {
        d.issues.push(Fault::new(
            codes::PROFILE_EMPTY,
            "the sketch has no profile geometry (only points or construction entities)",
        ));
        return d;
    }
    let tol = PROFILE_TOLERANCE;
    let det = detect_loops(&sc.curves, tol);
    if !det.unused.is_empty() {
        d.issues.extend(explain_unused(sc, &det.unused, tol));
    }
    if det.loops.is_empty() {
        if d.issues.is_empty() {
            d.issues.push(no_loop());
        }
        return d;
    }
    // Rename segments and loops after the sketch entities (persistent naming).
    let loops: Vec<ProfileLoop> = det
        .loops
        .into_iter()
        .map(|mut l| {
            for s in &mut l.segments {
                s.tag = sc.entities.get(s.tag as usize).copied().unwrap_or(s.tag);
            }
            l.tag = l.segments.iter().map(|s| s.tag).min().unwrap_or(l.tag);
            l
        })
        .collect();
    let chord = {
        let b = loops.iter().fold(BBox2::EMPTY, |b, l| b.union(l.bbox()));
        let diag = if b.is_empty() {
            1.0
        } else {
            (b.max - b.min).length()
        };
        (diag * 1e-4).max(tol * 10.0)
    };
    let polys: Vec<LoopPolygon> = loops.iter().map(|l| l.polygon(chord)).collect();
    // Contours qui se croisent ou se chevauchent (R-004) : l'imbrication ci-dessous ne
    // teste qu'un point sonde, et deux contours extérieurs sécants donneraient deux
    // solides qui s'interpénètrent (volume compté deux fois). On refuse tout le profil.
    let crossings = crossing_loops(&polys);
    if !crossings.is_empty() {
        for (a, b) in crossings {
            d.issues.push(
                Fault::new(
                    codes::PROFILE_CROSSING,
                    format!(
                        "closed contours {} and {} cross or overlap each other; separate \
                         them, or redraw them as a single contour",
                        loop_label(&loops[a]),
                        loop_label(&loops[b])
                    ),
                )
                .with("loops", vec![loop_ids(&loops[a]), loop_ids(&loops[b])]),
            );
        }
        return d;
    }
    let areas: Vec<f64> = polys.iter().map(|p| p.signed_area().abs()).collect();
    let mut order: Vec<usize> = (0..polys.len()).collect();
    order.sort_by(|&a, &b| {
        areas[b]
            .total_cmp(&areas[a])
            .then(loops[a].tag.cmp(&loops[b].tag))
    });
    let mut parent: Vec<Option<usize>> = vec![None; polys.len()];
    let mut depth = vec![0usize; polys.len()];
    for (k, &i) in order.iter().enumerate() {
        let Some(&probe) = polys[i].points.first() else {
            continue;
        };
        let mut best: Option<usize> = None;
        for &j in &order[..k] {
            if point_in_polygon(probe, &polys[j].points) && best.is_none_or(|b| areas[j] < areas[b])
            {
                best = Some(j);
            }
        }
        parent[i] = best;
        depth[i] = best.map_or(0, |b| depth[b] + 1);
    }
    for &i in &order {
        if !depth[i].is_multiple_of(2) {
            continue;
        }
        let holes: Vec<ProfileLoop> = order
            .iter()
            .filter(|&&j| parent[j] == Some(i))
            .map(|&j| loops[j].clone())
            .collect();
        match Profile::new(frame, loops[i].clone(), holes, &tolerance()) {
            Ok(p) => d.profiles.push(p),
            Err(e) => d.issues.push(Fault::new(
                codes::PROFILE_INVALID_LOOP,
                format!("{e} (loop and segment numbers are sketch entity ids)"),
            )),
        }
    }
    d
}

/// Sorted entity ids of a loop.
fn loop_ids(l: &ProfileLoop) -> Vec<u32> {
    let mut ids: Vec<u32> = l.segments.iter().map(|s| s.tag).collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// Entity ids of a loop, for messages (`E2, E5, E8, E11`).
fn loop_label(l: &ProfileLoop) -> String {
    let names: Vec<String> = loop_ids(l).iter().map(|i| format!("E{i}")).collect();
    format!("({})", names.join(", "))
}

/// [`codes::PROFILE_NO_LOOP`] issue.
fn no_loop() -> Fault {
    Fault::new(codes::PROFILE_NO_LOOP, "no closed loop found in the sketch")
}

/// Pairs of distinct loops whose polygons touch, cross or overlap (sorted, each pair
/// once). Self-intersections are left to [`Profile::new`].
fn crossing_loops(polys: &[LoopPolygon]) -> Vec<(usize, usize)> {
    let boxes: Vec<BBox2> = polys
        .iter()
        .map(|p| BBox2::from_points(p.points.iter().copied()))
        .collect();
    let mut out = Vec::new();
    for i in 0..polys.len() {
        for j in i + 1..polys.len() {
            if !boxes[i].intersects(&boxes[j]) {
                continue;
            }
            if polygons_touch(&polys[i].points, &polys[j].points) {
                out.push((i, j));
            }
        }
    }
    out
}

/// `true` when an edge of `a` touches or crosses an edge of `b`.
fn polygons_touch(a: &[Point2], b: &[Point2]) -> bool {
    let edge = |p: &[Point2], k: usize| (p[k], p[(k + 1) % p.len()]);
    // Edges of `b` sorted by their smallest x, for a simple sweep.
    let mut eb: Vec<(f64, f64, f64, f64, usize)> = (0..b.len())
        .map(|k| {
            let (c, d) = edge(b, k);
            (c.x.min(d.x), c.x.max(d.x), c.y.min(d.y), c.y.max(d.y), k)
        })
        .collect();
    eb.sort_by(|u, v| u.0.total_cmp(&v.0).then(u.4.cmp(&v.4)));
    for k in 0..a.len() {
        let (p, q) = edge(a, k);
        let (x0, x1, y0, y1) = (p.x.min(q.x), p.x.max(q.x), p.y.min(q.y), p.y.max(q.y));
        for &(bx0, _, by0, by1, kb) in eb.iter().filter(|e| e.1 >= x0) {
            if bx0 > x1 {
                break;
            }
            if by1 < y0 || by0 > y1 {
                continue;
            }
            let (c, d) = edge(b, kb);
            if segments_intersect(p, q, c, d) {
                return true;
            }
        }
    }
    false
}

/// Explains why curves belong to no closed loop.
fn explain_unused(sc: &SketchCurves, unused: &[usize], tol: f64) -> Vec<Fault> {
    // End points of every open curve.
    let mut ends: Vec<(Point2, usize)> = Vec::new();
    for (i, c) in sc.curves.iter().enumerate() {
        let (s, e) = (c.start(), c.end());
        if s.distance(e) > tol {
            ends.push((s, i));
            ends.push((e, i));
        }
    }
    let mut issues = Vec::new();
    let mut reported: Vec<Point2> = Vec::new();
    for &i in unused {
        let c = &sc.curves[i];
        let ent = sc.entities[i];
        let kind = sc.kinds[i];
        let len = c.length();
        if !len.is_finite() || len <= tol {
            issues.push(
                Fault::new(
                    codes::PROFILE_ZERO_LENGTH,
                    format!("{kind} E{ent} has zero length"),
                )
                .with("entity", ent)
                .with("kind", kind),
            );
            continue;
        }
        for p in [c.start(), c.end()] {
            if reported.iter().any(|q| q.distance(p) <= tol) {
                continue;
            }
            let meeting: Vec<usize> = ends
                .iter()
                .filter(|(q, _)| q.distance(p) <= tol)
                .map(|(_, k)| *k)
                .collect();
            if meeting.len() == 1 {
                reported.push(p);
                issues.push(
                    Fault::new(
                        codes::PROFILE_OPEN,
                        format!(
                            "open loop near {}: the end of {kind} E{ent} is not connected to \
                             anything",
                            fmt_point(p)
                        ),
                    )
                    .with("at", vec![p.x, p.y])
                    .with("entity", ent)
                    .with("kind", kind),
                );
            } else if meeting.len() > 2 {
                reported.push(p);
                let ids: Vec<u32> = meeting.iter().map(|k| sc.entities[*k]).collect();
                let names: Vec<String> = ids.iter().map(|i| format!("E{i}")).collect();
                issues.push(
                    Fault::new(
                        codes::PROFILE_BRANCHING,
                        format!(
                            "branching near {}: {} curve ends meet there ({}); a loop needs \
                             exactly two",
                            fmt_point(p),
                            meeting.len(),
                            names.join(", ")
                        ),
                    )
                    .with("at", vec![p.x, p.y])
                    .with("entities", ids),
                );
            }
        }
    }
    if issues.is_empty() {
        let ids: Vec<u32> = unused.iter().map(|i| sc.entities[*i]).collect();
        let names: Vec<String> = ids.iter().map(|i| format!("E{i}")).collect();
        issues.push(
            Fault::new(
                codes::PROFILE_NOT_CLOSED,
                format!("curves {} do not form a closed loop", names.join(", ")),
            )
            .with("entities", ids),
        );
    }
    issues
}

impl Diagnosis {
    /// The issues as one [`codes::PROFILE_INVALID_REGION`] fault of profile `profile`
    /// (`issues` parameter: each issue's code, parameters and message), with the
    /// English message `"{prefix}{issue}; {issue}…"`.
    pub fn region_fault(&self, profile: &str, prefix: &str) -> Fault {
        let texts: Vec<&str> = self.issues.iter().map(|f| f.message.as_str()).collect();
        Fault::new(
            codes::PROFILE_INVALID_REGION,
            format!("{prefix}{}", texts.join("; ")),
        )
        .with("profile", profile)
        .with(
            "issues",
            serde_json::to_value(&self.issues).unwrap_or_default(),
        )
    }

    /// `true` when one of the issues has this code.
    pub fn has_issue(&self, code: &str) -> bool {
        self.issues.iter().any(|f| f.is(code))
    }
}

/// Builds the profiles of a solved sketch, or explains in one message why it cannot
/// ([`codes::PROFILE_INVALID_REGION`], or [`codes::PROFILE_NO_LOOP`]).
pub fn build_profiles(sketch: &Sketch, frame: Transform3) -> Result<Vec<Profile>, Fault> {
    let d = diagnose(sketch, frame);
    if !d.issues.is_empty() {
        return Err(d.region_fault("", ""));
    }
    if d.profiles.is_empty() {
        return Err(no_loop());
    }
    Ok(d.profiles)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gustave_math::Point2;

    fn rect(s: &mut Sketch, x0: f64, y0: f64, w: f64, h: f64) -> Vec<LineId> {
        let p = [
            Point2::new(x0, y0),
            Point2::new(x0 + w, y0),
            Point2::new(x0 + w, y0 + h),
            Point2::new(x0, y0 + h),
        ];
        let pts: Vec<_> = p.iter().map(|q| s.add_point(*q)).collect();
        (0..4)
            .map(|i| s.add_line(pts[i], pts[(i + 1) % 4]).expect("line"))
            .collect()
    }

    #[test]
    fn tags_are_entity_ids_and_holes_are_nested() {
        let mut s = Sketch::new();
        let lines = rect(&mut s, 0.0, 0.0, 100.0, 50.0);
        let c = s.add_point(Point2::new(20.0, 20.0));
        let circle = s.add_circle(c, 5.0).expect("circle");
        let d = diagnose(&s, Transform3::IDENTITY);
        assert!(d.issues.is_empty(), "{:?}", d.issues);
        assert_eq!(d.profiles.len(), 1);
        let p = &d.profiles[0];
        let mut tags: Vec<u32> = p.outer().segments.iter().map(|s| s.tag).collect();
        tags.sort_unstable();
        let mut want: Vec<u32> = lines.iter().map(|l| l.0.0).collect();
        want.sort_unstable();
        assert_eq!(tags, want);
        assert_eq!(p.outer().tag, want[0]);
        assert_eq!(p.holes()[0].tag, circle.0.0);
        let area = p.area();
        let expected = 5000.0 - std::f64::consts::PI * 25.0;
        assert!((area - expected).abs() < 0.1, "{area}");
    }

    #[test]
    fn open_loop_is_located() {
        let mut s = Sketch::new();
        let a = s.add_point(Point2::new(0.0, 0.0));
        let b = s.add_point(Point2::new(12.0, 0.0));
        let c = s.add_point(Point2::new(12.0, 4.5));
        s.add_line(a, b).expect("l");
        s.add_line(b, c).expect("l");
        let err = build_profiles(&s, Transform3::IDENTITY).expect_err("open");
        assert!(err.is(codes::PROFILE_INVALID_REGION), "{err}");
        let d = diagnose(&s, Transform3::IDENTITY);
        let ends: Vec<&serde_json::Value> = d
            .issues
            .iter()
            .filter(|f| f.is(codes::PROFILE_OPEN))
            .map(|f| &f.params["at"])
            .collect();
        assert_eq!(
            ends,
            [
                &serde_json::json!([0.0, 0.0]),
                &serde_json::json!([12.0, 4.5])
            ],
            "{err}"
        );
        assert!(
            err.message.contains("open loop near (12.0, 4.5) mm"),
            "{err}"
        );
    }

    #[test]
    fn construction_and_arcs() {
        let mut s = Sketch::new();
        // Stadium: two lines and two arcs.
        let p = |s: &mut Sketch, x: f64, y: f64| s.add_point(Point2::new(x, y));
        let (a, b, c, d) = (
            p(&mut s, 0.0, 0.0),
            p(&mut s, 20.0, 0.0),
            p(&mut s, 20.0, 10.0),
            p(&mut s, 0.0, 10.0),
        );
        let (c1, c2) = (p(&mut s, 20.0, 5.0), p(&mut s, 0.0, 5.0));
        s.add_line(a, b).expect("l");
        s.add_arc(c1, b, c).expect("arc");
        s.add_line(c, d).expect("l");
        s.add_arc(c2, d, a).expect("arc");
        let axis = s.add_line_xy(Point2::new(-5.0, 5.0), Point2::new(30.0, 5.0));
        s.set_construction(axis.0, true).expect("construction");
        let profiles = build_profiles(&s, Transform3::IDENTITY).expect("profile");
        let area = profiles[0].area();
        let expected = 200.0 + std::f64::consts::PI * 25.0;
        assert!((area - expected).abs() < 0.05, "{area} vs {expected}");
        assert!(diagnose(&Sketch::new(), Transform3::IDENTITY).issues[0].is(codes::PROFILE_EMPTY));
    }

    #[test]
    fn planes() {
        assert_eq!(SketchPlane::XZ.normal(), Vec3::new(0.0, -1.0, 0.0));
        assert_eq!(SketchPlane::YZ.normal(), Vec3::X);
        let f = SketchPlane::XY.frame(5.0);
        assert_eq!(f.apply_point(Point3::ORIGIN), Point3::new(0.0, 0.0, 5.0));
        assert!("ab".parse::<SketchPlane>().is_err());
        assert_eq!("xz".parse::<SketchPlane>(), Ok(SketchPlane::XZ));
    }
}
