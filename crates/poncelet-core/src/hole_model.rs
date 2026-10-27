//! Parameter model of a hole (`design.hole`): three independent choices that combine
//! freely — the entry form, the nature of the hole and its bottom (lot K3 of doc 19,
//! ADR-0028).
//!
//! Conception (français) : un perçage se décrit par trois choix indépendants :
//!
//! - **entrée** (`entry`) : `simple`, `counterbore` (lamage : Ø + profondeur),
//!   `countersink` (fraisure : Ø + angle), `counterbore_countersink` (lamage dont l'arête
//!   supérieure est fraisée : Ø et angle de la fraisure en plus) ou `chamfer` (chanfrein
//!   d'entrée à 45°, longueur `chamfer`) ;
//! - **nature du trou** (`hole_type`) : `simple` (Ø libre), `clearance` (passage de vis :
//!   taille `size` et ajustement `fit` de l'ISO 273, Ø modifiable) ou `tapped` (taraudé :
//!   désignation `size`, représentation, longueur filetée) ;
//! - **fond** (`extent` et `bottom`) : `through_all` (débouchant), `blind` (borgne, avec
//!   `depth`) ou `up_to_face` (jusqu'à une face plane `up_to_face`) ; un fond borgne a une
//!   pointe de foret (`bottom = point`, angle `drill_point`, 118° par défaut) ou est plat
//!   (`bottom = flat`).
//!
//! Compatibilité : avant le lot K3, `hole_type` mélangeait l'entrée et la nature
//! (`simple` / `counterbore` / `countersink` / `tapped`). Un ancien `counterbore` ou
//! `countersink` se lit comme l'entrée correspondante sur un trou de passage ; un
//! `drill_point` de 180° (ou nul) reste un fond plat. Les documents ne sont pas réécrits :
//! la lecture suffit, et le dialogue écrit le nouveau modèle à la prochaine modification.

/// Entry form of a hole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// Plain entry.
    Simple,
    /// Counterbore (diameter and depth).
    Counterbore,
    /// Countersink (diameter and included angle).
    Countersink,
    /// Counterbore whose top edge is countersunk.
    CounterboreCountersink,
    /// 45° entry chamfer (radial and axial length `chamfer`).
    Chamfer,
}

impl Entry {
    /// Every entry, in the order of the dialog.
    pub const ALL: [Entry; 5] = [
        Entry::Simple,
        Entry::Counterbore,
        Entry::Countersink,
        Entry::CounterboreCountersink,
        Entry::Chamfer,
    ];

    /// Property value (`entry`).
    pub fn as_str(self) -> &'static str {
        match self {
            Entry::Simple => "simple",
            Entry::Counterbore => "counterbore",
            Entry::Countersink => "countersink",
            Entry::CounterboreCountersink => "counterbore_countersink",
            Entry::Chamfer => "chamfer",
        }
    }

    /// Parses an `entry` value (empty: simple).
    pub fn parse(text: &str) -> Result<Self, String> {
        let t = text
            .trim()
            .to_ascii_lowercase()
            .split(|c: char| c == ' ' || c == '-' || c == '+' || c == '_')
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join("_");
        Ok(match t.as_str() {
            "" | "simple" | "none" | "plain" => Entry::Simple,
            "counterbore" | "counterbored" | "cbore" => Entry::Counterbore,
            "countersink" | "countersunk" | "csink" => Entry::Countersink,
            "counterbore_countersink" | "cbore_csink" => Entry::CounterboreCountersink,
            "chamfer" | "chamfered" => Entry::Chamfer,
            other => {
                return Err(format!(
                    "unknown hole entry `{other}` (expected simple, counterbore, countersink, \
                     counterbore_countersink or chamfer)"
                ));
            }
        })
    }

    /// `true` when the entry has a counterbore.
    pub fn has_counterbore(self) -> bool {
        matches!(self, Entry::Counterbore | Entry::CounterboreCountersink)
    }

    /// `true` when the entry has a countersink cone.
    pub fn has_countersink(self) -> bool {
        matches!(self, Entry::Countersink | Entry::CounterboreCountersink)
    }
}

/// Nature of the hole itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nature {
    /// Free diameter.
    Simple,
    /// Screw clearance hole (ISO 273, size and fit).
    Clearance,
    /// Tapped hole (thread designation or custom thread).
    Tapped,
}

impl Nature {
    /// Every nature, in the order of the dialog.
    pub const ALL: [Nature; 3] = [Nature::Simple, Nature::Clearance, Nature::Tapped];

    /// Property value (`hole_type`).
    pub fn as_str(self) -> &'static str {
        match self {
            Nature::Simple => "simple",
            Nature::Clearance => "clearance",
            Nature::Tapped => "tapped",
        }
    }
}

/// Bottom of a blind hole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tip {
    /// Drill point (angle `drill_point`, 118° by default).
    Point,
    /// Flat bottom.
    Flat,
}

impl Tip {
    /// Property value (`bottom`).
    pub fn as_str(self) -> &'static str {
        match self {
            Tip::Point => "point",
            Tip::Flat => "flat",
        }
    }

    /// Parses a `bottom` value (empty: point).
    pub fn parse(text: &str) -> Result<Self, String> {
        Ok(match text.trim().to_ascii_lowercase().as_str() {
            "" | "point" | "drill_point" | "pointed" => Tip::Point,
            "flat" | "flat_bottom" => Tip::Flat,
            other => {
                return Err(format!(
                    "unknown hole bottom `{other}` (expected point or flat)"
                ));
            }
        })
    }
}

/// Extent of a hole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    /// Blind hole of depth `depth`.
    Blind,
    /// Through the whole part.
    ThroughAll,
    /// Up to the planar face `up_to_face`.
    UpToFace,
}

impl Extent {
    /// Every extent, in the order of the dialog.
    pub const ALL: [Extent; 3] = [Extent::ThroughAll, Extent::Blind, Extent::UpToFace];

    /// Property value (`extent`).
    pub fn as_str(self) -> &'static str {
        match self {
            Extent::Blind => "blind",
            Extent::ThroughAll => "through_all",
            Extent::UpToFace => "up_to_face",
        }
    }

    /// Parses an `extent` value (empty: blind).
    pub fn parse(text: &str) -> Result<Self, String> {
        let t = text.trim().to_ascii_lowercase().replace([' ', '-'], "_");
        Ok(match t.as_str() {
            "" | "blind" => Extent::Blind,
            "through_all" | "through" => Extent::ThroughAll,
            "up_to_face" | "to_face" | "up_to" => Extent::UpToFace,
            other => {
                return Err(format!(
                    "unknown hole extent `{other}` (expected blind, through_all or up_to_face)"
                ));
            }
        })
    }
}

/// The three choices of a hole, read from its properties (old documents included).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoleModel {
    /// Entry form.
    pub entry: Entry,
    /// Nature of the hole.
    pub nature: Nature,
}

impl HoleModel {
    /// Reads `hole_type` and `entry`. An explicit `entry` wins; without it, an old
    /// `hole_type` of `counterbore` / `countersink` gives the entry (on a clearance
    /// hole, as the hole wizard drilled it before lot K3).
    pub fn read(hole_type: Option<&str>, entry: Option<&str>) -> Result<Self, String> {
        let t = hole_type.map(|t| t.trim().to_ascii_lowercase());
        let (nature, legacy) = match t.as_deref() {
            None | Some("") | Some("simple") => (Nature::Simple, Entry::Simple),
            Some("clearance") | Some("passage") => (Nature::Clearance, Entry::Simple),
            Some("tapped") | Some("threaded") => (Nature::Tapped, Entry::Simple),
            // compat: hole_type d'avant le lot K3 (ADR-0028).
            Some("counterbore") | Some("counterbored") | Some("cbore") => {
                (Nature::Clearance, Entry::Counterbore)
            }
            Some("countersink") | Some("countersunk") | Some("csink") => {
                (Nature::Clearance, Entry::Countersink)
            }
            Some(other) => {
                return Err(format!(
                    "unknown hole type `{other}` (expected simple, clearance or tapped)"
                ));
            }
        };
        let entry = match entry.map(str::trim).filter(|e| !e.is_empty()) {
            Some(e) => Entry::parse(e)?,
            None => legacy,
        };
        Ok(Self { entry, nature })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_hole_types_read_as_entry_and_nature() {
        let m = |t: Option<&str>, e: Option<&str>| HoleModel::read(t, e).expect("model");
        assert_eq!(
            m(Some("counterbore"), None),
            HoleModel {
                entry: Entry::Counterbore,
                nature: Nature::Clearance
            }
        );
        assert_eq!(m(Some("countersink"), None).entry, Entry::Countersink);
        assert_eq!(m(None, None).nature, Nature::Simple);
        // Le nouveau modèle cumule : lamage + taraudé.
        assert_eq!(
            m(Some("tapped"), Some("counterbore")),
            HoleModel {
                entry: Entry::Counterbore,
                nature: Nature::Tapped
            }
        );
        // Une entrée explicite l'emporte sur l'ancien type.
        assert_eq!(
            m(Some("counterbore"), Some("chamfer")).entry,
            Entry::Chamfer
        );
        assert!(HoleModel::read(Some("spiral"), None).is_err());
        for e in Entry::ALL {
            assert_eq!(Entry::parse(e.as_str()), Ok(e));
        }
        for x in Extent::ALL {
            assert_eq!(Extent::parse(x.as_str()), Ok(x));
        }
        assert_eq!(Tip::parse("flat"), Ok(Tip::Flat));
    }
}
