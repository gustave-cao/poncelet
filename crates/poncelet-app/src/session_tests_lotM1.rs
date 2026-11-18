//! Sessions du lot M1 du doc 19 : constructeur de plans complet (ADR-0034). Le dialogue
//! du plan montre sept méthodes, crée un plan médian et un plan tangent à un arc
//! d'esquisse, et la modification d'un plan le redéfinit en place (même objet, une
//! étape d'annulation), méthode comprise. Fichier propre au lot (inclus depuis
//! session_tests.rs).

use super::vague_c::shown_texts;
use super::{App, toast_texts};
use gustave_api::ExecOptions;
use gustave_widgets::Msg;
use serde_json::json;

fn host() -> gustave_shell::DocumentHost {
    let mut h = crate::demo::new_host(gustave_document::Document::new("t"));
    for (op, p) in [
        ("sketch.create", json!({"name": "S"})),
        (
            "sketch.rectangle",
            json!({"sketch": "S", "width": "60 mm", "height": "40 mm"}),
        ),
        (
            "design.extrude",
            json!({"name": "Box", "profile": "S", "distance": "20 mm"}),
        ),
        ("sketch.create", json!({"name": "Rond"})),
        (
            "sketch.add_circle",
            json!({"sketch": "Rond", "center": [100, 0], "radius": 5}),
        ),
    ] {
        h.execute(op, p, ExecOptions::default()).expect(op);
    }
    h
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.frame(Vec::new());
        app.shell.wait_idle();
    }
}

fn plane_origin(app: &App, name: &str) -> [f64; 3] {
    let d = app
        .wb()
        .datums()
        .iter()
        .find(|d| d.name == name)
        .cloned()
        .unwrap_or_else(|| panic!("no {name}"));
    let crate::datums::DatumShape::Plane(f) = d.shape else {
        panic!("not a plane")
    };
    [f.origin.x, f.origin.y, f.origin.z]
}

fn apply(app: &mut App) {
    app.shell.apply_dialog();
    settle(app);
    if let Some(d) = app.shell.dialog() {
        panic!(
            "{:?} {:?} {:?}",
            d.shown_error(),
            d.params_json(),
            toast_texts(app)
        );
    }
}

#[test]
fn m1_the_plane_dialog_offers_seven_methods_and_makes_a_midplane() {
    let mut app = App::new(host());
    app.shell.run_entry(&app.ctx.clone(), "design.plane");
    settle(&mut app);
    let texts = shown_texts(&mut app);
    for m in [
        Msg::MethodTangent,
        Msg::MethodEdgePoint,
        Msg::MethodMidplane,
        Msg::MethodNormalToCurve,
    ] {
        assert!(texts.iter().any(|t| t == m.text()), "{m:?}: {texts:?}");
    }
    app.shell.update_dialog(
        &json!({"method": "midplane", "face": "Box/start", "body": "Box",
                "face2": "Box/end", "body2": "Box"}),
        true,
    );
    settle(&mut app);
    let texts = shown_texts(&mut app);
    assert!(
        texts.iter().any(|t| t == Msg::FieldSecondSide.text()),
        "{texts:?}"
    );
    apply(&mut app);
    let o = plane_origin(&app, "Plane1");
    assert!((o[2] - 10.0).abs() < 1e-9, "{o:?}");
}

#[test]
fn m1_a_plane_tangent_to_a_sketch_circle_is_chosen_from_the_lists() {
    let mut app = App::new(host());
    let curves = crate::dialogs::lot_m1::sketch_curves(app.shell.host().doc(), "Rond", true);
    assert_eq!(curves.len(), 1, "{curves:?}");
    // Numéro de l'éditeur d'esquisse (le centre est l'élément 1, le cercle le 2).
    assert_eq!(curves[0].1, Msg::CurveCircle.fmt(&[&2]));
    app.shell.run_entry(&app.ctx.clone(), "design.plane");
    settle(&mut app);
    app.shell.update_dialog(
        &json!({"method": "tangent", "sketch": "Rond", "curve": curves[0].0, "angle": "90 deg"}),
        true,
    );
    settle(&mut app);
    let texts = shown_texts(&mut app);
    assert!(texts.iter().any(|t| t == &curves[0].1), "{texts:?}");
    apply(&mut app);
    let o = plane_origin(&app, "Plane1");
    assert!((o[1] - 5.0).abs() < 1e-9, "{o:?}");
}

#[test]
fn m1_editing_a_plane_redefines_it_in_place_method_included() {
    let mut h = host();
    h.execute(
        "design.plane",
        json!({"base": "XY", "distance": "50 mm"}),
        ExecOptions::default(),
    )
    .expect("plane");
    let mut app = App::new(h);
    settle(&mut app);
    let id = app.shell.host().doc().by_name("Plane1").expect("plane").id;
    let depth = app.shell.host().doc().undo_depth();
    let dialog = crate::edit::edit_dialog(app.shell.host().doc(), "Plane1").expect("editable");
    assert_eq!(dialog.params["method"], "offset", "{}", dialog.params);
    assert_eq!(dialog.params["distance"], "50 mm", "{}", dialog.params);
    app.shell
        .request(gustave_shell::ShellRequest::Edit("Plane1".into()));
    settle(&mut app);
    app.shell.update_dialog(
        &json!({"method": "midplane", "base": null, "distance": null,
                "face": "Box/start", "body": "Box", "face2": "Box/end", "body2": "Box"}),
        true,
    );
    settle(&mut app);
    apply(&mut app);
    let doc = app.shell.host().doc();
    assert_eq!(doc.by_name("Plane1").expect("plane").id, id);
    assert_eq!(doc.undo_depth(), depth + 1);
    assert!(doc.by_name("Plane2").is_none());
    let o = plane_origin(&app, "Plane1");
    assert!((o[2] - 10.0).abs() < 1e-9, "{o:?}");
}
