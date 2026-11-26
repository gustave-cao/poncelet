//! Whitworth-form pipe threads: G (ISO 228-1, parallel, not pressure-tight on the
//! threads) and R / Rc / Rp (ISO 7-1, pressure-tight on the threads).
//!
//! Conception (français) : saisis : diamètre extérieur (= diamètre de jauge d'ISO 7),
//! filets au pouce, et pour G les tolérances `TD2`, `TD1`, `Td` par groupe de pas
//! (classe A : `Td2 = TD2`, classe B : `Td2 = 2 TD2`) ; pour ISO 7 la longueur de jauge
//! nominale, les tolérances en **tours** (±1 ou ±1½ tour sur la longueur de jauge
//! extérieure, ±1¼ ou ±1½ tour sur la position du plan de jauge intérieur), la
//! surlongueur de montage en tours et la tolérance sur flancs des Rp. Calculé : pas
//! `25,4 / n`, profil (diamètres sur flancs et intérieur de base), tolérances en mm
//! (tours × pas, arrondi à 0,1 mm), longueurs utiles (jauge + surlongueur, pour les
//! longueurs de jauge nominale, maximale et minimale).
//!
//! Avant-trous (pratique) : G et Rp ≈ 80 % de filet (`D − 0,8 × 2h`), Rc ≈ 95 %
//! (`D − 0,95 × 2h`, foret droit, le taraud conique fait le reste), arrondis au
//! 0,1 mm : règle de Wikipedia (British standard pipe thread), recalculée ici.

use super::family::{Family, Form, Status, TableInfo, round_to};
use super::{Limits, Range, TaperSpec, ThreadSpec};

/// Metadata of the G table.
///
/// Revision 2 (2026-11-26): sample rows reviewed by a human.
/// Revision 3 (2026-11-26): every row reviewed by a human.
pub const G_TABLE: TableInfo = TableInfo {
    revision: 3,
    status: Status::Reviewed,
    ai_assisted: true,
    sources: &["ames-g", "md-g", "wiki-bsp", "etb-g"],
};

/// Metadata of the ISO 7 table.
///
/// Revision 2 (2026-11-18): 1/16 and Rp cross-checked with the public sample of
/// ISO 7-1; no tap drill proposed for the male R.
/// Revision 3 (2026-11-26): 1/16, every Rp and R / Rc 1/2 and R 1 reviewed by a human
/// Revision 4 (2026-11-26): every row reviewed by a human.
pub const ISO7_TABLE: TableInfo = TableInfo {
    revision: 4,
    status: Status::Reviewed,
    ai_assisted: true,
    sources: &["ames-r", "md-r", "wiki-bsp", "iso7-1"],
};

/// Sizes whose R / Rc gauge length and tolerances were checked against the public
/// sample of ISO 7-1 (verification of 2026-11-18).
const ISO7_SAMPLE_CHECKED: &[&str] = &["1/16", "1/2", "1"];

/// G sizes: (size, major diameter mm, tpi).
const G_ROWS: &[(&str, f64, f64)] = &[
    ("1/16", 7.723, 28.0),
    ("1/8", 9.728, 28.0),
    ("1/4", 13.157, 19.0),
    ("3/8", 16.662, 19.0),
    ("1/2", 20.955, 14.0),
    ("5/8", 22.911, 14.0),
    ("3/4", 26.441, 14.0),
    ("7/8", 30.201, 14.0),
    ("1", 33.249, 11.0),
    ("1-1/8", 37.897, 11.0),
    ("1-1/4", 41.910, 11.0),
    ("1-1/2", 47.803, 11.0),
    ("1-3/4", 53.746, 11.0),
    ("2", 59.614, 11.0),
    ("2-1/4", 65.710, 11.0),
    ("2-1/2", 75.184, 11.0),
    ("2-3/4", 81.534, 11.0),
    ("3", 87.884, 11.0),
    ("3-1/2", 100.330, 11.0),
    ("4", 113.030, 11.0),
    ("4-1/2", 125.730, 11.0),
    ("5", 138.430, 11.0),
    ("5-1/2", 151.130, 11.0),
    ("6", 163.830, 11.0),
];

/// G tolerance groups: (tpi, largest major diameter of the group (mm), TD2, TD1, Td,
/// sources).
/// (tpi, largest size, TD2, TD1, Td, sources).
type GTol = (f64, f64, f64, f64, f64, &'static [&'static str]);

const G_TOL: &[GTol] = &[
    (28.0, 10.0, 0.107, 0.282, 0.214, &["ames-g", "md-g"]),
    (19.0, 17.0, 0.125, 0.445, 0.250, &["ames-g", "md-g"]),
    (14.0, 31.0, 0.142, 0.541, 0.284, &["ames-g", "md-g"]),
    (11.0, 60.0, 0.180, 0.640, 0.360, &["ames-g", "md-g"]),
    // 2 1/4 à 6 : AMES, recoupé avec Machining Doctor (tid 4714 à 4723).
    (11.0, 170.0, 0.217, 0.640, 0.434, &["ames-g", "md-g"]),
];

/// ISO 7 sizes: (size, gauge length mm, gauge tolerance in turns (external),
/// internal gauge-plane tolerance in turns, fitting allowance in turns, Rp pitch
/// diameter tolerance ± mm, sources).
/// One ISO 7 row (see [`ISO7_ROWS`]).
type Iso7Row = (
    &'static str,
    f64,
    f64,
    f64,
    f64,
    f64,
    &'static [&'static str],
);

const ISO7_ROWS: &[Iso7Row] = &[
    ("1/16", 4.0, 1.0, 1.25, 2.75, 0.071, &["ames-r", "wiki-bsp"]),
    (
        "1/8",
        4.0,
        1.0,
        1.25,
        2.75,
        0.071,
        &["ames-r", "wiki-bsp", "md-r"],
    ),
    (
        "1/4",
        6.0,
        1.0,
        1.25,
        2.75,
        0.104,
        &["ames-r", "wiki-bsp", "md-r"],
    ),
    (
        "3/8",
        6.4,
        1.0,
        1.25,
        2.75,
        0.104,
        &["ames-r", "wiki-bsp", "md-r"],
    ),
    (
        "1/2",
        8.2,
        1.0,
        1.25,
        2.75,
        0.142,
        &["ames-r", "wiki-bsp", "md-r"],
    ),
    (
        "3/4",
        9.5,
        1.0,
        1.25,
        2.75,
        0.142,
        &["ames-r", "wiki-bsp", "md-r"],
    ),
    (
        "1",
        10.4,
        1.0,
        1.25,
        2.75,
        0.180,
        &["ames-r", "wiki-bsp", "md-r"],
    ),
    (
        "1-1/4",
        12.7,
        1.0,
        1.25,
        2.75,
        0.180,
        &["ames-r", "wiki-bsp", "md-r"],
    ),
    (
        "1-1/2",
        12.7,
        1.0,
        1.25,
        2.75,
        0.180,
        &["ames-r", "wiki-bsp", "md-r"],
    ),
    (
        "2",
        15.9,
        1.0,
        1.25,
        3.25,
        0.180,
        &["ames-r", "wiki-bsp", "md-r"],
    ),
    (
        "2-1/2",
        17.5,
        1.5,
        1.5,
        4.0,
        0.216,
        &["ames-r", "wiki-bsp", "md-r"],
    ),
    (
        "3",
        20.6,
        1.5,
        1.5,
        4.0,
        0.216,
        &["ames-r", "wiki-bsp", "md-r"],
    ),
    (
        "4",
        25.4,
        1.5,
        1.5,
        4.5,
        0.216,
        &["ames-r", "wiki-bsp", "md-r"],
    ),
    (
        "5",
        28.6,
        1.5,
        1.5,
        5.0,
        0.216,
        &["ames-r", "wiki-bsp", "md-r"],
    ),
    (
        "6",
        28.6,
        1.5,
        1.5,
        5.0,
        0.216,
        &["ames-r", "wiki-bsp", "md-r"],
    ),
];

/// Basic G / ISO 7 dimensions of a size: (major, tpi).
pub(crate) fn g_row(size: &str) -> Option<(f64, f64)> {
    G_ROWS.iter().find(|r| r.0 == size).map(|r| (r.1, r.2))
}

fn g_tol(d: f64, tpi: f64) -> Option<&'static GTol> {
    G_TOL
        .iter()
        .find(|t| (t.0 - tpi).abs() < 1e-9 && d <= t.1 + 1e-9)
}

/// Drill at `pct` thread engagement: `D − pct × 2h`, rounded to 0.1 mm.
fn drill(d: f64, p: f64, pct: f64) -> f64 {
    round_to(d - pct * Form::Whitworth55.major_to_minor(p), 1)
}

fn base(family: Family, size: &str, d: f64, tpi: f64) -> ThreadSpec {
    let p = 25.4 / tpi;
    ThreadSpec {
        family,
        size: size.to_string(),
        major_mm: d,
        pitch_mm: p,
        tpi: Some(tpi),
        coarse: false,
        tap_drill_mm: drill(d, p, 0.8),
        tap_drill_practice: "about 80 % thread: D − 0.8 × 2h, rounded to 0.1 mm",
        taper: None,
        custom: None,
        status: Status::Draft,
        sources: Vec::new(),
        note: "",
    }
}

/// Every G row.
pub(crate) fn g_specs() -> Vec<ThreadSpec> {
    G_ROWS
        .iter()
        .map(|&(size, d, tpi)| {
            let mut s = base(Family::G, size, d, tpi);
            let tol = g_tol(d, tpi);
            let mut src = vec!["ames-g", "wiki-bsp"];
            if let Some(t) = tol {
                for x in t.5 {
                    if !src.contains(x) {
                        src.push(x);
                    }
                }
            }
            s.status = if tol.is_some_and(|t| t.5.len() >= 2) {
                Status::CrossChecked
            } else {
                Status::Draft
            };
            s.note = if s.status == Status::Draft {
                "tolerances from a single source (AMES)"
            } else {
                ""
            };
            s.sources = src;
            s
        })
        .collect()
}

/// ISO 7 data of a size.
pub(crate) fn iso7_taper(size: &str) -> Option<TaperSpec> {
    let row = ISO7_ROWS.iter().find(|r| r.0 == size)?;
    let (d, tpi) = g_row(size)?;
    let p = 25.4 / tpi;
    let mm = |turns: f64| round_to(turns * p, 1);
    let tol = mm(row.2);
    let allowance = mm(row.4);
    let form = Form::Whitworth55;
    Some(TaperSpec {
        ratio: 1.0 / 16.0,
        gauge_length_mm: row.1,
        gauge_tolerance_mm: tol,
        internal_gauge_tolerance_mm: mm(row.3),
        gauge_major_mm: d,
        gauge_pitch_mm: d - form.major_to_pitch(p),
        useful_length_mm: round_to(row.1 + allowance, 1),
        useful_length_min_mm: round_to(row.1 - tol + allowance, 1),
        wrench_mm: allowance,
        small_end_pitch_mm: None,
    })
}

/// Rp pitch diameter tolerance (± mm).
pub(crate) fn rp_tolerance(size: &str) -> Option<f64> {
    ISO7_ROWS.iter().find(|r| r.0 == size).map(|r| r.5)
}

/// Every R, Rc and Rp row.
pub(crate) fn iso7_specs() -> Vec<ThreadSpec> {
    let mut out = Vec::new();
    for family in [Family::R, Family::Rc, Family::Rp] {
        for row in ISO7_ROWS {
            let Some((d, tpi)) = g_row(row.0) else {
                continue;
            };
            let mut s = base(family, row.0, d, tpi);
            s.sources = row.6.to_vec();
            // Extrait public d'ISO 7-1 (vérification du 2026-11-18) : tolérance des Rp
            // pour toutes les tailles ; jauge et tolérances R / Rc pour 1/16, 1/2 et 1.
            let sample = family == Family::Rp || ISO7_SAMPLE_CHECKED.contains(&row.0);
            if sample {
                s.sources.push("iso7-1");
            }
            // Longueurs de jauge : AMES + Wikipedia ; tolérances en tours et
            // longueurs utiles : AMES + Machining Doctor, ou AMES + ISO 7-1 (1/16).
            let tolerances_checked = row.6.contains(&"md-r") || sample;
            s.status = if tolerances_checked {
                Status::CrossChecked
            } else {
                Status::Draft
            };
            s.note = if tolerances_checked {
                ""
            } else {
                "gauge length cross-checked (AMES, Wikipedia); tolerances in turns and \
                 useful lengths from AMES only (see PROVENANCE.md)"
            };
            match family {
                Family::Rp => {
                    // Tolérance ± sur flancs des Rp : AMES + extrait d'ISO 7-1 (recoupé).
                }
                Family::R => {
                    // Un foret sur un filetage mâle est sans objet (vérification du
                    // 2026-11-18) : la valeur reste pour les contrôles internes, mais
                    // n'est proposée nulle part (`design.thread.sizes` l'omet).
                    s.tap_drill_practice = "none: R is an external thread only (drill the \
                                            matching Rc or Rp hole)";
                    s.taper = iso7_taper(row.0);
                }
                Family::Rc => {
                    s.tap_drill_mm = drill(d, s.pitch_mm, 0.95);
                    s.tap_drill_practice = "straight drill, about 95 % thread at the gauge \
                                            plane: D − 0.95 × 2h, rounded to 0.1 mm";
                    s.taper = iso7_taper(row.0);
                }
                _ => {}
            }
            out.push(s);
        }
    }
    out
}

/// G limits (classes: internal one class, external A / B) and Rp limits (± on the
/// pitch diameter).
pub(crate) fn limits(s: &ThreadSpec, internal: bool, class: &str) -> Result<Limits, String> {
    let form = Form::Whitworth55;
    let p = s.pitch_mm;
    let r3 = |x: f64| round_to(x, 3);
    let d = s.major_mm;
    let d2 = r3(d - form.major_to_pitch(p));
    let d1 = r3(d - form.major_to_minor(p));
    let class = class.trim().to_ascii_uppercase();
    match s.family {
        Family::G => {
            let t = g_tol(d, s.tpi.unwrap_or(0.0)).ok_or("no G tolerance group")?;
            let (td2, td1, td) = (t.2, t.3, t.4);
            if internal {
                if !class.is_empty() {
                    return Err(format!(
                        "internal G threads have a single tolerance class (got `{class}`)"
                    ));
                }
                Ok(Limits {
                    major: Some(Range {
                        min: d,
                        max: f64::INFINITY,
                    }),
                    pitch: Some(Range {
                        min: d2,
                        max: r3(d2 + td2),
                    }),
                    minor: Some(Range {
                        min: d1,
                        max: r3(d1 + td1),
                    }),
                })
            } else {
                let f = match class.as_str() {
                    "A" => 1.0,
                    "B" => 2.0,
                    other => {
                        return Err(format!(
                            "external G threads have classes A and B (got `{other}`)"
                        ));
                    }
                };
                Ok(Limits {
                    major: Some(Range {
                        min: r3(d - td),
                        max: d,
                    }),
                    pitch: Some(Range {
                        min: r3(d2 - f * td2),
                        max: d2,
                    }),
                    minor: None,
                })
            }
        }
        Family::Rp => {
            if !class.is_empty() {
                return Err(format!(
                    "Rp threads have no tolerance class (got `{class}`)"
                ));
            }
            let t = rp_tolerance(&s.size).ok_or("no Rp tolerance")?;
            Ok(Limits {
                major: None,
                pitch: Some(Range {
                    min: r3(d2 - t),
                    max: r3(d2 + t),
                }),
                minor: None,
            })
        }
        _ => Err("tapered thread: toleranced by the position of the gauge plane".into()),
    }
}
