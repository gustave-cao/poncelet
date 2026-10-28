//! Sessions du lot K1 du doc 19 : l'extrusion fusionne avec les corps qu'elle touche
//! (opération « Fusion automatique », ADR-0026). Le dialogue la propose par défaut, sans corps
//! cible à choisir ; le résultat dit ce qui a été fait (toast et panneau) ; la
//! modification de la fonction refait la décision ; un ancien document sans opération
//! reste « Nouveau corps ». Fichier propre au lot (inclus depuis session_tests.rs).

use super::vague_c::shown_texts;
use super::{App, key, plate_with_pocket_sketch};
use egui::Modifiers;
use gustave_api::ExecOptions;
use gustave_document::Value;
use gustave_widgets::Msg;
use serde_json::json;

fn open(app: &mut App, entry: &str) {
    app.shell.run_entry(&app.ctx.clone(), entry);
    app.frame(Vec::new());
    app.frame(Vec::new());
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.frame(Vec::new());
        app.shell.wait_idle();
    }
}

fn toast_texts(app: &App) -> Vec<String> {
    app.shell
        .toasts()
        .items()
        .iter()
        .map(|t| t.text.clone())
        .collect()
}

fn bodies(app: &App) -> Vec<String> {
    poncelet_core::bodies(app.shell.host().doc())
        .into_iter()
        .map(|b| b.name)
        .collect()
}

fn open_edit(app: &mut App, object: &str) {
    app.shell
        .request(gustave_shell::ShellRequest::Edit(object.into()));
    for _ in 0..4 {
        app.frame(Vec::new());
    }
    let d = app.shell.dialog().expect("edit dialog");
    assert_eq!(d.edited(), Some(object));
}

#[test]
fn k1_the_extrude_dialog_proposes_automatic_without_a_target_body() {
    let mut app = App::new(plate_with_pocket_sketch());
    app.shell.select_by_name("Poche");
    app.frame(Vec::new());
    open(&mut app, "design.extrude");
    let p = app.shell.dialog().expect("dialog").draft_params();
    assert_eq!(p["operation"], "auto", "{p}");
    let texts = shown_texts(&mut app);
    assert!(
        texts.iter().any(|t| t == Msg::OpAuto.text()),
        "« Automatique » shown: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t == Msg::OpAutoHint.text()),
        "the rule is said: {texts:?}"
    );
    // Pas de corps cible à choisir : « Automatique » le trouve au contact.
    let p = app.shell.dialog().expect("dialog").draft_params();
    assert!(p.get("target").is_none_or(|v| v.is_null()), "{p}");
    // Le choix explicite « Ajouter » rend la liste des corps.
    app.shell
        .update_dialog(&json!({"operation": "join"}), false);
    settle(&mut app);
    let p = app.shell.dialog().expect("dialog").draft_params();
    assert_eq!(p["target"], "Plate", "{p}");
}

#[test]
fn k1_a_boss_on_a_face_merges_and_the_toast_says_with_which_body() {
    let mut app = App::new(plate_with_pocket_sketch());
    app.shell.select_by_name("Poche");
    app.frame(Vec::new());
    open(&mut app, "design.extrude");
    app.shell.update_dialog(&json!({"distance": "3 mm"}), true);
    settle(&mut app);
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    assert_eq!(bodies(&app), ["Plate"], "{:?}", toast_texts(&app));
    let toasts = toast_texts(&app);
    assert!(
        toasts.iter().any(|t| t.contains("fusionné avec Plate")),
        "{toasts:?}"
    );
    // Panneau des propriétés : l'opération dit ce qu'elle a fait.
    let doc = app.shell.host().doc();
    let e = doc
        .objects()
        .find(|o| o.kind == "design.extrude" && o.name != "Plate")
        .expect("extrusion");
    assert_eq!(
        crate::present::auto_text(doc, e),
        "Fusionné avec Plate (fusion automatique)"
    );
}

#[test]
fn k1_an_extrusion_touching_nothing_says_new_body() {
    let mut h = plate_with_pocket_sketch();
    h.execute(
        "design.sketch.create",
        json!({"name": "Loin", "plane": "XY"}),
        ExecOptions::default(),
    )
    .expect("sketch");
    h.execute(
        "sketch.draw",
        json!({"sketch": "Loin", "shape": {"rectangle": {"corner": [100, 0], "opposite": [110, 10]}}}),
        ExecOptions::default(),
    )
    .expect("rectangle");
    let mut app = App::new(h);
    app.shell.select_by_name("Loin");
    app.frame(Vec::new());
    open(&mut app, "design.extrude");
    app.shell.update_dialog(&json!({"distance": "5 mm"}), true);
    settle(&mut app);
    app.shell.apply_dialog();
    settle(&mut app);
    assert_eq!(bodies(&app).len(), 2, "{:?}", toast_texts(&app));
    let toasts = toast_texts(&app);
    assert!(
        toasts
            .iter()
            .any(|t| t.contains("nouveau corps, il ne touche aucun corps existant")),
        "{toasts:?}"
    );
}

#[test]
fn k1_editing_an_automatic_extrusion_decides_again() {
    let mut h = plate_with_pocket_sketch();
    // Bossage posé au-dessus de la plaque (8 mm) à 12 mm : il ne la touche pas.
    h.execute(
        "design.sketch.create",
        json!({"name": "Haut", "plane": "XY", "plane_offset": "12 mm"}),
        ExecOptions::default(),
    )
    .expect("sketch");
    h.execute(
        "sketch.draw",
        json!({"sketch": "Haut", "shape": {"rectangle": {"corner": [5, 5], "opposite": [15, 15]}}}),
        ExecOptions::default(),
    )
    .expect("rectangle");
    let r = h
        .execute(
            "design.extrude",
            json!({"profile": "Haut", "distance": "3 mm", "name": "Bossage"}),
            ExecOptions::default(),
        )
        .expect("extrude");
    assert_eq!(r.result["auto"]["result"], "new", "{}", r.result);
    let mut app = App::new(h);
    assert_eq!(bodies(&app), ["Plate", "Bossage"]);
    // Vers le bas jusqu'à la plaque : la modification refait la décision, il fusionne.
    open_edit(&mut app, "Bossage");
    app.shell
        .update_dialog(&json!({"distance": "5 mm", "direction": "reverse"}), true);
    settle(&mut app);
    app.shell.apply_dialog();
    settle(&mut app);
    assert_eq!(bodies(&app), ["Plate"], "{:?}", toast_texts(&app));
    // Une seule étape d'annulation.
    app.frame(vec![key(egui::Key::Z, Modifiers::COMMAND)]);
    settle(&mut app);
    assert_eq!(bodies(&app), ["Plate", "Bossage"]);
}

#[test]
fn k1_an_old_feature_without_operation_stays_a_new_body_when_edited() {
    let mut h = plate_with_pocket_sketch();
    h.execute(
        "design.extrude",
        json!({"profile": "Poche", "distance": "3 mm", "operation": "new", "name": "Ancien"}),
        ExecOptions::default(),
    )
    .expect("extrude");
    // Un ancien fichier n'enregistrait pas l'opération.
    let id = h.doc().by_name("Ancien").expect("feature").id;
    h.execute(
        "core.property.remove",
        json!({"object": id.to_string(), "key": "operation"}),
        ExecOptions::default(),
    )
    .expect("remove");
    let mut app = App::new(h);
    assert_eq!(bodies(&app), ["Plate", "Ancien"]);
    open_edit(&mut app, "Ancien");
    let p = app.shell.dialog().expect("dialog").draft_params();
    assert_eq!(p["operation"], "new", "{p}");
    app.shell.update_dialog(&json!({"distance": "4 mm"}), true);
    settle(&mut app);
    app.shell.apply_dialog();
    settle(&mut app);
    assert_eq!(bodies(&app), ["Plate", "Ancien"], "{:?}", toast_texts(&app));
    let o = app.shell.host().doc().by_name("Ancien").expect("feature");
    assert!(
        !matches!(o.props.get("operation"), Some(Value::Text(t)) if t == "auto"),
        "{:?}",
        o.props.get("operation")
    );
}
