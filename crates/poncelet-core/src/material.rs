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
    },
    Material {
        id: "aluminium-6061",
        name: "Aluminium 6061",
        density_g_cm3: 2.70,
        aliases: &["aluminium", "aluminum", "aluminum-6061", "al6061", "6061"],
    },
    Material {
        id: "abs",
        name: "ABS (plastic)",
        density_g_cm3: 1.04,
        aliases: &[],
    },
    Material {
        id: "pla",
        name: "PLA (plastic)",
        density_g_cm3: 1.24,
        aliases: &[],
    },
    Material {
        id: "wood-oak",
        name: "Wood, oak",
        density_g_cm3: 0.75,
        aliases: &["oak", "chene", "chêne"],
    },
    Material {
        id: "brass",
        name: "Brass",
        density_g_cm3: 8.50,
        aliases: &["laiton"],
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
