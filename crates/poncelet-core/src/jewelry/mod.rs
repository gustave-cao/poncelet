//! Jewellery tools: gemstones, purchase estimates, settings and rings.
//!
//! Conception (français, doc 22, ADR-0040) : la bijouterie est un ensemble de
//! **fonctions métier de Poncelet**, comme la tôlerie (doc 04), regroupées dans ce module
//! pour pouvoir en sortir le jour où les plugins de fonctions (doc 20, PL2) existeront.
//! Le module est en deux couches :
//! - des fonctions pures, sans document : catalogue des tailles ([`cut`]), géométrie
//!   des pierres ([`gem`]), estimations d'achat ([`estimate`]), matières ([`stones`]) ;
//! - les fonctions de l'arbre et les opérations `design.gem*`, `design.setting*`,
//!   `jewelry.*` qui s'appuient dessus.

pub mod casting;
pub mod compare;
pub mod cut;
pub mod estimate;
pub mod facets;
pub mod feature;
pub mod finding;
pub mod fit;
pub mod gem;
pub mod hull;
pub mod inspect;
pub mod legal;
pub mod mesh;
pub(crate) mod ops;
pub(crate) mod ops_casting;
pub(crate) mod ops_print;
pub mod photo;
pub mod print;
pub mod render;
pub mod ring;
pub mod row;
pub use ops::{parse_number, reduce_open_allowance, setting_state_of, with_setting_state};
pub mod setting;
pub mod shape;
pub mod stones;

pub use feature::{
    FindingFeature, GEM_KIND, GemFeature, RING_KIND, RingFeature, SETTING_KIND, SettingFeature,
};
pub use finding::FINDING_KIND;

/// `true` for the jewellery feature kinds (stones and settings).
pub fn is_jewelry_kind(kind: &str) -> bool {
    kind == GEM_KIND || kind == SETTING_KIND || kind == RING_KIND || kind == FINDING_KIND
}

#[cfg(test)]
mod tests_p2;
#[cfg(test)]
mod tests_p3;
#[cfg(test)]
mod tests_p4;
#[cfg(test)]
mod tests_seats;
