//! Fitting the model of a stone to a real one: outline points clicked on a calibrated
//! photo seen from above, silhouette points of a profile photo.
//!
//! Conception (français, doc 22 §3.7) : moindres carrés non linéaires
//! (Levenberg–Marquardt, jacobien par différences finies). Le résidu d'un point est sa
//! **distance signée** au contour du modèle (positive dehors), en mm. Les paramètres de
//! forme (épaules, asymétrie) ont un **rappel** faible vers leur valeur par défaut :
//! avec peu de points, ils restent à la valeur de la taille au lieu de partir n'importe
//! où. Le contour est posé dans le repère de la photo par un centre et un angle.
//!
//! Vue de profil : la silhouette du modèle (enveloppe convexe de ses sommets projetés)
//! est ajustée de la même façon, en faisant varier les angles (ou hauteurs) de couronne
//! et de pavillon et l'épaisseur du rondiste ; la longueur et la largeur restent celles
//! de la vue de dessus.

use super::cut::{Cut, Family};
use super::gem::{GemSpec, outline_polygon};
use super::shape::{has_ends, has_lame_outline, has_shoulders};
use serde::{Deserialize, Serialize};

/// Result of an outline fit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct OutlineFit {
    /// Fitted length (mm).
    pub length: f64,
    /// Fitted width (mm).
    pub width: f64,
    /// Fitted shoulders exponent (cuts that have one).
    pub shoulders: Option<f64>,
    /// Fitted ends exponent (oval: equal to the shoulders).
    pub ends: Option<f64>,
    /// Fitted asymmetry (oval with enough points, pear).
    pub asymmetry: Option<f64>,
    /// Angle of the length axis in the photo frame (degrees, counter-clockwise).
    pub angle_deg: f64,
    /// Centre of the stone in the photo frame (mm).
    pub centre: [f64; 2],
    /// Signed distance of every point to the fitted outline (mm, positive outside).
    pub residuals: Vec<f64>,
    /// Largest distance (mm).
    pub max_mm: f64,
    /// Mean distance (mm).
    pub mean_mm: f64,
    /// Fitted outline in the photo frame (mm), for the overlay.
    pub outline: Vec<[f64; 2]>,
    /// How much the fitted values move when one point is left out (jackknife standard
    /// deviation, doc 23 E-23): a clicked point is rarely better than 0.1 mm.
    #[serde(default)]
    pub uncertainty: Option<FitUncertainty>,
    /// Fewer than 16 points: click 16 to 24 points for a reliable shape.
    #[serde(default)]
    pub few_points: bool,
}

/// Uncertainty of an outline fit (one standard deviation).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FitUncertainty {
    /// On the length (mm).
    pub length_mm: f64,
    /// On the width (mm).
    pub width_mm: f64,
    /// On the shoulders exponent.
    pub shoulders: Option<f64>,
}

/// Points recommended for an outline fit.
pub const RECOMMENDED_POINTS: usize = 16;

/// Result of a profile fit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ProfileFit {
    /// Crown angle (brilliants, degrees).
    pub crown_angle: Option<f64>,
    /// Pavilion angle (brilliants, degrees).
    pub pavilion_angle: Option<f64>,
    /// Crown height (% of the width: step cuts, cabochons).
    pub crown_height_pct: Option<f64>,
    /// Pavilion depth (% of the width: step cuts).
    pub pavilion_depth_pct: Option<f64>,
    /// Girdle thickness (% of the width).
    pub girdle_pct: f64,
    /// Total depth of the fitted model (mm).
    pub depth_mm: f64,
    /// Crown height of the fitted model (mm).
    pub crown_height_mm: f64,
    /// Signed distances (mm).
    pub residuals: Vec<f64>,
    /// Largest distance (mm).
    pub max_mm: f64,
    /// Mean distance (mm).
    pub mean_mm: f64,
    /// Fitted silhouette in the photo frame (mm).
    pub outline: Vec<[f64; 2]>,
}

/// Signed distance from `q` to a closed polygon (positive outside).
pub fn signed_distance(poly: &[[f64; 2]], q: [f64; 2]) -> f64 {
    let n = poly.len();
    let mut best = f64::MAX;
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let e = [b[0] - a[0], b[1] - a[1]];
        let l2 = (e[0] * e[0] + e[1] * e[1]).max(1e-300);
        let t = (((q[0] - a[0]) * e[0] + (q[1] - a[1]) * e[1]) / l2).clamp(0.0, 1.0);
        let d = ((a[0] + t * e[0] - q[0]).powi(2) + (a[1] + t * e[1] - q[1]).powi(2)).sqrt();
        best = best.min(d);
        if (a[1] > q[1]) != (b[1] > q[1]) {
            let x = a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if q[0] < x {
                inside = !inside;
            }
        }
    }
    if inside { -best } else { best }
}

fn place(poly: &[[f64; 2]], c: [f64; 2], theta: f64) -> Vec<[f64; 2]> {
    let (s, co) = theta.sin_cos();
    poly.iter()
        .map(|p| [c[0] + co * p[0] - s * p[1], c[1] + s * p[0] + co * p[1]])
        .collect()
}

/// Levenberg–Marquardt on `residuals(x)`; `lo`, `hi` bound each parameter.
fn levenberg(
    mut x: Vec<f64>,
    lo: &[f64],
    hi: &[f64],
    residuals: &dyn Fn(&[f64]) -> Option<Vec<f64>>,
) -> Vec<f64> {
    let n = x.len();
    let cost = |r: &[f64]| r.iter().map(|v| v * v).sum::<f64>();
    let Some(mut r) = residuals(&x) else {
        return x;
    };
    let mut c = cost(&r);
    let mut mu = 1e-3;
    for _ in 0..80 {
        let m = r.len();
        let mut jac = vec![vec![0.0; n]; m];
        for k in 0..n {
            let h = 1e-6 * x[k].abs().max(1e-2);
            let mut xp = x.clone();
            xp[k] += h;
            let mut xm = x.clone();
            xm[k] -= h;
            let (Some(rp), Some(rm)) = (residuals(&xp), residuals(&xm)) else {
                continue;
            };
            for i in 0..m {
                jac[i][k] = (rp[i] - rm[i]) / (2.0 * h);
            }
        }
        let mut jtj = vec![vec![0.0; n]; n];
        let mut jtr = vec![0.0; n];
        for i in 0..m {
            for a in 0..n {
                jtr[a] += jac[i][a] * r[i];
                for b in 0..n {
                    jtj[a][b] += jac[i][a] * jac[i][b];
                }
            }
        }
        let mut improved = false;
        for _ in 0..12 {
            let mut a = jtj.clone();
            for k in 0..n {
                a[k][k] += mu * (1.0 + jtj[k][k]);
            }
            let Some(delta) = solve(a, jtr.iter().map(|v| -v).collect()) else {
                mu *= 10.0;
                continue;
            };
            let xn: Vec<f64> = (0..n)
                .map(|k| (x[k] + delta[k]).clamp(lo[k], hi[k]))
                .collect();
            if let Some(rn) = residuals(&xn) {
                let cn = cost(&rn);
                if cn < c {
                    let step: f64 = (0..n).map(|k| (xn[k] - x[k]).abs()).sum();
                    x = xn;
                    r = rn;
                    let gain = c - cn;
                    c = cn;
                    mu = (mu / 3.0).max(1e-9);
                    improved = step > 1e-10 && gain > 1e-14;
                    break;
                }
            }
            mu *= 10.0;
        }
        if !improved {
            break;
        }
    }
    x
}

/// Gaussian elimination with partial pivoting.
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let piv = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[piv][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, piv);
        b.swap(col, piv);
        for row in col + 1..n {
            let f = a[row][col] / a[col][col];
            for k in col..n {
                a[row][k] -= f * a[col][k];
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|k| a[i][k] * x[k]).sum();
        x[i] = (b[i] - s) / a[i][i];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// Weight of the pull of a shape parameter towards its default (mm per unit).
const PRIOR: f64 = 0.02;

/// Fits the outline of `base` (its cut and default shape) to `points` (mm, photo
/// frame, at least 4), with its uncertainty. `None` when there are too few points.
pub fn fit_outline(base: &GemSpec, points: &[[f64; 2]]) -> Option<OutlineFit> {
    let mut fit = fit_outline_once(base, points)?;
    let n = points.len();
    fit.few_points = n < RECOMMENDED_POINTS;
    if n >= 6 {
        // Jackknife : on refait l'ajustement sans chaque point tour à tour.
        let mut ls = Vec::new();
        let mut ws = Vec::new();
        let mut ps = Vec::new();
        for i in 0..n {
            let rest: Vec<[f64; 2]> = points
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, p)| *p)
                .collect();
            if let Some(f) = fit_outline_once(base, &rest) {
                ls.push(f.length);
                ws.push(f.width);
                if let Some(p) = f.shoulders {
                    ps.push(p);
                }
            }
        }
        let sd = |v: &[f64]| {
            let k = v.len() as f64;
            if k < 2.0 {
                return 0.0;
            }
            let m = v.iter().sum::<f64>() / k;
            ((k - 1.0) / k * v.iter().map(|x| (x - m).powi(2)).sum::<f64>()).sqrt()
        };
        fit.uncertainty = Some(FitUncertainty {
            length_mm: sd(&ls),
            width_mm: sd(&ws),
            shoulders: (!ps.is_empty()).then(|| sd(&ps)),
        });
    }
    Some(fit)
}

fn fit_outline_once(base: &GemSpec, points: &[[f64; 2]]) -> Option<OutlineFit> {
    let cut = base.cut;
    if points.len() < 4
        || points
            .iter()
            .any(|p| !(p[0].is_finite() && p[1].is_finite()))
    {
        return None;
    }
    let n = points.len() as f64;
    let c0 = points
        .iter()
        .fold([0.0, 0.0], |s, p| [s[0] + p[0] / n, s[1] + p[1] / n]);
    // Axe principal (analyse en composantes principales).
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for p in points {
        let (dx, dy) = (p[0] - c0[0], p[1] - c0[1]);
        sxx += dx * dx;
        syy += dy * dy;
        sxy += dx * dy;
    }
    let theta0 = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let extent = |t: f64| {
        let (s, c) = t.sin_cos();
        let v: Vec<f64> = points
            .iter()
            .map(|p| (p[0] - c0[0]) * c + (p[1] - c0[1]) * s)
            .collect();
        v.iter().copied().fold(f64::MIN, f64::max) - v.iter().copied().fold(f64::MAX, f64::min)
    };
    let (l0, w0) = (
        extent(theta0).max(0.2),
        extent(theta0 + std::f64::consts::FRAC_PI_2).max(0.2),
    );
    let round_like = cut.is_symmetric() && cut != Cut::Cushion && cut != Cut::Trillion;
    let shape0 = base.shape();
    let free_shoulders = has_shoulders(cut);
    let free_asym = cut == Cut::Pear || (cut == Cut::Oval && points.len() >= 9);
    // x = [cx, cy, θ, L, W, p, x₀]
    let x0 = vec![
        c0[0],
        c0[1],
        theta0,
        l0.max(w0),
        if round_like { l0.max(w0) } else { l0.min(w0) },
        shape0.shoulders,
        shape0.asymmetry,
    ];
    let spec_of = |x: &[f64]| {
        let mut s = *base;
        s.length = x[3];
        s.width = if round_like { x[3] } else { x[4] };
        if free_shoulders {
            s.shape.shoulders = Some(x[5]);
            if has_ends(cut) && cut == Cut::Oval {
                s.shape.ends = Some(x[5]);
            }
        }
        if free_asym && has_lame_outline(cut) {
            s.shape.asymmetry = Some(x[6]);
        }
        s
    };
    let residuals = |x: &[f64]| -> Option<Vec<f64>> {
        let s = spec_of(x);
        if s.length <= 0.0 || s.width <= 0.0 {
            return None;
        }
        let poly = place(&outline_polygon(&s), [x[0], x[1]], x[2]);
        let mut r: Vec<f64> = points.iter().map(|&q| signed_distance(&poly, q)).collect();
        r.push(PRIOR * (x[5] - shape0.shoulders));
        r.push(PRIOR * (x[6] - shape0.asymmetry));
        if round_like {
            r.push(x[4] - x[3]);
        }
        Some(r)
    };
    let big = 10.0 * (l0 + w0);
    let (pl, ph) = if cut == Cut::Cushion {
        (2.0, 8.0)
    } else {
        (1.2, 5.0)
    };
    let lo = |x: &[f64]| {
        vec![
            x[0] - big,
            x[1] - big,
            x[2] - 10.0,
            0.05,
            0.05,
            if free_shoulders { pl } else { x[5] },
            if free_asym { -0.6 } else { x[6] },
        ]
    };
    let hi = |x: &[f64]| {
        vec![
            x[0] + big,
            x[1] + big,
            x[2] + 10.0,
            big,
            big,
            if free_shoulders { ph } else { x[5] },
            if free_asym { 0.6 } else { x[6] },
        ]
    };
    // L'axe principal a deux sens : la pointe d'une poire peut être d'un côté ou de
    // l'autre ; on garde le meilleur.
    let mut best: Option<(f64, Vec<f64>)> = None;
    let starts = if cut.is_symmetric() || cut == Cut::Oval || cut == Cut::Marquise {
        vec![theta0]
    } else {
        vec![theta0, theta0 + std::f64::consts::PI]
    };
    for t in starts {
        let mut start = x0.clone();
        start[2] = t;
        let x = levenberg(start.clone(), &lo(&start), &hi(&start), &residuals);
        let r = residuals(&x)?;
        let c: f64 = r[..points.len()].iter().map(|v| v * v).sum();
        if best.as_ref().is_none_or(|b| c < b.0) {
            best = Some((c, x));
        }
    }
    let (_, x) = best?;
    let s = spec_of(&x);
    let poly = place(&outline_polygon(&s), [x[0], x[1]], x[2]);
    let res: Vec<f64> = points.iter().map(|&q| signed_distance(&poly, q)).collect();
    let max_mm = res.iter().map(|v| v.abs()).fold(0.0, f64::max);
    let mean_mm = res.iter().map(|v| v.abs()).sum::<f64>() / n;
    let mut angle = x[2].to_degrees() % 360.0;
    if angle > 180.0 {
        angle -= 360.0;
    } else if angle <= -180.0 {
        angle += 360.0;
    }
    Some(OutlineFit {
        length: s.length,
        width: s.width,
        shoulders: free_shoulders.then_some(x[5]),
        ends: (cut == Cut::Oval).then_some(x[5]),
        asymmetry: (free_asym && has_lame_outline(cut)).then_some(x[6]),
        angle_deg: angle,
        centre: [x[0], x[1]],
        residuals: res,
        max_mm,
        mean_mm,
        outline: poly,
        uncertainty: None,
        few_points: false,
    })
}

/// Convex hull (counter-clockwise) of plan points.
pub fn convex_hull(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut p: Vec<[f64; 2]> = points.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let mut lower: Vec<[f64; 2]> = Vec::new();
    for &q in &p {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], q) <= 0.0 {
            lower.pop();
        }
        lower.push(q);
    }
    let mut upper: Vec<[f64; 2]> = Vec::new();
    for &q in p.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], q) <= 0.0 {
            upper.pop();
        }
        upper.push(q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Side silhouette of a stone (mm): seen along Y (`across = false`: horizontal axis X,
/// the length) or along X (`across = true`: horizontal axis Y, the width); vertical Z.
pub fn silhouette(spec: &GemSpec, across: bool) -> Option<Vec<[f64; 2]>> {
    let g = spec.build().ok()?;
    let pts: Vec<[f64; 2]> = g
        .positions
        .iter()
        .map(|p| [if across { p.y } else { p.x }, p.z])
        .collect();
    Some(convex_hull(&pts))
}

/// Fits the crown and pavilion of `base` to silhouette `points` of a profile photo
/// (mm, horizontal axis along the length unless `across`, vertical axis up: table at
/// the top).
pub fn fit_profile(base: &GemSpec, points: &[[f64; 2]], across: bool) -> Option<ProfileFit> {
    if points.len() < 4
        || points
            .iter()
            .any(|p| !(p[0].is_finite() && p[1].is_finite()))
    {
        return None;
    }
    let family = base.cut.family();
    let p0 = base.proportions;
    let n = points.len() as f64;
    let c0 = points
        .iter()
        .fold([0.0, 0.0], |s, p| [s[0] + p[0] / n, s[1] + p[1] / n]);
    // x = [cx, cz, θ, a, b, girdle] ; (a, b) = angles de couronne et de pavillon
    // (brillants) ou hauteurs en % (degrés, cabochon).
    let (a0, b0) = match family {
        Family::Brilliant => (p0.crown_angle_deg, p0.pavilion_angle_deg),
        Family::Step => (p0.crown_height_pct, p0.pavilion_depth_pct),
        _ => (p0.crown_height_pct, 0.0),
    };
    let spec_of = |x: &[f64]| {
        let mut s = *base;
        let p = &mut s.proportions;
        match family {
            Family::Brilliant => {
                p.crown_angle_deg = x[3];
                p.pavilion_angle_deg = x[4];
            }
            Family::Step => {
                p.crown_height_pct = x[3];
                p.pavilion_depth_pct = x[4];
            }
            _ => p.crown_height_pct = x[3],
        }
        p.girdle_pct = x[5];
        s
    };
    let sil = |x: &[f64]| -> Option<Vec<[f64; 2]>> {
        let s = spec_of(x);
        s.check().ok()?;
        let h = silhouette(&s, across)?;
        // Centre de la silhouette (milieu de la hauteur totale) placé en (cx, cz).
        let (zlo, zhi) = h
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
        let zm = 0.5 * (zlo + zhi);
        let centred: Vec<[f64; 2]> = h.iter().map(|p| [p[0], p[1] - zm]).collect();
        Some(place(&centred, [x[0], x[1]], x[2]))
    };
    let residuals = |x: &[f64]| -> Option<Vec<f64>> {
        let poly = sil(x)?;
        let mut r: Vec<f64> = points.iter().map(|&q| signed_distance(&poly, q)).collect();
        r.push(PRIOR * (x[5] - p0.girdle_pct));
        r.push(0.002 * (x[3] - a0));
        r.push(0.002 * (x[4] - b0));
        Some(r)
    };
    let start = vec![c0[0], c0[1], 0.0, a0, b0, p0.girdle_pct];
    let (lo, hi) = match family {
        Family::Brilliant => (
            vec![c0[0] - 50.0, c0[1] - 50.0, -0.3, 12.0, 26.0, 0.0],
            vec![c0[0] + 50.0, c0[1] + 50.0, 0.3, 58.0, 59.0, 15.0],
        ),
        Family::Step => (
            vec![c0[0] - 50.0, c0[1] - 50.0, -0.3, 2.5, 11.0, 0.0],
            vec![c0[0] + 50.0, c0[1] + 50.0, 0.3, 39.0, 89.0, 15.0],
        ),
        _ => (
            vec![c0[0] - 50.0, c0[1] - 50.0, -0.3, 6.0, 0.0, 0.0],
            vec![c0[0] + 50.0, c0[1] + 50.0, 0.3, 99.0, 0.0, 15.0],
        ),
    };
    let x = levenberg(start, &lo, &hi, &residuals);
    let s = spec_of(&x);
    let g = s.build().ok()?;
    let poly = sil(&x)?;
    let res: Vec<f64> = points.iter().map(|&q| signed_distance(&poly, q)).collect();
    let max_mm = res.iter().map(|v| v.abs()).fold(0.0, f64::max);
    let mean_mm = res.iter().map(|v| v.abs()).sum::<f64>() / n;
    let brilliant = family == Family::Brilliant;
    Some(ProfileFit {
        crown_angle: brilliant.then_some(x[3]),
        pavilion_angle: brilliant.then_some(x[4]),
        crown_height_pct: (!brilliant).then_some(x[3]),
        pavilion_depth_pct: (family == Family::Step).then_some(x[4]),
        girdle_pct: x[5],
        depth_mm: g.dims.depth_mm,
        crown_height_mm: g.dims.crown_height_mm,
        residuals: res,
        max_mm,
        mean_mm,
        outline: poly,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic noise in [−1, 1].
    fn noise(i: usize) -> f64 {
        let x = ((i as f64 + 1.0) * 12.9898).sin() * 43_758.545_3;
        2.0 * (x - x.floor()) - 1.0
    }

    #[test]
    fn signed_distance_is_negative_inside() {
        let sq = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        assert!((signed_distance(&sq, [0.5, 0.5]) + 0.5).abs() < 1e-12);
        assert!((signed_distance(&sq, [2.0, 0.5]) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn a_noisy_synthetic_oval_is_found_back() {
        let mut truth = GemSpec::new(Cut::Oval, 7.3, Some(5.1));
        truth.shape.shoulders = Some(2.6);
        truth.shape.ends = Some(2.6);
        let poly = place(&outline_polygon(&truth), [12.0, 8.0], 0.35);
        // 10 points répartis sur le tour, bruit de ±0,02 mm le long de la normale.
        let pts: Vec<[f64; 2]> = (0..10)
            .map(|k| {
                let i = k * poly.len() / 10 + 7;
                let p = poly[i % poly.len()];
                let q = [p[0] - 12.0, p[1] - 8.0];
                let l = (q[0] * q[0] + q[1] * q[1]).sqrt();
                let e = 0.02 * noise(k);
                [p[0] + e * q[0] / l, p[1] + e * q[1] / l]
            })
            .collect();
        let fit = fit_outline(&GemSpec::new(Cut::Oval, 7.0, Some(5.0)), &pts).expect("fit");
        assert!((fit.length - 7.3).abs() < 0.05, "L {}", fit.length);
        assert!((fit.width - 5.1).abs() < 0.05, "W {}", fit.width);
        assert!(
            (fit.shoulders.expect("p") - 2.6).abs() < 0.25,
            "{:?}",
            fit.shoulders
        );
        let a = fit.angle_deg.rem_euclid(180.0);
        assert!((a - 0.35f64.to_degrees()).abs() < 1.5, "angle {a}");
        assert!((fit.centre[0] - 12.0).abs() < 0.05 && (fit.centre[1] - 8.0).abs() < 0.05);
        assert!(fit.max_mm < 0.04, "{}", fit.max_mm);
    }

    #[test]
    fn a_pear_is_found_back_whichever_way_it_points() {
        let truth = GemSpec::new(Cut::Pear, 8.0, Some(5.0));
        let poly = place(&outline_polygon(&truth), [-3.0, 2.0], 2.8);
        let pts: Vec<[f64; 2]> = (0..12)
            .map(|k| poly[(k * poly.len() / 12 + 3) % poly.len()])
            .collect();
        let fit = fit_outline(&GemSpec::new(Cut::Pear, 7.0, Some(4.5)), &pts).expect("fit");
        assert!((fit.length - 8.0).abs() < 0.08, "{}", fit.length);
        assert!((fit.width - 5.0).abs() < 0.08, "{}", fit.width);
        assert!(fit.max_mm < 0.03, "{}", fit.max_mm);
    }

    #[test]
    fn a_profile_gives_back_the_angles() {
        let mut truth = GemSpec::new(Cut::Oval, 7.0, Some(5.0));
        truth.proportions.pavilion_angle_deg = 46.0;
        truth.proportions.crown_angle_deg = 30.0;
        let sil = silhouette(&truth, false).expect("sil");
        let pts: Vec<[f64; 2]> = (0..12)
            .map(|k| {
                let p = sil[(k * sil.len() / 12) % sil.len()];
                [p[0] + 4.0, p[1] + 1.0]
            })
            .collect();
        let fit = fit_profile(&GemSpec::new(Cut::Oval, 7.0, Some(5.0)), &pts, false).expect("fit");
        assert!(
            (fit.pavilion_angle.expect("p") - 46.0).abs() < 1.0,
            "{fit:?}"
        );
        assert!((fit.crown_angle.expect("c") - 30.0).abs() < 2.0, "{fit:?}");
        assert!(fit.max_mm < 0.05, "{}", fit.max_mm);
    }
}
