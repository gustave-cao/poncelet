//! Sessions du lot I2 (demandes avant publication : valeur tapée sans cliquer, esquisse
//! posée sur une face, surface modifiée hachurée). Fichier propre au lot (inclus depuis
//! session_tests.rs).

use super::{App, key, plate_with_pocket_sketch};
use crate::model::tests_support::plate_host;
use egui::{Event, Modifiers, Pos2};
use gustave_api::ExecOptions;
use gustave_shell::DocumentHost;
use gustave_viewport::{Element, Vec3};
use serde_json::json;

fn open(app: &mut App, entry: &str) {
    app.shell.run_entry(&app.ctx.clone(), entry);
    app.frame(Vec::new());
    app.frame(Vec::new());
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
            '=' => Some(egui::Key::Equals),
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

/// Number written in a field (`12` or `"12 mm"`), in mm or in the field's unit.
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

/// R-1751 : « 12 » tapé sans cliquer dans l'Extrusion donne 12 mm ; l'esquisse choisie
/// reste ; Entrée valide.
#[test]
fn r1751_typing_12_without_clicking_extrudes_12_mm() {
    let mut app = App::new(plate_with_pocket_sketch());
    app.shell.select_by_name("Poche");
    app.frame(Vec::new());
    open(&mut app, "design.extrude");
    assert!(!app.ctx.text_edit_focused(), "no field has the focus yet");
    type_keys(&mut app, "12");
    assert!(
        app.ctx.text_edit_focused(),
        "the distance field took the focus"
    );
    let p = draft(&app);
    assert_eq!(p["profile"], "Poche", "the sketch stays chosen: {p}");
    assert_eq!(num(&p["distance"]), Some(12.0), "distance {p}");
    app.frame(vec![key(egui::Key::Enter, Modifiers::NONE)]);
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "Enter validates");
    let doc = app.shell.host().doc();
    let e = doc
        .objects()
        .filter(|o| o.kind == "design.extrude" && o.name != "Plate")
        .last()
        .expect("extrusion");
    let dist = format!("{:?}", e.props.get("distance"));
    assert!(dist.contains("\"12") || dist.contains("12.0"), "{dist}");
}

/// R-1751 : un chiffre tapé dans une fonction ouverte ne change pas la vue (touche `1` =
/// vue de face hors fonction), et une lettre seule ne démarre pas la saisie.
#[test]
fn r1751_digits_go_to_the_field_not_to_the_view_keys() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.fillet");
    let before = app.wb().view().camera;
    type_keys(&mut app, "1");
    assert_eq!(app.wb().view().camera, before, "the view did not turn");
    let p = draft(&app);
    assert_eq!(num(&p["radius"]), Some(1.0), "{p}");
    // Échap quitte le champ, puis une lettre tapée hors champ n'y va pas.
    app.frame(vec![key(egui::Key::Escape, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert!(!app.ctx.text_edit_focused());
    type_keys(&mut app, "r");
    assert!(
        !app.ctx.text_edit_focused(),
        "a letter does not start the field"
    );
    assert_eq!(num(&draft(&app)["radius"]), Some(1.0));
    // Une nouvelle frappe remplace la valeur.
    type_keys(&mut app, "2,5");
    assert_eq!(num(&draft(&app)["radius"]), Some(2.5));
}

/// R-1751 : dans un champ, Tab passe au champ de valeur suivant (Chanfrein : distance →
/// angle), texte sélectionné. (Lot J, J1, R-1901 : hors champ, le premier Tab va déjà au
/// champ qui suit le champ principal, voir `session_tests_lotJ1.rs`.)
#[test]
fn r1751_tab_moves_between_the_value_fields() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.chamfer");
    app.shell.update_dialog(
        &json!({"distance": "1 mm", "angle": "45 deg", "faces": ["Plate/end"]}),
        false,
    );
    app.frame(Vec::new());
    // La frappe directe remplace la distance.
    type_keys(&mut app, "3");
    assert!(
        app.ctx.text_edit_focused(),
        "the primary field has the focus"
    );
    assert_eq!(num(&draft(&app)["distance"]), Some(3.0));
    app.frame(vec![key(egui::Key::Tab, Modifiers::NONE)]);
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(app.ctx.text_edit_focused(), "the next field has the focus");
    app.frame(vec![Event::Text("30".into())]);
    app.frame(Vec::new());
    let p = draft(&app);
    assert_eq!(num(&p["angle"]), Some(30.0), "{p}");
    assert_eq!(num(&p["distance"]), Some(3.0), "{p}");
}

/// R-1751 : sans champ principal (Symétrie), aucun champ ne prend la frappe. (Lot J, J1,
/// R-1904 : le chiffre ne change plus la vue non plus, un court message le dit.)
#[test]
fn r1751_without_a_primary_field_no_field_takes_the_keys() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.mirror");
    assert!(app.shell.dialog().is_some());
    let before = app.wb().view().camera;
    type_keys(&mut app, "7");
    assert!(!app.ctx.text_edit_focused());
    assert_eq!(app.wb().view().camera, before, "7 does not turn the view");
}

// ------------------------------------------------------------------ R-1752, R-1753

/// The plate with the sketch `Poche` (square 5..15) on its top face, then a free sketch
/// `Libre` away from it, created last (the extrusion pre-fills it as profile).
fn plate_with_two_sketches() -> DocumentHost {
    let mut h = plate_with_pocket_sketch();
    for (op, p) in [
        ("sketch.create", json!({"name": "Libre"})),
        (
            "sketch.add_circle",
            json!({"sketch": "Libre", "center": [100, 100], "radius": 5}),
        ),
    ] {
        h.execute(op, p, ExecOptions::default()).expect(op);
    }
    h
}

fn hover(app: &mut App, at: Pos2) {
    app.frame(vec![Event::PointerMoved(at)]);
    app.frame(Vec::new());
    app.frame(Vec::new());
}

/// R-1752 : Extrusion ouverte, une esquisse posée sur une face : le survol de sa région
/// la désigne (la face dessous n'est pas pré-sélectionnée), un clic en fait le profil
/// (et non la face) ; la cote tapée avant reste.
#[test]
fn r1752_a_click_on_a_sketch_lying_on_a_face_picks_its_region() {
    let mut app = App::new(plate_with_two_sketches());
    open(&mut app, "design.extrude");
    assert_eq!(
        draft(&app)["profile"],
        "Libre",
        "pre-filled with the last sketch"
    );
    type_keys(&mut app, "12");
    let at = app.screen_of(Vec3::new(13.5, 13.5, 8.0));
    hover(&mut app, at);
    let poche = app.shell.host().doc().by_name("Poche").expect("Poche").id;
    assert_eq!(
        app.wb().profile_hover().map(|h| h.0),
        Some(poche),
        "the region of the sketch is under the cursor"
    );
    assert!(
        app.wb().last_highlight().hovered.is_none(),
        "the face under the sketch is not pre-selected"
    );
    app.click(at);
    app.frame(Vec::new());
    let p = draft(&app);
    assert_eq!(p["profile"], "Poche", "{p}");
    // Lot K1 : « Automatique » fusionne avec le corps porteur (au contact).
    assert_eq!(p["operation"], "auto", "{p}");
    assert_eq!(
        num(&p["distance"]),
        Some(12.0),
        "the typed value stays: {p}"
    );
    assert!(app.wb().picks().is_empty(), "the face is not picked");
    // Le profil choisi est hachuré dans la vue (R-1753), le pointeur parti ailleurs.
    let away = app.screen_of(Vec3::new(45.0, 30.0, 8.0));
    hover(&mut app, away);
    assert!(app.wb().profile_hover().is_none());
    // Quadrillé dans la couleur de réussite depuis le lot J2 (PIE4-3).
    assert!(
        super::lot_j2::profile_pixels_near(&app, at) > 20,
        "the region is hatched"
    );
    app.frame(vec![key(egui::Key::Enter, Modifiers::NONE)]);
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "Enter validates");
    let doc = app.shell.host().doc();
    let e = doc
        .objects()
        .filter(|o| o.kind == "design.extrude" && o.name != "Plate")
        .last()
        .expect("extrusion");
    assert!(
        matches!(doc.state(e.id), gustave_document::ObjectState::Ok),
        "{:?}",
        doc.state(e.id)
    );
}

/// R-1752 : la face reste accessible quand la fonction l'attend (champ « Jusqu'à »
/// actif) : le même clic choisit alors la face, pas la région.
#[test]
fn r1752_the_face_stays_pickable_when_its_field_is_active() {
    let mut app = App::new(plate_with_pocket_sketch());
    app.shell.select_by_name("Poche");
    app.frame(Vec::new());
    open(&mut app, "design.extrude");
    app.shell
        .update_dialog(&json!({"profile": "Poche", "extent": "up_to"}), false);
    app.frame(Vec::new());
    app.shell
        .workbench_mut()
        .set_active_field("design.extrude", Some("up_to_face"));
    let at = app.screen_of(Vec3::new(13.5, 13.5, 8.0));
    hover(&mut app, at);
    assert!(app.wb().profile_hover().is_none());
    app.click(at);
    app.frame(Vec::new());
    let p = draft(&app);
    assert_eq!(p["up_to_face"], "Plate/end", "{p}");
    assert_eq!(p["profile"], "Poche", "{p}");
}

/// Pixels of the selection colour in the CPU image of the view, around `at`.
fn selection_pixels_near(app: &App, at: Pos2) -> usize {
    let view = app.wb().view();
    let img = view.last_cpu_image().expect("CPU image");
    let rect = view.last_rect().expect("rect");
    let sel = gustave_widgets::style::theme(&app.ctx).viewport.selection;
    let (cx, cy) = ((at.x - rect.left()) as i64, (at.y - rect.top()) as i64);
    let mut n = 0;
    for y in (cy - 14).max(0)..(cy + 14).min(img.height as i64) {
        for x in (cx - 14).max(0)..(cx + 14).min(img.width as i64) {
            let p = img.pixel(x as usize, y as usize);
            let d = (i32::from(p[0]) - i32::from(sel.r)).abs()
                + (i32::from(p[1]) - i32::from(sel.g)).abs()
                + (i32::from(p[2]) - i32::from(sel.b)).abs();
            if d < 120 {
                n += 1;
            }
        }
    }
    n
}

/// R-1753 : les faces que la fonction modifie (ouvertes d'une coque) sont rayées ; une
/// face de référence ne l'est pas.
#[test]
fn r1753_the_faces_an_operation_modifies_are_hatched() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.shell");
    app.shell
        .update_dialog(&json!({"faces": ["Plate/end"], "thickness": "1 mm"}), false);
    app.frame(Vec::new());
    app.frame(Vec::new());
    let hl = app.wb().last_highlight().clone();
    let body = &app.wb().bodies()[0];
    let end = body.mesh.face_index("Plate/end").expect("top face");
    assert!(
        hl.hatched.iter().any(|p| p.element == Element::Face(end)),
        "{hl:?}"
    );
    let at = app.screen_of(Vec3::new(30.0, 20.0, 8.0));
    assert!(selection_pixels_near(&app, at) > 20, "stripes are drawn");
    // Plan de construction décalé d'une face : la face de référence n'est pas rayée.
    app.frame(vec![key(egui::Key::Escape, Modifiers::NONE)]);
    app.frame(Vec::new());
    if app.shell.pending_close() {
        app.shell.resolve_close(true);
        app.frame(Vec::new());
    }
    open(&mut app, "design.plane");
    app.shell
        .update_dialog(&json!({"face": "Plate/end", "distance": "5 mm"}), false);
    app.frame(Vec::new());
    app.frame(Vec::new());
    let hl = app.wb().last_highlight();
    assert!(hl.hatched.is_empty(), "{hl:?}");
}

/// Documents of the screenshots of the lot (pilote de scénarios) : `cargo test
/// write_lot_i2_documents -- --ignored`, written to `$PONCELET_I2_DOCS` (default: the
/// system temporary folder).
#[test]
#[ignore = "writes the documents used by the scenario captures"]
fn write_lot_i2_documents() {
    let dir = std::env::var_os("PONCELET_I2_DOCS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    plate_with_two_sketches()
        .save(Some(&dir.join("i2-esquisse-sur-face.gustave")))
        .expect("save");
    plate_host()
        .save(Some(&dir.join("i2-plaque.gustave")))
        .expect("save");
}
