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

/// Coloured-stone trade factor of a cut (`ct = factor × SG × size × depth`), when the
/// trade publishes one. Coloured stones are cut fuller than diamonds: these factors
/// are 10 to 25 % above the diamond ones scaled by `SG / 3.52`.
pub fn colored_factor(cut: Cut, ratio: f64) -> Option<f64> {
    Some(match cut {
        Cut::Round => 0.0018,
        Cut::Oval => 0.0020,
        Cut::Pear | Cut::Trillion => 0.0018,
        Cut::Marquise => 0.0017,
        Cut::Heart => 0.0021,
        Cut::Cushion => {
            if ratio < 1.1 {
                0.0018
            } else {
                0.0022
            }
        }
        Cut::Princess => 0.0024,
        Cut::Asscher => 0.0023,
        Cut::Emerald | Cut::Baguette | Cut::TaperedBaguette => 0.0025,
        Cut::Radiant => 0.0026,
        // Le cabochon a son facteur selon la hauteur du dôme : voir `cabochon_factor`.
        Cut::CabochonRound | Cut::CabochonOval => return None,
        Cut::Briolette | Cut::Rose => return None,
    })
}

/// Trade factor of a cabochon (`ct = factor × SG × L × W × D`) from the height of its
/// dome (`depth / width`): 0.0026 for a high dome (40 % and more), 0.0029 for a low one
/// (25 % and less), interpolated between (IGS).
pub fn cabochon_factor(dome: f64) -> f64 {
    interpolate(&[(0.25, 0.0029), (0.40, 0.0026)], dome)
}

/// Usual length / width ratios of a cut, where its trade formula holds (`None`: any).
/// Outside, the formula is extrapolated and the estimate says so (doc 23, E-20).
pub fn trade_ratio_range(cut: Cut) -> Option<(f64, f64)> {
    Some(match cut {
        Cut::Oval | Cut::CabochonOval => (1.2, 1.6),
        Cut::Pear => (1.25, 2.0),
        Cut::Marquise => (1.5, 3.0),
        Cut::Emerald => (1.0, 2.5),
        Cut::Radiant => (1.0, 1.5),
        Cut::Cushion => (1.0, 1.25),
        Cut::Heart => (0.85, 1.15),
        Cut::Baguette | Cut::TaperedBaguette => (1.5, 4.0),
        _ => return None,
    })
}

/// Weight of a stone by the trade formula of its cut (`None` for the briolette and
/// the rose, which have none). `depth` is the total depth (mm). A diamond uses the
/// diamond factors; another stone the coloured-stone factor of the cut × SG when there
/// is one, else the diamond factor × `SG / 3.52`.
pub fn trade_carats(
    cut: Cut,
    length: f64,
    width: f64,
    width2: f64,
    depth: f64,
    sg: f64,
    diamond: bool,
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
        // Pierres de couleur : L × l × P × densité × 0,0026 (dôme haut) à 0,0029 (dôme
        // bas), ramené au facteur « diamant » pour garder une seule écriture (doc 23,
        // E-35).
        Cut::CabochonRound | Cut::CabochonOval => (
            cabochon_factor(depth / width) * DIAMOND_SG,
            length * width * depth,
            "L × W × D",
        ),
        Cut::Briolette | Cut::Rose => return None,
    };
    // Une pierre de couleur est taillée plus pleine qu'un diamant : son facteur n'est
    // jamais plus bas que celui du diamant ramené à sa densité. Sans cette borne, un
    // coussin en corindon pesait moins que le même coussin en diamant, moins dense
    // (doc 23, E-12).
    let material_factor = match colored_factor(cut, ratio) {
        Some(f) if !diamond => (f * sg).max(factor * sg / DIAMOND_SG),
        _ => factor * sg / DIAMOND_SG,
    };
    Some(TradeFormula {
        factor,
        material_factor,
        formula: format!("{text} × {material_factor:.5}"),
        carats: product * material_factor,
    })
}

/// A correction of the trade weight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Correction {
    /// `girdle`, `bulge` or `shoulders`.
    pub reason: String,
    /// Percent added to the weight (negative: removed).
    pub percent: f64,
}

/// Trade corrections of a stone (girdle thickness, pavilion bulge, oval / pear /
/// marquise shoulders), from the estimation guides (PROVENANCE.md).
pub fn trade_corrections(spec: &GemSpec) -> Vec<Correction> {
    let mut out = Vec::new();
    let g = spec.proportions.girdle_pct;
    let girdle = if g < 2.0 {
        -1.5
    } else if g <= 3.5 {
        0.0
    } else if g <= 4.5 {
        1.5
    } else if g <= 6.0 {
        3.5
    } else if g <= 8.0 {
        5.5
    } else {
        8.5
    };
    if girdle != 0.0 {
        out.push(Correction {
            reason: "girdle".into(),
            percent: girdle,
        });
    }
    let shape = spec.shape();
    if super::shape::planar_brilliant(spec.cut) && shape.bulge_deg > 0.0 {
        // Bombé : la formule du commerce suppose un pavillon droit ; on ajoute ce que le
        // bombé ajoute au volume du modèle (les guides donnent +3 à +18 %).
        let mut flat = *spec;
        flat.shape.bulge_deg = Some(0.0);
        if let (Ok(a), Ok(b)) = (spec.build(), flat.build()) {
            let pct = 100.0 * (a.volume() / b.volume() - 1.0);
            if pct > 0.05 {
                out.push(Correction {
                    reason: "bulge".into(),
                    percent: pct,
                });
            }
        }
    }
    if super::shape::has_lame_outline(spec.cut) && spec.shape.shoulders.is_some() {
        // Épaules pleines : jusqu'à +10 % ; épaules droites : −1 à −5 %.
        let p = shape.shoulders;
        let pct = if p >= 2.0 {
            (10.0 * (p - 2.0) / 0.6).min(10.0)
        } else {
            (-5.0 * (2.0 - p) / 0.5).max(-5.0)
        };
        if pct.abs() > 0.05 {
            out.push(Correction {
                reason: "shoulders".into(),
                percent: pct,
            });
        }
    }
    out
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
        .map(|i| ((from + step * i as f64) * 100.0).round() / 100.0)
        .map(|x| (x, x))
        .collect()
}

/// Calibrated trade sizes of a cut (empty when the cut is not sold calibrated).
pub fn calibrated(cut: Cut) -> Vec<Calibrated> {
    // Ronds : mêlé au 0,1 mm de 1 à 3 mm (stock d'un négociant de diamants : une
    // source, doc 23 E-34), puis par 0,5 mm jusqu'à 7,5 mm, puis par 1 mm.
    let rounds = |melee: bool| {
        let mut v = if melee {
            squares(1.0, 3.0, 0.1)
        } else {
            squares(1.0, 3.0, 0.5)
        };
        v.extend(squares(3.5, 7.5, 0.5));
        v.extend(squares(8.0, 15.0, 1.0));
        v
    };
    const OVALS: &[(f64, f64)] = &[
        (4.0, 3.0),
        (5.0, 3.0),
        (5.0, 4.0),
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
        Cut::Round => rounds(true),
        Cut::Rose | Cut::CabochonRound => rounds(false),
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
    /// Trade weight with the trade's corrections for the girdle, the bulge and the
    /// shoulders (ct).
    pub carats_trade_corrected: Option<f64>,
    /// Corrections applied to the trade weight (`(reason, percent)`).
    pub corrections: Vec<Correction>,
    /// Comparison with the measured weight, when known.
    pub weight_check: Option<super::shape::WeightCheck>,
    /// Weight of the 3D model (ct): volume × density.
    pub carats_model: f64,
    /// Volume of the 3D model (mm³).
    pub volume_mm3: f64,
    /// Closest calibrated trade sizes (best first).
    pub calibrated: Vec<Nearest>,
    /// Weight range (ct): from the lightest to the heaviest of the model, trade and
    /// corrected trade weights (doc 23, E-12). A stone of this size usually weighs
    /// within it, depending on how it is cut.
    pub carats_range: [f64; 2],
    /// Gap between the model and the trade formula (%, model / trade − 1).
    pub model_vs_trade_pct: Option<f64>,
    /// Notes on the estimate: `model_trade_disagree` (the model and the formula differ
    /// by more than 10 %), `ratio_out_of_range` (the trade formula is extrapolated).
    pub notes: Vec<String>,
    /// Usual length / width ratios of the cut, when the trade formula has a range.
    pub ratio_range: Option<[f64; 2]>,
    /// Coloured stone of unknown depth: trade weight at a total depth of 60 and 70 % of
    /// the width, the usual depths of coloured stones (JCK; doc 23, A-11). `None` for a
    /// diamond, a cut without a trade formula, or once the depth is measured.
    pub carats_depth_range: Option<[f64; 2]>,
}

/// Usual total depth of coloured stones, % of the width (JCK: 60 to 70 %).
pub const COLOURED_DEPTH_PCT: [f64; 2] = [60.0, 70.0];

/// Estimates the full dimensions and the weight of a stone. `depth` is a measured
/// total depth (mm): the pavilion angle (pavilion depth of a step cut) is solved so that
/// the model has exactly this depth.
pub fn estimate(spec: &GemSpec, stone: &Stone, depth: Option<f64>) -> Result<Estimate, GemError> {
    let mut spec = *spec;
    if let Some(d) = depth {
        let m = super::shape::Measures {
            depth: Some(d),
            ..Default::default()
        };
        super::shape::apply_measures(spec.cut, spec.width, &mut spec.proportions, &m)
            .map_err(|(key, message)| GemError { key, message })?;
    }
    estimate_with(&spec, stone, None)
}

/// Estimate of an already measured stone, compared with its measured weight.
pub fn estimate_with(
    spec: &GemSpec,
    stone: &Stone,
    measured_carats: Option<f64>,
) -> Result<Estimate, GemError> {
    let gem = spec.build()?;
    let dims = gem.dims;
    let volume = gem.volume();
    let trade = trade_carats(
        spec.cut,
        spec.length,
        spec.width,
        spec.width2,
        dims.depth_mm,
        stone.sg,
        stone.id == "diamond",
    );
    let corrections = trade_corrections(spec);
    let total: f64 = corrections.iter().map(|c| c.percent).sum();
    let carats_model = carats_of_volume(volume, stone.sg);
    let corrected = trade.as_ref().map(|t| t.carats * (1.0 + total / 100.0));
    let weights: Vec<f64> = [
        Some(carats_model),
        trade.as_ref().map(|t| t.carats),
        corrected,
    ]
    .into_iter()
    .flatten()
    .collect();
    let lo = weights.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = weights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let gap = trade
        .as_ref()
        .map(|t| 100.0 * (carats_model / t.carats - 1.0));
    let mut notes = Vec::new();
    if gap.is_some_and(|g| g.abs() > 10.0) {
        notes.push("model_trade_disagree".to_string());
    }
    let range = trade_ratio_range(spec.cut);
    let ratio = spec.length / spec.width;
    if trade.is_some() && range.is_some_and(|(a, b)| ratio < a - 1e-9 || ratio > b + 1e-9) {
        notes.push("ratio_out_of_range".to_string());
    }
    Ok(Estimate {
        cut: spec.cut.id().into(),
        cut_name: spec.cut.info().name_fr.into(),
        material: stone.id.into(),
        sg: stone.sg,
        dimensions: dims,
        proportions: spec.proportions,
        carats_trade: trade.as_ref().map(|t| t.carats),
        carats_trade_corrected: corrected,
        formula: trade.map(|t| t.formula),
        corrections,
        weight_check: measured_carats
            .filter(|c| c.is_finite() && *c > 0.0)
            .map(|c| super::shape::weight_check(carats_model, c)),
        carats_model,
        volume_mm3: volume,
        calibrated: nearest_calibrated(spec.cut, spec.length, spec.width, 3),
        carats_range: [lo, hi],
        model_vs_trade_pct: gap,
        notes,
        ratio_range: range.map(|(a, b)| [a, b]),
        carats_depth_range: if stone.id == "diamond" {
            None
        } else {
            let at = |pct: f64| {
                trade_carats(
                    spec.cut,
                    spec.length,
                    spec.width,
                    spec.width2,
                    pct / 100.0 * spec.width,
                    stone.sg,
                    false,
                )
                .map(|t| t.carats)
            };
            match (at(COLOURED_DEPTH_PCT[0]), at(COLOURED_DEPTH_PCT[1])) {
                (Some(a), Some(b)) => Some([a.min(b), a.max(b)]),
                _ => None,
            }
        },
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
        stone.id == "diamond",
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
        // Pierre de couleur : facteur « couleur » de l'ovale (0,0020 × densité), plus
        // plein que le facteur diamant (0,0062 / 3,52 = 0,00176).
        let k = s.carats_trade.expect("s") / d.carats_trade.expect("d");
        assert!((k - 0.0020 * 4.0 / 0.0062).abs() < 1e-9, "{k}");
        assert!(s.carats_model / d.carats_model > 1.13);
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
    fn a_measured_depth_is_matched_exactly() {
        let spec = GemSpec::new(Cut::Oval, 7.0, Some(5.0));
        let a = estimate(&spec, &diamond(), None).expect("a");
        let b = estimate(&spec, &diamond(), Some(a.dimensions.depth_mm * 1.1)).expect("b");
        assert!((b.dimensions.depth_mm / a.dimensions.depth_mm - 1.1).abs() < 1e-6);
        assert!(b.carats_model > a.carats_model * 1.05);
        assert!((b.carats_trade.expect("b") / a.carats_trade.expect("a") - 1.1).abs() < 1e-6);
    }

    #[test]
    fn commercial_stones_get_the_trade_corrections() {
        use crate::jewelry::shape::Quality;
        let spec = GemSpec::new(Cut::Oval, 7.0, Some(5.0)).with_quality(Quality::Commercial);
        let e = estimate(&spec, &stone("saphir").expect("s"), None).expect("e");
        let reasons: Vec<&str> = e.corrections.iter().map(|c| c.reason.as_str()).collect();
        assert_eq!(reasons, ["girdle", "bulge"]);
        assert!(e.carats_trade_corrected.expect("c") > e.carats_trade.expect("t"));
        let w =
            estimate_with(&spec, &stone("saphir").expect("s"), Some(e.carats_model)).expect("w");
        assert!(w.weight_check.expect("check").deviation_pct.abs() < 1e-9);
    }
}
