//! Convex polyhedron as the intersection of labelled half-spaces (how a faceting
//! machine cuts a stone: every facet is a plane).
//!
//! Conception (français) : on part d'un cube englobant et on le coupe plan par plan
//! (découpe de Sutherland–Hodgman de chaque face, puis face de coupe). Les sommets sont
//! **indexés** et le point d'intersection d'une arête est calculé une seule fois (cache
//! par arête) : deux faces voisines partagent donc exactement les mêmes sommets, ce qui
//! donne un maillage fermé sans soudure approchée. Un sommet à moins de `eps` d'un plan
//! est considéré comme sur le plan (pas de micro-arêtes). Le résultat est convexe par
//! construction, donc sans auto-intersection.

use std::collections::HashMap;

/// A half-space `n · x ≤ d` whose boundary is the facet `label`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HalfSpace {
    /// Outward normal (any length).
    pub n: [f64; 3],
    /// Offset.
    pub d: f64,
    /// Facet label.
    pub label: u32,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

impl HalfSpace {
    /// Plane through `p` with normal `n`, oriented so that `inside` is kept.
    pub fn through(p: [f64; 3], n: [f64; 3], inside: [f64; 3], label: u32) -> Option<Self> {
        let l = norm(n);
        if !(l.is_finite() && l > 1e-14) {
            return None;
        }
        let mut n = [n[0] / l, n[1] / l, n[2] / l];
        if dot(n, sub(inside, p)) > 0.0 {
            n = [-n[0], -n[1], -n[2]];
        }
        Some(HalfSpace {
            n,
            d: dot(n, p),
            label,
        })
    }

    /// Plane through three points, keeping `inside`.
    pub fn three(
        a: [f64; 3],
        b: [f64; 3],
        c: [f64; 3],
        inside: [f64; 3],
        label: u32,
    ) -> Option<Self> {
        HalfSpace::through(a, cross(sub(b, a), sub(c, a)), inside, label)
    }

    /// Plane containing the point `p`, the direction `t` and the point `q`.
    pub fn line_point(
        p: [f64; 3],
        t: [f64; 3],
        q: [f64; 3],
        inside: [f64; 3],
        label: u32,
    ) -> Option<Self> {
        HalfSpace::through(p, cross(t, sub(q, p)), inside, label)
    }

    /// Signed distance of `x` (positive outside).
    pub fn dist(&self, x: [f64; 3]) -> f64 {
        dot(self.n, x) - self.d
    }
}

/// Line where two planes meet: a point and a direction.
pub fn meet(a: &HalfSpace, b: &HalfSpace) -> Option<([f64; 3], [f64; 3])> {
    let dir = cross(a.n, b.n);
    let l2 = dot(dir, dir);
    if l2 < 1e-20 {
        return None;
    }
    // Point = (d₁ (n₂ × u) + d₂ (u × n₁)) / |u|², u = n₁ × n₂.
    let u = cross(b.n, dir);
    let v = cross(dir, a.n);
    let p = [
        (a.d * u[0] + b.d * v[0]) / l2,
        (a.d * u[1] + b.d * v[1]) / l2,
        (a.d * u[2] + b.d * v[2]) / l2,
    ];
    Some((p, dir))
}

/// The intersection polyhedron: vertices and labelled convex faces (outward).
#[derive(Debug, Clone, Default)]
pub struct Polyhedron {
    /// Vertices.
    pub verts: Vec<[f64; 3]>,
    /// Faces: label and vertex loop (counter-clockwise seen from outside).
    pub faces: Vec<(u32, Vec<usize>)>,
}

const BOX: u32 = u32::MAX;

/// Intersects the half-spaces inside a cube of half-side `bound` centred at the origin.
/// `None` when the half-spaces leave nothing or do not close the solid (a face of the
/// cube remains).
pub fn intersect(planes: &[HalfSpace], bound: f64) -> Option<Polyhedron> {
    let b = bound;
    let mut verts: Vec<[f64; 3]> = Vec::new();
    for i in 0..8 {
        verts.push([
            if i & 1 == 0 { -b } else { b },
            if i & 2 == 0 { -b } else { b },
            if i & 4 == 0 { -b } else { b },
        ]);
    }
    let mut faces: Vec<(u32, Vec<usize>)> = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ]
    .iter()
    .map(|f| (BOX, f.to_vec()))
    .collect();
    let eps = 1e-9 * b.max(1e-3);
    for plane in planes {
        let d: Vec<f64> = verts.iter().map(|&v| plane.dist(v)).collect();
        let cls: Vec<i8> = d
            .iter()
            .map(|&x| {
                if x > eps {
                    1
                } else if x < -eps {
                    -1
                } else {
                    0
                }
            })
            .collect();
        let used_out = faces.iter().any(|(_, f)| f.iter().any(|&i| cls[i] == 1));
        if !used_out {
            continue;
        }
        let mut cache: HashMap<(usize, usize), usize> = HashMap::new();
        let mut cap: Vec<usize> = Vec::new();
        let mut out_faces = Vec::with_capacity(faces.len() + 1);
        for (label, f) in faces {
            if f.iter().all(|&i| cls[i] <= 0) {
                cap.extend(f.iter().copied().filter(|&i| cls[i] == 0));
                out_faces.push((label, f));
                continue;
            }
            if f.iter().all(|&i| cls[i] >= 0) {
                continue;
            }
            let mut g = Vec::with_capacity(f.len() + 1);
            for k in 0..f.len() {
                let (i, j) = (f[k], f[(k + 1) % f.len()]);
                if cls[i] <= 0 {
                    g.push(i);
                    if cls[i] == 0 {
                        cap.push(i);
                    }
                }
                if cls[i] * cls[j] == -1 {
                    let key = (i.min(j), i.max(j));
                    let k = *cache.entry(key).or_insert_with(|| {
                        let (a, bb) = (verts[key.0], verts[key.1]);
                        let (da, db) = (d[key.0], d[key.1]);
                        let t = da / (da - db);
                        verts.push([
                            a[0] + (bb[0] - a[0]) * t,
                            a[1] + (bb[1] - a[1]) * t,
                            a[2] + (bb[2] - a[2]) * t,
                        ]);
                        verts.len() - 1
                    });
                    g.push(k);
                    cap.push(k);
                }
            }
            if g.len() >= 3 {
                out_faces.push((label, g));
            }
        }
        cap.sort_unstable();
        cap.dedup();
        if cap.len() >= 3 {
            // Tri angulaire autour du centre, dans le plan.
            let c = cap.iter().fold([0.0; 3], |s, &i| {
                [s[0] + verts[i][0], s[1] + verts[i][1], s[2] + verts[i][2]]
            });
            let k = cap.len() as f64;
            let c = [c[0] / k, c[1] / k, c[2] / k];
            let n = plane.n;
            let helper = if n[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            let e1 = cross(n, helper);
            let e2 = cross(n, e1);
            let mut keyed: Vec<(f64, usize)> = cap
                .iter()
                .map(|&i| {
                    let r = sub(verts[i], c);
                    (dot(r, e2).atan2(dot(r, e1)), i)
                })
                .collect();
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
            out_faces.push((plane.label, keyed.into_iter().map(|(_, i)| i).collect()));
        }
        faces = out_faces;
        if faces.is_empty() {
            return None;
        }
    }
    if faces.iter().any(|(l, _)| *l == BOX) {
        return None;
    }
    // Sommets utilisés seulement, faces orientées vers l'extérieur.
    let mut map = vec![usize::MAX; verts.len()];
    let mut out = Polyhedron::default();
    for (_, f) in &faces {
        for &i in f {
            if map[i] == usize::MAX {
                map[i] = out.verts.len();
                out.verts.push(verts[i]);
            }
        }
    }
    let k = out.verts.len() as f64;
    let centre = out.verts.iter().fold([0.0; 3], |s, v| {
        [s[0] + v[0] / k, s[1] + v[1] / k, s[2] + v[2] / k]
    });
    for (label, f) in faces {
        let mut idx: Vec<usize> = f.iter().map(|&i| map[i]).collect();
        let mut nrm = [0.0; 3];
        let mut fc = [0.0; 3];
        for i in 0..idx.len() {
            let (p, q) = (out.verts[idx[i]], out.verts[idx[(i + 1) % idx.len()]]);
            nrm[0] += (p[1] - q[1]) * (p[2] + q[2]);
            nrm[1] += (p[2] - q[2]) * (p[0] + q[0]);
            nrm[2] += (p[0] - q[0]) * (p[1] + q[1]);
            for a in 0..3 {
                fc[a] += p[a] / idx.len() as f64;
            }
        }
        if dot(nrm, sub(fc, centre)) < 0.0 {
            idx.reverse();
        }
        out.faces.push((label, idx));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_octahedron_from_eight_planes() {
        let mut planes = Vec::new();
        for i in 0..8u32 {
            let s = |b: u32| if i & b == 0 { 1.0 } else { -1.0 };
            planes.push(HalfSpace {
                n: [s(1), s(2), s(4)],
                d: 1.0,
                label: i,
            });
        }
        let p = intersect(&planes, 10.0).expect("octahedron");
        assert_eq!(p.verts.len(), 6);
        assert_eq!(p.faces.len(), 8);
        // Euler : V − E + F = 2.
        let e: usize = p.faces.iter().map(|(_, f)| f.len()).sum::<usize>() / 2;
        assert_eq!(p.verts.len() + p.faces.len() - e, 2);
    }

    #[test]
    fn an_open_set_is_refused() {
        let planes = [HalfSpace {
            n: [0.0, 0.0, 1.0],
            d: 1.0,
            label: 0,
        }];
        assert!(intersect(&planes, 10.0).is_none());
    }

    #[test]
    fn two_planes_meet_on_a_line() {
        let a = HalfSpace {
            n: [1.0, 0.0, 0.0],
            d: 2.0,
            label: 0,
        };
        let b = HalfSpace {
            n: [0.0, 1.0, 0.0],
            d: 3.0,
            label: 1,
        };
        let (p, dir) = meet(&a, &b).expect("line");
        assert!((a.dist(p)).abs() < 1e-12 && (b.dist(p)).abs() < 1e-12);
        assert!(dir[0].abs() < 1e-12 && dir[1].abs() < 1e-12);
    }
}
