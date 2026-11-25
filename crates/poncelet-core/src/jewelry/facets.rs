//! Brilliant facets cut as planes on a convex outline (every brilliant but the heart).
//!
//! Conception (français, ADR-0040 §9) : comme sur une machine à facetter, chaque
//! facette est un **plan**, placé par ses points de rencontre (« meet points ») :
//! - le **rondiste** est un prisme vertical sur le contour (une face par côté du
//!   polygone du contour, toutes nommées `girdle`) ;
//! - la **table** est le plan horizontal à la hauteur donnée par l'angle de couronne ;
//! - chaque **bezel** (losange de couronne) touche le rondiste au point principal `P_k`
//!   du contour, en contenant la **tangente** au contour en ce point, et passe par le coin
//!   de table `T_k` (contour réduit à la table) ;
//! - la pointe d'**étoile** `S_k` est sur l'arête entre deux bezels voisins ; l'étoile
//!   passe par `T_k`, `T_{k+1}`, `S_k` ; les **demi-facettes supérieures** par `S_k` et
//!   deux points voisins du rondiste ;
//! - au pavillon, chaque **principale** contient la tangente en `P'_k` et passe par la
//!   colette ; les **demi-facettes inférieures** passent par deux points du rondiste et
//!   un point de l'arête entre principales voisines ; le **bombé** les incline de
//!   quelques degrés de plus que le plan de ces trois points ;
//! - un pavillon **à gradins** (taille mixte) est fait d'anneaux de facettes tangentes
//!   au contour réduit, de pente décroissante vers la colette.
//!
//! La pierre est l'intersection de ces demi-espaces ([`super::hull`]) : toutes les
//! facettes sont exactement planes, le rondiste est festonné tout seul (il est plus
//! haut là où une facette est loin de son point de contact), et le solide est fermé et
//! convexe. Les angles varient d'eux-mêmes le long du contour : sur un ovale, les
//! principales des bouts sont moins inclinées que celles des côtés, comme sur une vraie
//! pierre dont la colette est au centre.

use super::cut::Cut;
use super::gem::{Gem, GemDims, GemSpec, outline_polygon};
use super::hull::{HalfSpace, intersect, meet};
use super::shape::PavilionStyle;
use kernel_api::gustave_math::Point3;
use std::f64::consts::PI;

/// Support point of a convex counter-clockwise polygon in the direction `(dx, dy)`
/// from the origin: the point hit by the ray and the tangent direction there (the edge
/// direction, or the mean of both edges at a vertex).
pub(crate) fn support(poly: &[[f64; 2]], dx: f64, dy: f64) -> ([f64; 2], [f64; 2]) {
    let n = poly.len();
    let mut best: Option<(f64, usize, f64)> = None;
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let e = [q[0] - p[0], q[1] - p[1]];
        let den = dx * e[1] - dy * e[0];
        if den.abs() < 1e-15 {
            continue;
        }
        let t = (p[0] * e[1] - p[1] * e[0]) / den;
        let u = (p[0] * dy - p[1] * dx) / den;
        if t > 0.0 && (-1e-9..=1.0 + 1e-9).contains(&u) && best.is_none_or(|b| t > b.0) {
            best = Some((t, i, u));
        }
    }
    let Some((t, i, u)) = best else {
        return ([0.0, 0.0], [-dy, dx]);
    };
    let dir = |k: usize| {
        let (p, q) = (poly[k % n], poly[(k + 1) % n]);
        let l = ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2))
            .sqrt()
            .max(1e-15);
        [(q[0] - p[0]) / l, (q[1] - p[1]) / l]
    };
    let e = dir(i);
    let tangent = if u < 1e-6 {
        let f = dir(i + n - 1);
        [e[0] + f[0], e[1] + f[1]]
    } else if u > 1.0 - 1e-6 {
        let f = dir(i + 1);
        [e[0] + f[0], e[1] + f[1]]
    } else {
        e
    };
    ([dx * t, dy * t], tangent)
}

/// Point of `line` (point, direction) whose plan position is closest to `q`.
fn closest_in_plan(line: ([f64; 3], [f64; 3]), q: [f64; 2]) -> [f64; 3] {
    let (p, d) = line;
    let dd = d[0] * d[0] + d[1] * d[1];
    let s = if dd < 1e-20 {
        0.0
    } else {
        -((p[0] - q[0]) * d[0] + (p[1] - q[1]) * d[1]) / dd
    };
    [p[0] + s * d[0], p[1] + s * d[1], p[2] + s * d[2]]
}

/// Point of `line` at height `z` (its own point when the line is horizontal).
fn at_height(line: ([f64; 3], [f64; 3]), z: f64) -> [f64; 3] {
    let (p, d) = line;
    if d[2].abs() < 1e-15 {
        return p;
    }
    let s = (z - p[2]) / d[2];
    [p[0] + s * d[0], p[1] + s * d[1], z]
}

/// Rotates the plane `h` about the horizontal line through `a` with direction `c`, so
/// that its slope grows by `delta` radians (steeper facet), keeping `inside`.
fn steeper(h: HalfSpace, a: [f64; 3], c: [f64; 3], delta: f64, inside: [f64; 3]) -> HalfSpace {
    if delta.abs() < 1e-12 {
        return h;
    }
    let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
    let k = [c[0] / l, c[1] / l, c[2] / l];
    let rot = |n: [f64; 3], ang: f64| {
        let (s, co) = ang.sin_cos();
        let kxn = super::hull::cross(k, n);
        let kd = k[0] * n[0] + k[1] * n[1] + k[2] * n[2];
        [
            n[0] * co + kxn[0] * s + k[0] * kd * (1.0 - co),
            n[1] * co + kxn[1] * s + k[1] * kd * (1.0 - co),
            n[2] * co + kxn[2] * s + k[2] * kd * (1.0 - co),
        ]
    };
    // La facette est plus raide quand sa normale est plus proche de l'horizontale.
    let (n1, n2) = (rot(h.n, delta), rot(h.n, -delta));
    let n = if n1[2].abs() < n2[2].abs() { n1 } else { n2 };
    HalfSpace::through(a, n, inside, h.label).unwrap_or(h)
}

/// Builds a planar-facet brilliant (`None` when the planes do not close a solid).
pub(crate) fn planar_brilliant(spec: &GemSpec) -> Option<Gem> {
    let p = &spec.proportions;
    let info = spec.cut.info();
    let shape = spec.shape();
    let outline = outline_polygon(spec);
    let w = spec.width;
    let rw = w / 2.0;
    let m = info.mains as usize;
    let mp = shape.pavilion_mains as usize;
    let phase = if spec.cut == Cut::Trillion {
        PI / 6.0
    } else {
        0.0
    };
    let g = p.girdle_pct / 100.0 * w;
    let (zt, zb) = (g / 2.0, -g / 2.0);
    let ta = p.crown_angle_deg.to_radians().tan();
    let tb = p.pavilion_angle_deg.to_radians().tan();
    let s_t = p.table_pct / 100.0;
    let z_table = zt + (1.0 - s_t) * rw * ta;
    let pd = rw * tb;
    let zc = zb - pd;
    let inside = [0.0, 0.0, 0.0];
    let scaled = spec.cut != Cut::Trillion;
    // Point du contour dans la direction paramétrique ψ (direction (L cos ψ, l sin ψ)).
    let at = |psi: f64| {
        let (dx, dy) = if scaled {
            (spec.length * psi.cos(), spec.width * psi.sin())
        } else {
            (psi.cos(), psi.sin())
        };
        support(&outline, dx, dy)
    };
    let p3 = |q: [f64; 2], z: f64| [q[0], q[1], z];
    let t3 = |t: [f64; 2]| [t[0], t[1], 0.0];

    let mut labels: Vec<String> = Vec::new();
    let mut planes: Vec<HalfSpace> = Vec::new();
    let mut label = |name: String| {
        labels.push(name);
        (labels.len() - 1) as u32
    };
    let l_table = label("table".into());
    planes.push(HalfSpace {
        n: [0.0, 0.0, 1.0],
        d: z_table,
        label: l_table,
    });
    let l_girdle = label("girdle".into());
    let n = outline.len();
    for i in 0..n {
        let (a, b) = (outline[i], outline[(i + 1) % n]);
        if let Some(h) = HalfSpace::through(
            [a[0], a[1], 0.0],
            [b[1] - a[1], a[0] - b[0], 0.0],
            inside,
            l_girdle,
        ) {
            planes.push(h);
        }
    }

    // --- Couronne.
    let sector = 2.0 * PI / m as f64;
    let main = |k: usize| phase + k as f64 * sector;
    let pk: Vec<([f64; 2], [f64; 2])> = (0..m).map(|k| at(main(k))).collect();
    let mid: Vec<([f64; 2], [f64; 2])> = (0..m).map(|k| at(main(k) + sector / 2.0)).collect();
    let table: Vec<[f64; 2]> = pk.iter().map(|(q, _)| [q[0] * s_t, q[1] * s_t]).collect();
    let mut bezels = Vec::with_capacity(m);
    for k in 0..m {
        let l = label(format!("bezel[{k}]"));
        bezels.push(HalfSpace::line_point(
            p3(pk[k].0, zt),
            t3(pk[k].1),
            p3(table[k], z_table),
            inside,
            l,
        )?);
    }
    let mut stars = Vec::with_capacity(m);
    for k in 0..m {
        let k1 = (k + 1) % m;
        let e = [
            (table[k][0] + table[k1][0]) / 2.0,
            (table[k][1] + table[k1][1]) / 2.0,
        ];
        let gp = mid[k].0;
        let f = p.star_pct / 100.0;
        let q = [e[0] + f * (gp[0] - e[0]), e[1] + f * (gp[1] - e[1])];
        let ridge = meet(&bezels[k], &bezels[k1])?;
        let mut st = closest_in_plan(ridge, q);
        // Contour à côtés droits : l'arête des bezels peut passer au-dessus de la table
        // près de q ; on prend alors la pointe d'étoile à sa hauteur relative.
        let span = z_table - zt;
        if !(st[2] < z_table - 0.2 * span && st[2] > zt + 0.05 * span) {
            st = at_height(ridge, z_table - f * span);
        }
        stars.push(st);
    }
    planes.extend(bezels.iter().copied());
    for k in 0..m {
        let k1 = (k + 1) % m;
        let l = label(format!("star[{k}]"));
        planes.push(HalfSpace::three(
            p3(table[k], z_table),
            stars[k],
            p3(table[k1], z_table),
            inside,
            l,
        )?);
    }
    for k in 0..m {
        let k1 = (k + 1) % m;
        let l = label(format!("upper_half[{}]", 2 * k));
        planes.push(HalfSpace::three(
            stars[k],
            p3(pk[k].0, zt),
            p3(mid[k].0, zt),
            inside,
            l,
        )?);
        let l = label(format!("upper_half[{}]", 2 * k + 1));
        planes.push(HalfSpace::three(
            stars[k],
            p3(mid[k].0, zt),
            p3(pk[k1].0, zt),
            inside,
            l,
        )?);
    }

    // --- Pavillon.
    let culet = [0.0, 0.0, zc];
    // Quille : la colette est une ligne le long de la longueur (doc 23, A-10). Chaque
    // principale passe par le point de la quille le plus proche de son point de contact.
    let kx = shape.keel_pct / 100.0 * spec.length / 2.0;
    let keel_at = |q: [f64; 2]| [q[0].clamp(-kx, kx), 0.0, zc];
    let bulge = shape.bulge_deg.to_radians();
    match shape.pavilion {
        PavilionStyle::Brilliant => {
            let sector = 2.0 * PI / mp as f64;
            let main = |k: usize| phase + k as f64 * sector;
            let pk: Vec<([f64; 2], [f64; 2])> = (0..mp).map(|k| at(main(k))).collect();
            let mid: Vec<([f64; 2], [f64; 2])> =
                (0..mp).map(|k| at(main(k) + sector / 2.0)).collect();
            let mut mains = Vec::with_capacity(mp);
            for (k, (q, t)) in pk.iter().enumerate() {
                let l = label(format!("pavilion[{k}]"));
                let c = if kx > 0.0 { keel_at(*q) } else { culet };
                mains.push(HalfSpace::line_point(p3(*q, zb), t3(*t), c, inside, l)?);
            }
            planes.extend(mains.iter().copied());
            let lh = p.lower_half_pct / 100.0;
            for k in 0..mp {
                let k1 = (k + 1) % mp;
                let gp = mid[k].0;
                let ridge = meet(&mains[k], &mains[k1])?;
                let mut low = closest_in_plan(ridge, [gp[0] * (1.0 - lh), gp[1] * (1.0 - lh)]);
                if !(low[2] < zb - 0.05 * pd && low[2] > zc + 0.02 * pd) {
                    low = at_height(ridge, zb - lh * pd);
                }
                for (half, (a, b)) in [(pk[k].0, gp), (gp, pk[k1].0)].into_iter().enumerate() {
                    let l = label(format!("lower_half[{}]", 2 * k + half));
                    let (a3, b3) = (p3(a, zb), p3(b, zb));
                    let h = HalfSpace::three(low, a3, b3, inside, l)?;
                    let chord = [b[0] - a[0], b[1] - a[1], 0.0];
                    planes.push(steeper(h, a3, chord, bulge, inside));
                }
            }
        }
        PavilionStyle::Step => {
            let rows = shape.pavilion_rows as usize;
            let f = 2 * mp;
            let sector = 2.0 * PI / f as f64;
            let pts: Vec<([f64; 2], [f64; 2])> =
                (0..f).map(|i| at(phase + i as f64 * sector)).collect();
            // Gradins bombés : pente décroissante vers la colette (plus marquée avec le
            // bombé).
            let k = 1.25 + bulge.to_degrees() / 8.0;
            let level = |j: usize| {
                let t = j as f64 / rows as f64;
                (1.0 - t, zb - pd * (1.0 - (1.0 - t).powf(k)))
            };
            for j in 0..rows {
                let (s0, z0) = level(j);
                let (s1, z1) = level(j + 1);
                for (i, (q, t)) in pts.iter().enumerate() {
                    let l = label(format!("pavilion_step[{j}][{i}]"));
                    // Quille : les gradins se resserrent vers une ligne, pas vers un point.
                    let to = |s: f64| {
                        let k = [q[0].clamp(-kx, kx), 0.0];
                        [k[0] + (q[0] - k[0]) * s, k[1] + (q[1] - k[1]) * s]
                    };
                    let (a, b) = (to(s0), to(s1));
                    planes.push(HalfSpace::line_point(
                        [a[0], a[1], z0],
                        t3(*t),
                        [b[0], b[1], z1],
                        inside,
                        l,
                    )?);
                }
            }
        }
    }
    if p.culet_pct > 0.0 {
        let l = label("culet".into());
        let zcu = zc + p.culet_pct / 100.0 * rw * tb;
        planes.push(HalfSpace {
            n: [0.0, 0.0, -1.0],
            d: -zcu,
            label: l,
        });
    }
    let bound = 2.0 * spec.length.max(spec.width) + 4.0 * (z_table - zc);
    let poly = intersect(&planes, bound)?;

    // Maillage : éventail autour du centre de chaque face ; étiquettes utilisées seules.
    let mut used = vec![u32::MAX; labels.len()];
    let mut names = Vec::new();
    let mut positions: Vec<Point3> = poly
        .verts
        .iter()
        .map(|v| Point3::new(v[0], v[1], v[2]))
        .collect();
    let mut triangles = Vec::new();
    let mut face_ids = Vec::new();
    for (lab, f) in &poly.faces {
        let li = *lab as usize;
        if used[li] == u32::MAX {
            used[li] = names.len() as u32;
            names.push(labels[li].clone());
        }
        let id = used[li];
        let k = f.len() as f64;
        let c = f.iter().fold([0.0; 3], |s, &i| {
            let v = poly.verts[i];
            [s[0] + v[0] / k, s[1] + v[1] / k, s[2] + v[2] / k]
        });
        positions.push(Point3::new(c[0], c[1], c[2]));
        let ci = (positions.len() - 1) as u32;
        for i in 0..f.len() {
            triangles.push([ci, f[i] as u32, f[(i + 1) % f.len()] as u32]);
            face_ids.push(id);
        }
    }
    // Ordre stable des noms : celui de la construction.
    let mut order: Vec<u32> = (0..names.len() as u32).collect();
    let rank = |name: &str| labels.iter().position(|l| l == name).unwrap_or(usize::MAX);
    order.sort_by_key(|&i| rank(&names[i as usize]));
    let mut renum = vec![0u32; names.len()];
    for (new, &old) in order.iter().enumerate() {
        renum[old as usize] = new as u32;
    }
    let facets: Vec<String> = order.iter().map(|&i| names[i as usize].clone()).collect();
    for id in &mut face_ids {
        *id = renum[*id as usize];
    }
    let (top, bottom) = positions.iter().fold((f64::MIN, f64::MAX), |(hi, lo), v| {
        (hi.max(v.z), lo.min(v.z))
    });
    let mut gem = Gem {
        spec: *spec,
        positions,
        triangles,
        face_ids,
        facets,
        outline: Vec::new(),
        girdle_top: 0.0,
        girdle_bottom: 0.0,
        top,
        bottom,
        corners: Vec::new(),
        dims: GemDims {
            length_mm: spec.length,
            width_mm: spec.width,
            depth_mm: top - bottom,
            depth_pct: 0.0,
            crown_height_mm: 0.0,
            crown_height_pct: 0.0,
            pavilion_depth_mm: 0.0,
            pavilion_depth_pct: 0.0,
            girdle_mm: 0.0,
            table_mm: 0.0,
            ratio: spec.length / spec.width,
            pavilion_angle_deg: 90.0,
        },
    };
    // Contour publié pour les sertis : échantillonné aux mêmes directions que
    // l'ancienne construction (12 points par secteur), pour garder des parois et des
    // fraises au maillage simple.
    let k = 12 * m;
    let published: Vec<[f64; 2]> = (0..k)
        .map(|i| at(phase + 2.0 * PI * i as f64 / k as f64).0)
        .collect();
    super::gem::finish_dims(&mut gem, zt, zb, s_t * w, published);
    Some(gem)
}
