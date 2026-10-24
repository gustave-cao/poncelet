//! Headless sessions of the review lot 9 (doc 19: new functions): « Measure » tool of
//! the 3D view (R-901), profile regions picked in the view (R-902), revolution axis
//! picked on a sketch line or an edge, sweep and loft dialogs (R-903), vertex and body
//! filters and « visible only » rectangles (R-904).

use super::*;
use crate::workbench::{MEASURE, SelFilter};

/// Screen spot of `face` of the first body.
fn face_spot(app: &App, face: &str) -> Pos2 {
    let mesh = app.wb().bodies()[0].mesh.clone();
    let f = mesh
        .face_index(face)
        .unwrap_or_else(|| panic!("face {face}"));
    let centre = mesh.face_center(f).expect("centre");
    let spots: Vec<Vec3> = (0..60)
        .map(|i| {
            centre
                + Vec3::new(
                    (i % 7) as f64 * 1.1 - 3.3,
                    (i % 5) as f64 * 0.9 - 1.8,
                    (i % 3) as f64 * 0.8 - 0.8,
                )
        })
        .collect();
    app.find_spot(&spots, Element::Face(f))
        .unwrap_or_else(|| panic!("visible {face}"))
}

/// A side face of the plate seen from the default view (faces the camera).
fn visible_side(app: &App) -> String {
    let mesh = app.wb().bodies()[0].mesh.clone();
    mesh.face_names
        .iter()
        .enumerate()
        .filter(|(_, n)| n.contains("side"))
        .find(|(i, _)| {
            let c = mesh.face_center(*i as u32).expect("centre");
            let spots = [c];
            app.find_spot(&spots, Element::Face(*i as u32)).is_some()
        })
        .map(|(_, n)| n.clone())
        .expect("a visible side face")
}

#[test]
fn r901_measure_tool_measures_two_picked_faces_without_changing_the_document() {
    let mut app = App::new(plate_host());
    let undo = app.shell.host().doc().undo_depth();
    app.shell.run_entry(&app.ctx.clone(), MEASURE);
    app.frame(Vec::new());
    assert!(app.wb().measuring(), "M / tool bar turns the tool on");
    let top = face_spot(&app, "Plate/end");
    app.click(top);
    app.frame(Vec::new());
    let r = app
        .wb()
        .measure_result()
        .expect("measure")
        .clone()
        .expect("ok");
    assert_eq!(r.a.shape, "plane");
    let area = r.a.area_mm2.expect("area");
    assert!(
        (area - (2400.0 - 4.0 * 9.0 * std::f64::consts::PI)).abs() < 0.5,
        "{area}"
    );
    // Second clic, sans Maj : la mesure porte sur les deux faces.
    let side = visible_side(&app);
    let at = face_spot(&app, &side);
    app.click(at);
    app.frame(Vec::new());
    assert_eq!(app.wb().picks().len(), 2, "{:?}", app.wb().picks());
    let r = app
        .wb()
        .measure_result()
        .expect("measure")
        .clone()
        .expect("ok");
    assert!((r.angle_deg.expect("angle") - 90.0).abs() < 1e-6, "{r:?}");
    assert_eq!(r.distance_mm, Some(0.0));
    assert!(r.points.is_some(), "temporary dimension end points");
    // Troisième clic : nouvelle mesure.
    app.click(top);
    app.frame(Vec::new());
    assert_eq!(app.wb().picks().len(), 1);
    // Lecture seule : aucune étape d'annulation.
    assert_eq!(app.shell.host().doc().undo_depth(), undo);
    // Échap vide la sélection, un second Échap ferme l'outil.
    press(&mut app, egui::Key::Escape);
    press(&mut app, egui::Key::Escape);
    assert!(!app.wb().measuring());
}

/// A named vertex of the plate that the vertex filter picks at its screen position.
fn visible_vertex(app: &App) -> (String, Pos2) {
    let view = app.wb().view();
    let rect = view.last_rect().expect("rect");
    let frame = view.last_frame().expect("frame");
    let mesh = app.wb().bodies()[0].mesh.clone();
    let scene = gustave_viewport::Scene {
        items: vec![gustave_viewport::SceneItem::solid(
            "Plate".to_string(),
            mesh.clone(),
        )],
        lines: Vec::new(),
    };
    mesh.vertices
        .iter()
        .enumerate()
        .find_map(|(i, v)| {
            let s = frame.project(Vec3::from_f32(v.point))?;
            let h = gustave_viewport::pick(
                &scene,
                frame,
                s.x,
                s.y,
                6.0,
                gustave_viewport::PickFilter::vertices_only(),
            )?;
            (h.pick.element == Element::Vertex(i as u32)).then(|| {
                (
                    v.name.clone(),
                    pos2(rect.left() + s.x as f32, rect.top() + s.y as f32),
                )
            })
        })
        .expect("a visible vertex")
}

#[test]
fn r904_vertex_filter_picks_vertices_and_measures_them() {
    let mut app = App::new(plate_host());
    assert!(
        !app.wb().bodies()[0].mesh.vertices.is_empty(),
        "display meshes carry the named vertices"
    );
    app.shell.workbench_mut().set_filter(SelFilter::Vertices);
    app.frame(Vec::new());
    let (name, at) = visible_vertex(&app);
    app.click(at + vec2(2.0, 1.0));
    let picks = app.wb().picks().to_vec();
    assert_eq!(picks.len(), 1, "{picks:?}");
    assert_eq!(picks[0].kind, PickedKind::Vertex);
    assert_eq!(picks[0].name, name);
    // Mesure d'un sommet : sa position.
    app.shell.run_entry(&app.ctx.clone(), MEASURE);
    app.frame(Vec::new());
    app.frame(Vec::new());
    let r = app
        .wb()
        .measure_result()
        .expect("measure")
        .clone()
        .expect("ok");
    assert_eq!(r.a.kind, "vertex");
    assert!(r.a.position.is_some());
    // Filtre « Corps » : un clic sur la plaque prend le corps entier.
    app.shell.workbench_mut().set_filter(SelFilter::Bodies);
    app.frame(Vec::new());
    let top = face_spot(&app, "Plate/end");
    app.click(top);
    app.frame(Vec::new());
    let last = app.wb().picks().last().cloned().expect("pick");
    assert_eq!(last.kind, PickedKind::Body);
    let r = app
        .wb()
        .measure_result()
        .expect("measure")
        .clone()
        .expect("ok");
    let b = r.b.expect("second element");
    assert_eq!(b.kind, "body");
    assert_eq!(r.distance_mm, Some(0.0), "the vertex lies on the body");
}

#[test]
fn r904_visible_only_rectangle_leaves_hidden_faces_out() {
    let mut app = App::new(plate_host());
    let rect = app.wb().view().last_rect().expect("rect");
    app.shell.workbench_mut().set_filter(SelFilter::Faces);
    app.frame(Vec::new());
    let window = |app: &mut App| {
        app.drag(
            rect.left_top() + vec2(20.0, 90.0),
            rect.right_bottom() - vec2(20.0, 40.0),
        );
        app.wb().picks().to_vec()
    };
    let all = window(&mut app);
    app.shell.workbench_mut().set_visible_only(true);
    app.frame(Vec::new());
    let seen = window(&mut app);
    assert!(
        seen.len() < all.len(),
        "visible only: {} < {}",
        seen.len(),
        all.len()
    );
    assert!(seen.iter().any(|p| p.name == "Plate/end"), "{seen:?}");
    assert!(
        !seen.iter().any(|p| p.name == "Plate/start"),
        "the hidden bottom face is left out: {seen:?}"
    );
    assert!(all.iter().any(|p| p.name == "Plate/start"));
}

/// Host with a sketch `S`: rectangle 100 × 50 crossed by a vertical line at x = 30.
fn crossed_host() -> DocumentHost {
    let mut h = crate::demo::new_host(gustave_document::Document::new("t"));
    for (op, p) in [
        ("sketch.create", json!({"name": "S"})),
        (
            "sketch.rectangle",
            json!({"sketch": "S", "corner": [0, 0], "width": "100 mm", "height": "50 mm"}),
        ),
        (
            "sketch.add_line",
            json!({"sketch": "S", "start": [30, -10], "end": [30, 60]}),
        ),
    ] {
        h.execute(op, p, ExecOptions::default()).expect(op);
    }
    h
}

#[test]
fn r902_regions_are_picked_by_clicks_in_the_view_and_extruded() {
    let mut app = App::new(crossed_host());
    app.shell.run_entry(&app.ctx.clone(), "design.extrude");
    app.frame(Vec::new());
    app.shell
        .update_dialog(&json!({"profile": "S", "distance": "10 mm"}), false);
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(
        app.wb().active_field(),
        Some("regions"),
        "a sketch with several regions asks for them"
    );
    // Clic dans la région de gauche, puis dans celle de droite, puis de nouveau à
    // droite (retirée).
    let left = app.screen_of(Vec3::new(12.0, 25.0, 0.0));
    let right = app.screen_of(Vec3::new(70.0, 25.0, 0.0));
    app.click(left);
    app.frame(Vec::new());
    let regions = |app: &App| {
        dialog_params(app)["regions"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    };
    assert_eq!(regions(&app).len(), 1, "{}", dialog_params(&app));
    app.click(right);
    app.frame(Vec::new());
    assert_eq!(regions(&app).len(), 2);
    app.click(right);
    app.frame(Vec::new());
    let chosen = regions(&app);
    assert_eq!(chosen.len(), 1);
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("dialog");
    assert!(d.preview_document().is_some(), "{:?}", d.preview_error());
    let undo = app.shell.host().doc().undo_depth();
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    assert_eq!(
        app.shell.host().doc().undo_depth(),
        undo + 1,
        "one undo step"
    );
    let b = app.wb().bodies()[0].mesh.bounds();
    assert!(
        (b.max.x - 30.0).abs() < 1e-3 && b.min.x.abs() < 1e-3,
        "only the left region is extruded: {b:?}"
    );
}
