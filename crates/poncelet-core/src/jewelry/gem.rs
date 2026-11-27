//! Parametric gemstone geometry: a closed faceted mesh from a cut, its plan dimensions
//! and its proportions.
//!
//! Conception (français) : repère de la pierre — origine au centre du **rondiste**
//! (milieu de son épaisseur), table vers `+Z`, longueur le long de `X`, largeur le long
//! de `Y`. La pointe d'une poire, d'un cœur ou d'une navette est du côté `+X`.
//!
//! - Famille brillant : on construit un rond brillant **normalisé** (largeur 1) facette
//!   par facette, chaque facette étant un plan défini par ses points caractéristiques
//!   (coin de table, pointe d'étoile, point de rondiste…) ; le rondiste est échantillonné
//!   entre ces points et sa hauteur suit le plan des demi-facettes (rondiste festonné,
//!   comme sur une vraie pierre). Chaque point est ensuite **projeté sur le contour** de
//!   la taille : un point à la fraction `f` du rayon, à l'angle `ψ`, devient `f · P(ψ)`,
//!   où `P(ψ)` est le point du contour dans la direction `(L cos ψ, W sin ψ)` ; les
//!   hauteurs sont multipliées par la largeur. Pour un rond comme pour un ovale (affinité)
//!   les facettes restent planes ; pour les autres contours elles le sont presque (une
//!   facette reste une seule face nommée).
//! - Famille à degrés : anneaux successifs parallèles au contour (coins coupés à 45°),
//!   gradins de pente décroissante vers la table et vers la quille.
//! - Cabochon, briolette, rose : profils de révolution (ellipse, goutte, dôme).
//!
//! Les faces sont nommées par leur rang dans la liste `facets` (`<fonction>/imported[i]`,
//! comme un corps importé) ; cette liste donne le nom de chaque facette (`table`,
//! `star[3]`, `pavilion[0]`…), stable tant que la taille et le nombre de gradins ne
//! changent pas.

use super::cut::{Cut, Family, Outline, Proportions};
use super::shape::{Quality, Shape, ShapeParams};
use kernel_api::gustave_math::Point3;
use kernel_api::{FaceRole, Mesh, TopoId};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Full definition of a stone to build.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GemSpec {
    /// The cut.
    pub cut: Cut,
    /// Length (mm): along X; the diameter of a round stone; the total height of a
    /// briolette; the side of a trillion.
    pub length: f64,
    /// Width (mm): along Y (the height of a trillion's triangle).
    pub width: f64,
    /// Width of the narrow end of a tapered baguette (mm).
    pub width2: f64,
    /// Proportions.
    pub proportions: Proportions,
    /// Advanced shape (outline, pavilion layout); unset values: the cut's.
    #[serde(default)]
    pub shape: ShapeParams,
    /// Cutting quality the default proportions come from.
    #[serde(default)]
    pub quality: Quality,
}

/// A suggested place for a prong: a point of the girdle outline.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Corner {
    /// Position on the girdle outline (mm, plan).
    pub at: [f64; 2],
    /// Outward direction (unit, plan).
    pub dir: [f64; 2],
    /// A sharp point that must be protected (V prong).
    pub pointed: bool,
}

/// Main dimensions of a built stone (mm and percent of the width).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GemDims {
    /// Length (mm).
    pub length_mm: f64,
    /// Width (mm).
    pub width_mm: f64,
    /// Total depth, table to culet (mm).
    pub depth_mm: f64,
    /// Total depth, % of the width.
    pub depth_pct: f64,
    /// Crown height, girdle top to table (mm).
    pub crown_height_mm: f64,
    /// Crown height, % of the width.
    pub crown_height_pct: f64,
    /// Pavilion depth, girdle bottom to culet (mm).
    pub pavilion_depth_mm: f64,
    /// Pavilion depth, % of the width.
    pub pavilion_depth_pct: f64,
    /// Girdle thickness (mm).
    pub girdle_mm: f64,
    /// Table width (mm, 0 without table).
    pub table_mm: f64,
    /// Length / width ratio.
    pub ratio: f64,
    /// Average pavilion angle from the girdle plane (degrees; 90 for a flat back).
    pub pavilion_angle_deg: f64,
}

/// A built stone.
#[derive(Debug, Clone)]
pub struct Gem {
    /// The definition it was built from.
    pub spec: GemSpec,
    /// Vertices (mm, stone frame).
    pub positions: Vec<Point3>,
    /// Triangles (outward).
    pub triangles: Vec<[u32; 3]>,
    /// Facet number of every triangle.
    pub face_ids: Vec<u32>,
    /// Facet names, by number.
    pub facets: Vec<String>,
    /// Girdle outline in plan (mm, counter-clockwise).
    pub outline: Vec<[f64; 2]>,
    /// Height of the girdle top (mm).
    pub girdle_top: f64,
    /// Height of the girdle bottom (mm).
    pub girdle_bottom: f64,
    /// Height of the table or top (mm).
    pub top: f64,
    /// Height of the culet or bottom (mm).
    pub bottom: f64,
    /// Suggested prong places (corners and points; empty for smooth outlines).
    pub corners: Vec<Corner>,
    /// Main dimensions.
    pub dims: GemDims,
}

impl Gem {
    /// Closed mesh with faces named `<feature>/imported[i]` (`i`: facet number).
    pub fn mesh(&self, feature: &str) -> Result<Mesh, String> {
        let faces = (0..self.facets.len() as u32)
            .map(|index| TopoId::new(feature, FaceRole::Imported { index }))
            .collect();
        Mesh::new(
            self.positions.clone(),
            self.triangles.clone(),
            self.face_ids.clone(),
            faces,
        )
        .map_err(|e| e.to_string())
    }

    /// Enclosed volume (mm³).
    pub fn volume(&self) -> f64 {
        let mut v = 0.0;
        for t in &self.triangles {
            let [a, b, c] = t.map(|i| self.positions[i as usize]);
            v += (a - Point3::ORIGIN).dot((b - Point3::ORIGIN).cross(c - Point3::ORIGIN));
        }
        v / 6.0
    }

    /// Largest radial fraction of the stone's horizontal section at height `z`: the
    /// section fits in the girdle outline scaled by this factor (0 outside the stone).
    pub fn section_scale(&self, z: f64) -> f64 {
        let mut best: f64 = 0.0;
        let mut test = |x: f64, y: f64| {
            let r = (x * x + y * y).sqrt();
            if r < 1e-12 {
                return;
            }
            let reach = self.reach(y.atan2(x));
            if reach > 1e-12 {
                best = best.max(r / reach);
            }
        };
        for t in &self.triangles {
            let p = t.map(|i| self.positions[i as usize]);
            for k in 0..3 {
                let (a, b) = (p[k], p[(k + 1) % 3]);
                if (a.z - z) * (b.z - z) <= 0.0 && (a.z - b.z).abs() > 1e-12 {
                    let u = (z - a.z) / (b.z - a.z);
                    test(a.x + (b.x - a.x) * u, a.y + (b.y - a.y) * u);
                } else if (a.z - z).abs() <= 1e-12 {
                    test(a.x, a.y);
                }
            }
        }
        best
    }

    /// Envelope of the stone: `(z, scale)` from the culet to the table, the stone
    /// fitting inside the girdle outline scaled by `scale` at every height between
    /// consecutive levels (with a 2 % margin for curved profiles).
    pub fn envelope(&self) -> Vec<[f64; 2]> {
        let mut out = Vec::new();
        let levels =
            |z0: f64, z1: f64, n: usize| (0..=n).map(move |k| z0 + (z1 - z0) * k as f64 / n as f64);
        let pav: Vec<f64> = levels(self.bottom, self.girdle_bottom, 12).collect();
        // Couronne : 24 niveaux. La section décroît vers la table ; le plus large des deux
        // bouts de chaque intervalle la contient donc sans marge, et la fraise qui suit la
        // couronne colle à la pierre (lèvre d'un clos serti, doc 23 E-02).
        let crown: Vec<f64> = levels(self.girdle_top, self.top, 24).collect();
        for (i, &z) in pav.iter().enumerate() {
            // Profil bombé : on prend le plus large des deux niveaux voisins.
            let next = pav.get(i + 1).copied().unwrap_or(z);
            let s = self
                .section_scale(z)
                .max(self.section_scale(next) * if i + 1 < pav.len() { 1.0 } else { 0.0 });
            let s = if i + 1 == pav.len() {
                1.0
            } else {
                (s * 1.02).min(1.0)
            };
            out.push([z, s.max(0.02)]);
        }
        if self.girdle_top > self.girdle_bottom + 1e-9 {
            out.push([self.girdle_top, 1.0]);
        }
        for (i, &z) in crown.iter().enumerate().skip(1) {
            let prev = crown[i - 1];
            let s = self
                .section_scale(prev - 1e-9)
                .max(self.section_scale(z - 1e-9));
            out.push([z, s.clamp(0.02, 1.0)]);
        }
        out
    }

    /// Half-extent of the girdle outline in direction `(cos a, sin a)` from the centre
    /// (mm).
    pub fn reach(&self, a: f64) -> f64 {
        ray_cast(&self.outline, [a.cos(), a.sin()]).unwrap_or(0.0)
    }
}

/// Error of an impossible stone definition.
#[derive(Debug, Clone, PartialEq)]
pub struct GemError {
    /// Property at fault.
    pub key: &'static str,
    /// Explanation.
    pub message: String,
}

fn bad(key: &'static str, message: impl Into<String>) -> GemError {
    GemError {
        key,
        message: message.into(),
    }
}

impl GemSpec {
    /// A stone of `cut` with its default proportions; `width` defaults from the
    /// usual ratio of the cut (equal to `length` for round and square cuts).
    pub fn new(cut: Cut, length: f64, width: Option<f64>) -> Self {
        let info = cut.info();
        let width = width.unwrap_or(match cut {
            Cut::Trillion => length * 0.866,
            Cut::Briolette => length / info.ratio,
            _ => length / info.ratio,
        });
        GemSpec {
            cut,
            length,
            width,
            width2: width * 0.6,
            proportions: info.defaults,
            shape: ShapeParams::default(),
            quality: Quality::Precision,
        }
    }

    /// The same stone with the default proportions of `quality` (commercial: deeper
    /// bulged pavilion, thicker girdle). Proportions given afterwards still override.
    pub fn with_quality(mut self, quality: Quality) -> Self {
        self.quality = quality;
        let base = self.cut.info().defaults;
        if quality == Quality::Commercial {
            self.proportions = super::shape::commercial(self.cut, base);
            self.shape = super::shape::commercial_shape(self.cut, self.shape);
        } else {
            self.proportions = base;
        }
        self
    }

    /// Resolved advanced shape (defaults of the cut where unset).
    pub fn shape(&self) -> Shape {
        self.shape.resolve(self.cut, self.length / self.width)
    }

    /// `true` for cuts whose length is their long side (oval, pear, marquise,
    /// emerald, baguettes, radiant, cushion, oval cabochon).
    pub fn long_cut(cut: Cut) -> bool {
        matches!(
            cut,
            Cut::Oval
                | Cut::Pear
                | Cut::Marquise
                | Cut::Emerald
                | Cut::Baguette
                | Cut::TaperedBaguette
                | Cut::CabochonOval
                | Cut::Radiant
                | Cut::Cushion
        )
    }

    /// Swaps length and width when the width was given as the longer side of a long
    /// cut (doc 23, E-08: the depth is taken from the width, an oval of 5 × 7 weighed
    /// 40 % too much). Returns `true` when swapped: the stone is then turned by 90°.
    pub fn swap_if_wider(&mut self) -> bool {
        if Self::long_cut(self.cut) && self.width > self.length * (1.0 + 1e-9) {
            std::mem::swap(&mut self.length, &mut self.width);
            if self.cut == Cut::TaperedBaguette {
                self.width2 = self.width2.min(self.width * 0.95);
            }
            true
        } else {
            false
        }
    }

    /// Checks the definition (sizes positive, proportions possible).
    pub fn check(&self) -> Result<(), GemError> {
        let p = &self.proportions;
        let finite = |x: f64| x.is_finite();
        if !(finite(self.length) && self.length > 0.0) {
            return Err(bad("length", "the length must be positive"));
        }
        if !(finite(self.width) && self.width > 0.0) {
            return Err(bad("width", "the width must be positive"));
        }
        if self.length > 1000.0 || self.width > 1000.0 {
            return Err(bad("length", "a stone is at most 1000 mm long"));
        }
        // Un rond n'a qu'un diamètre (doc 23, E-24) : une largeur différente demande
        // un ovale.
        if matches!(self.cut, Cut::Round | Cut::Rose | Cut::CabochonRound)
            && (self.width / self.length - 1.0).abs() > 0.01
        {
            return Err(bad(
                "width",
                "a round stone has a single diameter: for a longer stone, choose the oval",
            ));
        }
        let family = self.cut.family();
        let pct = |key: &'static str, x: f64, lo: f64, hi: f64| {
            if finite(x) && x >= lo && x <= hi {
                Ok(())
            } else {
                Err(bad(
                    key,
                    format!("`{key}` must be between {lo} and {hi} (got {x})"),
                ))
            }
        };
        pct("girdle_pct", p.girdle_pct, 0.0, 20.0)?;
        super::shape::check(&self.shape(), self.cut).map_err(|(key, m)| bad(key, m))?;
        match family {
            Family::Brilliant => {
                pct("table_pct", p.table_pct, 20.0, 85.0)?;
                pct("crown_angle", p.crown_angle_deg, 10.0, 60.0)?;
                pct("pavilion_angle", p.pavilion_angle_deg, 25.0, 60.0)?;
                pct("star_pct", p.star_pct, 10.0, 90.0)?;
                pct("lower_half_pct", p.lower_half_pct, 30.0, 95.0)?;
                pct("culet_pct", p.culet_pct, 0.0, 10.0)?;
                if self.cut == Cut::Radiant {
                    pct("corner_pct", p.corner_pct, 1.0, 40.0)?;
                }
            }
            Family::Step => {
                pct("table_pct", p.table_pct, 20.0, 95.0)?;
                pct("crown_height_pct", p.crown_height_pct, 2.0, 40.0)?;
                pct("pavilion_depth_pct", p.pavilion_depth_pct, 10.0, 90.0)?;
                pct("culet_pct", p.culet_pct, 0.5, 20.0)?;
                pct("corner_pct", p.corner_pct, 0.0, 40.0)?;
                if !(1..=8).contains(&p.crown_steps) {
                    return Err(bad("crown_steps", "between 1 and 8 crown steps"));
                }
                if !(1..=8).contains(&p.pavilion_steps) {
                    return Err(bad("pavilion_steps", "between 1 and 8 pavilion steps"));
                }
                if self.cut == Cut::TaperedBaguette
                    && !(finite(self.width2) && self.width2 > 0.0 && self.width2 < self.width)
                {
                    return Err(bad(
                        "width2",
                        "the narrow end of a tapered baguette must be narrower than its width",
                    ));
                }
            }
            Family::Cabochon | Family::Rose => {
                pct("crown_height_pct", p.crown_height_pct, 5.0, 100.0)?;
            }
            Family::Briolette => {
                pct("crown_height_pct", p.crown_height_pct, 30.0, 90.0)?;
                if !(2..=8).contains(&p.crown_steps) || !(1..=6).contains(&p.pavilion_steps) {
                    return Err(bad("crown_steps", "2 to 8 rows above, 1 to 6 below"));
                }
            }
        }
        match self.cut.info().outline {
            Outline::Pear | Outline::Marquise if self.length <= self.width * 1.05 => Err(bad(
                "length",
                "a pear or marquise must be longer than it is wide (length / width > 1.05)",
            )),
            Outline::Heart if self.length < self.width * 0.6 || self.length > self.width * 1.6 => {
                Err(bad(
                    "length",
                    "a heart has a length / width ratio of 0.6 to 1.6",
                ))
            }
            _ => Ok(()),
        }
    }

    /// Builds the stone.
    pub fn build(&self) -> Result<Gem, GemError> {
        self.check()?;
        let mut gem = match self.cut.family() {
            Family::Brilliant if super::shape::planar_brilliant(self.cut) => {
                super::facets::planar_brilliant(self).ok_or_else(|| {
                    bad(
                        "pavilion_angle",
                        "these proportions do not close a stone (check the angles and the table)",
                    )
                })?
            }
            Family::Brilliant => brilliant(self),
            Family::Step => step(self),
            Family::Cabochon => cabochon(self),
            Family::Briolette => briolette(self),
            Family::Rose => rose(self),
        };
        gem.corners = corners(self);
        if self.cut.family() != Family::Briolette {
            fit_plan_size(&mut gem, self.length, self.width);
        }
        Ok(gem)
    }
}

/// Scales a built stone in plan so that its box is exactly `length` × `width` (doc 23,
/// E-21: three pavilion mains, a pear, a small trillion came out up to 4 % off). An
/// affine scaling keeps the facets planar; it is only applied for gaps of 0.2 to 10 %.
fn fit_plan_size(gem: &mut Gem, length: f64, width: f64) {
    let ext = |k: usize| {
        let (lo, hi) = gem
            .positions
            .iter()
            .map(|p| if k == 0 { p.x } else { p.y })
            .fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| {
                (a.0.min(v), a.1.max(v))
            });
        hi - lo
    };
    let (ex, ey) = (ext(0), ext(1));
    if ex <= 1e-9 || ey <= 1e-9 {
        return;
    }
    let (sx, sy) = (length / ex, width / ey);
    let off = |s: f64| (s - 1.0).abs() > 0.002 && (s - 1.0).abs() < 0.1;
    if !off(sx) && !off(sy) {
        return;
    }
    let (sx, sy) = (
        if off(sx) { sx } else { 1.0 },
        if off(sy) { sy } else { 1.0 },
    );
    for p in &mut gem.positions {
        p.x *= sx;
        p.y *= sy;
    }
    // Le contour publié (pour les sertis) est celui qu'on voulait : il garde sa taille.
}

// ---------------------------------------------------------------------------------
// Contours.

/// Dense plan outline of a cut (mm, counter-clockwise, centred).
pub fn outline_polygon(spec: &GemSpec) -> Vec<[f64; 2]> {
    let (a, b) = (spec.length / 2.0, spec.width / 2.0);
    let n = 256;
    let arc = |out: &mut Vec<[f64; 2]>, c: [f64; 2], r: f64, t0: f64, t1: f64, k: usize| {
        for i in 0..k {
            let t = t0 + (t1 - t0) * i as f64 / k as f64;
            out.push([c[0] + r * t.cos(), c[1] + r * t.sin()]);
        }
    };
    let mut out = Vec::new();
    if let Some(o) = super::shape::cut_outline(
        spec.cut,
        spec.length,
        spec.width,
        &spec.shape(),
        &spec.shape,
    ) {
        return o;
    }
    match spec.cut.info().outline {
        Outline::Ellipse => {
            for i in 0..n {
                let t = 2.0 * PI * i as f64 / n as f64;
                out.push([a * t.cos(), b * t.sin()]);
            }
        }
        Outline::Marquise => {
            // Arc supérieur passant par (±a, 0) et (0, b) : centre (0, −c).
            let c = (a * a - b * b) / (2.0 * b);
            let r = b + c;
            let t0 = (c / r).asin();
            arc(&mut out, [0.0, -c], r, t0, PI - t0, n / 2);
            arc(&mut out, [0.0, c], r, PI + t0, 2.0 * PI - t0, n / 2);
        }
        Outline::Pear => {
            // Bout rond de rayon b, flancs : arcs tangents passant par la pointe (a, 0).
            let cx = -a + b;
            let yc = ((a - cx).powi(2) - b * b) / (2.0 * b);
            let r = b + yc;
            let tip = (yc).atan2(a - cx);
            arc(&mut out, [cx, -yc], r, tip, PI / 2.0, n / 4);
            arc(&mut out, [cx, 0.0], b, PI / 2.0, 1.5 * PI, n / 2);
            arc(&mut out, [cx, yc], r, 1.5 * PI, 2.0 * PI - tip, n / 4);
        }
        Outline::Heart => {
            // Deux lobes de rayon 0,29·W tangents au bord gauche, pointe en (a, 0).
            let r = 0.29 * spec.width;
            let yu = b - r;
            let xl = -a + r;
            let tip = [a, 0.0];
            let (vx, vy) = (tip[0] - xl, tip[1] - yu);
            let d = (vx * vx + vy * vy).sqrt();
            let g = vy.atan2(vx) + (r / d).min(1.0).acos();
            // Angle du point de rebroussement vu du centre du lobe supérieur.
            let cleft_up = (-yu).atan2(-(r * r - yu * yu).max(0.0).sqrt());
            out.push(tip);
            let mut up = cleft_up;
            if up < g {
                up += 2.0 * PI;
            }
            arc(&mut out, [xl, yu], r, g, up, n / 2);
            // Lobe inférieur, symétrique.
            let low0 = -cleft_up;
            let mut low1 = -g;
            if low1 < low0 {
                low1 += 2.0 * PI;
            }
            arc(&mut out, [xl, -yu], r, low0, low1, n / 2);
            out.push([xl + r * low1.cos(), -yu + r * low1.sin()]);
        }
        Outline::Cushion => {
            let e = 2.0 / spec.shape().shoulders;
            for i in 0..n {
                let t = 2.0 * PI * i as f64 / n as f64;
                let (c, s) = (t.cos(), t.sin());
                out.push([
                    a * c.signum() * c.abs().powf(e),
                    b * s.signum() * s.abs().powf(e),
                ]);
            }
        }
        Outline::Rectangle => {
            out.extend([[a, -b], [a, b], [-a, b], [-a, -b]]);
        }
        Outline::Octagon => {
            let c = (spec.proportions.corner_pct / 100.0 * spec.width).min(0.49 * spec.width);
            out.extend(octagon(a, b, c));
        }
        Outline::Triangle => {
            // Côté `L`, hauteur `W`, centre de gravité à l'origine, côtés bombés.
            let h = spec.width;
            let v = [[0.0, 2.0 * h / 3.0], [-a, -h / 3.0], [a, -h / 3.0]];
            for i in 0..3 {
                let (p, q) = (v[i], v[(i + 1) % 3]);
                let len = ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2)).sqrt();
                // Flèche de 4 % du côté, vers l'extérieur.
                let s = 0.04 * len;
                let nrm = [(q[1] - p[1]) / len, -(q[0] - p[0]) / len];
                let k = n / 3;
                for j in 0..k {
                    let t = j as f64 / k as f64;
                    let bulge = 4.0 * s * t * (1.0 - t);
                    out.push([
                        p[0] + (q[0] - p[0]) * t + nrm[0] * bulge,
                        p[1] + (q[1] - p[1]) * t + nrm[1] * bulge,
                    ]);
                }
            }
        }
        Outline::Trapezoid => {
            let b2 = spec.width2 / 2.0;
            out.extend([[a, -b2], [a, b2], [-a, b], [-a, -b]]);
        }
    }
    out
}

/// Octagon of half-extents `a`, `b` with 45° corner cuts `c` (counter-clockwise).
fn octagon(a: f64, b: f64, c: f64) -> [[f64; 2]; 8] {
    [
        [a, -b + c],
        [a, b - c],
        [a - c, b],
        [-a + c, b],
        [-a, b - c],
        [-a, -b + c],
        [-a + c, -b],
        [a - c, -b],
    ]
}

/// Distance from the origin to the polygon along direction `d` (largest hit).
fn ray_cast(poly: &[[f64; 2]], d: [f64; 2]) -> Option<f64> {
    let n = poly.len();
    let mut best: Option<f64> = None;
    for i in 0..n {
        let p = poly[i];
        let q = poly[(i + 1) % n];
        let e = [q[0] - p[0], q[1] - p[1]];
        let den = d[0] * e[1] - d[1] * e[0];
        if den.abs() < 1e-15 {
            continue;
        }
        let t = (p[0] * e[1] - p[1] * e[0]) / den;
        let u = (p[0] * d[1] - p[1] * d[0]) / den;
        if t > 0.0 && (-1e-9..=1.0 + 1e-9).contains(&u) {
            best = Some(best.map_or(t, |b: f64| b.max(t)));
        }
    }
    best.map(|t| t * (d[0] * d[0] + d[1] * d[1]).sqrt())
}

/// Maps "parametric angles" to outline points.
struct Contour {
    poly: Vec<[f64; 2]>,
    ellipse: Option<(f64, f64)>,
    scaled: Option<(f64, f64)>,
}

impl Contour {
    fn new(spec: &GemSpec) -> Self {
        let outline = spec.cut.info().outline;
        Contour {
            poly: outline_polygon(spec),
            ellipse: (outline == Outline::Ellipse).then_some((spec.length / 2.0, spec.width / 2.0)),
            scaled: (outline != Outline::Triangle).then_some((spec.length, spec.width)),
        }
    }

    /// Outline point in the direction of parametric angle `psi`.
    fn at(&self, psi: f64) -> [f64; 2] {
        if let Some((a, b)) = self.ellipse {
            return [a * psi.cos(), b * psi.sin()];
        }
        let d = match self.scaled {
            Some((l, w)) => [l * psi.cos(), w * psi.sin()],
            None => [psi.cos(), psi.sin()],
        };
        let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
        let u = [d[0] / len, d[1] / len];
        let r = ray_cast(&self.poly, u).unwrap_or(0.0);
        [u[0] * r, u[1] * r]
    }
}

// ---------------------------------------------------------------------------------
// Assemblage des facettes.

/// Polyhedron under construction: vertices and labelled polygons.
#[derive(Default)]
struct Poly {
    pts: Vec<Point3>,
    labels: Vec<String>,
    faces: Vec<(u32, Vec<u32>)>,
}

impl Poly {
    fn v(&mut self, x: f64, y: f64, z: f64) -> u32 {
        self.pts.push(Point3::new(x, y, z));
        (self.pts.len() - 1) as u32
    }

    fn label(&mut self, name: String) -> u32 {
        self.labels.push(name);
        (self.labels.len() - 1) as u32
    }

    fn face(&mut self, label: u32, idx: Vec<u32>) {
        self.faces.push((label, idx));
    }

    /// Named polygon (one facet).
    fn facet(&mut self, name: String, idx: Vec<u32>) {
        let l = self.label(name);
        self.face(l, idx);
    }

    /// Triangulates: every polygon is oriented outward (seen from the stone axis) and
    /// fanned from its first vertex; `centre_fan` polygons get a centre vertex.
    fn finish(mut self, spec: &GemSpec, centre_fan: &[u32]) -> Gem {
        let (zmin, zmax) = self.pts.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| {
            (lo.min(p.z), hi.max(p.z))
        });
        let zmid = 0.5 * (zmin + zmax);
        let mut tris = Vec::new();
        let mut ids = Vec::new();
        let faces = std::mem::take(&mut self.faces);
        for (label, mut idx) in faces {
            idx.dedup();
            if idx.len() > 1 && idx.first() == idx.last() {
                idx.pop();
            }
            if idx.len() < 3 {
                continue;
            }
            let pts: Vec<Point3> = idx.iter().map(|&i| self.pts[i as usize]).collect();
            let (mut nx, mut ny, mut nz) = (0.0, 0.0, 0.0);
            let (mut cx, mut cy, mut cz) = (0.0, 0.0, 0.0);
            for i in 0..pts.len() {
                let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
                nx += (p.y - q.y) * (p.z + q.z);
                ny += (p.z - q.z) * (p.x + q.x);
                nz += (p.x - q.x) * (p.y + q.y);
                cx += p.x;
                cy += p.y;
                cz += p.z;
            }
            let k = pts.len() as f64;
            let (cx, cy, cz) = (cx / k, cy / k, cz / k);
            if nx * cx + ny * cy + nz * (cz - zmid) < 0.0 {
                idx.reverse();
            }
            if centre_fan.contains(&label) {
                let c = self.v(cx, cy, cz);
                for i in 0..idx.len() {
                    tris.push([c, idx[i], idx[(i + 1) % idx.len()]]);
                    ids.push(label);
                }
            } else {
                for i in 1..idx.len() - 1 {
                    tris.push([idx[0], idx[i], idx[i + 1]]);
                    ids.push(label);
                }
            }
        }
        Gem {
            spec: *spec,
            positions: self.pts,
            triangles: tris,
            face_ids: ids,
            facets: self.labels,
            outline: Vec::new(),
            girdle_top: 0.0,
            girdle_bottom: 0.0,
            top: zmax,
            bottom: zmin,
            corners: Vec::new(),
            dims: GemDims {
                length_mm: spec.length,
                width_mm: spec.width,
                depth_mm: zmax - zmin,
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
        }
    }
}

/// Fills the dimensions of a built stone.
pub(crate) fn finish_dims(
    g: &mut Gem,
    girdle_top: f64,
    girdle_bottom: f64,
    table_mm: f64,
    outline: Vec<[f64; 2]>,
) {
    let w = g.spec.width;
    g.girdle_top = girdle_top;
    g.girdle_bottom = girdle_bottom;
    g.outline = outline;
    let d = &mut g.dims;
    d.depth_mm = g.top - g.bottom;
    d.depth_pct = 100.0 * d.depth_mm / w;
    d.crown_height_mm = g.top - girdle_top;
    d.crown_height_pct = 100.0 * d.crown_height_mm / w;
    d.pavilion_depth_mm = girdle_bottom - g.bottom;
    d.pavilion_depth_pct = 100.0 * d.pavilion_depth_mm / w;
    d.girdle_mm = girdle_top - girdle_bottom;
    d.table_mm = table_mm;
    d.pavilion_angle_deg = if d.pavilion_depth_mm > 1e-9 {
        (d.pavilion_depth_mm / (w / 2.0)).atan().to_degrees()
    } else {
        90.0
    };
}

/// Height at `(x, y)` of the plane through three points.
fn plane_z(p: [f64; 3], q: [f64; 3], r: [f64; 3], x: f64, y: f64) -> f64 {
    let u = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
    let v = [r[0] - p[0], r[1] - p[1], r[2] - p[2]];
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    if n[2].abs() < 1e-15 {
        return p[2];
    }
    p[2] - (n[0] * (x - p[0]) + n[1] * (y - p[1])) / n[2]
}

// ---------------------------------------------------------------------------------
// Famille brillant.

fn brilliant(spec: &GemSpec) -> Gem {
    let p = &spec.proportions;
    let info = spec.cut.info();
    let m = info.mains as usize;
    let contour = Contour::new(spec);
    let w = spec.width;
    // Phase : une facette principale vers +X (pointe), ou vers un coin pour le triangle.
    let phase = if spec.cut == Cut::Trillion {
        PI / 6.0
    } else {
        0.0
    };
    let sector = 2.0 * PI / m as f64;
    let h = sector / 2.0;
    let r = 0.5;
    let g = p.girdle_pct / 100.0;
    let (zt, zb) = (g / 2.0, -g / 2.0);
    let ta = p.crown_angle_deg.to_radians().tan();
    let tb = p.pavilion_angle_deg.to_radians().tan();
    let rt = p.table_pct / 100.0 * r;
    let z_table = zt + (r - rt) * ta;
    let rte = rt * h.cos();
    let rs = rte + p.star_pct / 100.0 * (r - rte);
    let z_star = zt + (r - rs * h.cos()) * ta;
    let rl = r * (1.0 - p.lower_half_pct / 100.0);
    let z_low = zb - (r - rl * h.cos()) * tb;
    let z_culet_point = zb - r * tb;
    let rc = (p.culet_pct / 100.0 / 2.0).min(rl * 0.9);
    let z_culet = zb - (r - rc * h.cos()) * tb;
    // Échantillons du rondiste par demi-secteur (plus pour les contours allongés).
    let n = if spec.length / spec.width > 1.3 || spec.cut != Cut::Round {
        6
    } else {
        4
    };

    let mut poly = Poly::default();
    // Point normalisé (rayon, angle, hauteur) → sommet réel.
    let put = |poly: &mut Poly, rho: f64, psi: f64, z: f64| -> u32 {
        let o = contour.at(psi);
        let f = rho / r;
        poly.v(f * o[0], f * o[1], z * w)
    };
    let main = |k: usize| phase + k as f64 * sector;
    let pol = |rho: f64, a: f64| [rho * a.cos(), rho * a.sin()];

    let table: Vec<u32> = (0..m)
        .map(|k| put(&mut poly, rt, main(k), z_table))
        .collect();
    let stars: Vec<u32> = (0..m)
        .map(|k| put(&mut poly, rs, main(k) + h, z_star))
        .collect();
    let lows: Vec<u32> = (0..m)
        .map(|k| put(&mut poly, rl, main(k) + h, z_low))
        .collect();
    // Rondiste : 2·n échantillons par secteur, hauteurs prises sur les demi-facettes.
    let mut top = Vec::new();
    let mut bottom = Vec::new();
    let mut outline = Vec::new();
    for k in 0..m {
        let a0 = main(k);
        let s = pol(rs, a0 + h);
        let l = pol(rl, a0 + h);
        for half in 0..2 {
            let (b0, b1) = (a0 + half as f64 * h, a0 + (half + 1) as f64 * h);
            let g0 = pol(r, b0);
            let g1 = pol(r, b1);
            for j in 0..n {
                let a = b0 + (b1 - b0) * j as f64 / n as f64;
                let q = pol(r, a);
                let zu = if j == 0 {
                    zt
                } else {
                    plane_z(
                        [s[0], s[1], z_star],
                        [g0[0], g0[1], zt],
                        [g1[0], g1[1], zt],
                        q[0],
                        q[1],
                    )
                };
                let zl = if j == 0 {
                    zb
                } else {
                    plane_z(
                        [l[0], l[1], z_low],
                        [g0[0], g0[1], zb],
                        [g1[0], g1[1], zb],
                        q[0],
                        q[1],
                    )
                };
                top.push(put(&mut poly, r, a, zu));
                bottom.push(put(&mut poly, r, a, zl));
                outline.push(contour.at(a));
            }
        }
    }
    let ng = top.len();
    let per = 2 * n;
    let culet: Vec<u32> = if p.culet_pct > 0.0 {
        (0..m)
            .map(|k| put(&mut poly, rc, main(k) + h, z_culet))
            .collect()
    } else {
        vec![poly.v(0.0, 0.0, z_culet_point * w)]
    };

    let l_table = poly.label("table".into());
    poly.face(l_table, table.clone());
    for k in 0..m {
        let k1 = (k + 1) % m;
        let km = (k + m - 1) % m;
        poly.facet(format!("star[{k}]"), vec![table[k], stars[k], table[k1]]);
        poly.facet(
            format!("bezel[{k}]"),
            vec![table[k], stars[km], top[k * per], stars[k]],
        );
        // Demi-facettes supérieures : de la facette principale k au milieu du secteur,
        // puis du milieu à la principale k + 1.
        let mut a = vec![stars[k]];
        a.extend((0..=n).map(|j| top[(k * per + j) % ng]));
        poly.facet(format!("upper_half[{}]", 2 * k), a);
        let mut b = vec![stars[k]];
        b.extend((n..=per).map(|j| top[(k * per + j) % ng]));
        poly.facet(format!("upper_half[{}]", 2 * k + 1), b);
        let mut c = vec![lows[k]];
        c.extend((0..=n).map(|j| bottom[(k * per + j) % ng]));
        poly.facet(format!("lower_half[{}]", 2 * k), c);
        let mut d = vec![lows[k]];
        d.extend((n..=per).map(|j| bottom[(k * per + j) % ng]));
        poly.facet(format!("lower_half[{}]", 2 * k + 1), d);
        let main_face = if culet.len() == 1 {
            vec![bottom[k * per], lows[k], culet[0], lows[km]]
        } else {
            vec![bottom[k * per], lows[k], culet[k], culet[km], lows[km]]
        };
        poly.facet(format!("pavilion[{k}]"), main_face);
    }
    let l_girdle = poly.label("girdle".into());
    for i in 0..ng {
        let j = (i + 1) % ng;
        poly.face(l_girdle, vec![bottom[i], bottom[j], top[j], top[i]]);
    }
    let mut fan = vec![l_table];
    if culet.len() > 1 {
        let l = poly.label("culet".into());
        poly.face(l, culet);
        fan.push(l);
    }
    let mut gem = poly.finish(spec, &fan);
    let table_mm = 2.0 * rt / r
        * contour.at(phase)[0]
            .hypot(contour.at(phase)[1])
            .min(w / 2.0);
    finish_dims(&mut gem, zt * w, zb * w, table_mm, outline);
    gem
}

// ---------------------------------------------------------------------------------
// Famille à degrés.

/// Ring of a step cut inset by `d` (mm) from the girdle outline.
fn step_ring(spec: &GemSpec, d: f64) -> Vec<[f64; 2]> {
    let (a, b) = (spec.length / 2.0 - d, spec.width / 2.0 - d);
    match spec.cut.info().outline {
        Outline::Trapezoid => {
            // Décalage vers l'intérieur de chaque côté, sommets aux intersections.
            let hl = spec.length / 2.0;
            let (b1, b2) = (spec.width / 2.0, spec.width2 / 2.0);
            let slope = (b1 - b2) / (2.0 * hl);
            let k = (1.0 + slope * slope).sqrt();
            // Côtés : y = ±(b1 − slope·(x + hl)) rentrés de d (normale inclinée).
            let x0 = -hl + d;
            let x1 = hl - d;
            let yb = |x: f64| b1 - slope * (x + hl) - d * k;
            vec![[x1, -yb(x1)], [x1, yb(x1)], [x0, yb(x0)], [x0, -yb(x0)]]
        }
        Outline::Octagon => {
            let c = spec.proportions.corner_pct / 100.0 * spec.width;
            let c = (c * b / (spec.width / 2.0)).min(0.49 * 2.0 * b);
            octagon(a, b, c).to_vec()
        }
        _ => vec![[a, -b], [a, b], [-a, b], [-a, -b]],
    }
}

fn step(spec: &GemSpec) -> Gem {
    let p = &spec.proportions;
    let w = spec.width;
    let g = p.girdle_pct / 100.0 * w;
    let (zt, zb) = (g / 2.0, -g / 2.0);
    let hc = p.crown_height_pct / 100.0 * w;
    let pd = p.pavilion_depth_pct / 100.0 * w;
    let d_table = (w - p.table_pct / 100.0 * w) / 2.0;
    let d_keel = (w - p.culet_pct / 100.0 * w) / 2.0;
    let mut tw = w;
    if spec.cut == Cut::TaperedBaguette {
        // La quille doit rester plus étroite que le petit bout.
        tw = spec.width2;
    }
    let slope = (w - spec.width2) / spec.length;
    let k = if spec.cut == Cut::TaperedBaguette {
        (1.0 + slope * slope).sqrt()
    } else {
        1.0
    };
    let d_keel = d_keel.min((tw - p.culet_pct / 100.0 * w) / 2.0 / k);
    let d_table = d_table.min(d_keel * 0.95);
    // Gradins : pente décroissante vers la table et vers la quille (profil bombé).
    let frac = |j: u32, n: u32| 1.0 - (1.0 - j as f64 / n as f64).powf(1.5);
    let mut poly = Poly::default();
    let ring = |poly: &mut Poly, d: f64, z: f64| -> Vec<u32> {
        step_ring(spec, d)
            .iter()
            .map(|q| poly.v(q[0], q[1], z))
            .collect()
    };
    let girdle_top = ring(&mut poly, 0.0, zt);
    let girdle_bottom = ring(&mut poly, 0.0, zb);
    let nv = girdle_top.len();
    let mut crown = vec![girdle_top.clone()];
    for j in 1..=p.crown_steps {
        let f = j as f64 / p.crown_steps as f64;
        crown.push(ring(
            &mut poly,
            d_table * f,
            zt + hc * frac(j, p.crown_steps),
        ));
    }
    let mut pav = vec![girdle_bottom.clone()];
    for j in 1..=p.pavilion_steps {
        let f = j as f64 / p.pavilion_steps as f64;
        pav.push(ring(
            &mut poly,
            d_keel * f,
            zb - pd * frac(j, p.pavilion_steps),
        ));
    }
    let l_table = poly.label("table".into());
    poly.face(l_table, crown[crown.len() - 1].clone());
    for (j, pair) in crown.windows(2).enumerate() {
        for i in 0..nv {
            let k = (i + 1) % nv;
            poly.facet(
                format!("crown_step[{j}][{i}]"),
                vec![pair[0][i], pair[0][k], pair[1][k], pair[1][i]],
            );
        }
    }
    let l_girdle = poly.label("girdle".into());
    for i in 0..nv {
        let k = (i + 1) % nv;
        poly.face(
            l_girdle,
            vec![
                girdle_bottom[i],
                girdle_bottom[k],
                girdle_top[k],
                girdle_top[i],
            ],
        );
    }
    for (j, pair) in pav.windows(2).enumerate() {
        for i in 0..nv {
            let k = (i + 1) % nv;
            poly.facet(
                format!("pavilion_step[{j}][{i}]"),
                vec![pair[0][i], pair[0][k], pair[1][k], pair[1][i]],
            );
        }
    }
    let l_keel = poly.label("keel".into());
    poly.face(l_keel, pav[pav.len() - 1].clone());
    let mut gem = poly.finish(spec, &[l_table, l_keel]);
    let table_mm = w - 2.0 * d_table;
    finish_dims(&mut gem, zt, zb, table_mm, step_ring(spec, 0.0));
    gem
}

// ---------------------------------------------------------------------------------
// Cabochon, briolette, rose.

fn ellipse_ring(poly: &mut Poly, a: f64, b: f64, z: f64, n: usize, phase: f64) -> Vec<u32> {
    (0..n)
        .map(|i| {
            let t = phase + 2.0 * PI * i as f64 / n as f64;
            poly.v(a * t.cos(), b * t.sin(), z)
        })
        .collect()
}

fn band(poly: &mut Poly, label: u32, lo: &[u32], hi: &[u32]) {
    let n = lo.len();
    for i in 0..n {
        let k = (i + 1) % n;
        poly.face(label, vec![lo[i], lo[k], hi[k], hi[i]]);
    }
}

fn cabochon(spec: &GemSpec) -> Gem {
    let p = &spec.proportions;
    let (a, b) = (spec.length / 2.0, spec.width / 2.0);
    let g = p.girdle_pct / 100.0 * spec.width;
    let (zt, zb) = (g / 2.0, -g / 2.0);
    let hc = p.crown_height_pct / 100.0 * spec.width;
    let n = 64;
    let rows = 12;
    let mut poly = Poly::default();
    let base = ellipse_ring(&mut poly, a, b, zb, n, 0.0);
    let top = ellipse_ring(&mut poly, a, b, zt, n, 0.0);
    let l_base = poly.label("base".into());
    poly.face(l_base, base.clone());
    let l_girdle = poly.label("girdle".into());
    band(&mut poly, l_girdle, &base, &top);
    let l_dome = poly.label("dome".into());
    let mut prev = top;
    for j in 1..rows {
        let t = PI / 2.0 * j as f64 / rows as f64;
        let ring = ellipse_ring(
            &mut poly,
            a * t.cos(),
            b * t.cos(),
            zt + hc * t.sin(),
            n,
            0.0,
        );
        band(&mut poly, l_dome, &prev, &ring);
        prev = ring;
    }
    let apex = poly.v(0.0, 0.0, zt + hc);
    for i in 0..n {
        poly.face(l_dome, vec![prev[i], prev[(i + 1) % n], apex]);
    }
    let mut gem = poly.finish(spec, &[l_base]);
    let outline = (0..n)
        .map(|i| {
            let t = 2.0 * PI * i as f64 / n as f64;
            [a * t.cos(), b * t.sin()]
        })
        .collect();
    finish_dims(&mut gem, zt, zb, 0.0, outline);
    gem
}

fn briolette(spec: &GemSpec) -> Gem {
    let p = &spec.proportions;
    // Axe de la goutte selon Z : plus grande largeur à z = 0, pointe en haut.
    let r = spec.width / 2.0;
    let ht = p.crown_height_pct / 100.0 * spec.length;
    let hb = spec.length - ht;
    let m = spec.cut.info().mains as usize;
    let (nt, nb) = (p.crown_steps as usize, p.pavilion_steps as usize);
    let mut poly = Poly::default();
    let mut rings: Vec<Vec<u32>> = Vec::new();
    let half = PI / m as f64;
    // Du bas vers le haut ; anneaux décalés d'une demi-facette l'un sur l'autre.
    for j in (1..nb).rev() {
        let t = j as f64 / nb as f64;
        let rr = r * (1.0 - t * t).sqrt();
        rings.push(ellipse_ring(&mut poly, rr, rr, -hb * t, m, half * j as f64));
    }
    rings.push(ellipse_ring(&mut poly, r, r, 0.0, m, 0.0));
    for j in 1..nt {
        let t = j as f64 / nt as f64;
        let rr = r * (1.0 - t.powf(1.4));
        rings.push(ellipse_ring(&mut poly, rr, rr, ht * t, m, half * j as f64));
    }
    let bottom = poly.v(0.0, 0.0, -hb);
    let apex = poly.v(0.0, 0.0, ht);
    let mut count = 0;
    let mut tri = |poly: &mut Poly, v: Vec<u32>| {
        poly.facet(format!("facet[{count}]"), v);
        count += 1;
    };
    for i in 0..m {
        tri(&mut poly, vec![bottom, rings[0][(i + 1) % m], rings[0][i]]);
    }
    for pair in rings.windows(2) {
        let (lo, hi) = (&pair[0], &pair[1]);
        // L'anneau du dessus est tourné d'une demi-facette dans un sens ou dans l'autre.
        let ahead = {
            let a = poly.pts[lo[0] as usize];
            let b = poly.pts[hi[0] as usize];
            a.y.atan2(a.x) < b.y.atan2(b.x)
        };
        for i in 0..m {
            let k = (i + 1) % m;
            if ahead {
                tri(&mut poly, vec![lo[i], lo[k], hi[i]]);
                tri(&mut poly, vec![lo[k], hi[k], hi[i]]);
            } else {
                tri(&mut poly, vec![lo[i], lo[k], hi[k]]);
                tri(&mut poly, vec![lo[i], hi[k], hi[i]]);
            }
        }
    }
    let last = rings.len() - 1;
    for i in 0..m {
        tri(
            &mut poly,
            vec![rings[last][i], rings[last][(i + 1) % m], apex],
        );
    }
    let mut gem = poly.finish(spec, &[]);
    let outline = (0..m)
        .map(|i| {
            let t = 2.0 * PI * i as f64 / m as f64;
            [r * t.cos(), r * t.sin()]
        })
        .collect();
    finish_dims(&mut gem, 0.0, 0.0, 0.0, outline);
    gem.dims.length_mm = spec.length;
    gem
}

fn rose(spec: &GemSpec) -> Gem {
    let p = &spec.proportions;
    let (a, b) = (spec.length / 2.0, spec.width / 2.0);
    let w = spec.width;
    let g = p.girdle_pct / 100.0 * w;
    let (zt, zb) = (g / 2.0, -g / 2.0);
    let hc = p.crown_height_pct / 100.0 * w;
    let m = spec.cut.info().mains as usize;
    let keys = 2 * m;
    let n = 4;
    let za = zt + 0.55 * hc;
    let mut poly = Poly::default();
    let apex = poly.v(0.0, 0.0, zt + hc);
    let ring_a: Vec<u32> = (0..m)
        .map(|k| {
            let t = 2.0 * PI * k as f64 / m as f64;
            poly.v(0.5 * a * t.cos(), 0.5 * b * t.sin(), za)
        })
        .collect();
    let pa = |k: usize| {
        let t = 2.0 * PI * (k % m) as f64 / m as f64;
        [0.5 * a * t.cos(), 0.5 * b * t.sin(), za]
    };
    let pg = |t: f64, z: f64| [a * t.cos(), b * t.sin(), z];
    let step = 2.0 * PI / keys as f64;
    let mut top = Vec::new();
    let mut bottom = Vec::new();
    let mut outline = Vec::new();
    for j in 0..keys {
        // Facette de rondiste j : sommet A au plus près, base entre les points j et j+1.
        let ka = j.div_ceil(2) % m;
        let k_near = if j % 2 == 0 { j / 2 } else { ka };
        let apexa = pa(k_near);
        let (t0, t1) = (j as f64 * step, (j + 1) as f64 * step);
        for i in 0..n {
            let t = t0 + (t1 - t0) * i as f64 / n as f64;
            let q = pg(t, zt);
            let z = if i == 0 {
                zt
            } else {
                plane_z(apexa, pg(t0, zt), pg(t1, zt), q[0], q[1])
            };
            top.push(poly.v(q[0], q[1], z));
            bottom.push(poly.v(q[0], q[1], zb));
            outline.push([q[0], q[1]]);
        }
    }
    let ng = top.len();
    for k in 0..m {
        poly.facet(
            format!("star[{k}]"),
            vec![apex, ring_a[k], ring_a[(k + 1) % m]],
        );
    }
    for k in 0..m {
        let gk = ((2 * k + 1) * n) % ng;
        poly.facet(
            format!("upper[{k}]"),
            vec![ring_a[k], top[gk], ring_a[(k + 1) % m]],
        );
    }
    for j in 0..keys {
        let k_near = if j % 2 == 0 { j / 2 } else { j.div_ceil(2) % m };
        let mut v = vec![ring_a[k_near % m]];
        v.extend((0..=n).map(|i| top[(j * n + i) % ng]));
        poly.facet(format!("girdle_facet[{j}]"), v);
    }
    let l_girdle = poly.label("girdle".into());
    band(&mut poly, l_girdle, &bottom, &top);
    let l_base = poly.label("base".into());
    poly.face(l_base, bottom.clone());
    let mut gem = poly.finish(spec, &[l_base]);
    finish_dims(&mut gem, zt, zb, 0.0, outline);
    gem
}

// ---------------------------------------------------------------------------------
// Coins et pointes (griffes).

fn corners(spec: &GemSpec) -> Vec<Corner> {
    let (a, b) = (spec.length / 2.0, spec.width / 2.0);
    let c = |x: f64, y: f64, dx: f64, dy: f64, pointed: bool| {
        let l = (dx * dx + dy * dy).sqrt();
        Corner {
            at: [x, y],
            dir: [dx / l, dy / l],
            pointed,
        }
    };
    match spec.cut.info().outline {
        Outline::Pear => vec![c(a, 0.0, 1.0, 0.0, true)],
        Outline::Marquise => vec![c(a, 0.0, 1.0, 0.0, true), c(-a, 0.0, -1.0, 0.0, true)],
        Outline::Heart => vec![c(a, 0.0, 1.0, 0.0, true)],
        Outline::Rectangle | Outline::Trapezoid => {
            let poly = outline_polygon(spec);
            poly.iter()
                .map(|q| c(q[0], q[1], q[0], q[1], spec.cut == Cut::Princess))
                .collect()
        }
        Outline::Octagon => {
            // Milieu de chaque coin coupé.
            let k = spec.proportions.corner_pct / 100.0 * spec.width / 2.0;
            [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
                .iter()
                .map(|&(sx, sy)| c(sx * (a - k), sy * (b - k), sx, sy, false))
                .collect()
        }
        Outline::Triangle => {
            let h = spec.width;
            [[0.0, 2.0 * h / 3.0], [-a, -h / 3.0], [a, -h / 3.0]]
                .iter()
                .map(|q| c(q[0], q[1], q[0], q[1], true))
                .collect()
        }
        Outline::Ellipse | Outline::Cushion => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jewelry::cut::CUTS;

    fn closed(g: &Gem) {
        let m = g.mesh("G").expect("mesh");
        let s = m.edge_stats();
        assert!(
            s.is_closed_manifold(),
            "{:?}: {} open, {} non-manifold, {} inconsistent",
            g.spec.cut,
            s.boundary,
            s.non_manifold,
            s.inconsistent
        );
        assert!(m.volume() > 0.0, "{:?} inside out", g.spec.cut);
        assert!((m.volume() - g.volume()).abs() < 1e-9 * m.volume().max(1.0));
    }

    #[test]
    fn every_cut_builds_a_closed_outward_solid() {
        for &cut in CUTS {
            let spec = GemSpec::new(cut, 8.0, None);
            let g = spec.build().unwrap_or_else(|e| panic!("{cut:?}: {e:?}"));
            closed(&g);
            let used: std::collections::BTreeSet<u32> = g.face_ids.iter().copied().collect();
            assert_eq!(
                used.len(),
                g.facets.len(),
                "{cut:?}: every facet has triangles"
            );
            let bb = g.mesh("G").expect("mesh").bbox();
            if cut != Cut::Briolette {
                assert!(
                    (bb.max.x - bb.min.x - spec.length).abs() < 0.02 * spec.length,
                    "{cut:?} length"
                );
                assert!(
                    (bb.max.y - bb.min.y - spec.width).abs() < 0.06 * spec.width,
                    "{cut:?} width {}",
                    bb.max.y - bb.min.y
                );
            }
        }
    }

    #[test]
    fn round_brilliant_has_57_facets_and_tolkowsky_depths() {
        let g = GemSpec::new(Cut::Round, 6.5, None).build().expect("round");
        // 1 table + 8 étoiles + 8 bezels + 16 + 16 demi-facettes + 8 principales = 57,
        // plus le rondiste.
        assert_eq!(g.facets.len(), 58);
        assert!(
            (g.dims.crown_height_pct - 16.2).abs() < 0.1,
            "{}",
            g.dims.crown_height_pct
        );
        assert!(
            (g.dims.pavilion_depth_pct - 43.1).abs() < 0.1,
            "{}",
            g.dims.pavilion_depth_pct
        );
        assert!(
            (g.dims.depth_pct - 61.8).abs() < 0.2,
            "{}",
            g.dims.depth_pct
        );
        // Symétrie : le centre de gravité est sur l'axe.
        let m = g.mesh("G").expect("mesh");
        let bb = m.bbox();
        assert!((bb.max.x + bb.min.x).abs() < 1e-9);
        assert!((bb.max.y + bb.min.y).abs() < 1e-3);
    }

    #[test]
    fn round_facets_are_planar() {
        let g = GemSpec::new(Cut::Round, 6.5, None).build().expect("round");
        let m = g.mesh("G").expect("mesh");
        for f in 0..g.facets.len() as u32 {
            if g.facets[f as usize] == "girdle" {
                continue;
            }
            let tris: Vec<usize> = (0..m.triangles.len())
                .filter(|&i| m.face_ids[i] == f)
                .collect();
            let n0 = m.normals[tris[0]];
            for &t in &tris {
                assert!(
                    m.normals[t].dot(n0) > 1.0 - 1e-9,
                    "facet {} not planar",
                    g.facets[f as usize]
                );
            }
        }
    }

    #[test]
    fn heart_and_pear_point_to_plus_x() {
        for cut in [Cut::Heart, Cut::Pear, Cut::Marquise] {
            let g = GemSpec::new(cut, 8.0, None).build().expect("gem");
            assert!(g.corners[0].pointed && g.corners[0].at[0] > 3.9);
        }
    }

    #[test]
    fn impossible_definitions_are_refused() {
        let mut s = GemSpec::new(Cut::Pear, 5.0, Some(5.0));
        assert_eq!(s.build().err().map(|e| e.key), Some("length"));
        s = GemSpec::new(Cut::Round, 5.0, None);
        s.proportions.pavilion_angle_deg = 80.0;
        assert_eq!(s.build().err().map(|e| e.key), Some("pavilion_angle"));
        s = GemSpec::new(Cut::Round, -1.0, None);
        assert_eq!(s.build().err().map(|e| e.key), Some("length"));
    }

    /// Every vertex is inside every facet plane: the stone is convex, so it cannot
    /// intersect itself.
    fn convex(g: &Gem) {
        let m = g.mesh("G").expect("mesh");
        let scale = g.spec.length.max(g.spec.width);
        for (t, n) in m.triangles.iter().zip(&m.normals) {
            let a = m.positions[t[0] as usize];
            for p in &m.positions {
                assert!(n.dot(*p - a) < 1e-7 * scale, "{:?} not convex", g.spec.cut);
            }
        }
    }

    #[test]
    fn planar_brilliants_are_convex_with_planar_facets() {
        for &cut in CUTS {
            if !crate::jewelry::shape::planar_brilliant(cut) {
                continue;
            }
            let g = GemSpec::new(cut, 7.0, None).build().expect("gem");
            closed(&g);
            convex(&g);
            let m = g.mesh("G").expect("mesh");
            for f in 0..g.facets.len() as u32 {
                if g.facets[f as usize] == "girdle" {
                    continue;
                }
                let tris: Vec<usize> = (0..m.triangles.len())
                    .filter(|&i| m.face_ids[i] == f)
                    .collect();
                let n0 = m.normals[tris[0]];
                for &t in &tris {
                    assert!(
                        m.normals[t].dot(n0) > 1.0 - 1e-9,
                        "{cut:?} {}",
                        g.facets[f as usize]
                    );
                }
            }
        }
    }

    #[test]
    fn the_oval_is_a_superellipse_with_a_true_oval_layout() {
        let spec = GemSpec::new(Cut::Oval, 7.0, Some(5.0));
        let g = spec.build().expect("oval");
        // Contour : |x/a|^2,3 + |y/b|^2,3 = 1, plus plein qu'une ellipse.
        for q in &g.outline {
            let r = (q[0] / 3.5).abs().powf(2.3) + (q[1] / 2.5).abs().powf(2.3);
            assert!((r - 1.0).abs() < 1e-3, "{r}");
        }
        let diag = g.reach((2.5f64).atan2(3.5));
        let ellipse =
            1.0 / ((1.0 / 3.5f64.powi(2) + 1.0 / 2.5f64.powi(2)) / 2.0).sqrt() / 2f64.sqrt();
        assert!(diag > ellipse * 1.02, "{diag} vs {ellipse}");
        // 8 bezels, 8 étoiles, 16 + 16 demi-facettes, 8 principales, table, rondiste.
        assert_eq!(g.facets.len(), 58);
        // Symétrie par rapport aux deux axes : chaque sommet a ses miroirs.
        let has = |x: f64, y: f64, z: f64| {
            g.positions
                .iter()
                .any(|p| (p.x - x).abs() < 1e-7 && (p.y - y).abs() < 1e-7 && (p.z - z).abs() < 1e-7)
        };
        for p in &g.positions {
            assert!(
                has(-p.x, p.y, p.z) && has(p.x, -p.y, p.z),
                "asymmetric at {p:?}"
            );
        }
        // Les principales des bouts sont moins inclinées que celles des côtés.
        let m = g.mesh("G").expect("mesh");
        let slope = |name: &str| {
            let f = g.facets.iter().position(|n| n == name).expect(name) as u32;
            let t = (0..m.triangles.len())
                .find(|&i| m.face_ids[i] == f)
                .expect("tri");
            m.normals[t].z.abs().acos().to_degrees()
        };
        let (end, side) = (slope("pavilion[0]"), slope("pavilion[2]"));
        assert!(end < side - 5.0, "end {end} side {side}");
        assert!((side - 41.0).abs() < 0.5, "{side}");
    }

    #[test]
    fn pavilion_layouts_change_the_facets_not_the_size() {
        let base = GemSpec::new(Cut::Oval, 7.0, Some(5.0));
        let mut six = base;
        six.shape.pavilion_mains = Some(6);
        let g6 = six.build().expect("6 mains");
        assert_eq!(
            g6.facets
                .iter()
                .filter(|f| f.starts_with("pavilion["))
                .count(),
            6
        );
        let mut mixed = base;
        mixed.shape.pavilion = Some(crate::jewelry::shape::PavilionStyle::Step);
        let gm = mixed.build().expect("mixed");
        assert!(gm.facets.iter().any(|f| f.starts_with("pavilion_step[2]")));
        let mut bulged = base;
        bulged.shape.bulge_deg = Some(6.0);
        let gb = bulged.build().expect("bulge");
        let g = base.build().expect("base");
        for x in [&g6, &gm, &gb] {
            closed(x);
            convex(x);
            assert!((x.dims.depth_mm - g.dims.depth_mm).abs() < 1e-6);
        }
        assert!(
            gb.volume() > g.volume() * 1.015,
            "{} {}",
            gb.volume(),
            g.volume()
        );
    }
}
