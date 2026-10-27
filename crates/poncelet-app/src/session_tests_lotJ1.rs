//! Sessions du lot J, J1 (corrections de la vague 4 des testeurs : Tab, frappe directe,
//! virgule décimale). Fichier propre au lot (inclus depuis session_tests.rs).

use super::{App, key, plate_with_pocket_sketch, toast_texts};
use crate::model::tests_support::plate_host;
use egui::{Event, Modifiers};
use gustave_api::ExecOptions;
use gustave_widgets::i18n::Msg;
use serde_json::json;

fn open(app: &mut App, entry: &str) {
    app.shell.run_entry(&app.ctx.clone(), entry);
    app.frame(Vec::new());
    app.frame(Vec::new());
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.frame(Vec::new());
    }
}

/// Types `text` outside any field, as a keyboard does: the press of each key, then its
/// character.
fn type_keys(app: &mut App, text: &str) {
    for c in text.chars() {
        let k = match c {
            '0'..='9' => egui::Key::from_name(&c.to_string()),
            '.' => Some(egui::Key::Period),
            ',' => Some(egui::Key::Comma),
            '-' => Some(egui::Key::Minus),
            _ => egui::Key::from_name(&c.to_ascii_uppercase().to_string()),
        };
        let mut events = Vec::new();
        if let Some(k) = k {
            events.push(key(k, Modifiers::NONE));
        }
        events.push(Event::Text(c.to_string()));
        app.frame(events);
    }
    app.frame(Vec::new());
}

fn tab(app: &mut App) {
    app.frame(vec![key(egui::Key::Tab, Modifiers::NONE)]);
    app.frame(Vec::new());
    app.frame(Vec::new());
}

/// Number written in a field (`12` or `"12 mm"`).
fn num(v: &serde_json::Value) -> Option<f64> {
    v.as_f64().or_else(|| {
        v.as_str()?
            .trim()
            .trim_end_matches("mm")
            .trim()
            .replace(',', ".")
            .parse()
            .ok()
    })
}

fn draft(app: &App) -> serde_json::Value {
    app.shell.dialog().expect("dialog").draft_params()
}

/// R-1901 (PIE4-1) : dans un dialogue à un seul champ de valeur, Tab reboucle sur lui en
/// sélectionnant son texte : « 2 Tab 1 » donne 1 mm (et non 21 mm).
#[test]
fn r1901_tab_in_a_single_field_dialog_replaces_the_value() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.shell");
    type_keys(&mut app, "2");
    assert_eq!(num(&draft(&app)["thickness"]), Some(2.0));
    tab(&mut app);
    assert!(app.ctx.text_edit_focused(), "the field keeps the focus");
    type_keys(&mut app, "1");
    let p = draft(&app);
    assert_eq!(num(&p["thickness"]), Some(1.0), "{p}");
    // Extrusion : « 12 Tab 5 » donne 5 mm, plus 125 mm.
    let mut app = App::new(plate_with_pocket_sketch());
    app.shell.select_by_name("Poche");
    app.frame(Vec::new());
    open(&mut app, "design.extrude");
    type_keys(&mut app, "12");
    tab(&mut app);
    type_keys(&mut app, "5");
    let p = draft(&app);
    assert_eq!(num(&p["distance"]), Some(5.0), "{p}");
}

/// R-1901 : le champ principal a le focus implicite de la frappe directe ; le premier
/// Tab, avant toute saisie, va donc au champ suivant (Chanfrein « Distance et angle » :
/// l'angle), texte sélectionné.
#[test]
fn r1901_first_tab_goes_to_the_field_after_the_primary_one() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.chamfer");
    app.shell.update_dialog(
        &json!({"distance": "1 mm", "angle": "45 deg", "faces": ["Plate/end"]}),
        false,
    );
    app.frame(Vec::new());
    tab(&mut app);
    assert!(app.ctx.text_edit_focused());
    app.frame(vec![Event::Text("30".into())]);
    app.frame(Vec::new());
    let p = draft(&app);
    assert_eq!(num(&p["angle"]), Some(30.0), "{p}");
    assert_eq!(num(&p["distance"]), Some(1.0), "{p}");
}

/// R-1905 (PIE4-7) : `,5` vaut 0,5 comme `.5`.
#[test]
fn r1905_a_leading_decimal_comma_is_accepted() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.fillet");
    type_keys(&mut app, ",5");
    let p = draft(&app);
    assert_eq!(num(&p["radius"]), Some(0.5), "{p}");
    let d = app.shell.dialog().expect("dialog");
    assert!(
        d.blocked().is_none_or(|b| !b.contains(",5")),
        "{:?}",
        d.blocked()
    );
}

/// Shaft Ø 12 × 25 (`Arbre`), for a thread on its cylindrical face.
fn shaft() -> gustave_shell::DocumentHost {
    let mut h = crate::demo::new_host(gustave_document::Document::new("t"));
    for (op, p) in [
        ("sketch.create", json!({"name": "A"})),
        (
            "sketch.add_circle",
            json!({"sketch": "A", "center": [0, 0], "radius": 6}),
        ),
        (
            "design.extrude",
            json!({"name": "Arbre", "profile": "A", "distance": "25 mm"}),
        ),
    ] {
        h.execute(op, p, ExecOptions::default()).expect(op);
    }
    h
}

/// R-1904 (ENV4-2, PIE4-5) : filetage posé sur une face cylindrique en « Toute la face » :
/// le chiffre tapé va à la longueur filetée (l'étendue passe en « Longueur »).
#[test]
fn r1904_typing_on_a_threaded_face_sets_the_threaded_length() {
    let mut app = App::new(shaft());
    settle(&mut app);
    open(&mut app, "design.thread");
    let mesh = app.wb().bodies()[0].mesh.clone();
    let side = (0..256)
        .map(|f| mesh.face_name(f))
        .find(|n| n.contains("side"))
        .expect("side face")
        .to_string();
    app.shell
        .update_dialog(&json!({"face": side, "target": "Arbre"}), true);
    settle(&mut app);
    type_keys(&mut app, "8");
    let p = draft(&app);
    assert_eq!(num(&p["length"]), Some(8.0), "{p}");
    assert_eq!(p["extent"], "length", "{p}");
}

/// R-1904 (ENV4-2) : tige filetée posée sur une face plane : le chiffre tapé va à la
/// longueur de la tige, et ne bascule pas la vue.
#[test]
fn r1904_typing_on_a_planar_stud_sets_the_stud_length() {
    let mut app = App::new(plate_host());
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell.update_dialog(
        &json!({"face": "Plate/end", "target": "Plate", "kind": "external",
                "designation": "M3x0.5"}),
        true,
    );
    settle(&mut app);
    let before = app.wb().view().camera;
    type_keys(&mut app, "15");
    let p = draft(&app);
    assert_eq!(num(&p["stud_length"]), Some(15.0), "{p}");
    assert_eq!(app.wb().view().camera, before, "the view did not turn");
}

/// R-1904 (PIE4-5) : une fonction ouverte sans champ principal (Extrusion « À travers
/// tout », Symétrie) : un chiffre ne change pas la vue et un court message le dit.
#[test]
fn r1904_without_a_primary_field_a_digit_explains_and_keeps_the_view() {
    let mut app = App::new(plate_with_pocket_sketch());
    app.shell.select_by_name("Poche");
    app.frame(Vec::new());
    open(&mut app, "design.extrude");
    app.shell
        .update_dialog(&json!({"extent": "through_all"}), false);
    settle(&mut app);
    let before = app.wb().view().camera;
    type_keys(&mut app, "7");
    assert_eq!(app.wb().view().camera, before, "the view did not turn");
    assert!(
        toast_texts(&app)
            .iter()
            .any(|t| t == Msg::TypeAheadNoValue.text()),
        "{:?}",
        toast_texts(&app)
    );
    assert!(!app.ctx.text_edit_focused());
}

/// R-1912 (ENV4-9) : l'aide des raccourcis montre M (mode de tracé suivant) avec
/// l'esquisse, la frappe directe et Tab.
#[test]
fn r1912_the_shortcuts_help_shows_m_typing_and_tab() {
    let app = App::new(plate_host());
    let groups = app.shell.shortcut_groups(&app.ctx);
    let sketch = groups
        .iter()
        .find(|(t, _)| t == Msg::ModeSketch.text())
        .expect("sketch group");
    assert!(
        sketch
            .1
            .iter()
            .any(|(l, k)| l == Msg::SkModeShortcut.text() && k == "M"),
        "{sketch:?}"
    );
    let typing = groups
        .iter()
        .find(|(t, _)| t == Msg::ShortcutsTyping.text())
        .expect("typing group");
    assert!(typing.1.iter().any(|(_, k)| k == "Tab"), "{typing:?}");
}
