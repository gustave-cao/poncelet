//! Thread standards, designations, limits and the thread attribute of faces.
//!
//! Conception (français) : un filetage est d'abord un **attribut structuré** d'une face
//! cylindrique ou conique ([`Thread`]) : désignation, famille, pas ou filets au pouce,
//! classe de tolérance, sens, nombre de filets, longueur, dégagement, conicité et plan
//! de jauge, référence de table pour la traçabilité. Il est posé par l'assistant de
//! perçage (taraudages) ou par la fonction `design.thread` (représentation cosmétique
//! par défaut, ou filet modélisé par balayage hélicoïdal), lu par les mises en plan
//! (ISO 6410) et par les vérifications (`design.thread.check`).
//!
//! Familles (une table chacune, voir [`family`] et `PROVENANCE.md`) : ISO métrique pas
//! gros et fins (ISO 261/262, tolérances 6H/6g d'ISO 965-1), Unified UNC/UNF/UNEF
//! (ASME B1.1, 2A/2B et 3A/3B), G (ISO 228-1, classes A/B), R/Rc/Rp (ISO 7-1, plan de
//! jauge, longueurs utiles), NPT (ASME B1.20.1, `E0`, `E1`, `L1`, `L2`, `L3`) ; noms
//! JIS / GB en alias. Tout ce qui découle du profil de base est **calculé**, jamais
//! saisi ; chaque table porte révision, statut et sources, et `ai_assisted = true` ; les
//! lignes relues par un humain ont le statut `revu` ([`REVIEWED_ROWS`]).
//! Les désignations suivent l'usage des normes : `M10x1.25-6g`, `1/4-20 UNC-2A`,
//! `G 1/2 A`, `Rc 1/2`, `1/2-14 NPT`.

pub mod check;
pub mod custom;
pub mod family;
pub mod geometry;
pub mod invariants;
pub(crate) mod iso_metric;
mod mating;
pub mod relief;
pub use mating::{MatingThread, mating_thread};
pub(crate) mod npt;
pub(crate) mod pipe;
pub mod suggest;
#[cfg(test)]
mod tests;
pub(crate) mod unified;

pub use check::{Pairing, PairingVerdict, ThreadIssue, check_thread, pairing};
pub use custom::{CustomInput, CustomLimits, CustomProfile, custom_spec};
pub use family::{
    FAMILIES, Family, Form, REVIEWED_ON, REVIEWED_ROWS, SOURCES, Source, Status, TableInfo,
    reviewed, source,
};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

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

impl Hand {
    /// Parses `right` / `RH` / `left` / `LH` (empty: right).
    pub fn parse(text: &str) -> Result<Hand, String> {
        match text.trim().to_ascii_lowercase().as_str() {
            "" | "right" | "rh" | "r" => Ok(Hand::Right),
            "left" | "lh" | "l" => Ok(Hand::Left),
            other => Err(format!("unknown hand `{other}` (right or left)")),
        }
    }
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

impl ThreadKind {
    /// `true` for an internal thread.
    pub fn is_internal(self) -> bool {
        self == ThreadKind::Internal
    }
}

/// How a thread is represented in the solid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Representation {
    /// Attribute only: the solid keeps its plain cylinder / cone (default).
    #[default]
    Cosmetic,
    /// Helical flanks modelled in the solid.
    Modeled,
}

/// Taper data of a tapered (conical) thread (ISO 7 R/Rc, NPT…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Taper {
    /// Taper on the diameter, e.g. `0.0625` for 1:16.
    pub ratio: f64,
    /// Distance from the start of the thread (face end) to the gauge plane (mm),
    /// along the thread.
    pub gauge_plane_mm: f64,
    /// Major diameter at the gauge plane (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gauge_diameter_mm: Option<f64>,
    /// Gauge length `L1` (NPT hand-tight engagement, ISO 7 gauge length) (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub l1_mm: Option<f64>,
    /// Wrench make-up length `L3` (NPT) / fitting allowance (ISO 7) (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub l3_mm: Option<f64>,
    /// Gauging tolerance on the gauge plane position (± mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gauge_tolerance_mm: Option<f64>,
}

/// Thread form, derived from the family (never typed by the user).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ThreadForm {
    /// Flank angle (degrees), e.g. 60 for ISO metric, 55 for Whitworth.
    pub angle_deg: f64,
    /// Basic profile, e.g. `ISO 68-1 (60°)`.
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
    /// Status of the row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
}

/// An interval of diameters (mm); `max` is infinite when unlimited.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Range {
    /// Lower limit.
    pub min: f64,
    /// Upper limit (`null` in JSON = unlimited).
    #[serde(deserialize_with = "max_or_infinity")]
    pub max: f64,
}

/// `null` (how serde_json writes an infinite float) reads back as unlimited.
fn max_or_infinity<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or(f64::INFINITY))
}

impl Range {
    /// `true` when `x` lies in the range (with a margin `tol`).
    pub fn contains(&self, x: f64, tol: f64) -> bool {
        x >= self.min - tol && x <= self.max + tol
    }
}

/// Limits of sizes of a thread for a class (mm).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Limits {
    /// Major diameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub major: Option<Range>,
    /// Pitch diameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch: Option<Range>,
    /// Minor diameter (internal threads).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minor: Option<Range>,
}

/// Taper data of a tapered row (mm).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, JsonSchema)]
pub struct TaperSpec {
    /// Taper on the diameter (1/16).
    pub ratio: f64,
    /// Gauge length (ISO 7 nominal gauge length, NPT `L1`): from the small end of the
    /// external thread to the gauge plane.
    pub gauge_length_mm: f64,
    /// Tolerance on the gauge length of an external thread (± mm).
    pub gauge_tolerance_mm: f64,
    /// Tolerance on the gauge plane position of an internal thread (± mm).
    pub internal_gauge_tolerance_mm: f64,
    /// Major diameter at the gauge plane.
    pub gauge_major_mm: f64,
    /// Pitch diameter at the gauge plane (NPT `E1`).
    pub gauge_pitch_mm: f64,
    /// Useful thread length for the nominal gauge length (ISO 7) / effective thread
    /// length `L2` (NPT).
    pub useful_length_mm: f64,
    /// Minimum useful thread length (ISO 7: for the minimum gauge length; NPT: `L2`).
    pub useful_length_min_mm: f64,
    /// Fitting allowance (ISO 7) / wrench make-up `L3` (NPT).
    pub wrench_mm: f64,
    /// Pitch diameter at the small end (NPT `E0`).
    pub small_end_pitch_mm: Option<f64>,
}

/// A row of a thread table, resolved (mm).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ThreadSpec {
    /// Family.
    pub family: Family,
    /// Size as written in designations (`M10`, `1/4`, `#10`, `1-1/2`).
    pub size: String,
    /// Basic major diameter: at the gauge plane for ISO 7 (R / Rc / Rp); for NPT, the
    /// outside diameter of the pipe (the major diameter at the gauge plane is
    /// [`TaperSpec::gauge_major_mm`], `E1 + 0.8 P`).
    pub major_mm: f64,
    /// Pitch.
    pub pitch_mm: f64,
    /// Threads per inch (inch families).
    pub tpi: Option<f64>,
    /// ISO metric: the pitch is the coarse one.
    pub coarse: bool,
    /// Usual drill diameter before tapping.
    pub tap_drill_mm: f64,
    /// How the tap drill was obtained (practice, not a standard value).
    pub tap_drill_practice: &'static str,
    /// Taper data (tapered families).
    pub taper: Option<TaperSpec>,
    /// Status of the row.
    pub status: Status,
    /// Sources confirming the row.
    pub sources: Vec<&'static str>,
    /// Remark (values not cross-checked…).
    pub note: &'static str,
    /// Profile of a custom thread (`None` for a table row).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom: Option<CustomProfile>,
}

impl ThreadSpec {
    /// Included flank angle (degrees): the family's, or the custom one.
    pub fn angle_deg(&self) -> f64 {
        self.custom
            .as_ref()
            .map_or_else(|| self.family.form().angle_deg(), |c| c.flank_angle_deg)
    }

    /// Difference between the major and the pitch diameter.
    pub fn major_to_pitch(&self) -> f64 {
        match &self.custom {
            // Ligne primitive aux 3/5 de la profondeur (comme 3H/8 sur 5H/8 en ISO).
            Some(c) => 1.2 * c.depth_mm,
            None => self.family.form().major_to_pitch(self.pitch_mm),
        }
    }

    /// Difference between the major and the basic minor diameter.
    pub fn major_to_minor(&self) -> f64 {
        match &self.custom {
            Some(c) => 2.0 * c.depth_mm,
            None => self.family.form().major_to_minor(self.pitch_mm),
        }
    }

    /// Basic pitch diameter.
    pub fn pitch_diameter_mm(&self) -> f64 {
        self.major_mm - self.major_to_pitch()
    }

    /// Basic minor diameter.
    pub fn minor_diameter_mm(&self) -> f64 {
        self.major_mm - self.major_to_minor()
    }

    /// Name of the basic profile (`ISO 68-1 (60°)`, `custom 55°, depth 0.6 mm`).
    pub fn profile_name(&self) -> String {
        match &self.custom {
            Some(c) => format!(
                "custom {}°, depth {} mm",
                fmt_num(c.flank_angle_deg),
                fmt_num(c.depth_mm)
            ),
            None => self.family.form().profile_name().to_string(),
        }
    }

    /// Unique row name: `M10x1.25`, `1/4-20 UNC`, `G 1/2`, `Rc 1/2`, `1/2-14 NPT`.
    pub fn row_name(&self) -> String {
        match self.family {
            Family::MetricCoarse | Family::MetricFine => {
                format!("{}x{}", self.size, fmt_num(self.pitch_mm))
            }
            Family::Unc | Family::Unf | Family::Unef => format!(
                "{}-{} {}",
                self.size,
                fmt_num(self.tpi.unwrap_or(0.0)),
                self.family.id().to_ascii_uppercase()
            ),
            Family::G => format!("G {}", pipe_size(&self.size)),
            Family::R => format!("R {}", pipe_size(&self.size)),
            Family::Rc => format!("Rc {}", pipe_size(&self.size)),
            Family::Rp => format!("Rp {}", pipe_size(&self.size)),
            Family::Npt => format!(
                "{}-{} NPT",
                pipe_size(&self.size),
                fmt_num(self.tpi.unwrap_or(0.0))
            ),
            Family::Custom => custom::row_name(self),
        }
    }

    /// Limits of sizes for `class` (empty class: the family default).
    pub fn limits(&self, internal: bool, class: &str) -> Result<Limits, String> {
        if !self.family.allows(internal) {
            return Err(format!(
                "{} is {} only",
                self.row_name(),
                if internal { "external" } else { "internal" }
            ));
        }
        let class = if class.trim().is_empty() {
            self.family.default_class(internal)
        } else {
            class
        };
        match self.family {
            Family::MetricCoarse | Family::MetricFine => iso_metric::limits(self, internal, class),
            Family::Unc | Family::Unf | Family::Unef => unified::limits(self, internal, class),
            Family::G | Family::Rp => pipe::limits(self, internal, class),
            Family::R | Family::Rc | Family::Npt => {
                Err("tapered thread: toleranced by the position of the gauge plane".into())
            }
            Family::Custom if self.taper.is_some() => {
                Err("tapered thread: toleranced by the position of the gauge plane".into())
            }
            Family::Custom => Ok(custom::limits(self, internal)),
        }
    }

    /// Designation as written on drawings.
    pub fn designation(&self, internal: bool, class: &str, hand: Hand, starts: u32) -> String {
        let lh = hand == Hand::Left;
        let class = class.trim();
        match self.family {
            Family::Custom => custom::designation(self, lh, starts),
            Family::MetricCoarse | Family::MetricFine => {
                // ISO 965-1 : M10x1.25-6g ; multi-filets : M16xPh3P1.5-6H.
                let mut d = if starts > 1 {
                    format!(
                        "{}xPh{}P{}",
                        self.size,
                        fmt_num(self.pitch_mm * f64::from(starts)),
                        fmt_num(self.pitch_mm)
                    )
                } else {
                    format!("{}x{}", self.size, fmt_num(self.pitch_mm))
                };
                if !class.is_empty() {
                    d.push('-');
                    d.push_str(class);
                }
                if lh {
                    d.push_str("-LH");
                }
                d
            }
            Family::Unc | Family::Unf | Family::Unef => {
                let mut d = self.row_name();
                if !class.is_empty() {
                    d.push('-');
                    d.push_str(&class.to_ascii_uppercase());
                }
                if lh {
                    d.push_str("-LH");
                }
                if starts > 1 {
                    d.push_str(&format!(" ({starts} STARTS)"));
                }
                d
            }
            Family::Npt => {
                let mut d = self.row_name();
                if lh {
                    d.push_str("-LH");
                }
                if starts > 1 {
                    d.push_str(&format!(" ({starts} STARTS)"));
                }
                d
            }
            Family::G | Family::R | Family::Rc | Family::Rp => {
                let mut d = self.row_name();
                if self.family == Family::G && !internal && !class.is_empty() {
                    d.push(' ');
                    d.push_str(&class.to_ascii_uppercase());
                }
                if lh {
                    d.push_str(" LH");
                }
                if starts > 1 {
                    d.push_str(&format!(" ({starts} starts)"));
                }
                d
            }
        }
    }
}

/// Pipe sizes are written with a space (`1 1/2`), table keys with a dash (`1-1/2`).
fn pipe_size(size: &str) -> String {
    size.replace('-', " ")
}

/// Shortest decimal text of a value (3 decimals at most).
pub(crate) fn fmt_num(v: f64) -> String {
    let t = format!("{v:.4}");
    let t = t.trim_end_matches('0').trim_end_matches('.').to_string();
    if t == "-0" { "0".into() } else { t }
}

/// Drill in the middle of a minor diameter zone, rounded to 0.1 mm (down, or up when
/// rounding down leaves the zone).
pub(crate) fn zone_drill(min: f64, max: f64) -> f64 {
    let mid = 0.5 * (min + max);
    let down = (mid * 10.0 + 1e-9).floor() / 10.0;
    if down >= min - 1e-9 {
        family::round_to(down, 1)
    } else {
        family::round_to((mid * 10.0 - 1e-9).ceil() / 10.0, 1)
    }
}

/// Every row of every table (computed once).
pub fn all_specs() -> &'static [ThreadSpec] {
    static ALL: OnceLock<Vec<ThreadSpec>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut v = iso_metric::specs();
        v.extend(unified::specs());
        v.extend(pipe::g_specs());
        v.extend(pipe::iso7_specs());
        v.extend(npt::specs());
        // Relecture humaine (family::REVIEWED_ROWS) : statut `revu`.
        for s in &mut v {
            if family::reviewed(&s.row_name()) {
                s.status = Status::Reviewed;
            }
        }
        v
    })
}

/// Rows of one family.
pub fn specs(family: Family) -> impl Iterator<Item = &'static ThreadSpec> {
    all_specs().iter().filter(move |s| s.family == family)
}

/// Normalises a size key: `1 1/2` → `1-1/2`, `No. 10` → `#10`.
fn size_key(text: &str) -> String {
    let t = text.trim().trim_end_matches('"').trim();
    let (numbered, t) = match t
        .strip_prefix("No.")
        .or_else(|| t.strip_prefix("no."))
        .or_else(|| t.strip_prefix("NO."))
    {
        Some(r) => (true, r.trim()),
        None => (false, t),
    };
    let joined = t
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .replace('+', "-");
    if numbered && !joined.starts_with('#') {
        format!("#{joined}")
    } else {
        joined
    }
}

/// Row of `family` with this size; `pitch` (mm) or `tpi` select among several rows
/// (fine metric pitches, numbered vs whole-inch Unified sizes).
pub fn lookup(
    family: Family,
    size: &str,
    pitch_mm: Option<f64>,
    tpi: Option<f64>,
) -> Result<&'static ThreadSpec, String> {
    let fam = match family {
        Family::MetricCoarse | Family::MetricFine => {
            let d: f64 = size
                .trim()
                .trim_start_matches(['M', 'm'])
                .replace(',', ".")
                .trim()
                .parse()
                .map_err(|_| format!("`{size}` is not an ISO metric size (e.g. `M10`)"))?;
            let p = match pitch_mm {
                Some(p) => p,
                None if family == Family::MetricFine => {
                    return Err(format!("give the pitch of the fine thread M{}", fmt_num(d)));
                }
                None => iso_metric::coarse_pitch(d).ok_or_else(|| {
                    format!(
                        "M{} has no coarse pitch in these tables (sizes: {})",
                        fmt_num(d),
                        names(Family::MetricCoarse)
                    )
                })?,
            };
            return all_specs()
                .iter()
                .find(|s| {
                    matches!(s.family, Family::MetricCoarse | Family::MetricFine)
                        && (s.major_mm - d).abs() < 1e-9
                        && (s.pitch_mm - p).abs() < 1e-9
                })
                .ok_or_else(|| {
                    let pitches: Vec<String> = all_specs()
                        .iter()
                        .filter(|s| {
                            matches!(s.family, Family::MetricCoarse | Family::MetricFine)
                                && (s.major_mm - d).abs() < 1e-9
                        })
                        .map(|s| fmt_num(s.pitch_mm))
                        .collect();
                    if pitches.is_empty() {
                        format!(
                            "M{} is not in the ISO metric tables (coarse sizes: {})",
                            fmt_num(d),
                            names(Family::MetricCoarse)
                        )
                    } else {
                        format!(
                            "M{}x{} is not in the tables (pitches available: {})",
                            fmt_num(d),
                            fmt_num(p),
                            pitches.join(", ")
                        )
                    }
                });
        }
        f => f,
    };
    let key = size_key(size);
    let select = |k: &str| -> Vec<&'static ThreadSpec> {
        specs(fam)
            .filter(|s| s.size == k)
            .filter(|s| tpi.is_none_or(|n| s.tpi.is_some_and(|t| (t - n).abs() < 1e-6)))
            .filter(|s| pitch_mm.is_none_or(|p| (s.pitch_mm - p).abs() < 1e-3))
            .collect()
    };
    // Taille Unified sans `#` : `10-24` est la taille n° 10, `1-8` la taille 1 pouce ;
    // avec le nombre de filets au pouce, la taille numérotée est essayée d'abord, sans
    // lui, la taille entière.
    let numbered = format!("#{key}");
    let unified = matches!(fam, Family::Unc | Family::Unf | Family::Unef);
    let order: Vec<&str> = if !unified || key.starts_with('#') || key.contains('/') {
        vec![&key]
    } else if tpi.is_some() {
        vec![&numbered, &key]
    } else {
        vec![&key, &numbered]
    };
    let rows = order
        .iter()
        .map(|k| select(k))
        .find(|r| !r.is_empty())
        .unwrap_or_default();
    rows.first().copied().ok_or_else(|| {
        format!(
            "{} size `{size}`{} is not in the tables (sizes: {})",
            fam.title(),
            tpi.map(|t| format!(" with {} tpi", fmt_num(t)))
                .unwrap_or_default(),
            names(fam)
        )
    })
}

/// Comma-separated row names of a family.
pub fn names(family: Family) -> String {
    let v: Vec<String> = specs(family)
        .map(|s| match family {
            Family::MetricCoarse => s.size.clone(),
            _ => s.row_name(),
        })
        .collect();
    v.join(", ")
}

/// A parsed designation.
#[derive(Debug, Clone, PartialEq)]
pub struct Designation {
    /// Table row.
    pub spec: &'static ThreadSpec,
    /// Tolerance class written in the designation (empty when absent).
    pub class: String,
    /// Hand.
    pub hand: Hand,
    /// Number of starts.
    pub starts: u32,
}

/// One-sentence help on pipe threads, for the thread and hole dialogs (doc 17, E-60).
pub const PIPE_THREAD_HELP: &str = "R (external) is always tapered; an internal ISO 7 \
     thread is Rp, parallel (EN 10226-1, the default), or Rc, tapered; NPT is tapered \
     inside and out; G is parallel inside and out (not pressure-tight on the threads).";

/// Internal family used when a designation of an external-only ISO 7 thread (`R 1/2`,
/// `R1 1/2`, `R2 1/2`, `BSPT 1/2`, `PT 1/2`) is given for a tapped hole or an internal
/// thread: Rp (parallel, EN 10226-1) by default; Rc (tapered) when the designation
/// says taper on both sides (`R2`, EN 10226-2; `BSPT`, `PT`).
pub fn iso7_internal_family(text: &str) -> Family {
    let t = text.trim().to_ascii_uppercase();
    let tapered = t.starts_with("R2") || t.starts_with("BSPT") || t.starts_with("PT");
    if tapered { Family::Rc } else { Family::Rp }
}

/// Designation for an internal thread: as parsed, except an external-only ISO 7
/// designation, replaced by its internal counterpart ([`iso7_internal_family`], same
/// size and hand). The second value says what was substituted (`None` otherwise).
pub fn internal_designation(text: &str) -> Result<(Designation, Option<String>), String> {
    let d = parse_designation(text)?;
    if d.spec.family != Family::R {
        return Ok((d, None));
    }
    let fam = iso7_internal_family(text);
    let spec = lookup(fam, &d.spec.size, None, None)?;
    let note = format!(
        "`{}` is an external thread: the tapping is {} ({})",
        text.trim(),
        spec.row_name(),
        if fam == Family::Rp {
            "parallel, EN 10226-1, the default; give `Rc …` for a tapered one"
        } else {
            "tapered, as the designation says"
        }
    );
    Ok((
        Designation {
            spec,
            class: String::new(),
            hand: d.hand,
            starts: d.starts,
        },
        Some(note),
    ))
}

/// Parses a designation: `M10`, `M10x1.25-6g`, `M16xPh3P1.5-6H-LH`, `1/4-20 UNC-2A`,
/// `#10-32 UNF`, `G 1/2 A`, `G1/2`, `R 1/2`, `Rc 1 1/2`, `Rp 3/4`, `1/2-14 NPT`,
/// `NPT 1/2`, aliases `BSPP 1/2`, `BSPT 1/2`, `R1 1/2`, `PT 1/2`, `PS 1/2`, `PF 1/2`.
pub fn parse_designation(text: &str) -> Result<Designation, String> {
    let t = text.trim().replace('×', "x").replace(',', ".");
    if t.is_empty() {
        return Err("empty thread designation".into());
    }
    let bad = || {
        format!(
            "cannot read the thread designation `{text}` (examples: M10x1.25-6g, \
             1/4-20 UNC-2A, G 1/2 A, Rc 1/2, 1/2-14 NPT)"
        )
    };
    // ISO métrique.
    let mut chars = t.chars();
    if matches!(chars.next(), Some('M' | 'm')) && chars.next().is_some_and(|c| c.is_ascii_digit()) {
        let rest = &t[1..];
        let mut parts = rest.split('-');
        let head = parts.next().ok_or_else(bad)?.trim();
        let (d, pitch, starts) = match head.split_once(['x', 'X']) {
            None => (head, None, 1),
            Some((d, p)) => {
                let p = p.trim();
                if let Some(ph) = p.strip_prefix("Ph").or_else(|| p.strip_prefix("PH")) {
                    let (lead, pitch) = ph.split_once(['P', 'p']).ok_or_else(bad)?;
                    let lead: f64 = lead.trim().parse().map_err(|_| bad())?;
                    let pitch: f64 = pitch.trim().parse().map_err(|_| bad())?;
                    let n = lead / pitch;
                    if pitch <= 0.0 || (n - n.round()).abs() > 1e-6 || n < 1.0 {
                        return Err(format!(
                            "`{text}`: the lead Ph must be a whole multiple of the pitch P"
                        ));
                    }
                    (d, Some(pitch), n.round() as u32)
                } else {
                    (d, Some(p.parse::<f64>().map_err(|_| bad())?), 1)
                }
            }
        };
        let spec = lookup(Family::MetricCoarse, d, pitch, None)?;
        let (class, hand) = suffixes(parts, text)?;
        return Ok(Designation {
            spec,
            class,
            hand,
            starts,
        });
    }
    let upper = t.to_ascii_uppercase();
    // Unified et NPT : `<taille>-<n> <série>[-<classe>][-LH]`.
    for (kw, fam) in [
        ("UNEF", Family::Unef),
        ("UNC", Family::Unc),
        ("UNF", Family::Unf),
        ("NPTF", Family::Npt),
        ("NPT", Family::Npt),
    ] {
        if let Some(pos) = upper.find(kw) {
            let left = t[..pos].trim().trim_end_matches('-').trim();
            let right = t[pos + kw.len()..].trim();
            let (size, tpi) = if left.is_empty() {
                // `NPT 1/2` : taille après le mot-clé.
                let (sz, _) = right.split_once('-').unwrap_or((right, ""));
                (sz.trim().to_string(), None)
            } else {
                let (sz, n) = left.rsplit_once('-').ok_or_else(bad)?;
                let n: f64 = n.trim().parse().map_err(|_| bad())?;
                (sz.trim().to_string(), Some(n))
            };
            let spec = lookup(fam, &size, None, tpi)?;
            let tail = if left.is_empty() {
                right.split_once('-').map_or("", |x| x.1)
            } else {
                right
            };
            let (class, hand) = suffixes(tail.split('-'), text)?;
            if fam == Family::Npt && !class.is_empty() {
                return Err(format!("NPT threads have no tolerance class (`{text}`)"));
            }
            return Ok(Designation {
                spec,
                class,
                hand,
                starts: 1,
            });
        }
    }
    // Filetages gaz : `G 1/2 A`, `Rc 1/2`, `R1 1/2`, alias.
    let first_len = t
        .find(|c: char| c.is_ascii_digit() || c.is_whitespace())
        .unwrap_or(t.len());
    let (prefix, rest) = t.split_at(first_len);
    let fam = match prefix.trim().to_ascii_uppercase().as_str() {
        "G" | "BSPP" | "PF" => Family::G,
        "R" | "R1" | "R2" | "BSPT" | "PT" => Family::R,
        "RC" => Family::Rc,
        "RP" | "PS" => Family::Rp,
        _ => return Err(bad()),
    };
    // `R1 1/2` : le chiffre fait partie du préfixe seulement s'il est suivi d'un blanc.
    let (fam, rest) = if prefix.eq_ignore_ascii_case("R")
        && (rest.starts_with("1 ") || rest.starts_with("2 "))
        && rest[2..]
            .trim_start()
            .starts_with(|c: char| c.is_ascii_digit())
    {
        (Family::R, &rest[2..])
    } else {
        (fam, rest)
    };
    let mut tokens: Vec<&str> = rest.split_whitespace().collect();
    let mut hand = Hand::Right;
    let mut class = String::new();
    while let Some(last) = tokens.last() {
        let u = last.to_ascii_uppercase();
        if u == "LH" || u == "RH" {
            hand = Hand::parse(&u)?;
            tokens.pop();
        } else if (u == "A" || u == "B") && fam == Family::G {
            class = u;
            tokens.pop();
        } else {
            break;
        }
    }
    if tokens.is_empty() {
        return Err(bad());
    }
    let spec = lookup(fam, &tokens.join(" "), None, None)?;
    Ok(Designation {
        spec,
        class,
        hand,
        starts: 1,
    })
}

/// Class and hand suffixes (`6g`, `2A`, `LH`).
fn suffixes<'a>(
    parts: impl Iterator<Item = &'a str>,
    text: &str,
) -> Result<(String, Hand), String> {
    let mut class = String::new();
    let mut hand = Hand::Right;
    for p in parts {
        let p = p.trim();
        if p.is_empty() {
            continue;
        }
        let u = p.to_ascii_uppercase();
        if u == "LH" || u == "RH" {
            hand = Hand::parse(&u)?;
        } else if p.chars().next().is_some_and(|c| c.is_ascii_digit()) && class.is_empty() {
            class = p.to_string();
        } else {
            return Err(format!("`{text}`: unexpected `{p}` in the designation"));
        }
    }
    Ok((class, hand))
}

/// A cosmetic or modelled thread recorded on faces (tapped hole, `design.thread`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Thread {
    /// Standard of the series, e.g. `ISO 261 / ISO 262 / ISO 965-1`.
    pub standard: String,
    /// Family, e.g. `metric-coarse`.
    pub family: String,
    /// Designation as written on drawings, e.g. `M6x1-6H`.
    pub designation: String,
    /// Nominal size as text, e.g. `M6`, `1/4`, `#10`.
    pub size: String,
    /// Nominal (major) diameter (mm); at the gauge plane for tapered threads.
    pub nominal_diameter_mm: f64,
    /// Pitch (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch_mm: Option<f64>,
    /// Threads per inch (Unified, pipe threads).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tpi: Option<f64>,
    /// Tolerance class, e.g. `6H` (empty when the family has none).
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
    /// Thread length from its start (mm); `None` = whole face.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<f64>,
    /// Distance from the face end to the start of the thread (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_offset_mm: Option<f64>,
    /// Runout (incomplete thread) length (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runout_mm: Option<f64>,
    /// Drill diameter before tapping (mm).
    pub tap_drill_mm: f64,
    /// How the hole was prepared (tapped holes: straight drill or taper ream).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drill_practice: Option<String>,
    /// Tapered thread data (`None` for parallel threads).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taper: Option<Taper>,
    /// Limits of sizes of the class (mm), when the tables have them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<Limits>,
    /// Cosmetic (attribute only) or modelled.
    #[serde(default)]
    pub representation: Representation,
    /// Table row the data comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_ref: Option<TableRef>,
    /// Faces carrying the thread (persistent names).
    #[serde(default)]
    pub faces: Vec<String>,
    /// Profile of a custom thread (`family = "custom"`); absent for table rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<CustomProfile>,
}

fn one() -> u32 {
    1
}

impl Thread {
    /// Thread attribute of a table row.
    pub fn from_spec(
        spec: &ThreadSpec,
        kind: ThreadKind,
        class: &str,
        hand: Hand,
        starts: u32,
    ) -> Result<Thread, String> {
        let internal = kind.is_internal();
        if !spec.family.allows(internal) {
            return Err(format!(
                "{} is an {} thread only",
                spec.row_name(),
                if internal { "external" } else { "internal" }
            ));
        }
        let class = if class.trim().is_empty() {
            spec.family.default_class(internal).to_string()
        } else {
            class.trim().to_string()
        };
        let allowed = spec.family.classes(internal);
        if !allowed.iter().any(|c| c.eq_ignore_ascii_case(&class)) {
            return Err(format!(
                "tolerance class `{class}` is not available for {} {} threads (available: {})",
                if internal { "internal" } else { "external" },
                spec.family.title(),
                allowed
                    .iter()
                    .map(|c| if c.is_empty() { "none" } else { c })
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if starts == 0 {
            return Err("`starts` must be at least 1".into());
        }
        let table = spec.family.table();
        let custom = spec.family == Family::Custom;
        let taper = spec.taper.map(|t| Taper {
            ratio: t.ratio,
            // Mâle : plan de jauge à L1 du petit bout ; femelle : sur la face d'entrée.
            gauge_plane_mm: if internal { 0.0 } else { t.gauge_length_mm },
            gauge_diameter_mm: Some(t.gauge_major_mm),
            l1_mm: Some(t.gauge_length_mm),
            l3_mm: Some(t.wrench_mm),
            gauge_tolerance_mm: Some(if internal {
                t.internal_gauge_tolerance_mm
            } else {
                t.gauge_tolerance_mm
            }),
        });
        Ok(Thread {
            standard: spec.family.standard().into(),
            family: spec.family.id().into(),
            designation: spec.designation(internal, &class, hand, starts),
            size: spec.size.clone(),
            nominal_diameter_mm: spec.major_mm,
            pitch_mm: Some(spec.pitch_mm),
            tpi: spec.tpi,
            limits: spec.limits(internal, &class).ok(),
            tolerance_class: class,
            hand,
            starts,
            kind,
            form: Some(ThreadForm {
                angle_deg: spec.angle_deg(),
                profile: spec.profile_name(),
            }),
            length_mm: None,
            start_offset_mm: None,
            runout_mm: None,
            tap_drill_mm: spec.tap_drill_mm,
            drill_practice: None,
            taper,
            representation: Representation::Cosmetic,
            table_ref: (!custom).then(|| TableRef {
                family: spec.family.id().into(),
                revision: table.revision.to_string(),
                row: spec.row_name(),
                status: Some(spec.status),
            }),
            faces: Vec::new(),
            custom: spec.custom.clone(),
        })
    }

    /// The table row of this thread, if it still exists (rebuilt from the recorded
    /// profile for a custom thread).
    pub fn spec(&self) -> Option<ThreadSpec> {
        let fam = Family::parse(&self.family)?;
        if fam == Family::Custom {
            let c = self.custom.as_ref()?;
            return custom_spec(&CustomInput {
                major_mm: self.nominal_diameter_mm,
                pitch_mm: if self.tpi.is_some() {
                    None
                } else {
                    self.pitch_mm
                },
                tpi: self.tpi,
                flank_angle_deg: Some(c.flank_angle_deg),
                taper_ratio: c.taper_ratio,
                depth_mm: Some(c.depth_mm),
                base: c.base.clone(),
                limits: c.limits,
                name: c.name.clone(),
            })
            .ok();
        }
        lookup(fam, &self.size, self.pitch_mm, self.tpi)
            .ok()
            .cloned()
    }

    /// `true` for an internal thread.
    pub fn is_internal(&self) -> bool {
        self.kind.is_internal()
    }
}

/// Finds a size from a designation or a bare metric size (`M6`, `M6x1`…).
pub fn find_size(name: &str) -> Option<&'static ThreadSpec> {
    parse_designation(name).ok().map(|d| d.spec)
}
