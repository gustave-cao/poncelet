// Sessions complètes de la revue doc 19, vague de contrôle, lot B (esquisse). Fichier
// propre au lot, inclus depuis `session_tests.rs` ; les tests de l'éditeur 2D sont dans
// `sketch2d_vagueB_tests.rs`.

use super::*;
use gustave_viewport::StandardView;

// R-1115 : démo, « Profil » puis « Modifier l'esquisse » : ni étape « Références » dans
// l'historique, ni document marqué modifié par la simple consultation.
#[test]
fn r1115_opening_the_demo_sketch_adds_no_undo_step() {
    let mut app = App::new(crate::demo::demo_host());
    app.frame(Vec::new());
    let labels: Vec<String> = app
        .shell
        .host()
        .doc()
        .undo_labels()
        .iter()
        .map(|l| l.to_string())
        .collect();
    let modified = app.shell.host().is_modified();
    app.shell.select_by_name("Profil");
    app.frame(Vec::new());
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.line");
    for _ in 0..3 {
        app.shell.wait_idle();
        app.frame(Vec::new());
    }
    assert_eq!(app.wb().mode(), crate::workbench::Mode::Sketch);
    let after: Vec<String> = app
        .shell
        .host()
        .doc()
        .undo_labels()
        .iter()
        .map(|l| l.to_string())
        .collect();
    assert_eq!(after, labels, "no References step");
    assert_eq!(app.shell.host().is_modified(), modified);
    // Les axes sont là (pointables, R-1108) sans migration.
    let s = gustave_sketch_tools::sketch_of(app.shell.host().doc(), "Profil").expect("sketch");
    assert!(s.external(gustave_sketch::EXTERNAL_X_AXIS).is_some());
}

// R-1122 : rectangle et segment libre dessous, puis extrusion : le message français dit
// que le segment n'est relié à aucun contour, pas que les éléments se croisent.
#[test]
fn r1122_free_segment_message_is_not_about_regions() {
    let mut h = crate::demo::new_host(gustave_document::Document::new("t"));
    for (op, p) in [
        ("sketch.create", json!({"name": "S"})),
        (
            "sketch.rectangle",
            json!({"sketch": "S", "width": "30 mm", "height": "20 mm"}),
        ),
        (
            "sketch.add_line",
            json!({"sketch": "S", "start": [0.0, -15.0], "end": [20.0, -15.0]}),
        ),
    ] {
        h.execute(op, p, ExecOptions::default()).expect(op);
    }
    let _ = h.execute(
        "design.extrude",
        json!({"profile": "S", "distance": "10 mm", "name": "Plaque"}),
        ExecOptions::default(),
    );
    let o = h.doc().by_name("Plaque").expect("feature");
    let gustave_document::ObjectState::Error(f) = h.doc().state(o.id).clone() else {
        panic!("free segment: error expected");
    };
    let text = gustave_widgets::messages::fault_text_in(
        gustave_widgets::i18n::Lang::Fr,
        &f.code,
        &f.params,
        &f.message,
    );
    assert!(
        text.contains("Un segment n'est relié à aucun contour"),
        "{text}"
    );
    assert!(!text.contains("croisent"), "{text}");
}

// R-1111 : après la première extrusion, la vue cadrée sur l'esquisse plate est recadrée
// si le corps en sort (constat PAR2-12 : le solide montait sous la barre de vue).
#[test]
fn r1111_view_is_framed_again_when_the_new_body_leaves_it() {
    let mut h = crate::demo::new_host(gustave_document::Document::new("t"));
    for (op, p) in [
        ("sketch.create", json!({"name": "S"})),
        (
            "sketch.rectangle",
            json!({"sketch": "S", "width": "30 mm", "height": "20 mm"}),
        ),
    ] {
        h.execute(op, p, ExecOptions::default()).expect(op);
    }
    let mut app = App::new(h);
    app.shell
        .workbench_mut()
        .view_mut()
        .set_view(StandardView::Iso);
    for _ in 0..4 {
        app.frame(Vec::new());
    }
    run_dialog(
        &mut app,
        "design.extrude",
        json!({"profile": "S", "distance": "150 mm"}),
    );
    for _ in 0..6 {
        app.shell.wait_idle();
        app.frame(Vec::new());
    }
    let rect = app.wb().view().last_rect().expect("rect");
    let b = app.wb().bodies()[0].mesh.bounds();
    assert!(b.max.z > 149.0, "{b:?}");
    for p in [
        Vec3::new(b.min.x, b.min.y, b.min.z),
        Vec3::new(b.max.x, b.max.y, b.max.z),
        Vec3::new(b.min.x, b.max.y, b.max.z),
        Vec3::new(b.max.x, b.min.y, b.max.z),
    ] {
        let s = app.screen_of(p);
        assert!(
            rect.contains(s) && s.y > rect.top() + 40.0,
            "{p:?} at {s:?} outside {rect:?}"
        );
    }
}
