//! Standard hole dimensions of the hole wizard (ISO metric screws).
//!
//! Conception (français) : tables de données séparées de la fonction de perçage, pour
//! pouvoir en ajouter d'autres (vis à tête cylindrique basse, pouces…). Valeurs (sources
//! et vérification : `HOLE-PROVENANCE.md` à côté de ce fichier) :
//! - trous de passage : **ISO 273** (séries fine / moyenne / large) ;
//! - lamages pour vis à tête cylindrique à six pans creux **ISO 4762** : diamètres de
//!   **DIN 974-1, série 1** (« Reihe 1 » : ISO 4762, ISO 1207, DIN 7984… sans rondelle) ;
//!   profondeur proposée = hauteur de tête maximale `k` de l'ISO 4762 (`k = d`) + 0,5 mm
//!   ([`CBORE_DEPTH_ALLOWANCE`]) : DIN 974-1 ne fixe aucune profondeur, la pratique
//!   d'atelier est `k` + 0,4 à 0,6 (jusqu'à 0,8) mm, tête légèrement sous la face. M18 et
//!   M22 sont absentes d'ISO 4762 (DIN 912 seulement) : leur `k = d` n'est pas sourcé ;
//! - fraisures à 90°, **une colonne par famille de tête** ([`CsinkHead`]) :
//!   - **ISO 15065** pour les têtes fraisées d'ISO 7721 (ISO 2009 fendue, ISO 7046
//!     cruciforme), de M2 à M10 ;
//!   - **DIN 74 forme F** pour les vis CHC fraisées **ISO 10642**, de M3 à M20 (ISO 15065
//!     ne vaut pas pour elles).
//!
//!   Famille proposée par défaut : ISO 10642 ([`CsinkHead::DEFAULT`]), cohérente avec le
//!   lamage pour vis CHC et avec le choix des versions précédentes (« fraisure, tête
//!   fraisée ISO 10642 ») ; le perçage la change par `csink_head`.
//!
//! **Tables relues par un humain** le 2026-11-26 ([`TABLES_REVIEWED`] = `true`, révision
//! 3). Écrites de mémoire à l'origine, elles ont été corrigées le 2026-11-18 d'après une
//! vérification pré-remplie par une IA à partir de sources web citées, dont l'utilisateur a
//! ensuite validé les résultats pour toutes les tailles (M2 à M24). Restent sans source
//! primaire : `k` de M18 et M22 (absentes d'ISO 4762). Chaque valeur est seulement une
//! proposition : le perçage
//! la prend quand le champ est vide, et l'utilisateur peut la remplacer (`cbore_diameter`,
//! `cbore_depth`, `csink_diameter`, `csink_angle`). Depuis le lot K3 (ADR-0028), ces
//! propositions servent quelle que soit la nature du trou (passage de vis, taraudé, simple
//! avec une taille) : la taille de vis donne le lamage (tête cylindrique ISO 4762) et la
//! fraisure (famille de tête fraisée choisie).

/// `true` once a human has checked [`SCREW_HOLES`] against the standards: the user
/// validated the results of the sourced verification of 2026-11-18 on 2026-11-26.
pub const TABLES_REVIEWED: bool = true;

/// Revision of [`SCREW_HOLES`]: 2 since the sourced corrections of 2026-11-18, 3 since the
/// human review of 2026-11-26 (no value changed).
pub const TABLES_REVISION: u32 = 3;

/// Counterbore depth added to the head height `k` (mm): DIN 974-1 sets no depth, the
/// workshop practice is `k` + 0.4 to 0.6 mm.
pub const CBORE_DEPTH_ALLOWANCE: f64 = 0.5;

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

/// Head family of a countersunk screw: it decides which standard gives the countersink.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CsinkHead {
    /// Hexagon socket countersunk head screws ISO 10642: countersink of DIN 74 form F
    /// (M3 to M20). Default.
    Iso10642,
    /// Countersunk heads of ISO 7721 (slotted ISO 2009, cross recessed ISO 7046):
    /// countersink of ISO 15065 (M2 to M10).
    Iso7721,
}

impl CsinkHead {
    /// Head family proposed when `csink_head` is absent.
    pub const DEFAULT: CsinkHead = CsinkHead::Iso10642;

    /// Value of the `csink_head` property.
    pub fn as_str(self) -> &'static str {
        match self {
            CsinkHead::Iso10642 => "iso10642",
            CsinkHead::Iso7721 => "iso7721",
        }
    }
}

impl std::str::FromStr for CsinkHead {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let t = s.trim().to_ascii_lowercase().replace([' ', '_', '-'], "");
        match t.as_str() {
            "" | "iso10642" | "10642" | "din74f" | "socket" | "hexsocket" => {
                Ok(CsinkHead::Iso10642)
            }
            "iso7721" | "7721" | "iso15065" | "15065" | "iso2009" | "iso7046" | "slotted"
            | "cross" => Ok(CsinkHead::Iso7721),
            _ => Err(format!(
                "unknown countersunk head `{}` (expected iso10642 — hexagon socket, DIN 74 F \
                 — or iso7721 — ISO 2009 / ISO 7046, ISO 15065)",
                s.trim()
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
    /// Counterbore diameter for ISO 4762, DIN 974-1 series 1 (mm).
    pub cbore_diameter: f64,
    /// ISO 4762 maximum head height `k` (mm).
    pub head_height: f64,
    /// 90° countersink of ISO 15065 for ISO 7721 heads (ISO 2009, ISO 7046) (mm).
    pub csink_iso15065: Option<f64>,
    /// 90° countersink of DIN 74 form F for ISO 10642 screws (mm).
    pub csink_din74f: Option<f64>,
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

    /// Proposed counterbore depth: head height + [`CBORE_DEPTH_ALLOWANCE`] (mm).
    pub fn cbore_depth(&self) -> f64 {
        self.head_height + CBORE_DEPTH_ALLOWANCE
    }

    /// 90° countersink diameter for a head family, if standardised for this size (mm).
    pub fn csink_diameter(&self, head: CsinkHead) -> Option<f64> {
        match head {
            CsinkHead::Iso10642 => self.csink_din74f,
            CsinkHead::Iso7721 => self.csink_iso15065,
        }
    }
}

/// ISO 273 clearance holes, DIN 974-1 counterbores for ISO 4762, ISO 15065 and DIN 74 F
/// countersinks.
pub const SCREW_HOLES: &[ScrewHoles] = &[
    ScrewHoles {
        name: "M2",
        clearance: [2.2, 2.4, 2.6],
        cbore_diameter: 4.4,
        head_height: 2.0,
        csink_iso15065: Some(4.4),
        csink_din74f: None,
    },
    ScrewHoles {
        name: "M2.5",
        clearance: [2.7, 2.9, 3.1],
        cbore_diameter: 5.5,
        head_height: 2.5,
        csink_iso15065: Some(5.5),
        csink_din74f: None,
    },
    ScrewHoles {
        name: "M3",
        clearance: [3.2, 3.4, 3.6],
        cbore_diameter: 6.5,
        head_height: 3.0,
        csink_iso15065: Some(6.3),
        csink_din74f: Some(6.94),
    },
    ScrewHoles {
        name: "M4",
        clearance: [4.3, 4.5, 4.8],
        cbore_diameter: 8.0,
        head_height: 4.0,
        csink_iso15065: Some(9.4),
        csink_din74f: Some(9.18),
    },
    ScrewHoles {
        name: "M5",
        clearance: [5.3, 5.5, 5.8],
        cbore_diameter: 10.0,
        head_height: 5.0,
        csink_iso15065: Some(10.4),
        csink_din74f: Some(11.47),
    },
    ScrewHoles {
        name: "M6",
        clearance: [6.4, 6.6, 7.0],
        cbore_diameter: 11.0,
        head_height: 6.0,
        csink_iso15065: Some(12.6),
        csink_din74f: Some(13.71),
    },
    ScrewHoles {
        name: "M8",
        clearance: [8.4, 9.0, 10.0],
        cbore_diameter: 15.0,
        head_height: 8.0,
        csink_iso15065: Some(17.3),
        csink_din74f: Some(18.25),
    },
    ScrewHoles {
        name: "M10",
        clearance: [10.5, 11.0, 12.0],
        cbore_diameter: 18.0,
        head_height: 10.0,
        csink_iso15065: Some(20.0),
        csink_din74f: Some(22.73),
    },
    ScrewHoles {
        name: "M12",
        clearance: [13.0, 13.5, 14.5],
        cbore_diameter: 20.0,
        head_height: 12.0,
        csink_iso15065: None,
        csink_din74f: Some(27.21),
    },
    ScrewHoles {
        name: "M14",
        clearance: [15.0, 15.5, 16.5],
        cbore_diameter: 24.0,
        head_height: 14.0,
        csink_iso15065: None,
        csink_din74f: Some(31.19),
    },
    ScrewHoles {
        name: "M16",
        clearance: [17.0, 17.5, 18.5],
        cbore_diameter: 26.0,
        head_height: 16.0,
        csink_iso15065: None,
        csink_din74f: Some(33.99),
    },
    ScrewHoles {
        name: "M18",
        clearance: [19.0, 20.0, 21.0],
        cbore_diameter: 30.0,
        head_height: 18.0,
        csink_iso15065: None,
        csink_din74f: None,
    },
    ScrewHoles {
        name: "M20",
        clearance: [21.0, 22.0, 24.0],
        cbore_diameter: 33.0,
        head_height: 20.0,
        csink_iso15065: None,
        csink_din74f: Some(40.71),
    },
    ScrewHoles {
        name: "M22",
        clearance: [23.0, 24.0, 26.0],
        cbore_diameter: 36.0,
        head_height: 22.0,
        csink_iso15065: None,
        csink_din74f: None,
    },
    ScrewHoles {
        name: "M24",
        clearance: [25.0, 26.0, 28.0],
        cbore_diameter: 40.0,
        head_height: 24.0,
        csink_iso15065: None,
        csink_din74f: None,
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
            assert_eq!(h.head_height, t.diameter); // ISO 4762 : k max = d
            assert_eq!(h.cbore_depth(), t.diameter + 0.5);
            for c in [h.csink_iso15065, h.csink_din74f].into_iter().flatten() {
                assert!(
                    c > h.clearance[2] && c < 1.4 * h.cbore_diameter,
                    "{}",
                    h.name
                );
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

    /// Vérification IA sourcée du 2026-11-18 (DIN 974-1, ISO 15065, DIN 74 F) : valeurs
    /// corrigées, une colonne de fraisure par famille de tête.
    #[test]
    fn sourced_values_of_the_verification() {
        let h = |n: &str| screw_holes(n).expect(n);
        // DIN 974-1, série 1.
        assert_eq!(h("M2").cbore_diameter, 4.4);
        assert_eq!(h("M2.5").cbore_diameter, 5.5);
        assert_eq!(h("M3").cbore_diameter, 6.5);
        assert_eq!(h("M3").cbore_depth(), 3.5);
        // ISO 15065 (têtes ISO 7721) contre DIN 74 F (ISO 10642).
        assert_eq!(h("M8").csink_diameter(CsinkHead::Iso7721), Some(17.3));
        assert_eq!(h("M8").csink_diameter(CsinkHead::Iso10642), Some(18.25));
        assert_eq!(h("M3").csink_diameter(CsinkHead::Iso7721), Some(6.3));
        assert_eq!(h("M3").csink_diameter(CsinkHead::Iso10642), Some(6.94));
        assert_eq!(h("M2").csink_diameter(CsinkHead::Iso10642), None);
        assert_eq!(h("M12").csink_diameter(CsinkHead::Iso7721), None);
        assert_eq!(h("M20").csink_diameter(CsinkHead::Iso10642), Some(40.71));
        assert_eq!(h("M24").csink_diameter(CsinkHead::Iso10642), None);
        assert_eq!(CsinkHead::DEFAULT, CsinkHead::Iso10642);
        assert_eq!("".parse::<CsinkHead>(), Ok(CsinkHead::Iso10642));
        assert_eq!("ISO 7046".parse::<CsinkHead>(), Ok(CsinkHead::Iso7721));
        assert!("torx".parse::<CsinkHead>().is_err());
        for x in [CsinkHead::Iso10642, CsinkHead::Iso7721] {
            assert_eq!(x.as_str().parse::<CsinkHead>(), Ok(x));
        }
        // Relecture humaine du 2026-11-26 (valeurs inchangées).
        const { assert!(TABLES_REVIEWED) };
        assert_eq!(TABLES_REVISION, 3);
    }
}
