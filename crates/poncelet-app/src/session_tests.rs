//! Headless sessions of the whole application (shell + Poncelet workbench, egui context
//! without a window, CPU renderer): a plate created by operations, orbit, face pick,
//! fillet through the interface flow (edge picks → dialog pre-filled → ghost of the dry
//! run → apply), rollback by dragging the bar, repair data of a feature that needs
//! repair.

use crate::model::tests_support::{plate_host, vertical_edges};
use crate::model::{RowState, bar_index, feature_rows};
use crate::tree::{BAR_H, ROW_H};
use crate::workbench::{PickedKind, PonceletWorkbench};
use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use gustave_api::ExecOptions;
use gustave_shell::{DocumentHost, Shell, ShellOptions};
use gustave_viewport::{Element, Vec3};
use serde_json::json;

struct App {
    ctx: egui::Context,
    shell: Shell<PonceletWorkbench>,
    modifiers: Modifiers,
}

impl App {
    fn new(host: DocumentHost) -> App {
        let ctx = egui::Context::default();
        let shell = Shell::new(
            &ctx,
            crate::config("test".into()),
            PonceletWorkbench::default(),
            host,
            ShellOptions::default(),
        );
        let mut app = App {
            ctx,
            shell,
            modifiers: Modifiers::NONE,
        };
        app.frame(Vec::new());
        app.frame(Vec::new());
        app
    }

    fn frame(&mut self, events: Vec<Event>) {
        let mut all = vec![Event::ModifiersChanged(self.modifiers)];
        all.extend(events);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
            events: all,
            ..RawInput::default()
        };
        // Les opérations et les aperçus tournent sur le worker de l'hôte : on attend qu'il
        // soit inactif avant et après chaque image, pour une session déterministe.
        self.shell.wait_idle();
        let shell = &mut self.shell;
        let mut out = self.ctx.run_ui(input, |ui| shell.frame_ui(ui));
        out.textures_delta.clear();
        self.shell.wait_idle();
    }

    fn button(&mut self, at: Pos2, pressed: bool) {
        self.frame(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: self.modifiers,
        }]);
    }

    fn click(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.button(at, true);
        self.button(at, false);
        self.frame(Vec::new());
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.button(from, true);
        for i in 1..=6 {
            let t = i as f32 / 6.0;
            self.frame(vec![Event::PointerMoved(from + (to - from) * t)]);
        }
        self.button(to, false);
        self.frame(Vec::new());
    }

    fn wb(&self) -> &PonceletWorkbench {
        self.shell.workbench()
    }

    /// Screen position of the first point of `points` that picks `element` of body 0.
    fn find_spot(&self, candidates: &[Vec3], element: Element) -> Option<Pos2> {
        let view = self.wb().view();
        let rect = view.last_rect()?;
        let frame = view.last_frame()?;
        let scene = gustave_viewport::Scene {
            items: self
                .wb()
                .bodies()
                .iter()
                .map(|b| gustave_viewport::SceneItem::solid(b.name.clone(), b.mesh.clone()))
                .collect(),
            lines: Vec::new(),
        };
        candidates.iter().find_map(|p| {
            let s = frame.project(*p)?;
            let hit = gustave_viewport::pick(
                &scene,
                frame,
                s.x,
                s.y,
                gustave_viewport::pick::EDGE_TOLERANCE_PX,
                gustave_viewport::PickFilter::default(),
            )?;
            (hit.pick.element == element)
                .then(|| pos2(rect.left() + s.x as f32, rect.top() + s.y as f32))
        })
    }
}

fn toast_texts(app: &App) -> Vec<String> {
    app.shell
        .toasts()
        .items()
        .iter()
        .map(|t| t.text.clone())
        .collect()
}

#[test]
fn plate_orbit_pick_fillet_and_rollback_through_the_interface() {
    let mut app = App::new(plate_host());
    assert_eq!(app.wb().bodies().len(), 1);
    assert!(
        app.wb()
            .view()
            .renderer()
            .is_some_and(|r| r.describe().contains("CPU")),
        "no wgpu device in a headless context: CPU rasteriser"
    );
    assert!(app.wb().view().last_cpu_image().is_some());

    // Orbit: drag in the 3D view.
    let rect = app.wb().view().last_rect().expect("rect");
    let yaw0 = app.wb().view().camera.yaw;
    let c = rect.center();
    app.drag(c + vec2(-150.0, 120.0), c + vec2(-60.0, 100.0));
    let yaw1 = app.wb().view().camera.yaw;
    assert!((yaw1 - yaw0).abs() > 0.3, "{yaw0} → {yaw1}");
    assert!(app.wb().picks().is_empty(), "a drag is not a click");

    // Pick the top face (`Plate/end`).
    let mesh = app.wb().bodies()[0].mesh.clone();
    let top = mesh.face_index("Plate/end").expect("top face");
    let centre = mesh.face_center(top).expect("centre");
    let spots: Vec<Vec3> = (0..20)
        .map(|i| centre + Vec3::new(i as f64 * 1.3 - 12.0, (i % 5) as f64 * 2.0 - 4.0, 0.0))
        .collect();
    let at = app
        .find_spot(&spots, Element::Face(top))
        .expect("visible top face");
    app.click(at);
    let picks = app.wb().picks().to_vec();
    assert_eq!(picks.len(), 1);
    assert_eq!(
        (picks[0].kind, picks[0].name.as_str()),
        (PickedKind::Face, "Plate/end")
    );
    let plate = app
        .shell
        .host()
        .doc()
        .by_name("Plate")
        .expect("plate")
        .id
        .to_string();
    assert_eq!(
        app.shell.selection().object.as_deref(),
        Some(plate.as_str())
    );
    // The selection colour is in the CPU image.
    let sel = gustave_design_tokens::Theme::light().viewport.selection;
    let img = app.wb().view().last_cpu_image().expect("image");
    let orange = img
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| {
            (i32::from(p[0]) - i32::from(sel.r)).abs() < 50
                && i32::from(p[0]) > i32::from(p[2]) + 50
        })
        .count();
    assert!(orange > 300, "{orange} selection-coloured pixels");

    // Fillet: pick a vertical edge, open the dialog from the tool bar entry.
    let mut host_edges = vertical_edges(&mut plate_host());
    host_edges.sort();
    let mut edge_spots = Vec::new();
    for name in &host_edges {
        let ei = mesh.edge_index(name).expect("edge");
        let pts = &mesh.edges[ei as usize].points;
        let (a, b) = (Vec3::from_f32(pts[0]), Vec3::from_f32(pts[pts.len() - 1]));
        let probes: Vec<Vec3> = (1..8).map(|k| a.lerp(b, k as f64 / 8.0)).collect();
        if let Some(at) = app.find_spot(&probes, Element::Edge(ei)) {
            edge_spots.push((name.clone(), at));
        }
    }
    assert!(
        edge_spots.len() >= 2,
        "visible vertical edges: {edge_spots:?}"
    );
    app.click(edge_spots[0].1);
    assert_eq!(app.wb().picks()[0].kind, PickedKind::Edge);
    app.shell.run_entry(&app.ctx.clone(), "design.fillet");
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("fillet dialog");
    assert!(d.is_docked(), "non-modal: the 3D view stays usable");
    assert_eq!(d.op_id(), "design.fillet");
    assert!(d.params_json().is_none(), "the radius is still missing");
    // The user types the radius.
    app.shell.update_dialog(&json!({"radius": "4 mm"}), false);
    let d = app.shell.dialog().expect("fillet dialog");
    let params = d.params_json().expect("params");
    assert_eq!(params["target"], "Plate");
    assert_eq!(params["edges"], json!([edge_spots[0].0]));
    // Shift+click adds the second edge: the dialog follows and its dry run is drawn as a
    // ghost.
    app.modifiers = Modifiers::SHIFT;
    app.click(edge_spots[1].1);
    app.modifiers = Modifiers::NONE;
    app.frame(Vec::new());
    let params = app
        .shell
        .dialog()
        .expect("dialog")
        .params_json()
        .expect("params");
    assert_eq!(
        params["edges"].as_array().map(Vec::len),
        Some(2),
        "{params}"
    );
    assert!(app.shell.dialog().expect("d").preview_document().is_some());
    assert_eq!(app.wb().ghosts().len(), 1, "ghost of the fillet");
    assert!(
        app.shell.host().doc().by_name("Fillet1").is_none(),
        "nothing applied by the preview"
    );
    let undo_before = app.shell.host().doc().undo_labels().len();
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none());
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo_before + 1);
    assert_eq!(app.wb().bodies()[0].tip_name, "Fillet1");
    assert!(app.wb().ghosts().is_empty());
    let filleted = app.wb().bodies()[0].mesh.triangle_count();
    assert!(filleted > mesh.triangle_count());

    // Rollback: drag the bar above Fillet1 (gap 2: Plate_sketch, Plate | Fillet1).
    let rows = feature_rows(app.shell.host().doc());
    assert_eq!(bar_index(&rows), 3);
    let bar = app.wb().tree().last_bar.expect("bar");
    let top = app.wb().tree().rows_top.expect("rows");
    let target = pos2(bar.center().x, top + 2.0 * ROW_H + BAR_H * 0.5);
    app.drag(bar.center(), target);
    let rows = feature_rows(app.shell.host().doc());
    assert_eq!(bar_index(&rows), 2, "{:?}", toast_texts(&app));
    assert_eq!(rows[2].state, RowState::RolledBack);
    assert_eq!(app.wb().bodies()[0].tip_name, "Plate");
    assert_eq!(
        app.shell.host().doc().undo_labels().len(),
        undo_before + 2,
        "one undo step for the rollback"
    );
    // A feature created while rolled back is inserted right above the bar, then the
    // fillet is recomputed on top of it when rolling forward.
    app.shell.run_entry(&app.ctx.clone(), "design.chamfer");
    app.frame(Vec::new());
    assert_eq!(
        app.shell.dialog().expect("chamfer dialog").op_id(),
        "design.chamfer"
    );
    app.shell.update_dialog(
        &json!({"name": "Chamfer1", "target": "Plate", "faces": ["Plate/end"], "distance": "1 mm"}),
        false,
    );
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let names: Vec<String> = feature_rows(app.shell.host().doc())
        .into_iter()
        .map(|r| r.name)
        .collect();
    assert_eq!(names, ["Plate_sketch", "Plate", "Chamfer1", "Fillet1"]);
    assert_eq!(app.wb().bodies()[0].tip_name, "Chamfer1");
    app.shell.run_entry(&app.ctx.clone(), "core.history.undo");
    app.frame(Vec::new());
    // Undo restores the fillet.
    app.shell.run_entry(&app.ctx.clone(), "core.history.undo");
    app.frame(Vec::new());
    assert_eq!(bar_index(&feature_rows(app.shell.host().doc())), 3);
    assert_eq!(app.wb().bodies()[0].tip_name, "Fillet1");
}

#[test]
fn needs_repair_features_offer_their_candidates() {
    // A through pocket removes the floor whose edges are rounded.
    let mut h = crate::demo::new_host(gustave_document::Document::new("t"));
    let run = |h: &mut DocumentHost, op: &str, p: serde_json::Value| {
        h.execute(op, p, ExecOptions::default()).expect(op).result
    };
    run(&mut h, "sketch.create", json!({"name": "S"}));
    run(
        &mut h,
        "sketch.rectangle",
        json!({"sketch": "S", "width": "60 mm", "height": "40 mm"}),
    );
    run(
        &mut h,
        "design.extrude",
        json!({"profile": "S", "distance": "20 mm"}),
    );
    run(
        &mut h,
        "core.parameter.set",
        json!({"name": "depth", "value": "8 mm", "unit": "mm"}),
    );
    run(&mut h, "sketch.create", json!({"name": "Pocket"}));
    run(
        &mut h,
        "sketch.rectangle",
        json!({"sketch": "Pocket", "width": "20 mm", "height": "10 mm", "corner": [20, 15]}),
    );
    run(
        &mut h,
        "design.extrude",
        json!({"profile": "Pocket", "distance": "depth", "plane_offset": "20 mm",
               "direction": "reverse", "operation": "cut", "target": "Extrude1"}),
    );
    run(
        &mut h,
        "design.fillet",
        json!({"faces": ["Extrude2/in1(Extrude2/end)"], "radius": 2}),
    );
    run(
        &mut h,
        "core.parameter.set",
        json!({"name": "depth", "value": "30 mm", "unit": "mm"}),
    );
    let mut app = App::new(h);
    let rows = feature_rows(app.shell.host().doc());
    let fillet = rows.iter().find(|r| r.name == "Fillet1").expect("row");
    assert!(
        matches!(fillet.state, RowState::NeedsRepair(_)),
        "{:?}",
        fillet.state
    );
    // Selecting it (tree click) fetches design.repair.list for the properties panel.
    app.shell.select_by_name("Fillet1");
    app.frame(Vec::new());
    let list = app.wb().repair_list().expect("repair data").clone();
    let lost = &list["features"][0]["lost"][0];
    assert_eq!(lost["select"], "face");
    // The « Reconnect to … » button queues exactly this request.
    app.shell.request(gustave_shell::ShellRequest::Execute {
        op: "design.repair".into(),
        params: crate::workbench::repair_params(
            "Fillet1",
            0,
            PickedKind::Face,
            "Extrude2/in0(Extrude1/start)",
        ),
    });
    app.frame(Vec::new());
    let rows = feature_rows(app.shell.host().doc());
    let fillet = rows.iter().find(|r| r.name == "Fillet1").expect("row");
    assert_eq!(fillet.state, RowState::Ok);
    app.frame(Vec::new());
    assert!(app.wb().repair_list().is_none());
    assert_eq!(app.wb().bodies()[0].tip_name, "Fillet1");
}
