//! Profile regions: planar arrangement of the curves of a sketch (revue doc 19, R-902).
//!
//! Conception (français) : les courbes d'une esquisse sont **découpées à leurs
//! intersections** (croisements et jonctions en T), les morceaux qui ne bordent rien
//! (bouts pendants) sont écartés, puis les faces bornées du graphe planaire obtenu sont
//! les **régions** : une boucle extérieure (sens trigonométrique) et les trous qu'elle
//! contient (composantes séparées à l'intérieur). Une ligne qui traverse un rectangle
//! donne ainsi deux régions, deux rectangles accolés trois arêtes communes et deux
//! régions, deux cercles qui se coupent trois régions.
//!
//! Nommage : une région s'appelle par les morceaux de sa boucle extérieure, triés —
//! `E3` pour une entité entière, `E3.1` pour le 2ᵉ morceau de l'entité 3 (morceaux
//! numérotés dans le sens de parcours de l'entité ; un cercle part de l'angle 0) — joints
//! par `+` : `E2.0+E5+E7.1+E9`. Le nom ne dépend que de la topologie : il survit aux
//! changements de cote qui ne créent ni ne suppriment de croisement.
//!
//! Profils : plusieurs régions choisies ensemble sont **réunies** (les morceaux qui les
//! séparent disparaissent), puis les boucles obtenues sont imbriquées en profils
//! (extérieur, trous). Les étiquettes de segment sont les numéros d'entité (noms de faces
//! persistants inchangés) ; un morceau d'entité coupée prend
//! `id + (k + 1) × PIECE_TAG` ; les morceaux consécutifs d'une même entité sont
//! recollés. Ordre de parcours fixe partout : résultat bit à bit identique.
//!
//! Lignes colinéaires qui se recouvrent : découpées aux extrémités l'une de l'autre, la
//! partie commune n'est gardée qu'une fois. Limite connue : deux arcs d'un même cercle
//! qui se recouvrent ne sont pas fusionnés.

use crate::codes;
use crate::profile::{PROFILE_TOLERANCE, SketchCurves};
use gustave_document::{Fault, Object, Value};
use gustave_geom::{Arc2, Curve2, Line2};
use gustave_math::{Point2, Tolerance, Transform3, Vec2};
use kernel_api::{Profile, ProfileLoop, ProfileSegment, point_in_polygon};
use serde::Serialize;
use std::f64::consts::TAU;

/// Tag offset of the pieces of a split entity: piece `k` of entity `id` is tagged
/// `id + (k + 1) * PIECE_TAG`.
pub const PIECE_TAG: u32 = 1 << 20;

/// Distance under which two points are the same vertex of the arrangement (mm).
const MERGE: f64 = 1e-6;

/// A piece of a sketch curve between two vertices.
#[derive(Debug, Clone)]
struct Piece {
    curve: Curve2,
    entity: u32,
    /// Rank along the entity, `None` when the entity is not split.
    index: Option<usize>,
    start: usize,
    end: usize,
}

impl Piece {
    fn label(&self) -> String {
        match self.index {
            Some(k) => format!("E{}.{k}", self.entity),
            None => format!("E{}", self.entity),
        }
    }

    fn tag(&self) -> u32 {
        match self.index {
            Some(k) => self
                .entity
                .saturating_add((k as u32 + 1).saturating_mul(PIECE_TAG)),
            None => self.entity,
        }
    }
}

/// One region of the arrangement.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct RegionInfo {
    /// Name (pieces of the outer loop, see the module documentation).
    pub name: String,
    /// Area (mm², holes subtracted).
    pub area: f64,
    /// Sketch entities bounding the region (outer loop and holes), sorted.
    pub entities: Vec<u32>,
    /// Outer loop polygon (sketch coordinates, counter-clockwise).
    pub outline: Vec<[f64; 2]>,
    /// Hole polygons (sketch coordinates).
    pub holes: Vec<Vec<[f64; 2]>>,
}

/// Planar arrangement of the curves of a sketch.
#[derive(Debug, Clone, Default)]
pub struct Arrangement {
    pieces: Vec<Piece>,
    /// Pieces kept (they bound a face).
    alive: Vec<bool>,
    /// Outgoing half-edges of each vertex, sorted counter-clockwise.
    out: Vec<Vec<usize>>,
    /// Face (region index) on the left of each half-edge.
    face: Vec<Option<usize>>,
    regions: Vec<Region>,
}

#[derive(Debug, Clone)]
struct Region {
    info: RegionInfo,
    outline: Vec<Point2>,
    holes: Vec<Vec<Point2>>,
}

/// Curve of half-edge `h` in its traversal direction.
fn half_curve(pieces: &[Piece], h: usize) -> Curve2 {
    let c = &pieces[h / 2].curve;
    if h.is_multiple_of(2) {
        c.clone()
    } else {
        c.reversed()
    }
}

/// Unit tangent at the start of a curve and its signed curvature (left = positive).
fn start_tangent(c: &Curve2) -> (Vec2, f64) {
    match c {
        Curve2::Line(l) => (
            (l.end - l.start)
                .normalized()
                .unwrap_or(Vec2::new(1.0, 0.0)),
            0.0,
        ),
        Curve2::Arc(a) => {
            let s = a.start_angle;
            (Vec2::new(-s.sin(), s.cos()), 1.0 / a.radius)
        }
        Curve2::ArcCw(a) => {
            let e = a.end_angle;
            (Vec2::new(e.sin(), -e.cos()), -1.0 / a.radius)
        }
        Curve2::Circle(ci) => (Vec2::new(0.0, 1.0), 1.0 / ci.radius),
        other => {
            let pts = other.tessellate(1e-4);
            let d = if pts.len() >= 2 {
                pts[1] - pts[0]
            } else {
                Vec2::new(1.0, 0.0)
            };
            (d.normalized().unwrap_or(Vec2::new(1.0, 0.0)), 0.0)
        }
    }
}

fn norm_angle(a: f64) -> f64 {
    let r = a.rem_euclid(TAU);
    if r > TAU - 1e-9 { 0.0 } else { r }
}

/// Parameter of `p` along `c` (lines: 0–1; arcs: angle from the start; circles: angle
/// in `[0, 2π)`), `None` when `p` is not on the curve.
fn param_of(c: &Curve2, p: Point2) -> Option<f64> {
    match c {
        Curve2::Line(l) => {
            let d = l.end - l.start;
            let l2 = d.dot(d);
            (l2 > 0.0).then(|| (p - l.start).dot(d) / l2)
        }
        Curve2::Arc(a) => {
            let off = ((p - a.center).angle() - a.start_angle).rem_euclid(TAU);
            let sweep = a.sweep();
            if off <= sweep + 1e-9 {
                Some(off)
            } else if TAU - off <= 1e-9 {
                Some(0.0)
            } else {
                None
            }
        }
        Curve2::Circle(ci) => Some(norm_angle((p - ci.center).angle())),
        _ => None,
    }
}

/// Splits a curve at the given points: pieces in the order of the curve.
fn split(c: &Curve2, points: &[Point2]) -> Vec<Curve2> {
    let mut ts: Vec<f64> = points.iter().filter_map(|p| param_of(c, *p)).collect();
    ts.sort_by(f64::total_cmp);
    match c {
        Curve2::Line(l) => {
            let len = l.start.distance(l.end);
            let mut cuts: Vec<f64> = Vec::new();
            for t in ts {
                if t * len <= MERGE || (1.0 - t) * len <= MERGE {
                    continue;
                }
                if cuts.last().is_none_or(|u| (t - u) * len > MERGE) {
                    cuts.push(t);
                }
            }
            let mut out = Vec::new();
            let mut a = l.start;
            for t in cuts {
                let b = l.start.lerp(l.end, t);
                out.push(Curve2::Line(Line2 { start: a, end: b }));
                a = b;
            }
            out.push(Curve2::Line(Line2 {
                start: a,
                end: l.end,
            }));
            out
        }
        Curve2::Arc(a) => {
            let sweep = a.sweep();
            let mut cuts: Vec<f64> = Vec::new();
            for t in ts {
                if t * a.radius <= MERGE || (sweep - t) * a.radius <= MERGE {
                    continue;
                }
                if cuts.last().is_none_or(|u| (t - u) * a.radius > MERGE) {
                    cuts.push(t);
                }
            }
            let mut out = Vec::new();
            let mut s = a.start_angle;
            for t in cuts {
                let e = a.start_angle + t;
                out.push(Curve2::Arc(Arc2 {
                    center: a.center,
                    radius: a.radius,
                    start_angle: s,
                    end_angle: e,
                }));
                s = e;
            }
            out.push(Curve2::Arc(Arc2 {
                center: a.center,
                radius: a.radius,
                start_angle: s,
                end_angle: a.start_angle + sweep,
            }));
            out
        }
        Curve2::Circle(ci) => {
            let mut cuts: Vec<f64> = Vec::new();
            for t in ts {
                if cuts.last().is_none_or(|u| (t - u) * ci.radius > MERGE) {
                    cuts.push(t);
                }
            }
            // Dernier et premier angles confondus (autour de 0).
            if cuts.len() > 1
                && let (Some(f), Some(l)) = (cuts.first(), cuts.last())
                && (f + TAU - l) * ci.radius <= MERGE
            {
                cuts.pop();
            }
            match cuts.len() {
                0 => vec![c.clone()],
                1 => vec![Curve2::Arc(Arc2::full_circle(
                    ci.center, ci.radius, cuts[0],
                ))],
                n => (0..n)
                    .map(|i| {
                        let s = cuts[i];
                        let e = if i + 1 < n {
                            cuts[i + 1]
                        } else {
                            cuts[0] + TAU
                        };
                        Curve2::Arc(Arc2 {
                            center: ci.center,
                            radius: ci.radius,
                            start_angle: s,
                            end_angle: e,
                        })
                    })
                    .collect(),
            }
        }
        other => vec![other.clone()],
    }
}

/// `p` lies on the line segment `l` (within [`MERGE`]).
fn on_line(l: &Line2, p: Point2) -> bool {
    let d = l.end - l.start;
    let l2 = d.dot(d);
    if l2 <= 0.0 {
        return false;
    }
    let t = ((p - l.start).dot(d) / l2).clamp(0.0, 1.0);
    l.start.lerp(l.end, t).distance(p) <= MERGE
}

/// Two line pieces joining the same two vertices.
fn same_piece(a: &Piece, b: &Piece) -> bool {
    let ends = (a.start == b.start && a.end == b.end) || (a.start == b.end && a.end == b.start);
    ends && matches!((&a.curve, &b.curve), (Curve2::Line(_), Curve2::Line(_)))
}

fn vertex_of(vertices: &mut Vec<Point2>, p: Point2) -> usize {
    if let Some(i) = vertices.iter().position(|q| q.distance(p) <= MERGE) {
        return i;
    }
    vertices.push(p);
    vertices.len() - 1
}

/// Polygon of a chain of half-edges (traversal order, no repeated last point).
fn chain_polygon(pieces: &[Piece], chain: &[usize], chord: f64) -> Vec<Point2> {
    let mut pts = Vec::new();
    for &h in chain {
        let t = half_curve(pieces, h).tessellate(chord);
        let keep = t.len().saturating_sub(1).max(1);
        pts.extend(t.into_iter().take(keep));
    }
    pts
}

/// Exact signed area enclosed by a closed chain of half-edges (Green's formula).
fn chain_area(pieces: &[Piece], chain: &[usize]) -> f64 {
    let arc = |a: &Arc2| {
        let (s, e) = (a.start_angle, a.start_angle + a.sweep());
        let r = a.radius;
        0.5 * (r * a.center.x * (e.sin() - s.sin()) - r * a.center.y * (e.cos() - s.cos())
            + r * r * (e - s))
    };
    chain
        .iter()
        .map(|&h| match half_curve(pieces, h) {
            Curve2::Line(l) => 0.5 * (l.start.x * l.end.y - l.end.x * l.start.y),
            Curve2::Arc(a) => arc(&a),
            Curve2::ArcCw(a) => -arc(&a),
            Curve2::Circle(c) => std::f64::consts::PI * c.radius * c.radius,
            other => {
                let t = other.tessellate(1e-4);
                t.windows(2)
                    .map(|w| 0.5 * (w[0].x * w[1].y - w[1].x * w[0].y))
                    .sum()
            }
        })
        .sum()
}

fn arr2(p: &[Point2]) -> Vec<[f64; 2]> {
    p.iter().map(|q| [q.x, q.y]).collect()
}

impl Arrangement {
    /// Arrangement of the profile curves of a sketch.
    pub fn new(sc: &SketchCurves) -> Arrangement {
        let n = sc.curves.len();
        // Points de découpe de chaque courbe.
        let mut cuts: Vec<Vec<Point2>> = vec![Vec::new(); n];
        for i in 0..n {
            for j in i + 1..n {
                for p in gustave_geom::intersect(&sc.curves[i], &sc.curves[j]) {
                    cuts[i].push(p);
                    cuts[j].push(p);
                }
                // Lignes colinéaires qui se recouvrent : chaque extrémité coupe l'autre.
                if let (Curve2::Line(a), Curve2::Line(b)) = (&sc.curves[i], &sc.curves[j]) {
                    for p in [b.start, b.end] {
                        if on_line(a, p) {
                            cuts[i].push(p);
                        }
                    }
                    for p in [a.start, a.end] {
                        if on_line(b, p) {
                            cuts[j].push(p);
                        }
                    }
                }
            }
        }
        let mut vertices: Vec<Point2> = Vec::new();
        let mut pieces: Vec<Piece> = Vec::new();
        for (i, c) in sc.curves.iter().enumerate() {
            let parts = split(c, &cuts[i]);
            let many = parts.len() > 1;
            for (k, part) in parts.into_iter().enumerate() {
                let len = part.length();
                if !len.is_finite() || len <= MERGE {
                    continue;
                }
                let start = vertex_of(&mut vertices, part.start());
                let end = vertex_of(&mut vertices, part.end());
                pieces.push(Piece {
                    curve: part,
                    entity: sc.entities[i],
                    index: many.then_some(k),
                    start,
                    end,
                });
            }
        }
        // Morceaux en double (recouvrements colinéaires) : le premier est gardé.
        let mut dup = vec![false; pieces.len()];
        for k in 0..pieces.len() {
            for m in 0..k {
                if !dup[m] && same_piece(&pieces[k], &pieces[m]) {
                    dup[k] = true;
                    break;
                }
            }
        }
        let mut k = 0;
        pieces.retain(|_| {
            k += 1;
            !dup[k - 1]
        });
        // Bouts pendants : retirés tant qu'un sommet n'a qu'une extrémité.
        let mut alive = vec![true; pieces.len()];
        loop {
            let mut degree = vec![0usize; vertices.len()];
            for (k, p) in pieces.iter().enumerate() {
                if alive[k] {
                    degree[p.start] += 1;
                    degree[p.end] += 1;
                }
            }
            let mut changed = false;
            for (k, p) in pieces.iter().enumerate() {
                if alive[k] && (degree[p.start] == 1 || degree[p.end] == 1) {
                    alive[k] = false;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        // Demi-arêtes sortantes triées par angle (puis courbure) autour de chaque sommet.
        let mut out: Vec<Vec<usize>> = vec![Vec::new(); vertices.len()];
        for (k, p) in pieces.iter().enumerate() {
            if alive[k] {
                out[p.start].push(2 * k);
                out[p.end].push(2 * k + 1);
            }
        }
        let key = |h: usize| {
            let (t, kappa) = start_tangent(&half_curve(&pieces, h));
            (norm_angle(t.y.atan2(t.x)), kappa)
        };
        for list in &mut out {
            let mut keyed: Vec<(f64, f64, usize)> =
                list.iter().map(|&h| (key(h).0, key(h).1, h)).collect();
            keyed.sort_by(|a, b| {
                if (a.0 - b.0).abs() < 1e-9 {
                    a.1.total_cmp(&b.1).then(a.2.cmp(&b.2))
                } else {
                    a.0.total_cmp(&b.0)
                }
            });
            *list = keyed.into_iter().map(|k| k.2).collect();
        }
        let mut arr = Arrangement {
            face: vec![None; 2 * pieces.len()],
            pieces,
            alive,
            out,
            regions: Vec::new(),
        };
        arr.trace_faces();
        arr
    }

    fn origin(&self, h: usize) -> usize {
        let p = &self.pieces[h / 2];
        if h.is_multiple_of(2) { p.start } else { p.end }
    }

    /// Next half-edge of the face on the left of `h`.
    fn next(&self, h: usize) -> usize {
        let twin = h ^ 1;
        let list = &self.out[self.origin(twin)];
        let i = list.iter().position(|&x| x == twin).unwrap_or(0);
        list[(i + list.len() - 1) % list.len()]
    }

    fn chord(&self) -> f64 {
        let mut lo = Point2::new(f64::INFINITY, f64::INFINITY);
        let mut hi = Point2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in &self.pieces {
            let b = p.curve.bbox();
            lo = Point2::new(lo.x.min(b.min.x), lo.y.min(b.min.y));
            hi = Point2::new(hi.x.max(b.max.x), hi.y.max(b.max.y));
        }
        let diag = if lo.x.is_finite() {
            lo.distance(hi)
        } else {
            1.0
        };
        (diag * 1e-4).max(PROFILE_TOLERANCE * 10.0)
    }

    /// Cycles of half-edges following `next_of` from every half-edge of `start`.
    fn cycles(&self, start: &[usize], next_of: impl Fn(usize) -> usize) -> Vec<Vec<usize>> {
        let mut seen = vec![false; 2 * self.pieces.len()];
        let mut out = Vec::new();
        for &h0 in start {
            if seen[h0] {
                continue;
            }
            let mut cycle = Vec::new();
            let mut h = h0;
            let mut guard = 0;
            while !seen[h] && guard <= 2 * self.pieces.len() {
                seen[h] = true;
                cycle.push(h);
                h = next_of(h);
                guard += 1;
            }
            if h == h0 {
                out.push(cycle);
            }
        }
        out
    }

    fn trace_faces(&mut self) {
        let all: Vec<usize> = (0..2 * self.pieces.len())
            .filter(|h| self.alive[h / 2])
            .collect();
        let cycles = self.cycles(&all, |h| self.next(h));
        let chord = self.chord();
        // Composantes connexes (par sommets partagés).
        let nv = self.out.len();
        let mut parent: Vec<usize> = (0..nv).collect();
        fn find(p: &mut [usize], i: usize) -> usize {
            let mut i = i;
            while p[i] != i {
                p[i] = p[p[i]];
                i = p[i];
            }
            i
        }
        for (k, p) in self.pieces.iter().enumerate() {
            if self.alive[k] {
                let (a, b) = (find(&mut parent, p.start), find(&mut parent, p.end));
                parent[a.max(b)] = a.min(b);
            }
        }
        let polys: Vec<Vec<Point2>> = cycles
            .iter()
            .map(|c| chain_polygon(&self.pieces, c, chord))
            .collect();
        let areas: Vec<f64> = cycles.iter().map(|c| chain_area(&self.pieces, c)).collect();
        let comp: Vec<usize> = cycles
            .iter()
            .map(|c| find(&mut parent, self.origin(c[0])))
            .collect();
        let positive: Vec<usize> = (0..cycles.len()).filter(|&i| areas[i] > 0.0).collect();
        // Trous : chaque cycle négatif va dans la plus petite face positive d'une autre
        // composante qui le contient.
        let mut holes_of: Vec<Vec<usize>> = vec![Vec::new(); cycles.len()];
        let mut hole_face: Vec<Option<usize>> = vec![None; cycles.len()];
        for i in (0..cycles.len()).filter(|&i| areas[i] <= 0.0) {
            let Some(&probe) = polys[i].first() else {
                continue;
            };
            let mut best: Option<usize> = None;
            for &j in &positive {
                if comp[j] != comp[i]
                    && point_in_polygon(probe, &polys[j])
                    && best.is_none_or(|b| areas[j] < areas[b])
                {
                    best = Some(j);
                }
            }
            if let Some(j) = best {
                holes_of[j].push(i);
                hole_face[i] = Some(j);
            }
        }
        let mut region_of = vec![None; cycles.len()];
        for (r, &i) in positive.iter().enumerate() {
            region_of[i] = Some(r);
            let mut labels: Vec<String> = cycles[i]
                .iter()
                .map(|h| self.pieces[h / 2].label())
                .collect();
            labels.sort();
            labels.dedup();
            let mut entities: Vec<u32> = cycles[i]
                .iter()
                .chain(holes_of[i].iter().flat_map(|&k| cycles[k].iter()))
                .map(|h| self.pieces[h / 2].entity)
                .collect();
            entities.sort_unstable();
            entities.dedup();
            let area = areas[i] + holes_of[i].iter().map(|&k| areas[k]).sum::<f64>();
            let holes: Vec<Vec<Point2>> = holes_of[i].iter().map(|&k| polys[k].clone()).collect();
            self.regions.push(Region {
                info: RegionInfo {
                    name: labels.join("+"),
                    area,
                    entities,
                    outline: arr2(&polys[i]),
                    holes: holes.iter().map(|h| arr2(h)).collect(),
                },
                outline: polys[i].clone(),
                holes,
            });
        }
        for (i, c) in cycles.iter().enumerate() {
            let f = region_of[i].or_else(|| hole_face[i].and_then(|j| region_of[j]));
            for &h in c {
                self.face[h] = f;
            }
        }
    }

    /// The regions, in a fixed order.
    pub fn regions(&self) -> Vec<RegionInfo> {
        self.regions.iter().map(|r| r.info.clone()).collect()
    }

    /// Names of the regions.
    pub fn names(&self) -> Vec<String> {
        self.regions.iter().map(|r| r.info.name.clone()).collect()
    }

    /// Index of the region containing the sketch point `p`, if any.
    pub fn region_at(&self, p: Point2) -> Option<usize> {
        self.regions.iter().position(|r| {
            point_in_polygon(p, &r.outline) && !r.holes.iter().any(|h| point_in_polygon(p, h))
        })
    }

    /// Profiles of the union of the regions `names` (see the module documentation).
    pub fn profiles(
        &self,
        frame: Transform3,
        names: &[String],
        profile: &str,
    ) -> Result<Vec<Profile>, Fault> {
        let mut chosen = vec![false; self.regions.len()];
        for n in names {
            match self.regions.iter().position(|r| r.info.name == n.trim()) {
                Some(i) => chosen[i] = true,
                None => {
                    return Err(Fault::new(
                        codes::PROFILE_REGION_LOST,
                        format!(
                            "profile `{profile}` has no region `{n}` any more (regions: {})",
                            self.names().join(", ")
                        ),
                    )
                    .with("profile", profile)
                    .with("region", n.as_str())
                    .with("candidates", self.names()));
                }
            }
        }
        if !chosen.iter().any(|c| *c) {
            return Err(Fault::new(
                codes::PROFILE_NO_LOOP,
                format!("profile `{profile}`: no region chosen"),
            )
            .with("profile", profile));
        }
        let inside = |h: usize| self.face[h].is_some_and(|f| chosen[f]);
        let boundary: Vec<usize> = (0..2 * self.pieces.len())
            .filter(|&h| self.alive[h / 2] && inside(h) && !inside(h ^ 1))
            .collect();
        let next_b = |h: usize| {
            let mut n = self.next(h);
            let mut guard = 0;
            while !boundary.contains(&n) && guard <= 2 * self.pieces.len() {
                n = self.next(n ^ 1);
                guard += 1;
            }
            n
        };
        let cycles = self.cycles(&boundary, next_b);
        let chord = self.chord();
        let mut loops: Vec<(ProfileLoop, Vec<Point2>, f64)> = Vec::new();
        for c in &cycles {
            let lp = self.profile_loop(c);
            let poly = chain_polygon(&self.pieces, c, chord);
            let area = chain_area(&self.pieces, c);
            loops.push((lp, poly, area));
        }
        let tol = Tolerance {
            linear: PROFILE_TOLERANCE,
            ..Tolerance::default()
        };
        let outers: Vec<usize> = (0..loops.len()).filter(|&i| loops[i].2 > 0.0).collect();
        let mut holes_of: Vec<Vec<usize>> = vec![Vec::new(); loops.len()];
        for i in (0..loops.len()).filter(|&i| loops[i].2 <= 0.0) {
            let Some(&probe) = loops[i].1.first() else {
                continue;
            };
            let best = outers
                .iter()
                .copied()
                .filter(|&j| point_in_polygon(probe, &loops[j].1))
                .min_by(|&a, &b| loops[a].2.total_cmp(&loops[b].2));
            if let Some(j) = best {
                holes_of[j].push(i);
            }
        }
        let mut out = Vec::new();
        for &i in &outers {
            let holes = holes_of[i].iter().map(|&k| loops[k].0.clone()).collect();
            let p = Profile::new(frame, loops[i].0.clone(), holes, &tol).map_err(|e| {
                Fault::new(
                    codes::PROFILE_INVALID_LOOP,
                    format!("profile `{profile}`: {e}"),
                )
            })?;
            out.push(p);
        }
        Ok(out)
    }

    /// Profile loop of a cycle, consecutive pieces of one entity glued back together.
    fn profile_loop(&self, cycle: &[usize]) -> ProfileLoop {
        // Morceaux par entité dans tout l'arrangement (pour l'étiquette d'un recollement
        // complet).
        let total = |e: u32| self.pieces.iter().filter(|p| p.entity == e).count();
        let mut groups: Vec<(u32, Vec<usize>)> = Vec::new();
        for &h in cycle {
            let e = self.pieces[h / 2].entity;
            match groups.last_mut() {
                Some((g, hs)) if *g == e => hs.push(h),
                _ => groups.push((e, vec![h])),
            }
        }
        // Le premier et le dernier groupe peuvent être la même entité (boucle).
        if groups.len() > 1 && groups[0].0 == groups[groups.len() - 1].0 {
            let last = groups.pop().unwrap_or_default();
            let mut hs = last.1;
            hs.extend(groups[0].1.iter().copied());
            groups[0].1 = hs;
        }
        let mut segments = Vec::new();
        for (e, hs) in groups {
            let curves: Vec<Curve2> = hs.iter().map(|&h| half_curve(&self.pieces, h)).collect();
            let merged = glue(&curves);
            let whole = hs.len() == total(e) && merged.len() == 1;
            if whole {
                segments.push(ProfileSegment::new(merged[0].clone(), e));
            } else if merged.len() == 1 {
                let tag = self.pieces[hs[0] / 2].tag();
                segments.push(ProfileSegment::new(merged[0].clone(), tag));
            } else {
                for &h in &hs {
                    segments.push(ProfileSegment::new(
                        half_curve(&self.pieces, h),
                        self.pieces[h / 2].tag(),
                    ));
                }
            }
        }
        let tag = segments.iter().map(|s| s.tag).min().unwrap_or(0);
        ProfileLoop::new(segments, tag)
    }
}

/// Glues consecutive curves of one entity (collinear lines, arcs of one circle in one
/// direction) into one curve; returns them unchanged when they cannot be glued.
fn glue(curves: &[Curve2]) -> Vec<Curve2> {
    if curves.len() == 1 {
        return curves.to_vec();
    }
    match (curves.first(), curves.last()) {
        (Some(Curve2::Line(a)), Some(Curve2::Line(b)))
            if curves.iter().all(|c| matches!(c, Curve2::Line(_))) =>
        {
            vec![Curve2::Line(Line2 {
                start: a.start,
                end: b.end,
            })]
        }
        (Some(Curve2::Arc(a)), Some(Curve2::Arc(_)))
            if curves.iter().all(|c| matches!(c, Curve2::Arc(_))) =>
        {
            let sweep: f64 = curves
                .iter()
                .map(|c| match c {
                    Curve2::Arc(x) => x.sweep(),
                    _ => 0.0,
                })
                .sum();
            vec![Curve2::Arc(Arc2 {
                center: a.center,
                radius: a.radius,
                start_angle: a.start_angle,
                end_angle: a.start_angle + sweep.min(TAU),
            })]
        }
        (Some(Curve2::ArcCw(_)), Some(Curve2::ArcCw(_)))
            if curves.iter().all(|c| matches!(c, Curve2::ArcCw(_))) =>
        {
            // Recollé dans le sens direct puis retourné.
            let fwd: Vec<Curve2> = curves.iter().rev().map(Curve2::reversed).collect();
            glue(&fwd).iter().map(Curve2::reversed).collect()
        }
        _ => curves.to_vec(),
    }
}

/// `p` lies on curve `c` (within [`PROFILE_TOLERANCE`]).
fn on_curve(c: &Curve2, p: Point2) -> bool {
    let tol = PROFILE_TOLERANCE.max(MERGE);
    match c {
        Curve2::Line(l) => {
            let d = l.end - l.start;
            let l2 = d.dot(d);
            l2 > 0.0 && {
                let t = ((p - l.start).dot(d) / l2).clamp(0.0, 1.0);
                l.start.lerp(l.end, t).distance(p) <= tol
            }
        }
        Curve2::Arc(a) | Curve2::ArcCw(a) => {
            (p.distance(a.center) - a.radius).abs() <= tol
                && param_of(&Curve2::Arc(*a), p).is_some()
        }
        Curve2::Circle(ci) => (p.distance(ci.center) - ci.radius).abs() <= tol,
        _ => false,
    }
}

/// Curves whose two ends are reported open (on no other curve) and that no other curve
/// splits: `(entity, kind, [start, end])`, sorted by entity.
fn free_curves(arr: &Arrangement, issues: &[Fault]) -> Vec<(u64, String, [[f64; 2]; 2])> {
    let mut open: std::collections::BTreeMap<u64, (String, Vec<[f64; 2]>)> =
        std::collections::BTreeMap::new();
    for f in issues.iter().filter(|f| f.is(codes::PROFILE_OPEN)) {
        let entity = f.params.get("entity").and_then(serde_json::Value::as_u64);
        let at = f
            .params
            .get("at")
            .and_then(|v| Some([v.get(0)?.as_f64()?, v.get(1)?.as_f64()?]));
        let kind = f
            .params
            .get("kind")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("curve");
        if let (Some(e), Some(at)) = (entity, at) {
            let slot = open
                .entry(e)
                .or_insert_with(|| (kind.to_string(), Vec::new()));
            slot.1.push(at);
        }
    }
    open.into_iter()
        .filter(|(e, (_, ends))| {
            ends.len() == 2
                && arr
                    .pieces
                    .iter()
                    .filter(|p| u64::from(p.entity) == *e)
                    .all(|p| p.index.is_none())
        })
        .map(|(e, (kind, ends))| (e, kind, [ends[0], ends[1]]))
        .collect()
}

/// Rewrites the issues of a sketch whose curves bound closed regions (see
/// [`crate::profile::diagnose_curves`]): open ends lying on another curve and branching
/// points are dropped, as are the « not closed » curves that bound a region, and one
/// [`codes::PROFILE_REGIONS_AVAILABLE`] issue lists the regions. Other issues (true
/// open ends, crossing contours…) are kept.
pub fn refine_issues(sc: &SketchCurves, issues: &mut Vec<Fault>) {
    if issues.is_empty() || sc.curves.is_empty() {
        return;
    }
    let arr = Arrangement::new(sc);
    let names = arr.names();
    if names.is_empty() {
        return;
    }
    let bounding: Vec<u32> = arr
        .pieces
        .iter()
        .zip(&arr.alive)
        .filter(|(_, a)| **a)
        .map(|(p, _)| p.entity)
        .collect();
    issues.retain(|f| {
        if f.is(codes::PROFILE_BRANCHING) {
            return false;
        }
        if f.is(codes::PROFILE_OPEN) {
            let at = f
                .params
                .get("at")
                .and_then(|v| Some(Point2::new(v.get(0)?.as_f64()?, v.get(1)?.as_f64()?)));
            let entity = f.params.get("entity").and_then(serde_json::Value::as_u64);
            if let Some(p) = at {
                let on_other = sc
                    .curves
                    .iter()
                    .zip(&sc.entities)
                    .any(|(c, e)| entity != Some(u64::from(*e)) && on_curve(c, p));
                return !on_other;
            }
        }
        if f.is(codes::PROFILE_NOT_CLOSED)
            && let Some(list) = f.params.get("entities").and_then(|v| v.as_array())
        {
            return !list
                .iter()
                .filter_map(serde_json::Value::as_u64)
                .all(|e| bounding.iter().any(|b| u64::from(*b) == e));
        }
        true
    });
    // Courbes reliées à rien (vague de contrôle, R-1122) : ses deux bouts sont ouverts et
    // elle ne coupe aucune autre courbe. Signalée en tête, et les régions ne sont
    // proposées que si quelque chose se croise vraiment.
    let free = free_curves(&arr, issues);
    if !free.is_empty() {
        let mut tail: Vec<Fault> = Vec::new();
        for f in issues.drain(..) {
            let entity = f.params.get("entity").and_then(serde_json::Value::as_u64);
            if f.is(codes::PROFILE_OPEN) && entity.is_some_and(|e| free.iter().any(|x| x.0 == e)) {
                continue;
            }
            tail.push(f);
        }
        for (entity, kind, ends) in &free {
            issues.push(
                Fault::new(
                    codes::PROFILE_FREE_CURVE,
                    format!(
                        "{kind} E{entity} is connected to no contour: delete it or make it \
                         construction geometry"
                    ),
                )
                .with("entity", *entity)
                .with("kind", kind.as_str())
                .with("at", ends[0].to_vec())
                .with("ends", ends.iter().map(|e| e.to_vec()).collect::<Vec<_>>()),
            );
        }
        issues.extend(tail);
        if issues.iter().all(|f| f.is(codes::PROFILE_FREE_CURVE)) {
            return;
        }
    }
    let count = names.len();
    issues.push(
        Fault::new(
            codes::PROFILE_REGIONS_AVAILABLE,
            format!(
                "the curves cross and bound {count} region(s) ({}); choose the regions to \
                 use (property `regions`)",
                names.join(", ")
            ),
        )
        .with("regions", names)
        .with("count", count),
    );
}

/// Regions chosen by a feature (`regions` property): `None` when absent (the whole
/// sketch, as before regions existed).
pub fn regions_prop(o: &Object) -> Result<Option<Vec<String>>, Fault> {
    match o.props.get("regions") {
        None => Ok(None),
        Some(Value::Text(t)) if t.trim().is_empty() => Ok(None),
        Some(Value::Text(t)) => Ok(Some(t.split(',').map(|s| s.trim().to_string()).collect())),
        Some(Value::List(items)) if items.is_empty() => Ok(None),
        Some(Value::List(items)) => items
            .iter()
            .map(|v| match v {
                Value::Text(t) => Ok(t.trim().to_string()),
                other => Err(bad_regions(other.type_name())),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        Some(other) => Err(bad_regions(other.type_name())),
    }
}

fn bad_regions(got: &str) -> Fault {
    Fault::new(
        codes::PROFILE_UNKNOWN_CONTOURS,
        format!("`regions` must be a list of region names, got {got}"),
    )
    .with("key", "regions")
    .with("value", got)
}

/// `contours` property: `true` for `closed` (keep the closed contours, ignore the open
/// curves), `false` when absent or `all`; any other value is refused (R-902).
pub fn contours_closed(o: &Object) -> Result<bool, Fault> {
    match o.props.get("contours") {
        None => Ok(false),
        Some(Value::Text(t)) => match t.trim() {
            "" | "all" => Ok(false),
            "closed" => Ok(true),
            other => Err(Fault::new(
                codes::PROFILE_UNKNOWN_CONTOURS,
                format!("unknown `contours` value `{other}` (expected `all` or `closed`)"),
            )
            .with("key", "contours")
            .with("value", other)),
        },
        Some(other) => Err(Fault::new(
            codes::PROFILE_UNKNOWN_CONTOURS,
            format!(
                "`contours` must be `all` or `closed`, got {}",
                other.type_name()
            ),
        )
        .with("key", "contours")
        .with("value", other.type_name())),
    }
}

/// Arrangement of a sketch of the document from its solved geometry (output `solved`).
pub fn sketch_arrangement(
    doc: &gustave_document::Document,
    sketch: gustave_document::ObjectId,
) -> Option<Arrangement> {
    let json = match doc.outputs(sketch).and_then(|o| o.get("solved")) {
        Some(Value::Json(j)) => j.clone(),
        _ => return None,
    };
    let solved: gustave_sketch::Sketch = serde_json::from_value(json).ok()?;
    let sc = crate::profile::sketch_curves(&solved).ok()?;
    Some(Arrangement::new(&sc))
}

/// Adds the `regions` and `contours` properties of a new extrusion or revolution,
/// refused at once when `contours` is unknown or a region does not exist in the sketch.
pub(crate) fn region_props(
    s: &gustave_api::Session,
    mut o: Object,
    regions: &Option<Vec<String>>,
    contours: &Option<String>,
) -> Result<Object, gustave_api::OpError> {
    if let Some(c) = contours {
        o = o.with("contours", Value::Text(c.trim().to_string()));
        contours_closed(&o).map_err(crate::ops::fail)?;
    }
    let Some(names) = regions.as_ref().filter(|r| !r.is_empty()) else {
        return Ok(o);
    };
    let names: Vec<String> = names.iter().map(|n| n.trim().to_string()).collect();
    if let Some(Value::Ref(sk)) = o.props.get("profile")
        && let Some(arr) = sketch_arrangement(&s.doc, *sk)
    {
        let profile = s.doc.get(*sk).map(|x| x.name.clone()).unwrap_or_default();
        arr.profiles(Transform3::IDENTITY, &names, &profile)
            .map_err(crate::ops::fail)?;
    }
    Ok(o.with(
        "regions",
        Value::List(names.into_iter().map(Value::Text).collect()),
    ))
}

/// Parameters of `design.profile.regions`.
#[derive(Debug, Clone, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RegionsParams {
    /// Sketch name.
    pub sketch: String,
}

/// Result of `design.profile.regions`.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct RegionsResult {
    /// Sketch name.
    pub sketch: String,
    /// Regions bounded by the curves of the sketch.
    pub regions: Vec<RegionInfo>,
}

/// Registers `design.profile.regions`.
pub(crate) fn register(r: &mut gustave_api::Registry) {
    use gustave_api::{Risk, TypedOp};
    use serde_json::json;
    r.register(TypedOp::new(
        "design.profile.regions",
        "Regions of a sketch",
        "Lists the closed regions bounded by the curves of a sketch, curves split where \
         they cross: a line across a rectangle gives two regions. Each region has a name \
         (pieces of its outer loop, e.g. `E1+E2.0+E4+E5.1`), an area, its bounding \
         entities and its outline. Extrude or revolve some of them with the `regions` \
         property (list of names); several regions chosen together are merged.",
        Risk::Read,
        vec![("Regions of a sketch", json!({"sketch": "Sketch1"}))],
        |s, p: RegionsParams| {
            crate::ops::recompute(s);
            let id = crate::ops::sketch_id(s, &p.sketch)?;
            let arr = sketch_arrangement(&s.doc, id)
                .ok_or_else(|| crate::ops::fail("the sketch has no solution (suppressed?)"))?;
            Ok(RegionsResult {
                sketch: p.sketch,
                regions: arr.regions(),
            })
        },
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use gustave_geom::Circle2;

    fn line(sc: &mut SketchCurves, id: u32, a: (f64, f64), b: (f64, f64)) {
        sc.curves.push(Curve2::Line(Line2 {
            start: Point2::new(a.0, a.1),
            end: Point2::new(b.0, b.1),
        }));
        sc.entities.push(id);
        sc.kinds.push("line");
    }

    fn rect(sc: &mut SketchCurves, first: u32, x0: f64, y0: f64, w: f64, h: f64) {
        let p = [(x0, y0), (x0 + w, y0), (x0 + w, y0 + h), (x0, y0 + h)];
        for i in 0..4 {
            line(sc, first + i as u32, p[i], p[(i + 1) % 4]);
        }
    }

    fn circle(sc: &mut SketchCurves, id: u32, c: (f64, f64), r: f64) {
        sc.curves.push(Curve2::Circle(Circle2 {
            center: Point2::new(c.0, c.1),
            radius: r,
        }));
        sc.entities.push(id);
        sc.kinds.push("circle");
    }

    fn areas(a: &Arrangement) -> Vec<f64> {
        let mut v: Vec<f64> = a
            .regions()
            .iter()
            .map(|r| (r.area * 1e6).round() / 1e6)
            .collect();
        v.sort_by(f64::total_cmp);
        v
    }

    #[test]
    fn a_line_across_a_rectangle_makes_two_regions() {
        let mut sc = SketchCurves::default();
        rect(&mut sc, 1, 0.0, 0.0, 100.0, 50.0);
        line(&mut sc, 5, (30.0, 0.0), (30.0, 50.0));
        let a = Arrangement::new(&sc);
        assert_eq!(areas(&a), vec![1500.0, 3500.0]);
        let names = a.names();
        assert!(names.iter().all(|n| n.contains("E5")), "{names:?}");
        // Les deux régions ensemble : le rectangle entier, la ligne disparaît.
        let p = a
            .profiles(Transform3::IDENTITY, &names, "S")
            .expect("profiles");
        assert_eq!(p.len(), 1);
        assert!((p[0].area() - 5000.0).abs() < 1e-6);
        let mut tags: Vec<u32> = p[0].outer().segments.iter().map(|s| s.tag).collect();
        tags.sort_unstable();
        assert_eq!(tags, vec![1, 2, 3, 4], "entities glued back: {tags:?}");
        // Une seule région.
        let left = a.region_at(Point2::new(10.0, 10.0)).expect("left");
        let p = a
            .profiles(Transform3::IDENTITY, &[names[left].clone()], "S")
            .expect("left");
        assert!((p[0].area() - 1500.0).abs() < 1e-6);
        // Déterminisme.
        assert_eq!(Arrangement::new(&sc).names(), names);
    }

    #[test]
    fn adjacent_rectangles_crossing_circles_and_holes() {
        let mut sc = SketchCurves::default();
        rect(&mut sc, 1, 0.0, 0.0, 10.0, 10.0);
        rect(&mut sc, 5, 10.0, 0.0, 10.0, 10.0);
        assert_eq!(areas(&Arrangement::new(&sc)), vec![100.0, 100.0]);
        let mut sc = SketchCurves::default();
        circle(&mut sc, 1, (0.0, 0.0), 10.0);
        circle(&mut sc, 2, (10.0, 0.0), 10.0);
        let a = Arrangement::new(&sc);
        assert_eq!(a.regions().len(), 3);
        let lens = a.region_at(Point2::new(5.0, 0.0)).expect("lens");
        let lens_area = a.regions()[lens].area;
        let expected = 2.0 * 100.0 * (0.5f64).acos() - 5.0 * (300.0f64).sqrt();
        assert!(
            (lens_area - expected).abs() < 1e-6,
            "{lens_area} {expected}"
        );
        // Cercle dans un rectangle : une région trouée, une région disque.
        let mut sc = SketchCurves::default();
        rect(&mut sc, 1, 0.0, 0.0, 40.0, 40.0);
        circle(&mut sc, 5, (20.0, 20.0), 5.0);
        let a = Arrangement::new(&sc);
        assert_eq!(a.regions().len(), 2);
        let ring = a.region_at(Point2::new(2.0, 2.0)).expect("ring");
        assert_eq!(a.regions()[ring].holes.len(), 1);
        assert_eq!(
            a.region_at(Point2::new(20.0, 20.0))
                .map(|i| a.names()[i].clone()),
            Some("E5".into())
        );
        let p = a
            .profiles(Transform3::IDENTITY, &[a.names()[ring].clone()], "S")
            .expect("ring");
        assert_eq!(p[0].holes().len(), 1);
        // Bout pendant : ignoré.
        let mut sc = SketchCurves::default();
        rect(&mut sc, 1, 0.0, 0.0, 10.0, 10.0);
        line(&mut sc, 5, (10.0, 5.0), (20.0, 5.0));
        assert_eq!(areas(&Arrangement::new(&sc)), vec![100.0]);
        // Lignes ouvertes : aucune région.
        let mut sc = SketchCurves::default();
        line(&mut sc, 1, (0.0, 0.0), (10.0, 0.0));
        line(&mut sc, 2, (10.0, 0.0), (10.0, 5.0));
        assert!(Arrangement::new(&sc).regions().is_empty());
    }
}
