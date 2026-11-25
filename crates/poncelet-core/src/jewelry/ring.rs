//! Ring sizes and ring shanks.
//!
//! Conception (français, doc 22 §6) : toutes les tailles passent par la **circonférence
//! intérieure** en mm (ISO 8653, la taille française) :
//! - France / ISO : la circonférence elle-même (taille 54 = 54 mm) ;
//! - États-Unis / Canada : diamètre = 11,63 + 0,8128 × taille (pas d'un quart) ;
//! - Royaume-Uni / Australie (BS 6820) : la lettre A vaut 37,5 mm, chaque lettre ajoute
//!   1,25 mm, une demi-lettre 0,625 mm (C = 40 mm) ; après Z : Z+1, Z+2… ;
//! - Suisse / Italie / Espagne : circonférence − 40 ;
//! - Allemagne : diamètre intérieur en mm ;
//! - Japon : tailles traditionnelles, circonférence ≈ 39,8 + 1,047 × taille (taille 1 =
//!   13 mm de diamètre, + 1/3 mm par taille) ; la norme JIS S 4700 existe et suit l'ISO
//!   (circonférence en mm, comme la France) : doc 23, E-16.
//!
//! Une taille sous la première d'un système (US 0, UK A, CH 0, JP 1) s'écrit « — » :
//! hors table (doc 23, E-32). Les fractions sont acceptées (« 7 1/2 », « 7½ »).
//!
//! Le corps de bague (`design.ring`) est un anneau d'axe Y (le doigt), centré à
//! l'origine, dont le dessus (là où se pose le chaton) est vers +Z. Son profil est plat,
//! demi-jonc (bombé dehors) ou confort (bombé dedans et dehors).

use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// A ring size system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum System {
    /// France / ISO 8653: inside circumference (mm).
    Fr,
    /// United States / Canada.
    Us,
    /// United Kingdom / Australia (letters).
    Uk,
    /// Switzerland / Italy / Spain: circumference − 40.
    Ch,
    /// Germany: inside diameter (mm).
    De,
    /// Japan (approximate).
    Jp,
}

impl System {
    /// Looks a system up (`fr`, `iso`, `eu`, `us`, `ca`, `uk`, `au`, `ch`, `it`, `es`,
    /// `de`, `jp`).
    pub fn parse(text: &str) -> Option<System> {
        Some(match text.trim().to_ascii_lowercase().as_str() {
            "fr" | "iso" | "eu" | "france" | "iso8653" => System::Fr,
            "us" | "usa" | "ca" | "canada" => System::Us,
            "uk" | "gb" | "au" | "australia" => System::Uk,
            "ch" | "it" | "es" | "swiss" | "italy" | "spain" => System::Ch,
            "de" | "germany" | "allemagne" => System::De,
            "jp" | "japan" | "japon" => System::Jp,
            _ => return None,
        })
    }
}

/// Inside circumference (mm) of a size written in `system` (`None` when unreadable).
pub fn circumference(system: System, size: &str) -> Option<f64> {
    let t = size.trim();
    let n = || size_number(t);
    Some(match system {
        System::Fr => n()?,
        System::Us => PI * (11.63 + 0.8128 * n()?),
        System::Ch => n()? + 40.0,
        System::De => PI * n()?,
        System::Jp => 39.8 + 1.047 * n()?,
        System::Uk => {
            let up = t.to_ascii_uppercase().replace(' ', "");
            let (body, half) = match up.strip_suffix('½').or_else(|| up.strip_suffix("1/2")) {
                Some(b) => (b.to_string(), 0.5),
                None => (up.clone(), 0.0),
            };
            let mut chars = body.chars();
            let letter = chars.next()?;
            if !letter.is_ascii_uppercase() {
                return None;
            }
            let rest: String = chars.collect();
            let k = f64::from(letter as u8 - b'A' + 1)
                + match rest.strip_prefix('+') {
                    Some(extra) => extra.parse::<f64>().ok()?,
                    None if rest.is_empty() => 0.0,
                    None => return None,
                };
            37.5 + 1.25 * (k - 1.0 + half)
        }
    })
    .filter(|c| (30.0..=100.0).contains(c))
}

/// A size written as a number, with an optional fraction: `7`, `7,25`, `7 1/2`, `7½`,
/// `7-1/4`, `7¾`.
fn size_number(t: &str) -> Option<f64> {
    let t = t.trim().replace(',', ".");
    let (body, frac) = if let Some(b) = t.strip_suffix('½') {
        (b.to_string(), 0.5)
    } else if let Some(b) = t.strip_suffix('¼') {
        (b.to_string(), 0.25)
    } else if let Some(b) = t.strip_suffix('¾') {
        (b.to_string(), 0.75)
    } else if let Some((whole, f)) = t.rsplit_once(['/']).and_then(|(head, den)| {
        let den: f64 = den.trim().parse().ok()?;
        let (whole, num) = head.trim().rsplit_once([' ', '-'])?;
        let num: f64 = num.trim().parse().ok()?;
        (den > 0.0).then(|| (whole.trim().to_string(), num / den))
    }) {
        (whole, f)
    } else {
        (t.clone(), 0.0)
    };
    let b = body.trim().trim_end_matches(['-', ' ']);
    let whole = if b.is_empty() && frac > 0.0 {
        0.0
    } else {
        b.parse::<f64>().ok()?
    };
    Some(whole + frac).filter(|x| x.is_finite())
}

/// The size of a circumference in every system (nearest trade step).
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct RingSizes {
    /// Inside circumference (mm).
    pub circumference_mm: f64,
    /// Inside diameter (mm).
    pub diameter_mm: f64,
    /// France / ISO 8653 (half sizes).
    pub fr: String,
    /// United States / Canada (quarter sizes).
    pub us: String,
    /// United Kingdom / Australia (half letters).
    pub uk: String,
    /// Switzerland / Italy / Spain (half sizes).
    pub ch: String,
    /// Germany (inside diameter, 0.1 mm).
    pub de: String,
    /// Japan (whole sizes, approximate).
    pub jp: String,
}

fn fmt(x: f64) -> String {
    let t = format!("{x:.2}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Every system's size for an inside circumference (mm).
pub fn sizes(c: f64) -> RingSizes {
    let d = c / PI;
    let half = |x: f64| (x * 2.0).round() / 2.0;
    let quarter = |x: f64| (x * 4.0).round() / 4.0;
    // Sous la première taille d'un système : « — » (hors table).
    const OUT: &str = "—";
    let uk = if c < 37.5 - 0.3125 {
        OUT.to_string()
    } else {
        let k = half((c - 37.5) / 1.25 + 1.0).max(1.0);
        let whole = k.floor();
        let letter_index = whole as u32;
        let mut s = if letter_index <= 26 {
            char::from(b'A' + (letter_index - 1) as u8).to_string()
        } else {
            format!("Z+{}", letter_index - 26)
        };
        if k > whole {
            s.push('½');
        }
        s
    };
    RingSizes {
        circumference_mm: c,
        diameter_mm: d,
        fr: fmt(half(c)),
        us: {
            let us = quarter((d - 11.63) / 0.8128);
            if us < -0.125 {
                OUT.to_string()
            } else {
                fmt(us.max(0.0))
            }
        },
        uk,
        ch: if c - 40.0 < -0.25 {
            OUT.to_string()
        } else {
            fmt(half(c - 40.0).max(0.0))
        },
        de: fmt((d * 10.0).round() / 10.0),
        jp: {
            let jp = ((c - 39.8) / 1.047).round();
            if jp < 1.0 { OUT.to_string() } else { fmt(jp) }
        },
    }
}

/// Cross-section of a ring shank.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    /// Flat band (rectangle).
    Flat,
    /// Half-round (domed outside, flat inside).
    HalfRound,
    /// Comfort fit (domed outside and slightly inside).
    Comfort,
}

impl Profile {
    /// Looks a profile up (`flat`, `half_round`, `comfort`, French names accepted).
    pub fn parse(text: &str) -> Option<Profile> {
        Some(match super::cut::normalise(text).as_str() {
            "flat" | "plat" | "ruban" => Profile::Flat,
            "half round" | "demi jonc" | "jonc" | "dome" => Profile::HalfRound,
            "comfort" | "confort" => Profile::Comfort,
            _ => return None,
        })
    }

    /// Stable identifier.
    pub fn id(self) -> &'static str {
        match self {
            Profile::Flat => "flat",
            Profile::HalfRound => "half_round",
            Profile::Comfort => "comfort",
        }
    }
}

/// Shape of a shank beyond its plain band (doc 23, A-09): shoulders that widen and
/// thicken towards the top, a flat seat for the head, cathedral arches.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Shoulders {
    /// Width at the top (mm; `None`: the width of the band).
    pub top_width: Option<f64>,
    /// Thickness at the top (mm; `None`: the thickness of the band).
    pub top_thickness: Option<f64>,
    /// Flat seat for the head on the top, its length along the band (mm; 0: none).
    pub seat: f64,
    /// Height of the cathedral arches above the top of the band (mm; 0: none).
    pub cathedral: f64,
    /// Opening between the two arches, where the head sits (mm).
    pub cathedral_gap: f64,
}

/// Default opening between cathedral arches (mm): the girdle of a 1 ct round (6.5 mm)
/// less the prongs.
pub const CATHEDRAL_GAP_DEFAULT: f64 = 4.0;
/// Angular reach of a cathedral arch beyond the head (degrees).
pub const CATHEDRAL_SPAN_DEG: f64 = 35.0;

impl Shoulders {
    /// `true` when the shank is a plain band.
    pub fn is_plain(&self) -> bool {
        self.top_width.is_none()
            && self.top_thickness.is_none()
            && self.seat <= 0.0
            && self.cathedral <= 0.0
    }
}

/// Weight of the top at angle `a` from the top (1 at the top, 0 at the bottom), smooth.
fn top_weight(a: f64) -> f64 {
    ((1.0 + a.cos()) / 2.0).powi(2)
}

/// Closed mesh of a ring shank (axis Y, top towards +Z): inside diameter, width (along
/// Y) and thickness (radial), in mm.
pub fn shank(diameter: f64, width: f64, thickness: f64, profile: Profile) -> super::mesh::Piece {
    shank_with(diameter, width, thickness, profile, &Shoulders::default())
}

/// Profile of a band section in the plane (r, y), counter-clockwise.
fn section(r_in: f64, width: f64, thickness: f64, profile: Profile) -> Vec<(f64, f64)> {
    let n = 12;
    let mut prof: Vec<(f64, f64)> = Vec::new();
    let hw = width / 2.0;
    match profile {
        Profile::Flat => prof.extend([
            (r_in, -hw),
            (r_in + thickness, -hw),
            (r_in + thickness, hw),
            (r_in, hw),
        ]),
        Profile::HalfRound | Profile::Comfort => {
            let inner_bulge = if profile == Profile::Comfort {
                0.2 * thickness
            } else {
                0.0
            };
            let edge = 0.35 * thickness;
            // Côté intérieur (de y = +hw à −hw), puis dôme extérieur (de −hw à +hw).
            for i in 0..=n {
                let t = i as f64 / n as f64;
                let y = hw - 2.0 * hw * t;
                let bulge = inner_bulge * (1.0 - (2.0 * t - 1.0).powi(2));
                prof.push((r_in - bulge + inner_bulge, y));
            }
            // Le dôme part d'un chant de 35 % de l'épaisseur (avant : le chant manquait,
            // le bord de l'anneau finissait en lame ; doc 23, contrôle avant la fonte).
            for i in 0..=n {
                let t = i as f64 / n as f64;
                let y = -hw + 2.0 * hw * t;
                let dome = (1.0 - (2.0 * t - 1.0).powi(2)).max(0.0).sqrt();
                prof.push((r_in + inner_bulge + edge + (thickness - edge) * dome, y));
            }
        }
    }
    prof
}

/// [`shank`] with shoulders, a head seat and cathedral arches (doc 23, A-09): the width
/// and thickness go smoothly from the band (bottom) to `top_*` (top); the seat flattens
/// the top over its length; the arches rise on both sides of the opening
/// `cathedral_gap` and come back to the band `CATHEDRAL_SPAN_DEG` further.
pub fn shank_with(
    diameter: f64,
    width: f64,
    thickness: f64,
    profile: Profile,
    sh: &Shoulders,
) -> super::mesh::Piece {
    use kernel_api::gustave_math::Point3;
    let r_in = diameter / 2.0;
    let tw = sh.top_width.unwrap_or(width);
    let tt = sh.top_thickness.unwrap_or(thickness);
    let top_z = r_in + tt;
    // Assez de sections pour suivre les arches et le siège.
    let segments = if sh.is_plain() { 96 } else { 192 };
    let half_gap = (sh.cathedral_gap / 2.0).min(0.9 * top_z);
    let a_gap = (half_gap / top_z).asin();
    let span = CATHEDRAL_SPAN_DEG.to_radians();
    let rings: Vec<Vec<Point3>> = (0..segments)
        .map(|k| {
            let a = 2.0 * PI * k as f64 / segments as f64;
            let a_abs = if a > PI { 2.0 * PI - a } else { a };
            let w = top_weight(a_abs);
            let width_a = width + (tw - width) * w;
            let mut th = thickness + (tt - thickness) * w;
            // Siège plat : le dessus est mis de niveau sur sa longueur (le métal est
            // ajouté sous le plat), puis redescend à 45°.
            if sh.seat > 0.0 && a_abs < PI / 2.0 {
                let x = top_z * a_abs.tan();
                let flat = top_z / a_abs.cos() - (x - sh.seat / 2.0).max(0.0);
                th = th.max(flat - r_in);
            }
            // Arches de la cathédrale : nulles sous la tête, à leur hauteur au bord de
            // l'ouverture, revenues à l'anneau `span` plus loin.
            if sh.cathedral > 0.0 {
                let bump = if a_abs < a_gap {
                    (a_abs / a_gap).powi(2)
                } else if a_abs < a_gap + span {
                    let t = (a_abs - a_gap) / span;
                    (0.5 * (1.0 + (PI * t).cos())).powi(2)
                } else {
                    0.0
                };
                th += sh.cathedral * bump;
            }
            section(r_in, width_a, th, profile)
                .iter()
                .map(|&(r, y)| Point3::new(r * a.sin(), y, r * a.cos()))
                .collect()
        })
        .collect();
    super::mesh::loft(&rings, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_points_agree() {
        // US 7 ≈ 17,3 mm ≈ 54,4 mm ≈ UK N½ ≈ FR 54,5 ≈ CH 14,5 ≈ DE 17,3.
        let c = circumference(System::Us, "7").expect("us");
        assert!((c - 54.41).abs() < 0.05, "{c}");
        let s = sizes(c);
        assert_eq!(s.us, "7");
        assert_eq!(s.uk, "N½");
        assert_eq!(s.fr, "54.5");
        assert_eq!(s.de, "17.3");
        assert_eq!(circumference(System::Uk, "C"), Some(40.0));
        assert_eq!(circumference(System::Uk, "N 1/2"), Some(54.375));
        assert_eq!(circumference(System::Fr, "54"), Some(54.0));
        assert_eq!(circumference(System::Ch, "14"), Some(54.0));
        assert!(circumference(System::Uk, "Z+2").is_some());
        assert!(circumference(System::Fr, "abc").is_none());
        assert!(circumference(System::Fr, "5").is_none());
        assert_eq!(System::parse("ISO"), Some(System::Fr));
    }

    #[test]
    fn fractions_and_sizes_out_of_the_table() {
        // Doc 23, E-32 : « 7 1/2 » refusé en US ; FR 38 donnait CH « −2 » ; US 0 donnait
        // UK « A » sans signe d'approximation.
        let half = circumference(System::Us, "7.5").expect("7.5");
        for t in ["7 1/2", "7½", "7-1/2", "7,5"] {
            assert_eq!(circumference(System::Us, t), Some(half), "{t}");
        }
        assert_eq!(
            circumference(System::Us, "6 3/4"),
            circumference(System::Us, "6.75")
        );
        let s = sizes(38.0);
        assert_eq!(s.ch, "—");
        assert_eq!(s.jp, "—");
        let us0 = circumference(System::Us, "0").expect("us 0");
        assert_eq!(sizes(us0).uk, "—");
        assert_eq!(sizes(us0).us, "0");
    }

    #[test]
    fn shanks_are_closed_with_the_right_volume() {
        for p in [Profile::Flat, Profile::HalfRound, Profile::Comfort] {
            let s = shank(17.3, 2.5, 1.8, p);
            let m = s.mesh("R", 0).expect("mesh");
            assert!(m.edge_stats().is_closed_manifold(), "{p:?}");
            let v = m.volume();
            assert!(v > 0.0, "{p:?}");
            if p == Profile::Flat {
                // Anneau : π (R² − r²) × largeur.
                let exact = PI * ((8.65f64 + 1.8).powi(2) - 8.65f64.powi(2)) * 2.5;
                assert!((v / exact - 1.0).abs() < 0.01, "{v} vs {exact}");
            }
        }
    }
}
