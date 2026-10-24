// Sessions complètes de la revue doc 19, vague de contrôle, lot B (esquisse). Fichier
// propre au lot, inclus depuis `session_tests.rs` ; les tests de l'éditeur 2D sont dans
// `sketch2d_vagueB_tests.rs`.

use super::*;
use gustave_viewport::StandardView;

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
