//! Gem materials: optical data next to the densities of [`crate::MATERIALS`].
//!
//! Conception (français) : la densité de chaque pierre vit dans la table générale des
//! matières (catégorie `gem`), pour que la masse d'un corps « pierre » se calcule comme
//! celle de n'importe quel corps. Ce module y ajoute l'indice de réfraction (valeur
//! typique recoupée, voir `PROVENANCE.md`) et l'angle critique qui en découle, utile
//! pour juger un angle de pavillon : sous l'angle critique, la lumière « fuit ».

use crate::material::{MATERIALS, Material, material};
use serde::Serialize;

/// Optical and physical data of a gem material.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Stone {
    /// Material identifier (see design.material.list).
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Specific gravity (density, g/cm³).
    pub sg: f64,
    /// Refractive index (typical value).
    pub ri: f64,
    /// Critical angle (degrees): `asin(1 / ri)`.
    pub critical_angle_deg: f64,
}

/// Default gem material.
pub const DEFAULT_STONE: &str = "diamond";

/// Specific gravity of diamond, the reference of the trade weight formulas.
pub const DIAMOND_SG: f64 = 3.52;

// Indices de réfraction typiques (milieu de la plage publiée), voir PROVENANCE.md.
const RI: &[(&str, f64)] = &[
    ("diamond", 2.418),
    ("corundum", 1.77),
    ("emerald", 1.58),
    ("aquamarine", 1.58),
    ("morganite", 1.59),
    ("quartz", 1.548),
    ("cubic-zirconia", 2.16),
    ("zircon", 1.95),
    ("moissanite", 2.65),
    ("spinel", 1.718),
    ("topaz", 1.62),
    ("garnet-almandine", 1.79),
    ("garnet-pyrope", 1.74),
    ("tsavorite", 1.74),
    ("tourmaline", 1.63),
    ("peridot", 1.67),
    ("tanzanite", 1.695),
    ("opal", 1.45),
    ("chrysoberyl", 1.75),
];

/// French name of a gem or metal of the jewellery tools (the material identifier when
/// unknown): « saphir ou rubis (corindon) », « Or 18 carats jaune »… Used by the printed
/// sheets (doc 23, E-25).
pub fn name_fr(id: &str) -> &str {
    match id {
        "diamond" => "diamant",
        "corundum" => "saphir ou rubis (corindon)",
        "emerald" => "émeraude (béryl)",
        "aquamarine" => "aigue-marine (béryl)",
        "morganite" => "morganite (béryl)",
        "quartz" => "quartz (améthyste, citrine)",
        "cubic-zirconia" => "oxyde de zirconium",
        "zircon" => "zircon",
        "moissanite" => "moissanite",
        "spinel" => "spinelle",
        "topaz" => "topaze",
        "garnet-almandine" => "grenat almandin",
        "garnet-pyrope" => "grenat pyrope",
        "tsavorite" => "grenat tsavorite",
        "tourmaline" => "tourmaline",
        "peridot" => "péridot",
        "tanzanite" => "tanzanite (zoïsite)",
        "opal" => "opale",
        "chrysoberyl" => "chrysobéryl",
        "gold-24k" => "or 24 carats",
        "gold-22k" => "or 22 carats jaune",
        "gold-18k-yellow" => "or 18 carats jaune",
        "gold-18k-white" => "or 18 carats gris au palladium",
        "gold-18k-white-nickel" => "or 18 carats gris au nickel",
        "gold-18k-rose" => "or 18 carats rose",
        "gold-14k-yellow" => "or 14 carats jaune",
        "gold-14k-white" => "or 14 carats gris",
        "gold-9k" => "or 9 carats jaune",
        "silver-925" => "argent 925",
        "platinum-950" => "platine 950",
        "palladium-950" => "palladium 950",
        "titanium" => "titane",
        other => other,
    }
}

fn stone_of(m: &Material) -> Stone {
    let ri = RI
        .iter()
        .find(|(id, _)| *id == m.id)
        .map_or(1.5, |(_, n)| *n);
    Stone {
        id: m.id,
        name: m.name,
        sg: m.density_g_cm3,
        ri,
        critical_angle_deg: (1.0 / ri).asin().to_degrees(),
    }
}

/// Every gem material.
pub fn stones() -> Vec<Stone> {
    MATERIALS
        .iter()
        .filter(|m| m.category == "gem")
        .map(stone_of)
        .collect()
}

/// Looks a gem material up by identifier or alias; any other material of the table
/// (a metal, a plastic for a test print) is accepted with a refractive index of 1.5.
pub fn stone(name: &str) -> Option<Stone> {
    material(name).map(stone_of)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_gem_has_an_index_and_aliases_work() {
        let all = stones();
        assert!(all.len() >= 19);
        for s in &all {
            assert!(RI.iter().any(|(id, _)| *id == s.id), "{} has no RI", s.id);
            assert!(s.sg > 1.5 && s.sg < 7.0);
        }
        assert_eq!(stone("saphir").map(|s| s.id), Some("corundum"));
        assert_eq!(stone("Or 18 jaune").map(|s| s.id), Some("gold-18k-yellow"));
        assert_eq!(stone("argent 925").map(|s| s.id), Some("silver-925"));
        let d = stone(DEFAULT_STONE).expect("diamond");
        assert!((d.critical_angle_deg - 24.4).abs() < 0.1);
        assert_eq!(d.sg, DIAMOND_SG);
    }
}
