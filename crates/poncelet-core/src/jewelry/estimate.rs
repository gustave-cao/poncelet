//! Purchase estimates: full dimensions, carat weight and calibrated trade sizes of a
//! stone from what the buyer knows (its cut and plan size, or its weight).
//!
//! Conception (français) : deux estimations du poids sont données côte à côte.
//! - La **formule du commerce** : `facteur × dimensions × profondeur`, avec un facteur
//!   propre à chaque taille (et au rapport longueur / largeur pour l'émeraude, la
//!   poire, la navette, le radiant), établi pour le diamant puis multiplié par
//!   `densité / 3,52` pour une autre pierre. C'est l'estimation que donnent les
//!   vendeurs ; elle suppose une pierre « normalement » taillée (rondiste moyen, pas de
//!   ventre).
//! - Le **volume du modèle 3D** × densité (1 ct = 0,2 g) : exact pour la forme
//!   modélisée, donc aussi juste que les proportions saisies.
//!
//! Les facteurs, les tailles calibrées et leurs sources sont dans `PROVENANCE.md`.
//! Les tailles calibrées sont les dimensions courantes vendues « au calibre » ; leur
//! tolérance usuelle est d'environ ±0,1 mm.

use super::cut::{Cut, Family, Proportions};
use super::gem::{GemDims, GemError, GemSpec};
use super::stones::{DIAMOND_SG, Stone};
use serde::{Deserialize, Serialize};

/// Grams per carat.
pub const GRAMS_PER_CARAT: f64 = 0.2;

/// Weight in carats of a volume (mm³) of a material of density `sg` (g/cm³).
pub fn carats_of_volume(volume_mm3: f64, sg: f64) -> f64 {
    volume_mm3 * 1e-3 * sg / GRAMS_PER_CARAT
}

/// Linear interpolation in a `(ratio, factor)` table (clamped at the ends).
fn interpolate(table: &[(f64, f64)], x: f64) -> f64 {
    let (first, last) = (table[0], table[table.len() - 1]);
    if x <= first.0 {
        return first.1;
    }
    if x >= last.0 {
        return last.1;
    }
    for w in table.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        if x <= x1 {
            return y0 + (y1 - y0) * (x - x0) / (x1 - x0);
        }
    }
    last.1
}

/// The trade formula of a cut: diamond factor and how the plan size enters it.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct TradeFormula {
    /// Diamond factor (ct per mm³ of the product below).
    pub factor: f64,
    /// Factor scaled to the material (`factor × SG / 3.52`).
    pub material_factor: f64,
    /// The formula in words, e.g. `((L + W) / 2)² × D × 0.0061`.
    pub formula: String,
    /// Estimated weight (ct).
    pub carats: f64,
}

/// Weight of a stone by the trade formula of its cut (`None` for the briolette and
/// the rose, which have none). `depth` is the total depth (mm).
pub fn trade_carats(
    cut: Cut,
    length: f64,
    width: f64,
    width2: f64,
    depth: f64,
    sg: f64,
) -> Option<TradeFormula> {
    let ratio = length / width;
    let mean = (length + width) / 2.0;
    let (factor, product, text) = match cut {
        Cut::Round => (0.0061, mean * mean * depth, "((L + W) / 2)² × D"),
        Cut::Oval => (0.0062, mean * mean * depth, "((L + W) / 2)² × D"),
        Cut::Emerald => (
            interpolate(
                &[(1.0, 0.0080), (1.5, 0.0092), (2.0, 0.0100), (2.5, 0.0106)],
                ratio,
            ),
            length * width * depth,
            "L × W × D",
        ),
        Cut::Radiant => (
            interpolate(&[(1.0, 0.0081), (1.5, 0.0084)], ratio),
            length * width * depth,
            "L × W × D",
        ),
        Cut::Asscher => (0.0080, length * width * depth, "L × W × D"),
        Cut::Princess => (0.0083, length * width * depth, "L × W × D"),
        Cut::Cushion => (0.00815, length * width * depth, "L × W × D"),
        Cut::Marquise => (
            interpolate(
                &[
                    (1.5, 0.00565),
                    (2.0, 0.00580),
                    (2.5, 0.00585),
                    (3.0, 0.00595),
                ],
                ratio,
            ),
            length * width * depth,
            "L × W × D",
        ),
        Cut::Pear => (
            interpolate(
                &[
                    (1.25, 0.00615),
                    (1.5, 0.00600),
                    (1.66, 0.00590),
                    (2.0, 0.00575),
                ],
                ratio,
            ),
            length * width * depth,
            "L × W × D",
        ),
        Cut::Heart => (0.0059, length * width * depth, "L × W × D"),
        Cut::Trillion => (0.0057, length * width * depth, "L × W × D"),
        Cut::Baguette => (0.00915, length * width * depth, "L × W × D"),
        Cut::TaperedBaguette => (
            0.00915,
            length * (width + width2) / 2.0 * depth,
            "L × ((W + W2) / 2) × D",
        ),
        // Pierres de couleur : L × l × P × densité × 0,0026 (dôme haut), ramené au
        // facteur « diamant » pour garder une seule écriture.
        Cut::CabochonRound | Cut::CabochonOval => {
            (0.0026 * DIAMOND_SG, length * width * depth, "L × W × D")
        }
        Cut::Briolette | Cut::Rose => return None,
    };
    let material_factor = factor * sg / DIAMOND_SG;
    Some(TradeFormula {
        factor,
        material_factor,
        formula: format!("{text} × {material_factor:.5}"),
        carats: product * material_factor,
    })
}

/// A calibrated trade size.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Calibrated {
    /// Length (mm; diameter of a round, side of a trillion).
    pub length: f64,
    /// Width (mm; equal to the length for round and square cuts).
    pub width: f64,
    /// Narrow end of a tapered baguette (mm), else 0.
    pub width2: f64,
}

impl Calibrated {
    /// Trade label, e.g. `7×5`, `6.5`, `5×2.5×1.5`.
    pub fn label(&self) -> String {
        let f = |x: f64| {
            let t = format!("{x:.2}");
            t.trim_end_matches('0').trim_end_matches('.').to_string()
        };
        if self.width2 > 0.0 {
            format!("{}×{}×{}", f(self.length), f(self.width), f(self.width2))
        } else if (self.length - self.width).abs() < 1e-9 {
            f(self.length)
        } else {
            format!("{}×{}", f(self.length), f(self.width))
        }
    }
}

fn squares(from: f64, to: f64, step: f64) -> Vec<(f64, f64)> {
    let n = ((to - from) / step).round() as usize;
    (0..=n)
        .map(|i| from + step * i as f64)
        .map(|x| (x, x))
        .collect()
}

/// Calibrated trade sizes of a cut (empty when the cut is not sold calibrated).
pub fn calibrated(cut: Cut) -> Vec<Calibrated> {
    let rounds = || {
        let mut v = squares(1.0, 7.0, 0.5);
        v.extend(squares(8.0, 15.0, 1.0));
        v
    };
    const OVALS: &[(f64, f64)] = &[
        (5.0, 3.0),
        (6.0, 4.0),
        (7.0, 5.0),
        (8.0, 6.0),
        (9.0, 7.0),
        (10.0, 8.0),
        (11.0, 9.0),
        (12.0, 10.0),
        (14.0, 10.0),
        (14.0, 12.0),
        (16.0, 12.0),
        (18.0, 13.0),
        (20.0, 15.0),
    ];
    let list: Vec<(f64, f64)> = match cut {
        Cut::Round | Cut::Rose | Cut::CabochonRound => rounds(),
        Cut::Oval | Cut::CabochonOval => OVALS.to_vec(),
        Cut::Emerald | Cut::Radiant => {
            let mut v = OVALS.to_vec();
            v.extend([(25.0, 18.0), (27.0, 20.0), (30.0, 22.0)]);
            v
        }
        Cut::Pear => vec![
            (5.0, 3.0),
            (6.0, 4.0),
            (7.0, 5.0),
            (8.0, 6.0),
            (9.0, 6.0),
            (10.0, 7.0),
            (12.0, 8.0),
            (13.0, 9.0),
            (14.0, 9.0),
            (15.0, 10.0),
            (16.0, 12.0),
            (18.0, 13.0),
            (20.0, 15.0),
        ],
        Cut::Marquise => vec![
            (4.0, 2.0),
            (5.0, 2.5),
            (5.0, 3.0),
            (6.0, 3.0),
            (7.0, 3.5),
            (8.0, 4.0),
            (10.0, 5.0),
            (12.0, 6.0),
            (14.0, 7.0),
            (16.0, 8.0),
            (18.0, 9.0),
            (20.0, 10.0),
        ],
        Cut::Princess | Cut::Asscher => {
            let mut v = squares(1.5, 5.0, 0.5);
            v.extend(squares(6.0, 14.0, 1.0));
            v
        }
        Cut::Cushion => {
            let mut v = squares(2.0, 10.0, 1.0);
            v.extend([
                (6.0, 4.0),
                (8.0, 6.0),
                (10.0, 8.0),
                (11.0, 9.0),
                (12.0, 10.0),
                (14.0, 10.0),
                (14.0, 12.0),
            ]);
            v
        }
        Cut::Heart => [3.5, 4.0, 5.0, 6.0, 6.5, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0]
            .iter()
            .map(|&x| (x, x))
            .collect(),
        Cut::Trillion => squares(2.0, 16.0, 1.0),
        Cut::Baguette => vec![
            (2.0, 1.0),
            (3.0, 1.5),
            (4.0, 2.0),
            (5.0, 2.5),
            (6.0, 3.0),
            (7.0, 3.5),
        ],
        Cut::TaperedBaguette => {
            return vec![
                Calibrated {
                    length: 4.0,
                    width: 2.0,
                    width2: 1.5,
                },
                Calibrated {
                    length: 5.0,
                    width: 2.5,
                    width2: 1.5,
                },
            ];
        }
        Cut::Briolette => Vec::new(),
    };
    list.into_iter()
        .map(|(length, width)| Calibrated {
            length,
            width,
            width2: 0.0,
        })
        .collect()
}

/// A calibrated size near a stone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Nearest {
    /// Trade label (`7×5`).
    pub label: String,
    /// The size.
    pub size: Calibrated,
    /// Difference in length (mm, calibrated − stone).
    pub delta_length: f64,
    /// Difference in width (mm).
    pub delta_width: f64,
}

/// The `n` calibrated sizes closest to a plan size (by distance in mm).
pub fn nearest_calibrated(cut: Cut, length: f64, width: f64, n: usize) -> Vec<Nearest> {
    let symmetric = cut.is_symmetric() || cut == Cut::Trillion;
    let mut all: Vec<(f64, Calibrated)> = calibrated(cut)
        .into_iter()
        .map(|c| {
            let dl = c.length - length;
            let dw = if symmetric { 0.0 } else { c.width - width };
            ((dl * dl + dw * dw).sqrt(), c)
        })
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter()
        .take(n)
        .map(|(_, c)| Nearest {
            label: c.label(),
            size: c,
            delta_length: c.length - length,
            delta_width: if symmetric { 0.0 } else { c.width - width },
        })
        .collect()
}

/// Purchase estimate of a stone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Estimate {
    /// Cut identifier.
    pub cut: String,
    /// Cut name (French).
    pub cut_name: String,
    /// Material identifier.
    pub material: String,
    /// Specific gravity used (g/cm³).
    pub sg: f64,
    /// Full probable dimensions (default or given proportions).
    pub dimensions: GemDims,
    /// Proportions used.
    pub proportions: Proportions,
    /// Weight by the trade formula (ct), when the cut has one.
    pub carats_trade: Option<f64>,
    /// The trade formula used.
    pub formula: Option<String>,
    /// Weight of the 3D model (ct): volume × density.
    pub carats_model: f64,
    /// Volume of the 3D model (mm³).
    pub volume_mm3: f64,
    /// Closest calibrated trade sizes (best first).
    pub calibrated: Vec<Nearest>,
}

/// Estimates the full dimensions and the weight of a stone. `depth` overrides the
/// total depth of the model (a measured depth, mm): the model is then scaled along
/// its height.
pub fn estimate(spec: &GemSpec, stone: &Stone, depth: Option<f64>) -> Result<Estimate, GemError> {
    let gem = spec.build()?;
    let mut dims = gem.dims;
    let mut volume = gem.volume();
    if let Some(d) = depth {
        if !(d.is_finite() && d > 0.0) {
            return Err(GemError {
                key: "depth",
                message: "the depth must be positive".into(),
            });
        }
        let k = d / dims.depth_mm;
        volume *= k;
        for x in [
            &mut dims.depth_mm,
            &mut dims.crown_height_mm,
            &mut dims.pavilion_depth_mm,
            &mut dims.girdle_mm,
        ] {
            *x *= k;
        }
        for x in [
            &mut dims.depth_pct,
            &mut dims.crown_height_pct,
            &mut dims.pavilion_depth_pct,
        ] {
            *x *= k;
        }
        dims.pavilion_angle_deg = if dims.pavilion_depth_mm > 1e-9 {
            (dims.pavilion_depth_mm / (spec.width / 2.0))
                .atan()
                .to_degrees()
        } else {
            90.0
        };
    }
    let trade = trade_carats(
        spec.cut,
        spec.length,
        spec.width,
        spec.width2,
        dims.depth_mm,
        stone.sg,
    );
    Ok(Estimate {
        cut: spec.cut.id().into(),
        cut_name: spec.cut.info().name_fr.into(),
        material: stone.id.into(),
        sg: stone.sg,
        dimensions: dims,
        proportions: spec.proportions,
        carats_trade: trade.as_ref().map(|t| t.carats),
        formula: trade.map(|t| t.formula),
        carats_model: carats_of_volume(volume, stone.sg),
        volume_mm3: volume,
        calibrated: nearest_calibrated(spec.cut, spec.length, spec.width, 3),
    })
}

/// Plan size of a stone of `carats`: the definition is scaled (keeping its ratio and
/// proportions) until its weight matches — by the trade formula when the cut has one,
/// else by the model volume. Returns the scaled definition.
pub fn size_for_carats(spec: &GemSpec, stone: &Stone, carats: f64) -> Result<GemSpec, GemError> {
    if !(carats.is_finite() && carats > 0.0 && carats < 100_000.0) {
        return Err(GemError {
            key: "carats",
            message: "the weight must be positive (carats)".into(),
        });
    }
    let unit = spec.build()?;
    let at_unit = trade_carats(
        spec.cut,
        spec.length,
        spec.width,
        spec.width2,
        unit.dims.depth_mm,
        stone.sg,
    )
    .map_or_else(|| carats_of_volume(unit.volume(), stone.sg), |t| t.carats);
    // Le poids varie comme le cube de l'échelle (briolette : sa longueur aussi).
    let k = (carats / at_unit).cbrt();
    let mut out = *spec;
    out.length *= k;
    out.width *= k;
    out.width2 *= k;
    Ok(out)
}

/// `true` when the trade formula applies to the cut (every family but the briolette
/// and the rose).
pub fn has_trade_formula(cut: Cut) -> bool {
    !matches!(cut.family(), Family::Briolette | Family::Rose)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jewelry::cut::CUTS;
    use crate::jewelry::stones::stone;

    fn diamond() -> Stone {
        stone("diamond").expect("diamond")
    }

    #[test]
    fn a_6_5_mm_round_diamond_weighs_about_one_carat() {
        let spec = GemSpec::new(Cut::Round, 6.5, None);
        let e = estimate(&spec, &diamond(), None).expect("estimate");
        let trade = e.carats_trade.expect("trade");
        assert!((trade - 1.0).abs() < 0.06, "trade {trade}");
        assert!(
            (e.carats_model - 1.0).abs() < 0.08,
            "model {}",
            e.carats_model
        );
        assert_eq!(e.calibrated[0].label, "6.5");
    }

    #[test]
    fn known_round_sizes() {
        // Correspondances usuelles diamètre ↔ poids (rond brillant bien taillé).
        for (mm, ct) in [(4.1, 0.25), (5.15, 0.5), (8.1, 2.0)] {
            let e = estimate(&GemSpec::new(Cut::Round, mm, None), &diamond(), None).expect("e");
            let t = e.carats_trade.expect("trade");
            assert!(
                (t / ct - 1.0).abs() < 0.08,
                "{mm} mm: {t} ct, expected {ct}"
            );
        }
    }

    #[test]
    fn sapphire_weighs_more_than_diamond() {
        let spec = GemSpec::new(Cut::Oval, 7.0, Some(5.0));
        let d = estimate(&spec, &diamond(), None).expect("d");
        let s = estimate(&spec, &stone("saphir").expect("s"), None).expect("s");
        let k = s.carats_trade.expect("s") / d.carats_trade.expect("d");
        assert!((k - 4.0 / 3.52).abs() < 1e-9);
        assert_eq!(d.calibrated[0].label, "7×5");
    }

    #[test]
    fn inverse_finds_back_the_size() {
        let d = diamond();
        let spec = size_for_carats(&GemSpec::new(Cut::Round, 1.0, None), &d, 1.0).expect("s");
        assert!((spec.length - 6.45).abs() < 0.1, "{}", spec.length);
        for &cut in CUTS {
            let base = GemSpec::new(cut, 1.0, None);
            let s = size_for_carats(&base, &d, 2.0).expect("size");
            let e = estimate(&s, &d, None).expect("e");
            let w = e.carats_trade.unwrap_or(e.carats_model);
            assert!((w - 2.0).abs() < 1e-6, "{cut:?}: {w}");
        }
    }

    #[test]
    fn model_and_trade_agree_within_reason() {
        for &cut in CUTS {
            if !has_trade_formula(cut) {
                continue;
            }
            let e = estimate(&GemSpec::new(cut, 8.0, None), &diamond(), None).expect("e");
            let t = e.carats_trade.expect("trade");
            let r = e.carats_model / t;
            // Les tailles « bombées » du commerce (cœur, coussin, triangle) pèsent plus
            // que le modèle, aux facettes planes ; voir doc 22 §4.
            assert!(
                (0.7..1.35).contains(&r),
                "{cut:?}: model {} trade {t}",
                e.carats_model
            );
        }
    }

    #[test]
    fn measured_depth_scales_the_estimate() {
        let spec = GemSpec::new(Cut::Round, 6.5, None);
        let a = estimate(&spec, &diamond(), None).expect("a");
        let b = estimate(&spec, &diamond(), Some(a.dimensions.depth_mm * 1.1)).expect("b");
        assert!((b.carats_model / a.carats_model - 1.1).abs() < 1e-9);
        assert!((b.carats_trade.expect("b") / a.carats_trade.expect("a") - 1.1).abs() < 1e-9);
    }
}
