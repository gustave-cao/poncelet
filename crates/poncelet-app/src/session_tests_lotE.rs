// Sessions sans fenêtre du lot E de la revue doc 19 (perçage et filetage, demandes de
// l'utilisateur, R-1201 à R-1206). Fichier propre au lot (inclus depuis session_tests.rs).

use super::{App, row_center, toast_texts};
use crate::model::tests_support::plate_host;
use gustave_api::ExecOptions;
use gustave_document::{ObjectState, Value};
use serde_json::json;

fn open(app: &mut App, op: &str) {
    app.shell.run_entry(&app.ctx.clone(), op);
    app.frame(Vec::new());
    app.frame(Vec::new());
}

fn draft(app: &App) -> serde_json::Value {
    app.shell.dialog().expect("dialog").draft_params()
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.frame(Vec::new());
    }
}

/// Opens the edit dialog of `name` by a double click on its row.
fn edit(app: &mut App, name: &str) {
    let at = row_center(app, name);
    app.frame(vec![egui::Event::PointerMoved(at)]);
    for _ in 0..2 {
        app.button(at, true);
        app.button(at, false);
    }
    settle(app);
}

// R-1201 — Perçage : cotes libres, vides par défaut.

#[test]
fn hole_dimensions_are_free_fields_empty_by_default() {
    let mut h = plate_host();
    h.execute(
        "core.parameter.set",
        json!({"name": "Prof", "value": "6 mm", "unit": "mm"}),
        ExecOptions::default(),
    )
    .expect("parameter");
    let mut app = App::new(h);
    open(&mut app, "design.hole");
    let p = draft(&app);
    for k in ["size", "diameter", "depth", "cbore_diameter", "csink_diameter"] {
        assert!(p.get(k).is_none_or(|v| v.is_null()), "{k}: {p}");
    }
    // Type « Taraudé » : aucune désignation préremplie (plus de M6 par défaut).
    app.shell
        .update_dialog(&json!({"hole_type": "tapped"}), false);
    settle(&mut app);
    let p = draft(&app);
    assert!(p.get("size").is_none_or(|v| v.is_null()), "{p}");
    // Lamé : cotes saisies avec virgule décimale et paramètre ; aperçu puis Valider.
    app.shell.update_dialog(
        &json!({"hole_type": "counterbore", "face": "Plate/end", "target": "Plate",
                "positions": [[30, 20]], "diameter": "5,5 mm", "cbore_diameter": "9,5 mm",
                "cbore_depth": "Prof / 2", "depth": "Prof"}),
        true,
    );
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog");
    assert!(d.blocked().is_none(), "{:?}", d.blocked());
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let doc = app.shell.host().doc();
    let hole = doc.by_name("Hole1").expect("hole");
    assert!(matches!(doc.state(hole.id), ObjectState::Ok), "{:?}", doc.state(hole.id));
    assert!(hole.props.get("size").is_none(), "{:?}", hole.props);
    let text = |k: &str| match hole.props.get(k) {
        Some(Value::Expr(e)) => e.clone(),
        other => format!("{other:?}"),
    };
    assert_eq!(text("diameter"), "5,5 mm");
    assert_eq!(text("cbore_depth"), "Prof / 2");
}

#[test]
fn a_hole_without_diameter_or_depth_cannot_be_validated() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.hole");
    app.shell.update_dialog(
        &json!({"face": "Plate/end", "target": "Plate", "positions": [[30, 20]]}),
        true,
    );
    settle(&mut app);
    assert!(crate::dialogs::hole_missing_diameter(&draft(&app)));
    assert!(app.shell.dialog().expect("dialog").blocked().is_some());
    app.shell
        .update_dialog(&json!({"diameter": "4 mm", "extent": "through_all"}), true);
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog");
    assert!(d.blocked().is_none(), "{:?}", d.blocked());
}

#[test]
fn a_hole_suggestion_fills_the_fields() {
    use poncelet_core::hole_std::{Fit, screw_holes};
    let m6 = screw_holes("M6").expect("M6");
    // Suggestion facultative : elle remplit les champs, puis ne restreint plus rien.
    let mut p = json!({"hole_type": "counterbore", "size": "M6", "depth": "10 mm"});
    assert!(crate::dialogs::fill_hole_from_screw(&mut p, "counterbore", m6, Fit::Normal).is_none());
    assert_eq!(p["diameter"], "6.6 mm", "{p}");
    assert_eq!(p["cbore_diameter"], json!(format!("{} mm", crate::dialogs::fmt_mm(m6.cbore_diameter))));
    assert!(p.get("size").is_none_or(|v| v.is_null()), "{p}");
    assert_eq!(p["depth"], "10 mm");
    let mut p = json!({"hole_type": "simple"});
    crate::dialogs::fill_hole_from_screw(&mut p, "simple", m6, Fit::Close);
    assert_eq!(p["diameter"], "6.4 mm", "{p}");
    // Le champ reste libre : une autre valeur est acceptée telle quelle par le cœur.
    let mut h = plate_host();
    h.execute(
        "design.hole",
        json!({"face": "Plate/end", "positions": [[30, 20]], "diameter": "6.62 mm",
               "extent": "through_all"}),
        ExecOptions::default(),
    )
    .expect("free diameter");
}

#[test]
fn an_old_hole_reads_the_same() {
    // Document écrit avant R-1201 : taille de vis sans diamètre ; il se relit, se
    // reconstruit et se rouvre sans modification.
    let mut h = plate_host();
    h.execute(
        "design.hole",
        json!({"face": "Plate/end", "positions": [[30, 20]], "size": "M6", "fit": "normal",
               "depth": "12 mm"}),
        ExecOptions::default(),
    )
    .expect("old hole");
    let mut app = App::new(h);
    settle(&mut app);
    edit(&mut app, "Hole1");
    let d = app.shell.dialog().expect("edit dialog");
    assert_eq!(d.edited(), Some("Hole1"));
    let p = d.draft_params();
    assert_eq!(p["size"], "M6", "{p}");
    assert!(p.get("diameter").is_none_or(|v| v.is_null()), "{p}");
    assert!(!crate::dialogs::hole_missing_diameter(&p));
    assert!(d.is_noop_edit(app.shell.host().doc()), "{p}");
    assert!(d.preview_error().is_none(), "{:?}", d.preview_error());
}
