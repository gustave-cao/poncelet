//! Thread families, table metadata (status, revision, sources) and basic profiles.
//!
//! Conception (français) : chaque famille est une table **constituée par nos soins**
//! (doc 05 §3) : seules les valeurs nécessaires sont saisies (diamètre nominal, pas,
//! quelques tolérances non reproductibles par formule) ; tout ce qui se déduit du profil
//! de base est **calculé** ([`Form`]). Chaque table porte une révision, un statut
//! (`brouillon`, `recoupé`, `revu`, `validé physiquement`), `ai_assisted = true` et ses
//! sources publiques avec date de consultation ; chaque ligne cite les sources qui la
//! confirment. Les lignes relues par un humain ([`REVIEWED_ROWS`], relecture du
//! 2026-11-26) passent au statut `revu`. Voir `PROVENANCE.md` à côté de ce fichier.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Review status of a table or of a row.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
pub enum Status {
    /// Draft: a single source, or values not cross-checked.
    #[serde(rename = "brouillon")]
    Draft,
    /// Cross-checked between at least two independent public sources.
    #[serde(rename = "recoupé")]
    CrossChecked,
    /// Reviewed by a human against the standard.
    #[serde(rename = "revu")]
    Reviewed,
    /// Validated physically (gauges, parts).
    #[serde(rename = "validé physiquement")]
    PhysicallyValidated,
}

impl Status {
    /// Text form (`brouillon`, `recoupé`, `revu`, `validé physiquement`).
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Draft => "brouillon",
            Status::CrossChecked => "recoupé",
            Status::Reviewed => "revu",
            Status::PhysicallyValidated => "validé physiquement",
        }
    }
}

impl std::fmt::Display for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A public source a table row was checked against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Source {
    /// Short identifier cited by the rows, e.g. `wiki-npt`.
    pub id: &'static str,
    /// Title of the page.
    pub title: &'static str,
    /// Citable URL.
    pub url: &'static str,
    /// Consultation date (ISO 8601).
    pub consulted: &'static str,
}

/// Consultation date of every source of revision 1 of the tables.
pub(crate) const CONSULTED: &str = "2026-10-22";

/// Consultation date of the sources added by the AI-assisted, sourced verification of
/// 2026-11-18 (not a human review: see `PROVENANCE.md`).
pub(crate) const CONSULTED_VERIFICATION: &str = "2026-11-18";

/// Date of the human review: the user validated the results of the verification sheet of
/// 2026-11-18 (`resultats-verification-2026-11-18`, outside the repository).
pub const REVIEWED_ON: &str = "2026-11-26";

/// Rows reviewed by a human (status [`Status::Reviewed`]), by
/// [`crate::threads::ThreadSpec::row_name`]: exactly the rows of the verification sheet
/// validated on [`REVIEWED_ON`]. Every other row keeps its status (`recoupé` or
/// `brouillon`): the sheet only sampled the cross-checked rows.
///
/// Conception (français) : la fiche couvrait les lignes en brouillon (UN, ISO 7), un
/// échantillon des lignes recoupées par famille et quelques coniques ; une ligne absente
/// de la fiche n'est pas `revu`, même si sa famille a été échantillonnée.
pub const REVIEWED_ROWS: &[&str] = &[
    // 2.1 — UNC / UNF / UNEF en brouillon.
    "#12-24 UNC",
    "2-4.5 UNC",
    "2-1/4-4.5 UNC",
    "2-1/2-4 UNC",
    "2-3/4-4 UNC",
    "3-4 UNC",
    "3-1/4-4 UNC",
    "3-1/2-4 UNC",
    "3-3/4-4 UNC",
    "4-4 UNC",
    "#12-28 UNF",
    "#12-32 UNEF",
    "1/4-32 UNEF",
    "5/16-32 UNEF",
    "3/8-32 UNEF",
    "7/16-28 UNEF",
    "1/2-28 UNEF",
    "9/16-24 UNEF",
    "5/8-24 UNEF",
    "11/16-24 UNEF",
    "3/4-20 UNEF",
    "13/16-20 UNEF",
    "7/8-20 UNEF",
    "15/16-20 UNEF",
    "1-20 UNEF",
    "1-1/16-18 UNEF",
    "1-1/8-18 UNEF",
    "1-3/16-18 UNEF",
    "1-1/4-18 UNEF",
    "1-5/16-18 UNEF",
    "1-3/8-18 UNEF",
    "1-7/16-18 UNEF",
    "1-1/2-18 UNEF",
    "1-9/16-18 UNEF",
    "1-5/8-18 UNEF",
    "1-11/16-18 UNEF",
    // 2.2 — R / Rc / Rp en brouillon.
    "R 1/16",
    "Rc 1/16",
    "Rp 1/16",
    "Rp 1/8",
    "Rp 1/4",
    "Rp 3/8",
    "Rp 1/2",
    "Rp 3/4",
    "Rp 1",
    "Rp 1 1/4",
    "Rp 1 1/2",
    "Rp 2",
    "Rp 2 1/2",
    "Rp 3",
    "Rp 4",
    "Rp 5",
    "Rp 6",
    // 2.3 — échantillon des lignes recoupées.
    "M3x0.5",
    "M6x1",
    "M8x1.25",
    "M10x1.5",
    "M12x1.75",
    "M20x2.5",
    "M10x1.25",
    "M12x1.5",
    "M20x1.5",
    "1/4-20 UNC",
    "1/2-13 UNC",
    "1/4-28 UNF",
    "3/8-24 UNF",
    "G 1/4",
    "G 1/2",
    "G 1",
    // 2.3 — filetages coniques.
    "R 1/2",
    "R 1",
    "Rc 1/2",
    "1/2-14 NPT",
    "1-11.5 NPT",
];

/// Whether a row (by name) was reviewed by a human ([`REVIEWED_ROWS`]).
pub fn reviewed(row_name: &str) -> bool {
    REVIEWED_ROWS.contains(&row_name)
}

macro_rules! source {
    ($id:literal, $title:literal, $url:literal) => {
        source!($id, $title, $url, CONSULTED)
    };
    ($id:literal, $title:literal, $url:literal, $date:expr) => {
        Source {
            id: $id,
            title: $title,
            url: $url,
            consulted: $date,
        }
    };
}

/// Every source cited by the thread tables.
pub const SOURCES: &[Source] = &[
    source!(
        "wiki-iso",
        "Wikipedia (en), ISO metric screw thread",
        "https://en.wikipedia.org/wiki/ISO_metric_screw_thread"
    ),
    source!(
        "feu-965",
        "fasteners.eu, ISO 965-2 limits of sizes",
        "https://www.fasteners.eu/tech-info/ISO/965-2/"
    ),
    source!(
        "ee-metric",
        "Engineers Edge, metric external / internal thread sizes (ASME B1.13M)",
        "https://www.engineersedge.com/hardware/metric-external-thread-sizes1.htm"
    ),
    source!(
        "ames-metric",
        "AMES, external / internal metric thread dimensions chart",
        "https://www.amesweb.info/Screws/External-Metric-Thread-Dimensions-Chart.aspx"
    ),
    source!(
        "etb-metric",
        "Engineering ToolBox, metric threads (pitches, tap drills)",
        "https://www.engineeringtoolbox.com/metric-threads-d_777.html"
    ),
    source!(
        "gn",
        "gewinde-normen.de, thread standards (basic data)",
        "https://www.gewinde-normen.de/en/index.html"
    ),
    source!(
        "wiki-uts",
        "Wikipedia (en), Unified Thread Standard",
        "https://en.wikipedia.org/wiki/Unified_Thread_Standard"
    ),
    source!(
        "af-2a",
        "American Fastener, screws and bolts class 2A limits (PDF)",
        "https://www.americanfastener.com/wp-content/uploads/2020/03/CAP-SCREWS-Screws-Bolts-Class-2A.pdf"
    ),
    source!(
        "af-2b",
        "American Fastener, nuts / internal threads class 2B limits (PDF)",
        "https://www.americanfastener.com/wp-content/uploads/2020/06/NUTS-INTERNAL-THREADS-%E2%80%93-CLASS-2B-AMERICAN-FASTENER.pdf"
    ),
    source!(
        "ee-un",
        "Engineers Edge, screw threads chart (UN 2A/3A, 2B/3B)",
        "https://www.engineersedge.com/screw_threads_chart.htm"
    ),
    source!(
        "md-un",
        "Machining Doctor, unified inch thread charts",
        "https://www.machiningdoctor.com/charts/unified-inch-threads-charts/"
    ),
    source!(
        "ames-un",
        "AMES, thread pitch chart UNC / UNF / UNEF / UN (sizes of the UNEF series)",
        "https://amesweb.info/Screws/Tables/Thread-Pitch-Chart-UNC-UNF-UNEF-UN.aspx",
        CONSULTED_VERIFICATION
    ),
    source!(
        "mh-un",
        "Machinery's Handbook (online viewer), Unified thread limits, pages 541, 546 and 557",
        "https://online.flippingbook.com/view/954046886/546",
        CONSULTED_VERIFICATION
    ),
    source!(
        "ames-g",
        "AMES, BSPP (ISO 228-1) thread chart and calculator",
        "https://amesweb.info/Screws/bspp-thread-chart-calculator.aspx"
    ),
    source!(
        "md-g",
        "Machining Doctor, BSPP thread data (G sizes)",
        "https://www.machiningdoctor.com/threadinfo-bspp/?tid=4704"
    ),
    source!(
        "wiki-bsp",
        "Wikipedia (en), British standard pipe thread",
        "https://en.wikipedia.org/wiki/British_standard_pipe_thread"
    ),
    source!(
        "etb-g",
        "Engineering ToolBox, ISO 228 pipe threads",
        "https://www.engineeringtoolbox.com/iso-228-pipe-threads-d_2037.html"
    ),
    source!(
        "ames-r",
        "AMES, BSPT (ISO 7-1) thread chart and calculator",
        "https://amesweb.info/Screws/bspt-thread-chart-calculator.aspx"
    ),
    source!(
        "md-r",
        "Machining Doctor, BSPT thread data (R / Rc sizes)",
        "https://www.machiningdoctor.com/threadinfo-bspt?tid=4504"
    ),
    source!(
        "iso7-1",
        "ISO 7-1:1994, public sample of the standard (gauge lengths and tolerances)",
        "https://cdn.standards.iteh.ai/samples/20819/7860e4c71b9647f68baf76cd62d6e320/ISO-7-1-1994.pdf",
        CONSULTED_VERIFICATION
    ),
    source!(
        "wiki-npt",
        "Wikipedia (en), National pipe thread",
        "https://en.wikipedia.org/wiki/National_pipe_thread"
    ),
    source!(
        "ames-npt",
        "AMES, NPT thread chart and calculator",
        "https://amesweb.info/Screws/NPT-Thread-Chart.aspx"
    ),
    source!(
        "etb-npt",
        "Engineering ToolBox, NPT national pipe taper threads",
        "https://www.engineeringtoolbox.com/npt-national-pipe-taper-threads-d_750.html"
    ),
    source!(
        "md-npt",
        "Machining Doctor, NPT thread data",
        "https://www.machiningdoctor.com/threadinfo-npt?tid=4004"
    ),
    source!(
        "ee-npt",
        "Engineers Edge, taper pipe threads (NPT, ASME B1.20.1)",
        "https://engineersedge.com/hardware/taper-pipe-threads.htm",
        CONSULTED_VERIFICATION
    ),
];

/// Source by identifier.
pub fn source(id: &str) -> Option<&'static Source> {
    SOURCES.iter().find(|s| s.id == id)
}

/// Basic thread profile of a family (everything derived from it is computed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    /// 60° symmetrical profile of ISO 68-1 (ISO metric) and ASME B1.1 (Unified):
    /// `H = 0.866025 P`, pitch diameter `d − 0.649519 P`, minor `d − 1.082532 P`.
    Iso60,
    /// 55° Whitworth profile with rounded crests and roots (ISO 228-1, ISO 7-1):
    /// `H = 0.960491 P`, `h = 0.640327 P`, `r = 0.137329 P`.
    Whitworth55,
    /// 60° NPT profile (ASME B1.20.1): flat crests and roots, `h = 0.8 P`, on a
    /// 1:16 taper with the bisector perpendicular to the axis.
    Npt60,
}

impl Form {
    /// Included flank angle (degrees).
    pub fn angle_deg(self) -> f64 {
        match self {
            Form::Iso60 | Form::Npt60 => 60.0,
            Form::Whitworth55 => 55.0,
        }
    }

    /// Height of the fundamental triangle `H` for pitch `p`.
    pub fn sharp_height(self, p: f64) -> f64 {
        let half = (0.5 * self.angle_deg()).to_radians();
        0.5 * p / half.tan()
    }

    /// Difference between the major and the pitch diameter (`2 × 3H/8` for the 60°
    /// forms, `h` for Whitworth).
    pub fn major_to_pitch(self, p: f64) -> f64 {
        match self {
            // 2 · (3/8) · H = 0.649519 P
            Form::Iso60 => 0.75 * self.sharp_height(p),
            // h = 2H/3 ; pitch line at mid-height.
            Form::Whitworth55 => (2.0 / 3.0) * self.sharp_height(p),
            // h = 0.8 P, pitch line at mid-height.
            Form::Npt60 => 0.8 * p,
        }
    }

    /// Difference between the major and the (basic) minor diameter.
    pub fn major_to_minor(self, p: f64) -> f64 {
        match self {
            // 2 · (5/8) · H = 1.082532 P
            Form::Iso60 => 1.25 * self.sharp_height(p),
            Form::Whitworth55 => 2.0 * (2.0 / 3.0) * self.sharp_height(p),
            Form::Npt60 => 1.6 * p,
        }
    }

    /// Crest / root radius of the Whitworth form (`0.137329 P`), 0 otherwise.
    pub fn round_radius(self, p: f64) -> f64 {
        match self {
            Form::Whitworth55 => 0.137_329 * p,
            _ => 0.0,
        }
    }

    /// Name of the basic profile.
    pub fn profile_name(self) -> &'static str {
        match self {
            Form::Iso60 => "ISO 68-1 (60°)",
            Form::Whitworth55 => "Whitworth 55° (ISO 228-1 / ISO 7-1)",
            Form::Npt60 => "NPT 60° (ASME B1.20.1)",
        }
    }
}

/// A thread family (one table each).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Family {
    /// ISO metric, coarse pitch (ISO 261 / 262, tolerances ISO 965-1).
    MetricCoarse,
    /// ISO metric, fine pitch.
    MetricFine,
    /// Unified coarse (ASME B1.1).
    Unc,
    /// Unified fine.
    Unf,
    /// Unified extra fine.
    Unef,
    /// Parallel pipe thread, not pressure-tight on the threads (ISO 228-1).
    G,
    /// Taper external pipe thread, pressure-tight (ISO 7-1).
    R,
    /// Taper internal pipe thread (ISO 7-1).
    Rc,
    /// Parallel internal pipe thread, pressure-tight with `R` (ISO 7-1).
    Rp,
    /// American national pipe taper thread (ASME B1.20.1).
    Npt,
    /// Custom thread: diameter, pitch, flank angle, taper and depth chosen by the user
    /// (no table, no normative check; see [`crate::threads::custom`]). Not in
    /// [`FAMILIES`].
    Custom,
}

/// Every family, in table order.
pub const FAMILIES: &[Family] = &[
    Family::MetricCoarse,
    Family::MetricFine,
    Family::Unc,
    Family::Unf,
    Family::Unef,
    Family::G,
    Family::R,
    Family::Rc,
    Family::Rp,
    Family::Npt,
];

/// Metadata of a family table.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, JsonSchema)]
pub struct TableInfo {
    /// Revision (incremented on every value change).
    pub revision: u32,
    /// Lowest status of the table (rows may be better or flagged individually).
    pub status: Status,
    /// Compiled with the help of an AI agent (stays true after a human review: it records
    /// how the table was made, the review shows in [`TableInfo::status`] and the rows).
    pub ai_assisted: bool,
    /// Sources cited by the rows.
    pub sources: &'static [&'static str],
}

impl Family {
    /// Identifier, e.g. `metric-coarse`.
    pub fn id(self) -> &'static str {
        match self {
            Family::MetricCoarse => "metric-coarse",
            Family::MetricFine => "metric-fine",
            Family::Unc => "unc",
            Family::Unf => "unf",
            Family::Unef => "unef",
            Family::G => "g",
            Family::R => "r",
            Family::Rc => "rc",
            Family::Rp => "rp",
            Family::Npt => "npt",
            Family::Custom => "custom",
        }
    }

    /// Family by identifier or common name (case-insensitive): `metric-coarse`,
    /// `UNC`, `G`, `BSPP`, `Rc`, `NPT`, JIS / GB aliases…
    pub fn parse(text: &str) -> Option<Family> {
        let t = text.trim().to_ascii_lowercase().replace(['_', ' '], "-");
        Some(match t.as_str() {
            "metric-coarse" | "metric" | "m" | "iso" | "iso-metric" | "iso-261" => {
                Family::MetricCoarse
            }
            "metric-fine" | "mf" | "iso-metric-fine" => Family::MetricFine,
            "unc" => Family::Unc,
            "unf" => Family::Unf,
            "unef" => Family::Unef,
            "g" | "bspp" | "iso-228" | "pf" | "jis-pf" | "gb/t-7307" => Family::G,
            "r" | "r1" | "r2" | "bspt" | "pt" | "jis-pt" | "iso-7" => Family::R,
            "rc" => Family::Rc,
            "rp" | "ps" | "jis-ps" => Family::Rp,
            "npt" | "nptf" => Family::Npt,
            "custom" | "special" | "personnalise" | "personnalisé" => Family::Custom,
            _ => return None,
        })
    }

    /// Standards of the family.
    pub fn standard(self) -> &'static str {
        match self {
            Family::MetricCoarse | Family::MetricFine => "ISO 261 / ISO 262 / ISO 965-1",
            Family::Unc | Family::Unf | Family::Unef => "ASME B1.1",
            Family::G => "ISO 228-1",
            Family::R | Family::Rc | Family::Rp => "ISO 7-1",
            Family::Npt => "ASME B1.20.1",
            Family::Custom => "custom (no standard)",
        }
    }

    /// Human name.
    pub fn title(self) -> &'static str {
        match self {
            Family::MetricCoarse => "ISO metric, coarse pitch",
            Family::MetricFine => "ISO metric, fine pitch",
            Family::Unc => "Unified coarse (UNC)",
            Family::Unf => "Unified fine (UNF)",
            Family::Unef => "Unified extra fine (UNEF)",
            Family::G => "Parallel pipe thread G (ISO 228-1)",
            Family::R => "Taper external pipe thread R (ISO 7-1)",
            Family::Rc => "Taper internal pipe thread Rc (ISO 7-1)",
            Family::Rp => "Parallel internal pipe thread Rp (ISO 7-1)",
            Family::Npt => "American pipe taper thread NPT",
            Family::Custom => "Custom thread",
        }
    }

    /// Other names of the family (JIS, GB, trade names): informative only, the
    /// dimensions are those of the international standard.
    pub fn aliases(self) -> &'static [&'static str] {
        match self {
            Family::MetricCoarse | Family::MetricFine => &["JIS B 0205", "GB/T 193 / GB/T 196"],
            Family::Unc | Family::Unf | Family::Unef => &["UTS", "JIS B 0206 / B 0208"],
            Family::G => &["BSPP", "JIS B 0202 (G, formerly PF)", "GB/T 7307"],
            Family::R => &[
                "BSPT",
                "R1 (with Rp) / R2 (with Rc), EN 10226",
                "JIS B 0203 (R, formerly PT)",
                "GB/T 7306.1 / 7306.2",
            ],
            Family::Rc => &["JIS B 0203 (Rc, formerly PT)", "GB/T 7306.2"],
            Family::Rp => &["JIS B 0203 (Rp, formerly PS)", "GB/T 7306.1"],
            Family::Npt => &["GB/T 12716 (NPT)", "JIS B 0203 does not cover NPT"],
            Family::Custom => &[],
        }
    }

    /// Basic profile (a custom thread has its own flank angle and depth: use the
    /// methods of [`crate::threads::ThreadSpec`], which follow it).
    pub fn form(self) -> Form {
        match self {
            Family::MetricCoarse
            | Family::MetricFine
            | Family::Unc
            | Family::Unf
            | Family::Unef
            | Family::Custom => Form::Iso60,
            Family::G | Family::R | Family::Rc | Family::Rp => Form::Whitworth55,
            Family::Npt => Form::Npt60,
        }
    }

    /// `true` for tapered (1:16) families (a custom thread may be tapered on its own:
    /// see `ThreadSpec::taper`).
    pub fn tapered(self) -> bool {
        matches!(self, Family::R | Family::Rc | Family::Npt)
    }

    /// `true` for families specified in threads per inch.
    pub fn inch(self) -> bool {
        !matches!(
            self,
            Family::MetricCoarse | Family::MetricFine | Family::Custom
        )
    }

    /// Whether the family exists as an internal (`true`) / external (`false`) thread.
    pub fn allows(self, internal: bool) -> bool {
        match self {
            Family::R => !internal,
            Family::Rc | Family::Rp => internal,
            _ => true,
        }
    }

    /// Default tolerance class for an internal / external thread (empty: the family
    /// has no class).
    pub fn default_class(self, internal: bool) -> &'static str {
        match (self, internal) {
            (Family::MetricCoarse | Family::MetricFine, true) => "6H",
            (Family::MetricCoarse | Family::MetricFine, false) => "6g",
            (Family::Unc | Family::Unf | Family::Unef, true) => "2B",
            (Family::Unc | Family::Unf | Family::Unef, false) => "2A",
            (Family::G, false) => "A",
            _ => "",
        }
    }

    /// Supported tolerance classes.
    pub fn classes(self, internal: bool) -> &'static [&'static str] {
        match (self, internal) {
            (Family::MetricCoarse | Family::MetricFine, true) => &["6H"],
            (Family::MetricCoarse | Family::MetricFine, false) => &["6g"],
            (Family::Unc | Family::Unf | Family::Unef, true) => &["2B", "3B"],
            (Family::Unc | Family::Unf | Family::Unef, false) => &["2A", "3A"],
            (Family::G, false) => &["A", "B"],
            _ => &[""],
        }
    }

    /// Table metadata.
    pub fn table(self) -> TableInfo {
        match self {
            Family::MetricCoarse | Family::MetricFine => crate::threads::iso_metric::TABLE,
            Family::Unc | Family::Unf => crate::threads::unified::TABLE,
            Family::Unef => crate::threads::unified::UNEF_TABLE,
            Family::G => crate::threads::pipe::G_TABLE,
            Family::R | Family::Rc | Family::Rp => crate::threads::pipe::ISO7_TABLE,
            Family::Npt => crate::threads::npt::TABLE,
            Family::Custom => crate::threads::custom::TABLE,
        }
    }
}

impl std::fmt::Display for Family {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.id())
    }
}

/// Rounds half away from zero to `n` decimals (the rounding of the published tables).
pub(crate) fn round_to(x: f64, n: i32) -> f64 {
    let s = 10f64.powi(n);
    let v = (x * s + 0.5 + 1e-9).floor() / s;
    if v == 0.0 { 0.0 } else { v }
}
