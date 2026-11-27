//! Catalogue of gemstone cuts and their default proportions.
//!
//! Conception (français) : une **taille** (`Cut`) est désignée par un identifiant stable
//! anglais (`round`, `oval`, `emerald`…) et accepte des synonymes français et anglais
//! (« rond brillant », « navette », « coussin »…). Chaque taille appartient à une
//! **famille** qui fixe la manière de construire ses facettes :
//! - `Brilliant` : table, étoiles, bezels (losanges de couronne), demi-facettes
//!   supérieures et inférieures, rondiste, facettes principales du pavillon, colette ;
//!   construite comme un rond brillant normalisé puis projetée sur le contour de la
//!   taille (ovale, poire, navette, cœur, coussin, princesse, radiant, triangle) ;
//! - `Step` : taille à degrés (émeraude, asscher, baguette) : gradins parallèles au
//!   contour, en couronne comme en pavillon, quille au fond ;
//! - `Cabochon` : dôme poli sans facettes ; `Briolette` : goutte entièrement facettée
//!   sans table ; `Rose` : dôme de triangles sur une base plate.
//!
//! Les proportions sont exprimées en **pour cent de la largeur** (diamètre d'un rond),
//! comme dans les rapports des laboratoires ; les angles en degrés. Les valeurs par défaut
//! et leurs sources sont décrites dans `PROVENANCE.md` (même dossier) ; ce sont des
//! valeurs de départ « bien taillées », modifiables par la fonction.

use serde::{Deserialize, Serialize};

/// Construction family of a cut (how its facets are built).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    /// Brilliant facet pattern (table, stars, bezels, halves, pavilion mains).
    Brilliant,
    /// Step cut (parallel steps, keel).
    Step,
    /// Polished dome without facets.
    Cabochon,
    /// Faceted drop without table.
    Briolette,
    /// Dome of triangular facets on a flat base.
    Rose,
}

/// Plan-view outline of a cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Outline {
    /// Circle (length = width) or ellipse.
    Ellipse,
    /// Two circular arcs meeting at two points (navette).
    Marquise,
    /// Round end and a point (drop).
    Pear,
    /// Two lobes and a point.
    Heart,
    /// Rounded square or rectangle (superellipse).
    Cushion,
    /// Square or rectangle with sharp corners.
    Rectangle,
    /// Rectangle with cut corners (octagon).
    Octagon,
    /// Triangle with slightly convex sides.
    Triangle,
    /// Trapezoid (tapered baguette).
    Trapezoid,
}

/// A gemstone cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Cut {
    /// Round brilliant.
    Round,
    /// Oval brilliant.
    Oval,
    /// Pear (drop) brilliant.
    Pear,
    /// Marquise (navette) brilliant.
    Marquise,
    /// Heart brilliant.
    Heart,
    /// Cushion brilliant.
    Cushion,
    /// Princess (square modified brilliant).
    Princess,
    /// Radiant (cut-corner rectangular modified brilliant).
    Radiant,
    /// Trillion (triangular brilliant).
    Trillion,
    /// Emerald (cut-corner rectangular step cut).
    Emerald,
    /// Asscher (cut-corner square step cut).
    Asscher,
    /// Baguette (rectangular step cut).
    Baguette,
    /// Tapered baguette (trapezoidal step cut).
    TaperedBaguette,
    /// Round cabochon.
    CabochonRound,
    /// Oval cabochon.
    CabochonOval,
    /// Briolette (faceted drop).
    Briolette,
    /// Rose cut.
    Rose,
}

/// Every cut, in catalogue order.
pub const CUTS: &[Cut] = &[
    Cut::Round,
    Cut::Oval,
    Cut::Pear,
    Cut::Marquise,
    Cut::Heart,
    Cut::Cushion,
    Cut::Princess,
    Cut::Radiant,
    Cut::Trillion,
    Cut::Emerald,
    Cut::Asscher,
    Cut::Baguette,
    Cut::TaperedBaguette,
    Cut::CabochonRound,
    Cut::CabochonOval,
    Cut::Briolette,
    Cut::Rose,
];

/// Proportions of a cut (percent of the width, angles in degrees). Only the fields of
/// the cut's family are used; the others keep their defaults.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Proportions {
    /// Table width (brilliants: corner to corner along the main axis), % of width.
    pub table_pct: f64,
    /// Crown angle of the bezel facets (brilliants), degrees.
    pub crown_angle_deg: f64,
    /// Pavilion angle of the pavilion mains (brilliants), degrees.
    pub pavilion_angle_deg: f64,
    /// Crown height (step cuts, rose, cabochon dome), % of width.
    pub crown_height_pct: f64,
    /// Pavilion depth (step cuts; brilliants derive it from the pavilion angle), % of
    /// width.
    pub pavilion_depth_pct: f64,
    /// Girdle thickness, % of width.
    pub girdle_pct: f64,
    /// Star length (brilliants): how far the star tips reach from the table to the
    /// girdle, %.
    pub star_pct: f64,
    /// Lower half length (brilliants): how far the lower girdle facets reach from the
    /// girdle to the culet, %.
    pub lower_half_pct: f64,
    /// Culet width (brilliants: across the culet facet; step cuts: keel width), % of
    /// width; 0 = pointed.
    pub culet_pct: f64,
    /// Corner cut of octagonal outlines (emerald, asscher, radiant), % of width.
    pub corner_pct: f64,
    /// Number of crown steps (step cuts), rows of facets (briolette).
    pub crown_steps: u32,
    /// Number of pavilion steps (step cuts).
    pub pavilion_steps: u32,
}

impl Proportions {
    const fn brilliant(table: f64, crown: f64, pavilion: f64, girdle: f64) -> Self {
        Proportions {
            table_pct: table,
            crown_angle_deg: crown,
            pavilion_angle_deg: pavilion,
            crown_height_pct: 0.0,
            pavilion_depth_pct: 0.0,
            girdle_pct: girdle,
            star_pct: 50.0,
            lower_half_pct: 77.0,
            culet_pct: 0.0,
            corner_pct: 0.0,
            crown_steps: 0,
            pavilion_steps: 0,
        }
    }

    const fn step(table: f64, crown: f64, pavilion: f64, corner: f64, steps: (u32, u32)) -> Self {
        Proportions {
            table_pct: table,
            crown_angle_deg: 0.0,
            pavilion_angle_deg: 0.0,
            crown_height_pct: crown,
            pavilion_depth_pct: pavilion,
            girdle_pct: 2.5,
            star_pct: 0.0,
            lower_half_pct: 0.0,
            culet_pct: 2.0,
            corner_pct: corner,
            crown_steps: steps.0,
            pavilion_steps: steps.1,
        }
    }
}

/// Static description of a cut.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, schemars::JsonSchema)]
pub struct CutInfo {
    /// The cut.
    pub cut: Cut,
    /// Stable identifier (`round`, `oval`…).
    pub id: &'static str,
    /// English name.
    pub name_en: &'static str,
    /// French name.
    pub name_fr: &'static str,
    /// Construction family.
    pub family: Family,
    /// Plan-view outline.
    pub outline: Outline,
    /// Usual length / width ratio (1 for round and square cuts).
    pub ratio: f64,
    /// Number of main facets around (brilliants), sides (briolette, rose).
    pub mains: u32,
    /// Default proportions.
    pub defaults: Proportions,
    /// Accepted spellings (lower case, without accents), besides the identifier.
    pub aliases: &'static [&'static str],
}

#[allow(clippy::too_many_arguments)]
const fn info(
    cut: Cut,
    id: &'static str,
    name_en: &'static str,
    name_fr: &'static str,
    family: Family,
    outline: Outline,
    ratio: f64,
    mains: u32,
    defaults: Proportions,
    aliases: &'static [&'static str],
) -> CutInfo {
    CutInfo {
        cut,
        id,
        name_en,
        name_fr,
        family,
        outline,
        ratio,
        mains,
        defaults,
        aliases,
    }
}

// Valeurs par défaut : voir PROVENANCE.md (sources recoupées par taille).
const CATALOGUE: &[CutInfo] = &[
    info(
        Cut::Round,
        "round",
        "Round brilliant",
        "Rond brillant",
        Family::Brilliant,
        Outline::Ellipse,
        1.0,
        8,
        // Tolkowsky (1919) : table 53 %, couronne 34,5°, pavillon 40,75° ; rondiste
        // « moyen » moderne de 2,5 % (Tolkowsky supposait une arête vive).
        Proportions::brilliant(53.0, 34.5, 40.75, 2.5),
        &[
            "brilliant",
            "round brilliant",
            "rond",
            "brillant",
            "rond brillant",
        ],
    ),
    info(
        Cut::Oval,
        "oval",
        "Oval brilliant",
        "Ovale",
        Family::Brilliant,
        Outline::Ellipse,
        1.40,
        8,
        Proportions::brilliant(58.0, 34.0, 41.0, 3.0),
        &["ovale", "oval brilliant"],
    ),
    info(
        Cut::Pear,
        "pear",
        "Pear",
        "Poire",
        Family::Brilliant,
        Outline::Pear,
        1.55,
        8,
        Proportions::brilliant(58.0, 34.0, 41.0, 3.0),
        &["poire", "goutte", "drop", "pear shape", "teardrop"],
    ),
    info(
        Cut::Marquise,
        "marquise",
        "Marquise",
        "Navette (marquise)",
        Family::Brilliant,
        Outline::Marquise,
        2.0,
        8,
        Proportions::brilliant(58.0, 34.0, 41.0, 3.0),
        &["navette", "navette marquise", "navette (marquise)"],
    ),
    info(
        Cut::Heart,
        "heart",
        "Heart",
        "Cœur",
        Family::Brilliant,
        Outline::Heart,
        1.0,
        8,
        Proportions::brilliant(58.0, 34.0, 41.0, 3.0),
        &["coeur", "cœur", "heart shape"],
    ),
    info(
        Cut::Cushion,
        "cushion",
        "Cushion",
        "Coussin",
        Family::Brilliant,
        Outline::Cushion,
        1.0,
        8,
        Proportions::brilliant(60.0, 35.0, 41.0, 3.0),
        &["coussin", "cushion brilliant"],
    ),
    info(
        Cut::Princess,
        "princess",
        "Princess",
        "Princesse",
        Family::Brilliant,
        Outline::Rectangle,
        1.0,
        8,
        Proportions::brilliant(68.0, 35.0, 45.0, 3.0),
        &["princesse", "carre brillant", "square brilliant"],
    ),
    info(
        Cut::Radiant,
        "radiant",
        "Radiant",
        "Radiant",
        Family::Brilliant,
        Outline::Octagon,
        1.25,
        8,
        Proportions {
            corner_pct: 12.0,
            ..Proportions::brilliant(65.0, 35.0, 43.0, 3.0)
        },
        &["radiant cut"],
    ),
    info(
        Cut::Trillion,
        "trillion",
        "Trillion",
        "Triangle (trillion)",
        Family::Brilliant,
        Outline::Triangle,
        1.0,
        6,
        Proportions::brilliant(60.0, 32.0, 41.0, 3.0),
        &["triangle", "trilliant", "trillian"],
    ),
    info(
        Cut::Emerald,
        "emerald",
        "Emerald (step cut)",
        "Émeraude",
        Family::Step,
        Outline::Octagon,
        1.40,
        8,
        Proportions::step(64.0, 12.0, 50.0, 15.0, (3, 3)),
        &[
            "emeraude",
            "émeraude",
            "octagon",
            "octogone",
            "taille emeraude",
        ],
    ),
    info(
        Cut::Asscher,
        "asscher",
        "Asscher (square step cut)",
        "Asscher (carré à degrés)",
        Family::Step,
        Outline::Octagon,
        1.0,
        8,
        Proportions::step(62.0, 14.0, 50.0, 22.0, (3, 3)),
        &["carre emeraude", "square emerald", "carre a degres"],
    ),
    info(
        Cut::Baguette,
        "baguette",
        "Baguette",
        "Baguette",
        Family::Step,
        Outline::Rectangle,
        2.5,
        4,
        Proportions::step(70.0, 12.0, 48.0, 0.0, (1, 2)),
        &["straight baguette", "baguette droite"],
    ),
    info(
        Cut::TaperedBaguette,
        "tapered_baguette",
        "Tapered baguette",
        "Baguette conique",
        Family::Step,
        Outline::Trapezoid,
        2.5,
        4,
        Proportions::step(70.0, 12.0, 48.0, 0.0, (1, 2)),
        &[
            "tapered",
            "baguette conique",
            "baguette trapeze",
            "tapered baguette",
        ],
    ),
    info(
        Cut::CabochonRound,
        "cabochon_round",
        "Round cabochon",
        "Cabochon rond",
        Family::Cabochon,
        Outline::Ellipse,
        1.0,
        0,
        Proportions {
            crown_height_pct: 40.0,
            girdle_pct: 3.0,
            ..Proportions::step(0.0, 40.0, 0.0, 0.0, (0, 0))
        },
        &["cabochon", "cabochon rond", "round cabochon"],
    ),
    info(
        Cut::CabochonOval,
        "cabochon_oval",
        "Oval cabochon",
        "Cabochon ovale",
        Family::Cabochon,
        Outline::Ellipse,
        1.33,
        0,
        Proportions {
            crown_height_pct: 40.0,
            girdle_pct: 3.0,
            ..Proportions::step(0.0, 40.0, 0.0, 0.0, (0, 0))
        },
        &["cabochon ovale", "oval cabochon"],
    ),
    info(
        Cut::Briolette,
        "briolette",
        "Briolette",
        "Briolette",
        Family::Briolette,
        Outline::Ellipse,
        1.6,
        10,
        // Hauteur de la partie effilée (au-dessus de la plus grande largeur) : 62 % de
        // la longueur ; 4 rangs de facettes en haut, 2 en bas.
        Proportions {
            crown_height_pct: 62.0,
            ..Proportions::step(0.0, 62.0, 0.0, 0.0, (4, 2))
        },
        &["briolet", "drop briolette"],
    ),
    info(
        Cut::Rose,
        "rose",
        "Rose cut",
        "Taille rose",
        Family::Rose,
        Outline::Ellipse,
        1.0,
        6,
        Proportions {
            crown_height_pct: 40.0,
            girdle_pct: 2.0,
            ..Proportions::step(0.0, 40.0, 0.0, 0.0, (0, 0))
        },
        &["taille rose", "rose cut", "rosecut"],
    ),
];

/// Lower-cases and removes French accents, collapses `_`, `-` and spaces.
pub(crate) fn normalise(text: &str) -> String {
    let mut out = String::new();
    for c in text.trim().to_lowercase().chars() {
        let c = match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'œ' => {
                out.push_str("oe");
                continue;
            }
            '_' | '-' => ' ',
            c => c,
        };
        if c == ' ' && out.ends_with(' ') {
            continue;
        }
        out.push(c);
    }
    out
}

impl Cut {
    /// Static description of the cut.
    pub fn info(self) -> &'static CutInfo {
        CATALOGUE
            .iter()
            .find(|i| i.cut == self)
            .unwrap_or(&CATALOGUE[0])
    }

    /// Stable identifier.
    pub fn id(self) -> &'static str {
        self.info().id
    }

    /// Construction family.
    pub fn family(self) -> Family {
        self.info().family
    }

    /// Looks a cut up by identifier, English or French name or alias (case and accents
    /// ignored).
    pub fn parse(text: &str) -> Option<Cut> {
        let key = normalise(text);
        CATALOGUE
            .iter()
            .find(|i| {
                normalise(i.id) == key
                    || normalise(i.name_en) == key
                    || normalise(i.name_fr) == key
                    || i.aliases.iter().any(|a| normalise(a) == key)
            })
            .map(|i| i.cut)
    }

    /// `true` when the outline has a single plan dimension (round, square, heart…):
    /// the width defaults to the length.
    pub fn is_symmetric(self) -> bool {
        (self.info().ratio - 1.0).abs() < 1e-9
    }

    /// `true` for outlines with sharp points that prongs must protect (V prongs).
    pub fn pointed_corners(self) -> bool {
        matches!(
            self,
            Cut::Pear | Cut::Marquise | Cut::Heart | Cut::Princess | Cut::Trillion
        )
    }
}

/// Every cut description, in catalogue order.
pub fn catalogue() -> &'static [CutInfo] {
    CATALOGUE
}

/// Error text for an unknown cut, listing the known ones.
pub fn unknown_cut(text: &str) -> String {
    let ids: Vec<&str> = CATALOGUE.iter().map(|i| i.id).collect();
    format!("unknown cut `{text}` (known: {})", ids.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cut_is_catalogued_and_parses() {
        for &c in CUTS {
            assert_eq!(c.info().cut, c);
            assert_eq!(Cut::parse(c.id()), Some(c));
            assert_eq!(
                Cut::parse(c.info().name_fr),
                Some(c),
                "{}",
                c.info().name_fr
            );
            assert_eq!(
                Cut::parse(c.info().name_en),
                Some(c),
                "{}",
                c.info().name_en
            );
        }
        assert_eq!(CATALOGUE.len(), CUTS.len());
        assert_eq!(Cut::parse("Cœur"), Some(Cut::Heart));
        assert_eq!(Cut::parse("navette"), Some(Cut::Marquise));
        assert_eq!(Cut::parse("Rond-Brillant"), Some(Cut::Round));
        assert_eq!(Cut::parse("tapered_baguette"), Some(Cut::TaperedBaguette));
        assert!(Cut::parse("potato").is_none());
        assert!(unknown_cut("x").contains("emerald"));
    }

    #[test]
    fn tolkowsky_defaults() {
        let p = Cut::Round.info().defaults;
        assert_eq!(p.table_pct, 53.0);
        assert_eq!(p.crown_angle_deg, 34.5);
        assert_eq!(p.pavilion_angle_deg, 40.75);
    }
}
