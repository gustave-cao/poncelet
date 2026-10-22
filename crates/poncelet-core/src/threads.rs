//! Thread standards and the cosmetic thread attribute of tapped holes.
//!
//! Conception (français) : un perçage taraudé n'est pas fileté dans le solide (filetage
//! **cosmétique**) : le trou est percé au diamètre de perçage avant taraudage et le
//! filetage est un **attribut structuré** enregistré sur les faces du trou ([`Thread`],
//! sortie `threads` de la fonction), lu plus tard par les mises en plan (représentation
//! normalisée ISO 6410) et l'outil de filetage modélisé. Le modèle de données couvre
//! d'emblée les autres familles prévues (Unified UNC/UNF, Whitworth, filetages gaz
//! ISO 228 / ISO 7, NPT…, voir `docs/16-FILETAGES.md` du dépôt méta) : pas **ou**
//! filets au pouce, classe de tolérance, sens d'hélice, longueur, et pour les filetages
//! coniques la conicité et la position du plan de jauge. Chaque norme est une table
//! séparée derrière le trait [`ThreadStandard`] ; seule la série ISO métrique à pas gros
//! est fournie pour l'instant ([`IsoMetricCoarse`]). Les champs suivent le modèle de
//! données du §3 de `docs/16-FILETAGES.md` (taille, sens, nombre de filets, forme,
//! conicité avec plan de jauge / `L1` / `L3`, longueur et dégagement, référence de table
//! pour la traçabilité).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Hand of a thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Hand {
    /// Right-hand thread (default).
    #[default]
    Right,
    /// Left-hand thread (`LH`).
    Left,
}

/// Internal (tapped hole) or external thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ThreadKind {
    /// Internal thread (tapped hole, default here).
    #[default]
    Internal,
    /// External thread (screw, boss).
    External,
}

/// Taper data of a tapered (conical) thread (ISO 7 R/Rc, NPT…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Taper {
    /// Taper on the diameter, e.g. `0.0625` for 1:16.
    pub ratio: f64,
    /// Distance from the face to the gauge plane (mm).
    pub gauge_plane_mm: f64,
    /// Diameter at the gauge plane (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gauge_diameter_mm: Option<f64>,
    /// Hand-tight engagement length `L1` (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub l1_mm: Option<f64>,
    /// Wrench make-up length `L3` (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub l3_mm: Option<f64>,
}

/// Thread form, derived from the family (never typed by the user).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ThreadForm {
    /// Flank angle (degrees), e.g. 60 for ISO metric, 55 for Whitworth.
    pub angle_deg: f64,
    /// Basic profile, e.g. `ISO 68-1`.
    pub profile: String,
}

/// Row of a standard table the thread was taken from (traceability).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TableRef {
    /// Table family, e.g. `metric-coarse`.
    pub family: String,
    /// Table revision.
    pub revision: String,
    /// Row (size) in the table.
    pub row: String,
}

/// A cosmetic thread recorded on the faces of a tapped hole.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Thread {
    /// Standard of the series, e.g. `ISO 261`.
    pub standard: String,
    /// Family, e.g. `metric-coarse`.
    pub family: String,
    /// Designation as written on drawings, e.g. `M6x1-6H`.
    pub designation: String,
    /// Nominal size as text, e.g. `M6`, `1/4`, `#10`.
    pub size: String,
    /// Nominal (major) diameter (mm).
    pub nominal_diameter_mm: f64,
    /// Pitch (mm); `None` for threads specified in threads per inch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch_mm: Option<f64>,
    /// Threads per inch (Unified, Whitworth, pipe threads).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tpi: Option<f64>,
    /// Tolerance class, e.g. `6H` (internal metric).
    pub tolerance_class: String,
    /// Hand.
    #[serde(default)]
    pub hand: Hand,
    /// Number of starts (1 = single-start).
    #[serde(default = "one")]
    pub starts: u32,
    /// Internal or external thread.
    #[serde(default)]
    pub kind: ThreadKind,
    /// Thread form (flank angle, basic profile).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<ThreadForm>,
    /// Thread length from the face (mm); `None` = through.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<f64>,
    /// Runout (incomplete thread) length (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runout_mm: Option<f64>,
    /// Drill diameter before tapping (mm).
    pub tap_drill_mm: f64,
    /// Tapered thread data (`None` for parallel threads).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taper: Option<Taper>,
    /// Table row the data comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_ref: Option<TableRef>,
    /// Faces of the hole carrying the thread (persistent names).
    #[serde(default)]
    pub faces: Vec<String>,
}

fn one() -> u32 {
    1
}

/// One size of a thread series.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThreadSize {
    /// Designation of the size, e.g. `M6`.
    pub name: &'static str,
    /// Nominal (major) diameter (mm).
    pub diameter: f64,
    /// Pitch (mm).
    pub pitch: f64,
    /// Recommended tap drill diameter (mm).
    pub tap_drill: f64,
}

/// A thread standard: a table of sizes and how to write a designation.
pub trait ThreadStandard: Sync {
    /// Standard reference, e.g. `ISO 261`.
    fn standard(&self) -> &'static str;
    /// Family identifier, e.g. `metric-coarse`.
    fn family(&self) -> &'static str;
    /// Every size of the series.
    fn sizes(&self) -> &'static [ThreadSize];
    /// Default tolerance class of an internal thread.
    fn internal_class(&self) -> &'static str;
    /// Size by designation (case-insensitive, `M6`, `m6`, `M6x1`).
    fn size(&self, name: &str) -> Option<&'static ThreadSize> {
        let n = name.trim().to_ascii_uppercase().replace(',', ".");
        let base = n.split(['X', '×']).next().unwrap_or(&n).trim().to_string();
        self.sizes()
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(&base))
    }
    /// Designation on drawings.
    fn designation(&self, s: &ThreadSize, class: &str, hand: Hand) -> String;
    /// Thread form of the family.
    fn form(&self) -> ThreadForm;
    /// Revision of the table, for [`TableRef`].
    fn table_revision(&self) -> &'static str;
}

/// ISO general-purpose metric screw threads, coarse pitch series.
///
/// Diameters and pitches: ISO 261 / ISO 262 (first and second choice sizes M2 to
/// M24). Tap drill diameters: ISO 2306 / DIN 336 recommended values (≈ d − P, giving
/// about 77 % thread engagement). Tolerance class of internal threads: `6H` (ISO 965-1,
/// medium fit), not written in the designation per ISO 965-1 when it is `6H`/`6g`
/// with medium engagement — we still record it.
#[derive(Debug, Clone, Copy, Default)]
pub struct IsoMetricCoarse;

/// ISO 261 / ISO 262 coarse series with ISO 2306 tap drills.
pub const ISO_METRIC_COARSE: &[ThreadSize] = &[
    ThreadSize {
        name: "M2",
        diameter: 2.0,
        pitch: 0.4,
        tap_drill: 1.6,
    },
    ThreadSize {
        name: "M2.5",
        diameter: 2.5,
        pitch: 0.45,
        tap_drill: 2.05,
    },
    ThreadSize {
        name: "M3",
        diameter: 3.0,
        pitch: 0.5,
        tap_drill: 2.5,
    },
    ThreadSize {
        name: "M4",
        diameter: 4.0,
        pitch: 0.7,
        tap_drill: 3.3,
    },
    ThreadSize {
        name: "M5",
        diameter: 5.0,
        pitch: 0.8,
        tap_drill: 4.2,
    },
    ThreadSize {
        name: "M6",
        diameter: 6.0,
        pitch: 1.0,
        tap_drill: 5.0,
    },
    ThreadSize {
        name: "M8",
        diameter: 8.0,
        pitch: 1.25,
        tap_drill: 6.8,
    },
    ThreadSize {
        name: "M10",
        diameter: 10.0,
        pitch: 1.5,
        tap_drill: 8.5,
    },
    ThreadSize {
        name: "M12",
        diameter: 12.0,
        pitch: 1.75,
        tap_drill: 10.2,
    },
    ThreadSize {
        name: "M14",
        diameter: 14.0,
        pitch: 2.0,
        tap_drill: 12.0,
    },
    ThreadSize {
        name: "M16",
        diameter: 16.0,
        pitch: 2.0,
        tap_drill: 14.0,
    },
    ThreadSize {
        name: "M18",
        diameter: 18.0,
        pitch: 2.5,
        tap_drill: 15.5,
    },
    ThreadSize {
        name: "M20",
        diameter: 20.0,
        pitch: 2.5,
        tap_drill: 17.5,
    },
    ThreadSize {
        name: "M22",
        diameter: 22.0,
        pitch: 2.5,
        tap_drill: 19.5,
    },
    ThreadSize {
        name: "M24",
        diameter: 24.0,
        pitch: 3.0,
        tap_drill: 21.0,
    },
];

impl ThreadStandard for IsoMetricCoarse {
    fn standard(&self) -> &'static str {
        "ISO 261"
    }

    fn family(&self) -> &'static str {
        "metric-coarse"
    }

    fn sizes(&self) -> &'static [ThreadSize] {
        ISO_METRIC_COARSE
    }

    fn internal_class(&self) -> &'static str {
        "6H"
    }

    fn form(&self) -> ThreadForm {
        ThreadForm {
            angle_deg: 60.0,
            profile: "ISO 68-1".into(),
        }
    }

    fn table_revision(&self) -> &'static str {
        "1"
    }

    fn designation(&self, s: &ThreadSize, class: &str, hand: Hand) -> String {
        // ISO 965-1 : M6x1-6H ; pas gros souvent omis, écrit ici pour être explicite.
        let mut d = format!("{}x{}-{class}", s.name, fmt_num(s.pitch));
        if hand == Hand::Left {
            d.push_str("-LH");
        }
        d
    }
}

fn fmt_num(v: f64) -> String {
    let t = format!("{v:.3}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Thread standards available for tapped holes, by family identifier.
pub fn standards() -> &'static [&'static dyn ThreadStandard] {
    &[&IsoMetricCoarse]
}

/// Finds a size in the available standards (`M6`…).
pub fn find_size(name: &str) -> Option<(&'static dyn ThreadStandard, &'static ThreadSize)> {
    standards()
        .iter()
        .find_map(|st| st.size(name).map(|s| (*st, s)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_coarse_table_is_consistent() {
        for s in ISO_METRIC_COARSE {
            // Tap drill ≈ d − P (ISO 2306), within 0.05 mm.
            assert!(
                (s.tap_drill - (s.diameter - s.pitch)).abs() <= 0.05 + 1e-9,
                "{}",
                s.name
            );
            assert_eq!(s.name, format!("M{}", fmt_num(s.diameter)));
        }
        let (st, m6) = find_size("m6x1").expect("M6");
        assert_eq!((m6.diameter, m6.pitch, m6.tap_drill), (6.0, 1.0, 5.0));
        assert_eq!(st.designation(m6, "6H", Hand::Right), "M6x1-6H");
        assert_eq!(
            st.designation(st.size("M2.5").expect("M2.5"), "6H", Hand::Left),
            "M2.5x0.45-6H-LH"
        );
        assert!(find_size("M7").is_none());
    }
}
