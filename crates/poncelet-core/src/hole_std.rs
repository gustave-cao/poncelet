//! Standard hole dimensions of the hole wizard (ISO metric screws).
//!
//! Conception (français) : tables de données séparées de la fonction de perçage, pour
//! pouvoir en ajouter d'autres (vis à tête cylindrique basse, pouces…). Valeurs :
//! - trous de passage : **ISO 273** (séries fine / moyenne / large) ;
//! - lamages pour vis à tête cylindrique à six pans creux **ISO 4762** : diamètres de
//!   la série de **DIN 974-1** pour ISO 4762 sans rondelle ; profondeur par défaut =
//!   hauteur de tête maximale `k` de l'ISO 4762 (`k = d`), tête affleurante ;
//! - fraisures à 90° : **ISO 15065** (vis à tête fraisée ISO 2009, ISO 7046, ISO 10642)
//!   de M2 à M10 ; au-delà, diamètre de tête théorique maximal de l'**ISO 10642**
//!   (M12, M16, M20).
//!
//! **Tables non relues contre la norme** (décision humaine en attente, comme les autres
//! tables de pièces normalisées) : les valeurs viennent de la mémoire des séries usuelles,
//! aucune n'a été recopiée d'un texte normatif ni vérifiée contre lui. Chaque valeur est
//! seulement une proposition : le perçage la prend quand le champ est vide, et l'utilisateur
//! peut la remplacer (`cbore_diameter`, `cbore_depth`, `csink_diameter`, `csink_angle`).
//! Depuis le lot K3 (ADR-0028), ces propositions servent quelle que soit la nature du trou
//! (passage de vis, taraudé, simple avec une taille) : la taille de vis donne le lamage
//! (tête cylindrique ISO 4762) et la fraisure (tête fraisée ISO 10642).

/// `false` until a human has checked [`SCREW_HOLES`] against the standards; shown by the
/// hole dialog next to the proposed values.
pub const TABLES_REVIEWED: bool = false;

/// Clearance hole series of ISO 273.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// Fine series (close fit).
    Close,
    /// Medium series (default).
    Normal,
    /// Coarse series (loose fit).
    Loose,
}

impl std::str::FromStr for Fit {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "close" | "fine" => Ok(Fit::Close),
            "normal" | "medium" | "" => Ok(Fit::Normal),
            "loose" | "coarse" => Ok(Fit::Loose),
            other => Err(format!(
                "unknown fit `{other}` (expected close, normal or loose — ISO 273 series)"
            )),
        }
    }
}

/// Dimensions of one screw size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrewHoles {
    /// Size, e.g. `M6`.
    pub name: &'static str,
    /// ISO 273 clearance diameters: fine, medium, coarse (mm).
    pub clearance: [f64; 3],
    /// Counterbore diameter for ISO 4762 (DIN 974-1) (mm).
    pub cbore_diameter: f64,
    /// Counterbore depth: ISO 4762 maximum head height `k` (mm).
    pub cbore_depth: f64,
    /// 90° countersink diameter (ISO 15065 / ISO 10642), if standardised here (mm).
    pub csink_diameter: Option<f64>,
}

impl ScrewHoles {
    /// Clearance diameter for a fit.
    pub fn clearance(&self, fit: Fit) -> f64 {
        match fit {
            Fit::Close => self.clearance[0],
            Fit::Normal => self.clearance[1],
            Fit::Loose => self.clearance[2],
        }
    }
}

/// ISO 273 clearance holes, DIN 974-1 counterbores for ISO 4762, ISO 15065 countersinks.
pub const SCREW_HOLES: &[ScrewHoles] = &[
    ScrewHoles {
        name: "M2",
        clearance: [2.2, 2.4, 2.6],
        cbore_diameter: 4.3,
        cbore_depth: 2.0,
        csink_diameter: Some(4.6),
    },
    ScrewHoles {
        name: "M2.5",
        clearance: [2.7, 2.9, 3.1],
        cbore_diameter: 5.0,
        cbore_depth: 2.5,
        csink_diameter: Some(5.7),
    },
    ScrewHoles {
        name: "M3",
        clearance: [3.2, 3.4, 3.6],
        cbore_diameter: 6.0,
        cbore_depth: 3.0,
        csink_diameter: Some(6.5),
    },
    ScrewHoles {
        name: "M4",
        clearance: [4.3, 4.5, 4.8],
        cbore_diameter: 8.0,
        cbore_depth: 4.0,
        csink_diameter: Some(8.6),
    },
    ScrewHoles {
        name: "M5",
        clearance: [5.3, 5.5, 5.8],
        cbore_diameter: 10.0,
        cbore_depth: 5.0,
        csink_diameter: Some(10.4),
    },
    ScrewHoles {
        name: "M6",
        clearance: [6.4, 6.6, 7.0],
        cbore_diameter: 11.0,
        cbore_depth: 6.0,
        csink_diameter: Some(12.4),
    },
    ScrewHoles {
        name: "M8",
        clearance: [8.4, 9.0, 10.0],
        cbore_diameter: 15.0,
        cbore_depth: 8.0,
        csink_diameter: Some(16.4),
    },
    ScrewHoles {
        name: "M10",
        clearance: [10.5, 11.0, 12.0],
        cbore_diameter: 18.0,
        cbore_depth: 10.0,
        csink_diameter: Some(20.4),
    },
    ScrewHoles {
        name: "M12",
        clearance: [13.0, 13.5, 14.5],
        cbore_diameter: 20.0,
        cbore_depth: 12.0,
        csink_diameter: Some(26.88),
    },
    ScrewHoles {
        name: "M14",
        clearance: [15.0, 15.5, 16.5],
        cbore_diameter: 24.0,
        cbore_depth: 14.0,
        csink_diameter: None,
    },
    ScrewHoles {
        name: "M16",
        clearance: [17.0, 17.5, 18.5],
        cbore_diameter: 26.0,
        cbore_depth: 16.0,
        csink_diameter: Some(33.6),
    },
    ScrewHoles {
        name: "M18",
        clearance: [19.0, 20.0, 21.0],
        cbore_diameter: 30.0,
        cbore_depth: 18.0,
        csink_diameter: None,
    },
    ScrewHoles {
        name: "M20",
        clearance: [21.0, 22.0, 24.0],
        cbore_diameter: 33.0,
        cbore_depth: 20.0,
        csink_diameter: Some(40.32),
    },
    ScrewHoles {
        name: "M22",
        clearance: [23.0, 24.0, 26.0],
        cbore_diameter: 36.0,
        cbore_depth: 22.0,
        csink_diameter: None,
    },
    ScrewHoles {
        name: "M24",
        clearance: [25.0, 26.0, 28.0],
        cbore_diameter: 40.0,
        cbore_depth: 24.0,
        csink_diameter: None,
    },
];

/// Hole dimensions of a size (`M6`, case-insensitive).
pub fn screw_holes(name: &str) -> Option<&'static ScrewHoles> {
    let n = name.trim().to_ascii_uppercase().replace(',', ".");
    let base = n.split(['X', '×']).next().unwrap_or(&n).trim().to_string();
    SCREW_HOLES
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(&base))
}

/// Sizes of the table, for error messages.
pub fn size_names() -> String {
    SCREW_HOLES
        .iter()
        .map(|s| s.name)
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::threads::{Family, specs};

    #[test]
    fn tables_cover_the_same_sizes_and_are_ordered() {
        // Chaque taille de vis existe dans la série métrique à pas gros, dans l'ordre.
        let coarse: Vec<_> = specs(Family::MetricCoarse).collect();
        let mut last = 0.0;
        for h in SCREW_HOLES {
            let t = coarse
                .iter()
                .find(|t| t.size == h.name)
                .unwrap_or_else(|| panic!("{} not in the coarse series", h.name));
            assert!(t.major_mm > last, "{}", h.name);
            last = t.major_mm;
            let t = Hd {
                name: h.name,
                diameter: t.major_mm,
            };
            assert_eq!(h.name, t.name);
            assert!(h.clearance[0] > t.diameter, "{}", h.name);
            assert!(h.clearance[0] < h.clearance[1] && h.clearance[1] < h.clearance[2]);
            assert!(h.cbore_diameter > h.clearance[2]);
            assert_eq!(h.cbore_depth, t.diameter); // ISO 4762 : k max = d
            if let Some(c) = h.csink_diameter {
                assert!(c > h.clearance[2]);
            }
        }
        let m6 = screw_holes("m6").expect("M6");
        struct Hd {
            name: &'static str,
            diameter: f64,
        }
        assert_eq!(m6.clearance(Fit::Normal), 6.6);
        assert_eq!("fine".parse::<Fit>(), Ok(Fit::Close));
    }
}
