//! Sessions du lot H3 de la revue doc 19 (avant la 0.1 alpha : modélisation de pièce,
//! rapport PIE3). Fichier propre au lot (inclus depuis session_tests.rs).

use super::{App, key};
use crate::model::tests_support::plate_host;
use egui::{Modifiers, RawInput, Rect, pos2, vec2};
use serde_json::json;

fn open(app: &mut App, entry: &str) {
    app.shell.run_entry(&app.ctx.clone(), entry);
    app.frame(Vec::new());
    app.frame(Vec::new());
}

fn press(app: &mut App, k: egui::Key) {
    app.frame(vec![key(k, Modifiers::NONE)]);
    app.frame(Vec::new());
}

/// Accessible nodes of the current frame: `(role, label, rect)`.
fn nodes(app: &mut App) -> Vec<(egui::accesskit::Role, String, Rect)> {
    app.ctx.enable_accesskit();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
        ..RawInput::default()
    };
    let shell = &mut app.shell;
    let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
    out.textures_delta.clear();
    app.shell.wait_idle();
    let mut all = Vec::new();
    if let Some(update) = &out.platform_output.accesskit_update {
        for (_, n) in &update.nodes {
            if let Some(b) = n.bounds() {
                all.push((
                    n.role(),
                    n.label().unwrap_or_default().to_string(),
                    Rect::from_min_max(
                        pos2(b.x0 as f32, b.y0 as f32),
                        pos2(b.x1 as f32, b.y1 as f32),
                    ),
                ));
            }
        }
    }
    all
}

/// Rectangles of the text fields of the frame, top to bottom.
fn text_fields(app: &mut App) -> Vec<Rect> {
    let mut r: Vec<Rect> = nodes(app)
        .into_iter()
        .filter(|(role, _, _)| {
            matches!(
                role,
                egui::accesskit::Role::TextInput | egui::accesskit::Role::SpinButton
            )
        })
        .map(|(_, _, r)| r)
        .collect();
    r.sort_by(|a, b| a.top().total_cmp(&b.top()));
    r
}

/// Rectangle of the widget named `label`.
fn named(app: &mut App, label: &str) -> Option<Rect> {
    nodes(app)
        .into_iter()
        .find(|(_, l, _)| l == label)
        .map(|(_, _, r)| r)
}

/// Types `text` in the first text field of the open dialog.
fn type_in_first_field(app: &mut App, text: &str) {
    let fields = text_fields(app);
    let dialog = fields.first().copied().expect("a text field in the dialog");
    app.click(dialog.center());
    app.frame(vec![key(egui::Key::A, Modifiers::COMMAND)]);
    app.frame(vec![egui::Event::Text(text.into())]);
    app.frame(Vec::new());
    assert!(app.ctx.text_edit_focused(), "the field has the focus");
}

/// R-1601 (PIE3-5) : Échap dans un champ d'un dialogue de fonction quitte le champ (sa
/// saisie est annulée), le dialogue reste ouvert ; Échap suivant, sur un dialogue modifié,
/// pose la question « Abandonner … ? » ; Échap sur la question vaut « Continuer » ;
/// « Abandonner » ferme le dialogue sans étape d'annulation.
#[test]
fn r1601_escape_in_a_field_leaves_the_field_then_asks() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.chamfer");
    app.shell
        .update_dialog(&json!({"distance": "1 mm", "faces": ["Plate/end"]}), false);
    app.frame(Vec::new());
    type_in_first_field(&mut app, "2");
    let undo = app.shell.host().doc().undo_labels().len();
    // Premier Échap : le champ perd le focus, le dialogue reste.
    press(&mut app, egui::Key::Escape);
    assert!(
        app.shell.dialog().is_some(),
        "Escape in a field keeps the dialog"
    );
    assert!(!app.ctx.text_edit_focused(), "the field lost the focus");
    assert!(!app.shell.pending_close(), "no question yet");
    // Échap suivant : dialogue modifié, la question est posée.
    press(&mut app, egui::Key::Escape);
    assert!(
        app.shell.dialog().is_some(),
        "the dialog waits for the answer"
    );
    assert!(app.shell.pending_close(), "« Abandon? » is asked");
    // Échap sur la question : « Continuer », saisie intacte.
    press(&mut app, egui::Key::Escape);
    assert!(!app.shell.pending_close());
    let d = app.shell.dialog().expect("dialog kept");
    assert_eq!(d.draft_params()["faces"], json!(["Plate/end"]));
    // Échap, puis « Abandonner » : fermé, rien d'écrit.
    press(&mut app, egui::Key::Escape);
    assert!(app.shell.pending_close());
    let at = named(&mut app, "Abandonner").expect("abandon button");
    app.click(at.center());
    assert!(app.shell.dialog().is_none(), "abandoned");
    assert!(!app.shell.pending_close());
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo);
}

/// R-1601 : un dialogue intact se ferme toujours d'un seul Échap, sans question.
#[test]
fn r1601_escape_closes_an_untouched_dialog_at_once() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.extrude");
    assert!(app.shell.dialog().is_some());
    press(&mut app, egui::Key::Escape);
    assert!(app.shell.dialog().is_none(), "untouched: closed at once");
    assert!(!app.shell.pending_close());
}

/// R-1603 (PIE3-2) : Congé et Chanfrein proposent « Propager aux arêtes tangentes »,
/// coché par défaut ; le décocher écrit `tangent = false`, que la modification relit.
#[test]
fn r1603_dressup_dialogs_offer_the_tangent_chain() {
    for op in ["design.fillet", "design.chamfer"] {
        let mut app = App::new(plate_host());
        open(&mut app, op);
        let all = nodes(&mut app);
        let (role, _, at) = all
            .iter()
            .find(|(_, l, _)| l == "Propager aux arêtes tangentes")
            .cloned()
            .unwrap_or_else(|| panic!("{op}: tangent option shown"));
        assert_eq!(role, egui::accesskit::Role::CheckBox, "{op}");
        let d = app.shell.dialog().expect("dialog");
        assert_eq!(d.draft_params()["tangent"], json!(true), "{op}: checked");
        app.click(at.center());
        let d = app.shell.dialog().expect("dialog");
        assert_eq!(d.draft_params()["tangent"], json!(false), "{op}");
    }
}
