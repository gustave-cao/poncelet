//! Rows of stones (doc 23, A-08 and A-16): stones around a ring (eternity band, half
//! eternity), along a line (rail, line of bead-set stones), in a grid (simple pavé) or
//! around a centre stone (halo).
//!
//! Conception (français) : ce module ne calcule que la **disposition** (combien de
//! pierres, où, à quel écart) ; l'opération `design.gem.row` crée ensuite une pierre
//! `design.gem` et un serti `design.setting` par place, en une seule étape d'annulation.
//! Les règles (PROVENANCE.md, « Rangs de pierres ») :
//! - l'écart se mesure entre les **rondistes** de deux pierres voisines, au bas du
//!   rondiste (là où les pierres d'une alliance se rapprochent le plus) ; 0,15 mm au
//!   moins, 0,2 mm par défaut (entraxe = diamètre + 0,1 à 0,3 mm) ;
//! - autour d'un anneau, le nombre de pierres est le tour au niveau des pierres divisé
//!   par le pas (diamètre + écart), arrondi par défaut ; les pierres d'une alliance
//!   complète sont réparties à pas égal, l'écart réel est donc un peu plus grand ;
//! - un pavé simple en quinconce pose les rangs à `pas × √3 / 2` (rangs serrés des
//!   pierres rondes) ;
//! - un halo pose ses pierres sur le contour de la pierre centrale décalé de l'écart et
//!   du rayon d'une pierre du halo, à pas égal le long de ce contour.

use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

/// Smallest gap between the girdles of two neighbouring stones (mm).
pub const GAP_MIN: f64 = 0.15;
/// Default gap (mm): centre spacing = diameter + 0.1 to 0.3 mm.
pub const GAP_DEFAULT: f64 = 0.2;
/// Most stones in one row.
pub const MAX_STONES: usize = 200;

/// Place of one stone of a row.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Place {
    /// Position in the plane (mm).
    pub x: f64,
    /// See `x`.
    pub y: f64,
    /// Rotation of the stone about its axis (degrees).
    pub angle_deg: f64,
    /// Rotation about the ring axis (degrees; 0 off a ring).
    pub orbit_deg: f64,
}

/// Half extent of a girdle outline along the plan direction `angle` (radians).
pub fn half_extent(outline: &[[f64; 2]], angle: f64) -> f64 {
    let (c, s) = (angle.cos(), angle.sin());
    outline
        .iter()
        .map(|p| (p[0] * c + p[1] * s).abs())
        .fold(0.0, f64::max)
}

/// Angle between two neighbouring stones of a ring (radians) for a gap `gap` between
/// their girdles: `half` is the half extent of the stone along the band, `r_bottom`
/// the distance from the ring axis to the bottom of the girdle (mm).
pub fn ring_pitch(half: f64, r_bottom: f64, gap: f64) -> f64 {
    let rho = half.hypot(r_bottom);
    let alpha = half.atan2(r_bottom);
    2.0 * (alpha + (gap / (2.0 * rho)).min(1.0).asin())
}

/// Gap between the girdles of two stones of a ring `pitch` radians apart.
pub fn ring_gap(half: f64, r_bottom: f64, pitch: f64) -> f64 {
    let rho = half.hypot(r_bottom);
    let alpha = half.atan2(r_bottom);
    2.0 * rho * (pitch / 2.0 - alpha).sin()
}

/// A row that cannot be laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutError {
    /// Parameter at fault.
    pub key: &'static str,
    /// Explanation (English).
    pub message: String,
}

fn err(key: &'static str, message: impl Into<String>) -> LayoutError {
    LayoutError {
        key,
        message: message.into(),
    }
}

/// Layout of a row: its places, the centre spacing and the real gap.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// Places of the stones.
    pub places: Vec<Place>,
    /// Centre spacing (mm, at the girdle).
    pub pitch_mm: f64,
    /// Real gap between girdles (mm).
    pub gap_mm: f64,
    /// Length of the line the stones are on (mm): circumference at the girdle bottom
    /// for a ring, perimeter for a halo, length for a line.
    pub length_mm: f64,
}

/// Stones around a ring: `arc` (degrees, 360 for a full eternity) centred on the top,
/// `count` (default: as many as fit), stone `half` extent along the band and distance
/// `r_bottom` from the axis to the bottom of its girdle; `angle` rotates each stone.
pub fn around_ring(
    half: f64,
    r_bottom: f64,
    gap: f64,
    arc_deg: f64,
    count: Option<usize>,
    angle_deg: f64,
) -> Result<Layout, LayoutError> {
    check_gap(gap)?;
    if !(arc_deg.is_finite() && arc_deg > 0.0 && arc_deg <= 360.0) {
        return Err(err("arc", "`arc` must be between 0 and 360 degrees"));
    }
    if !(r_bottom > half && half > 0.0) {
        return Err(err(
            "ring",
            "the stones are too big for this ring (their girdle reaches the axis)",
        ));
    }
    let min_pitch = ring_pitch(half, r_bottom, gap);
    let full = arc_deg > 359.999;
    let arc = arc_deg.to_radians();
    let n = match count {
        Some(n) => n,
        None if full => (TAU / min_pitch + 1e-9).floor() as usize,
        None => (arc / min_pitch + 1e-9).floor() as usize + 1,
    };
    check_count(n)?;
    let pitch = if full {
        TAU / n as f64
    } else if let (Some(_), true) = (count, n > 1) {
        // Nombre donné sur un arc : l'écart demandé, les pierres centrées sur le dessus.
        min_pitch
    } else {
        min_pitch
    };
    if pitch < ring_pitch(half, r_bottom, GAP_MIN) - 1e-9 {
        return Err(err(
            "count",
            format!(
                "{n} stones do not fit around the ring: at most {} with a gap of {GAP_MIN} mm",
                (TAU / ring_pitch(half, r_bottom, GAP_MIN)).floor()
            ),
        ));
    }
    if !full && pitch * (n as f64 - 1.0) > arc + 1e-9 {
        return Err(err(
            "count",
            format!(
                "{n} stones need {:.0}° of the ring, more than the arc of {arc_deg:.0}°",
                (pitch * (n as f64 - 1.0)).to_degrees()
            ),
        ));
    }
    let places = (0..n)
        .map(|k| {
            let t = if full {
                pitch * k as f64
            } else {
                pitch * (k as f64 - (n as f64 - 1.0) / 2.0)
            };
            Place {
                x: 0.0,
                y: 0.0,
                angle_deg,
                orbit_deg: t.to_degrees(),
            }
        })
        .collect();
    Ok(Layout {
        places,
        pitch_mm: 2.0 * half.hypot(r_bottom) * (pitch / 2.0).sin(),
        gap_mm: ring_gap(half, r_bottom, pitch),
        length_mm: TAU * r_bottom,
    })
}

fn check_gap(gap: f64) -> Result<(), LayoutError> {
    if !(gap.is_finite() && (GAP_MIN - 1e-9..=5.0).contains(&gap)) {
        return Err(err(
            "gap",
            format!("the gap between stones must be at least {GAP_MIN} mm (and at most 5 mm)"),
        ));
    }
    Ok(())
}

fn check_count(n: usize) -> Result<(), LayoutError> {
    if n == 0 {
        return Err(err("count", "no stone fits"));
    }
    if n > MAX_STONES {
        return Err(err(
            "count",
            format!("at most {MAX_STONES} stones in one row (got {n})"),
        ));
    }
    Ok(())
}

/// Stones in a line from (`x`, `y`) along `direction` (degrees), or a grid of `rows`
/// lines (`stagger`: odd lines shifted by half a pitch, closer lines). `half` and
/// `half_across` are the half extents of the stone along and across the line.
#[allow(clippy::too_many_arguments)]
pub fn line(
    half: f64,
    half_across: f64,
    gap: f64,
    origin: [f64; 2],
    direction_deg: f64,
    count: usize,
    rows: usize,
    stagger: bool,
) -> Result<Layout, LayoutError> {
    check_gap(gap)?;
    check_count(count)?;
    if rows == 0 {
        return Err(err("rows", "at least one row"));
    }
    check_count(count * rows)?;
    let pitch = 2.0 * half + gap;
    let across = 2.0 * half_across + gap;
    // Quinconce : les rangs se rapprochent tant que deux pierres de rangs voisins
    // gardent l'écart (rangs serrés des pierres rondes : pas × √3 / 2).
    let row_step = if stagger && rows > 1 && (half - half_across).abs() < 1e-3 * half {
        (pitch * pitch - (pitch / 2.0).powi(2)).sqrt()
    } else {
        across
    };
    let a = direction_deg.to_radians();
    let (u, v) = ([a.cos(), a.sin()], [-a.sin(), a.cos()]);
    let mut places = Vec::with_capacity(count * rows);
    for r in 0..rows {
        let shift = if stagger && r % 2 == 1 {
            pitch / 2.0
        } else {
            0.0
        };
        let off = row_step * (r as f64 - (rows as f64 - 1.0) / 2.0);
        for k in 0..count {
            let t = pitch * k as f64 + shift;
            places.push(Place {
                x: origin[0] + u[0] * t + v[0] * off,
                y: origin[1] + u[1] * t + v[1] * off,
                angle_deg: direction_deg,
                orbit_deg: 0.0,
            });
        }
    }
    Ok(Layout {
        places,
        pitch_mm: pitch,
        gap_mm: gap,
        length_mm: pitch * (count as f64 - 1.0) + 2.0 * half,
    })
}

/// Outline offset outwards by `d` (convex outline, counter-clockwise): each vertex
/// moved along its bisector.
fn grown(outline: &[[f64; 2]], d: f64) -> Vec<[f64; 2]> {
    let n = outline.len();
    (0..n)
        .map(|i| {
            let p = outline[i];
            let a = outline[(i + n - 1) % n];
            let b = outline[(i + 1) % n];
            let e1 = norm([p[0] - a[0], p[1] - a[1]]);
            let e2 = norm([b[0] - p[0], b[1] - p[1]]);
            let n1 = [e1[1], -e1[0]];
            let n2 = [e2[1], -e2[0]];
            let m = norm([n1[0] + n2[0], n1[1] + n2[1]]);
            let cos = (m[0] * n1[0] + m[1] * n1[1]).max(0.3);
            [p[0] + m[0] * d / cos, p[1] + m[1] * d / cos]
        })
        .collect()
}

fn norm(v: [f64; 2]) -> [f64; 2] {
    let l = v[0].hypot(v[1]).max(1e-12);
    [v[0] / l, v[1] / l]
}

/// Stones around a centre stone (halo): its girdle `outline` (convex, in its frame),
/// halo stones of radius `r` at `gap` from the centre girdle and from each other.
pub fn halo(
    outline: &[[f64; 2]],
    r: f64,
    gap: f64,
    count: Option<usize>,
) -> Result<Layout, LayoutError> {
    check_gap(gap)?;
    if outline.len() < 3 || r <= 0.0 {
        return Err(err("around", "the centre stone has no outline"));
    }
    let path = grown(outline, gap + r);
    let n = path.len();
    let seg: Vec<f64> = (0..n)
        .map(|i| {
            let (p, q) = (path[i], path[(i + 1) % n]);
            (q[0] - p[0]).hypot(q[1] - p[1])
        })
        .collect();
    let perimeter: f64 = seg.iter().sum();
    let pitch_min = 2.0 * r + gap;
    let fit = (perimeter / pitch_min + 1e-9).floor() as usize;
    let k = count.unwrap_or(fit);
    check_count(k)?;
    if k > fit {
        return Err(err(
            "count",
            format!("at most {fit} stones fit around the centre stone with this gap"),
        ));
    }
    let step = perimeter / k as f64;
    let mut places = Vec::with_capacity(k);
    for j in 0..k {
        let mut t = step * j as f64;
        let mut i = 0;
        while i + 1 < n && t > seg[i] {
            t -= seg[i];
            i += 1;
        }
        let (p, q) = (path[i], path[(i + 1) % n]);
        let f = if seg[i] > 1e-12 { t / seg[i] } else { 0.0 };
        let x = p[0] + (q[0] - p[0]) * f;
        let y = p[1] + (q[1] - p[1]) * f;
        places.push(Place {
            x,
            y,
            angle_deg: y.atan2(x).to_degrees(),
            orbit_deg: 0.0,
        });
    }
    // L'écart réel entre deux pierres du halo : la corde entre deux places voisines
    // (plus courte que le chemin dans les coins).
    let chord = (0..k)
        .map(|j| {
            let (a, b) = (places[j], places[(j + 1) % k]);
            (b.x - a.x).hypot(b.y - a.y)
        })
        .fold(f64::INFINITY, f64::min);
    Ok(Layout {
        places,
        pitch_mm: step,
        gap_mm: if k > 1 { chord - 2.0 * r } else { gap },
        length_mm: perimeter,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_eternity_band_counts_its_stones_from_the_circumference() {
        // US 7 (17,3 mm), anneau de 2 mm, pierres de 2,4 mm : rondiste vers 9,7 mm de
        // l'axe ; nombre = tour ÷ (diamètre + écart), environ 23.
        let l = around_ring(1.2, 9.7, 0.2, 360.0, None, 0.0).expect("layout");
        let n = l.places.len();
        let approx = (TAU * 9.7 / 2.6).floor() as usize;
        assert!(n.abs_diff(approx) <= 1, "{n} vs {approx}");
        assert!(l.gap_mm >= 0.2 - 1e-9, "{}", l.gap_mm);
        // Trop de pierres : refusé.
        assert!(around_ring(1.2, 9.7, 0.2, 360.0, Some(n + 3), 0.0).is_err());
        // Demi-alliance : centrée sur le dessus.
        let h = around_ring(1.2, 9.7, 0.2, 180.0, None, 0.0).expect("half");
        let first = h.places[0].orbit_deg;
        let last = h.places[h.places.len() - 1].orbit_deg;
        assert!((first + last).abs() < 1e-9 && last <= 90.0 + 1e-9);
        assert!((ring_gap(1.2, 9.7, ring_pitch(1.2, 9.7, 0.2)) - 0.2).abs() < 1e-9);
        assert!(around_ring(1.2, 9.7, 0.1, 360.0, None, 0.0).is_err());
    }

    #[test]
    fn lines_and_grids_keep_the_gap() {
        let l = line(1.0, 1.0, 0.2, [0.0, 0.0], 0.0, 5, 1, false).expect("line");
        assert_eq!(l.places.len(), 5);
        assert!((l.places[1].x - 2.2).abs() < 1e-9);
        let g = line(1.0, 1.0, 0.2, [0.0, 0.0], 0.0, 4, 3, true).expect("grid");
        assert_eq!(g.places.len(), 12);
        let mut closest = f64::INFINITY;
        for (i, a) in g.places.iter().enumerate() {
            for b in &g.places[i + 1..] {
                closest = closest.min((a.x - b.x).hypot(a.y - b.y));
            }
        }
        assert!(closest >= 2.2 - 1e-6, "{closest}");
        // Quinconce : rangs plus serrés que sans décalage.
        let row = (g.places[4].y - g.places[0].y).abs();
        assert!(row < 2.2 && row > 1.8, "{row}");
    }

    #[test]
    fn a_halo_goes_round_the_centre_stone() {
        let outline: Vec<[f64; 2]> = (0..64)
            .map(|k| {
                let a = TAU * k as f64 / 64.0;
                [3.25 * a.cos(), 3.25 * a.sin()]
            })
            .collect();
        let h = halo(&outline, 0.6, 0.2, None).expect("halo");
        // Tour à 3,25 + 0,2 + 0,6 = 4,05 mm : 2π × 4,05 / 1,4 ≈ 18 pierres.
        assert!((17..=19).contains(&h.places.len()), "{}", h.places.len());
        assert!(h.gap_mm >= 0.15, "{}", h.gap_mm);
        for p in &h.places {
            let d = p.x.hypot(p.y);
            assert!((d - 4.05).abs() < 0.05, "{d}");
        }
    }
}
