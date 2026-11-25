//! Advanced shape of a stone: outline parameters (shoulders, ends, asymmetry), pavilion
//! layout (number of mains, brilliant or step pavilion, bulge), cutting quality preset
//! and measurements of a real stone.
//!
//! Conception (français, doc 22 §3.6, ADR-0040 §9) : le contour des tailles allongées
//! lisses (ovale, poire, navette) est une **courbe de Lamé généralisée par moitié** :
//! à partir du point le plus large (abscisse `x₀`), chaque moitié suit
//! `|u|^p + |y/b|^q = 1` (`u` : abscisse rapportée à la demi-longueur de ce côté).
//! - `p` (« épaules ») règle les flancs : 2 = ellipse, plus = épaules pleines, moins =
//!   flancs creusés vers les pointes ;
//! - `q` (« extrémités ») règle les bouts : 1 = pointe (poire, navette), 2 = bout rond
//!   d'ellipse, plus = bout aplati (vers le coussin) ;
//! - `x₀` (« asymétrie ») déplace le point le plus large vers une extrémité (œuf, poire).
//!
//! Pour `p, q ≥ 1` le contour est **convexe**, ce qui permet de tailler les facettes
//! comme sur une machine à facetter : chaque facette est un plan, et la pierre est
//! l'intersection des demi-espaces (voir [`super::hull`]). Le paramétrage
//! `x = a·|cos φ|^{2/p}`, `y = b·|sin φ|^{2/q}` donne des points serrés aux extrémités,
//! là où la courbure est forte.
//!
//! Les **mesures** d'une vraie pierre (profondeur, hauteur de couronne, table) fixent
//! exactement les angles correspondants : pour un brillant, la hauteur de couronne vaut
//! `(1 − table) · l/2 · tan(angle de couronne)` et la profondeur de pavillon
//! `l/2 · tan(angle de pavillon)`, indépendamment du contour.

use super::cut::{Cut, Family, Proportions};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Pavilion layout of a brilliant-crowned stone.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PavilionStyle {
    /// Pavilion mains and lower-girdle halves (the brilliant pavilion).
    #[default]
    Brilliant,
    /// Concentric steps parallel to the girdle (the « mixed cut » of coloured stones).
    Step,
}

impl PavilionStyle {
    /// Stable identifier.
    pub fn id(self) -> &'static str {
        match self {
            PavilionStyle::Brilliant => "brilliant",
            PavilionStyle::Step => "step",
        }
    }

    /// Parses `brilliant` / `step` (French « brillant », « degrés », « mixte »).
    pub fn parse(text: &str) -> Option<Self> {
        match super::cut::normalise(text).as_str() {
            "brilliant" | "brillant" => Some(PavilionStyle::Brilliant),
            "step" | "steps" | "degres" | "gradins" | "mixte" | "mixed" => {
                Some(PavilionStyle::Step)
            }
            _ => None,
        }
    }
}

/// Cutting quality: well-cut (« precision ») or commercial (native) proportions.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    /// Well-cut proportions of the trade (laboratory « ideal » ranges).
    #[default]
    Precision,
    /// Commercial coloured stone cut at the mine (« native »): deeper bulged pavilion,
    /// thicker girdle, smaller crown.
    Commercial,
}

impl Quality {
    /// Stable identifier.
    pub fn id(self) -> &'static str {
        match self {
            Quality::Precision => "precision",
            Quality::Commercial => "commercial",
        }
    }

    /// Parses `precision` / `commercial` (French « précision », « commerce », « native »).
    pub fn parse(text: &str) -> Option<Self> {
        match super::cut::normalise(text).as_str() {
            "precision" | "ideal" | "bien taillee" | "well cut" => Some(Quality::Precision),
            "commercial" | "commerce" | "native" | "commerciale" => Some(Quality::Commercial),
            _ => None,
        }
    }
}

/// Advanced shape parameters (`None`: the value of the cut).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ShapeParams {
    /// Shoulders exponent `p` of the outline (2 = ellipse; more = fuller shoulders).
    /// Cushion: exponent of its superellipse.
    pub shoulders: Option<f64>,
    /// Ends exponent `q` of a rounded end (1 = point, 2 = round, more = flat).
    pub ends: Option<f64>,
    /// Position of the widest point, as a fraction of the half length (−0.6 … 0.6;
    /// positive: towards +X).
    pub asymmetry: Option<f64>,
    /// Number of pavilion mains (3 … 16).
    pub pavilion_mains: Option<u32>,
    /// Pavilion layout.
    pub pavilion: Option<PavilionStyle>,
    /// Number of pavilion rows of a step pavilion (1 … 6).
    pub pavilion_rows: Option<u32>,
    /// Bulge of the pavilion (degrees: the girdle-side facets are this much steeper).
    pub bulge_deg: Option<f64>,
    /// Keel of an elongated stone: the culet is a line along the length, this % of the
    /// length long (0: a point; doc 23, A-10).
    #[serde(default)]
    pub keel_pct: Option<f64>,
}

/// Default and limits of a shape parameter of a cut.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, schemars::JsonSchema)]
pub struct ShapeDefaults {
    /// Shoulders exponent.
    pub shoulders: f64,
    /// Ends exponent (rounded ends only).
    pub ends: f64,
    /// Asymmetry (`NaN`-free: pear default computed from the ratio, see
    /// [`ShapeParams::resolve`]).
    pub asymmetry: f64,
    /// Pavilion mains.
    pub pavilion_mains: u32,
    /// Pavilion style.
    pub pavilion: PavilionStyle,
    /// Step pavilion rows.
    pub pavilion_rows: u32,
    /// Bulge (degrees).
    pub bulge_deg: f64,
    /// Keel (% of the length).
    pub keel_pct: f64,
}

/// Resolved shape of a stone (every value set).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Shape {
    /// Shoulders exponent `p`.
    pub shoulders: f64,
    /// Ends exponent `q` (rounded ends).
    pub ends: f64,
    /// Asymmetry `x₀`.
    pub asymmetry: f64,
    /// Pavilion mains.
    pub pavilion_mains: u32,
    /// Pavilion style.
    pub pavilion: PavilionStyle,
    /// Step pavilion rows.
    pub pavilion_rows: u32,
    /// Bulge (degrees).
    pub bulge_deg: f64,
    /// Keel (% of the length; 0: a pointed culet).
    #[serde(default)]
    pub keel_pct: f64,
}

/// `true` when the cut's outline is the half-Lamé curve (oval, pear, marquise).
pub fn has_lame_outline(cut: Cut) -> bool {
    matches!(cut, Cut::Oval | Cut::Pear | Cut::Marquise)
}

/// `true` when the shoulders parameter applies (Lamé outlines and the cushion).
pub fn has_shoulders(cut: Cut) -> bool {
    has_lame_outline(cut) || cut == Cut::Cushion
}

/// Longest keel (% of the length).
pub const KEEL_MAX_PCT: f64 = 40.0;

/// `true` when a keel applies: the elongated planar brilliants (oval, pear, marquise,
/// cushion, radiant), brilliant or step pavilion (doc 23, A-10).
pub fn has_keel(cut: Cut) -> bool {
    planar_brilliant(cut) && !matches!(cut, Cut::Round | Cut::Trillion)
}

/// `true` when the ends parameter applies (a rounded end: oval, pear).
pub fn has_ends(cut: Cut) -> bool {
    matches!(cut, Cut::Oval | Cut::Pear)
}

/// `true` when the facets are cut as planes (convex brilliants: every brilliant but the
/// heart and the princess, still built by projection of a round), so that the pavilion layout parameters apply.
pub fn planar_brilliant(cut: Cut) -> bool {
    cut.family() == Family::Brilliant && !matches!(cut, Cut::Heart | Cut::Princess)
}

// Valeurs par défaut : voir PROVENANCE.md, « Contours et dispositions ».
/// Default shape of a cut.
pub fn defaults(cut: Cut) -> ShapeDefaults {
    let mains = cut.info().mains;
    let base = ShapeDefaults {
        shoulders: 2.0,
        ends: 2.0,
        asymmetry: 0.0,
        pavilion_mains: mains,
        pavilion: PavilionStyle::Brilliant,
        pavilion_rows: 3,
        bulge_deg: 0.0,
        keel_pct: 0.0,
    };
    match cut {
        // Ovale : superellipse d'exposant 2,3 (épaules un peu plus pleines qu'une
        // ellipse, plus rondes qu'un coussin).
        Cut::Oval => ShapeDefaults {
            shoulders: 2.3,
            ends: 2.3,
            ..base
        },
        Cut::Pear => ShapeDefaults {
            shoulders: 2.0,
            ends: 2.0,
            ..base
        },
        Cut::Marquise => ShapeDefaults {
            shoulders: 2.0,
            ends: 1.0,
            ..base
        },
        Cut::Cushion => ShapeDefaults {
            shoulders: 3.2,
            ..base
        },
        _ => base,
    }
}

impl ShapeParams {
    /// Resolved shape of `cut` with a plan ratio `length / width`.
    pub fn resolve(&self, cut: Cut, ratio: f64) -> Shape {
        let d = defaults(cut);
        let asym_default = if cut == Cut::Pear {
            // Bout rond : demi-cercle de rayon b (point le plus large à b de l'extrémité).
            (1.0 / ratio.max(1.0) - 1.0).clamp(-0.6, 0.0)
        } else {
            d.asymmetry
        };
        Shape {
            shoulders: self.shoulders.unwrap_or(d.shoulders),
            ends: if cut == Cut::Marquise {
                1.0
            } else {
                self.ends.unwrap_or(d.ends)
            },
            asymmetry: self.asymmetry.unwrap_or(asym_default),
            pavilion_mains: self.pavilion_mains.unwrap_or(d.pavilion_mains),
            pavilion: self.pavilion.unwrap_or(d.pavilion),
            pavilion_rows: self.pavilion_rows.unwrap_or(d.pavilion_rows),
            bulge_deg: self.bulge_deg.unwrap_or(d.bulge_deg),
            keel_pct: if has_keel(cut) {
                self.keel_pct.unwrap_or(d.keel_pct)
            } else {
                0.0
            },
        }
    }

    /// `true` when a marquise keeps its two circular arcs (no shoulders, no asymmetry).
    pub fn marquise_arcs(&self) -> bool {
        self.shoulders.is_none() && self.asymmetry.is_none()
    }

    /// `true` when nothing is set.
    pub fn is_default(&self) -> bool {
        *self == ShapeParams::default()
    }
}

/// Checks the shape values (`Err((key, message))`).
pub fn check(shape: &Shape, cut: Cut) -> Result<(), (&'static str, String)> {
    let range = |key: &'static str, x: f64, lo: f64, hi: f64| {
        if x.is_finite() && (lo..=hi).contains(&x) {
            Ok(())
        } else {
            Err((
                key,
                format!("`{key}` must be between {lo} and {hi} (got {x})"),
            ))
        }
    };
    if has_shoulders(cut) {
        if cut == Cut::Cushion {
            range("shoulders", shape.shoulders, 2.0, 8.0)?;
        } else {
            range("shoulders", shape.shoulders, 1.2, 5.0)?;
        }
    }
    if has_ends(cut) {
        range("ends", shape.ends, 1.0, 5.0)?;
    }
    if has_lame_outline(cut) {
        range("asymmetry", shape.asymmetry, -0.6, 0.6)?;
    }
    if planar_brilliant(cut) {
        if !(3..=16).contains(&shape.pavilion_mains) {
            return Err((
                "pavilion_mains",
                "between 3 and 16 pavilion mains".to_string(),
            ));
        }
        if !(1..=6).contains(&shape.pavilion_rows) {
            return Err(("pavilion_rows", "between 1 and 6 pavilion rows".to_string()));
        }
        range("bulge", shape.bulge_deg, 0.0, 15.0)?;
    }
    if has_keel(cut) {
        range("keel", shape.keel_pct, 0.0, KEEL_MAX_PCT)?;
    }
    Ok(())
}

/// Number of samples of a Lamé outline.
const LAME_SAMPLES: usize = 360;

/// Half-Lamé outline of half-extents `a` (half length), `b` (half width), exponents
/// `p` (shoulders) and `q_left` / `q_right` (ends), widest point at `x₀ · a`
/// (counter-clockwise from the +X end).
pub fn lame_outline(a: f64, b: f64, p: f64, q_left: f64, q_right: f64, x0: f64) -> Vec<[f64; 2]> {
    let xc = x0 * a;
    let (ar, al) = (a - xc, a + xc);
    let point = |t: f64| {
        let (c, s) = (t.cos(), t.sin());
        let (half, q) = if c >= 0.0 {
            (ar, q_right)
        } else {
            (al, q_left)
        };
        [
            xc + half * c.signum() * c.abs().powf(2.0 / p),
            b * s.signum() * s.abs().powf(2.0 / q),
        ]
    };
    // Chaque quart (d'une extrémité au point le plus large) est rééchantillonné à
    // abscisse curviligne constante : pas de points entassés près d'une pointe, et les
    // extrémités et les points les plus larges sont des sommets exacts.
    let per = LAME_SAMPLES / 4;
    let fine = 1024;
    let mut out = Vec::with_capacity(LAME_SAMPLES);
    for quarter in 0..4 {
        let t0 = quarter as f64 * PI / 2.0;
        let pts: Vec<[f64; 2]> = (0..=fine)
            .map(|i| point(t0 + PI / 2.0 * i as f64 / fine as f64))
            .collect();
        let mut acc = vec![0.0];
        for w in pts.windows(2) {
            let d = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
            acc.push(acc[acc.len() - 1] + d);
        }
        let total = acc[fine];
        let mut j = 0;
        for k in 0..per {
            let target = total * k as f64 / per as f64;
            while j + 1 < fine && acc[j + 1] < target {
                j += 1;
            }
            let span = (acc[j + 1] - acc[j]).max(1e-300);
            let u = ((target - acc[j]) / span).clamp(0.0, 1.0);
            out.push([
                pts[j][0] + (pts[j + 1][0] - pts[j][0]) * u,
                pts[j][1] + (pts[j + 1][1] - pts[j][1]) * u,
            ]);
        }
    }
    out
}

/// Outline of a Lamé cut (`length`, `width` in mm) with its resolved shape. The
/// marquise keeps its two circular arcs unless its shoulders or asymmetry are given
/// (`params`).
pub fn cut_outline(
    cut: Cut,
    length: f64,
    width: f64,
    shape: &Shape,
    params: &ShapeParams,
) -> Option<Vec<[f64; 2]>> {
    let (a, b) = (length / 2.0, width / 2.0);
    let p = shape.shoulders;
    match cut {
        Cut::Oval => Some(lame_outline(
            a,
            b,
            p,
            shape.ends,
            shape.ends,
            shape.asymmetry,
        )),
        Cut::Pear => Some(lame_outline(a, b, p, shape.ends, 1.0, shape.asymmetry)),
        Cut::Marquise if !params.marquise_arcs() => {
            Some(lame_outline(a, b, p, 1.0, 1.0, shape.asymmetry))
        }
        _ => None,
    }
}

/// Proportions of the commercial (native) preset of a cut, from its well-cut defaults.
pub fn commercial(cut: Cut, base: Proportions) -> Proportions {
    match cut.family() {
        Family::Brilliant => Proportions {
            // Couronne plus basse, rondiste épais, pavillon profond (et bombé : voir
            // `commercial_shape`).
            table_pct: (base.table_pct + 2.0).min(75.0),
            crown_angle_deg: (base.crown_angle_deg - 4.0).max(20.0),
            pavilion_angle_deg: base.pavilion_angle_deg + 6.0,
            girdle_pct: 5.0,
            ..base
        },
        Family::Step => Proportions {
            crown_height_pct: (base.crown_height_pct - 2.0).max(6.0),
            pavilion_depth_pct: base.pavilion_depth_pct + 12.0,
            girdle_pct: 5.0,
            ..base
        },
        Family::Cabochon => Proportions {
            crown_height_pct: base.crown_height_pct + 10.0,
            girdle_pct: 5.0,
            ..base
        },
        _ => base,
    }
}

/// Shape defaults of the commercial preset (bulged pavilion).
pub fn commercial_shape(cut: Cut, params: ShapeParams) -> ShapeParams {
    if planar_brilliant(cut) {
        ShapeParams {
            bulge_deg: params.bulge_deg.or(Some(8.0)),
            ..params
        }
    } else {
        params
    }
}

/// Measurements of a real stone (mm, `None`: unknown).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Measures {
    /// Total depth, table to culet (mm).
    pub depth: Option<f64>,
    /// Crown height, girdle top to table (mm).
    pub crown_height: Option<f64>,
    /// Table width (mm, across the width).
    pub table: Option<f64>,
    /// Weight (carats).
    pub carats: Option<f64>,
}

impl Measures {
    /// `true` when no dimension is measured.
    pub fn is_empty(&self) -> bool {
        self.depth.is_none() && self.crown_height.is_none() && self.table.is_none()
    }
}

/// Total depths (mm) a stone of `cut` and `width` can have with its table and crown:
/// pavilion angle of 25 to 60° for a brilliant, pavilion of 10 to 90 % for a step cut
/// (doc 23, E-31: the error speaks of the depth the user typed, not of an angle).
pub fn depth_range(cut: Cut, width: f64, p: &Proportions) -> Option<(f64, f64)> {
    let w = width;
    let g = p.girdle_pct / 100.0 * w;
    match cut.family() {
        Family::Brilliant => {
            let rw = w / 2.0;
            let hc = (1.0 - p.table_pct / 100.0) * rw * p.crown_angle_deg.to_radians().tan();
            Some((
                hc + g + rw * 25_f64.to_radians().tan(),
                hc + g + rw * 60_f64.to_radians().tan(),
            ))
        }
        Family::Step => {
            let hc = p.crown_height_pct / 100.0 * w;
            Some((hc + g + 0.1 * w, hc + g + 0.9 * w))
        }
        _ => None,
    }
}

/// Adjusts `p` so that the stone of `cut`, `width` has the measured dimensions:
/// the table sets the table %, the crown height the crown angle (crown height % for a
/// step cut, dome for a cabochon), the total depth the pavilion angle (pavilion depth
/// for a step cut). `Err((key, message))` when a measure is impossible.
pub fn apply_measures(
    cut: Cut,
    width: f64,
    p: &mut Proportions,
    m: &Measures,
) -> Result<(), (&'static str, String)> {
    let w = width;
    let positive = |key: &'static str, x: Option<f64>| match x {
        Some(v) if !(v.is_finite() && v > 0.0) => {
            Err((key, format!("the measured `{key}` must be positive")))
        }
        _ => Ok(x),
    };
    let table = positive("table", m.table)?;
    let crown = positive("crown_height", m.crown_height)?;
    let depth = positive("depth", m.depth)?;
    let g = p.girdle_pct / 100.0 * w;
    match cut.family() {
        Family::Brilliant => {
            if let Some(t) = table {
                p.table_pct = 100.0 * t / w;
            }
            let rw = w / 2.0;
            let s_t = p.table_pct / 100.0;
            if let Some(h) = crown {
                if s_t >= 0.99 {
                    return Err(("table", "the table is as wide as the stone".into()));
                }
                p.crown_angle_deg = (h / ((1.0 - s_t) * rw)).atan().to_degrees();
            }
            if let Some(d) = depth {
                let hc = (1.0 - s_t) * rw * p.crown_angle_deg.to_radians().tan();
                let pd = d - hc - g;
                if pd <= 0.05 * w {
                    return Err((
                        "depth",
                        format!(
                            "a depth of {d:.2} mm leaves no pavilion (crown {hc:.2} mm, girdle {g:.2} mm)"
                        ),
                    ));
                }
                let angle = (pd / rw).atan().to_degrees();
                if !(25.0..=60.0).contains(&angle) {
                    let (lo, hi) = depth_range(cut, w, p).unwrap_or((0.0, 0.0));
                    return Err((
                        "depth",
                        format!(
                            "a depth of {d:.2} mm does not fit this stone: between {lo:.2} and \
                             {hi:.2} mm"
                        ),
                    ));
                }
                p.pavilion_angle_deg = angle;
            }
        }
        Family::Step => {
            if let Some(t) = table {
                p.table_pct = 100.0 * t / w;
            }
            if let Some(h) = crown {
                p.crown_height_pct = 100.0 * h / w;
            }
            if let Some(d) = depth {
                let pd = d - p.crown_height_pct / 100.0 * w - g;
                if pd <= 0.05 * w {
                    return Err(("depth", format!("a depth of {d:.2} mm leaves no pavilion")));
                }
                p.pavilion_depth_pct = 100.0 * pd / w;
            }
        }
        Family::Cabochon | Family::Rose => {
            let total = depth.map(|d| d - g).or(crown);
            if let Some(h) = total {
                if h <= 0.0 {
                    return Err(("depth", "the depth is thinner than the girdle".into()));
                }
                p.crown_height_pct = 100.0 * h / w;
            }
        }
        Family::Briolette => {}
    }
    Ok(())
}

/// Weight check of a modelled stone against its measured weight.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct WeightCheck {
    /// Weight of the model (ct).
    pub carats_model: f64,
    /// Measured weight (ct).
    pub carats_measured: f64,
    /// `100 × (model − measured) / measured`.
    pub deviation_pct: f64,
    /// `good` (within 5 %), `fair` (within 12 %) or `poor`.
    pub confidence: Confidence,
}

/// Confidence in a model, from the weight deviation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// Within 5 %: the model matches the stone.
    Good,
    /// Within 12 %: check the pavilion (bulge) and the girdle.
    Fair,
    /// More: wrong material, measures, cut or a very irregular stone.
    Poor,
}

/// Compares the model weight with a measured weight.
pub fn weight_check(carats_model: f64, carats_measured: f64) -> WeightCheck {
    let dev = 100.0 * (carats_model - carats_measured) / carats_measured;
    let confidence = if dev.abs() <= 5.0 {
        Confidence::Good
    } else if dev.abs() <= 12.0 {
        Confidence::Fair
    } else {
        Confidence::Poor
    };
    WeightCheck {
        carats_model,
        carats_measured,
        deviation_pct: dev,
        confidence,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(poly: &[[f64; 2]]) -> f64 {
        let n = poly.len();
        (0..n)
            .map(|i| {
                let (p, q) = (poly[i], poly[(i + 1) % n]);
                p[0] * q[1] - p[1] * q[0]
            })
            .sum::<f64>()
            / 2.0
    }

    #[test]
    fn lame_with_two_is_the_ellipse_and_fuller_shoulders_add_area() {
        let e = lame_outline(3.5, 2.5, 2.0, 2.0, 2.0, 0.0);
        for q in &e {
            let r = (q[0] / 3.5).powi(2) + (q[1] / 2.5).powi(2);
            assert!((r - 1.0).abs() < 1e-5, "{r}");
        }
        let a_e = area(&e);
        assert!((a_e / (PI * 3.5 * 2.5) - 1.0).abs() < 2e-3, "{a_e}");
        let full = lame_outline(3.5, 2.5, 2.3, 2.3, 2.3, 0.0);
        assert!(area(&full) > a_e * 1.03);
        // Superellipse : |x/a|^n + |y/b|^n = 1.
        for q in &full {
            let r = (q[0] / 3.5).abs().powf(2.3) + (q[1] / 2.5).abs().powf(2.3);
            assert!((r - 1.0).abs() < 1e-5);
        }
        // Convexe et dans le sens trigonométrique.
        assert!(area(&full) > 0.0);
        let n = full.len();
        for i in 0..n {
            let (a, b, c) = (full[i], full[(i + 1) % n], full[(i + 2) % n]);
            let cross = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
            assert!(cross >= -1e-12, "not convex at {i}");
        }
    }

    #[test]
    fn pear_round_end_is_a_circle_and_tip_a_point() {
        let s = ShapeParams::default().resolve(Cut::Pear, 1.6);
        let (l, w) = (8.0, 5.0);
        let o = cut_outline(Cut::Pear, l, w, &s, &ShapeParams::default()).expect("pear");
        let xs = o.iter().map(|q| q[0]);
        let (lo, hi) = xs.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
        assert!((hi - lo - l).abs() < 1e-9);
        // Bout rond : cercle de rayon w/2 centré au point le plus large.
        let xc = s.asymmetry * l / 2.0;
        for q in o.iter().filter(|q| q[0] < xc) {
            let r = ((q[0] - xc).powi(2) + q[1].powi(2)).sqrt();
            assert!((r - w / 2.0).abs() < 1e-5);
        }
    }

    #[test]
    fn measures_fix_the_angles() {
        let mut p = Cut::Oval.info().defaults;
        let m = Measures {
            depth: Some(3.4),
            crown_height: Some(0.7),
            table: Some(3.0),
            carats: None,
        };
        apply_measures(Cut::Oval, 5.0, &mut p, &m).expect("ok");
        assert!((p.table_pct - 60.0).abs() < 1e-9);
        let hc = 0.4 * 2.5 * p.crown_angle_deg.to_radians().tan();
        assert!((hc - 0.7).abs() < 1e-9);
        let pd = 2.5 * p.pavilion_angle_deg.to_radians().tan();
        assert!((hc + pd + p.girdle_pct / 100.0 * 5.0 - 3.4).abs() < 1e-9);
        let bad = Measures {
            depth: Some(0.5),
            ..m
        };
        assert_eq!(
            apply_measures(Cut::Oval, 5.0, &mut p, &bad).map_err(|e| e.0),
            Err("depth")
        );
        assert_eq!(weight_check(1.04, 1.0).confidence, Confidence::Good);
        assert_eq!(weight_check(0.9, 1.0).confidence, Confidence::Fair);
        assert_eq!(weight_check(1.3, 1.0).confidence, Confidence::Poor);
    }
}
