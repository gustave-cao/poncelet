//! Small built-in material table (densities for mass properties).
//!
//! Densities are typical handbook values at room temperature; they are meant for
//! design-stage mass estimates, not for certification.

use serde::Serialize;

/// A material of the built-in table.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Material {
    /// Stable identifier stored in documents (e.g. `steel`).
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Density in g/cm³.
    pub density_g_cm3: f64,
    /// Accepted alternative spellings.
    pub aliases: &'static [&'static str],
    /// `general`, `gem` (gemstones, see [`crate::jewelry::stones`]) or `metal`
    /// (precious and jewellery metals).
    pub category: &'static str,
}

impl Material {
    /// Density in kg/mm³ (document base units).
    pub fn density(&self) -> f64 {
        g_cm3_to_base(self.density_g_cm3)
    }
}

/// Identifier of the default material (structural steel).
pub const DEFAULT_MATERIAL: &str = "steel";

/// The built-in materials.
pub const MATERIALS: &[Material] = &[
    Material {
        id: "steel",
        name: "Steel (structural, generic)",
        density_g_cm3: 7.85,
        aliases: &["acier", "s235", "s355"],
        category: "general",
    },
    Material {
        id: "aluminium-6061",
        name: "Aluminium 6061",
        density_g_cm3: 2.70,
        aliases: &["aluminium", "aluminum", "aluminum-6061", "al6061", "6061"],
        category: "general",
    },
    Material {
        id: "abs",
        name: "ABS (plastic)",
        density_g_cm3: 1.04,
        aliases: &[],
        category: "general",
    },
    Material {
        id: "pla",
        name: "PLA (plastic)",
        density_g_cm3: 1.24,
        aliases: &[],
        category: "general",
    },
    Material {
        id: "wood-oak",
        name: "Wood, oak",
        density_g_cm3: 0.75,
        aliases: &["oak", "chene", "chêne"],
        category: "general",
    },
    Material {
        id: "brass",
        name: "Brass",
        density_g_cm3: 8.50,
        aliases: &["laiton"],
        category: "general",
    },
    // Pierres et métaux de bijouterie (doc 22) : densités recoupées, voir
    // `jewelry/PROVENANCE.md`.
    Material {
        id: "diamond",
        name: "Diamond",
        density_g_cm3: 3.52,
        aliases: &["diamant"],
        category: "gem",
    },
    Material {
        id: "corundum",
        name: "Corundum (sapphire, ruby)",
        density_g_cm3: 4.00,
        aliases: &["sapphire", "ruby", "saphir", "rubis", "corindon"],
        category: "gem",
    },
    Material {
        id: "emerald",
        name: "Beryl: emerald",
        density_g_cm3: 2.72,
        aliases: &["emeraude", "émeraude", "beryl", "béryl"],
        category: "gem",
    },
    Material {
        id: "aquamarine",
        name: "Beryl: aquamarine",
        density_g_cm3: 2.70,
        aliases: &["aigue-marine"],
        category: "gem",
    },
    Material {
        id: "morganite",
        name: "Beryl: morganite",
        density_g_cm3: 2.80,
        aliases: &["morganite-beryl"],
        category: "gem",
    },
    Material {
        id: "quartz",
        name: "Quartz (amethyst, citrine)",
        density_g_cm3: 2.65,
        aliases: &["amethyst", "citrine", "améthyste", "amethyste"],
        category: "gem",
    },
    Material {
        id: "cubic-zirconia",
        name: "Cubic zirconia",
        density_g_cm3: 5.80,
        aliases: &["cz", "zircone", "oxyde-de-zirconium"],
        category: "gem",
    },
    Material {
        id: "zircon",
        name: "Zircon (high type)",
        density_g_cm3: 4.70,
        aliases: &["zircon-high"],
        category: "gem",
    },
    Material {
        id: "moissanite",
        name: "Moissanite",
        density_g_cm3: 3.22,
        aliases: &["carborundum"],
        category: "gem",
    },
    Material {
        id: "spinel",
        name: "Spinel",
        density_g_cm3: 3.60,
        aliases: &["spinelle"],
        category: "gem",
    },
    Material {
        id: "topaz",
        name: "Topaz",
        density_g_cm3: 3.53,
        aliases: &["topaze"],
        category: "gem",
    },
    Material {
        id: "garnet-almandine",
        name: "Garnet: almandine",
        density_g_cm3: 4.05,
        aliases: &["almandine", "grenat", "grenat-almandin", "garnet"],
        category: "gem",
    },
    Material {
        id: "garnet-pyrope",
        name: "Garnet: pyrope",
        density_g_cm3: 3.75,
        aliases: &["pyrope", "grenat-pyrope"],
        category: "gem",
    },
    Material {
        id: "tsavorite",
        name: "Garnet: grossular (tsavorite)",
        density_g_cm3: 3.61,
        aliases: &["grossular", "grossulaire"],
        category: "gem",
    },
    Material {
        id: "tourmaline",
        name: "Tourmaline",
        density_g_cm3: 3.06,
        aliases: &["tourmaline-elbaite"],
        category: "gem",
    },
    Material {
        id: "peridot",
        name: "Peridot",
        density_g_cm3: 3.34,
        aliases: &["péridot", "olivine"],
        category: "gem",
    },
    Material {
        id: "tanzanite",
        name: "Zoisite (tanzanite)",
        density_g_cm3: 3.35,
        aliases: &["zoisite"],
        category: "gem",
    },
    Material {
        id: "opal",
        name: "Opal",
        density_g_cm3: 2.10,
        aliases: &["opale"],
        category: "gem",
    },
    Material {
        id: "chrysoberyl",
        name: "Chrysoberyl (alexandrite)",
        density_g_cm3: 3.73,
        aliases: &["alexandrite", "chrysobéryl"],
        category: "gem",
    },
    Material {
        id: "gold-24k",
        name: "Gold 24 kt (999)",
        density_g_cm3: 19.32,
        aliases: &["or-24", "or-24k", "or-fin", "fine-gold", "24k"],
        category: "metal",
    },
    Material {
        id: "gold-22k",
        name: "Gold 22 kt yellow (916)",
        density_g_cm3: 17.75,
        aliases: &["or-22", "22k"],
        category: "metal",
    },
    Material {
        id: "gold-18k-yellow",
        name: "Gold 18 kt yellow (750)",
        density_g_cm3: 15.50,
        aliases: &[
            "or-18-jaune",
            "or-jaune",
            "18k",
            "or-18",
            "gold-18k",
            "yellow-gold",
        ],
        category: "metal",
    },
    // Or gris 18 ct : au palladium (le cas courant en Europe, 15,8 à 16,3 g/cm³) ou au
    // nickel (14,8 g/cm³). Fiches d'alliage Cooksongold ; doc 23, E-07.
    Material {
        id: "gold-18k-white",
        name: "Gold 18 kt white, palladium (750)",
        density_g_cm3: 16.0,
        aliases: &[
            "or-18-gris",
            "or-gris",
            "or-blanc",
            "white-gold",
            "or-gris-palladie",
            "gold-18k-white-palladium",
        ],
        category: "metal",
    },
    Material {
        id: "gold-18k-white-nickel",
        name: "Gold 18 kt white, nickel (750)",
        density_g_cm3: 14.8,
        aliases: &["or-gris-nickel", "or-18-gris-nickel"],
        category: "metal",
    },
    Material {
        id: "gold-18k-rose",
        name: "Gold 18 kt rose (750)",
        density_g_cm3: 15.15,
        aliases: &["or-18-rose", "or-rose", "rose-gold", "red-gold"],
        category: "metal",
    },
    Material {
        id: "gold-14k-yellow",
        name: "Gold 14 kt yellow (585)",
        density_g_cm3: 13.10,
        aliases: &["or-14", "14k", "gold-14k"],
        category: "metal",
    },
    Material {
        id: "gold-14k-white",
        name: "Gold 14 kt white (585)",
        density_g_cm3: 12.70,
        aliases: &["or-14-gris", "or-14-blanc"],
        category: "metal",
    },
    Material {
        id: "gold-9k",
        name: "Gold 9 kt yellow (375)",
        density_g_cm3: 11.10,
        aliases: &["or-9", "9k", "or-375"],
        category: "metal",
    },
    Material {
        id: "silver-925",
        name: "Sterling silver 925",
        density_g_cm3: 10.40,
        aliases: &["argent", "argent-925", "sterling", "silver"],
        category: "metal",
    },
    Material {
        id: "platinum-950",
        name: "Platinum 950 (Pt/Ru)",
        density_g_cm3: 20.70,
        aliases: &["platine", "platine-950", "platinum", "pt950"],
        category: "metal",
    },
    Material {
        id: "palladium-950",
        name: "Palladium 950",
        density_g_cm3: 11.80,
        aliases: &["palladium", "pd950"],
        category: "metal",
    },
    Material {
        id: "titanium",
        name: "Titanium (grade 2)",
        density_g_cm3: 4.51,
        aliases: &["titane"],
        category: "metal",
    },
];

/// Converts g/cm³ to kg/mm³.
pub fn g_cm3_to_base(v: f64) -> f64 {
    v * 1e-6
}

/// Converts kg/mm³ to g/cm³.
pub fn base_to_g_cm3(v: f64) -> f64 {
    v * 1e6
}

/// Looks a material up by identifier or alias (case-insensitive; `_` and spaces are
/// treated as `-`).
pub fn material(name: &str) -> Option<&'static Material> {
    let key: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c == '_' || c == ' ' { '-' } else { c })
        .collect();
    MATERIALS
        .iter()
        .find(|m| m.id == key || m.aliases.contains(&key.as_str()))
}

/// Error message for an unknown material, listing the known ones.
pub fn unknown_material(name: &str) -> String {
    let known: Vec<&str> = MATERIALS.iter().map(|m| m.id).collect();
    format!(
        "unknown material `{name}` (known: {}); or set a `density` instead",
        known.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_by_id_and_alias() {
        assert_eq!(material("Steel").map(|m| m.id), Some("steel"));
        assert_eq!(material("aluminum").map(|m| m.id), Some("aluminium-6061"));
        assert_eq!(material("wood_oak").map(|m| m.id), Some("wood-oak"));
        assert!(material("unobtainium").is_none());
        let steel = material(DEFAULT_MATERIAL).expect("steel");
        assert!((steel.density() - 7.85e-6).abs() < 1e-15);
        assert!(unknown_material("x").contains("brass"));
    }
}
