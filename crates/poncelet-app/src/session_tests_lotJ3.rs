//! Sessions du lot J3 du doc 19 (corrections de la vague 4 : perçage et filetage). Tige
//! au centre d'une face plane (FIL4-1), M12 dans un trou de Ø 12 (FIL4-2), pièce
//! d'étalonnage (FIL4-3), refus rédigé pour le dialogue (FIL4-5), représentation du
//! perçage taraudé (ENV4-1), taraudage modélisé sur des points en un seul objet
//! (FIL4-4). Fichier propre au lot (inclus depuis session_tests.rs).

use super::{App, plate_with_hole_points, toast_texts};
use crate::dialogs::lot_i4;
use crate::model::tests_support::plate_host;
use gustave_api::ExecOptions;
use gustave_document::{Document, ObjectState, Value};
use gustave_shell::DocumentHost;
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
    for _ in 0..4 {
        app.frame(Vec::new());
    }
}

/// Texts painted in a window tall enough for the whole dialog.
fn texts(app: &mut App) -> Vec<String> {
    fn walk(shape: &egui::Shape, texts: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => texts.push(t.galley.text().replace('\u{a0}', " ")),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, texts)),
            _ => {}
        }
    }
    let mut last = Vec::new();
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1280.0, 1800.0),
            )),
            ..egui::RawInput::default()
        };
        app.shell.wait_idle();
        let shell = &mut app.shell;
        let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
        out.textures_delta.clear();
        app.shell.wait_idle();
        last.clear();
        for c in &out.shapes {
            walk(&c.shape, &mut last);
        }
    }
    last
}

fn host(steps: &[(&str, serde_json::Value)]) -> DocumentHost {
    let mut h = crate::demo::new_host(Document::new("t"));
    for (op, p) in steps {
        h.execute(op, p.clone(), ExecOptions::default())
            .unwrap_or_else(|e| panic!("{op}: {e:?}"));
    }
    h
}

/// Block 40 × 40 × 20 mm (`Extrude1`), with an optional hole at the centre of its top.
fn block(hole: Option<serde_json::Value>) -> DocumentHost {
    let mut steps = vec![
        ("sketch.create", json!({"name": "B"})),
        (
            "sketch.rectangle",
            json!({"sketch": "B", "corner": [0, 0], "width": "40 mm", "height": "40 mm"}),
        ),
        (
            "design.extrude",
            json!({"profile": "B", "distance": "20 mm"}),
        ),
    ];
    if let Some(h) = hole {
        steps.push(("design.hole", h));
    }
    host(&steps)
}

fn state_ok(app: &App, name: &str) -> bool {
    let doc = app.shell.host().doc();
    doc.by_name(name)
        .is_some_and(|o| matches!(doc.state(o.id), ObjectState::Ok))
}

// FIL4-1 — Face plane : Mâle choisi d'office, tige au centre de la face.

#[test]
fn a_planar_face_makes_a_stud_at_its_centre() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut app = App::new(block(None));
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell
        .update_dialog(&json!({"face": "Extrude1/end", "designation": "M8"}), true);
    settle(&mut app);
    assert_eq!(draft(&app)["kind"], "external", "{}", draft(&app));
    let t = texts(&mut app);
    assert!(
        t.iter()
            .any(|s| s.starts_with("Au centre de la face : tige")),
        "{t:?}"
    );
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let doc = app.shell.host().doc();
    let stud = doc
        .objects()
        .find(|o| o.kind == poncelet_core::THREAD_KIND)
        .expect("stud");
    assert_eq!(stud.props.get("at_centre"), Some(&Value::Bool(true)));
    let Some(Value::Json(axis)) = doc.outputs(stud.id).and_then(|o| o.get("thread_axis")) else {
        panic!("axis");
    };
    for i in 0..2 {
        let v = axis["start"][i].as_f64().expect("coordinate");
        assert!((v - 20.0).abs() < 1e-6, "{axis}");
    }
}

#[test]
fn a_stud_over_a_hole_is_said_in_the_dialog() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut app = App::new(block(Some(json!({
        "face": "Extrude1/end", "positions": [[20, 20]], "diameter": "12 mm",
        "extent": "through_all"}))));
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell
        .update_dialog(&json!({"face": "Extrude1/end", "designation": "M8"}), true);
    settle(&mut app);
    let t = texts(&mut app);
    assert!(
        t.iter()
            .any(|s| s.starts_with("La tige (Ø 8 mm) posée au centre de la face tomberait")),
        "{t:?}"
    );
    let f = app
        .shell
        .dialog()
        .and_then(|d| d.preview_fault().cloned())
        .expect("refused");
    assert!(f.is(poncelet_core::codes::THREAD_STUD_OFF_FACE), "{f:?}");
}

// FIL4-2 — M12 dans un trou de Ø 12 : la mise aux cotes est cochée et appliquée.

#[test]
fn m12_in_a_nominal_hole_is_brought_to_size() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    lot_i4::set_modeled_by_default(true);
    let mut app = App::new(block(Some(json!({
        "face": "Extrude1/end", "positions": [[20, 20]], "diameter": "12 mm",
        "depth": "15 mm"}))));
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell
        .update_dialog(&json!({"face": "Hole1/rev[1:4]"}), true);
    settle(&mut app);
    app.shell.update_dialog(
        &json!({"face": "Hole1/rev[1:4]", "designation": "M12x1.75"}),
        true,
    );
    settle(&mut app);
    let p = draft(&app);
    assert_eq!(p["representation"], "modeled", "{p}");
    assert_eq!(p["sizing"], true, "{p}");
    let t = texts(&mut app);
    assert!(
        t.iter()
            .any(|s| s.starts_with("M12x1.75 — ") && s.contains("rebouché et repercé")),
        "{t:?}"
    );
    let d = app.shell.dialog().expect("dialog");
    assert!(d.blocked().is_none(), "{:?}", d.blocked());
    assert!(d.preview_error().is_none(), "{:?}", d.preview_error());
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let doc = app.shell.host().doc();
    let t = doc
        .objects()
        .find(|o| o.kind == poncelet_core::THREAD_KIND)
        .expect("thread");
    assert!(
        matches!(doc.state(t.id), ObjectState::Ok),
        "{:?}",
        doc.state(t.id)
    );
}

// FIL4-5 — Trou trop petit : refus rédigé pour le dialogue, sans « Réparer… ».

#[test]
fn a_hole_too_small_is_worded_for_the_dialog() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut app = App::new(block(Some(json!({
        "face": "Extrude1/end", "positions": [[20, 20]], "diameter": "12 mm",
        "depth": "15 mm"}))));
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell.update_dialog(
        &json!({"face": "Hole1/rev[1:4]", "standard": "custom", "major_diameter": "14 mm",
                "tpi": 16, "representation": "cosmetic"}),
        true,
    );
    settle(&mut app);
    let f = app
        .shell
        .dialog()
        .and_then(|d| d.preview_fault().cloned())
        .expect("refused");
    assert!(f.is(poncelet_core::codes::THREAD_SIZE_MISMATCH), "{f:?}");
    let t = texts(&mut app);
    let line = t
        .iter()
        .find(|s| s.starts_with("Le trou (Ø 12 mm) est trop petit"))
        .unwrap_or_else(|| panic!("{t:?}"));
    assert!(line.contains("Mettre la face aux cotes"), "{line}");
    assert!(line.contains("modifiez le diamètre nominal"), "{line}");
    assert!(
        t.iter()
            .all(|s| !s.contains("Réparer") && !s.contains("Thread1")),
        "{t:?}"
    );
}

// ENV4-1 — Perçage taraudé : représentation choisie comme dans le Filetage, d'après la
// préférence ; une seule étape d'annulation.

#[test]
fn a_tapped_hole_follows_the_thread_representation_preference() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    lot_i4::set_modeled_by_default(true);
    let mut app = App::new(plate_host());
    settle(&mut app);
    open(&mut app, "design.hole");
    app.shell.update_dialog(
        &json!({"face": "Plate/end", "positions": [[15, 15]], "hole_type": "tapped",
                "size": "M6x1", "depth": "10 mm"}),
        true,
    );
    settle(&mut app);
    assert_eq!(draft(&app)["representation"], "modeled");
    let t = texts(&mut app);
    for want in [
        "Modélisé (filets dans le solide)",
        "Dessiné (cosmétique)",
        "Profil",
    ] {
        assert!(t.iter().any(|s| s == want), "{want}: {t:?}");
    }
    let undo = app.shell.host().doc().undo_labels().len();
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let doc = app.shell.host().doc();
    assert_eq!(doc.undo_labels().len(), undo + 1);
    let hole = doc
        .objects()
        .find(|o| o.kind == "design.hole")
        .expect("hole");
    assert_eq!(
        hole.props.get("representation"),
        Some(&Value::Text("modeled".into()))
    );
    assert!(state_ok(&app, &hole.name.clone()));
    // Préférence « dessinés » : le perçage s'ouvre en dessiné.
    lot_i4::set_modeled_by_default(false);
    open(&mut app, "design.hole");
    app.shell.update_dialog(
        &json!({"face": "Plate/end", "positions": [[45, 15]], "hole_type": "tapped",
                "size": "M6x1", "depth": "10 mm"}),
        true,
    );
    settle(&mut app);
    assert_eq!(draft(&app)["representation"], "cosmetic");
    lot_i4::set_modeled_by_default(true);
}

// FIL4-4 — Taraudage modélisé sur des points : un objet, rouvert avec ses points, sans
// modification fantôme.

#[test]
fn a_modelled_tapping_at_points_reopens_as_one_hole() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    lot_i4::set_modeled_by_default(true);
    let mut app = App::new(plate_with_hole_points());
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell.update_dialog(
        &json!({"target": "Plate", "points": ["Trous/P0", "Trous/P1"], "designation": "M6x1"}),
        true,
    );
    settle(&mut app);
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let doc = app.shell.host().doc();
    let holes: Vec<String> = doc
        .objects()
        .filter(|o| o.kind == "design.hole")
        .map(|o| o.name.clone())
        .collect();
    assert_eq!(holes.len(), 1, "{holes:?}");
    assert!(doc.objects().all(|o| o.kind != poncelet_core::THREAD_KIND));
    app.shell
        .request(gustave_shell::ShellRequest::Edit(holes[0].clone()));
    settle(&mut app);
    settle(&mut app);
    let d = app.shell.dialog().expect("edit dialog");
    assert_eq!(d.edited(), Some(holes[0].as_str()));
    let p = d.draft_params();
    assert_eq!(p["representation"], "modeled", "{p}");
    assert_eq!(p["points"].as_array().map(Vec::len), Some(2), "{p}");
    assert!(d.is_noop_edit(app.shell.host().doc()), "{p}");
    assert!(d.preview_error().is_none(), "{:?}", d.preview_error());
}

// FIL4-3 — Pièce d'étalonnage : la tige N porte le jeu de l'écrou N (profil Impression
// 3D), comme les vraies pièces.

#[test]
fn each_calibration_stud_carries_the_clearance_of_its_nut() {
    lot_i4::TEST_CLEARANCES.with(|c| *c.borrow_mut() = Some(vec![0.2]));
    let host = crate::demo::new_host(Document::new("t"));
    let mut app = App::new(host);
    settle(&mut app);
    app.shell
        .request(gustave_shell::ShellRequest::NewDocument(Some(
            lot_i4::NEW_THREAD_CALIBRATION,
        )));
    for _ in 0..5 {
        settle(&mut app);
    }
    let doc = app.shell.host().doc();
    let stud = doc
        .objects()
        .find(|o| o.kind == poncelet_core::THREAD_KIND)
        .expect("stud");
    let nut = doc
        .objects()
        .find(|o| o.kind == "design.hole")
        .expect("nut");
    for o in [stud, nut] {
        assert_eq!(
            o.props.get("profile"),
            Some(&Value::Text("print".into())),
            "{}",
            o.name
        );
        let c = format!("{:?}", o.props.get("clearance"));
        assert!(c.contains("0.2"), "{}: {c}", o.name);
    }
    lot_i4::TEST_CLEARANCES.with(|c| *c.borrow_mut() = None);
}

// ENV4-13 — Esquisse de points sélectionnée : ses points sont repris par le Filetage.

#[test]
fn a_selected_point_sketch_fills_the_thread_points() {
    let mut app = App::new(plate_with_hole_points());
    settle(&mut app);
    let at = super::row_center(&app, "Trous");
    app.click(at);
    settle(&mut app);
    open(&mut app, "design.thread");
    let p = draft(&app);
    assert_eq!(p["points"], json!(["Trous/P0", "Trous/P1"]), "{p}");
    assert_eq!(p["target"], "Plate", "{p}");
}
