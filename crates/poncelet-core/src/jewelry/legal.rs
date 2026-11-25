//! Legal fineness and hallmarks in France (doc 23, A-23): a reminder in the summary.
//!
//! Conception (français) : depuis le 1er juillet 2025, la garantie des métaux précieux
//! est au **Code de commerce** (art. L.831-1 à L.835-6, ordonnance n° 2023-1210) et non
//! plus au Code général des impôts. Ce module ne fait que des rappels, sans valeur
//! juridique (`PROVENANCE.md`, « Phase 3 ») :
//! - **titres légaux** (art. L.832-2, en millièmes, sans tolérance en dessous) : or 999,
//!   916, 750, 585, 375 ; argent 999, 925, 800 ; platine 999, 950, 900, 850. Le
//!   palladium n'est pas un métal de la garantie française ;
//! - **dispense du poinçon de garantie** sous 3 g pour l'or et le platine, 30 g pour
//!   l'argent (art. L.833-2, 2°, seuils de l'art. 186 ter de l'annexe III du CGI) ; un
//!   ouvrage dispensé reste au titre légal ;
//! - le **poinçon du fabricant** (ou de responsabilité pour un ouvrage importé) est
//!   exigé de qui met l'ouvrage sur le marché (art. L.833-7 à L.833-11).
//!
//! La taille des poinçons est fixée par arrêté ; nous ne l'avons pas trouvée : aucun
//! méplat réservé n'est donc proposé (pas de cote inventée).

use serde::Serialize;

/// Precious metal of the French guarantee.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Metal {
    /// Gold.
    Gold,
    /// Silver.
    Silver,
    /// Platinum.
    Platinum,
    /// Palladium: not covered by the French guarantee.
    Palladium,
}

/// Legal fineness of gold in France (‰, Code de commerce, art. L.832-2).
pub const GOLD_TITLES: &[u32] = &[999, 916, 750, 585, 375];
/// Legal fineness of silver (‰).
pub const SILVER_TITLES: &[u32] = &[999, 925, 800];
/// Legal fineness of platinum (‰).
pub const PLATINUM_TITLES: &[u32] = &[999, 950, 900, 850];
/// Under this weight (g), a gold or platinum piece needs no hallmark of guarantee.
pub const HALLMARK_GOLD_PLATINUM_G: f64 = 3.0;
/// Under this weight (g), a silver piece needs no hallmark of guarantee.
pub const HALLMARK_SILVER_G: f64 = 30.0;

/// Metal and fineness (‰) of a material identifier of the catalogue (`gold-18k-yellow`
/// → gold 750); `None` for a metal that is not precious (steel, titanium…).
pub fn fineness(material: &str) -> Option<(Metal, u32)> {
    let id = material.to_ascii_lowercase();
    let karat = |k: u32| match k {
        24 => 999,
        22 => 916,
        18 => 750,
        14 => 585,
        9 => 375,
        // Autres carats : la proportion exacte, arrondie au millième.
        k => (f64::from(k) / 24.0 * 1000.0).round() as u32,
    };
    let digits = |s: &str| -> Option<u32> {
        let d: String = s.chars().take_while(char::is_ascii_digit).collect();
        d.parse().ok()
    };
    if let Some(rest) = id.strip_prefix("gold-") {
        return Some((Metal::Gold, karat(digits(rest)?)));
    }
    for (prefix, metal) in [
        ("silver-", Metal::Silver),
        ("platinum-", Metal::Platinum),
        ("palladium-", Metal::Palladium),
    ] {
        if let Some(rest) = id.strip_prefix(prefix) {
            return Some((metal, digits(rest)?));
        }
    }
    None
}

/// What the French guarantee says of one alloy of a piece.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct LegalLine {
    /// Material identifier.
    pub material: String,
    /// Metal of the guarantee.
    pub metal: Metal,
    /// Fineness (‰).
    pub fineness: u32,
    /// The fineness is a legal title in France.
    pub legal_title: bool,
    /// Legal titles of this metal (empty for palladium).
    pub legal_titles: Vec<u32>,
    /// Finished weight of the alloy in the piece (g).
    pub mass_g: f64,
    /// Weight under which no hallmark of guarantee is needed (g; `None`: palladium).
    pub threshold_g: Option<f64>,
    /// `required` (hallmark of guarantee from the assay office), `exempt` (under the
    /// threshold: still at a legal title, still with the maker's mark), `not_covered`
    /// (palladium) or `not_legal` (the fineness is not a French legal title).
    pub hallmark: String,
}

/// The guarantee of an alloy weighing `mass_g` (finished) in the piece; `None` for a
/// metal that is not precious.
pub fn legal_line(material: &str, mass_g: f64) -> Option<LegalLine> {
    let (metal, f) = fineness(material)?;
    let (titles, threshold): (&[u32], Option<f64>) = match metal {
        Metal::Gold => (GOLD_TITLES, Some(HALLMARK_GOLD_PLATINUM_G)),
        Metal::Platinum => (PLATINUM_TITLES, Some(HALLMARK_GOLD_PLATINUM_G)),
        Metal::Silver => (SILVER_TITLES, Some(HALLMARK_SILVER_G)),
        Metal::Palladium => (&[], None),
    };
    let legal = titles.contains(&f);
    let hallmark = match threshold {
        None => "not_covered",
        Some(_) if !legal => "not_legal",
        Some(t) if mass_g < t => "exempt",
        Some(_) => "required",
    };
    Some(LegalLine {
        material: material.into(),
        metal,
        fineness: f,
        legal_title: legal,
        legal_titles: titles.to_vec(),
        mass_g,
        threshold_g: threshold,
        hallmark: hallmark.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_alloys_take_their_french_title() {
        assert_eq!(fineness("gold-18k-white"), Some((Metal::Gold, 750)));
        assert_eq!(fineness("gold-22k"), Some((Metal::Gold, 916)));
        assert_eq!(fineness("gold-9k"), Some((Metal::Gold, 375)));
        assert_eq!(fineness("silver-925"), Some((Metal::Silver, 925)));
        assert_eq!(fineness("platinum-950"), Some((Metal::Platinum, 950)));
        assert_eq!(fineness("titanium"), None);
        // 10 carats (417) n'est pas un titre légal en France.
        let l = legal_line("gold-10k", 5.0).expect("gold");
        assert_eq!((l.fineness, l.legal_title), (417, false));
        assert_eq!(l.hallmark, "not_legal");
    }

    #[test]
    fn the_hallmark_thresholds_are_3_and_30_g() {
        assert_eq!(
            legal_line("gold-18k-yellow", 2.9).expect("g").hallmark,
            "exempt"
        );
        assert_eq!(
            legal_line("gold-18k-yellow", 3.0).expect("g").hallmark,
            "required"
        );
        assert_eq!(
            legal_line("platinum-950", 4.0).expect("p").hallmark,
            "required"
        );
        assert_eq!(
            legal_line("silver-925", 29.0).expect("s").hallmark,
            "exempt"
        );
        assert_eq!(
            legal_line("silver-925", 31.0).expect("s").hallmark,
            "required"
        );
        assert_eq!(
            legal_line("palladium-950", 9.0).expect("pd").hallmark,
            "not_covered"
        );
    }
}
