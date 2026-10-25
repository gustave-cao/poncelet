//! Custom threads (`standard = "custom"`): size, pitch or TPI, flank angle, taper and
//! depth chosen by the user.
//!
//! Conception (français) : un filetage personnalisé n'a pas de table (doc 19, R-1003 ;
//! ADR-0020). La ligne [`ThreadSpec`] est **construite** depuis les propriétés de la
//! fonction : diamètre nominal (au départ du filet pour un filetage conique), pas ou
//! filets au pouce, angle de profil (60° par défaut), conicité sur le diamètre (aucune
//! par défaut), profondeur radiale du filet (`5H/8` du triangle générateur par défaut,
//! comme le profil ISO 68-1 ; modifiable). Le profil modélisé est le trapèze du profil
//! ISO généralisé : plat de `P/8` au sommet de la vis et de `P/4` au sommet de l'écrou,
//! fonds déduits de l'angle et de la profondeur. Les zones de diamètres acceptées sont
//! **indicatives** (pas de norme : diamètre extérieur de `d − 0,2 P` à `d`, intérieur de
//! `D1` à `D1 + 0,25 P`) et le contrôle de pièce signale toujours un filetage
//! personnalisé (aucune vérification normative). Le jeu se règle comme pour les autres
//! familles : profil `print` et `clearance`.

use super::{Family, family::round_to};
use super::{Limits, Range, Status, TableInfo, TaperSpec, ThreadSpec, fmt_num, zone_drill};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// "Table" of custom threads: none (no source, no revision).
pub const TABLE: TableInfo = TableInfo {
    revision: 0,
    status: Status::Draft,
    ai_assisted: false,
    sources: &[],
};

/// Default included flank angle of a custom thread (degrees).
pub const DEFAULT_FLANK_ANGLE_DEG: f64 = 60.0;

/// Profile data of a custom thread, recorded in the thread attribute so that the row
/// can be rebuilt ([`custom_spec`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CustomProfile {
    /// Included flank angle (degrees): 60 by default, 55 Whitworth, 30 trapezoidal…
    pub flank_angle_deg: f64,
    /// Radial depth of the thread, `(d − d1) / 2` (mm).
    pub depth_mm: f64,
    /// Taper on the diameter (`0.0625` for 1:16); `None` for a parallel thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taper_ratio: Option<f64>,
    /// Standard row the thread was derived from (`M10x1.5`), informative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// Limits of sizes chosen by the user (doc 19 R-1204); absent: indicative zones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<CustomLimits>,
    /// Name given by the user (entry of the thread library, R-1205), informative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Limits of sizes of a custom thread chosen by the user (mm). A missing bound keeps
/// the indicative one ([`limits`]).
///
/// Conception (français) : doc 19 R-1204, ADR-0023. Les bornes saisies remplacent les
/// zones indicatives dans l'attribut (`Thread::limits`) ; l'appariement mâle / femelle
/// ([`super::check::pairing`]) en déduit les jeux sur les diamètres majeur, moyen et
/// mineur.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CustomLimits {
    /// Smallest major diameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub major_min: Option<f64>,
    /// Largest major diameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub major_max: Option<f64>,
    /// Smallest pitch diameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch_min: Option<f64>,
    /// Largest pitch diameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch_max: Option<f64>,
    /// Smallest minor diameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minor_min: Option<f64>,
    /// Largest minor diameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minor_max: Option<f64>,
}

/// Property names of [`CustomLimits`] on a thread feature, in order.
pub const LIMIT_KEYS: [&str; 6] = [
    "major_min",
    "major_max",
    "pitch_min",
    "pitch_max",
    "minor_min",
    "minor_max",
];

impl CustomLimits {
    /// Bounds in the order of [`LIMIT_KEYS`].
    pub fn values(&self) -> [Option<f64>; 6] {
        [
            self.major_min,
            self.major_max,
            self.pitch_min,
            self.pitch_max,
            self.minor_min,
            self.minor_max,
        ]
    }

    /// Limits from bounds in the order of [`LIMIT_KEYS`].
    pub fn from_values(v: [Option<f64>; 6]) -> Self {
        Self {
            major_min: v[0],
            major_max: v[1],
            pitch_min: v[2],
            pitch_max: v[3],
            minor_min: v[4],
            minor_max: v[5],
        }
    }

    /// `true` when no bound is given.
    pub fn is_empty(&self) -> bool {
        self.values().iter().all(Option::is_none)
    }

    /// Checks the bounds: positive, and each minimum below its maximum.
    pub fn validate(&self) -> Result<(), String> {
        let v = self.values();
        for (k, x) in LIMIT_KEYS.iter().zip(v) {
            if let Some(x) = x
                && !(x.is_finite() && x > 0.0)
            {
                return Err(format!("`{k}` must be a positive diameter"));
            }
        }
        for i in [0, 2, 4] {
            if let (Some(a), Some(b)) = (v[i], v[i + 1])
                && a > b + 1e-12
            {
                return Err(format!(
                    "`{}` ({} mm) is larger than `{}` ({} mm)",
                    LIMIT_KEYS[i],
                    fmt_num(a),
                    LIMIT_KEYS[i + 1],
                    fmt_num(b)
                ));
            }
        }
        Ok(())
    }
}

/// What the user typed for a custom thread.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CustomInput {
    /// Nominal (major) diameter (mm); at the start of the thread when tapered.
    pub major_mm: f64,
    /// Pitch (mm); or `tpi`.
    pub pitch_mm: Option<f64>,
    /// Threads per inch; or `pitch_mm`.
    pub tpi: Option<f64>,
    /// Included flank angle (degrees, default 60).
    pub flank_angle_deg: Option<f64>,
    /// Taper on the diameter (`None` or 0: parallel).
    pub taper_ratio: Option<f64>,
    /// Radial thread depth (mm, default `5H/8`).
    pub depth_mm: Option<f64>,
    /// Standard row it was derived from.
    pub base: Option<String>,
    /// Limits of sizes chosen by the user (empty bounds: indicative).
    pub limits: Option<CustomLimits>,
    /// Name given by the user (thread library), informative.
    pub name: Option<String>,
}

/// Default radial depth of a custom thread: `5H/8`, `H = P / (2 tan(α/2))`.
pub fn default_depth(pitch_mm: f64, flank_angle_deg: f64) -> f64 {
    0.625 * 0.5 * pitch_mm / (0.5 * flank_angle_deg).to_radians().tan()
}

/// Largest radial depth of a custom thread: the nut crest flat (`P/4`) keeps a root
/// flat of zero width, `3P / (8 tan(α/2))`.
pub fn max_depth(pitch_mm: f64, flank_angle_deg: f64) -> f64 {
    0.375 * pitch_mm / (0.5 * flank_angle_deg).to_radians().tan()
}

/// Text of a taper ratio: `1:16`, or the ratio itself when `1/ratio` is not whole.
pub fn taper_text(ratio: f64) -> String {
    let n = 1.0 / ratio;
    if (n - n.round()).abs() < 1e-6 {
        format!("1:{}", fmt_num(n.round()))
    } else {
        format!("1:{}", fmt_num(round_to(n, 2)))
    }
}

/// Parses a taper: `none` / empty / `0` (parallel), `1:16`, or a ratio (`0.0625`).
pub fn parse_taper(text: &str) -> Result<Option<f64>, String> {
    let t = text.trim().replace(',', ".");
    let t = t.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("none") || t.eq_ignore_ascii_case("aucune") {
        return Ok(None);
    }
    let bad = || format!("cannot read the taper `{text}` (examples: none, 1:16, 0.0625)");
    let ratio = match t.split_once(':') {
        Some((a, b)) => {
            let a: f64 = a.trim().parse().map_err(|_| bad())?;
            let b: f64 = b.trim().parse().map_err(|_| bad())?;
            if b <= 0.0 {
                return Err(bad());
            }
            a / b
        }
        None => t.parse::<f64>().map_err(|_| bad())?,
    };
    Ok((ratio != 0.0).then_some(ratio))
}

/// Builds the row of a custom thread, with its validations.
pub fn custom_spec(input: &CustomInput) -> Result<ThreadSpec, String> {
    let d = input.major_mm;
    if !(d.is_finite() && d > 0.0) {
        return Err("a custom thread needs a positive `major_diameter`".into());
    }
    let (pitch, tpi) = match (input.pitch_mm, input.tpi) {
        (Some(_), Some(_)) => {
            return Err("give either a `pitch` or a `tpi` for a custom thread, not both".into());
        }
        (Some(p), None) => (p, None),
        (None, Some(n)) => {
            if !(n.is_finite() && n > 0.0) {
                return Err("`tpi` must be positive".into());
            }
            (25.4 / n, Some(n))
        }
        (None, None) => return Err("a custom thread needs a `pitch` (or a `tpi`)".into()),
    };
    if !(pitch.is_finite() && pitch > 0.0) {
        return Err("the pitch of a custom thread must be positive".into());
    }
    let angle = input.flank_angle_deg.unwrap_or(DEFAULT_FLANK_ANGLE_DEG);
    if !(angle.is_finite() && (10.0..=120.0).contains(&angle)) {
        return Err(format!(
            "flank angle {}° out of range: give 10° to 120° (60° ISO / Unified, 55° \
             Whitworth, 30° trapezoidal, 29° Acme)",
            fmt_num(angle)
        ));
    }
    let depth = input
        .depth_mm
        .unwrap_or_else(|| default_depth(pitch, angle));
    let deepest = max_depth(pitch, angle);
    if !(depth.is_finite() && depth > 0.0) {
        return Err("the thread depth must be positive".into());
    }
    if depth > deepest + 1e-9 {
        return Err(format!(
            "thread depth {} mm too large for a pitch of {} mm at {}°: at most {} mm",
            fmt_num(depth),
            fmt_num(pitch),
            fmt_num(angle),
            fmt_num(round_to(deepest, 3))
        ));
    }
    if 2.0 * depth >= 0.8 * d {
        return Err(format!(
            "thread depth {} mm too large for Ø{} mm: the core would be thinner than 20 % \
             of the diameter",
            fmt_num(depth),
            fmt_num(d)
        ));
    }
    let taper_ratio = input.taper_ratio.filter(|r| *r != 0.0);
    if let Some(r) = taper_ratio
        && !(r.is_finite() && r > 0.0 && r <= 0.25)
    {
        return Err(format!(
            "taper {} out of range: give none, or a taper on the diameter up to 1:4",
            fmt_num(r)
        ));
    }
    let limits = input.limits.filter(|l| !l.is_empty());
    if let Some(l) = &limits {
        l.validate()?;
    }
    let minor = d - 2.0 * depth;
    let m2p = 1.2 * depth;
    let drill = zone_drill(minor, minor + 0.25 * pitch);
    Ok(ThreadSpec {
        family: Family::Custom,
        size: format!("Ø{}", fmt_num(d)),
        major_mm: d,
        pitch_mm: pitch,
        tpi,
        coarse: false,
        tap_drill_mm: drill,
        tap_drill_practice: "custom thread: middle of the indicative minor diameter zone \
                             (D1 to D1 + 0.25 P), rounded to 0.1 mm",
        taper: taper_ratio.map(|ratio| TaperSpec {
            ratio,
            // Diamètre donné au départ du filet : plan de jauge au départ.
            gauge_length_mm: 0.0,
            gauge_tolerance_mm: pitch,
            internal_gauge_tolerance_mm: pitch,
            gauge_major_mm: d,
            gauge_pitch_mm: d - m2p,
            useful_length_mm: 0.0,
            useful_length_min_mm: 0.0,
            wrench_mm: 0.0,
            small_end_pitch_mm: None,
        }),
        status: Status::Draft,
        sources: Vec::new(),
        note: "custom thread: no table, no normative check",
        custom: Some(CustomProfile {
            flank_angle_deg: angle,
            depth_mm: depth,
            taper_ratio,
            base: input.base.clone().filter(|b| !b.trim().is_empty()),
            limits,
            name: input
                .name
                .as_ref()
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty()),
        }),
    })
}

/// Row name of a custom thread: `Ø10x1.1`, `Ø6.35-20 TPI`.
pub(crate) fn row_name(spec: &ThreadSpec) -> String {
    match spec.tpi {
        Some(n) => format!("{}-{} TPI", spec.size, fmt_num(n)),
        None => format!("{}x{}", spec.size, fmt_num(spec.pitch_mm)),
    }
}

/// Designation of a custom thread: row name, then the flank angle when it is not 60°,
/// the taper, the hand and the starts (`Ø10x1.1 55° 1:16 LH (2 starts)`).
pub(crate) fn designation(spec: &ThreadSpec, hand_left: bool, starts: u32) -> String {
    let mut d = row_name(spec);
    if let Some(c) = &spec.custom {
        if (c.flank_angle_deg - DEFAULT_FLANK_ANGLE_DEG).abs() > 1e-9 {
            d.push_str(&format!(" {}°", fmt_num(c.flank_angle_deg)));
        }
        if let Some(r) = c.taper_ratio {
            d.push(' ');
            d.push_str(&taper_text(r));
        }
    }
    if hand_left {
        d.push_str(" LH");
    }
    if starts > 1 {
        d.push_str(&format!(" ({starts} starts)"));
    }
    d
}

/// Bound `given` over the indicative range `base` (`lo`, `hi`: defaults of a missing
/// indicative range).
fn bounded(
    base: Option<Range>,
    min: Option<f64>,
    max: Option<f64>,
    lo: f64,
    hi: f64,
) -> Option<Range> {
    if min.is_none() && max.is_none() {
        return base;
    }
    let b = base.unwrap_or(Range { min: lo, max: hi });
    Some(Range {
        min: min.unwrap_or(b.min),
        max: max.unwrap_or(b.max),
    })
}

/// Limits of a custom thread: the bounds chosen by the user (R-1204) over the
/// indicative zones ([`indicative_limits`]).
pub(crate) fn limits(spec: &ThreadSpec, internal: bool) -> Limits {
    let base = indicative_limits(spec, internal);
    let Some(u) = spec.custom.as_ref().and_then(|c| c.limits) else {
        return base;
    };
    let (d, d2, d1) = (
        spec.major_mm,
        spec.pitch_diameter_mm(),
        spec.minor_diameter_mm(),
    );
    Limits {
        major: bounded(base.major, u.major_min, u.major_max, d, f64::INFINITY),
        pitch: bounded(base.pitch, u.pitch_min, u.pitch_max, d2, d2),
        minor: bounded(base.minor, u.minor_min, u.minor_max, 0.0, d1),
    }
}

/// Indicative limits of a custom thread (no standard).
pub(crate) fn indicative_limits(spec: &ThreadSpec, internal: bool) -> Limits {
    let p = spec.pitch_mm;
    let (d, d2, d1) = (
        spec.major_mm,
        spec.pitch_diameter_mm(),
        spec.minor_diameter_mm(),
    );
    if internal {
        Limits {
            major: None,
            pitch: Some(Range {
                min: d2,
                max: d2 + 0.15 * p,
            }),
            minor: Some(Range {
                min: d1,
                max: d1 + 0.25 * p,
            }),
        }
    } else {
        Limits {
            major: Some(Range {
                min: d - 0.2 * p,
                max: d,
            }),
            pitch: Some(Range {
                min: d2 - 0.15 * p,
                max: d2,
            }),
            minor: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_custom_60_matches_the_iso_profile() {
        let s = custom_spec(&CustomInput {
            major_mm: 10.0,
            pitch_mm: Some(1.5),
            ..CustomInput::default()
        })
        .expect("spec");
        let iso = super::super::lookup(Family::MetricCoarse, "M10", None, None).expect("M10");
        assert!((s.minor_diameter_mm() - iso.minor_diameter_mm()).abs() < 1e-9);
        assert!((s.pitch_diameter_mm() - iso.pitch_diameter_mm()).abs() < 1e-9);
        assert_eq!(s.tap_drill_mm, 8.5);
        assert_eq!(s.row_name(), "Ø10x1.5");
    }

    #[test]
    fn custom_designations_and_validations() {
        let s = custom_spec(&CustomInput {
            major_mm: 10.0,
            pitch_mm: Some(1.1),
            flank_angle_deg: Some(55.0),
            taper_ratio: Some(1.0 / 16.0),
            ..CustomInput::default()
        })
        .expect("spec");
        assert_eq!(
            s.designation(false, "", super::super::Hand::Left, 2),
            "Ø10x1.1 55° 1:16 LH (2 starts)"
        );
        let tpi = custom_spec(&CustomInput {
            major_mm: 6.35,
            tpi: Some(20.0),
            ..CustomInput::default()
        })
        .expect("tpi");
        assert!((tpi.pitch_mm - 1.27).abs() < 1e-12);
        assert_eq!(tpi.row_name(), "Ø6.35-20 TPI");
        let err = |i: CustomInput| custom_spec(&i).expect_err("refused");
        assert!(
            err(CustomInput {
                major_mm: 10.0,
                ..CustomInput::default()
            })
            .contains("pitch")
        );
        assert!(
            err(CustomInput {
                major_mm: 10.0,
                pitch_mm: Some(-1.0),
                ..CustomInput::default()
            })
            .contains("positive")
        );
        assert!(
            err(CustomInput {
                major_mm: 10.0,
                pitch_mm: Some(1.5),
                depth_mm: Some(1.5),
                ..CustomInput::default()
            })
            .contains("too large")
        );
        assert!(
            err(CustomInput {
                major_mm: 10.0,
                pitch_mm: Some(1.5),
                taper_ratio: Some(0.5),
                ..CustomInput::default()
            })
            .contains("taper")
        );
        assert_eq!(parse_taper("1:16"), Ok(Some(0.0625)));
        assert_eq!(parse_taper("none"), Ok(None));
        assert_eq!(parse_taper("0"), Ok(None));
        assert!(parse_taper("conique").is_err());
    }
}
