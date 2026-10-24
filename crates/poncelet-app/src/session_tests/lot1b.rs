//! Sessions de l'application entière, revue doc 19, lot 1b : esquisse sur une face avec
//! ses arêtes (R-102) et l'outil Ligne prêt (R-119), cote d'un cercle depuis un bord de
//! la pièce, saisie dynamique qui garde les lettres (R-111) et Échap qui vide un champ
//! (R-114), valeur préremplie sélectionnée (R-112), dialogue `design.*` qui ramène en 3D
//! (R-120), Échap d'un dialogue qui ne quitte pas l'esquisse (R-114).

use super::{App, key, last_sketch, sketch_uv, toast_texts};
use crate::model::tests_support::plate_host;
use egui::{Event, Modifiers};
use gustave_shell::ShellRequest;
use gustave_sketch::{EntityKind, LineId};
use gustave_viewport::{Element, Vec3};
use serde_json::json;

/// Plate 60 × 40 × 8, then « Esquisse » on its top face (click on the face, S).
fn sketch_on_top_face() -> (App, String) {
    let mut app = App::new(plate_host());
    let body = app.wb().bodies()[0].clone();
    let top = body
        .mesh
        .face_names
        .iter()
        .position(|f| f.ends_with("/end"))
        .expect("top face") as u32;
    let spots: Vec<Vec3> = (0..24)
        .map(|i| {
            Vec3::new(
                14.0 + (i % 6) as f64 * 6.0,
                12.0 + (i / 6) as f64 * 5.0,
                8.0,
            )
        })
        .collect();
    let at = app.find_spot(&spots, Element::Face(top)).expect("top face");
    app.click(at);
    app.frame(vec![key(egui::Key::S, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert!(app.wb().in_sketch(), "{:?}", toast_texts(&app));
    let (name, _) = last_sketch(&mut app);
    (app, name)
}

fn sketch(app: &App, name: &str) -> gustave_sketch::Sketch {
    gustave_sketch_tools::sketch_of(app.shell.host().doc(), name).expect("sketch")
}

#[test]
fn face_sketch_shows_the_part_edges_and_starts_with_the_line_tool() {
    let (mut app, name) = sketch_on_top_face();
    // R-119 : outil Ligne actif dans la nouvelle esquisse.
    assert_eq!(app.shell.active_tool(), Some("line"));
    // R-102 : arêtes de la face (4 bords, les trous), origine et axes, créées avec
    // l'esquisse (une seule étape d'annulation).
    let labels = app.shell.host().doc().undo_labels();
    assert!(
        !labels.iter().any(|l| l.starts_with("References")),
        "{labels:?}"
    );
    let sk = sketch(&app, &name);
    let refs = sk.externals();
    let lines: Vec<_> = refs
        .iter()
        .filter(|(id, k)| k.starts_with("edge:") && sk.line(LineId(*id)).is_ok())
        .collect();
    assert_eq!(lines.len(), 4, "{refs:?}");
    assert!(refs.iter().any(|(id, k)| k.starts_with("edge:")
        && matches!(
            sk.entity(*id).map(|e| &e.kind),
            Some(EntityKind::Circle { .. })
        )));
    assert!(sk.external("origin").is_some());

    // Un cercle coté à 12 mm du bord droit de la pièce (x = 60 dans le modèle).
    let (u, v) = sketch_uv(&app, &name, [45.0, 20.0, 8.0]);
    app.shell.request(ShellRequest::Execute {
        op: "sketch.draw".into(),
        params: json!({"sketch": name, "shape": {"circle": {"center": [u, v], "radius": 3}}}),
    });
    app.frame(Vec::new());
    let center = sketch(&app, &name)
        .entities()
        .find_map(|(_, e)| match e.kind {
            EntityKind::Circle { center, .. } if !e.is_external() => Some(center.0.0),
            _ => None,
        })
        .expect("centre");
    let (ru, rv) = sketch_uv(&app, &name, [60.0, 20.0, 8.0]);
    let right = lines
        .iter()
        .map(|(id, _)| *id)
        .find(|id| {
            let (a, b) = sk.line(LineId(*id)).expect("line");
            let on = |p: gustave_math::Point2| {
                ((p - a).x * (b - a).y - (p - a).y * (b - a).x).abs() < 1e-6
            };
            on(gustave_math::Point2::new(ru, rv))
        })
        .expect("right edge");
    app.shell.request(ShellRequest::Execute {
        op: "sketch.dimension".into(),
        params: json!({"sketch": name, "entities": [center, right.0], "value": "12"}),
    });
    app.frame(Vec::new());
    let sk = sketch(&app, &name);
    let c = sk
        .point(gustave_sketch::PointId(gustave_sketch::EntityId(center)))
        .expect("centre");
    let (a, b) = sk.line(LineId(right)).expect("edge");
    let d = ((c - a).x * (b - a).y - (c - a).y * (b - a).x).abs() / (b - a).length();
    assert!((d - 12.0).abs() < 1e-6, "{d} {:?}", toast_texts(&app));
}

#[test]
fn dynamic_input_keeps_letters_and_esc_clears_a_field() {
    let (mut app, _name) = sketch_on_top_face();
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.rectangle");
    app.frame(Vec::new());
    app.frame(Vec::new());
    let o = app.wb().sketch_editor().screen_of(15.0, 12.0);
    app.click(o);
    let to = app.wb().sketch_editor().screen_of(30.0, 25.0);
    app.frame(vec![Event::PointerMoved(to)]);
    // « L » pendant le rectangle : ni outil Ligne ni forme perdue, la lettre va au champ.
    app.frame(vec![
        key(egui::Key::L, Modifiers::NONE),
        Event::Text("l".into()),
    ]);
    app.frame(Vec::new());
    assert_eq!(app.shell.active_tool(), Some("rectangle"));
    let state = app.wb().sketch_editor().script_state();
    assert!(state.iter().any(|l| l.contains("Width=\"l\"")), "{state:?}");
    // Échap dans le champ rempli : il est vidé, le rectangle reste en cours.
    app.frame(vec![key(egui::Key::Escape, Modifiers::NONE)]);
    app.frame(Vec::new());
    let state = app.wb().sketch_editor().script_state();
    assert!(state.iter().any(|l| l.contains("Width=\"\"")), "{state:?}");
    assert!(app.wb().in_sketch());
    assert_eq!(app.shell.active_tool(), Some("rectangle"));
}

#[test]
fn prefilled_dimension_value_is_replaced_by_typing() {
    let (mut app, name) = sketch_on_top_face();
    app.shell.request(ShellRequest::Execute {
        op: "sketch.draw".into(),
        params: json!({"sketch": name, "shape": {"line": {"start": [5, 5], "end": [35, 5]}}}),
    });
    app.frame(Vec::new());
    let line = sketch(&app, &name)
        .entities()
        .find(|(_, e)| matches!(e.kind, EntityKind::Line { .. }) && !e.is_external())
        .map(|(id, _)| id.0)
        .expect("line");
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.dimension");
    app.frame(Vec::new());
    let on = app.wb().sketch_editor().screen_of(20.0, 5.0);
    app.click(on);
    let place = app.wb().sketch_editor().screen_of(20.0, 12.0);
    app.click(place);
    app.frame(Vec::new());
    let state = app.wb().sketch_editor().script_state();
    assert!(
        state
            .iter()
            .any(|l| l.starts_with("sketch.dimension_editor")),
        "{state:?}"
    );
    // La valeur mesurée (30) est sélectionnée : « 25 » la remplace.
    app.frame(vec![Event::Text("25".into())]);
    app.frame(vec![key(egui::Key::Enter, Modifiers::NONE)]);
    app.frame(Vec::new());
    let (a, b) = sketch(&app, &name)
        .line(LineId(gustave_sketch::EntityId(line)))
        .expect("line");
    assert!(
        (a.distance(b) - 25.0).abs() < 1e-6,
        "{:?}",
        toast_texts(&app)
    );
}

#[test]
fn design_dialog_leaves_the_sketch_but_esc_of_a_dialog_does_not() {
    let (mut app, _name) = sketch_on_top_face();
    // Échap ferme le dialogue « Contrainte », l'esquisse reste ouverte (R-114).
    app.shell.request(ShellRequest::Invoke {
        op: "sketch.add_constraint".into(),
        params: json!({}),
        preview: false,
    });
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_some());
    app.frame(vec![key(egui::Key::Escape, Modifiers::NONE)]);
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none());
    assert!(app.wb().in_sketch());
    // Un dialogue `design.*` attend des clics en 3D : retour au modèle (R-120).
    app.shell.request(ShellRequest::Invoke {
        op: "design.fillet".into(),
        params: json!({}),
        preview: false,
    });
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(!app.wb().in_sketch());
    assert_eq!(app.shell.active_tool(), None);
}
