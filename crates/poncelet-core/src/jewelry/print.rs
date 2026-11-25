//! Printing a wax or resin model yourself (doc 23, A-20): orientation, places that need
//! a support, prongs without draft.
//!
//! Conception (français) : des **conseils**, pas des supports. Les supports se font dans
//! le logiciel de l'imprimante ; Poncelet dit seulement, d'après le livre blanc Formlabs
//! sur l'impression des bijoux (`PROVENANCE.md`, « Phase 3 ») :
//! - où la pièce a des **minima locaux** dans le sens d'impression : chacun commence une
//!   « île » qui s'imprimerait dans le vide et doit être supporté ;
//! - quelles **surfaces surplombent** : tournées vers le plateau et inclinées de moins de
//!   19° sur l'horizontale (fiche de conception Formlabs, Form 2) ;
//! - les **griffes sans dépouille** : parallèles au sens d'impression à moins de 5° près
//!   (« typiquement 5° suffisent ») ;
//! - l'**orientation** qui en demande le moins, parmi 26 directions (faces, arêtes et
//!   coins d'un cube) : la pièce inclinée plutôt qu'à plat, comme le conseille Formlabs.
//!   Le classement (griffes d'abord, puis surface en surplomb + 1 mm² par minimum
//!   local) est un choix d'ingénieur [EST].
//!
//! Le point de contact d'un support descend à 0,3 mm (PreForm) : c'est rappelé, pas
//! modélisé.

use kernel_api::Mesh;
use kernel_api::gustave_math::{Point3, Vec3};
use serde::Serialize;

/// Overhang angle (degrees from the horizontal) under which a face down needs supports
/// (Formlabs design specifications, Form 2).
pub const SELF_SUPPORT_DEG: f64 = 19.0;
/// Draft wanted on prongs and close walls (degrees, Formlabs jewellery guide).
pub const DRAFT_DEG: f64 = 5.0;
/// Smallest support touch point (mm, PreForm).
pub const SUPPORT_TIP_MM: f64 = 0.3;

/// An overhanging region of the model.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Region {
    /// Centre of the region (mm, part frame).
    pub at: [f64; 3],
    /// Area (mm²).
    pub area_mm2: f64,
}

/// How the model prints in one orientation.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Orientation {
    /// Direction away from the build plate, in the part frame (unit vector).
    pub up: [f64; 3],
    /// Angle between `up` and the part's +Z (degrees).
    pub tilt_deg: f64,
    /// Area of the faces that need supports (mm²).
    pub overhang_mm2: f64,
    /// Local minima (each starts an island and needs a support), part frame.
    pub minima: Vec<[f64; 3]>,
    /// Overhanging regions, largest first.
    pub regions: Vec<Region>,
    /// Prong axes within 5° of `up` (indices into the axes given).
    pub prongs_without_draft: usize,
    /// Score (lower is better).
    pub score: f64,
}

/// The 26 directions of the faces, edges and corners of a cube.
pub fn directions() -> Vec<Vec3> {
    let mut v = Vec::new();
    for x in -1i32..=1 {
        for y in -1i32..=1 {
            for z in -1i32..=1 {
                if (x, y, z) != (0, 0, 0)
                    && let Some(d) =
                        Vec3::new(f64::from(x), f64::from(y), f64::from(z)).normalized()
                {
                    v.push(d);
                }
            }
        }
    }
    v
}

/// Welded vertex index of each corner of each triangle.
fn welded(mesh: &Mesh) -> (Vec<Point3>, Vec<[usize; 3]>) {
    let map = kernel_api::weld_map(&mesh.positions, 1e-6);
    let tris = mesh
        .triangles
        .iter()
        .map(|t| t.map(|i| map[i as usize] as usize))
        .collect();
    (mesh.positions.clone(), tris)
}

/// Evaluates printing `mesh` with `up` pointing away from the plate; `prongs` are the
/// unit axes of the prongs of the model.
pub fn evaluate(mesh: &Mesh, up: Vec3, prongs: &[Vec3]) -> Orientation {
    let (pts, tris) = welded(mesh);
    let h = |i: usize| {
        let p = pts[i];
        p.x * up.x + p.y * up.y + p.z * up.z
    };
    // Voisins de chaque sommet soudé.
    let mut nb: Vec<Vec<usize>> = vec![Vec::new(); pts.len()];
    for t in &tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if a != b {
                nb[a].push(b);
                nb[b].push(a);
            }
        }
    }
    let mut minima: Vec<Point3> = Vec::new();
    for i in 0..pts.len() {
        // Aucun voisin plus bas : un sommet seul, ou une arête ou un plat le plus bas.
        if nb[i].is_empty() || nb[i].iter().any(|&j| h(j) < h(i) - 1e-9) {
            continue;
        }
        // Le point le plus bas, posé sur ses supports, compte aussi.
        let p = pts[i];
        if minima.iter().all(|m| m.distance(p) > 0.5) {
            minima.push(p);
        }
    }
    // Faces en surplomb, regroupées par arêtes communes.
    let cos_lim = SELF_SUPPORT_DEG.to_radians().cos();
    let down: Vec<bool> = tris
        .iter()
        .map(|t| {
            let n = (pts[t[1]] - pts[t[0]]).cross(pts[t[2]] - pts[t[0]]);
            match n.normalized() {
                Some(n) => -n.dot(up) > cos_lim,
                None => false,
            }
        })
        .collect();
    let mut owner: Vec<Vec<usize>> = vec![Vec::new(); pts.len()];
    for (k, t) in tris.iter().enumerate() {
        if down[k] {
            for &i in t {
                owner[i].push(k);
            }
        }
    }
    let mut seen = vec![false; tris.len()];
    let mut regions = Vec::new();
    let mut overhang = 0.0;
    for start in 0..tris.len() {
        if !down[start] || seen[start] {
            continue;
        }
        let mut stack = vec![start];
        seen[start] = true;
        let (mut area, mut c) = (0.0, [0.0; 3]);
        while let Some(k) = stack.pop() {
            let t = tris[k];
            let a = (pts[t[1]] - pts[t[0]])
                .cross(pts[t[2]] - pts[t[0]])
                .length()
                / 2.0;
            area += a;
            for &i in &t {
                c[0] += a * pts[i].x / 3.0;
                c[1] += a * pts[i].y / 3.0;
                c[2] += a * pts[i].z / 3.0;
                for &o in &owner[i] {
                    if !seen[o] {
                        seen[o] = true;
                        stack.push(o);
                    }
                }
            }
        }
        overhang += area;
        if area > 1e-3 {
            regions.push(Region {
                at: [c[0] / area, c[1] / area, c[2] / area],
                area_mm2: area,
            });
        }
    }
    regions.sort_by(|a, b| b.area_mm2.total_cmp(&a.area_mm2));
    let cos_draft = DRAFT_DEG.to_radians().cos();
    let prongs_without_draft = prongs
        .iter()
        .filter(|a| a.dot(up).abs() > cos_draft)
        .count();
    let tilt = up.z.clamp(-1.0, 1.0).acos().to_degrees();
    let score = overhang + minima.len() as f64;
    Orientation {
        up: [up.x, up.y, up.z],
        tilt_deg: tilt,
        overhang_mm2: overhang,
        minima: minima.iter().map(|p| [p.x, p.y, p.z]).collect(),
        regions,
        prongs_without_draft,
        score,
    }
}

/// Every orientation, best first: prongs with a draft first, then the lowest score.
pub fn rank(mesh: &Mesh, prongs: &[Vec3]) -> Vec<Orientation> {
    let mut all: Vec<Orientation> = directions()
        .into_iter()
        .map(|d| evaluate(mesh, d, prongs))
        .collect();
    all.sort_by(|a, b| {
        a.prongs_without_draft
            .cmp(&b.prongs_without_draft)
            .then(a.score.total_cmp(&b.score))
    });
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Mesh {
        super::super::mesh::cuboid([0.0, 0.0, 0.0], [10.0, 10.0, 2.0])
            .mesh("cube", 0)
            .expect("cube")
    }

    #[test]
    fn a_flat_plate_prints_tilted_not_flat() {
        let m = cube();
        let flat = evaluate(&m, Vec3::Z, &[]);
        // À plat : tout le dessous surplombe (100 mm²).
        assert!((flat.overhang_mm2 - 100.0).abs() < 1e-6, "{flat:?}");
        let best = &rank(&m, &[])[0];
        assert!(best.overhang_mm2 < 1e-6, "{best:?}");
        assert!(best.tilt_deg > 10.0, "{best:?}");
        // Posée sur un coin : un seul minimum.
        assert_eq!(best.minima.len(), 1, "{best:?}");
    }

    #[test]
    fn a_prong_along_the_print_direction_has_no_draft() {
        let m = cube();
        let o = evaluate(&m, Vec3::Z, &[Vec3::Z]);
        assert_eq!(o.prongs_without_draft, 1);
        let best = &rank(&m, &[Vec3::Z])[0];
        assert_eq!(best.prongs_without_draft, 0);
    }
}
