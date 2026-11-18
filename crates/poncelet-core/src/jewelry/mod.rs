//! Jewellery tools: gemstones, purchase estimates, settings and rings.
//!
//! Conception (français, doc 22, ADR-0034) : la bijouterie est un ensemble de
//! **fonctions métier de Poncelet**, comme la tôlerie (doc 04), regroupées dans ce module
//! pour pouvoir en sortir le jour où les plugins de fonctions (doc 20, PL2) existeront.
//! Le module est en deux couches :
//! - des fonctions pures, sans document : catalogue des tailles ([`cut`]), géométrie
//!   des pierres ([`gem`]), estimations d'achat ([`estimate`]), matières ([`stones`]) ;
//! - les fonctions de l'arbre et les opérations `design.gem*`, `design.setting*`,
//!   `jewelry.*` qui s'appuient dessus.

pub mod cut;
pub mod estimate;
pub mod gem;
pub mod stones;
