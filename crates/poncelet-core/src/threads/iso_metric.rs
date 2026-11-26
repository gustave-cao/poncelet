//! ISO general-purpose metric threads: ISO 261 / ISO 262 sizes, ISO 68-1 basic profile,
//! ISO 965-1 tolerance classes 6H / 6g.
//!
//! Conception (français) : seules sont saisies les paires (diamètre, pas) et les
//! **cellules** de tolérance d'ISO 965-1 (écart fondamental `es` de la position g,
//! tolérances `Td`, `TD1` par pas ; `Td2`, `TD2` par pas et gamme de diamètres) :
//! ces cellules suivent un arrondi de série R40 qu'aucune formule ne reproduit au
//! micromètre, elles sont donc tabulées (µm) et recoupées entre sources. Les diamètres
//! sur flancs et intérieurs de base viennent du profil ([`Form::Iso60`]) et les limites
//! se calculent : `d max = d + es`, `d2 max = d2 + es`, `D1 min = D1`, etc. Les
//! tailles M1 à M1.4 n'ont pas de classe 6H/6g dans ISO 965 (5H/6h) : données de base
//! seulement.
//!
//! Avant-trou (pratique, non normalisé) : `d − P` (règle ISO 2306, ≈ 77 % de filet),
//! sauf M8 (6,8) et M12 (10,2), valeurs usuelles des tables d'atelier.

use super::family::{Family, Form, Status, TableInfo, round_to};
use super::{Limits, Range, ThreadSpec};

/// Metadata of the ISO metric tables.
///
/// Revision 2 (2026-11-26): sample rows reviewed by a human.
/// Revision 3 (2026-11-26): every row reviewed by a human.
pub const TABLE: TableInfo = TableInfo {
    revision: 3,
    status: Status::Reviewed,
    ai_assisted: true,
    sources: &[
        "wiki-iso",
        "feu-965",
        "ee-metric",
        "ames-metric",
        "etb-metric",
        "gn",
    ],
};

/// Coarse series: (d, P). ISO 261 first to third choice, M1–M64.
const COARSE: &[(f64, f64)] = &[
    (1.0, 0.25),
    (1.2, 0.25),
    (1.4, 0.3),
    (1.6, 0.35),
    (1.8, 0.35),
    (2.0, 0.4),
    (2.5, 0.45),
    (3.0, 0.5),
    (3.5, 0.6),
    (4.0, 0.7),
    (5.0, 0.8),
    (6.0, 1.0),
    (7.0, 1.0),
    (8.0, 1.25),
    (10.0, 1.5),
    (12.0, 1.75),
    (14.0, 2.0),
    (16.0, 2.0),
    (18.0, 2.5),
    (20.0, 2.5),
    (22.0, 2.5),
    (24.0, 3.0),
    (27.0, 3.0),
    (30.0, 3.5),
    (33.0, 3.5),
    (36.0, 4.0),
    (39.0, 4.0),
    (42.0, 4.5),
    (45.0, 4.5),
    (48.0, 5.0),
    (52.0, 5.0),
    (56.0, 5.5),
    (60.0, 5.5),
    (64.0, 6.0),
];

/// Fine series covered with 6H / 6g limits: (d, P).
const FINE: &[(f64, f64)] = &[
    (4.0, 0.5),
    (5.0, 0.5),
    (6.0, 0.75),
    (7.0, 0.75),
    (8.0, 0.75),
    (8.0, 1.0),
    (10.0, 0.75),
    (10.0, 1.0),
    (10.0, 1.25),
    (12.0, 1.0),
    (12.0, 1.25),
    (12.0, 1.5),
    (14.0, 1.5),
    (16.0, 1.5),
    (18.0, 1.5),
    (18.0, 2.0),
    (20.0, 1.5),
    (20.0, 2.0),
    (22.0, 1.5),
    (22.0, 2.0),
    (24.0, 2.0),
    (27.0, 2.0),
    (30.0, 2.0),
    (33.0, 2.0),
    (36.0, 3.0),
    (39.0, 3.0),
    (42.0, 3.0),
    (45.0, 3.0),
    (48.0, 3.0),
    (52.0, 4.0),
    (56.0, 4.0),
    (60.0, 4.0),
    (64.0, 4.0),
];

/// Small fine pitches (basic data only, no 6H / 6g cell cross-checked).
const FINE_BASIC: &[(f64, f64)] = &[
    (1.0, 0.2),
    (1.2, 0.2),
    (1.4, 0.2),
    (1.6, 0.2),
    (1.8, 0.2),
    (2.0, 0.25),
    (2.5, 0.35),
    (3.0, 0.35),
    (3.5, 0.35),
];

/// ISO 965-1 cells depending on the pitch only (µm): (P, es of g, Td(6), TD1(6),
/// sources).
const PITCH_CELLS: &[(f64, i32, u32, u32, &[&str])] = &[
    (0.35, -19, 85, 100, &["feu-965", "ee-metric", "ames-metric"]),
    (0.4, -19, 95, 112, &["feu-965", "ee-metric", "ames-metric"]),
    (
        0.45,
        -20,
        100,
        125,
        &["feu-965", "ee-metric", "ames-metric"],
    ),
    (0.5, -20, 106, 140, &["feu-965", "ee-metric", "ames-metric"]),
    (0.6, -21, 125, 160, &["feu-965", "ee-metric", "ames-metric"]),
    (0.7, -22, 140, 180, &["feu-965", "ee-metric", "ames-metric"]),
    (0.75, -22, 140, 190, &["ee-metric", "ames-metric"]),
    (0.8, -24, 150, 200, &["feu-965", "ee-metric", "ames-metric"]),
    (1.0, -26, 180, 236, &["feu-965", "ee-metric", "ames-metric"]),
    (
        1.25,
        -28,
        212,
        265,
        &["feu-965", "ee-metric", "ames-metric"],
    ),
    (1.5, -32, 236, 300, &["feu-965", "ee-metric", "ames-metric"]),
    (
        1.75,
        -34,
        265,
        335,
        &["feu-965", "ee-metric", "ames-metric"],
    ),
    (2.0, -38, 280, 375, &["feu-965", "ee-metric", "ames-metric"]),
    (2.5, -42, 335, 450, &["feu-965", "ee-metric", "ames-metric"]),
    (3.0, -48, 375, 500, &["feu-965", "ee-metric", "ames-metric"]),
    (3.5, -53, 425, 560, &["feu-965", "ee-metric", "ames-metric"]),
    (4.0, -60, 475, 600, &["feu-965", "ee-metric", "ames-metric"]),
    (4.5, -63, 500, 670, &["feu-965", "ee-metric"]),
    (5.0, -71, 530, 710, &["feu-965", "ee-metric"]),
    (5.5, -75, 560, 750, &["feu-965", "ee-metric"]),
    (6.0, -80, 600, 800, &["feu-965", "ee-metric"]),
];

/// ISO 965-1 diameter ranges (upper bounds, mm; lower bound of the first: 0.99).
const RANGES: &[f64] = &[1.4, 2.8, 5.6, 11.2, 22.4, 45.0, 90.0];

/// ISO 965-1 cells depending on the pitch and the diameter range (µm): (P, upper
/// bound of the range, Td2(6), TD2(6), sources).
const RANGE_CELLS: &[(f64, f64, u32, u32, &[&str])] = &[
    (0.35, 2.8, 63, 85, &["feu-965", "ee-metric", "ames-metric"]),
    (0.4, 2.8, 67, 90, &["feu-965", "ee-metric", "ames-metric"]),
    (0.45, 2.8, 71, 95, &["feu-965", "ee-metric", "ames-metric"]),
    (0.5, 5.6, 75, 100, &["feu-965", "ee-metric", "ames-metric"]),
    (0.6, 5.6, 85, 112, &["feu-965", "ee-metric", "ames-metric"]),
    (0.7, 5.6, 90, 118, &["feu-965", "ee-metric", "ames-metric"]),
    (0.8, 5.6, 95, 125, &["feu-965", "ee-metric", "ames-metric"]),
    (0.75, 11.2, 100, 132, &["ee-metric", "ames-metric"]),
    (
        1.0,
        11.2,
        112,
        150,
        &["feu-965", "ee-metric", "ames-metric"],
    ),
    (1.0, 22.4, 118, 160, &["ee-metric", "ames-metric"]),
    (
        1.25,
        11.2,
        118,
        160,
        &["feu-965", "ee-metric", "ames-metric"],
    ),
    (
        1.25,
        22.4,
        132,
        180,
        &["feu-965", "ee-metric", "ames-metric"],
    ),
    (
        1.5,
        11.2,
        132,
        180,
        &["feu-965", "ee-metric", "ames-metric"],
    ),
    (
        1.5,
        22.4,
        140,
        190,
        &["feu-965", "ee-metric", "ames-metric"],
    ),
    (1.5, 45.0, 150, 200, &["ee-metric", "ames-metric"]),
    (
        1.75,
        22.4,
        150,
        200,
        &["feu-965", "ee-metric", "ames-metric"],
    ),
    (
        2.0,
        22.4,
        160,
        212,
        &["feu-965", "ee-metric", "ames-metric"],
    ),
    (
        2.0,
        45.0,
        170,
        224,
        &["feu-965", "ee-metric", "ames-metric"],
    ),
    (
        2.5,
        22.4,
        170,
        224,
        &["feu-965", "ee-metric", "ames-metric"],
    ),
    (
        3.0,
        45.0,
        200,
        265,
        &["feu-965", "ee-metric", "ames-metric"],
    ),
    (3.0, 90.0, 212, 280, &["feu-965", "ee-metric"]),
    (
        3.5,
        45.0,
        212,
        280,
        &["feu-965", "ee-metric", "ames-metric"],
    ),
    (
        4.0,
        45.0,
        224,
        300,
        &["feu-965", "ee-metric", "ames-metric"],
    ),
    (4.0, 90.0, 236, 315, &["feu-965", "ee-metric"]),
    (4.5, 45.0, 236, 315, &["feu-965", "ee-metric"]),
    (5.0, 90.0, 250, 335, &["feu-965", "ee-metric"]),
    (5.5, 90.0, 265, 355, &["feu-965", "ee-metric"]),
    (6.0, 90.0, 280, 375, &["feu-965", "ee-metric"]),
];

/// Tap drills differing from `d − P` (workshop practice).
const DRILL_PRACTICE: &[(f64, f64, f64)] = &[(8.0, 1.25, 6.8), (12.0, 1.75, 10.2)];

fn eq(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// Upper bound of the ISO 965-1 diameter range of `d`.
pub(crate) fn range_of(d: f64) -> Option<f64> {
    if d <= 0.99 {
        return None;
    }
    RANGES.iter().copied().find(|&hi| d <= hi + 1e-9)
}

/// Tolerance cells of a size: (es, Td, TD1, Td2, TD2) in mm and their sources.
pub(crate) fn cells(d: f64, p: f64) -> Option<([f64; 5], Vec<&'static str>)> {
    let hi = range_of(d)?;
    let a = PITCH_CELLS.iter().find(|c| eq(c.0, p))?;
    let b = RANGE_CELLS.iter().find(|c| eq(c.0, p) && eq(c.1, hi))?;
    let um = |v: f64| v / 1000.0;
    let mut src: Vec<&'static str> = a.4.iter().copied().filter(|s| b.4.contains(s)).collect();
    src.dedup();
    Some((
        [
            um(f64::from(a.1)),
            um(f64::from(a.2)),
            um(f64::from(a.3)),
            um(f64::from(b.2)),
            um(f64::from(b.3)),
        ],
        src,
    ))
}

fn fmt(v: f64) -> String {
    super::fmt_num(v)
}

fn spec(d: f64, p: f64, coarse: bool, with_cells: bool) -> ThreadSpec {
    let drill = DRILL_PRACTICE
        .iter()
        .find(|x| eq(x.0, d) && eq(x.1, p))
        .map_or(round_to(d - p, 3), |x| x.2);
    let (status, sources): (Status, Vec<&'static str>) = match with_cells.then(|| cells(d, p)) {
        Some(Some((_, src))) if src.len() >= 2 => (Status::CrossChecked, {
            let mut s = vec!["wiki-iso"];
            s.extend(src);
            s
        }),
        Some(Some((_, src))) => (Status::Draft, {
            let mut s = vec!["wiki-iso"];
            s.extend(src);
            s
        }),
        // Données de base seulement (d, P recoupés ; pas de cellule 6H/6g).
        _ if coarse => (Status::CrossChecked, vec!["wiki-iso", "gn"]),
        _ => (Status::CrossChecked, vec!["wiki-iso", "etb-metric", "gn"]),
    };
    ThreadSpec {
        family: if coarse {
            Family::MetricCoarse
        } else {
            Family::MetricFine
        },
        size: format!("M{}", fmt(d)),
        major_mm: d,
        pitch_mm: p,
        tpi: None,
        coarse,
        tap_drill_mm: drill,
        tap_drill_practice: if DRILL_PRACTICE.iter().any(|x| eq(x.0, d) && eq(x.1, p)) {
            "workshop drill (Engineering ToolBox tap drill table)"
        } else {
            "d − P (ISO 2306 rule, about 77 % thread engagement)"
        },
        taper: None,
        custom: None,
        status,
        sources,
        note: if with_cells && cells(d, p).is_some() {
            ""
        } else {
            "basic dimensions only: no 6H / 6g limits in these tables"
        },
    }
}

/// Every ISO metric row (coarse then fine).
pub(crate) fn specs() -> Vec<ThreadSpec> {
    let mut out: Vec<ThreadSpec> = COARSE
        .iter()
        .map(|&(d, p)| spec(d, p, true, true))
        .collect();
    out.extend(FINE.iter().map(|&(d, p)| spec(d, p, false, true)));
    out.extend(FINE_BASIC.iter().map(|&(d, p)| spec(d, p, false, false)));
    out
}

/// The coarse pitch of a nominal diameter.
pub(crate) fn coarse_pitch(d: f64) -> Option<f64> {
    COARSE.iter().find(|c| eq(c.0, d)).map(|c| c.1)
}

/// 6H / 6g limits (ISO 965-1), mm, rounded to 0.001 mm like the published tables.
pub(crate) fn limits(s: &ThreadSpec, internal: bool, class: &str) -> Result<Limits, String> {
    let class = class.trim();
    let expected = if internal { "6H" } else { "6g" };
    if !class.eq_ignore_ascii_case(expected) {
        return Err(format!(
            "tolerance class `{class}` is not available for {} ISO metric threads in \
             these tables (only {expected})",
            if internal { "internal" } else { "external" }
        ));
    }
    let ([es, td, td1, td2, tdd2], _) = cells(s.major_mm, s.pitch_mm).ok_or_else(|| {
        format!(
            "no ISO 965-1 6H / 6g limits for {} in these tables (basic dimensions only)",
            s.row_name()
        )
    })?;
    let form = Form::Iso60;
    let r3 = |x: f64| round_to(x, 3);
    let d = s.major_mm;
    let d2 = r3(d - form.major_to_pitch(s.pitch_mm));
    let d1 = r3(d - form.major_to_minor(s.pitch_mm));
    Ok(if internal {
        Limits {
            major: Some(Range {
                min: d,
                max: f64::INFINITY,
            }),
            pitch: Some(Range {
                min: d2,
                max: r3(d2 + tdd2),
            }),
            minor: Some(Range {
                min: d1,
                max: r3(d1 + td1),
            }),
        }
    } else {
        let dmax = r3(d + es);
        let d2max = r3(d2 + es);
        Limits {
            major: Some(Range {
                min: r3(dmax - td),
                max: dmax,
            }),
            pitch: Some(Range {
                min: r3(d2max - td2),
                max: d2max,
            }),
            minor: None,
        }
    })
}
