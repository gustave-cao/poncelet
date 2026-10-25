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

/// Verdict of a pairing in which one side at least is a custom thread (see the module
/// documentation). Params: `external`, `internal` (designations) and, per code,
/// `external_deg` / `internal_deg` (`angle`), `external_mm` / `internal_mm` / `gap_mm`
/// (`pitch`, `clearance`, `engagement`), `diameter` (`major`, `pitch`, `minor`),
/// `engagement_mm` (`dimensions_ok`).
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
    if worst.1 < -1e-9 {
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
