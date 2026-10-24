//! Default names of the objects created from the interface (review doc 19, vague de
//! contrôle, lot C, R-1130).
//!
//! Conception (français) : les opérations du cœur nomment en anglais (`Sketch1`,
//! `Extrude1`, `Mate1`) ; c'est le nom stable des scripts et des documents existants,
//! inchangé. L'interface française donne son propre préfixe à ce qu'elle crée
//! (`Esquisse1`, `Extrusion1`, `Liaison1`) : l'hôte l'ajoute aux paramètres d'une
//! opération soumise sans nom, et le worker choisit le premier numéro libre au moment de
//! l'exécution. Les objets existants ne sont jamais renommés ; les noms accentués sont
//! valides (lettres Unicode) et utilisables dans les expressions.

use gustave_widgets::i18n::{Lang, lang};

/// French name prefix of the object created by `op`, `None` in English or for an
/// operation that names its object otherwise (insertion of a part, import).
pub fn default_name_prefix(op: &str) -> Option<&'static str> {
    if lang() != Lang::Fr {
        return None;
    }
    Some(match op {
        "sketch.create" | "design.sketch.create" => "Esquisse",
        "design.extrude" => "Extrusion",
        "design.revolve" => "Révolution",
        "design.fillet" => "Congé",
        "design.chamfer" => "Chanfrein",
        "design.shell" => "Coque",
        "design.hole" => "Perçage",
        "design.pattern" => "Répétition",
        "design.mirror" => "Symétrie",
        "design.plane" => "Plan",
        "design.axis" => "Axe",
        "design.point" => "Point",
        "design.thread" => "Filetage",
        "design.sweep" => "Balayage",
        "design.loft" => "Lissage",
        "design.mate" => "Liaison",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn french_prefixes_are_valid_names() {
        gustave_widgets::i18n::set_lang(Lang::Fr);
        for op in [
            "design.extrude",
            "design.fillet",
            "design.revolve",
            "sketch.create",
        ] {
            let p = default_name_prefix(op).expect("prefix");
            let name = format!("{p}1");
            assert!(gustave_document::Object::is_valid_name(&name), "{name}");
        }
        assert_eq!(default_name_prefix("design.occurrence.insert"), None);
    }
}
