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

fn host_with(steps: &[(&str, serde_json::Value)]) -> DocumentHost {
    let mut h = crate::demo::new_host(gustave_document::Document::new("t"));
    for (op, p) in steps {
        h.execute(op, p.clone(), ExecOptions::default())
            .unwrap_or_else(|e| panic!("{op}: {e}"));
    }
    h
}

fn apply_and_close(app: &mut App) {
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("dialog");
    assert!(d.preview_document().is_some(), "{:?}", d.preview_error());
    let undo = app.shell.host().doc().undo_depth();
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(app));
    assert_eq!(
        app.shell.host().doc().undo_depth(),
        undo + 1,
        "one undo step"
    );
}

#[test]
fn r903_revolution_axis_picked_on_a_sketch_line() {
    let mut app = App::new(host_with(&[
        ("sketch.create", json!({"name": "S"})),
        (
            "sketch.rectangle",
            json!({"sketch": "S", "corner": [10, 0], "width": "10 mm", "height": "10 mm"}),
        ),
        (
            "sketch.add_line",
            json!({"sketch": "S", "start": [0, -5], "end": [0, 20], "construction": true}),
        ),
    ]));
    app.shell.run_entry(&app.ctx.clone(), "design.revolve");
    app.frame(Vec::new());
    app.shell.update_dialog(&json!({"profile": "S"}), false);
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(app.wb().active_field(), Some("axis"));
    let on_line = app.screen_of(Vec3::new(0.0, 15.0, 0.0));
    app.click(on_line);
    app.frame(Vec::new());
    let axis = dialog_params(&app)["axis"].clone();
    assert!(
        axis.as_str().is_some_and(|a| a.starts_with('E')),
        "{}",
        dialog_params(&app)
    );
    apply_and_close(&mut app);
    let b = app.wb().bodies()[0].mesh.bounds();
    assert!(
        (b.min.x + 20.0).abs() < 0.05 && (b.max.z - 20.0).abs() < 0.05,
        "revolved about the line x = 0: {b:?}"
    );
}

#[test]
fn r903_revolution_axis_picked_on_a_body_edge() {
    let mut app = App::new(host_with(&[
        ("sketch.create", json!({"name": "S"})),
        (
            "sketch.rectangle",
            json!({"sketch": "S", "corner": [0, 0], "width": "60 mm", "height": "40 mm"}),
        ),
        (
            "design.extrude",
            json!({"profile": "S", "distance": "20 mm", "name": "Bloc"}),
        ),
        (
            "design.sketch.create",
            json!({"name": "Sec", "plane": "XZ"}),
        ),
        (
            "sketch.rectangle",
            json!({"sketch": "Sec", "corner": [10, -30], "width": "10 mm", "height": "10 mm"}),
        ),
    ]));
    // Arête du haut, le long de X (y = 0, z = 20) ; celle du bas est sous l'axe X de
    // construction, qui serait pris en premier.
    let mesh = app.wb().bodies()[0].mesh.clone();
    let edge = (0..mesh.edges.len() as u32)
        .find(|&e| {
            let pts = &mesh.edges[e as usize].points;
            pts.len() >= 2
                && pts
                    .iter()
                    .all(|p| p[1].abs() < 1e-4 && (p[2] - 20.0).abs() < 1e-4)
                && pts.iter().any(|p| p[0] > 50.0)
        })
        .expect("top edge along X");
    app.shell.run_entry(&app.ctx.clone(), "design.revolve");
    app.frame(Vec::new());
    app.shell
        .update_dialog(&json!({"profile": "Sec", "operation": "new"}), false);
    app.frame(Vec::new());
    app.frame(Vec::new());
    let spots: Vec<Vec3> = (0..30)
        .map(|i| Vec3::new(30.0 + f64::from(i), 0.0, 20.0))
        .collect();
    let at = app
        .find_spot(&spots, Element::Edge(edge))
        .expect("visible edge");
    app.click(at);
    app.frame(Vec::new());
    let params = dialog_params(&app);
    assert!(
        params["axis_edge"].as_str().is_some(),
        "{params} {:?} {:?}",
        app.wb().active_field(),
        app.wb().picks()
    );
    assert_eq!(params["axis_body"], "Bloc");
    apply_and_close(&mut app);
    let ring = app
        .wb()
        .bodies()
        .iter()
        .find(|b| b.name != "Bloc")
        .expect("new body")
        .mesh
        .bounds();
    assert!(
        (ring.min.y + 50.0).abs() < 0.05 && (ring.max.z - 70.0).abs() < 0.05,
        "ring about the edge: {ring:?}"
    );
}

#[test]
fn r903_sweep_and_loft_dialogs_build_their_solids() {
    let mut app = App::new(host_with(&[
        (
            "design.sketch.create",
            json!({"name": "Sec", "plane": "XZ"}),
        ),
        (
            "sketch.add_circle",
            json!({"sketch": "Sec", "center": [0, 0], "radius": 2}),
        ),
        ("sketch.create", json!({"name": "Path"})),
        (
            "sketch.add_line",
            json!({"sketch": "Path", "start": [0, 0], "end": [0, 30]}),
        ),
        (
            "sketch.add_arc",
            json!({"sketch": "Path", "center": [-20, 30], "start": [0, 30], "end": [-20, 50]}),
        ),
        ("sketch.create", json!({"name": "Base"})),
        (
            "sketch.rectangle",
            json!({"sketch": "Base", "corner": [40, -10], "width": "20 mm", "height": "20 mm"}),
        ),
        (
            "design.sketch.create",
            json!({"name": "Top", "plane": "XY", "plane_offset": "10 mm"}),
        ),
        (
            "sketch.add_circle",
            json!({"sketch": "Top", "center": [50, 0], "radius": 5}),
        ),
    ]));
    // Entrées de la barre et de la palette, en français.
    let items = app.shell.palette_entries(&app.ctx);
    for t in ["Balayage", "Lissage", "Mesurer"] {
        assert!(items.iter().any(|i| i.title == t), "{t} in the palette");
    }
    app.shell.run_entry(&app.ctx.clone(), "design.sweep");
    app.frame(Vec::new());
    assert_eq!(app.shell.dialog().expect("d").op_id(), "design.sweep");
    app.shell
        .update_dialog(&json!({"profile": "Sec", "path": "Path"}), true);
    app.frame(Vec::new());
    app.frame(Vec::new());
    apply_and_close(&mut app);
    assert_eq!(app.wb().bodies().len(), 1);
    app.shell.run_entry(&app.ctx.clone(), "design.loft");
    app.frame(Vec::new());
    app.shell
        .update_dialog(&json!({"sections": ["Base", "Top"]}), true);
    app.frame(Vec::new());
    app.frame(Vec::new());
    apply_and_close(&mut app);
    assert_eq!(app.wb().bodies().len(), 2);
}
