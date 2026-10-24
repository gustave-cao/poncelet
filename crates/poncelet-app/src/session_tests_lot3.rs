//! Sessions du lot 3 de la revue doc 19 (dialogues et saisie) : remplacement d'un
//! dialogue modifié, raccourcis pendant un dialogue, état d'un dialogue fermé, Valider
//! bloqué par une erreur, virgule décimale, extrusion sur une face.

use super::{App, key, plate_with_pocket_sketch};
use crate::model::tests_support::plate_host;
use egui::Modifiers;
use serde_json::json;

fn open(app: &mut App, op: &str) {
    app.shell.run_entry(&app.ctx.clone(), op);
    app.frame(Vec::new());
    app.frame(Vec::new());
}

fn open_op(app: &App) -> Option<String> {
    app.shell.open_operation().map(str::to_string)
}

#[test]
fn a_modified_dialog_is_not_replaced_without_asking() {
    // R-305 : une autre commande ne remplace plus en silence un dialogue modifié.
    let mut app = App::new(plate_host());
    open(&mut app, "design.chamfer");
    // Non modifié : remplacé sans question.
    open(&mut app, "design.fillet");
    assert_eq!(open_op(&app).as_deref(), Some("design.fillet"));
    assert!(app.shell.pending_replacement().is_none());
    // Modifié : la question est posée, le dialogue reste.
    app.shell.update_dialog(&json!({"radius": "3 mm"}), false);
    app.frame(Vec::new());
    open(&mut app, "design.chamfer");
    assert_eq!(open_op(&app).as_deref(), Some("design.fillet"));
    assert_eq!(app.shell.pending_replacement(), Some("design.chamfer"));
    // « Continuer » : rien ne change.
    app.shell.resolve_replacement(false);
    app.frame(Vec::new());
    assert_eq!(open_op(&app).as_deref(), Some("design.fillet"));
    assert_eq!(
        app.shell.dialog().expect("fillet").draft_params()["radius"],
        "3 mm"
    );
    // « Abandonner et ouvrir » : le nouveau dialogue remplace l'ancien.
    open(&mut app, "design.chamfer");
    app.shell.resolve_replacement(true);
    app.frame(Vec::new());
    assert_eq!(open_op(&app).as_deref(), Some("design.chamfer"));
}

#[test]
fn single_key_shortcuts_do_nothing_while_a_dialog_is_open() {
    // R-305 / R-306 : un dialogue d'opération (même ancré) possède le clavier ; Suppr
    // n'ouvre pas la boîte de suppression par-dessus, E ne remplace pas le dialogue.
    let mut app = App::new(plate_host());
    app.shell.select_by_name("Plate");
    app.frame(Vec::new());
    open(&mut app, "design.fillet");
    app.frame(vec![key(egui::Key::E, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert_eq!(open_op(&app).as_deref(), Some("design.fillet"));
    app.frame(vec![key(egui::Key::Delete, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert!(app.wb().remove_dialog().is_none());
    // Dialogue fermé : la touche agit de nouveau.
    app.frame(vec![key(egui::Key::Escape, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert!(open_op(&app).is_none());
    app.frame(vec![key(egui::Key::E, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert_eq!(open_op(&app).as_deref(), Some("design.extrude"));
}

#[test]
fn a_closed_dialog_leaves_no_active_field_behind() {
    // R-307 : champ actif et brouillon d'un dialogue fermé ne survivent pas.
    let mut app = App::new(plate_host());
    open(&mut app, "design.hole");
    assert!(app.wb().active_field().is_some());
    app.frame(vec![key(egui::Key::Escape, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert!(open_op(&app).is_none());
    assert!(app.wb().active_field().is_none());
}

#[test]
fn validate_is_refused_while_the_preview_fails_and_commas_are_decimals() {
    // R-304 : Valider refusé tant que l'aperçu est en erreur ; l'erreur s'efface à la
    // modification. R-301 : `12,5 mm` est une distance valide.
    let mut app = App::new(plate_with_pocket_sketch());
    app.shell.select_by_name("Poche");
    app.frame(Vec::new());
    open(&mut app, "design.extrude");
    app.shell
        .update_dialog(&json!({"operation": "new", "distance": "abc"}), true);
    app.frame(Vec::new());
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("dialog");
    assert!(d.blocked().is_some(), "{:?}", d.preview_error());
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.host().doc().by_name("Extrude1").is_none());
    app.shell
        .update_dialog(&json!({"distance": "12,5 mm"}), false);
    // Paramètres modifiés : l'ancienne erreur ne compte plus.
    assert!(
        app.shell
            .dialog()
            .expect("dialog")
            .preview_error()
            .is_none()
    );
    app.frame(Vec::new());
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("dialog");
    assert!(d.blocked().is_none(), "{:?}", d.preview_error());
    app.shell.apply_dialog();
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(open_op(&app).is_none(), "applied");
    let doc = app.shell.host().doc();
    let e = doc
        .objects()
        .find(|o| o.kind == "design.extrude" && o.name != "Plate")
        .expect("extrusion");
    assert!(
        matches!(doc.state(e.id), gustave_document::ObjectState::Ok),
        "{:?}",
        doc.state(e.id)
    );
}

#[test]
fn extruding_a_sketch_on_a_face_adds_to_its_body() {
    // R-318 : esquisse posée sur une face → « Ajouter » au corps porteur ; R-322 : pas de
    // plan d'esquisse propre à la fonction.
    let mut app = App::new(plate_with_pocket_sketch());
    app.shell.select_by_name("Poche");
    app.frame(Vec::new());
    open(&mut app, "design.extrude");
    let p = app.shell.dialog().expect("dialog").draft_params();
    assert_eq!(p["operation"], "join", "{p}");
    assert_eq!(p["target"], "Plate", "{p}");
    assert!(p.get("plane").is_none_or(|v| v.is_null()), "{p}");
    assert!(p.get("face").is_none_or(|v| v.is_null()), "{p}");
}

#[test]
fn value_fields_refuse_an_angle_in_a_length_and_flip_negative_distances() {
    // R-314 : pas d'unité d'angle dans une longueur (ni l'inverse) ; un signe négatif
    // tapé dans la distance d'une extrusion passe dans « Sens ».
    use crate::dialogs::{expected_dimension, field_quantity, negative_literal};
    let h = plate_host();
    let doc = h.doc();
    let length = expected_dimension("distance");
    assert!(field_quantity(doc, "5 deg", length).is_err());
    assert!(field_quantity(doc, "12,5", length).is_ok());
    assert!(field_quantity(doc, "30 mm", expected_dimension("angle")).is_err());
    assert!(field_quantity(doc, "30", expected_dimension("angle")).is_ok());
    assert_eq!(negative_literal("-5 mm").as_deref(), Some("5 mm"));
    assert_eq!(negative_literal("-2,5").as_deref(), Some("2,5"));
    assert!(negative_literal("-L").is_none());
    assert!(negative_literal("5").is_none());
}

#[test]
fn renaming_to_a_taken_name_keeps_the_field_open() {
    // R-316 : nom déjà pris → refusé dans le champ, la saisie reste.
    use egui::Event;
    let mut app = App::new(crate::model::tests_support::plate_with_fillet());
    let fillet = app
        .shell
        .host()
        .doc()
        .by_name("Fillet1")
        .expect("fillet")
        .id;
    app.shell
        .workbench_mut()
        .tree_mut()
        .start_rename(fillet, "");
    app.frame(Vec::new());
    app.frame(vec![Event::Text("Plate".into())]);
    app.frame(vec![key(egui::Key::Enter, Modifiers::NONE)]);
    app.frame(Vec::new());
    let doc = app.shell.host().doc();
    assert_eq!(doc.get(fillet).map(|o| o.name.as_str()), Some("Fillet1"));
    assert!(app.wb().tree().renaming_text() == Some("Plate"));
}

#[test]
fn validating_an_unchanged_edit_writes_nothing() {
    // R-311 : double-clic sur Congé1 puis Valider sans rien changer → aucune étape.
    use egui::Event;
    let mut app = App::new(crate::model::tests_support::plate_with_fillet());
    let at = super::row_center(&app, "Fillet1");
    app.frame(vec![Event::PointerMoved(at)]);
    for _ in 0..2 {
        app.button(at, true);
        app.button(at, false);
    }
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    let d = app.shell.dialog().expect("edit dialog");
    assert_eq!(d.edited(), Some("Fillet1"));
    assert!(
        d.is_noop_edit(app.shell.host().doc()),
        "{:?}",
        d.draft_params()
    );
    assert!(d.preview_error().is_none(), "{:?}", d.preview_error());
    let undo = app.shell.host().doc().undo_labels().len();
    app.shell.apply_dialog();
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none());
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo);
}

#[test]
fn a_pattern_repeats_the_selected_feature() {
    // R-319 : la fonction sélectionnée dans l'arbre devient la fonction répétée.
    let mut app = App::new(plate_host());
    app.shell.select_by_name("Plate");
    app.frame(Vec::new());
    open(&mut app, "design.pattern");
    let p = app.shell.dialog().expect("pattern").draft_params();
    assert_eq!(p["seeds"], json!(["Plate"]), "{p}");
    app.frame(vec![key(egui::Key::Escape, Modifiers::NONE)]);
    app.frame(Vec::new());
    open(&mut app, "design.mirror");
    let p = app.shell.dialog().expect("mirror").draft_params();
    assert_eq!(p["seeds"], json!(["Plate"]), "{p}");
}

#[test]
fn a_blind_hole_has_a_default_depth() {
    // R-317 : profondeur par défaut (2 × D) au lieu d'un champ vide en erreur.
    use crate::dialogs::default_hole_depth;
    assert_eq!(default_hole_depth("M6").as_deref(), Some("12 mm"));
    assert_eq!(default_hole_depth("M10x1.5-6H").as_deref(), Some("20 mm"));
    assert!(default_hole_depth("1/4-20 UNC").is_none());
    let mut app = App::new(plate_host());
    open(&mut app, "design.hole");
    let p = app.shell.dialog().expect("hole").draft_params();
    assert_eq!(p["depth"], "12 mm", "{p}");
    // R-304 : face obligatoire manquante → Valider refusé.
    assert!(app.shell.dialog().expect("hole").blocked().is_some());
}

#[test]
fn a_check_result_is_cleared_when_a_parameter_changes() {
    // R-320 : le résultat d'une lecture ne survit pas à un changement de paramètre.
    let mut app = App::new(plate_host());
    open(&mut app, "design.check");
    app.shell.apply_dialog();
    for _ in 0..4 {
        app.frame(Vec::new());
    }
    assert_eq!(open_op(&app).as_deref(), Some("design.check"));
    assert!(app.shell.dialog().expect("check").result().is_some());
    app.shell.update_dialog(&json!({"body": "Plate"}), false);
    assert!(app.shell.dialog().expect("check").result().is_none());
}
