//! Automatic choice of the thread that best suits a measured face
//! (`design.thread.suggest`, doc 19 R-1001).
//!
//! Conception (français) : la proposition part de la face mesurée (diamètre au milieu,
//! conicité, intérieur / extérieur). Face cylindrique : famille demandée (celle du
//! document ou du dialogue) ou, à défaut, métrique ISO à pas gros ; diamètre de
//! référence = diamètre nominal pour un arbre ; pour un trou, deux conventions
//! nommées (revue doc 19, lot H2, R-1556) : **avant-trou** (le trou est percé au
//! diamètre de taraudage, convention par défaut des outils de CAO) et **trou au
//! nominal** (le trou est modélisé au diamètre de la vis). Chaque candidat dit sa
//! convention ; la liste ne garde qu'une meilleure proposition « au nominal » (si elle
//! convient), placée après la meilleure à l'avant-trou sauf si celle-ci ne convient pas
//! ou s'écarte davantage, puis les autres tailles à l'avant-trou. Face conique 1:16 :
//! ISO 7 (R, ou Rc pour un trou) et NPT, au diamètre de jauge. Les candidats sont classés par écart absolu ; à égalité, une
//! mise aux cotes par **enlèvement** (arbre trop gros, trou trop petit) passe avant un
//! **ajout** de matière, puis l'ordre des tables (tri stable : résultat déterministe).
//! Chaque candidat dit s'il convient tel quel (zones de [`super::check`]) et, sinon,
//! quelle mise aux cotes ferait l'affaire (diamètre visé : nominal pour un arbre,
//! avant-trou pour un trou). Les filetages coniques ne sont pas mis aux cotes (le cône
//! se crée avec `create_taper`). La proposition n'est jamais un verrou.

use super::check::diameter_fits;
use super::{FAMILIES, Family, ThreadSpec, all_specs};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How a face is brought to the size of its thread (`sizing`, R-1002).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SizingAction {
    /// Shaft too big: turned down to the major diameter.
    Remove,
    /// Shaft too small: material added up to the major diameter.
    Add,
    /// Hole too small: bored to the tap drill diameter.
    Bore,
    /// Hole too big: filled, then drilled at the tap drill diameter.
    Fill,
}

impl SizingAction {
    /// Identifier (`remove`, `add`, `bore`, `fill`).
    pub fn as_str(self) -> &'static str {
        match self {
            SizingAction::Remove => "remove",
            SizingAction::Add => "add",
            SizingAction::Bore => "bore",
            SizingAction::Fill => "fill",
        }
    }

    /// `true` when material is removed.
    pub fn removes(self) -> bool {
        matches!(self, SizingAction::Remove | SizingAction::Bore)
    }
}

/// Sizing of a face for a thread.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FaceSizing {
    /// What is done.
    pub action: SizingAction,
    /// Face diameter before (mm).
    pub from_diameter_mm: f64,
    /// Face diameter after (mm): major diameter (shaft) or tap drill (hole).
    pub to_diameter_mm: f64,
}

/// Diameter a candidate is compared with (revue doc 19, lot H2, R-1556).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SuggestReference {
    /// Major diameter of a shaft.
    Major,
    /// Tap drill diameter: the hole is drilled for tapping.
    TapDrill,
    /// Nominal diameter: the hole is modelled at the size of the screw.
    Nominal,
    /// Gauge diameter of a taper thread.
    Gauge,
}

impl SuggestReference {
    /// Identifier (`major`, `tap_drill`, `nominal`, `gauge`).
    pub fn as_str(self) -> &'static str {
        match self {
            SuggestReference::Major => "major",
            SuggestReference::TapDrill => "tap_drill",
            SuggestReference::Nominal => "nominal",
            SuggestReference::Gauge => "gauge",
        }
    }
}

/// A candidate thread for a face, best first in [`suggest`].
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ThreadSuggestion {
    /// Family identifier (`metric-coarse`, `rc`, `npt`…).
    pub family: String,
    /// Table row, usable as `designation` (`M10x1.5`, `Rc 1/2`).
    pub designation: String,
    /// Diameter the face is compared with (mm): major diameter of a shaft, tap drill
    /// or nominal diameter of a hole, gauge diameter of a taper thread.
    pub reference_diameter_mm: f64,
    /// What `reference_diameter_mm` is (the convention of a hole).
    pub reference: SuggestReference,
    /// Measured face diameter (mm).
    pub face_diameter_mm: f64,
    /// Face diameter minus the reference (mm).
    pub deviation_mm: f64,
    /// The face fits the thread as it is (accepted diameters of the default class).
    pub fits: bool,
    /// Sizing that would make it fit (parallel threads only; `None` when it fits).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sizing: Option<FaceSizing>,
}

/// Taper of a face considered conical (on the diameter).
const TAPER_MIN: f64 = 0.004;

/// Sizing of a face of diameter `d` for a parallel row (`None` when it fits), for a
/// cosmetic thread ([`sizing_for_repr`] with `modeled = false`).
pub fn sizing_for(spec: &ThreadSpec, internal: bool, d: f64, tol: f64) -> Option<FaceSizing> {
    sizing_for_repr(spec, internal, d, tol, false)
}

/// `true` when a face of diameter `d` fits the thread as it is, for its representation:
/// a modelled tapping needs a hole in the zone of the minor diameter (up to the tap
/// drill); a hole modelled at the nominal diameter suits a cosmetic tapping only (lot
/// J3, FIL4-2).
pub fn fits_repr(spec: &ThreadSpec, internal: bool, d: f64, tol: f64, modeled: bool) -> bool {
    let class = spec.family.default_class(internal);
    if modeled && internal && spec.taper.is_none() {
        return super::check::accepted_diameters(spec, internal, class)
            .first()
            .is_some_and(|(lo, hi)| d >= lo - tol && d <= hi + tol);
    }
    diameter_fits(spec, internal, class, d, tol)
}

/// Sizing of a face of diameter `d` for a parallel row (`None` when it fits as it is,
/// [`fits_repr`]); `modeled`: the thread is cut in the solid, a hole at the nominal
/// diameter is filled then drilled at the tap drill (lot J3, FIL4-2).
pub fn sizing_for_repr(
    spec: &ThreadSpec,
    internal: bool,
    d: f64,
    tol: f64,
    modeled: bool,
) -> Option<FaceSizing> {
    if spec.taper.is_some() || fits_repr(spec, internal, d, tol, modeled) {
        return None;
    }
    let (action, to) = if internal {
        let to = spec.tap_drill_mm;
        (
            if d < to {
                SizingAction::Bore
            } else {
                SizingAction::Fill
            },
            to,
        )
    } else {
        let to = spec.major_mm;
        (
            if d > to {
                SizingAction::Remove
            } else {
                SizingAction::Add
            },
            to,
        )
    };
    Some(FaceSizing {
        action,
        from_diameter_mm: d,
        to_diameter_mm: to,
    })
}

/// Candidate of `spec` for a face of diameter `d`; `nominal` compares a hole with the
/// nominal diameter instead of the tap drill; `modeled`: fit and sizing of a modelled
/// thread ([`fits_repr`]).
fn candidate(
    spec: &ThreadSpec,
    internal: bool,
    d: f64,
    tol: f64,
    nominal: bool,
    modeled: bool,
) -> ThreadSuggestion {
    let (reference, kind) = match spec.taper {
        Some(t) if internal => (
            t.gauge_major_mm - spec.major_to_minor(),
            SuggestReference::Gauge,
        ),
        Some(t) => (t.gauge_major_mm, SuggestReference::Gauge),
        None if internal && nominal => (spec.major_mm, SuggestReference::Nominal),
        None if internal => (spec.tap_drill_mm, SuggestReference::TapDrill),
        None => (spec.major_mm, SuggestReference::Major),
    };
    ThreadSuggestion {
        family: spec.family.id().into(),
        designation: spec.row_name(),
        reference_diameter_mm: reference,
        reference: kind,
        face_diameter_mm: d,
        deviation_mm: d - reference,
        fits: fits_repr(spec, internal, d, tol, modeled),
        sizing: sizing_for_repr(spec, internal, d, tol, modeled),
    }
}

/// Ranks candidates: absolute deviation (µm), then fits / removal / addition, then
/// table order (stable sort).
fn rank(v: &mut [ThreadSuggestion]) {
    let key = |s: &ThreadSuggestion| {
        let dev = (s.deviation_mm.abs() * 1000.0).round() as i64;
        let action = match s.sizing {
            None if s.fits => 0,
            None => 3,
            Some(z) if z.action.removes() => 1,
            Some(_) => 2,
        };
        (dev, action)
    };
    v.sort_by_key(key);
}

/// Candidate threads for a face of diameter `d` (mm, at the middle of the face), hole
/// or shaft, with a taper on the diameter `taper`; `family` is the preferred family
/// (document or dialog), `tol` the modelling tolerance on diameters. Best first;
/// empty for a conical face that is not 1:16. Fits and sizings of a cosmetic thread
/// ([`suggest_repr`]).
pub fn suggest(
    d: f64,
    internal: bool,
    taper: f64,
    family: Option<Family>,
    tol: f64,
) -> Vec<ThreadSuggestion> {
    suggest_repr(d, internal, taper, family, tol, false)
}

/// [`suggest`] for a thread of the given representation: with `modeled`, the hole at
/// the nominal diameter is still proposed but does not fit as it is (it will be filled
/// and drilled at the tap drill, lot J3, FIL4-2), so that the list and the check of the
/// thread agree.
pub fn suggest_repr(
    d: f64,
    internal: bool,
    taper: f64,
    family: Option<Family>,
    tol: f64,
    modeled: bool,
) -> Vec<ThreadSuggestion> {
    let tol = tol.max(1e-3);
    let mut out: Vec<ThreadSuggestion> = Vec::new();
    if taper.abs() > TAPER_MIN {
        if (taper.abs() - 1.0 / 16.0).abs() > TAPER_MIN {
            return out;
        }
        let iso7 = if internal { Family::Rc } else { Family::R };
        let families: Vec<Family> = match family {
            Some(Family::Npt) => vec![Family::Npt],
            Some(Family::R | Family::Rc | Family::Rp) => vec![iso7],
            _ => vec![iso7, Family::Npt],
        };
        out = all_specs()
            .iter()
            .filter(|s| families.contains(&s.family))
            .map(|s| candidate(s, internal, d, tol, false, modeled))
            .collect();
        rank(&mut out);
        out.truncate(6);
        return out;
    }
    // Famille préférée (cylindre) : celle demandée si elle est cylindrique, sinon le
    // métrique ISO à pas gros ; R demandé pour un trou : Rp (EN 10226-1).
    let preferred = match family {
        Some(Family::R) if internal => Family::Rp,
        Some(f) if !f.tapered() && f != Family::Custom && f.allows(internal) => f,
        _ => Family::MetricCoarse,
    };
    let mut best: Vec<ThreadSuggestion> = all_specs()
        .iter()
        .filter(|s| s.family == preferred)
        .map(|s| candidate(s, internal, d, tol, false, modeled))
        .collect();
    rank(&mut best);
    if internal {
        // Trou au nominal : une seule proposition, la meilleure, si elle convient ; avant
        // la meilleure à l'avant-trou seulement si celle-ci ne convient pas ou s'écarte
        // davantage (à égalité, l'avant-trou d'abord).
        let mut nominal: Vec<ThreadSuggestion> = all_specs()
            .iter()
            .filter(|s| s.family == preferred)
            // Au nominal : la face convient à un taraudage cosmétique ; modélisé, elle
            // sera remplie puis percée (proposition gardée, non conforme telle quelle).
            .filter(|s| diameter_fits(s, internal, s.family.default_class(internal), d, tol))
            .map(|s| candidate(s, internal, d, tol, true, modeled))
            .collect();
        rank(&mut nominal);
        if let Some(n) = nominal.into_iter().next() {
            best.retain(|c| c.designation != n.designation);
            let key =
                |c: &ThreadSuggestion| (!c.fits, (c.deviation_mm.abs() * 1000.0).round() as i64);
            let at = usize::from(best.first().is_some_and(|b| key(b) <= key(&n)));
            best.insert(at.min(best.len()), n);
        }
    }
    best.truncate(6);
    // Autres familles cylindriques : seulement les tailles qui conviennent telles quelles.
    let mut others: Vec<ThreadSuggestion> = FAMILIES
        .iter()
        .filter(|f| **f != preferred && !f.tapered() && f.allows(internal))
        .flat_map(|f| all_specs().iter().filter(move |s| s.family == *f))
        .map(|s| candidate(s, internal, d, tol, false, modeled))
        // Trou : à l'avant-trou seulement (une seule proposition au nominal, ci-dessus) ;
        // une taille dont l'avant-trou s'écarte d'un demi-millimètre ou plus ne
        // conviendrait qu'au nominal.
        .filter(|c| c.fits && (!internal || c.deviation_mm.abs() < 0.5))
        .collect();
    rank(&mut others);
    others.truncate(4);
    best.extend(others);
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(d: f64, internal: bool, taper: f64) -> ThreadSuggestion {
        suggest(d, internal, taper, None, 0.01)
            .into_iter()
            .next()
            .expect("a suggestion")
    }

    #[test]
    fn shafts_and_holes_get_the_closest_metric_size() {
        let s = first(10.0, false, 0.0);
        assert_eq!(s.designation, "M10x1.5");
        assert!(s.fits && s.sizing.is_none());
        let s = first(9.8, false, 0.0);
        assert_eq!(s.designation, "M10x1.5");
        assert!(s.fits);
        assert!((s.deviation_mm + 0.2).abs() < 1e-9);
        // Ø11 : M10 (enlèvement) passe avant M12 (ajout) à écart égal.
        let s = first(11.0, false, 0.0);
        assert_eq!(s.designation, "M10x1.5");
        assert!(!s.fits);
        assert_eq!(
            s.sizing,
            Some(FaceSizing {
                action: SizingAction::Remove,
                from_diameter_mm: 11.0,
                to_diameter_mm: 10.0
            })
        );
        let s = first(8.5, true, 0.0);
        assert_eq!(s.designation, "M10x1.5");
        assert!(s.fits);
        let s = first(8.3, true, 0.0);
        assert_eq!(s.designation, "M10x1.5");
        assert_eq!(s.sizing.map(|z| z.action), Some(SizingAction::Bore));
        // Trou Ø8 : M8 modélisé au nominal (M10 demanderait d'aléser à 8,5).
        let s = first(8.0, true, 0.0);
        assert_eq!(s.designation, "M8x1.25");
        assert_eq!(s.reference, SuggestReference::Nominal);
    }

    #[test]
    fn a_hole_names_its_two_conventions_once_each() {
        // Revue doc 19, lot H2 (R-1556) : trou Ø12. M14 (avant-trou 12) d'abord, puis M12
        // au nominal ; une seule proposition au nominal, les autres à l'avant-trou.
        let list = suggest(12.0, true, 0.0, None, 0.01);
        assert_eq!(list[0].designation, "M14x2", "{list:?}");
        assert_eq!(list[0].reference, SuggestReference::TapDrill);
        assert!(list[0].fits);
        assert_eq!(list[1].designation, "M12x1.75", "{list:?}");
        assert_eq!(list[1].reference, SuggestReference::Nominal);
        let nominal = list
            .iter()
            .filter(|c| c.reference == SuggestReference::Nominal)
            .count();
        assert_eq!(nominal, 1, "{list:?}");
        let names: Vec<&str> = list.iter().map(|c| c.designation.as_str()).collect();
        let mut unique = names.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), names.len(), "{names:?}");
        // L'écart de chaque ligne se mesure sur la référence qu'elle nomme.
        for c in &list {
            assert!((c.deviation_mm - (c.face_diameter_mm - c.reference_diameter_mm)).abs() < 1e-9);
        }
        // Un arbre n'a qu'une convention.
        assert!(
            suggest(12.0, false, 0.0, None, 0.01)
                .iter()
                .all(|c| c.reference == SuggestReference::Major)
        );
    }

    #[test]
    fn conical_faces_get_pipe_tapers_and_the_order_is_stable() {
        let rc = crate::threads::lookup(Family::Rc, "1/2", None, None).expect("Rc 1/2");
        let d = rc.taper.expect("taper").gauge_major_mm - rc.major_to_minor();
        let s = first(d, true, 1.0 / 16.0);
        assert_eq!(s.designation, "Rc 1/2");
        assert!(s.sizing.is_none());
        assert!(suggest(10.0, false, 0.2, None, 0.01).is_empty());
        let a = suggest(11.0, false, 0.0, None, 0.01);
        let b = suggest(11.0, false, 0.0, None, 0.01);
        assert_eq!(a, b);
        // Famille demandée : UNC.
        let u = suggest(6.35, false, 0.0, Some(Family::Unc), 0.01);
        assert_eq!(u[0].designation, "1/4-20 UNC");
    }
}
