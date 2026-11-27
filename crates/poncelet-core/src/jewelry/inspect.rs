//! Mesh measurements for jewellery checks: separate shells, stone points inside the
//! metal, local wall thickness.
//!
//! Conception (français, doc 23 A-01 et E-01) : ces mesures servent au contrôle
//! « Vérifier avant la fonte » et aux tests des sertis.
//! - **Coques** : composantes connexes du maillage (triangles reliés par leurs
//!   sommets). Plus d'une coque = un grain ou une pièce qui flotte : la fonderie refuse
//!   le fichier ou la pièce sort en morceaux.
//! - **Pierre dans le métal** : des points pris sur la surface de la pierre, rentrés de
//!   `inset` vers l'intérieur, sont testés dans le solide du métal. Un point dedans =
//!   le métal coupe la pierre (siège faux).
//! - **Épaisseur locale** : depuis le centre de chaque triangle, un rayon part vers
//!   l'intérieur ; la distance jusqu'à la surface opposée est l'épaisseur du métal à
//!   cet endroit (diamètre d'un fil, épaisseur d'une paroi).
//!
//! Les rayons passent par un arbre de boîtes (BVH) : quelques millisecondes pour un
//! bijou de 20 000 triangles.

use kernel_api::Mesh;
use kernel_api::gustave_math::{Point3, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy)]
struct Aabb {
    min: [f64; 3],
    max: [f64; 3],
}

impl Aabb {
    fn empty() -> Self {
        Aabb {
            min: [f64::INFINITY; 3],
            max: [f64::NEG_INFINITY; 3],
        }
    }

    fn add(&mut self, p: Point3) {
        for (k, v) in [p.x, p.y, p.z].into_iter().enumerate() {
            self.min[k] = self.min[k].min(v);
            self.max[k] = self.max[k].max(v);
        }
    }

    /// `true` when the ray `o + t·d` (`inv` = 1 / d) meets the box before `tmax`.
    fn hit(&self, o: [f64; 3], inv: [f64; 3], tmax: f64) -> bool {
        let (mut t0, mut t1) = (0.0_f64, tmax);
        for k in 0..3 {
            let a = (self.min[k] - o[k]) * inv[k];
            let b = (self.max[k] - o[k]) * inv[k];
            let (a, b) = if a <= b { (a, b) } else { (b, a) };
            // NaN (rayon parallèle sur un bord) : on garde la boîte.
            if !a.is_nan() {
                t0 = t0.max(a);
            }
            if !b.is_nan() {
                t1 = t1.min(b);
            }
            if t0 > t1 + 1e-12 {
                return false;
            }
        }
        true
    }
}

#[derive(Debug, Clone)]
struct Node {
    bbox: Aabb,
    /// Leaf: range in `order`; inner node: `left` child index, `count == 0`.
    start: usize,
    count: usize,
    left: usize,
}

/// Bounding-volume tree over the triangles of a mesh, for ray casts.
#[derive(Debug, Clone)]
pub struct Bvh {
    tris: Vec<[Point3; 3]>,
    order: Vec<usize>,
    nodes: Vec<Node>,
}

impl Bvh {
    /// Tree of the triangles of `mesh` (degenerate triangles are skipped).
    pub fn new(mesh: &Mesh) -> Self {
        let tris: Vec<[Point3; 3]> = (0..mesh.triangle_count())
            .map(|i| mesh.triangle(i))
            .filter(|t| (t[1] - t[0]).cross(t[2] - t[0]).length() > 1e-14)
            .collect();
        let mut order: Vec<usize> = (0..tris.len()).collect();
        let centre = |t: &[Point3; 3]| {
            [
                (t[0].x + t[1].x + t[2].x) / 3.0,
                (t[0].y + t[1].y + t[2].y) / 3.0,
                (t[0].z + t[1].z + t[2].z) / 3.0,
            ]
        };
        let mut nodes = Vec::new();
        // Construction itérative : (nœud, début, fin).
        nodes.push(Node {
            bbox: Aabb::empty(),
            start: 0,
            count: 0,
            left: 0,
        });
        let mut stack = vec![(0usize, 0usize, tris.len())];
        while let Some((ni, s, e)) = stack.pop() {
            let mut bb = Aabb::empty();
            let mut cb = Aabb::empty();
            for &i in &order[s..e] {
                for p in tris[i] {
                    bb.add(p);
                }
                let c = centre(&tris[i]);
                cb.add(Point3::new(c[0], c[1], c[2]));
            }
            // Boîtes un peu élargies : un rayon pile sur une arête (x = 0 d'un anneau,
            // 6e-17 en flottant) ne doit pas passer entre deux boîtes.
            for k in 0..3 {
                bb.min[k] -= 1e-7;
                bb.max[k] += 1e-7;
            }
            nodes[ni].bbox = bb;
            if e - s <= 4 {
                nodes[ni].start = s;
                nodes[ni].count = e - s;
                continue;
            }
            let ext = [
                cb.max[0] - cb.min[0],
                cb.max[1] - cb.min[1],
                cb.max[2] - cb.min[2],
            ];
            let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] {
                0
            } else if ext[1] >= ext[2] {
                1
            } else {
                2
            };
            order[s..e].sort_by(|&a, &b| centre(&tris[a])[axis].total_cmp(&centre(&tris[b])[axis]));
            let m = s + (e - s) / 2;
            let left = nodes.len();
            for _ in 0..2 {
                nodes.push(Node {
                    bbox: Aabb::empty(),
                    start: 0,
                    count: 0,
                    left: 0,
                });
            }
            nodes[ni].left = left;
            nodes[ni].count = 0;
            stack.push((left, s, m));
            stack.push((left + 1, m, e));
        }
        if tris.is_empty() {
            nodes[0].count = 0;
            nodes[0].left = 0;
        }
        Bvh { tris, order, nodes }
    }

    /// Calls `f(t)` for every crossing of the ray `o + t·d` (`t > 0`, up to `tmax`).
    /// Returns `false` when the ray grazes an edge (parity unreliable).
    fn cast(&self, o: Point3, d: Vec3, tmax: f64, f: &mut impl FnMut(f64, usize)) -> bool {
        if self.tris.is_empty() {
            return true;
        }
        let inv = [1.0 / d.x, 1.0 / d.y, 1.0 / d.z];
        let oa = [o.x, o.y, o.z];
        let mut clean = true;
        let mut stack = vec![0usize];
        while let Some(ni) = stack.pop() {
            let n = &self.nodes[ni];
            if !n.bbox.hit(oa, inv, tmax) {
                continue;
            }
            if n.count == 0 {
                if n.left != 0 {
                    stack.push(n.left);
                    stack.push(n.left + 1);
                }
                continue;
            }
            for &ti in &self.order[n.start..n.start + n.count] {
                let [a, b, c] = self.tris[ti];
                let e1 = b - a;
                let e2 = c - a;
                let h = d.cross(e2);
                let det = e1.dot(h);
                if det.abs() < 1e-14 {
                    continue;
                }
                let inv_det = 1.0 / det;
                let sv = o - a;
                let u = inv_det * sv.dot(h);
                let q = sv.cross(e1);
                let v = inv_det * d.dot(q);
                let t = inv_det * e2.dot(q);
                if t <= 1e-9 || t > tmax {
                    continue;
                }
                let eps = 1e-9;
                if u < -eps || v < -eps || u + v > 1.0 + eps {
                    continue;
                }
                // Sur une arête : la parité n'est plus sûre (deux triangles comptent le
                // même point), mais la distance l'est.
                if u < eps || v < eps || u + v > 1.0 - eps {
                    clean = false;
                }
                f(t, ti);
            }
        }
        clean
    }

    /// `true` when `p` is inside the closed mesh (parity along skew rays, majority
    /// vote when a ray grazes an edge).
    pub fn contains(&self, p: Point3) -> bool {
        const DIRS: [[f64; 3]; 3] = [
            [0.571_2, 0.307_4, 0.761_3],
            [-0.412_310_562_6, 0.836_660_026_5, 0.360_555_127_5],
            [0.267_261_241_9, -0.534_522_483_8, -0.801_783_725_7],
        ];
        let mut votes = 0;
        for d in DIRS {
            let mut hits = 0u32;
            let clean = self.cast(
                p,
                Vec3::new(d[0], d[1], d[2]),
                f64::INFINITY,
                &mut |_, _| hits += 1,
            );
            if clean {
                return hits % 2 == 1;
            }
            if hits % 2 == 1 {
                votes += 1;
            }
        }
        votes >= 2
    }

    /// Distance to the first surface along `o + t·d` (unit `d`), if any.
    pub fn first_hit(&self, o: Point3, d: Vec3, tmax: f64) -> Option<f64> {
        self.first_hit_normal(o, d, tmax).map(|(t, _)| t)
    }

    /// Distance and outward unit normal of the first surface along `o + t·d`.
    pub fn first_hit_normal(&self, o: Point3, d: Vec3, tmax: f64) -> Option<(f64, Vec3)> {
        let mut best: Option<(f64, usize)> = None;
        self.cast(o, d, tmax, &mut |t, ti| {
            if best.is_none_or(|b| t < b.0) {
                best = Some((t, ti));
            }
        });
        let (t, ti) = best?;
        let [a, b, c] = self.tris[ti];
        let n = (b - a).cross(c - a).normalized()?;
        Some((t, n))
    }

    /// Every crossing distance along `o + t·d` (unsorted).
    pub fn hits(&self, o: Point3, d: Vec3, tmax: f64) -> Vec<f64> {
        let mut out = Vec::new();
        self.cast(o, d, tmax, &mut |t, _| out.push(t));
        out
    }
}

/// A connected shell of a mesh.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Shell {
    /// Triangles of the shell.
    pub triangles: usize,
    /// Enclosed volume (mm³; negative when turned inside out).
    pub volume_mm3: f64,
    /// Bounding box `[min, max]` (mm).
    pub bbox: [[f64; 3]; 2],
}

/// Connected shells of `mesh` (triangles joined through shared vertices), biggest
/// first.
pub fn shells(mesh: &Mesh) -> Vec<Shell> {
    let n = mesh.positions.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    // Sommets confondus (maillage non soudé) : on les rapproche par position.
    let mut by_pos: std::collections::HashMap<[i64; 3], usize> = std::collections::HashMap::new();
    for (i, p) in mesh.positions.iter().enumerate() {
        let k = [
            (p.x * 1e5).round() as i64,
            (p.y * 1e5).round() as i64,
            (p.z * 1e5).round() as i64,
        ];
        if let Some(&j) = by_pos.get(&k) {
            let (a, b) = (find(&mut parent, i), find(&mut parent, j));
            parent[a] = b;
        } else {
            by_pos.insert(k, i);
        }
    }
    for t in &mesh.triangles {
        let [a, b, c] = t.map(|i| i as usize);
        let ra = find(&mut parent, a);
        let rb = find(&mut parent, b);
        parent[rb] = ra;
        let rc = find(&mut parent, c);
        let ra = find(&mut parent, a);
        parent[rc] = ra;
    }
    let mut groups: std::collections::BTreeMap<usize, (usize, f64, Aabb)> =
        std::collections::BTreeMap::new();
    for (ti, t) in mesh.triangles.iter().enumerate() {
        let root = find(&mut parent, t[0] as usize);
        let [a, b, c] = mesh.triangle(ti);
        let e = groups.entry(root).or_insert((0, 0.0, Aabb::empty()));
        e.0 += 1;
        e.1 += (a - Point3::ORIGIN).dot((b - Point3::ORIGIN).cross(c - Point3::ORIGIN)) / 6.0;
        for p in [a, b, c] {
            e.2.add(p);
        }
    }
    let mut out: Vec<Shell> = groups
        .into_values()
        .map(|(triangles, volume_mm3, bb)| Shell {
            triangles,
            volume_mm3,
            bbox: [bb.min, bb.max],
        })
        .collect();
    out.sort_by(|a, b| b.volume_mm3.abs().total_cmp(&a.volume_mm3.abs()));
    out
}

/// Points of a stone found inside the metal.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Penetration {
    /// Points tested (on the stone surface, pushed inward by the inset).
    pub tested: usize,
    /// Points inside the metal.
    pub inside: usize,
    /// Deepest penetration found (mm, lower bound: largest inset still inside).
    pub depth_mm: f64,
}

/// Sample points on the surface of a mesh, pushed `inset` inwards along the triangle
/// normals: three points near the corners and the centre of every triangle.
fn surface_samples(mesh: &Mesh, inset: f64) -> Vec<(Point3, Vec3)> {
    let mut out = Vec::new();
    for ti in 0..mesh.triangle_count() {
        let [a, b, c] = mesh.triangle(ti);
        let nrm = (b - a).cross(c - a);
        let l = nrm.length();
        if l < 1e-14 {
            continue;
        }
        let n = nrm * (1.0 / l);
        let g = Point3::new(
            (a.x + b.x + c.x) / 3.0,
            (a.y + b.y + c.y) / 3.0,
            (a.z + b.z + c.z) / 3.0,
        );
        for p in [a, b, c] {
            let q = p + (g - p) * 0.1;
            out.push((q - n * inset, n));
        }
        out.push((g - n * inset, n));
    }
    out
}

/// How much of `stone` lies inside `metal` (`inset`: how far inside the stone the
/// tested points are, e.g. 0.01 mm to ignore contact).
pub fn stone_in_metal(stone: &Mesh, metal: &Bvh, inset: f64) -> Penetration {
    let samples = surface_samples(stone, inset);
    let mut p = Penetration {
        tested: samples.len(),
        ..Penetration::default()
    };
    for (q, n) in samples {
        if !metal.contains(q) {
            continue;
        }
        p.inside += 1;
        let mut depth = inset;
        for d in [0.02, 0.05, 0.1, 0.2, 0.5, 1.0] {
            if d > inset && metal.contains(q - n * (d - inset)) {
                depth = d;
            }
        }
        p.depth_mm = p.depth_mm.max(depth);
    }
    p
}

/// Tolerance of the thickness measure (mm): faceted wires and beads.
pub const THIN_TOLERANCE: f64 = 0.03;

/// A place where the metal is thinner than asked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ThinSpot {
    /// Centre of the zone (mm, world).
    pub at: [f64; 3],
    /// Thinnest measure in the zone (mm).
    pub thickness_mm: f64,
    /// Surface of the zone (mm²).
    pub area_mm2: f64,
    /// Thickest measure in the zone (mm).
    #[serde(default)]
    pub max_mm: f64,
    /// Share of the zone (by area, 0 to 1) whose thickness grows quickly a little way
    /// along the surface: a tapered edge (the rim of a seat, a cut prong tip) rather
    /// than a thin wall or wire, which keep their thickness (doc 24, F-03).
    #[serde(default)]
    pub tapered: f64,
}

/// Distance along the surface at which the taper of a thin place is probed (mm).
pub const TAPER_PROBE: f64 = 0.3;
/// Growth of the thickness over [`TAPER_PROBE`] above which a thin place is a tapered
/// edge (mm; a wedge of about 20°).
pub const TAPER_GROWTH: f64 = 0.1;

/// Zones of `mesh` thinner than `min` (mm): rays cast inwards from the triangle
/// centres; nearby thin triangles are grouped (zones under `min_area` mm² are
/// ignored: knife edges of a few triangles).
pub fn thin_spots(mesh: &Mesh, bvh: &Bvh, min: f64, min_area: f64) -> Vec<ThinSpot> {
    let mut thin: Vec<(Point3, f64, f64, bool)> = Vec::new();
    for ti in 0..mesh.triangle_count() {
        let [a, b, c] = mesh.triangle(ti);
        let nrm = (b - a).cross(c - a);
        let l = nrm.length();
        if l < 1e-12 {
            continue;
        }
        let n = nrm * (1.0 / l);
        let g = Point3::new(
            (a.x + b.x + c.x) / 3.0,
            (a.y + b.y + c.y) / 3.0,
            (a.z + b.z + c.z) / 3.0,
        );
        let o = g - n * 1e-6;
        // 30 µm de tolérance (sous l'épaisseur d'une couche d'impression de cire) : un fil
        // ou un grain à facettes mesure un peu moins que son diamètre depuis le centre
        // d'une facette.
        if let Some(t) = bvh.first_hit(o, n * -1.0, min - THIN_TOLERANCE) {
            // Arête effilée : un peu plus loin sur la surface, l'épaisseur croît vite.
            let e1 = (b - a).normalized().unwrap_or(Vec3::new(1.0, 0.0, 0.0));
            let e2 = n.cross(e1);
            let grows = (0..6).any(|k| {
                let (sa, ca) = (std::f64::consts::TAU * k as f64 / 6.0).sin_cos();
                let q = o + (e1 * ca + e2 * sa) * TAPER_PROBE;
                bvh.first_hit(q, n * -1.0, 3.0)
                    .is_some_and(|tq| tq - t > TAPER_GROWTH)
            });
            thin.push((g, t, l / 2.0, grows));
        }
    }
    group_thin(&thin, 0.5, min_area)
}

/// Groups thin triangles `(centre, thickness, area, tapered)`: two triangles closer than
/// `radius` to the first one of a zone are in that zone; zones under `min_area` mm² are
/// dropped.
fn group_thin(thin: &[(Point3, f64, f64, bool)], radius: f64, min_area: f64) -> Vec<ThinSpot> {
    let mut zones: Vec<(Vec<usize>, Point3)> = Vec::new();
    for (i, (p, _, _, _)) in thin.iter().enumerate() {
        match zones.iter_mut().find(|(_, c)| (*c - *p).length() < radius) {
            Some(z) => z.0.push(i),
            None => zones.push((vec![i], *p)),
        }
    }
    let mut out: Vec<ThinSpot> = zones
        .into_iter()
        .filter_map(|(ids, _)| {
            let area: f64 = ids.iter().map(|&i| thin[i].2).sum();
            if area < min_area {
                return None;
            }
            let (mut x, mut y, mut z, mut tmin, mut tmax, mut taper) =
                (0.0, 0.0, 0.0, f64::INFINITY, 0.0_f64, 0.0);
            for &i in &ids {
                let (p, t, w, grows) = thin[i];
                x += p.x * w;
                y += p.y * w;
                z += p.z * w;
                tmin = tmin.min(t);
                tmax = tmax.max(t);
                if grows {
                    taper += w;
                }
            }
            Some(ThinSpot {
                at: [x / area, y / area, z / area],
                thickness_mm: tmin,
                area_mm2: area,
                max_mm: tmax,
                tapered: taper / area,
            })
        })
        .collect();
    out.sort_by(|a, b| a.thickness_mm.total_cmp(&b.thickness_mm));
    out
}

/// Zones of `mesh` that are **sheets** thinner than `min` (mm): thin across, and wide
/// in every direction along the surface (a plate, a flat shank; not a wire, a prong or
/// the rim of a seat). `skip` leaves out the triangles around the stones (setting
/// metal, checked against the detail minimum). Doc 24, F-06: the structural wall
/// minimum is measured on the mesh, not only on the typed thickness of a ring.
pub fn thin_sheets(
    mesh: &Mesh,
    bvh: &Bvh,
    min: f64,
    skip: &dyn Fn([f64; 3]) -> bool,
) -> Vec<ThinSpot> {
    let wide = (3.0 * min).max(2.0);
    let mut thin: Vec<(Point3, f64, f64, bool)> = Vec::new();
    for ti in 0..mesh.triangle_count() {
        let [a, b, c] = mesh.triangle(ti);
        let nrm = (b - a).cross(c - a);
        let l = nrm.length();
        if l < 1e-12 {
            continue;
        }
        let n = nrm * (1.0 / l);
        let g = Point3::new(
            (a.x + b.x + c.x) / 3.0,
            (a.y + b.y + c.y) / 3.0,
            (a.z + b.z + c.z) / 3.0,
        );
        if skip([g.x, g.y, g.z]) {
            continue;
        }
        let Some(t) = bvh.first_hit(g - n * 1e-6, n * -1.0, min - THIN_TOLERANCE) else {
            continue;
        };
        // Au milieu de l'épaisseur, la matière doit s'étendre loin dans les deux
        // directions de la surface.
        let mid = g - n * (0.5 * t);
        let e1 = (b - a).normalized().unwrap_or(Vec3::new(1.0, 0.0, 0.0));
        let e2 = n.cross(e1);
        let chord = |d: Vec3| {
            bvh.first_hit(mid, d, wide).unwrap_or(wide)
                + bvh.first_hit(mid, d * -1.0, wide).unwrap_or(wide)
        };
        if chord(e1) >= wide && chord(e2) >= wide {
            thin.push((g, t, l / 2.0, false));
        }
    }
    group_thin(&thin, 2.0, 0.5)
}

/// Smallest distance from the vertices of `a` to the surface of `b`, approximated
/// by rays along the vertex directions (mm; 0 when they overlap).
pub fn gap_between(a: &Mesh, b: &Bvh, b_mesh: &Mesh, limit: f64) -> f64 {
    let mut best = limit;
    for p in &a.positions {
        if b.contains(*p) {
            return 0.0;
        }
    }
    // Distance point–triangle exacte, sur les triangles proches seulement.
    let bb = b_mesh.bbox();
    for p in &a.positions {
        if p.x < bb.min.x - limit
            || p.y < bb.min.y - limit
            || p.z < bb.min.z - limit
            || p.x > bb.max.x + limit
            || p.y > bb.max.y + limit
            || p.z > bb.max.z + limit
        {
            continue;
        }
        for ti in 0..b_mesh.triangle_count() {
            let t = b_mesh.triangle(ti);
            best = best.min(point_triangle_distance(*p, t));
        }
    }
    best
}

/// Distance from `p` to the triangle `t`.
pub fn point_triangle_distance(p: Point3, t: [Point3; 3]) -> f64 {
    let [a, b, c] = t;
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return ap.length();
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return bp.length();
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (p - (a + ab * v)).length();
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return cp.length();
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (p - (a + ac * w)).length();
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (p - (b + (c - b) * w)).length();
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    (p - (a + ab * v + ac * w)).length()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jewelry::mesh::{cuboid, sphere};

    #[test]
    fn a_box_is_one_shell_and_contains_its_centre() {
        let m = cuboid([0.0, 0.0, 0.0], [2.0, 1.0, 1.0])
            .mesh("B", 0)
            .expect("mesh");
        assert_eq!(shells(&m).len(), 1);
        let b = Bvh::new(&m);
        assert!(b.contains(Point3::new(1.0, 0.5, 0.5)));
        assert!(!b.contains(Point3::new(3.0, 0.5, 0.5)));
        // Épaisseur 1 mm partout : rien sous 0,8 mm, tout sous 1,2 mm.
        assert!(thin_spots(&m, &b, 0.8, 0.0).is_empty());
        assert!(!thin_spots(&m, &b, 1.2, 0.0).is_empty());
        let mut two = m.clone();
        two.append(
            &sphere(Point3::new(5.0, 0.0, 0.0), 0.3, 12)
                .mesh("S", 0)
                .expect("s"),
        );
        assert_eq!(shells(&two).len(), 2);
    }
}
