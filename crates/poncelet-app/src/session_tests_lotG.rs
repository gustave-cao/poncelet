//! Sessions du lot G de la revue doc 19 : raccourci du Congé (R-1401). Fichier propre au
//! lot (inclus depuis session_tests.rs).

use super::{App, key};
use crate::model::tests_support::plate_host;
use egui::{Event, Modifiers};

fn shift_f(app: &mut App) {
    app.frame(vec![key(egui::Key::F, Modifiers::SHIFT)]);
    app.frame(Vec::new());
}

/// R-1401 : Maj+F ouvre le Congé en pièce ; l'aide, la palette et l'infobulle (même
/// registre) l'annoncent ; F seul reste « Tout voir ».
#[test]
fn r1401_shift_f_opens_fillet_in_a_part() {
    let mut app = App::new(plate_host());
    app.frame(vec![key(egui::Key::F, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert_eq!(app.shell.open_operation(), None, "F alone fits the view");
    shift_f(&mut app);
    assert_eq!(app.shell.open_operation(), Some("design.fillet"));

    let groups = app.shell.shortcut_groups(&app.ctx);
    let all: Vec<&(String, String)> = groups.iter().flat_map(|(_, l)| l).collect();
    assert!(
        all.iter().any(|(l, k)| l == "Congé" && k == "Maj+F"),
        "{groups:?}"
    );
    assert!(all.iter().any(|(l, k)| l == "Tout voir" && k == "F"));
    let palette = app.shell.palette_entries(&app.ctx);
    let fillet = palette
        .iter()
        .find(|i| i.title == "Congé")
        .expect("Congé in the palette");
    assert_eq!(fillet.shortcut.as_deref(), Some("Maj+F"));
}

/// R-1401 : pendant une saisie (renommage dans l'arbre), Maj+F tape « F » et n'ouvre rien.
#[test]
fn r1401_shift_f_types_while_renaming() {
    let mut app = App::new(plate_host());
    let plate = app.shell.host().doc().by_name("Plate").expect("plate").id;
    app.shell.workbench_mut().tree_mut().start_rename(plate, "");
    app.frame(Vec::new());
    app.frame(vec![
        key(egui::Key::F, Modifiers::SHIFT),
        Event::Text("F".into()),
    ]);
    app.frame(Vec::new());
    assert_eq!(app.shell.open_operation(), None);
    assert_eq!(app.wb().tree().renaming_text(), Some("F"));
}

/// R-1401 : un dialogue ouvert garde le clavier : Maj+F ne remplace pas l'extrusion.
#[test]
fn r1401_shift_f_does_not_replace_an_open_dialog() {
    let mut app = App::new(plate_host());
    app.shell.trigger_action(&app.ctx.clone(), "design.extrude");
    app.frame(Vec::new());
    shift_f(&mut app);
    assert_eq!(app.shell.open_operation(), Some("design.extrude"));
}

/// R-1401 : en esquisse, Maj+F n'a pas de sens (le congé est une fonction 3D) : rien ne
/// s'ouvre, on reste dans l'esquisse.
#[test]
fn r1401_shift_f_does_nothing_in_a_sketch() {
    let mut app = App::new(plate_host());
    let sketch = app
        .shell
        .host()
        .doc()
        .objects()
        .find(|o| o.kind == "sketch.sketch")
        .map(|o| o.name.clone())
        .expect("sketch");
    app.shell.select_by_name(&sketch);
    app.frame(Vec::new());
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.line");
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(app.wb().mode(), crate::workbench::Mode::Sketch);
    shift_f(&mut app);
    assert_eq!(app.shell.open_operation(), None);
    assert_eq!(app.wb().mode(), crate::workbench::Mode::Sketch);
}
