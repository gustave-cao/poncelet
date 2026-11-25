//! Small closed-mesh builders for settings: lofts between rings, tubes along paths,
//! boxes, spheres, polygon offsets.
//!
//! Conception (français) : chaque pièce d'un serti (griffe, rail, paroi, grain…) est
//! construite directement en maillage fermé, sans opération booléenne ; le serti les
//! réunit ensuite par le noyau. Une pièce est un empilement d'**anneaux** de même nombre
//! de sommets (bouchés aux extrémités, ou refermés sur eux-mêmes pour un tube en
//! boucle) ; l'orientation vers l'extérieur est corrigée à la fin d'après le signe du
//! volume.

use kernel_api::gustave_math::{Point3, Vec3};
use kernel_api::{FaceRole, Mesh, TopoId};
use std::f64::consts::PI;

/// A closed piece: positions, triangles and a single face label.
#[derive(Debug, Clone, Default)]
pub struct Piece {
    /// Vertices.
    pub positions: Vec<Point3>,
    /// Triangles.
    pub triangles: Vec<[u32; 3]>,
}

impl Piece {
    /// Mesh with every triangle in face `<feature>/imported[index]`.
    pub fn mesh(&self, feature: &str, index: u32) -> Result<Mesh, String> {
        Mesh::new(
            self.positions.clone(),
            self.triangles.clone(),
            vec![0; self.triangles.len()],
            vec![TopoId::new(feature, FaceRole::Imported { index })],
        )
        .map_err(|e| e.to_string())
    }

    /// Signed volume (mm³).
    pub fn volume(&self) -> f64 {
        let o = Point3::ORIGIN;
        self.triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| self.positions[i as usize]);
                (a - o).dot((b - o).cross(c - o))
            })
            .sum::<f64>()
            / 6.0
    }

    /// Turns the piece outward when its volume is negative.
    fn orient(mut self) -> Self {
        if self.volume() < 0.0 {
            for t in &mut self.triangles {
                t.swap(1, 2);
            }
        }
        self
    }

    /// Applies `f` to every vertex.
    pub fn map(mut self, f: impl Fn(Point3) -> Point3) -> Self {
        for p in &mut self.positions {
            *p = f(*p);
        }
        // Une symétrie retourne la pièce : on la remet à l'endroit.
        self.orient()
    }
}

/// Loft between rings of equal size; `closed` joins the last ring to the first (a
/// loop, no caps), else both ends are capped (fan around the ring centre).
pub fn loft(rings: &[Vec<Point3>], closed: bool) -> Piece {
    let mut p = Piece::default();
    let n = rings.first().map_or(0, Vec::len);
    if n < 3 || rings.len() < 2 || rings.iter().any(|r| r.len() != n) {
        return p;
    }
    for r in rings {
        p.positions.extend(r.iter().copied());
    }
    let idx = |ring: usize, i: usize| (ring * n + i % n) as u32;
    let count = if closed { rings.len() } else { rings.len() - 1 };
    for j in 0..count {
        let j1 = (j + 1) % rings.len();
        for i in 0..n {
            let (a, b, c, d) = (idx(j, i), idx(j, i + 1), idx(j1, i + 1), idx(j1, i));
            p.triangles.push([a, b, c]);
            p.triangles.push([a, c, d]);
        }
    }
    if !closed {
        for (j, flip) in [(0, true), (rings.len() - 1, false)] {
            let r = &rings[j];
            let c = r.iter().fold(Vec3::ZERO, |s, q| s + q.to_vec()) / n as f64;
            p.positions.push(Point3::new(c.x, c.y, c.z));
            let ci = (p.positions.len() - 1) as u32;
            for i in 0..n {
                let (a, b) = (idx(j, i), idx(j, i + 1));
                p.triangles.push(if flip { [ci, b, a] } else { [ci, a, b] });
            }
        }
    }
    p.orient()
}

/// Polygon offset outward by `d` (negative: inward), with vertex normals averaged
/// from the adjacent edges (miter limited to twice the distance). Counter-clockwise
/// input.
pub fn offset(poly: &[[f64; 2]], d: f64) -> Vec<[f64; 2]> {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let (p, q, r) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
            let e = |a: [f64; 2], b: [f64; 2]| {
                let (x, y) = (b[0] - a[0], b[1] - a[1]);
                let l = (x * x + y * y).sqrt().max(1e-12);
                [y / l, -x / l]
            };
            let (n0, n1) = (e(p, q), e(q, r));
            let (mx, my) = (n0[0] + n1[0], n0[1] + n1[1]);
            let ml = (mx * mx + my * my).sqrt();
            if ml < 1e-9 {
                return [q[0] + n0[0] * d, q[1] + n0[1] * d];
            }
            let (mx, my) = (mx / ml, my / ml);
            let cos = (mx * n0[0] + my * n0[1]).max(0.5);
            let k = d / cos;
            [q[0] + mx * k, q[1] + my * k]
        })
        .collect()
}

/// `true` when a counter-clockwise polygon has a reflex vertex (the cleft of a heart).
pub fn is_concave(poly: &[[f64; 2]]) -> bool {
    let n = poly.len();
    (0..n).any(|i| {
        let (p, q, r) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
        let cross = (q[0] - p[0]) * (r[1] - q[1]) - (q[1] - p[1]) * (r[0] - q[0]);
        let l = ((q[0] - p[0]).hypot(q[1] - p[1])) * ((r[0] - q[0]).hypot(r[1] - q[1]));
        cross < -1e-6 * l.max(1e-12)
    })
}

/// Signed distance from `p` to a polygon (negative inside).
fn signed_distance(poly: &[[f64; 2]], p: [f64; 2]) -> f64 {
    let n = poly.len();
    let mut best = f64::INFINITY;
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let e = [b[0] - a[0], b[1] - a[1]];
        let ee = (e[0] * e[0] + e[1] * e[1]).max(1e-24);
        let t = (((p[0] - a[0]) * e[0] + (p[1] - a[1]) * e[1]) / ee).clamp(0.0, 1.0);
        let d = (p[0] - a[0] - t * e[0]).hypot(p[1] - a[1] - t * e[1]);
        best = best.min(d);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if p[0] < x {
                inside = !inside;
            }
        }
    }
    if inside { -best } else { best }
}

/// Offset of a polygon star-shaped about the origin (doc 23, A-22: the cleft of a
/// heart), outward by `d` (negative: inward): for the direction of each vertex and of
/// the middle of each edge, the point of that ray at signed distance `d` from the
/// polygon. The result is star-shaped too, so it never crosses itself (the miter
/// offset of a reflex vertex makes small loops); outward, the corners come out round,
/// as the true parallel. Twice as many vertices as `poly`, in the same directions for
/// every polygon scaled from it, so lofts between such rings stay aligned.
pub fn star_offset(poly: &[[f64; 2]], d: f64) -> Vec<[f64; 2]> {
    let n = poly.len();
    let mut dirs = Vec::with_capacity(2 * n);
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let a0 = p[1].atan2(p[0]);
        let mut a1 = q[1].atan2(q[0]);
        if a1 < a0 {
            a1 += std::f64::consts::TAU;
        }
        dirs.push(a0);
        dirs.push(0.5 * (a0 + a1));
    }
    let reach = poly
        .iter()
        .map(|p| p[0].hypot(p[1]))
        .fold(0.0, f64::max);
    dirs.into_iter()
        .map(|a| {
            let u = [a.cos(), a.sin()];
            let f = |t: f64| signed_distance(poly, [u[0] * t, u[1] * t]) - d;
            // Dernier point du rayon à la distance voulue : on part de loin.
            let (mut lo, mut hi) = (0.0, reach + d.abs() + 1.0);
            if f(lo) > 0.0 {
                return [0.0, 0.0];
            }
            // Le bord est le dernier changement de signe : pas de 1/64 depuis le bout.
            let steps = 64;
            for k in (0..steps).rev() {
                let t = hi * k as f64 / steps as f64;
                if f(t) <= 0.0 {
                    lo = t;
                    hi = t + (reach + d.abs() + 1.0) / steps as f64;
                    break;
                }
            }
            for _ in 0..40 {
                let m = 0.5 * (lo + hi);
                if f(m) <= 0.0 {
                    lo = m;
                } else {
                    hi = m;
                }
            }
            [u[0] * lo, u[1] * lo]
        })
        .collect()
}

/// [`offset`] for a convex polygon, [`star_offset`] for one with a reflex vertex.
pub fn offset_any(poly: &[[f64; 2]], d: f64) -> Vec<[f64; 2]> {
    if is_concave(poly) {
        star_offset(poly, d)
    } else {
        offset(poly, d)
    }
}

/// Ring at height `z` from a plan polygon.
pub fn ring(poly: &[[f64; 2]], z: f64) -> Vec<Point3> {
    poly.iter().map(|q| Point3::new(q[0], q[1], z)).collect()
}

/// Polygon scaled about the origin.
pub fn scaled(poly: &[[f64; 2]], s: f64) -> Vec<[f64; 2]> {
    poly.iter().map(|q| [q[0] * s, q[1] * s]).collect()
}

/// Prism of a plan polygon between two heights.
pub fn prism(poly: &[[f64; 2]], z0: f64, z1: f64) -> Piece {
    loft(&[ring(poly, z0), ring(poly, z1)], false)
}

/// Axis-aligned box.
pub fn cuboid(min: [f64; 3], max: [f64; 3]) -> Piece {
    let poly = [
        [min[0], min[1]],
        [max[0], min[1]],
        [max[0], max[1]],
        [min[0], max[1]],
    ];
    prism(&poly, min[2], max[2])
}

/// Two unit vectors perpendicular to `t`.
fn basis(t: Vec3) -> (Vec3, Vec3) {
    let helper = if t.z.abs() < 0.9 {
        Vec3::new(0.0, 0.0, 1.0)
    } else {
        Vec3::new(1.0, 0.0, 0.0)
    };
    let u = t
        .cross(helper)
        .normalized()
        .unwrap_or(Vec3::new(1.0, 0.0, 0.0));
    let v = t.cross(u).normalized().unwrap_or(Vec3::new(0.0, 1.0, 0.0));
    (u, v)
}

/// Round tube of radius `r` along a polyline (`n` sides). Open paths end with a
/// rounded cap at the end when `dome`; closed paths form a loop.
pub fn tube(path: &[Point3], r: f64, n: usize, closed: bool, dome: bool) -> Piece {
    let m = path.len();
    if m < 2 {
        return Piece::default();
    }
    let dir = |a: Point3, b: Point3| (b - a).normalized().unwrap_or(Vec3::new(0.0, 0.0, 1.0));
    // Repère transporté le long du chemin, pour que les anneaux ne se vrillent pas.
    let t0 = if closed {
        dir(path[m - 1], path[1])
    } else {
        dir(path[0], path[1])
    };
    let (mut u, _) = basis(t0);
    let mut rings = Vec::new();
    for i in 0..m {
        let (prev, next) = if closed {
            (path[(i + m - 1) % m], path[(i + 1) % m])
        } else {
            (path[i.saturating_sub(1)], path[(i + 1).min(m - 1)])
        };
        let tin = dir(prev, path[i]);
        let tout = dir(path[i], next);
        let t = if closed || (i > 0 && i + 1 < m) {
            (tin + tout).normalized().unwrap_or(tout)
        } else if i == 0 {
            tout
        } else {
            tin
        };
        u = (u - t * u.dot(t))
            .normalized()
            .unwrap_or_else(|| basis(t).0);
        let v = t.cross(u);
        // Onglet : rayon agrandi dans le plan de la bissectrice.
        let cos = if closed || (i > 0 && i + 1 < m) {
            tin.dot(t).clamp(0.5, 1.0)
        } else {
            1.0
        };
        // Direction du pli, perpendiculaire à la bissectrice.
        let bend = {
            let b = tout - tin;
            (b - t * b.dot(t)).normalized().unwrap_or(Vec3::ZERO)
        };
        let ring: Vec<Point3> = (0..n)
            .map(|k| {
                // Phase décalée : aucun sommet du tube sur un plan de symétrie de la
                // pierre (les booléens du noyau polyédrique évitent ainsi les
                // contacts exacts).
                let a = 2.0 * PI * (k as f64 + 0.37) / n as f64;
                let off = u * (r * a.cos()) + v * (r * a.sin());
                // Allongement dans le plan de coupe en onglet.
                path[i] + off + bend * (off.dot(bend) * (1.0 / cos - 1.0))
            })
            .collect();
        rings.push(ring);
    }
    if dome && !closed {
        let end = path[m - 1];
        let t = dir(path[m - 2], end);
        let last = rings[m - 1].clone();
        for k in 1..4 {
            let a = PI / 2.0 * k as f64 / 4.0;
            let ring: Vec<Point3> = last
                .iter()
                .map(|q| end + (*q - end) * a.cos() + t * (r * a.sin()))
                .collect();
            rings.push(ring);
        }
    }
    loft(&rings, closed)
}

/// Sphere (UV) of radius `r`.
pub fn sphere(c: Point3, r: f64, n: usize) -> Piece {
    let rows = (n / 2).max(3);
    let mut rings = Vec::new();
    for j in 1..rows {
        let a = -PI / 2.0 + PI * j as f64 / rows as f64;
        let (rr, z) = (r * a.cos(), r * a.sin());
        rings.push(
            (0..n)
                .map(|k| {
                    let t = 2.0 * PI * k as f64 / n as f64;
                    Point3::new(c.x + rr * t.cos(), c.y + rr * t.sin(), c.z + z)
                })
                .collect(),
        );
    }
    // Pôles : les bouchons du lissage retombent au centre de l'anneau, on les tire
    // jusqu'aux pôles.
    let mut p = loft(&rings, false);
    let len = p.positions.len();
    if len >= 2 {
        p.positions[len - 2] = Point3::new(c.x, c.y, c.z - r);
        p.positions[len - 1] = Point3::new(c.x, c.y, c.z + r);
    }
    p.orient()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closed(p: &Piece) {
        let m = p.mesh("S", 0).expect("mesh");
        assert!(m.edge_stats().is_closed_manifold());
        assert!(m.volume() > 0.0);
    }

    #[test]
    fn pieces_are_closed_and_have_the_right_volume() {
        let b = cuboid([0.0, 0.0, 0.0], [1.0, 2.0, 3.0]);
        closed(&b);
        assert!((b.volume() - 6.0).abs() < 1e-9);
        let s = sphere(Point3::new(1.0, 0.0, 0.0), 1.0, 32);
        closed(&s);
        assert!((s.volume() - 4.0 / 3.0 * PI).abs() < 0.15);
        let t = tube(
            &[
                Point3::new(0.0, 0.0, 0.0),
                Point3::new(0.0, 0.0, 5.0),
                Point3::new(3.0, 0.0, 8.0),
            ],
            0.5,
            12,
            false,
            true,
        );
        closed(&t);
        let ring: Vec<Point3> = (0..16)
            .map(|k| {
                let a = 2.0 * PI * k as f64 / 16.0;
                Point3::new(5.0 * a.cos(), 5.0 * a.sin(), 0.0)
            })
            .collect();
        let torus = tube(&ring, 0.5, 10, true, false);
        closed(&torus);
        // Tore : 2π² R r² ≈ 24,7 mm³.
        assert!(
            (torus.volume() - 2.0 * PI * PI * 5.0 * 0.25).abs() < 2.0,
            "{}",
            torus.volume()
        );
        let sq = [[1.0, -1.0], [1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0]];
        let o = offset(&sq, 0.5);
        assert!((o[0][0] - 1.5).abs() < 1e-9 && (o[0][1] + 1.5).abs() < 1e-9);
    }
}
