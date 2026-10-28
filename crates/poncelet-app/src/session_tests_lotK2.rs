//! Sessions du lot K2 du doc 19 (outil Filetage : gorge de dégagement, longueurs,
//! chanfrein, jeu d'impression ; dialogue en sections Type et taille → Longueur →
//! Extrémités → Impression 3D, un seul champ par grandeur, tenu dans 1000 px).
//! Fichier propre au lot (inclus depuis session_tests.rs).

use super::App;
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

fn settle(app: &mut App) {
    for _ in 0..4 {
        app.frame(Vec::new());
    }
}

/// Texts painted in a window `h` pixels high, with the bottom of each (pixels).
fn painted(app: &mut App, h: f32) -> Vec<(String, f32)> {
    fn walk(shape: &egui::Shape, out: &mut Vec<(String, f32)>) {
        match shape {
            egui::Shape::Text(t) => out.push((
                t.galley.text().replace('\u{a0}', " "),
                t.pos.y + t.galley.size().y,
            )),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut last = Vec::new();
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1280.0, h),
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

fn texts(app: &mut App) -> Vec<String> {
    painted(app, 1800.0).into_iter().map(|(t, _)| t).collect()
}

fn count(t: &[String], s: &str) -> usize {
    t.iter().filter(|x| x.as_str() == s).count()
}

fn host(steps: &[(&str, serde_json::Value)]) -> DocumentHost {
    let mut h = crate::demo::new_host(Document::new("t"));
    for (op, p) in steps {
        h.execute(op, p.clone(), ExecOptions::default())
            .unwrap_or_else(|e| panic!("{op}: {e:?}"));
    }
    h
}

/// Shaft Ø 12 × 25 (`Arbre`).
fn shaft() -> DocumentHost {
    host(&[
        ("sketch.create", json!({"name": "A"})),
        (
            "sketch.add_circle",
            json!({"sketch": "A", "center": [0, 0], "radius": 6}),
        ),
        (
            "design.extrude",
            json!({"name": "Arbre", "profile": "A", "distance": "25 mm"}),
        ),
    ])
}

/// Opens the thread dialog on the side of the shaft with `extra` parameters.
fn on_shaft(extra: serde_json::Value) -> App {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut app = App::new(shaft());
    settle(&mut app);
    open(&mut app, "design.thread");
    let mesh = app.wb().bodies()[0].mesh.clone();
    let side = (0..256)
        .map(|f| mesh.face_name(f))
        .find(|n| n.contains("side"))
        .expect("side face")
        .to_string();
    let mut p = json!({"face": side, "target": "Arbre"});
    for (k, v) in extra.as_object().expect("object") {
        p[k] = v.clone();
    }
    app.shell.update_dialog(&p, true);
    settle(&mut app);
    app
}

fn position(t: &[String], s: &str) -> usize {
    t.iter()
        .position(|x| x == s)
        .unwrap_or_else(|| panic!("{s} missing in {t:?}"))
}

// R-2056 — Sections dans l'ordre, chanfrein et gorge pour un filetage normalisé dessiné.

#[test]
fn r2056_sections_come_in_order_with_the_ends_for_a_standard_thread() {
    let mut app = on_shaft(json!({"designation": "M12", "representation": "cosmetic"}));
    let t = texts(&mut app);
    let order = [
        "TYPE ET TAILLE",
        "LONGUEUR",
        "EXTRÉMITÉS",
        "Chanfrein d'entrée",
        "Gorge de dégagement",
    ];
    let at: Vec<usize> = order.iter().map(|s| position(&t, s)).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "{order:?} at {at:?}");
    // Dessiné : pas de section d'impression ; un seul choix « Normalisé / Personnalisé »
    // (la liste des familles).
    assert_eq!(count(&t, "IMPRESSION 3D"), 0, "{t:?}");
    assert_eq!(count(&t, "Normalisé"), 0, "{t:?}");
    assert_eq!(count(&t, "Filet incomplet en fin"), 1, "{t:?}");
    // « Fin du filet » : la liste tient la place du libellé de la longueur.
    assert_eq!(count(&t, "À une longueur"), 1, "{t:?}");
}

// R-2051 — Gorge cochée : cotes libres, valeurs de la table dites, plus de filet
// incomplet ; le filetage se crée avec sa gorge.

#[test]
fn r2051_the_relief_groove_shows_the_table_and_is_cut() {
    let mut app = on_shaft(json!({"designation": "M12", "representation": "modeled",
                                  "length": "15 mm", "extent": "length", "runout": "2 mm"}));
    app.shell.update_dialog(&json!({"relief": true}), true);
    settle(&mut app);
    // Cotes repliées tant qu'aucune n'est saisie (la table suffit).
    let t = texts(&mut app);
    assert_eq!(
        count(&t, "Cotes de la gorge (table, pas de 1,75 mm)"),
        1,
        "{t:?}"
    );
    assert_eq!(count(&t, "Largeur de la gorge"), 0, "{t:?}");
    app.shell
        .update_dialog(&json!({"relief_radius": "0.8 mm"}), true);
    settle(&mut app);
    let t = texts(&mut app);
    for s in [
        "Largeur de la gorge",
        "Diamètre du fond de gorge",
        "Rayon du raccord",
    ] {
        assert_eq!(count(&t, s), 1, "{s}: {t:?}");
    }
    assert!(
        t.iter().any(|s| s.starts_with("Vides : table DIN 76")),
        "{t:?}"
    );
    assert_eq!(count(&t, "Filet incomplet en fin"), 0, "{t:?}");
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "dialog still open");
    let doc = app.shell.host().doc();
    let th = doc
        .objects()
        .find(|o| o.kind == poncelet_core::THREAD_KIND)
        .expect("thread");
    assert!(matches!(doc.state(th.id), ObjectState::Ok));
    assert_eq!(th.props.get("relief"), Some(&Value::Bool(true)));
    let Some(Value::Json(r)) = doc.outputs(th.id).and_then(|o| o.get("thread_relief")) else {
        panic!("no thread_relief output");
    };
    assert!(r["width_mm"].as_f64().is_some_and(|w| w > 1.0), "{r}");
    assert!(
        r["radius_mm"]
            .as_f64()
            .is_some_and(|x| (x - 0.8).abs() < 1e-9),
        "{r}"
    );
}

// R-2056 — Filetage personnalisé : mêmes extrémités.

#[test]
fn r2056_a_custom_thread_has_the_same_ends() {
    let mut app = on_shaft(json!({"standard": "custom", "major_diameter": "12 mm",
                                  "pitch": "1.5 mm", "representation": "cosmetic"}));
    let t = texts(&mut app);
    for s in ["EXTRÉMITÉS", "Chanfrein d'entrée", "Gorge de dégagement"] {
        assert_eq!(count(&t, s), 1, "{s}: {t:?}");
    }
}

// R-2056 — Tige filetée : un seul champ de longueur filetée et un seul chanfrein.

#[test]
fn r2056_a_stud_has_one_field_per_value() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut app = App::new(plate_host());
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell.update_dialog(
        &json!({"face": "Plate/end", "target": "Plate", "kind": "external",
                "designation": "M6"}),
        true,
    );
    settle(&mut app);
    let t = texts(&mut app);
    for s in [
        "Longueur de la tige",
        "Longueur filetée",
        "Chanfrein d'entrée",
        "Gorge de dégagement",
    ] {
        assert_eq!(count(&t, s), 1, "{s}: {t:?}");
    }
    // L'ancienne largeur de gorge des tiges n'est plus un champ à part.
    assert_eq!(count(&t, "Gorge de dégagement (largeur)"), 0, "{t:?}");
}

// R-2057 — Taraudage sur points : extrémités non proposées, dit en une ligne.

#[test]
fn r2057_tappings_at_points_say_they_take_no_ends() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut app = App::new(super::plate_with_hole_points());
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell.update_dialog(
        &json!({"points": ["Trous/P0"], "target": "Plate", "designation": "M6"}),
        true,
    );
    settle(&mut app);
    let t = texts(&mut app);
    assert_eq!(count(&t, "EXTRÉMITÉS"), 1, "{t:?}");
    assert!(
        t.iter().any(|s| s.starts_with("Taraudages sur points")),
        "{t:?}"
    );
    assert_eq!(count(&t, "Gorge de dégagement"), 0, "{t:?}");
}

// R-2055 — Jeu d'impression : la limite de la taille est dite, et un jeu trop grand
// est signalé avant la validation.

#[test]
fn r2055_the_clearance_limit_is_said() {
    let mut app = on_shaft(json!({"designation": "M12", "representation": "modeled",
                                  "profile": "print", "clearance": "0.2 mm"}));
    let t = texts(&mut app);
    assert!(t.iter().any(|s| s.starts_with("Au plus 0,42 mm")), "{t:?}");
    app.shell
        .update_dialog(&json!({"clearance": "0.6 mm"}), true);
    settle(&mut app);
    let t = texts(&mut app);
    assert!(
        t.iter()
            .any(|s| s.starts_with("Jeu trop grand pour M12 : au plus 0,42 mm")),
        "{t:?}"
    );
}

// R-2058 — Le dialogue le plus haut (arbre, modélisé, impression 3D, gorge cochée) tient
// dans une fenêtre de 1000 px : le formulaire, plus le pied (Valider, Annuler), sans
// défilement.

/// Bottom of the thread form and top of the « Valider » button in a window `h` pixels
/// high (pixels).
fn form_and_footer(app: &mut App, h: f32) -> (f32, f32) {
    let shown = painted(app, h);
    let footer = shown
        .iter()
        .find(|(t, _)| t == "Valider")
        .map_or(f32::MAX, |(_, y)| y - 14.0);
    let bottom = crate::dialogs::lot_k2::FORM_EXTENT
        .with(std::cell::Cell::get)
        .1;
    (bottom, footer)
}

#[test]
fn r2058_the_tallest_thread_dialog_fits_in_1000_px() {
    let mut app = on_shaft(json!({"designation": "M12", "representation": "modeled",
                                  "profile": "print", "clearance": "0.2 mm",
                                  "relief": true, "chamfer": "1 mm"}));
    if std::env::var("K2_DUMP").is_ok() {
        for (t, y) in painted(&mut app, 1800.0) {
            eprintln!("{y:7.1} {t}");
        }
    }
    // Sans défilement : le formulaire finit au-dessus du pied (Valider, Annuler).
    let (bottom, footer) = form_and_footer(&mut app, 1000.0);
    // Le repli « Options » du dialogue suit le formulaire (≈ 36 px).
    let bottom = bottom + 36.0;
    assert!(
        bottom > 300.0 && bottom <= footer && footer < 1000.0,
        "the form ends at {bottom} px, the footer starts at {footer} px; sections: {:?}",
        crate::dialogs::lot_k2::FORM_MARKS.with(|m| m.borrow().clone())
    );
}

// R-2053 à R-2055 — Les refus du cœur (jeu, longueur, gorge, chanfrein) se lisent en
// français, avec la limite.

/// French text of the refusal of `design.thread` with `params` on the shaft.
fn refusal_fr(params: serde_json::Value) -> String {
    let app = App::new(shaft());
    let mesh = app.wb().bodies()[0].mesh.clone();
    let side = (0..256)
        .map(|f| mesh.face_name(f))
        .find(|n| n.contains("side"))
        .expect("side face")
        .to_string();
    let mut h = shaft();
    let mut p = json!({"face": side, "target": "Arbre", "designation": "M12",
                       "representation": "modeled"});
    for (k, v) in params.as_object().expect("object") {
        p[k] = v.clone();
    }
    let Err(e) = h.execute("design.thread", p, ExecOptions::default()) else {
        panic!("refusal expected");
    };
    let f = e.fault();
    gustave_widgets::messages::fault_text_in(
        gustave_widgets::i18n::Lang::Fr,
        &f.code,
        &f.params,
        &f.message,
    )
    .replace('\u{a0}', " ")
}

#[test]
fn r2055_core_refusals_read_in_french_with_the_limit() {
    let t = refusal_fr(json!({"profile": "print", "clearance": "0.6 mm"}));
    assert!(t.contains("Maximum 0,42 mm"), "{t}");
    let t = refusal_fr(json!({"length": "30 mm", "extent": "length"}));
    assert!(t.starts_with("Le filetage"), "{t}");
    assert!(t.contains("plus long que la face"), "{t}");
    let t = refusal_fr(json!({"relief": true, "relief_diameter": "13 mm"}));
    assert!(t.contains("plus fin que l'arbre"), "{t}");
    let t = refusal_fr(json!({"chamfer": "7 mm"}));
    assert!(t.starts_with("Chanfrein"), "{t}");
}
