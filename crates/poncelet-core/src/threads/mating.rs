//! Male / female pairing judged on the dimensions (doc 19 R-1206, ADR-0023).
//!
//! Conception (français) : dès qu'un côté est un filetage personnalisé, il n'existe pas
//! d'appariement normalisé ; le verdict se fait sur les cotes. Règle, dans l'ordre :
//! même angle de profil, même pas, même conicité (le sens et le nombre d'entrées sont
//! vérifiés avant, par [`super::check::pairing`]) ; puis, pour un filetage cylindrique,
//! un **jeu positif** sur les diamètres majeur, moyen et mineur — plus petit diamètre
//! femelle moins plus grand diamètre mâle, d'après les limites de l'attribut (bornes
//! saisies, tables) ou, à défaut, le profil de base — et un **engagement radial** (le
//! plus petit diamètre majeur mâle dépasse le plus grand diamètre mineur femelle). Le
//! diamètre le plus défavorable est rendu avec son écart. Un filetage conique est
//! tolérancé par son plan de jauge : même diamètre de jauge exigé.

use super::check::{Pairing, PairingVerdict, pair};
use super::{Family, Range, Thread, fmt_num};

/// Diameters of one side of a pairing (mm).
#[derive(Debug, Clone, Copy)]
struct SideDiameters {
    major: Range,
    pitch: Range,
    minor: Range,
}

/// Diameters of a thread for the pairing: the limits recorded in the attribute (custom
/// bounds, tables), else the basic profile (min = max = basic). A missing or unlimited
/// bound is the basic diameter.
fn side_diameters(t: &Thread) -> Option<SideDiameters> {
    let spec = t.spec()?;
    let (d, d2, d1) = (
        spec.major_mm,
        spec.pitch_diameter_mm(),
        spec.minor_diameter_mm(),
    );
    let pick = |r: Option<Range>, x: f64| match r {
        Some(r) => Range {
            min: if r.min.is_finite() { r.min } else { x },
            max: if r.max.is_finite() { r.max } else { x },
        },
        None => Range { min: x, max: x },
    };
    let l = t.limits;
    Some(SideDiameters {
        major: pick(l.and_then(|l| l.major), d),
        pitch: pick(l.and_then(|l| l.pitch), d2),
        minor: pick(l.and_then(|l| l.minor), d1),
    })
}

/// Included flank angle of a thread attribute (degrees).
fn angle_of(t: &Thread) -> Option<f64> {
    t.custom
        .as_ref()
        .map(|c| c.flank_angle_deg)
        .or_else(|| t.form.as_ref().map(|f| f.angle_deg))
        .or_else(|| Family::parse(&t.family).map(|f| f.form().angle_deg()))
}

fn mm(x: f64) -> String {
    fmt_num(super::family::round_to(x, 4))
}

fn taper_text(r: f64) -> String {
    if r == 0.0 {
        "none".to_string()
    } else {
        super::custom::taper_text(r)
    }
}

/// Gap on a diameter below which two sides are in contact rather than interfering
/// (mm): half a micrometre, far below any manufacturing meaning, above the rounding of
/// the limits to the ten-thousandth (revue doc 19, lot H2, R-1553).
pub const CONTACT_MM: f64 = 5e-4;

/// Verdict of a pairing in which one side at least is a custom thread (see the module
/// documentation). Params: `external`, `internal` (designations) and, per code,
/// `external_deg` / `internal_deg` (`angle`), `external_mm` / `internal_mm` / `gap_mm`
/// (`pitch`, `clearance`, `engagement`, `no_clearance`), `diameter` (`major`, `pitch`,
/// `minor`), `engagement_mm` (`dimensions_ok`, `no_clearance`).
pub(crate) fn pair_dimensions(ext: &Thread, int: &Thread) -> Pairing {
    use PairingVerdict::{Error, Ok};
    let named = |mut p: Pairing| {
        p.params
            .insert("external".into(), ext.designation.clone().into());
        p.params
            .insert("internal".into(), int.designation.clone().into());
        p
    };
    let with = |mut p: Pairing, kv: &[(&str, String)]| {
        for (k, v) in kv {
            p.params.insert((*k).into(), v.clone().into());
        }
        p
    };
    if let (Some(a), Some(b)) = (angle_of(ext), angle_of(int))
        && (a - b).abs() > 1e-6
    {
        let p = named(pair(
            Error,
            false,
            "angle",
            format!(
                "flank angles differ: {}° (external) and {}° (internal)",
                fmt_num(a),
                fmt_num(b)
            ),
        ));
        return with(
            p,
            &[("external_deg", fmt_num(a)), ("internal_deg", fmt_num(b))],
        );
    }
    let (pe, pi) = (ext.pitch_mm.unwrap_or(0.0), int.pitch_mm.unwrap_or(0.0));
    if (pe - pi).abs() > 1e-6 {
        let p = named(pair(
            Error,
            false,
            "pitch",
            format!(
                "pitches differ: {} mm (external) and {} mm (internal)",
                mm(pe),
                mm(pi)
            ),
        ));
        return with(
            p,
            &[
                ("external_mm", mm(pe)),
                ("internal_mm", mm(pi)),
                ("gap_mm", mm(pi - pe)),
            ],
        );
    }
    let (te, ti) = (
        ext.taper.as_ref().map_or(0.0, |t| t.ratio),
        int.taper.as_ref().map_or(0.0, |t| t.ratio),
    );
    if (te - ti).abs() > 1e-9 {
        let p = pair(
            Error,
            false,
            "taper",
            format!(
                "tapers differ: {} (external) and {} (internal)",
                taper_text(te),
                taper_text(ti)
            ),
        );
        return with(
            p,
            &[("external", taper_text(te)), ("internal", taper_text(ti))],
        );
    }
    if te > 0.0 {
        let gap = int.nominal_diameter_mm - ext.nominal_diameter_mm;
        if gap.abs() > 1e-3 {
            let p = named(pair(
                Error,
                false,
                "gauge",
                format!(
                    "`{}` and `{}` have different gauge diameters ({} mm)",
                    ext.designation,
                    int.designation,
                    mm(gap)
                ),
            ));
            return with(p, &[("gap_mm", mm(gap))]);
        }
        return named(pair(
            Ok,
            false,
            "dimensions_ok",
            "same profile, pitch, taper and gauge diameter",
        ));
    }
    let (Some(e), Some(i)) = (side_diameters(ext), side_diameters(int)) else {
        return named(pair(
            Error,
            false,
            "size",
            "the dimensions of a side cannot be read",
        ));
    };
    // Jeux : plus petit diamètre femelle moins plus grand diamètre mâle.
    let gaps = [
        ("major", i.major.min - e.major.max, e.major.max, i.major.min),
        ("pitch", i.pitch.min - e.pitch.max, e.pitch.max, i.pitch.min),
        ("minor", i.minor.min - e.minor.max, e.minor.max, i.minor.min),
    ];
    // Le plus défavorable ; à égalité, l'ordre majeur, moyen, mineur (stable).
    let mut worst = gaps[0];
    for g in &gaps[1..] {
        if g.1 < worst.1 - 1e-12 {
            worst = *g;
        }
    }
    if worst.1 < -CONTACT_MM {
        let (which, gap, e_max, i_min) = worst;
        let p = named(pair(
            Error,
            false,
            "clearance",
            format!(
                "interference on the {which} diameter: external up to Ø{} mm, internal from \
                 Ø{} mm ({} mm)",
                mm(e_max),
                mm(i_min),
                mm(gap)
            ),
        ));
        return with(
            p,
            &[
                ("diameter", which.to_string()),
                ("external_mm", mm(e_max)),
                ("internal_mm", mm(i_min)),
                ("gap_mm", mm(gap)),
            ],
        );
    }
    // Engagement radial : le sommet du mâle doit dépasser le sommet de l'écrou.
    let engagement = e.major.min - i.minor.max;
    if engagement <= 1e-9 {
        let p = named(pair(
            Error,
            false,
            "engagement",
            format!(
                "no engagement: external major diameter from Ø{} mm, internal minor diameter \
                 up to Ø{} mm",
                mm(e.major.min),
                mm(i.minor.max)
            ),
        ));
        return with(
            p,
            &[
                ("external_mm", mm(e.major.min)),
                ("internal_mm", mm(i.minor.max)),
                ("gap_mm", mm(engagement)),
            ],
        );
    }
    // Jeu nul (au micromètre près) sur le diamètre moyen, celui des flancs qui portent :
    // contact sans interpénétration. Ce n'est pas une interférence, mais un ajustement
    // sans jeu de fonctionnement (revue doc 19, lot H2, R-1553). Un jeu nul sur le majeur
    // ou le mineur seul (sommet contre fond, cas des limites de base d'une vis de table)
    // ne gêne pas le vissage.
    if gaps[1].1 <= CONTACT_MM {
        let (which, _, e_max, i_min) = gaps[1];
        let p = named(pair(
            PairingVerdict::Warning,
            false,
            "no_clearance",
            format!(
                "no clearance on the {which} diameter: external up to Ø{} mm, internal from \
                 Ø{} mm (contact, no interference)",
                mm(e_max),
                mm(i_min)
            ),
        ));
        return with(
            p,
            &[
                ("diameter", which.to_string()),
                ("external_mm", mm(e_max)),
                ("internal_mm", mm(i_min)),
                ("gap_mm", "0".to_string()),
                ("engagement_mm", mm(0.5 * engagement)),
            ],
        );
    }
    let p = named(pair(
        Ok,
        false,
        "dimensions_ok",
        format!(
            "same profile, pitch and taper; smallest clearance {} mm on the {} diameter, \
             radial engagement {} mm",
            mm(worst.1),
            worst.0,
            mm(0.5 * engagement)
        ),
    ));
    with(
        p,
        &[
            ("diameter", worst.0.to_string()),
            ("gap_mm", mm(worst.1)),
            ("engagement_mm", mm(0.5 * engagement)),
        ],
    )
}

/// Dimensions of a thread made to mate another one ([`mating_thread`]): the custom
/// properties of the opposite side (lengths in mm, angle in degrees).
#[derive(Debug, Clone, PartialEq)]
pub struct MatingThread {
    /// The mating thread is internal (the other one is external).
    pub internal: bool,
    /// Standard designation of the same row, when the clearance is zero and the other
    /// thread is a standard one (nothing else to write).
    pub designation: Option<String>,
    /// Nominal (major) diameter.
    pub major_mm: f64,
    /// Pitch (`None` when given in threads per inch).
    pub pitch_mm: Option<f64>,
    /// Threads per inch.
    pub tpi: Option<f64>,
    /// Included flank angle.
    pub flank_angle_deg: f64,
    /// Radial thread depth of a custom profile.
    pub depth_mm: Option<f64>,
    /// Taper on the diameter (`1:16`), for a tapered thread.
    pub taper: Option<String>,
    /// Number of starts.
    pub starts: u32,
    /// Left-hand thread.
    pub left_hand: bool,
    /// Limits of the diameters (empty for a tapered thread, judged at its gauge plane).
    pub limits: super::CustomLimits,
}

/// Opposite thread of `other` with a radial clearance `clearance_mm` on every diameter
/// (doc 19 R-1206, ADR-0023): same profile, pitch, starts, hand and taper; each range of
/// the other side (limits of its attribute, else its basic profile) is moved by the
/// clearance — female minimum = male maximum + clearance, male maximum = female minimum
/// − clearance — keeping its width, so that the pairing finds exactly that clearance.
/// The minor diameter of a female thread is not taken below its basic value (nor that of
/// a male thread above it), which keeps the radial engagement.
pub fn mating_thread(other: &Thread, clearance_mm: f64) -> Result<MatingThread, String> {
    if !(clearance_mm.is_finite() && clearance_mm >= 0.0) {
        return Err(format!(
            "the clearance must be zero or positive (got {clearance_mm})"
        ));
    }
    let spec = other
        .spec()
        .ok_or_else(|| format!("`{}` has no known profile", other.designation))?;
    let internal = !other.is_internal();
    let angle = angle_of(other).unwrap_or(60.0);
    let custom = other.custom.as_ref();
    let taper = spec.taper.map(|t| super::custom::taper_text(t.ratio));
    let designation = (custom.is_none() && clearance_mm == 0.0).then(|| spec.row_name());
    let sign = if internal { 1.0 } else { -1.0 };
    let round = |x: f64| super::family::round_to(x, 4);
    // Bord en regard arrondi vers l'extérieur du jeu (plafond pour une femelle, plancher
    // pour un mâle) : l'arrondi au dix-millième ne mange jamais le jeu demandé (R-1553).
    let toward = |x: f64| {
        let t = x * 1e4;
        let r = if internal {
            (t - 1e-6).ceil()
        } else {
            (t + 1e-6).floor()
        };
        r / 1e4 + 0.0
    };
    let mut limits = super::CustomLimits::default();
    let major = if taper.is_some() {
        spec.major_mm
    } else {
        let d = side_diameters(other).ok_or_else(|| "no diameters".to_string())?;
        // Plage déplacée : bord en regard + jeu, largeur conservée.
        let moved = |r: Range| -> (f64, f64) {
            let w = (r.max - r.min).max(0.0);
            if internal {
                let lo = toward(r.max + clearance_mm);
                (lo, round(lo + w))
            } else {
                let hi = toward(r.min - clearance_mm);
                (round(hi - w), hi)
            }
        };
        let (a, b) = moved(d.major);
        limits.major_min = Some(a);
        limits.major_max = Some(b);
        let (a, b) = moved(d.pitch);
        limits.pitch_min = Some(a);
        limits.pitch_max = Some(b);
        // Mineur : pas en deçà du profil de base de ce côté (engagement radial).
        let mut own = spec.clone();
        own.major_mm = spec.major_mm + sign * clearance_mm;
        let own_minor = own.minor_diameter_mm();
        let (a, b) = moved(d.minor);
        let (a, b) = if internal && a < own_minor {
            (toward(own_minor), round(own_minor + (b - a)))
        } else if !internal && b > own_minor {
            (round(own_minor - (b - a)), toward(own_minor))
        } else {
            (a, b)
        };
        limits.minor_min = Some(a);
        limits.minor_max = Some(b);
        round(spec.major_mm + sign * clearance_mm)
    };
    Ok(MatingThread {
        internal,
        designation,
        major_mm: major,
        pitch_mm: spec.tpi.is_none().then_some(spec.pitch_mm),
        tpi: spec.tpi,
        flank_angle_deg: angle,
        depth_mm: custom.map(|c| c.depth_mm),
        taper,
        starts: other.starts.max(1),
        left_hand: matches!(other.hand, super::Hand::Left),
        limits,
    })
}
