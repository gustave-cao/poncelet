//! Lot J2 du doc 19 (vague 4 des testeurs, ENV4-3, ENV3-9, PIE3-6) : ce qui manque encore
//! au formulaire d'une fonction, dit en clair et sans rouge.
//!
//! Conception (français) : un formulaire seulement incomplet (aucune arête choisie pour
//! un congé, aucune position pour un perçage, rien à fileter…) n'est pas une erreur de
//! l'utilisateur. Le cœur, lui, refuse ces appels avec une erreur `generic` (« give
//! `edges` and/or `faces` »), que le dialogue affichait en rouge (« Opération impossible
//! avec ces valeurs… ») dès le premier geste normal. Cette fonction, branchée sur le
//! dialogue commun (`gustave_shell::MissingCheck`), dit ce qui manque d'après les
//! paramètres et le document : le dialogue montre alors l'indication neutre, ne lance
//! pas d'aperçu voué à l'échec et garde « Valider » grisé. Le rouge reste réservé aux
//! vrais échecs du calcul. Les cotes manquantes (rayon, distance, épaisseur…) restent
//! dites par les champs obligatoires du formulaire (« À compléter : Rayon »).

use gustave_document::Document;
use gustave_widgets::Msg;
use serde_json::Value as Json;

/// `true` when `key` holds a non-empty list or a non-empty text.
fn given(params: &Json, key: &str) -> bool {
    match params.get(key) {
        Some(Json::Array(l)) => !l.is_empty(),
        Some(Json::String(s)) => !s.trim().is_empty(),
        Some(Json::Null) | None => false,
        Some(_) => true,
    }
}

/// What the form of `op` still lacks, as a neutral hint; `None` when it is complete (the
/// preview then decides, and a failure is a real one).
pub(crate) fn missing(op: &str, params: &Json, doc: &Document) -> Option<String> {
    let msg = match op {
        "design.fillet" if !given(params, "edges") && !given(params, "faces") => {
            Msg::MissingFilletEdges
        }
        "design.chamfer" if !given(params, "edges") && !given(params, "faces") => {
            Msg::MissingChamferEdges
        }
        "design.hole" => {
            let placed =
                given(params, "positions") || given(params, "points") || given(params, "sketch");
            if placed {
                return None;
            }
            if given(params, "face") {
                Msg::MissingHolePositions
            } else {
                Msg::MissingHoleFace
            }
        }
        "design.thread" => {
            // Une face seule, en texte ou en liste d'un élément (sélection persistante).
            let face = Some(super::text_of(params, "face"))
                .filter(|f| !f.is_empty())
                .or_else(|| super::single_listed_name(params, "faces"))
                .or_else(|| super::single_listed_name(params, "face"))
                .unwrap_or_default();
            let faces = given(params, "face") || given(params, "faces");
            if !faces && !given(params, "points") {
                Msg::MissingThreadWhere
            } else if !face.is_empty()
                && !super::lot_i4::is_male(params)
                && poncelet_core::thread_stud::is_planar_face(
                    doc,
                    &face,
                    &super::text_of(params, "target"),
                )
            {
                // Face plane : seule une tige filetée (mâle) s'y pose ; le choix reste à
                // faire, ce n'est pas un échec.
                Msg::MissingThreadMale
            } else {
                return None;
            }
        }
        "design.pattern" => match params.get("pattern").and_then(Json::as_str) {
            Some("circular") if !given(params, "axis") => Msg::MissingPatternAxis,
            Some("circular") => return None,
            _ if !given(params, "direction") => Msg::MissingPatternDirection,
            _ if !given(params, "spacing") => Msg::MissingPatternSpacing,
            _ => return None,
        },
        // Lot L1 : élément à choisir, nom de l'élément à enregistrer.
        "design.element" | "design.element.save" => super::lot_l1::missing(op, params, doc)?,
        // Lot L3 : licence à choisir, archive à installer, nom à garder.
        "design.element.share" | "design.element.install" | "design.element.describe" => {
            super::lot_l3::missing(op, params)?
        }
        _ => return None,
    };
    Some(msg.text().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_incomplete_form_says_what_to_choose() {
        let doc = Document::new("t");
        let hint = |op: &str, p: Json| missing(op, &p, &doc);
        assert_eq!(
            hint("design.fillet", json!({"radius": "3 mm", "edges": []})).as_deref(),
            Some(Msg::MissingFilletEdges.text())
        );
        assert_eq!(
            hint("design.fillet", json!({"radius": "3 mm", "edges": ["E"]})),
            None
        );
        assert_eq!(hint("design.chamfer", json!({"faces": ["F"]})), None);
        assert_eq!(
            hint("design.hole", json!({"face": "Plate/end", "positions": []})).as_deref(),
            Some(Msg::MissingHolePositions.text())
        );
        assert_eq!(
            hint("design.hole", json!({"face": "F", "positions": [[1, 2]]})),
            None
        );
        assert_eq!(
            hint("design.thread", json!({"points": []})).as_deref(),
            Some(Msg::MissingThreadWhere.text())
        );
        assert_eq!(
            hint("design.pattern", json!({"direction": "X"})).as_deref(),
            Some(Msg::MissingPatternSpacing.text())
        );
        assert_eq!(hint("design.extrude", json!({})), None);
    }
}
