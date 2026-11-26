//! Thread checks (`design.thread.check`, `design.check`) and pairing of mating threads.
//!
//! Conception (français) : les vérifications portent sur l'attribut [`Thread`] et sur
//! la face mesurée qui le porte : diamètre de la face dans la plage de la classe
//! (diamètre extérieur d'un filetage mâle, diamètre intérieur — avant-trou — ou nominal
//! d'un taraudage), conicité (1:16 exigée pour R/Rc/NPT, face cylindrique pour les
//! autres), longueur minimale (longueurs utiles d'ISO 7-1, `L2` / `L1 + L3` NPT,
//! groupe d'engagement d'ISO 965-1 pour le métrique) et statut de la table (alerte
//! tant qu'une ligne n'est pas revue).
//!
//! Appariement ([`pairing`]) : NPT avec un filetage gaz ISO (G, R, Rc, Rp) est une
//! **erreur** (55° contre 60°, pas différents sauf coïncidence) ; R avec Rc ou Rp est un
//! assemblage **étanche dans le filet** (ISO 7-1, R1/Rp et R2/Rc d'EN 10226) ; G avec R
//! se visse mais **n'est pas étanche** ; NPT avec NPT est étanche avec pâte ou ruban
//! (étanchéité à sec : NPTF, ASME B1.20.3, des deux côtés).

use super::{Family, Status, Thread, ThreadSpec, fmt_num};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Values of a finding or a pairing verdict, by name, for an interface that words its
/// own text from the code (review doc 19, R-402): `designation`, `diameter`,
/// `expected`… Numbers are written with a dot (`fmt_num`).
pub type TextParams = BTreeMap<String, serde_json::Value>;

/// Severity of a thread issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Informative.
    Info,
    /// Worth a look; does not make the part invalid.
    Warning,
    /// The thread does not match its face or its standard.
    Error,
}

/// One finding of [`check_thread`].
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ThreadIssue {
    /// Severity.
    pub severity: Severity,
    /// Stable code: `diameter`, `taper`, `length`, `class`, `table_status`, `unknown`,
    /// `kind`, `custom`, `needs_repair`, `error`.
    pub code: &'static str,
    /// Values used by the message (always `designation`; per code: `size`, `family`,
    /// `class`, `expected`, `status`, `row`, `taper`, `face`, `diameter`, `candidates`,
    /// `length`, `min`, `case`…), so that an interface words the finding itself.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: TextParams,
    /// Message (English, for logs, the command line and the assistant).
    pub message: String,
}

impl ThreadIssue {
    /// Adds a value to [`ThreadIssue::params`].
    pub fn with(mut self, key: &str, value: impl Into<serde_json::Value>) -> Self {
        self.params.insert(key.to_string(), value.into());
        self
    }
}

/// Measured geometry of the face carrying a thread.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FaceMeasure {
    /// Diameter of the face at the start of the thread (mm).
    pub diameter_mm: f64,
    /// Taper on the diameter (diameter change per unit length, 0 for a cylinder).
    pub taper: f64,
    /// Threaded length (mm).
    pub length_mm: f64,
    /// Modelling tolerance on diameters (mm): chord tolerance of the faceted solid.
    pub tolerance_mm: f64,
}

fn issue(severity: Severity, code: &'static str, message: String) -> ThreadIssue {
    ThreadIssue {
        severity,
        code,
        params: TextParams::new(),
        message,
    }
}

/// Accepted diameters of the face carrying a thread (mm): external = major diameter
/// zone; internal = minor diameter zone (up to the tap drill) or the nominal major
/// diameter (hole modelled at the nominal size). Tapered threads: around the gauge
/// diameter, over the length of the thread.
pub fn accepted_diameters(spec: &ThreadSpec, internal: bool, class: &str) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    if let Some(t) = spec.taper {
        // Petit bout du mâle : jauge − L1/16 ; entrée du taraudage : diamètre de jauge.
        // Tolérance du taraudage : position du plan de jauge (ISO 7-1 : ±1¼ ou ±1½ tour),
        // pas celle de la longueur de jauge du mâle.
        let tol = if internal {
            t.internal_gauge_tolerance_mm
        } else {
            t.gauge_tolerance_mm
        };
        let span = (t.gauge_length_mm + tol) * t.ratio;
        if internal {
            let minor = t.gauge_major_mm - spec.major_to_minor();
            out.push((minor - span, t.gauge_major_mm + span));
        } else {
            out.push((t.gauge_major_mm - 2.0 * span, t.gauge_major_mm + span));
        }
        return out;
    }
    match spec.limits(internal, class) {
        Ok(l) if internal => {
            match l.minor {
                Some(m) => out.push((m.min, m.max.max(spec.tap_drill_mm))),
                // Pas de tolérance publiée sur D1 (Rp) : du profil de base à l'avant-trou.
                None => out.push((
                    spec.minor_diameter_mm(),
                    spec.tap_drill_mm.max(spec.minor_diameter_mm()),
                )),
            }
            out.push((spec.major_mm, spec.major_mm));
        }
        Ok(l) => {
            if let Some(m) = l.major {
                out.push((m.min, m.max));
            }
            out.push((spec.major_mm, spec.major_mm));
        }
        Err(_) => {
            if internal {
                out.push((
                    spec.minor_diameter_mm(),
                    spec.tap_drill_mm.max(spec.minor_diameter_mm()),
                ));
            }
            out.push((spec.major_mm, spec.major_mm));
        }
    }
    out
}

/// `true` when a measured diameter fits the thread (see [`accepted_diameters`]).
pub fn diameter_fits(spec: &ThreadSpec, internal: bool, class: &str, d: f64, tol: f64) -> bool {
    accepted_diameters(spec, internal, class)
        .iter()
        .any(|(lo, hi)| d >= lo - tol && d <= hi + tol)
}

/// Rows of the same kind of families whose accepted diameters contain `d` (best first).
pub fn candidates(d: f64, internal: bool, tapered: bool, tol: f64) -> Vec<&'static ThreadSpec> {
    let mut v: Vec<&'static ThreadSpec> = super::all_specs()
        .iter()
        .filter(|s| s.family.allows(internal) && s.family.tapered() == tapered)
        .filter(|s| diameter_fits(s, internal, s.family.default_class(internal), d, tol))
        .collect();
    let target = |s: &ThreadSpec| {
        if internal {
            (s.tap_drill_mm - d).abs().min((s.major_mm - d).abs())
        } else {
            (s.major_mm - d).abs()
        }
    };
    v.sort_by(|a, b| target(a).total_cmp(&target(b)));
    v
}

/// Engagement length limits of ISO 965-1 for a metric size: (start of group N, start
/// of group L) = (2.24 P d^0.2, 6.7 P d^0.2).
pub fn metric_engagement(d: f64, p: f64) -> (f64, f64) {
    let k = p * d.powf(0.2);
    (2.24 * k, 6.7 * k)
}

/// Checks a thread attribute, optionally against the measured face.
pub fn check_thread(t: &Thread, face: Option<&FaceMeasure>) -> Vec<ThreadIssue> {
    let mut out = check_thread_issues(t, face);
    for i in &mut out {
        i.params
            .insert("designation".into(), t.designation.clone().into());
    }
    out
}

fn check_thread_issues(t: &Thread, face: Option<&FaceMeasure>) -> Vec<ThreadIssue> {
    let mut out = Vec::new();
    let Some(spec) = t.spec() else {
        out.push(
            issue(
                Severity::Error,
                "unknown",
                format!(
                    "`{}`: size `{}` is no longer in the {} table",
                    t.designation, t.size, t.family
                ),
            )
            .with("size", t.size.clone())
            .with("family", t.family.clone()),
        );
        return out;
    };
    let internal = t.is_internal();
    let fam = spec.family;
    if !fam.allows(internal) {
        out.push(
            issue(
                Severity::Error,
                "kind",
                format!(
                    "`{}`: {} is {} only",
                    t.designation,
                    fam.title(),
                    if internal { "external" } else { "internal" }
                ),
            )
            .with("family", fam.id())
            .with("only", if internal { "external" } else { "internal" }),
        );
    }
    if !fam
        .classes(internal)
        .iter()
        .any(|c| c.eq_ignore_ascii_case(&t.tolerance_class))
    {
        out.push(
            issue(
                Severity::Error,
                "class",
                format!(
                    "`{}`: tolerance class `{}` is not available (expected {})",
                    t.designation,
                    t.tolerance_class,
                    fam.classes(internal).join(" or ")
                ),
            )
            .with("class", t.tolerance_class.clone())
            .with("expected", fam.classes(internal).to_vec()),
        );
    }
    // Statut de la table (un filetage personnalisé n'a pas de table : signalé).
    if fam == Family::Custom {
        out.push(
            issue(
                Severity::Info,
                "custom",
                format!(
                    "`{}`: custom thread{}, no normative check",
                    t.designation,
                    spec.custom
                        .as_ref()
                        .and_then(|c| c.base.as_deref())
                        .map(|b| format!(" (derived from {b})"))
                        .unwrap_or_default()
                ),
            )
            .with(
                "base",
                spec.custom
                    .as_ref()
                    .and_then(|c| c.base.clone())
                    .unwrap_or_default(),
            ),
        );
    }
    match spec.status {
        _ if fam == Family::Custom => {}
        Status::Draft => out.push(
            issue(
                Severity::Warning,
                "table_status",
                format!(
                    "`{}`: table row {} is a draft ({}){}; check against the standard",
                    t.designation,
                    spec.row_name(),
                    spec.status,
                    if spec.note.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", spec.note)
                    }
                ),
            )
            .with("row", spec.row_name())
            .with("status", "draft"),
        ),
        Status::CrossChecked => out.push(
            issue(
                Severity::Info,
                "table_status",
                format!(
                    "`{}`: table row {} is cross-checked between public sources, not yet \
                 reviewed against the standard",
                    t.designation,
                    spec.row_name()
                ),
            )
            .with("row", spec.row_name())
            .with("status", "cross_checked"),
        ),
        _ => {}
    }
    let Some(face) = face else {
        return out;
    };
    let tol = face.tolerance_mm.max(1e-3);
    // Conicité.
    match spec.taper {
        Some(tp) => {
            if (face.taper - tp.ratio).abs() > 0.004 {
                out.push(
                    issue(
                        Severity::Error,
                        "taper",
                        format!(
                            "`{}` needs a {} taper on the diameter; the face has {}",
                            t.designation,
                            super::custom::taper_text(tp.ratio),
                            describe_taper(face.taper)
                        ),
                    )
                    .with("taper", super::custom::taper_text(tp.ratio))
                    .with("face", face_taper(face.taper)),
                );
            }
        }
        None => {
            if face.taper.abs() > 0.004 {
                out.push(
                    issue(
                        Severity::Error,
                        "taper",
                        format!(
                            "`{}` is a parallel thread; the face is conical ({})",
                            t.designation,
                            describe_taper(face.taper)
                        ),
                    )
                    .with("face", face_taper(face.taper)),
                );
            }
        }
    }
    // Diamètre.
    if !diameter_fits(&spec, internal, &t.tolerance_class, face.diameter_mm, tol) {
        let zones: Vec<String> = accepted_diameters(&spec, internal, &t.tolerance_class)
            .iter()
            .map(|(a, b)| {
                if (a - b).abs() < 1e-9 {
                    format!("Ø{}", fmt_num(*a))
                } else {
                    format!("Ø{}–{}", fmt_num(*a), fmt_num(*b))
                }
            })
            .collect();
        let c: Vec<String> = candidates(face.diameter_mm, internal, spec.taper.is_some(), tol)
            .iter()
            .take(3)
            .map(|s| s.row_name())
            .collect();
        out.push(
            issue(
                Severity::Error,
                "diameter",
                format!(
                    "`{}`: the face diameter Ø{} mm does not fit (expected {}){}",
                    t.designation,
                    fmt_num(face.diameter_mm),
                    zones.join(" or "),
                    if c.is_empty() {
                        String::new()
                    } else {
                        format!("; candidates: {}", c.join(", "))
                    }
                ),
            )
            .with("diameter", fmt_num(face.diameter_mm))
            .with("expected", zones)
            .with("candidates", c),
        );
    }
    // Longueur.
    let len = face.length_mm;
    match (fam, spec.taper) {
        (Family::R, Some(tp)) | (Family::Npt, Some(tp)) if !internal => {
            if len + 1e-6 < tp.useful_length_min_mm {
                out.push(
                    issue(
                        Severity::Warning,
                        "length",
                        format!(
                            "`{}`: thread length {} mm is below the minimum useful length {} mm",
                            t.designation,
                            fmt_num(len),
                            fmt_num(tp.useful_length_min_mm)
                        ),
                    )
                    .with("case", "useful")
                    .with("length", fmt_num(len))
                    .with("min", fmt_num(tp.useful_length_min_mm)),
                );
            }
        }
        (Family::Npt, Some(tp)) => {
            let need = tp.gauge_length_mm + tp.wrench_mm;
            if len + 1e-6 < need {
                out.push(
                    issue(
                        Severity::Warning,
                        "length",
                        format!(
                            "`{}`: internal thread length {} mm is below L1 + L3 = {} mm",
                            t.designation,
                            fmt_num(len),
                            fmt_num(need)
                        ),
                    )
                    .with("case", "npt_internal")
                    .with("length", fmt_num(len))
                    .with("min", fmt_num(need)),
                );
            }
        }
        (Family::Rc | Family::Rp, _) => {
            if let Some(tp) = super::pipe::iso7_taper(&spec.size) {
                let need = 0.8 * tp.useful_length_min_mm;
                if len + 1e-6 < need {
                    out.push(
                        issue(
                            Severity::Warning,
                            "length",
                            format!(
                                "`{}`: internal thread length {} mm is below 80 % of the minimum \
                             useful external length ({} mm)",
                                t.designation,
                                fmt_num(len),
                                fmt_num(need)
                            ),
                        )
                        .with("case", "iso7_internal")
                        .with("length", fmt_num(len))
                        .with("min", fmt_num(need)),
                    );
                }
            }
        }
        (Family::MetricCoarse | Family::MetricFine, _) => {
            let (n, l) = metric_engagement(spec.major_mm, spec.pitch_mm);
            if len + 1e-6 < n {
                out.push(
                    issue(
                        Severity::Warning,
                        "length",
                        format!(
                            "`{}`: length {} mm is a short engagement (ISO 965-1 group S, below \
                         {} mm); 6H/6g assume the normal group N",
                            t.designation,
                            fmt_num(len),
                            fmt_num(super::family::round_to(n, 1))
                        ),
                    )
                    .with("case", "short_engagement")
                    .with("length", fmt_num(len))
                    .with("min", fmt_num(super::family::round_to(n, 1))),
                );
            } else if len > l + 1e-6 {
                out.push(
                    issue(
                        Severity::Info,
                        "length",
                        format!(
                            "`{}`: length {} mm is a long engagement (ISO 965-1 group L, above \
                         {} mm)",
                            t.designation,
                            fmt_num(len),
                            fmt_num(super::family::round_to(l, 1))
                        ),
                    )
                    .with("case", "long_engagement")
                    .with("length", fmt_num(len))
                    .with("min", fmt_num(super::family::round_to(l, 1))),
                );
            }
        }
        _ => {
            if len + 1e-6 < spec.pitch_mm {
                out.push(
                    issue(
                        Severity::Warning,
                        "length",
                        format!("`{}`: thread shorter than one pitch", t.designation),
                    )
                    .with("case", "below_pitch")
                    .with("length", fmt_num(len))
                    .with("min", fmt_num(spec.pitch_mm)),
                );
            }
        }
    }
    out
}

/// Taper of a measured face for [`ThreadIssue::params`]: `1:16`, or `0` for a cylinder.
fn face_taper(k: f64) -> String {
    if k.abs() < 1e-4 {
        "0".into()
    } else {
        format!("1:{}", fmt_num(super::family::round_to(1.0 / k.abs(), 1)))
    }
}

fn describe_taper(k: f64) -> String {
    if k.abs() < 1e-4 {
        "no taper (cylinder)".into()
    } else {
        format!("1:{}", fmt_num(super::family::round_to(1.0 / k.abs(), 1)))
    }
}

/// Verdict of a pairing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PairingVerdict {
    /// Standard pairing.
    Ok,
    /// Screws together but with a caveat (not pressure-tight…).
    Warning,
    /// Must not be assembled.
    Error,
}

/// Result of [`pairing`].
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Pairing {
    /// Verdict.
    pub verdict: PairingVerdict,
    /// Pressure-tight on the threads.
    pub pressure_tight: bool,
    /// Stable code of the explanation (`npt_iso`, `iso_npt`, `npt_npt`, `r_rc`, `r_rp`,
    /// `r_g`, `g_g`, `g_iso7`, `custom`, `same_family`, `same_system`, `families`,
    /// `sides`, `hand`, `starts`, `unknown_family`, `size`; filetage personnalisé, sur
    /// les cotes, R-1206 : `angle`, `pitch`, `taper`, `gauge`, `clearance`,
    /// `engagement`, `dimensions_ok` ; jeu nul, contact sans interférence, lot H2,
    /// R-1553 : `no_clearance`).
    pub code: &'static str,
    /// Values of the explanation (`external`, `internal`: families or designations).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: TextParams,
    /// Explanation (English, for logs, the command line and the assistant).
    pub message: String,
}

pub(super) fn pair(
    verdict: PairingVerdict,
    pressure_tight: bool,
    code: &'static str,
    message: impl Into<String>,
) -> Pairing {
    Pairing {
        verdict,
        pressure_tight,
        code,
        params: TextParams::new(),
        message: message.into(),
    }
}

fn pipe_iso(f: Family) -> bool {
    matches!(f, Family::G | Family::R | Family::Rc | Family::Rp)
}

/// Compatibility of an external thread of family `ext` with an internal thread of
/// family `int` (sizes assumed equal; see [`pairing`] for full threads).
pub fn pair_families(ext: Family, int: Family) -> Pairing {
    use PairingVerdict::{Error, Ok, Warning};
    match (ext, int) {
        (Family::Npt, i) if pipe_iso(i) => pair(
            Error,
            false,
            "npt_iso",
            "NPT (60°, ASME B1.20.1) and ISO pipe threads (55° Whitworth form) must not be \
             mixed",
        ),
        (e, Family::Npt) if pipe_iso(e) => pair(
            Error,
            false,
            "iso_npt",
            "ISO pipe threads (55° Whitworth form) and NPT (60°) must not be mixed",
        ),
        (Family::Npt, Family::Npt) => pair(
            Ok,
            true,
            "npt_npt",
            "NPT × NPT: pressure-tight with a sealant (tape or compound); a dry seal needs \
             NPTF (ASME B1.20.3) on both parts",
        ),
        (Family::R, Family::Rc) => pair(
            Ok,
            true,
            "r_rc",
            "R × Rc: pressure-tight on the threads (ISO 7-1, R2/Rc of EN 10226), with a \
             sealant",
        ),
        (Family::R, Family::Rp) => pair(
            Ok,
            true,
            "r_rp",
            "R × Rp: pressure-tight on the threads (ISO 7-1, R1/Rp of EN 10226), with a \
             sealant",
        ),
        (Family::R, Family::G) => pair(
            Warning,
            false,
            "r_g",
            "R × G: screws together but does not seal on the threads (G is ISO 228-1: seal \
             with a gasket or a face)",
        ),
        (Family::G, Family::G) => pair(
            Ok,
            false,
            "g_g",
            "G × G: mechanical joint, not pressure-tight on the threads (ISO 228-1: seal \
             with a gasket or a face)",
        ),
        (Family::G, Family::Rp) | (Family::G, Family::Rc) => pair(
            Warning,
            false,
            "g_iso7",
            "G external into an ISO 7 internal thread: not a standard pressure-tight pairing",
        ),
        (Family::Custom, _) | (_, Family::Custom) => pair(
            Warning,
            false,
            "custom",
            "custom thread: no standard pairing, check the profiles (angle, depth, taper) \
             yourself",
        ),
        (e, i) if e == i => pair(Ok, false, "same_family", "same thread family"),
        (Family::Unc | Family::Unf | Family::Unef, Family::Unc | Family::Unf | Family::Unef)
        | (Family::MetricCoarse | Family::MetricFine, Family::MetricCoarse | Family::MetricFine) => {
            pair(Ok, false, "same_system", "same thread system")
        }
        (e, i) => {
            let mut p = pair(
                Error,
                false,
                "families",
                format!("{} and {} threads do not mate", e.title(), i.title()),
            );
            p.params.insert("external".into(), e.id().into());
            p.params.insert("internal".into(), i.id().into());
            p
        }
    }
}

/// Compatibility of two thread attributes (one external, one internal).
pub fn pairing(a: &Thread, b: &Thread) -> Pairing {
    use PairingVerdict::Error;
    let (ext, int) = match (a.is_internal(), b.is_internal()) {
        (false, true) => (a, b),
        (true, false) => (b, a),
        _ => {
            return pair(
                Error,
                false,
                "sides",
                "a pairing needs one external and one internal thread",
            );
        }
    };
    if a.hand != b.hand {
        return pair(
            Error,
            false,
            "hand",
            "right-hand and left-hand threads do not mate",
        );
    }
    if a.starts != b.starts {
        return pair(Error, false, "starts", "different numbers of starts");
    }
    let (Some(fe), Some(fi)) = (Family::parse(&ext.family), Family::parse(&int.family)) else {
        return pair(Error, false, "unknown_family", "unknown thread family");
    };
    // Filetage personnalisé (doc 19 R-1206, ADR-0023) : verdict sur les cotes.
    if fe == Family::Custom || fi == Family::Custom {
        return super::mating::pair_dimensions(ext, int);
    }
    let fam = pair_families(fe, fi);
    if fam.verdict == Error {
        return fam;
    }
    let same_size = (ext.nominal_diameter_mm - int.nominal_diameter_mm).abs() < 1e-3
        && match (ext.pitch_mm, int.pitch_mm) {
            (Some(p), Some(q)) => (p - q).abs() < 1e-4,
            _ => false,
        };
    if !same_size {
        let mut p = pair(
            Error,
            false,
            "size",
            format!(
                "`{}` and `{}` have different sizes or pitches",
                ext.designation, int.designation
            ),
        );
        p.params
            .insert("external".into(), ext.designation.clone().into());
        p.params
            .insert("internal".into(), int.designation.clone().into());
        return p;
    }
    fam
}
