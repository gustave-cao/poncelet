//! Thread relief grooves (thread undercuts) and the largest clearance of the 3D
//! printing profile.
//!
//! Conception (français) : lot K2 du doc 19 (ADR-0027). Une **gorge de dégagement**
//! est une vraie gorge de révolution, de la forme des gorges DIN 76-1 / ISO 4755 :
//! côté filet, un flanc à 30° de l'axe (le filet y vient mourir) ; puis un fond
//! cylindrique au diamètre de gorge `dg` (sous le diamètre intérieur d'un filetage
//! mâle, au-dessus du diamètre extérieur d'un taraudage) ; côté épaulement, un raccord
//! de rayon `r` puis une paroi radiale. Gorge mâle : en bout de filet, vers
//! l'épaulement (au pied d'une tige) ; gorge femelle : au fond du taraudage (trou
//! borgne). La largeur `largeur` est la largeur totale de la gorge le long de l'axe
//! (`g2` de la norme) ; le fond plus le raccord valent alors à peu près `g1`.
//!
//! Valeurs par pas : table ci-dessous, **recopiée de mémoire de la forme « normale »
//! (A pour le mâle, C pour la femelle) de la DIN 76-1, non relue contre la norme**
//! (comme `hole_std.rs`) ; pas hors table : interpolation linéaire entre les deux pas
//! voisins (proportionnelle au-delà de 4 mm). Chaque valeur se remplace par une saisie
//! libre (`relief_width`, `relief_diameter`, `relief_radius`).
//!
//! Jeu d'impression : décaler les flancs du jeu `c` abaisse la crête de la vis et
//! relève celle de l'écrou de `c / sin β` (au rayon) ; au-delà de
//! [`max_print_clearance`], il ne resterait plus de filet (ou la gorge de l'outil serait
//! plus large que le pas) : refus codé `thread.clearance_too_large`.

use super::ThreadSpec;
use gustave_math::Point2;

/// One row of the relief groove table: pitch and, for the external groove (form A)
/// and the internal one (form C), the diameter offset, the widths `g1` (minimum) and
/// `g2` (total), and the fillet radius (mm).
#[derive(Debug, Clone, Copy, PartialEq)]
struct ReliefRow {
    pitch: f64,
    /// External: `d − dg`.
    ext_offset: f64,
    ext_g1: f64,
    ext_g2: f64,
    ext_r: f64,
    /// Internal: `dg − d`.
    int_offset: f64,
    int_g1: f64,
    int_g2: f64,
    int_r: f64,
}

const fn row(p: f64, e: [f64; 4], i: [f64; 4]) -> ReliefRow {
    ReliefRow {
        pitch: p,
        ext_offset: e[0],
        ext_g1: e[1],
        ext_g2: e[2],
        ext_r: e[3],
        int_offset: i[0],
        int_g1: i[1],
        int_g2: i[2],
        int_r: i[3],
    }
}

/// Relief grooves by pitch (DIN 76-1, normal forms A and C; not checked against the
/// standard, see the module documentation).
const TABLE: &[ReliefRow] = &[
    row(0.2, [0.3, 0.45, 0.7, 0.1], [0.1, 0.8, 1.1, 0.1]),
    row(0.25, [0.4, 0.55, 0.9, 0.12], [0.1, 1.0, 1.4, 0.12]),
    row(0.3, [0.5, 0.6, 1.05, 0.16], [0.1, 1.2, 1.6, 0.15]),
    row(0.35, [0.6, 0.7, 1.2, 0.16], [0.1, 1.4, 1.9, 0.18]),
    row(0.4, [0.7, 0.8, 1.4, 0.2], [0.1, 1.6, 2.2, 0.2]),
    row(0.45, [0.7, 1.0, 1.6, 0.2], [0.1, 1.8, 2.4, 0.22]),
    row(0.5, [0.8, 1.1, 1.75, 0.2], [0.2, 2.0, 2.7, 0.2]),
    row(0.6, [1.0, 1.2, 2.1, 0.4], [0.2, 2.4, 3.3, 0.3]),
    row(0.7, [1.1, 1.5, 2.45, 0.4], [0.2, 2.8, 3.8, 0.4]),
    row(0.75, [1.2, 1.6, 2.6, 0.4], [0.2, 3.0, 4.0, 0.4]),
    row(0.8, [1.3, 1.7, 2.8, 0.4], [0.2, 3.2, 4.2, 0.4]),
    row(1.0, [1.6, 2.1, 3.5, 0.6], [0.2, 4.0, 5.2, 0.5]),
    row(1.25, [2.0, 2.7, 4.4, 0.6], [0.3, 5.0, 6.7, 0.6]),
    row(1.5, [2.3, 3.2, 5.2, 0.8], [0.3, 6.0, 7.8, 0.8]),
    row(1.75, [2.6, 3.9, 6.1, 1.0], [0.3, 7.0, 9.1, 0.9]),
    row(2.0, [3.0, 4.5, 7.0, 1.0], [0.3, 8.0, 10.3, 1.0]),
    row(2.5, [3.6, 5.6, 8.7, 1.2], [0.3, 10.0, 13.0, 1.2]),
    row(3.0, [4.4, 6.7, 10.5, 1.6], [0.3, 12.0, 15.2, 1.5]),
    row(3.5, [5.0, 7.7, 12.0, 1.6], [0.3, 14.0, 17.7, 1.8]),
    row(4.0, [5.7, 9.0, 14.0, 2.0], [0.3, 16.0, 20.0, 2.0]),
];

/// Angle of the thread-side flank of a relief groove with the axis (degrees).
pub const RELIEF_FLANK_DEG: f64 = 30.0;

/// Row of the table for a pitch: the exact row, else interpolated between its
/// neighbours (proportional below the first and beyond the last row).
fn row_for(pitch: f64) -> ReliefRow {
    let first = TABLE[0];
    let last = TABLE[TABLE.len() - 1];
    let scale = |r: ReliefRow, k: f64| ReliefRow {
        pitch,
        ext_offset: r.ext_offset * k,
        ext_g1: r.ext_g1 * k,
        ext_g2: r.ext_g2 * k,
        ext_r: r.ext_r * k,
        int_offset: r.int_offset,
        int_g1: r.int_g1 * k,
        int_g2: r.int_g2 * k,
        int_r: r.int_r * k,
    };
    if pitch <= first.pitch {
        return scale(first, pitch / first.pitch);
    }
    if pitch >= last.pitch {
        return scale(last, pitch / last.pitch);
    }
    for w in TABLE.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (pitch - a.pitch).abs() < 1e-9 {
            return a;
        }
        if pitch > a.pitch && pitch < b.pitch {
            let k = (pitch - a.pitch) / (b.pitch - a.pitch);
            let l = |x: f64, y: f64| x + (y - x) * k;
            return ReliefRow {
                pitch,
                ext_offset: l(a.ext_offset, b.ext_offset),
                ext_g1: l(a.ext_g1, b.ext_g1),
                ext_g2: l(a.ext_g2, b.ext_g2),
                ext_r: l(a.ext_r, b.ext_r),
                int_offset: l(a.int_offset, b.int_offset),
                int_g1: l(a.int_g1, b.int_g1),
                int_g2: l(a.int_g2, b.int_g2),
                int_r: l(a.int_r, b.int_r),
            };
        }
    }
    last
}

/// `true` when the pitch is a row of the table (no interpolation).
pub fn is_table_pitch(pitch: f64) -> bool {
    TABLE.iter().any(|r| (r.pitch - pitch).abs() < 1e-9)
}

/// Dimensions of a relief groove (mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReliefDims {
    /// Total width along the axis (`g2`).
    pub width: f64,
    /// Groove diameter `dg`.
    pub diameter: f64,
    /// Fillet radius on the shoulder side.
    pub radius: f64,
}

/// Standard relief groove of a parallel thread (DIN 76-1 shapes, table above): below
/// the minor diameter of an external thread, above the major diameter of an internal
/// one.
pub fn standard_relief(spec: &ThreadSpec, internal: bool) -> ReliefDims {
    let p = spec.pitch_mm;
    let r = row_for(p);
    let round = |v: f64| super::family::round_to(v, 3);
    if internal {
        let dg = (spec.major_mm + r.int_offset).max(spec.major_mm + 0.05 * p);
        ReliefDims {
            width: round(r.int_g2),
            diameter: round(dg),
            radius: round(r.int_r),
        }
    } else {
        let dg = (spec.major_mm - r.ext_offset).min(spec.minor_diameter_mm() - 0.1 * p);
        ReliefDims {
            width: round(r.ext_g2),
            diameter: round(dg),
            radius: round(r.ext_r),
        }
    }
}

/// Why a relief groove cannot be cut (code `thread.relief_invalid`, param `issue`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ReliefIssue {
    /// The groove diameter is not below the face (external) or above it (internal).
    Diameter {
        /// The face diameter at the groove (mm).
        face_mm: f64,
    },
    /// The groove is narrower than its flank and fillet: the smallest width (mm).
    TooNarrow {
        /// Smallest width (mm).
        min_mm: f64,
    },
}

/// Half section `(r, t)` of the volume a relief groove removes, `t` along the thread
/// from its start, the groove from `t_start` (thread side) over `dims.width`; `face_r`
/// is the face radius there, `margin` how far the section leaves the matter. With
/// `open_end` (nothing beyond the groove: free end of the face) the groove runs out of
/// the face instead of ending with its fillet and wall. The fillet is a polyline at the
/// chord tolerance `chord`.
pub fn relief_section(
    face_r: f64,
    internal: bool,
    t_start: f64,
    dims: &ReliefDims,
    margin: f64,
    open_end: bool,
    chord: f64,
) -> Result<Vec<Point2>, ReliefIssue> {
    let rg = 0.5 * dims.diameter;
    let depth = if internal { rg - face_r } else { face_r - rg };
    if depth <= 1e-6 || rg <= 1e-6 {
        return Err(ReliefIssue::Diameter {
            face_mm: 2.0 * face_r,
        });
    }
    let tan = RELIEF_FLANK_DEG.to_radians().tan();
    let a = depth / tan;
    let rr = dims.radius.clamp(0.0, depth);
    let t_end = t_start + dims.width;
    let fillet = if open_end { 0.0 } else { rr };
    if t_end - fillet < t_start + a - 1e-9 {
        return Err(ReliefIssue::TooNarrow {
            min_mm: super::family::round_to(a + fillet, 3),
        });
    }
    // Côté hors matière : au-dessus de la face (mâle), vers l'axe (femelle).
    let out = if internal {
        (face_r - margin).max(0.5 * face_r)
    } else {
        face_r + margin
    };
    let m_ax = (out - face_r).abs() / tan;
    let mut sec = vec![
        Point2::new(out, t_start - m_ax),
        Point2::new(rg, t_start + a),
    ];
    if open_end {
        sec.push(Point2::new(rg, t_end + margin));
        sec.push(Point2::new(out, t_end + margin));
        return Ok(sec);
    }
    if rr > 1e-6 {
        // Raccord : quart de cercle du fond à la paroi radiale.
        let sign = if internal { -1.0 } else { 1.0 };
        let c = (rg + sign * rr, t_end - rr);
        let step = 2.0 * (1.0 - (chord / rr).min(1.0)).acos();
        let n = if step > 1e-9 {
            ((std::f64::consts::FRAC_PI_2 / step).ceil() as usize).clamp(2, 32)
        } else {
            2
        };
        for k in 0..=n {
            let th = std::f64::consts::FRAC_PI_2 * (k as f64) / (n as f64);
            // De (rg, t_end − rr) à (rg ± rr, t_end).
            sec.push(Point2::new(c.0 - sign * rr * th.cos(), c.1 + rr * th.sin()));
        }
    } else {
        sec.push(Point2::new(rg, t_end));
    }
    sec.push(Point2::new(out, t_end));
    // Points confondus (fond de longueur nulle : flanc et raccord jointifs) retirés.
    let mut clean: Vec<Point2> = Vec::with_capacity(sec.len());
    for q in sec {
        if clean
            .last()
            .is_none_or(|l: &Point2| (l.x - q.x).abs() + (l.y - q.y).abs() > 1e-9)
        {
            clean.push(q);
        }
    }
    Ok(clean)
}

/// Axial length of the thread-side flank of a relief groove of diameter `dg` on a face
/// of radius `face_r` (mm).
pub fn relief_flank_length(face_r: f64, dg: f64) -> f64 {
    (face_r - 0.5 * dg).abs() / RELIEF_FLANK_DEG.to_radians().tan()
}

/// Largest radial clearance of the 3D printing profile for a parallel thread (mm,
/// rounded down to 0.01 mm): the flanks moved by `c` lower the screw crest (and raise
/// the nut crest) by `c / sin β`; at least a tenth of the thread height (and 0.05 × the
/// pitch) stays engaged on each part.
pub fn max_print_clearance(spec: &ThreadSpec) -> f64 {
    let beta = (0.5 * spec.angle_deg()).to_radians();
    let p = spec.pitch_mm;
    // Sommet arrondi (Whitworth, BSP) : la face reste au-dessus de l'arrondi de sommet
    // de l'écrou (`crest_clearance`, hors part de la corde), en plus du relèvement.
    let form = spec.family.form();
    let rounded = if form == super::Form::Whitworth55 {
        form.round_radius(p) * (1.0 - beta.sin()) + 0.02 * p
    } else {
        0.0
    };
    let h1 = 0.5 * spec.major_to_minor() - rounded;
    let keep = (0.1 * h1).max(0.05 * p);
    // Largeur de l'outil : le plat de fond du creux mâle (P/8 au profil ISO) élargi de
    // c / cos β reste plus étroit que le pas.
    let by_height = (h1 - keep).max(0.0) * beta.sin();
    let by_width = (0.485 * p - 0.125 * p).max(0.0) * beta.cos();
    (by_height.min(by_width) * 100.0 + 1e-9).floor() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::threads::{Family, lookup};

    #[test]
    fn table_rows_and_interpolation() {
        let m6 = lookup(Family::MetricCoarse, "M6", None, None)
            .expect("M6")
            .clone();
        let e = standard_relief(&m6, false);
        assert_eq!(e.width, 3.5);
        assert_eq!(e.diameter, 4.4);
        assert_eq!(e.radius, 0.6);
        let i = standard_relief(&m6, true);
        assert_eq!(i.width, 5.2);
        assert_eq!(i.diameter, 6.2);
        // 20 filets au pouce (1,27 mm) : entre 1,25 et 1,5.
        let r = row_for(1.27);
        assert!(r.ext_g2 > 4.4 && r.ext_g2 < 5.2, "{r:?}");
        assert!(is_table_pitch(1.75) && !is_table_pitch(1.27));
    }

    #[test]
    fn the_section_is_a_simple_polygon_with_its_flank_at_thirty_degrees() {
        let d = ReliefDims {
            width: 3.5,
            diameter: 4.4,
            radius: 0.6,
        };
        let s = relief_section(3.0, false, 10.0, &d, 0.15, false, 0.01).expect("section");
        // Flanc : de (3, 10) à (2,2, 10 + 0,8 / tan 30°).
        let a = 0.8 / 30f64.to_radians().tan();
        assert!((s[1].x - 2.2).abs() < 1e-12 && (s[1].y - (10.0 + a)).abs() < 1e-12);
        let last = s[s.len() - 1];
        assert!((last.y - 13.5).abs() < 1e-12 && last.x > 3.0);
        let narrow = ReliefDims { width: 1.0, ..d };
        assert!(matches!(
            relief_section(3.0, false, 10.0, &narrow, 0.15, false, 0.01),
            Err(ReliefIssue::TooNarrow { .. })
        ));
    }

    #[test]
    fn largest_print_clearance_by_size() {
        let c = |s: &str| {
            max_print_clearance(lookup(Family::MetricCoarse, s, None, None).expect("row"))
        };
        assert_eq!(c("M3"), 0.12);
        assert_eq!(c("M6"), 0.24);
        assert_eq!(c("M10"), 0.36);
        assert_eq!(c("M20"), 0.6);
    }
}
