//! Unified inch screw threads UNC / UNF / UNEF (ASME B1.1), classes 2A/2B and 3A/3B.
//!
//! Conception (français) : seuls le diamètre nominal (les tailles numérotées se
//! calculent : `d = 0,060 + 0,013 × N` pouce) et le nombre de filets au pouce sont
//! saisis. Les limites sont **calculées** par les formules d'ASME B1.1 :
//!
//! - longueur d'engagement de la tolérance : `LE = D` en UNC / UNF ; en UNEF
//!   `LE = min(D ; 9P)` (vérification du 2026-11-18 : les tables UNEF de Machinery's
//!   Handbook se reproduisent avec `9P` ; pour les petites tailles, `9P > D` et les
//!   deux règles se confondent) ;
//! - tolérance sur flancs 2A : `Td2 = 0,0015 D^(1/3) + 0,0015 √LE + 0,015 P^(2/3)` ;
//!   facteurs de classe 3A 0,75 ; 2B 1,3 ; 3B 0,975 ;
//! - écart (allowance) 2A : `es = 0,3 × Td2(2A)` arrondi à 0,0001 ; 3A : 0 ;
//! - tolérance sur le diamètre extérieur 2A/3A : `0,060 P^(2/3)` ;
//! - diamètre intérieur 2B/3B : `D1 min = D2 de base − 0,433013 P`, arrondi à 0,001
//!   pour `D ≥ 0,138` (0,0001 sinon) ; tolérance `0,25 P − 0,4 P²` (2B, `D ≥ 1/4`),
//!   sinon `0,05 P^(2/3) + 0,03 P/D − 0,002` borné à `[0,25 P − 0,4 P² ; 0,394 P]`
//!   (2B) ou `[0,23 P − 1,5 P² ; 0,394 P]` (3B) ;
//! - limites max arrondies à 0,0001, min = max − tolérance arrondie.
//!
//! Ces formules reproduisent les tableaux publiés au 0,0001 pouce près sur plus de
//! 1 000 cellules vérifiées ; les quelques cellules où **deux sources concordent**
//! contre la formule (arrondis historiques du tableau publié) sont reprises telles
//! quelles dans [`OVERRIDES`]. Avant-trous : forets usuels (Wikipedia, ≈ 75 % de
//! filet) jusqu'à 1 pouce, sauf quand le foret usuel tombe sous le `D1 min` de la
//! classe 2B (9/16-18 UNF, 5/8-18 UNF, 7/8-14 UNF, 9/16-24 et 5/8-24 UNEF) ; ailleurs,
//! milieu de la zone 2B du diamètre intérieur.

use super::family::{Family, Status, TableInfo, round_to};
use super::{Limits, Range, ThreadSpec};

/// Metadata of the UNC and UNF tables.
///
/// Revision 2 (2026-11-26): the draft rows (#12, and UNC 2 to 4 inch, one publisher only)
/// and a sample of cross-checked rows reviewed by a human: the
/// lowest status is now `recoupé`.
/// Revision 3 (2026-11-26): every row reviewed by a human.
pub const TABLE: TableInfo = TableInfo {
    revision: 3,
    status: Status::Reviewed,
    ai_assisted: true,
    sources: &["wiki-uts", "af-2a", "af-2b", "ee-un", "md-un", "gn"],
};

/// Metadata of the UNEF table (limits computed, not cross-checked with two tables).
///
/// Revision 2 (2026-11-18): length of engagement `LE = min(D, 9P)` instead of `D`.
/// Revision 3 (2026-11-26): every row reviewed by a human.
pub const UNEF_TABLE: TableInfo = TableInfo {
    revision: 3,
    status: Status::Reviewed,
    ai_assisted: true,
    sources: &["wiki-uts", "gn", "ames-un", "mh-un"],
};

const INCH: f64 = 25.4;

/// A row: (size, tpi, series, tap drill in inch (Wikipedia), sources of the limits).
type Row = (
    &'static str,
    f64,
    Family,
    Option<f64>,
    &'static [&'static str],
);

const AE: &[&str] = &["af-2a", "af-2b", "ee-un"];
const AF: &[&str] = &["af-2a", "af-2b"];
const NONE: &[&str] = &[];
/// UNEF limits identical to a Machinery's Handbook table (a single publisher).
const MH: &[&str] = &["mh-un"];

/// Rows of the three series. Number drills: #53 = 0.0595, #50 = 0.0700…
const ROWS: &[Row] = &[
    // UNC
    ("#1", 64.0, Family::Unc, Some(0.0595), AE),
    ("#2", 56.0, Family::Unc, Some(0.0700), AE),
    ("#3", 48.0, Family::Unc, Some(0.0785), AE),
    ("#4", 40.0, Family::Unc, Some(0.0890), AE),
    ("#5", 40.0, Family::Unc, Some(0.1015), AE),
    ("#6", 32.0, Family::Unc, Some(0.1065), AE),
    ("#8", 32.0, Family::Unc, Some(0.1360), AE),
    ("#10", 24.0, Family::Unc, Some(0.1495), AE),
    ("#12", 24.0, Family::Unc, Some(0.1770), AF),
    ("1/4", 20.0, Family::Unc, Some(0.2010), AE),
    ("5/16", 18.0, Family::Unc, Some(0.2570), AE),
    ("3/8", 16.0, Family::Unc, Some(0.3125), AE),
    ("7/16", 14.0, Family::Unc, Some(0.3680), AE),
    ("1/2", 13.0, Family::Unc, Some(0.421875), AE),
    ("9/16", 12.0, Family::Unc, Some(0.484375), AE),
    ("5/8", 11.0, Family::Unc, Some(0.53125), AE),
    ("3/4", 10.0, Family::Unc, Some(0.65625), AE),
    ("7/8", 9.0, Family::Unc, Some(0.765625), AE),
    ("1", 8.0, Family::Unc, Some(0.875), AE),
    ("1-1/8", 7.0, Family::Unc, None, AE),
    ("1-1/4", 7.0, Family::Unc, None, AE),
    ("1-3/8", 6.0, Family::Unc, None, AE),
    ("1-1/2", 6.0, Family::Unc, None, AE),
    ("1-3/4", 5.0, Family::Unc, None, AE),
    ("2", 4.5, Family::Unc, None, AF),
    ("2-1/4", 4.5, Family::Unc, None, AF),
    ("2-1/2", 4.0, Family::Unc, None, AF),
    ("2-3/4", 4.0, Family::Unc, None, AF),
    ("3", 4.0, Family::Unc, None, AF),
    ("3-1/4", 4.0, Family::Unc, None, AF),
    ("3-1/2", 4.0, Family::Unc, None, AF),
    ("3-3/4", 4.0, Family::Unc, None, AF),
    ("4", 4.0, Family::Unc, None, AF),
    // UNF
    ("#0", 80.0, Family::Unf, Some(0.046875), AE),
    ("#1", 72.0, Family::Unf, Some(0.0595), AE),
    ("#2", 64.0, Family::Unf, Some(0.0700), AE),
    ("#3", 56.0, Family::Unf, Some(0.0820), AE),
    ("#4", 48.0, Family::Unf, Some(0.0935), AE),
    ("#5", 44.0, Family::Unf, Some(0.1040), AE),
    ("#6", 40.0, Family::Unf, Some(0.1130), AE),
    ("#8", 36.0, Family::Unf, Some(0.1360), AE),
    ("#10", 32.0, Family::Unf, Some(0.1590), AE),
    ("#12", 28.0, Family::Unf, Some(0.1820), AF),
    ("1/4", 28.0, Family::Unf, Some(0.2130), AE),
    ("5/16", 24.0, Family::Unf, Some(0.2720), AE),
    ("3/8", 24.0, Family::Unf, Some(0.3320), AE),
    ("7/16", 20.0, Family::Unf, Some(0.390625), AE),
    ("1/2", 20.0, Family::Unf, Some(0.453125), AE),
    ("9/16", 18.0, Family::Unf, None, AE),
    ("5/8", 18.0, Family::Unf, None, AE),
    ("3/4", 16.0, Family::Unf, Some(0.6875), AE),
    ("7/8", 14.0, Family::Unf, None, AE),
    ("1", 12.0, Family::Unf, Some(0.921875), AE),
    ("1-1/8", 12.0, Family::Unf, None, AE),
    ("1-1/4", 12.0, Family::Unf, None, AE),
    ("1-3/8", 12.0, Family::Unf, None, AE),
    ("1-1/2", 12.0, Family::Unf, None, AE),
    // UNEF
    ("#12", 32.0, Family::Unef, Some(0.1875), NONE),
    ("1/4", 32.0, Family::Unef, Some(0.21875), MH),
    ("5/16", 32.0, Family::Unef, Some(0.28125), NONE),
    ("3/8", 32.0, Family::Unef, Some(0.34375), NONE),
    ("7/16", 28.0, Family::Unef, Some(0.4040), NONE),
    ("1/2", 28.0, Family::Unef, Some(0.46875), MH),
    ("9/16", 24.0, Family::Unef, None, NONE),
    ("5/8", 24.0, Family::Unef, None, NONE),
    ("11/16", 24.0, Family::Unef, None, NONE),
    ("3/4", 20.0, Family::Unef, Some(0.703125), NONE),
    ("13/16", 20.0, Family::Unef, None, NONE),
    ("7/8", 20.0, Family::Unef, Some(0.828125), NONE),
    ("15/16", 20.0, Family::Unef, None, NONE),
    ("1", 20.0, Family::Unef, Some(0.953125), MH),
    ("1-1/16", 18.0, Family::Unef, None, NONE),
    ("1-1/8", 18.0, Family::Unef, None, NONE),
    ("1-3/16", 18.0, Family::Unef, None, NONE),
    ("1-1/4", 18.0, Family::Unef, None, NONE),
    ("1-5/16", 18.0, Family::Unef, None, NONE),
    ("1-3/8", 18.0, Family::Unef, None, NONE),
    ("1-7/16", 18.0, Family::Unef, None, NONE),
    ("1-1/2", 18.0, Family::Unef, None, NONE),
    ("1-9/16", 18.0, Family::Unef, None, NONE),
    ("1-5/8", 18.0, Family::Unef, None, NONE),
    ("1-11/16", 18.0, Family::Unef, None, NONE),
];

/// Published values that differ from the formulas, confirmed by two sources (inch):
/// (size, tpi, class, field, value).
pub(crate) const OVERRIDES: &[(&str, f64, &str, &str, f64)] = &[
    // AF + EE : écart 0,0016 (formule 0,0017) et limites qui en dépendent.
    ("5/8", 11.0, "2A", "es", 0.0016),
    ("5/8", 11.0, "2A", "dmax", 0.6234),
    ("5/8", 11.0, "2A", "dmin", 0.6113),
    ("5/8", 11.0, "2A", "d2max", 0.5644),
    ("5/8", 11.0, "2A", "d2min", 0.5589),
    // AF + EE.
    ("1-1/8", 7.0, "2A", "d2min", 1.0228),
    ("#10", 24.0, "2B", "D1max", 0.156),
    ("5/8", 18.0, "2B", "D1max", 0.578),
    ("7/8", 14.0, "2B", "D1max", 0.814),
    ("1-3/4", 5.0, "2B", "D1min", 1.534),
    ("1-3/4", 5.0, "2B", "D1max", 1.568),
    // AF + Machining Doctor.
    ("1/4", 20.0, "2B", "D2max", 0.2224),
];

/// Nominal diameter (inch) of a size: `#N` → `0.060 + 0.013 N`, `1-1/8` → 1.125.
pub(crate) fn size_inch(size: &str) -> Option<f64> {
    let s = size.trim();
    if let Some(n) = s.strip_prefix('#') {
        let n: u32 = n.trim().parse().ok()?;
        return (n <= 12).then(|| round_to(0.060 + 0.013 * f64::from(n), 4));
    }
    let mut total = 0.0;
    for part in s.split(['-', ' ', '+']).filter(|p| !p.is_empty()) {
        if let Some((a, b)) = part.split_once('/') {
            let (a, b): (f64, f64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
            if b == 0.0 {
                return None;
            }
            total += a / b;
        } else {
            total += part.trim().parse::<f64>().ok()?;
        }
    }
    (total > 0.0).then_some(total)
}

fn spec(row: &Row) -> ThreadSpec {
    let &(size, tpi, family, drill, lim) = row;
    let d = size_inch(size).unwrap_or(0.0);
    let unef = family == Family::Unef;
    let mut s = ThreadSpec {
        family,
        size: size.to_string(),
        major_mm: d * INCH,
        pitch_mm: INCH / tpi,
        tpi: Some(tpi),
        coarse: false,
        tap_drill_mm: 0.0,
        tap_drill_practice: "",
        taper: None,
        custom: None,
        // Recoupé : deux éditeurs indépendants (American Fastener et Engineers Edge).
        status: if lim.contains(&"ee-un") && lim.iter().any(|x| x.starts_with("af-")) {
            Status::CrossChecked
        } else {
            Status::Draft
        },
        sources: {
            let mut v = vec!["wiki-uts", "gn"];
            if unef {
                v.push("ames-un");
            }
            v.extend_from_slice(lim);
            v
        },
        note: if lim.contains(&"ee-un") {
            "limits from the ASME B1.1 formulas, cross-checked with published tables (2A/2B)"
        } else if unef && lim.is_empty() {
            "limits from the ASME B1.1 formulas (LE = min(D, 9P)), not cross-checked with a \
             published table"
        } else if unef {
            "limits from the ASME B1.1 formulas (LE = min(D, 9P)), identical to a single \
             published table (Machinery's Handbook)"
        } else if lim.is_empty() {
            "limits from the ASME B1.1 formulas, not cross-checked with a published table"
        } else {
            "limits from the ASME B1.1 formulas, confirmed by one publisher only (American \
             Fastener 2A/2B tables)"
        },
    };
    match drill {
        Some(x) => {
            s.tap_drill_mm = x * INCH;
            s.tap_drill_practice = "usual inch drill (Wikipedia, about 75 % thread)";
        }
        None => {
            let lim = limits(&s, true, "2B").ok().and_then(|l| l.minor);
            s.tap_drill_mm = lim.map_or(0.0, |r| super::zone_drill(r.min, r.max));
            s.tap_drill_practice = "middle of the 2B minor diameter zone, rounded to 0.1 mm";
        }
    }
    s
}

/// Every Unified row.
pub(crate) fn specs() -> Vec<ThreadSpec> {
    ROWS.iter().map(spec).collect()
}

fn r4(x: f64) -> f64 {
    round_to(x, 4)
}

/// Length of engagement (inch) of the pitch diameter tolerance: `D` for UNC / UNF,
/// `min(D, 9P)` for UNEF.
pub(crate) fn engagement_length(family: Family, d: f64, tpi: f64) -> f64 {
    match family {
        Family::Unef => d.min(9.0 / tpi),
        _ => d,
    }
}

/// Limits in inch for `class` (`2A`, `3A`, `2B`, `3B`), before the overrides; `le` is the
/// length of engagement ([`engagement_length`]).
pub(crate) fn formula_limits(
    d: f64,
    tpi: f64,
    le: f64,
    class: &str,
) -> Option<[(&'static str, f64); 5]> {
    let p = 1.0 / tpi;
    let p23 = p.powf(2.0 / 3.0);
    let t2 = 0.0015 * d.cbrt() + 0.0015 * le.sqrt() + 0.015 * p23;
    let d2b = d - 0.649_519_053 * p;
    let es = r4(0.3 * t2);
    match class {
        "2A" | "3A" => {
            let (e, f) = if class == "2A" {
                (es, 1.0)
            } else {
                (0.0, 0.75)
            };
            let dmax = r4(d - e);
            let d2max = r4(d2b - e);
            Some([
                ("es", e),
                ("dmax", dmax),
                ("dmin", r4(dmax - r4(0.06 * p23))),
                ("d2max", d2max),
                ("d2min", r4(d2max - r4(f * t2))),
            ])
        }
        "2B" | "3B" => {
            let small = 0.05 * p23 + 0.03 * p / d - 0.002;
            let d1u = r4(d2b) - 0.433_012_702 * p;
            let nd = if d >= 0.138 - 1e-9 { 3 } else { 4 };
            let (f, d1min, d1max) = if class == "2B" {
                let lo = 0.25 * p - 0.4 * p * p;
                let td1 = if d >= 0.25 - 1e-9 {
                    lo
                } else {
                    small.max(lo).min(0.394 * p)
                };
                (1.3, round_to(d1u, nd), round_to(d1u + td1, nd))
            } else {
                let td1 = small.max(0.23 * p - 1.5 * p * p).min(0.394 * p);
                (0.975, round_to(d1u, nd), r4(d1u + td1))
            };
            let d2min = r4(d2b);
            Some([
                ("D1min", d1min),
                ("D1max", d1max),
                ("D2min", d2min),
                ("D2max", r4(d2min + f * t2)),
                ("Dmin", d),
            ])
        }
        _ => None,
    }
}

/// Limits of a class in inch, published overrides applied.
pub(crate) fn limits_inch(
    family: Family,
    size: &str,
    tpi: f64,
    class: &str,
) -> Option<Vec<(&'static str, f64)>> {
    let d = size_inch(size)?;
    let le = engagement_length(family, d, tpi);
    let mut v = formula_limits(d, tpi, le, class)?.to_vec();
    for (s, t, c, field, value) in OVERRIDES {
        if *s == size && (*t - tpi).abs() < 1e-9 && *c == class {
            for x in v.iter_mut() {
                if x.0 == *field {
                    x.1 = *value;
                }
            }
        }
    }
    Some(v)
}

/// Limits (mm) of a Unified row.
pub(crate) fn limits(s: &ThreadSpec, internal: bool, class: &str) -> Result<Limits, String> {
    let class = class.trim().to_ascii_uppercase();
    let ok = if internal {
        ["2B", "3B"].contains(&class.as_str())
    } else {
        ["2A", "3A"].contains(&class.as_str())
    };
    if !ok {
        return Err(format!(
            "tolerance class `{class}` is not available for {} Unified threads (expected {})",
            if internal { "internal" } else { "external" },
            if internal { "2B or 3B" } else { "2A or 3A" }
        ));
    }
    let tpi = s.tpi.unwrap_or(0.0);
    let v = limits_inch(s.family, &s.size, tpi, &class).ok_or("unknown Unified size")?;
    let get = |k: &str| v.iter().find(|x| x.0 == k).map_or(0.0, |x| x.1 * INCH);
    Ok(if internal {
        Limits {
            major: Some(Range {
                min: get("Dmin"),
                max: f64::INFINITY,
            }),
            pitch: Some(Range {
                min: get("D2min"),
                max: get("D2max"),
            }),
            minor: Some(Range {
                min: get("D1min"),
                max: get("D1max"),
            }),
        }
    } else {
        Limits {
            major: Some(Range {
                min: get("dmin"),
                max: get("dmax"),
            }),
            pitch: Some(Range {
                min: get("d2min"),
                max: get("d2max"),
            }),
            minor: None,
        }
    })
}
