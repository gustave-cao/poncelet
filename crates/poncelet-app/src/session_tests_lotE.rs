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
    // Lot K3 du doc 19 : la suggestion (qui remplissait les champs puis oubliait la
    // taille) devient la nature « Passage de vis » : la taille reste, les champs restent
    // vides et montrent les valeurs proposées, que le cœur prend tant qu'ils sont vides.
    use crate::dialogs::lot_k3;
    use poncelet_core::hole_model::{Entry, Nature};
    let p = json!({"hole_type": "clearance", "entry": "counterbore", "size": "M6",
                   "depth": "10 mm"});
    let m = lot_k3::shown_model(&p);
    assert_eq!((m.entry, m.nature), (Entry::Counterbore, Nature::Clearance));
    let doc = gustave_document::Document::new("t");
    assert_eq!(lot_k3::drill_diameter(&doc, &p, m), Some(6.6));
    assert_eq!(lot_k3::entry_depth(&doc, &p, m), Some(6.5));
    let p = json!({"hole_type": "clearance", "size": "M6", "fit": "close"});
    assert_eq!(
        lot_k3::drill_diameter(&doc, &p, lot_k3::shown_model(&p)),
        Some(6.4)
    );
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

// R-1202 / R-1203 — Filetage depuis des points, sur plusieurs faces.

/// Screen position of the first candidate that picks the face `face` of body `body`.
fn spot_on(app: &App, body: usize, face: u32, candidates: &[gustave_viewport::Vec3]) -> egui::Pos2 {
    let view = app.wb().view();
    let rect = view.last_rect().expect("rect");
    let frame = view.last_frame().expect("frame");
    let scene = gustave_viewport::Scene {
        items: app
            .wb()
            .bodies()
            .iter()
            .map(|b| gustave_viewport::SceneItem::solid(b.name.clone(), b.mesh.clone()))
            .collect(),
        lines: Vec::new(),
    };
    candidates
        .iter()
        .find_map(|p| {
            let s = frame.project(*p)?;
            let hit = gustave_viewport::pick(
                &scene,
                frame,
                s.x,
                s.y,
                gustave_viewport::pick::EDGE_TOLERANCE_PX,
                gustave_viewport::PickFilter::default(),
            )?;
            (hit.pick.item == body && hit.pick.element == gustave_viewport::Element::Face(face))
                .then(|| egui::pos2(rect.left() + s.x as f32, rect.top() + s.y as f32))
        })
        .expect("visible face")
}

/// Two shafts along Z: `Gros` Ø12 at the origin and `Petit` Ø8 at x = 30.
fn two_shafts() -> gustave_shell::DocumentHost {
    let mut h = crate::demo::new_host(gustave_document::Document::new("t"));
    for (op, p) in [
        ("sketch.create", json!({"name": "A"})),
        ("sketch.add_circle", json!({"sketch": "A", "center": [0, 0], "radius": 6})),
        ("design.extrude", json!({"name": "Gros", "profile": "A", "distance": "25 mm"})),
        ("sketch.create", json!({"name": "B"})),
        ("sketch.add_circle", json!({"sketch": "B", "center": [30, 0], "radius": 4})),
        (
            "design.extrude",
            json!({"name": "Petit", "profile": "B", "distance": "25 mm", "operation": "new"}),
        ),
    ] {
        h.execute(op, p, ExecOptions::default()).expect(op);
    }
    h
}

/// Texts painted during one frame, with their centre on screen.
fn painted(app: &mut App) -> Vec<(String, egui::Pos2)> {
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
            egui::vec2(1280.0, 800.0),
        )),
        ..egui::RawInput::default()
    };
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

fn side_spots(cx: f64, r: f64) -> Vec<gustave_viewport::Vec3> {
    (0..24)
        .map(|i| {
            let a = f64::from(i) * std::f64::consts::TAU / 24.0;
            gustave_viewport::Vec3::new(cx + r * a.cos(), r * a.sin(), 12.5)
        })
        .collect()
}

fn side_face(app: &App, body: usize) -> u32 {
    let mesh = app.wb().bodies()[body].mesh.clone();
    (0..256)
        .find(|&f| mesh.face_name(f).contains("side"))
        .expect("side")
}

#[test]
fn several_faces_of_different_diameters_get_their_own_size() {
    let mut app = App::new(two_shafts());
    settle(&mut app);
    open(&mut app, "design.thread");
    let names: Vec<String> = app.wb().bodies().iter().map(|b| b.name.clone()).collect();
    let big = names.iter().position(|n| n == "Gros").expect("Gros");
    let small = names.iter().position(|n| n == "Petit").expect("Petit");
    // Premier clic : la face du gros arbre ; le second s'ajoute (plus de remplacement).
    let at = spot_on(&app, big, side_face(&app, big), &side_spots(0.0, 6.0));
    app.click(at);
    settle(&mut app);
    assert_eq!(app.wb().active_field(), Some("faces"));
    let at = spot_on(&app, small, side_face(&app, small), &side_spots(30.0, 4.0));
    app.click(at);
    settle(&mut app);
    let p = draft(&app);
    assert_eq!(p["designation"], "M12x1.75", "{p}");
    let faces = p["faces"].as_array().expect("faces").clone();
    assert_eq!(faces.len(), 1, "{p}");
    // Diamètres différents : la seconde face a sa propre taille (M8).
    assert_eq!(faces[0]["designation"], "M8x1.25", "{p}");
    assert!(p["target"].is_null() || p.get("target").is_none(), "{p}");
    // Un nouveau clic sur une face listée la retire.
    app.click(at);
    settle(&mut app);
    assert!(draft(&app)["faces"].as_array().is_some_and(Vec::is_empty));
    app.click(at);
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog");
    assert!(d.blocked().is_none(), "{:?}", d.blocked());
    let undo = app.shell.host().doc().undo_labels().len();
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let doc = app.shell.host().doc();
    assert_eq!(doc.undo_labels().len(), undo + 1);
    let threads: Vec<_> = poncelet_core::thread_checks(doc, &[])
        .expect("checks")
        .into_iter()
        .map(|e| e.designation)
        .collect();
    assert_eq!(threads.len(), 2, "{threads:?}");
    assert!(threads.iter().any(|d| d.starts_with("M8x1.25")), "{threads:?}");
    assert!(threads.iter().any(|d| d.starts_with("M12x1.75")), "{threads:?}");
}

#[test]
fn a_thread_at_points_drills_and_taps_in_one_undo_step() {
    let mut app = App::new(super::plate_with_hole_points());
    settle(&mut app);
    let doc = app.shell.host().doc().clone();
    let sketch = doc.by_name("Trous").expect("sketch").id;
    let points = poncelet_core::sketch_points(&doc, sketch).expect("points");
    open(&mut app, "design.thread");
    for (i, p) in points.iter().enumerate() {
        let at = app.screen_of(gustave_viewport::Vec3::new(
            p.position[0],
            p.position[1],
            p.position[2],
        ));
        app.click(at);
        settle(&mut app);
        let params = draft(&app);
        assert_eq!(params["points"].as_array().map(Vec::len), Some(i + 1), "{params}");
        assert_eq!(app.wb().active_field(), Some("points"));
    }
    // Points seuls : un taraudage ; aucune taille d'office.
    let p = draft(&app);
    assert!(p.get("designation").is_none_or(|v| v.is_null()), "{p}");
    app.shell
        .update_dialog(&json!({"designation": "M6x1", "representation": "cosmetic"}), true);
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog");
    assert!(d.blocked().is_none(), "{:?}", d.blocked());
    let undo = app.shell.host().doc().undo_labels().len();
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let doc = app.shell.host().doc();
    assert_eq!(doc.undo_labels().len(), undo + 1, "{:?}", doc.undo_labels());
    let hole = doc
        .objects()
        .find(|o| o.kind == "design.hole")
        .expect("tapped hole");
    assert_eq!(hole.props.get("sketch"), Some(&Value::Ref(sketch)));
    assert_eq!(
        hole.props.get("hole_type"),
        Some(&Value::Text("tapped".into()))
    );
    assert!(matches!(doc.state(hole.id), ObjectState::Ok), "{:?}", doc.state(hole.id));
    let checks = poncelet_core::thread_checks(doc, &[]).expect("checks");
    assert!(
        checks.iter().any(|e| e.kind == "internal" && e.designation.starts_with("M6x1")),
        "{checks:?}"
    );
}

// R-1204 / R-1205 / R-1206 — Filetage personnalisé, bibliothèque, appariement.

fn shaft() -> gustave_shell::DocumentHost {
    let mut h = crate::demo::new_host(gustave_document::Document::new("t"));
    for (op, p) in [
        ("sketch.create", json!({"name": "S"})),
        ("sketch.add_circle", json!({"sketch": "S", "center": [0, 0], "radius": 6})),
        ("design.extrude", json!({"name": "Shaft", "profile": "S", "distance": "25 mm"})),
    ] {
        h.execute(op, p, ExecOptions::default()).expect(op);
    }
    h
}

fn thread_on_shaft(app: &mut App) {
    open(app, "design.thread");
    let at = spot_on(app, 0, side_face(app, 0), &side_spots(0.0, 6.0));
    app.click(at);
    settle(app);
}

#[test]
fn the_custom_thread_is_one_click_away_with_every_field() {
    let mut app = App::new(shaft());
    settle(&mut app);
    thread_on_shaft(&mut app);
    // « Personnalisé » est dans la liste des familles, en tête des paramètres (lot K2,
    // R-2056 : plus de bascule « Normalisé / Personnalisé » à part, qui doublait la liste).
    let texts = painted(&mut app);
    assert!(!texts.iter().any(|t| t.0 == "Normalisé"), "{texts:?}");
    let label = texts
        .iter()
        .position(|t| t.0 == gustave_widgets::Msg::FieldFamily.text())
        .expect("family label");
    let list = texts[label + 1].1;
    app.click(list);
    settle(&mut app);
    let custom = crate::dialogs::family_label(poncelet_core::threads::Family::Custom);
    let texts = painted(&mut app);
    let at = texts.iter().rev().find(|t| t.0 == custom).expect("custom item").1;
    app.click(at);
    settle(&mut app);
    let p = draft(&app);
    assert_eq!(p["standard"], "custom", "{p}");
    assert_eq!(p["major_diameter"], "12 mm", "{p}");
    // Limites saisies et entrées : écrites telles quelles, acceptées par le cœur.
    app.shell.update_dialog(
        &json!({"pitch": "1,1 mm", "flank_angle": "55 deg", "starts": 2,
                "pitch_max": "11,2 mm", "custom_name": "Spécial 12"}),
        true,
    );
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog");
    assert!(d.blocked().is_none(), "{:?}", d.blocked());
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let t = app.shell.host().doc().by_name("Thread1").expect("thread");
    assert_eq!(t.props.get("starts"), Some(&Value::Int(2)));
    assert!(t.props.get("pitch_max").is_some(), "{:?}", t.props);
}

#[test]
fn a_saved_thread_is_offered_again() {
    crate::thread_library::install(crate::thread_library::ThreadLibrary::default());
    let mut app = App::new(shaft());
    settle(&mut app);
    thread_on_shaft(&mut app);
    app.shell.update_dialog(
        &json!({"standard": "custom", "designation": null, "major_diameter": "12 mm",
                "pitch": "1,1 mm", "flank_angle": "55 deg", "pitch_min": "11 mm"}),
        true,
    );
    settle(&mut app);
    let doc = app.shell.host().doc().clone();
    let saved = crate::dialogs::lot_e_saved_of(&doc, &draft(&app), "Spécial 12").expect("saved");
    assert_eq!(saved.pitch, Some(1.1));
    assert_eq!(saved.flank_angle, Some(55.0));
    assert_eq!(saved.limits.get("pitch_min"), Some(&11.0));
    crate::thread_library::save(saved).expect("save");
    // Un autre dialogue : le filetage enregistré remplit toutes les cotes.
    let listed = crate::thread_library::saved();
    assert_eq!(listed.len(), 1);
    let mut p = json!({"face": "x", "designation": "M12x1.75"});
    listed[0].apply(&mut p);
    assert_eq!(p["standard"], "custom");
    assert_eq!(p["pitch"], "1.1 mm");
    assert_eq!(p["pitch_min"], "11 mm");
    crate::thread_library::install(crate::thread_library::ThreadLibrary::default());
}

#[test]
fn pairing_with_another_thread_takes_its_dimensions() {
    // Arbre fileté personnalisé (mâle), puis un taraudage qui reprend ses cotes avec un
    // jeu de 0,05 mm : verdict « cotes compatibles » sur les cotes.
    let mut app = App::new(shaft());
    settle(&mut app);
    thread_on_shaft(&mut app);
    app.shell.update_dialog(
        &json!({"standard": "custom", "designation": null, "major_diameter": "12 mm",
                "pitch": "1,1 mm", "flank_angle": "55 deg"}),
        true,
    );
    settle(&mut app);
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let doc = app.shell.host().doc().clone();
    let m = poncelet_core::thread_mating(&doc, "Thread1", 0.05).expect("mating");
    assert!(m.internal);
    let mut p = json!({"face": "f", "designation": "M12x1.75", "tolerance_class": "6H"});
    crate::dialogs::lot_e_apply_mating(&mut p, &m);
    assert_eq!(p["standard"], "custom", "{p}");
    assert_eq!(p["major_diameter"], "12.05 mm", "{p}");
    assert_eq!(p["pitch"], "1.1 mm", "{p}");
    assert_eq!(p["flank_angle"], "55 deg", "{p}");
    assert!(p["designation"].is_null() && p["tolerance_class"].is_null(), "{p}");
    // Le verdict du cœur sur ces cotes : jeu de 0,05 mm, nommé en français.
    let spec = crate::dialogs::dialog_spec(&doc, &p, true).expect("spec");
    let female = poncelet_core::threads::Thread::from_spec(
        &spec,
        poncelet_core::threads::ThreadKind::Internal,
        "",
        poncelet_core::threads::Hand::Right,
        1,
    )
    .expect("female");
    let male = poncelet_core::thread_of(&doc, "Thread1", false).expect("male");
    let v = poncelet_core::threads::pairing(&male, &female);
    assert_eq!(v.code, "dimensions_ok", "{v:?}");
    let text = crate::thread_texts::pairing_text(&v);
    assert!(text.contains("0,05 mm") || text.contains("0.05 mm"), "{text}");
}

#[test]
fn points_alone_offer_the_tap_sizes_and_keep_the_one_picked() {
    // R-1202 : sans face, des points seuls font un taraudage : la liste propose les
    // tailles intérieures, rien n'est choisi d'office, la taille cliquée reste.
    let mut app = App::new(super::plate_with_hole_points());
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell.update_dialog(
        &json!({"target": "Plate", "points": ["Trous/P0", "Trous/P1"]}),
        false,
    );
    settle(&mut app);
    let texts = painted(&mut app);
    let at = texts.iter().find(|t| t.0 == "— rien —").expect("combo").1;
    app.click(at);
    settle(&mut app);
    let texts = painted(&mut app);
    // Lot J3 (ENV4-5) : les tailles courantes sont en tête de liste.
    let item = texts
        .iter()
        .find(|t| t.0.starts_with("M6x1 "))
        .expect("item")
        .clone();
    app.click(item.1);
    settle(&mut app);
    let p = draft(&app);
    assert_eq!(p["designation"], "M6x1", "{p}");
    assert_eq!(p["tolerance_class"], "6H", "{p}");
    assert_eq!(p["hole_prefix"], "Perçage", "{p}");
}
