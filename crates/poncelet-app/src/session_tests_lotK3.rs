//! Sessions du lot K3 du doc 19 (retours avant publication) : perçage aux modificateurs
//! cumulables. Le dialogue Perçage suit l'ordre Position → Entrée → Trou → Fond ; les
//! choix se cumulent (lamage + taraudage, fraisure + passage de vis…) en une seule
//! fonction et une seule étape d'annulation ; les combinaisons impossibles sont dites à
//! côté des champs ; un ancien perçage se rouvre sans changer. Fichier propre au lot
//! (inclus depuis session_tests.rs).

use super::App;
use crate::dialogs::lot_k3;
use crate::model::tests_support::plate_host;
use gustave_api::ExecOptions;
use gustave_document::{ObjectState, Value};
use gustave_widgets::Msg;
use poncelet_core::hole_model::{Entry, Nature};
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

/// Texts painted in the 1280 × 800 window, with the centre of each.
fn painted(app: &mut App) -> Vec<(String, egui::Pos2)> {
    fn walk(shape: &egui::Shape, texts: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::Shape::Text(t) => texts.push((
                t.galley.text().replace('\u{a0}', " "),
                t.pos + t.galley.rect.center().to_vec2(),
            )),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, texts)),
            _ => {}
        }
    }
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1280.0, 800.0),
        )),
        ..egui::RawInput::default()
    };
    app.shell.wait_idle();
    let shell = &mut app.shell;
    let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
    out.textures_delta.clear();
    app.shell.wait_idle();
    let mut texts = Vec::new();
    for c in &out.shapes {
        walk(&c.shape, &mut texts);
    }
    texts
}

/// Clicks the painted text `label` (a choice button of the dialog).
fn click(app: &mut App, label: &str) {
    scroll_form(app, -3000.0);
    for _ in 0..8 {
        let texts = painted(app);
        if let Some(t) = texts
            .iter()
            .find(|t| t.0 == label && t.1.x > 700.0 && t.1.y > 120.0 && t.1.y < 740.0)
        {
            let at = t.1;
            app.frame(vec![egui::Event::PointerMoved(at)]);
            app.button(at, true);
            app.button(at, false);
            settle(app);
            return;
        }
        scroll_form(app, 300.0);
    }
    panic!("« {label} » not shown in the dialog");
}

/// Scrolls the dialog form (over the right panel) by `dy` points, as the wheel does.
fn scroll_form(app: &mut App, dy: f32) {
    let at = egui::pos2(1100.0, 500.0);
    app.frame(vec![egui::Event::PointerMoved(at)]);
    app.frame(vec![egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -dy),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    }]);
    for _ in 0..30 {
        app.frame(Vec::new());
    }
}

/// `true` when the dialog paints a text containing `part` (scrolling through the form).
fn shows(app: &mut App, part: &str) -> bool {
    scroll_form(app, -3000.0);
    for _ in 0..8 {
        if painted(app).iter().any(|t| t.0.contains(part)) {
            return true;
        }
        scroll_form(app, 300.0);
    }
    false
}

/// Every text the dialog paints, top to bottom (for failure messages).
fn all_texts(app: &mut App) -> Vec<String> {
    scroll_form(app, -3000.0);
    let mut out = Vec::new();
    for _ in 0..8 {
        out.extend(
            painted(app)
                .into_iter()
                .filter(|t| t.1.x > 700.0)
                .map(|t| t.0),
        );
        scroll_form(app, 300.0);
    }
    out
}

// Lamage + taraudage, choisis dans le dialogue : une seule fonction, une seule étape.

#[test]
fn a_counterbored_tapped_hole_is_chosen_in_the_dialog() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut app = App::new(plate_host());
    settle(&mut app);
    open(&mut app, "design.hole");
    app.shell.update_dialog(
        &json!({"face": "Plate/end", "target": "Plate", "positions": [[15, 15]],
                "depth": "7 mm", "representation": "cosmetic"}),
        true,
    );
    settle(&mut app);
    // Avant le lot K3, « Lamé » et « Taraudé » s'excluaient (une seule liste).
    click(&mut app, Msg::EntryCounterbore.text());
    click(&mut app, Msg::NatureTapped.text());
    let p = draft(&app);
    assert_eq!(
        (p["entry"].as_str(), p["hole_type"].as_str()),
        (Some("counterbore"), Some("tapped")),
        "{p}"
    );
    let m = lot_k3::shown_model(&p);
    assert_eq!((m.entry, m.nature), (Entry::Counterbore, Nature::Tapped));
    // Désignation M6 : le lamage d'une vis M6 (Ø 11 × 6,5) est proposé dans les champs.
    let mut p = p;
    p["size"] = json!("M6x1");
    p["depth"] = json!("10 mm");
    app.shell.update_dialog(&p, true);
    settle(&mut app);
    assert!(
        shows(&mut app, "11 mm d'après M6"),
        "{:?}",
        all_texts(&mut app)
    );
    let d = app.shell.dialog().expect("dialog");
    assert!(d.blocked().is_none(), "{:?}", d.blocked());
    let n = app.shell.host().doc().len();
    let undo = app.shell.host().doc().undo_labels().len();
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none());
    let doc = app.shell.host().doc();
    assert_eq!(doc.len(), n + 1, "one feature");
    assert_eq!(
        app.shell.host().doc().undo_labels().len(),
        undo + 1,
        "one undo step"
    );
    let hole = doc.by_name("Hole1").expect("hole");
    assert!(
        matches!(doc.state(hole.id), ObjectState::Ok),
        "{:?}",
        doc.state(hole.id)
    );
    assert_eq!(
        hole.props.get("entry"),
        Some(&Value::Text("counterbore".into()))
    );
    assert_eq!(
        hole.props.get("hole_type"),
        Some(&Value::Text("tapped".into()))
    );
}

// Fraisure + passage de vis : le diamètre et la fraisure proposés d'après la taille.

#[test]
fn a_countersunk_clearance_hole_is_chosen_in_the_dialog() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut app = App::new(plate_host());
    settle(&mut app);
    open(&mut app, "design.hole");
    app.shell.update_dialog(
        &json!({"face": "Plate/end", "target": "Plate", "positions": [[45, 15]]}),
        true,
    );
    settle(&mut app);
    click(&mut app, Msg::EntryCountersink.text());
    click(&mut app, Msg::NatureClearance.text());
    click(&mut app, Msg::BottomThrough.text());
    let mut p = draft(&app);
    assert_eq!(p["extent"], "through_all", "{p}");
    // Sans taille de vis : la raison est dite (pas de rouge générique).
    assert!(shows(
        &mut app,
        &Msg::HoleNeedsValue.fmt(&[&Msg::FieldScrewSize.text()])
    ));
    p["size"] = json!("M5");
    app.shell.update_dialog(&p, true);
    settle(&mut app);
    assert!(
        shows(&mut app, "5,5 mm d'après M5"),
        "{:?}",
        all_texts(&mut app)
    );
    // Fraisure proposée d'après la famille de tête : ISO 10642 (DIN 74 F) par défaut,
    // ISO 7721 (ISO 15065) au choix (vérification des tables du 2026-11-18).
    assert!(
        shows(&mut app, "Tête de vis fraisée"),
        "{:?}",
        all_texts(&mut app)
    );
    assert!(
        shows(&mut app, "11,47 mm d'après M5"),
        "{:?}",
        all_texts(&mut app)
    );
    click(&mut app, Msg::CsinkHeadIso7721.text());
    settle(&mut app);
    assert_eq!(draft(&app)["csink_head"], "iso7721");
    assert!(
        shows(&mut app, "10,4 mm d'après M5"),
        "{:?}",
        all_texts(&mut app)
    );
    app.shell.apply_dialog();
    settle(&mut app);
    let doc = app.shell.host().doc();
    let hole = doc.by_name("Hole1").expect("hole");
    assert!(
        matches!(doc.state(hole.id), ObjectState::Ok),
        "{:?}",
        doc.state(hole.id)
    );
    assert_eq!(
        hole.props.get("entry"),
        Some(&Value::Text("countersink".into()))
    );
    assert_eq!(
        hole.props.get("hole_type"),
        Some(&Value::Text("clearance".into()))
    );
    assert!(
        hole.props.get("csink_diameter").is_none(),
        "free field left empty"
    );
    assert_eq!(
        hole.props.get("csink_head"),
        Some(&Value::Text("iso7721".into()))
    );
}

// Combinaisons impossibles : dites à côté des champs, et au pied avec le code.

#[test]
fn impossible_combinations_are_worded_in_the_dialog() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut app = App::new(plate_host());
    settle(&mut app);
    open(&mut app, "design.hole");
    // Longueur filetée plus longue que le trou sous le lamage (7 − 3 = 4 mm).
    app.shell.update_dialog(
        &json!({"face": "Plate/end", "target": "Plate", "positions": [[15, 15]],
                "hole_type": "tapped", "entry": "counterbore", "size": "M6x1",
                "cbore_depth": "3 mm", "depth": "7 mm", "thread_depth": "5 mm",
                "representation": "cosmetic"}),
        true,
    );
    settle(&mut app);
    assert!(
        shows(
            &mut app,
            "La longueur filetée (5 mm) dépasse la profondeur du trou sous son entrée (4 mm)"
        ),
        "{:?}",
        painted(&mut app)
    );
    let d = app.shell.dialog().expect("dialog");
    let f = d.preview_fault().expect("fault");
    assert_eq!(f.code, "hole.thread_too_long", "{f:?}");
    let worded = gustave_widgets::messages::fault_text(&f.code, &f.params, &f.message);
    assert_eq!(d.preview_error(), Some(worded.as_str()));
    // Fraisure de l'arête plus petite que le lamage.
    let mut p = draft(&app);
    p["hole_type"] = json!("simple");
    p["entry"] = json!("counterbore_countersink");
    p["diameter"] = json!("5 mm");
    p["cbore_diameter"] = json!("10 mm");
    p["csink_diameter"] = json!("9 mm");
    p.as_object_mut().expect("object").remove("size");
    p.as_object_mut().expect("object").remove("thread_depth");
    app.shell.update_dialog(&p, true);
    settle(&mut app);
    assert!(
        shows(
            &mut app,
            "La fraisure du lamage (Ø 9 mm) doit être plus large que le lamage (Ø 10 mm)"
        ),
        "{:?}",
        painted(&mut app)
    );
    let f = app
        .shell
        .dialog()
        .and_then(|d| d.preview_fault())
        .expect("fault");
    assert_eq!(
        (f.code.as_str(), &f.params["recess"]),
        ("hole.recess_too_small", &json!("cbore_countersink"))
    );
    // Jusqu'à une face, sans face : la raison.
    p["entry"] = json!("simple");
    p["extent"] = json!("up_to_face");
    app.shell.update_dialog(&p, true);
    settle(&mut app);
    let want = Msg::HoleNeedsValue.fmt(&[&Msg::FieldUpToFace.text()]);
    assert!(shows(&mut app, &want), "{want}: {:?}", all_texts(&mut app));
}

// Compatibilité : un ancien lamé se montre « Lamage » + « Passage de vis » et se rouvre
// sans modification ; changer l'entrée écrit le nouveau modèle.

#[test]
fn an_old_counterbored_hole_reopens_unchanged() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut h = plate_host();
    h.execute(
        "design.hole",
        json!({"face": "Plate/end", "positions": [[15, 15]], "hole_type": "counterbore",
               "size": "M5", "extent": "through_all"}),
        ExecOptions::default(),
    )
    .expect("old hole");
    let mut app = App::new(h);
    settle(&mut app);
    app.shell
        .request(gustave_shell::ShellRequest::Edit("Hole1".into()));
    settle(&mut app);
    let d = app.shell.dialog().expect("edit dialog");
    assert_eq!(d.edited(), Some("Hole1"));
    let p = d.draft_params();
    let m = lot_k3::shown_model(&p);
    assert_eq!(
        (m.entry, m.nature),
        (Entry::Counterbore, Nature::Clearance),
        "{p}"
    );
    assert!(d.is_noop_edit(app.shell.host().doc()), "{p}");
    assert!(d.preview_error().is_none(), "{:?}", d.preview_error());
    // Lamage → fraisure : l'ancien type devient la nature, l'entrée est écrite.
    click(&mut app, Msg::EntryCountersink.text());
    let p = draft(&app);
    assert_eq!(
        (p["entry"].as_str(), p["hole_type"].as_str()),
        (Some("countersink"), Some("clearance")),
        "{p}"
    );
    app.shell.apply_dialog();
    settle(&mut app);
    let doc = app.shell.host().doc();
    let hole = doc.by_name("Hole1").expect("hole");
    assert!(
        matches!(doc.state(hole.id), ObjectState::Ok),
        "{:?}",
        doc.state(hole.id)
    );
    assert_eq!(
        hole.props.get("entry"),
        Some(&Value::Text("countersink".into()))
    );
}

// Fond « jusqu'à une face » choisi à la modification : enregistré comme une sélection.

#[test]
fn an_edited_hole_goes_up_to_a_face() {
    let mut h = plate_host();
    h.execute(
        "design.hole",
        json!({"face": "Plate/end", "positions": [[15, 15]], "diameter": "4 mm",
               "depth": "3 mm"}),
        ExecOptions::default(),
    )
    .expect("hole");
    let mut app = App::new(h);
    settle(&mut app);
    app.shell
        .request(gustave_shell::ShellRequest::Edit("Hole1".into()));
    settle(&mut app);
    let mut p = draft(&app);
    p["extent"] = json!("up_to_face");
    p["up_to_face"] = json!("Plate/start");
    app.shell.update_dialog(&p, true);
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog");
    assert!(d.blocked().is_none(), "{:?}", d.blocked());
    app.shell.apply_dialog();
    settle(&mut app);
    let doc = app.shell.host().doc();
    let hole = doc.by_name("Hole1").expect("hole");
    assert!(
        matches!(doc.state(hole.id), ObjectState::Ok),
        "{:?}",
        doc.state(hole.id)
    );
    assert!(
        matches!(hole.props.get("up_to_face"), Some(Value::Json(j)) if j.is_array()),
        "{:?}",
        hole.props.get("up_to_face")
    );
}

// Changer la nature garde ce qui a un sens (taille de vis ↔ désignation).

#[test]
fn switching_the_nature_keeps_what_makes_sense() {
    let mut p = json!({"hole_type": "clearance", "size": "M8", "fit": "loose",
                       "diameter": "9 mm"});
    lot_k3::switch_nature(&mut p, Nature::Clearance, Nature::Tapped);
    assert_eq!(p["size"], "M8x1.25", "{p}");
    assert!(p.get("fit").is_none_or(|v| v.is_null()), "{p}");
    assert!(p.get("diameter").is_none_or(|v| v.is_null()), "{p}");
    p["thread_depth"] = json!("8 mm");
    lot_k3::switch_nature(&mut p, Nature::Tapped, Nature::Clearance);
    assert_eq!(p["size"], "M8", "{p}");
    assert!(p.get("thread_depth").is_none_or(|v| v.is_null()), "{p}");
    lot_k3::switch_nature(&mut p, Nature::Clearance, Nature::Simple);
    assert!(p.get("size").is_none_or(|v| v.is_null()), "{p}");
}
