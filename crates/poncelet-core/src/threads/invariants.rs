//! Invariants checked on every table row (doc 16 §6.2) — by the tests in CI and by
//! `design.thread.report` at run time.
//!
//! Conception (français) : chaque ligne doit respecter l'ordre d < d2 < d1 inversé
//! (d1 < d2 < d), un avant-trou compris entre le diamètre intérieur (au petit bout
//! pour un conique) et le diamètre extérieur et situé dans la zone du diamètre
//! intérieur de la classe par défaut, des sources connues (deux au moins pour
//! « recoupé »), des données de conicité 1:16 cohérentes, des désignations relues sur
//! la même ligne et des limites ordonnées qui ne dépassent pas le profil de base.

use super::family::{Status, source};
use super::{Family, Hand, ThreadSpec, all_specs, parse_designation};

/// Violations of the invariants by one row (empty when the row is sound).
pub fn row_violations(s: &ThreadSpec) -> Vec<String> {
    let n = s.row_name();
    let mut out = Vec::new();
    let mut fail = |m: String| out.push(format!("{n}: {m}"));
    if !(s.pitch_mm > 0.0 && s.major_mm > 0.0) {
        fail("pitch and diameter must be positive".into());
    }
    let (d, d2, d1) = (s.major_mm, s.pitch_diameter_mm(), s.minor_diameter_mm());
    if !(d1 < d2 && d2 < d) {
        fail("d1 < d2 < d does not hold".into());
    }
    let lo = match s.taper {
        Some(t) => {
            t.gauge_major_mm
                - s.family.form().major_to_minor(s.pitch_mm)
                - t.gauge_length_mm * t.ratio
        }
        None => d1,
    };
    if !(s.tap_drill_mm > lo - 0.5 && s.tap_drill_mm < d) {
        fail(format!(
            "tap drill {} outside ({lo:.3}, {d:.3})",
            s.tap_drill_mm
        ));
    }
    if s.tap_drill_practice.is_empty() {
        fail("no tap drill practice".into());
    }
    for id in &s.sources {
        if source(id).is_none() {
            fail(format!("unknown source {id}"));
        }
    }
    if s.status >= Status::CrossChecked && s.sources.len() < 2 {
        fail("cross-checked with fewer than two sources".into());
    }
    if s.family.tapered() != s.taper.is_some() {
        fail("taper data does not match the family".into());
    }
    if let Some(t) = s.taper {
        if (t.ratio - 1.0 / 16.0).abs() > 1e-12 {
            fail("taper is not 1:16".into());
        }
        if !(t.gauge_length_mm > 0.0 && t.gauge_tolerance_mm > 0.0) {
            fail("gauge length and tolerance must be positive".into());
        }
        if t.useful_length_min_mm > t.useful_length_mm + 1e-9 {
            fail("minimum useful length above the useful length".into());
        }
    }
    for internal in [true, false] {
        if !s.family.allows(internal) {
            continue;
        }
        for class in s.family.classes(internal) {
            let text = s.designation(internal, class, Hand::Right, 1);
            match parse_designation(&text) {
                Ok(p) if p.spec.row_name() == n => {}
                Ok(p) => fail(format!("`{text}` reads back as {}", p.spec.row_name())),
                Err(e) => fail(format!("`{text}` does not read back: {e}")),
            }
            let lh = s.designation(internal, class, Hand::Left, 1);
            if !parse_designation(&lh).is_ok_and(|p| p.hand == Hand::Left) {
                fail(format!("`{lh}` does not read back as left hand"));
            }
            let Ok(l) = s.limits(internal, class) else {
                continue;
            };
            for r in [l.major, l.pitch, l.minor].into_iter().flatten() {
                if r.min > r.max {
                    fail(format!("{text}: limits out of order {r:?}"));
                }
            }
            if internal {
                if let Some(m) = l.minor
                    && *class == s.family.default_class(true)
                    && !(s.tap_drill_mm >= m.min - 1e-3 && s.tap_drill_mm <= m.max + 1e-3)
                {
                    fail(format!(
                        "{text}: tap drill {} outside the minor zone {:.3}–{:.3}",
                        s.tap_drill_mm, m.min, m.max
                    ));
                }
                if let Some(p) = l.pitch
                    && s.family != Family::Rp
                    && p.min < d2 - 1.5e-3
                {
                    fail(format!("{text}: D2 min below basic"));
                }
            } else {
                if let Some(m) = l.major
                    && m.max > d + 1e-9
                {
                    fail(format!("{text}: d max above basic"));
                }
                if let Some(p) = l.pitch
                    && p.max > d2 + 1.5e-3
                {
                    fail(format!("{text}: d2 max above basic"));
                }
            }
        }
    }
    out
}

/// Violations over every row, duplicates included.
pub fn all_violations() -> Vec<String> {
    let mut names = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for s in all_specs() {
        if !names.insert(s.row_name()) {
            out.push(format!("{}: duplicate row", s.row_name()));
        }
        out.extend(row_violations(s));
    }
    out
}
