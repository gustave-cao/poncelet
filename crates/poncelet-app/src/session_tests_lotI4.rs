//! Sessions du lot I4 du doc 19 (demandes avant publication : outil Filetage). Dialogue
//! en sections (R-1851), modélisé par défaut et préférence (R-1852), mâle ou femelle
//! depuis des points (R-1853), perçage hors cotes (R-1854), pièce d'étalonnage (R-1857).
//! Fichier propre au lot (inclus depuis session_tests.rs).

use super::{App, plate_with_hole_points, toast_texts};
use crate::dialogs::lot_i4;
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

/// Height of the window of these sessions: tall enough for the whole thread dialog
/// (its lower sections would be scrolled out of an 800 px window and not painted).
const TALL: f32 = 1800.0;

/// One frame in the tall window; returns the texts painted, with their centre on screen.
fn tall_frame(app: &mut App, events: Vec<egui::Event>) -> Vec<(String, egui::Pos2)> {
    fn walk(shape: &egui::Shape, texts: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::Shape::Text(t) => texts.push((
                t.galley.text().to_string(),
                t.pos + t.galley.rect.center().to_vec2(),
            )),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, texts)),
            _ => {}
        }
    }
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1280.0, TALL),
        )),
        events,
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

/// Texts of the thread dialog, laid out in the tall window.
fn texts(app: &mut App) -> Vec<String> {
    tall_frame(app, Vec::new());
    tall_frame(app, Vec::new())
        .into_iter()
        .map(|t| t.0)
        .collect()
}

/// Clicks the painted text `label` in the tall window (panics when it is not shown).
fn click_text(app: &mut App, label: &str) {
    tall_frame(app, Vec::new());
    let all = tall_frame(app, Vec::new());
    let at = all
        .iter()
        .find(|t| t.0 == label)
        .unwrap_or_else(|| {
            panic!(
                "{label} not in {:?}",
                all.iter().map(|t| &t.0).collect::<Vec<_>>()
            )
        })
        .1;
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    tall_frame(app, vec![egui::Event::PointerMoved(at)]);
    tall_frame(app, vec![button(true)]);
    tall_frame(app, vec![button(false)]);
    for _ in 0..3 {
        tall_frame(app, Vec::new());
    }
}

// R-1851 — Sections nommées, libellés explicites, plus de « (points) ».

#[test]
fn the_thread_dialog_speaks_in_sections_without_jargon() {
    let mut app = App::new(plate_with_hole_points());
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell.update_dialog(
        &json!({"target": "Plate", "points": ["Trous/P0"], "designation": "M6x1"}),
        false,
    );
    settle(&mut app);
    let t = texts(&mut app);
    for want in [
        // Lot K2 (R-2056) : sélection, puis Type et taille → Longueur → Extrémités.
        "TYPE ET TAILLE",
        "LONGUEUR",
        "EXTRÉMITÉS",
        "Représentation",
        "Type",
        "Femelle (trou taraudé)",
        "Mâle (tige filetée)",
        "Longueur taraudée",
        "Profondeur du perçage",
        "Diamètre de perçage",
        "Représentation",
    ] {
        assert!(t.iter().any(|s| s == want), "{want} missing: {t:?}");
    }
    // Lot K2 (R-2058) : la représentation est une liste (libellés courts, explication en
    // infobulle).
    assert!(
        t.iter()
            .any(|s| s.starts_with("Modélisé") || s == "Dessiné"),
        "{t:?}"
    );
    // Plus de champs « (points) » ni de champs de face pour des points seuls.
    assert!(!t.iter().any(|s| s.contains("(points)")), "{t:?}");
    for face_only in ["Étendue", "Décalage du départ"] {
        assert!(!t.iter().any(|s| s == face_only), "{face_only}: {t:?}");
    }
    // Valeurs par défaut dites sous les champs vides.
    assert!(t.iter().any(|s| s.starts_with("vide : ")), "{t:?}");
    // Mâle : les cotes de la tige remplacent celles du perçage.
    click_text(&mut app, "Mâle (tige filetée)");
    assert_eq!(draft(&app)["kind"], "external");
    let t = texts(&mut app);
    for want in [
        "Longueur de la tige",
        "Longueur filetée",
        "Chanfrein d'entrée",
        // Lot K2 (R-2051) : une case « Gorge de dégagement », ses cotes une fois cochée.
        "Gorge de dégagement",
    ] {
        assert!(t.iter().any(|s| s == want), "{want} missing: {t:?}");
    }
    assert!(!t.iter().any(|s| s == "Profondeur du perçage"), "{t:?}");
    click_text(&mut app, "Femelle (trou taraudé)");
    assert!(draft(&app).get("kind").is_none_or(|v| v.is_null()));
}

// R-1852 — Modélisé par défaut ; préférence « dessinés par défaut ».

#[test]
fn threads_are_modelled_by_default_and_the_preference_changes_it() {
    lot_i4::set_modeled_by_default(true);
    let mut app = App::new(plate_with_hole_points());
    settle(&mut app);
    open(&mut app, "design.thread");
    assert_eq!(draft(&app)["representation"], "modeled");
    // Préférence enregistrée avec l'espace de travail, relue au démarrage.
    lot_i4::set_modeled_by_default(false);
    let mut ws = std::collections::BTreeMap::new();
    gustave_shell::Workbench::save_workspace(app.wb(), &mut ws);
    assert_eq!(
        ws.get(lot_i4::THREAD_REPR_KEY).map(String::as_str),
        Some("cosmetic")
    );
    lot_i4::set_modeled_by_default(true);
    lot_i4::load_preference(&ws);
    assert!(!lot_i4::modeled_by_default());
    let mut app = App::new(plate_with_hole_points());
    settle(&mut app);
    open(&mut app, "design.thread");
    assert_eq!(draft(&app)["representation"], "cosmetic");
    lot_i4::set_modeled_by_default(true);
}

// R-1852 / R-1853 — Taraudage modélisé et tige filetée depuis des points.

#[test]
fn a_modelled_tapping_is_made_from_points_in_one_step() {
    lot_i4::set_modeled_by_default(true);
    let mut app = App::new(plate_with_hole_points());
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell.update_dialog(
        &json!({"target": "Plate", "points": ["Trous/P0"], "designation": "M6x1"}),
        true,
    );
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog");
    assert!(d.blocked().is_none(), "{:?}", d.blocked());
    let undo = app.shell.host().doc().undo_labels().len();
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let doc = app.shell.host().doc();
    assert_eq!(doc.undo_labels().len(), undo + 1, "{:?}", doc.undo_labels());
    // Lot J3 (FIL4-4) : un seul perçage taraudé modélisé, plus de filetage à part.
    let holes: Vec<_> = doc.objects().filter(|o| o.kind == "design.hole").collect();
    assert_eq!(holes.len(), 1);
    let hole = holes[0];
    assert_eq!(
        hole.props.get("hole_type"),
        Some(&Value::Text("tapped".into()))
    );
    assert_eq!(
        hole.props.get("representation"),
        Some(&Value::Text("modeled".into()))
    );
    assert!(doc.objects().all(|o| o.kind != poncelet_core::THREAD_KIND));
    assert!(
        matches!(doc.state(hole.id), ObjectState::Ok),
        "{:?}",
        doc.state(hole.id)
    );
}

#[test]
fn a_male_thread_from_a_point_makes_a_stud() {
    let mut app = App::new(plate_with_hole_points());
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell.update_dialog(
        &json!({"target": "Plate", "points": ["Trous/P0"], "designation": "M6x1",
                "kind": "external", "stud_length": "10 mm", "representation": "cosmetic"}),
        true,
    );
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog");
    assert!(d.blocked().is_none(), "{:?}", d.blocked());
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let doc = app.shell.host().doc();
    let checks = poncelet_core::thread_checks(doc, &[]).expect("checks");
    assert!(
        checks
            .iter()
            .any(|e| e.kind == "external" && e.designation.starts_with("M6x1")),
        "{checks:?}"
    );
    // La tige dépasse la plaque (8 mm) de 10 mm.
    let body = poncelet_core::bodies(doc).into_iter().next().expect("body");
    let tip = body.tip_id().expect("tip");
    match doc.outputs(tip).and_then(|o| o.get("bbox")) {
        Some(Value::Json(b)) => {
            let zmax = b["max"][2].as_f64().expect("zmax");
            assert!((zmax - 18.0).abs() < 1e-6, "{b}");
        }
        other => panic!("{other:?}"),
    }
}

// R-1854 — Perçage hors cotes : dit, avec le retour au diamètre de taraudage.

#[test]
fn a_drill_off_size_is_explained_and_fixed_in_one_click() {
    let mut app = App::new(plate_with_hole_points());
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell.update_dialog(
        &json!({"target": "Plate", "points": ["Trous/P0"], "designation": "M6x1",
                "hole_diameter": "4 mm"}),
        false,
    );
    settle(&mut app);
    let t = texts(&mut app);
    let line = t
        .iter()
        .find(|s| s.starts_with("Ce diamètre est trop petit pour M6x1"))
        .unwrap_or_else(|| panic!("{t:?}"));
    assert!(line.contains("le filet ne serait pas juste"), "{line}");
    click_text(&mut app, "Percer au diamètre de taraudage (Ø 5 mm)");
    assert!(draft(&app).get("hole_diameter").is_none_or(|v| v.is_null()));
}

// R-1857 — Aide au jeu d'impression : pièce d'étalonnage dans un nouveau document.

#[test]
fn the_calibration_part_opens_as_a_new_document() {
    lot_i4::TEST_CLEARANCES.with(|c| *c.borrow_mut() = Some(vec![0.2]));
    let host = crate::demo::new_host(gustave_document::Document::new("t"));
    let mut app = App::new(host);
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell.update_dialog(
        &json!({"representation": "modeled", "profile": "print", "designation": "M8"}),
        false,
    );
    settle(&mut app);
    // Lot K2 (R-2055) : l'aide du jeu passe en infobulle, la limite de la taille est dite.
    let t = texts(&mut app);
    assert!(t.iter().any(|s| s.starts_with("Au plus 0,3")), "{t:?}");
    click_text(&mut app, "Pièce d'étalonnage…");
    for _ in 0..5 {
        settle(&mut app);
    }
    let doc = app.shell.host().doc();
    for body in ["Écrous", "Vis"] {
        assert!(
            doc.by_name(body).is_some(),
            "{body}: {:?}",
            toast_texts(&app)
        );
    }
    // Lot J3 (FIL4-3, FIL4-4) : l'écrou est un perçage taraudé modélisé, la vis un
    // filetage.
    let threads: Vec<_> = doc
        .objects()
        .filter(|o| o.kind == poncelet_core::THREAD_KIND || o.kind == "design.hole")
        .collect();
    assert_eq!(threads.len(), 2);
    for t in &threads {
        assert!(
            matches!(doc.state(t.id), ObjectState::Ok),
            "{}: {:?}",
            t.name,
            doc.state(t.id)
        );
    }
    // Une étape d'annulation, exportable comme toute pièce.
    assert_eq!(doc.undo_labels().len(), 1, "{:?}", doc.undo_labels());
    lot_i4::TEST_CLEARANCES.with(|c| *c.borrow_mut() = None);
}
