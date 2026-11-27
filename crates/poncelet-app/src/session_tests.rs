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
        self.drag_with(PointerButton::Primary, from, to);
    }

    /// Drag with any button (middle: orbit in the default navigation, doc 17 E-32).
    fn drag_with(&mut self, button: PointerButton, from: Pos2, to: Pos2) {
        let press = |app: &mut App, at: Pos2, pressed: bool| {
            app.frame(vec![Event::PointerButton {
                pos: at,
                button,
                pressed,
                modifiers: app.modifiers,
            }]);
        };
        self.frame(vec![Event::PointerMoved(from)]);
        press(self, from, true);
        for i in 1..=6 {
            let t = i as f32 / 6.0;
            self.frame(vec![Event::PointerMoved(from + (to - from) * t)]);
        }
        press(self, to, false);
        self.frame(Vec::new());
    }

    /// Screen position of a model point in the 3D view.
    fn screen_of(&self, p: Vec3) -> Pos2 {
        let view = self.wb().view();
        let rect = view.last_rect().expect("rect");
        let s = view
            .last_frame()
            .expect("frame")
            .project(p)
            .expect("visible");
        pos2(rect.left() + s.x as f32, rect.top() + s.y as f32)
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

    // Orbit: middle-button drag in the 3D view (default navigation).
    let rect = app.wb().view().last_rect().expect("rect");
    let yaw0 = app.wb().view().camera.yaw;
    let c = rect.center();
    app.drag_with(
        PointerButton::Middle,
        c + vec2(-150.0, 120.0),
        c + vec2(-60.0, 100.0),
    );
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
    // The repair button of the row selects it and arms the graphical reconnection: the
    // candidates are highlighted, a click on one of them reconnects (design.repair.list
    // computed by the worker with the views).
    let row = row_center(&app, "Fillet1");
    let bar = app.wb().tree().last_bar.expect("bar");
    // Bouton de réparation : à gauche de l'œil (fonctions masquables) et de l'icône d'état.
    app.click(pos2(bar.right() - 59.0, row.y));
    app.frame(Vec::new());
    let list = app.wb().repair_list().expect("repair data").clone();
    let lost = &list["features"][0]["lost"][0];
    assert_eq!(lost["select"], "face");
    let pick = app.wb().repair_pick().cloned().expect("armed");
    assert_eq!(pick.0, "Fillet1");
    let cands = app.wb().repair_highlight().to_vec();
    assert!(!cands.is_empty());
    let mesh = app.wb().bodies()[0].mesh.clone();
    let spot = cands.iter().find_map(|c| {
        let f = mesh.face_index(c)?;
        let centre = mesh.face_center(f)?;
        let probes: Vec<Vec3> = (0..25)
            .map(|i| {
                centre
                    + Vec3::new(
                        (i % 5) as f64 * 1.5 - 3.0,
                        (i / 5) as f64 * 1.5 - 3.0,
                        (i % 3) as f64 - 1.0,
                    )
            })
            .collect();
        app.find_spot(&probes, Element::Face(f))
            .map(|at| (c.clone(), at))
    });
    {
        let (name, at) = spot.expect("a candidate is visible");
        app.click(at);
        app.frame(Vec::new());
        assert!(app.wb().repair_pick().is_none());
        let rows = feature_rows(app.shell.host().doc());
        let fillet = rows.iter().find(|r| r.name == "Fillet1").expect("row");
        assert_eq!(
            fillet.state,
            RowState::Ok,
            "reconnected to {name}: {:?}",
            toast_texts(&app)
        );
        app.shell.run_entry(&app.ctx.clone(), "core.history.undo");
        app.frame(Vec::new());
        app.frame(Vec::new());
        app.shell.select_by_name("Fillet1");
        app.frame(Vec::new());
    }
    // The « Reconnect to … » button queues exactly this request.
    app.shell.request(gustave_shell::ShellRequest::Execute {
        op: "design.repair".into(),
        params: crate::workbench::repair_params(
            "Fillet1",
            None,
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

#[test]
fn construction_geometry_is_shown_picked_and_hidden() {
    let mut h = plate_host();
    for (op, p) in [
        (
            "design.plane",
            json!({"name": "Haut", "base": "XY", "distance": "20 mm"}),
        ),
        (
            "design.axis",
            json!({"name": "AxeZ", "method": "two_points", "points": [[0, 0, 0], [0, 0, 10]]}),
        ),
        (
            "design.point",
            json!({"name": "P1", "x": 30, "y": 20, "z": 8}),
        ),
    ] {
        h.execute(op, p, ExecOptions::default()).expect(op);
    }
    let mut app = App::new(h);
    assert_eq!(app.wb().datums().len(), 3);
    // Le plan translucide est dans l'image (couleur « construction »).
    let c = gustave_design_tokens::Theme::light().viewport.construction;
    let count = |app: &App| {
        let img = app.wb().view().last_cpu_image().expect("image");
        img.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| {
                (i32::from(p[0]) - i32::from(c.r)).abs() < 12
                    && (i32::from(p[1]) - i32::from(c.g)).abs() < 12
                    && (i32::from(p[2]) - i32::from(c.b)).abs() < 12
            })
            .count()
    };
    let before = count(&app);
    assert!(before > 50, "{before} construction-coloured pixels");
    // Clic sur le point de construction : sélection dans l'arbre et pick 3D.
    let at = app.screen_of(Vec3::new(30.0, 20.0, 8.0));
    app.click(at);
    let p1 = app.shell.host().doc().by_name("P1").expect("P1").id;
    assert_eq!(
        app.shell.selection().object.as_deref(),
        Some(p1.to_string().as_str())
    );
    assert_eq!(app.wb().picks()[0].kind, PickedKind::Point);
    // Masquer le plan : plus de pixels de construction.
    let haut = app.shell.host().doc().by_name("Haut").expect("plane").id;
    // Le masquage est une propriété du document (design.visibility.set), une étape
    // d'annulation.
    let doc = app.shell.host().doc().clone();
    app.shell.workbench_mut().toggle_hidden(&doc, haut);
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(app.wb().hidden().contains(&haut));
    assert!(poncelet_core::is_hidden(
        app.shell.host().doc().get(haut).expect("plane")
    ));
    assert!(count(&app) < before / 2, "{} → {}", before, count(&app));
    app.shell.run_entry(&app.ctx.clone(), "core.history.undo");
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(!app.wb().hidden().contains(&haut));
}

#[test]
fn hole_wizard_through_the_interface() {
    let mut app = App::new(plate_host());
    app.shell.run_entry(&app.ctx.clone(), "design.hole");
    app.frame(Vec::new());
    assert_eq!(app.shell.dialog().expect("dialog").op_id(), "design.hole");
    assert_eq!(app.wb().active_field(), Some("face"));
    // Premier clic : la face supérieure ; les suivants placent les trous.
    let mesh = app.wb().bodies()[0].mesh.clone();
    let top = mesh.face_index("Plate/end").expect("top");
    let spots: Vec<Vec3> = (0..30)
        .map(|i| Vec3::new(8.0 + (i % 6) as f64 * 9.0, 6.0 + (i / 6) as f64 * 6.0, 8.0))
        .collect();
    let at = app.find_spot(&spots, Element::Face(top)).expect("top face");
    app.click(at);
    assert_eq!(app.wb().active_field(), Some("positions"));
    let mut placed = 0;
    for p in [Vec3::new(15.0, 30.0, 8.0), Vec3::new(45.0, 30.0, 8.0)] {
        if let Some(at) = app.find_spot(&[p], Element::Face(top)) {
            app.click(at);
            placed += 1;
        }
    }
    assert!(placed >= 1);
    app.shell
        .update_dialog(&json!({"size": "M5", "extent": "through_all"}), true);
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("dialog");
    let params = d.params_json().expect("params");
    assert_eq!(params["face"], "Plate/end", "{params}");
    assert_eq!(params["target"], "Plate");
    let positions = params["positions"].as_array().expect("positions").clone();
    assert_eq!(positions.len(), placed);
    // Repère canonique de la face XY : u = X, v = Y.
    assert!(
        (positions[0][1].as_f64().expect("v") - 30.0).abs() < 0.5,
        "{positions:?}"
    );
    assert!(d.preview_document().is_some(), "{:?}", d.preview_error());
    assert_eq!(app.wb().ghosts().len(), 1, "ghost of the drilled plate");
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    assert_eq!(app.wb().bodies()[0].tip_name, "Hole1");
}

/// Centre of the row `name` of the construction tree (as laid out at the last frame).
fn row_center(app: &App, name: &str) -> Pos2 {
    let id = app.shell.host().doc().by_name(name).expect("row").id;
    app.wb()
        .tree()
        .row_rects
        .iter()
        .find(|(i, _)| *i == id)
        .map(|(_, r)| r.center())
        .expect("row shown")
}

#[test]
fn tree_rows_are_reordered_by_drag_and_drop() {
    let mut h = plate_host();
    h.execute(
        "sketch.create",
        json!({"name": "Libre"}),
        ExecOptions::default(),
    )
    .expect("sketch");
    let mut app = App::new(h);
    let names = |app: &App| -> Vec<String> {
        feature_rows(app.shell.host().doc())
            .into_iter()
            .map(|r| r.name)
            .collect()
    };
    assert_eq!(names(&app), ["Plate_sketch", "Plate", "Libre"]);
    let undo = app.shell.host().doc().undo_labels().len();
    // « Libre » glissée tout en haut : core.object.move, une étape d'annulation.
    let from = row_center(&app, "Libre");
    let to = row_center(&app, "Plate_sketch") - vec2(0.0, ROW_H * 0.4);
    app.drag(from, to);
    assert_eq!(
        names(&app),
        ["Libre", "Plate_sketch", "Plate"],
        "{:?}",
        toast_texts(&app)
    );
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo + 1);
    // « Plate » au-dessus de son esquisse : refus du cœur, affiché.
    let from = row_center(&app, "Plate");
    let to = row_center(&app, "Plate_sketch") - vec2(0.0, ROW_H * 0.4);
    app.drag(from, to);
    assert_eq!(names(&app), ["Libre", "Plate_sketch", "Plate"]);
    assert!(
        toast_texts(&app).iter().any(|t| t.contains("Plate_sketch")),
        "{:?}",
        toast_texts(&app)
    );
}

#[test]
fn delete_key_and_rename_from_the_tree() {
    let mut app = App::new(crate::model::tests_support::plate_with_fillet());
    // Suppr sur la fonction sélectionnée : boîte d'impact (E-50), rien n'est touché.
    app.click(row_center(&app, "Fillet1"));
    app.frame(vec![key(egui::Key::Delete, Modifiers::NONE)]);
    app.frame(Vec::new());
    let d = app.wb().remove_dialog().expect("impact dialog");
    assert_eq!(d.target.features, ["Fillet1"]);
    assert!(app.shell.host().doc().by_name("Fillet1").is_some());
    // Entrée : « Supprimer et reconstruire », une étape d'annulation.
    let undo = app.shell.host().doc().undo_labels().len();
    app.frame(vec![key(egui::Key::Enter, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert!(
        app.wb().remove_dialog().is_none(),
        "{:?}",
        toast_texts(&app)
    );
    assert!(app.shell.host().doc().by_name("Fillet1").is_none());
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo + 1);
    assert_eq!(app.wb().bodies()[0].tip_name, "Plate");
    // Une fonction dont d'autres dépendent : l'impact les liste ; Échap annule.
    app.click(row_center(&app, "Plate_sketch"));
    app.frame(vec![key(egui::Key::Delete, Modifiers::NONE)]);
    app.frame(Vec::new());
    let d = app.wb().remove_dialog().expect("impact dialog");
    let impacts = d.report("rebuild").expect("impact")["impacts"].clone();
    assert!(
        impacts
            .as_array()
            .is_some_and(|l| l.iter().any(|i| i["name"] == "Plate")),
        "{impacts}"
    );
    assert!(d.cascade_extra().contains(&"Plate".to_string()));
    app.frame(vec![key(egui::Key::Escape, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert!(app.wb().remove_dialog().is_none());
    assert!(app.shell.host().doc().by_name("Plate_sketch").is_some());
    app.shell
        .request(gustave_shell::ShellRequest::Select(Default::default()));
    app.frame(Vec::new());

    // Renommer en place (F2 / menu) : taper puis Entrée.
    let plate = app.shell.host().doc().by_name("Plate").expect("plate").id;
    app.shell.workbench_mut().tree_mut().start_rename(plate, "");
    app.frame(Vec::new());
    app.frame(vec![Event::Text("Socle".into())]);
    app.frame(vec![Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    app.frame(Vec::new());
    assert_eq!(
        app.shell
            .host()
            .doc()
            .get(plate)
            .map(|o| o.name.clone())
            .as_deref(),
        Some("Socle"),
        "{:?}",
        toast_texts(&app)
    );
}

#[test]
fn parameter_table_edits_are_single_undo_steps() {
    let mut app = App::new(crate::demo::demo_host());
    app.shell.workbench_mut().show_parameters(true);
    app.frame(Vec::new());
    let undo = app.shell.host().doc().undo_labels().len();
    let edit = crate::params_panel::ParamEdit::Set {
        name: "largeur".into(),
        value: "100 mm".into(),
        unit: Some("mm".into()),
    };
    let (op, params) = edit.request();
    app.shell.request(gustave_shell::ShellRequest::Execute {
        op: op.into(),
        params,
    });
    app.frame(Vec::new());
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo + 1);
    let list = crate::model::part_views(app.shell.host().views())
        .and_then(|v| v.parameters.clone())
        .expect("core.parameter.list computed by the worker");
    let e = crate::params_panel::param_entries(app.shell.host().doc(), Some(&list));
    let hauteur = e.iter().find(|p| p.name == "hauteur").expect("hauteur");
    assert!(hauteur.value.contains("50"), "{}", hauteur.value);
    // « Utilisé par » vient du cœur, à la propriété près, en langage métier.
    let largeur = e.iter().find(|p| p.name == "largeur").expect("largeur");
    let cote = gustave_widgets::Msg::ParamUserDimension.fmt(&[&"Profil", &""]);
    assert!(
        largeur
            .users
            .iter()
            .any(|u| u.label.starts_with(cote.as_str())),
        "{:?}",
        largeur.users
    );
    // Renommer : core.parameter.rename, une étape, l'expression de « hauteur » suit.
    let undo = app.shell.host().doc().undo_labels().len();
    let (op, params) = crate::params_panel::ParamEdit::Rename {
        from: "largeur".into(),
        to: "L".into(),
    }
    .request();
    app.shell.request(gustave_shell::ShellRequest::Execute {
        op: op.into(),
        params,
    });
    app.frame(Vec::new());
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo + 1);
    let e = crate::params_panel::param_entries(app.shell.host().doc(), None);
    let hauteur = e.iter().find(|p| p.name == "hauteur").expect("hauteur");
    assert_eq!(hauteur.expression, "L / 2");
    // La plaque suit.
    app.frame(Vec::new());
    let b = app.wb().bodies()[0].mesh.bounds();
    assert!(
        (b.max.x - b.min.x - 100.0).abs() < 1e-3,
        "{b:?} {:?}",
        app.wb()
            .bodies()
            .iter()
            .map(|b| b.tip_name.clone())
            .collect::<Vec<_>>()
    );
}

/// Opens the dialog of `op` (tool bar entry), merges `params`, previews and applies it;
/// returns the dialog's last preview error, if any.
fn run_dialog(app: &mut App, op: &str, params: serde_json::Value) {
    app.shell.run_entry(&app.ctx.clone(), op);
    app.frame(Vec::new());
    assert_eq!(app.shell.dialog().expect("dialog").op_id(), op);
    app.shell.update_dialog(&params, true);
    app.frame(Vec::new());
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("dialog");
    assert!(
        d.preview_document().is_some(),
        "{op}: {:?} {:?}",
        d.preview_error(),
        d.params_json()
    );
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{op}: {:?}", toast_texts(app));
}

#[test]
fn dedicated_dialogs_create_datums_shell_pattern_and_mirror() {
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
    ] {
        h.execute(op, p, ExecOptions::default()).expect(op);
    }
    let mut app = App::new(h);
    // Plan décalé de la face supérieure, choisie par un clic dans la vue 3D.
    app.shell.run_entry(&app.ctx.clone(), "design.plane");
    app.frame(Vec::new());
    assert_eq!(app.wb().active_field(), Some("base"));
    let mesh = app.wb().bodies()[0].mesh.clone();
    let top = mesh.face_index("Box/end").expect("top");
    let spots: Vec<Vec3> = (0..30)
        .map(|i| Vec3::new(8.0 + (i % 6) as f64 * 9.0, 6.0 + (i / 6) as f64 * 6.0, 20.0))
        .collect();
    let at = app.find_spot(&spots, Element::Face(top)).expect("top face");
    app.click(at);
    app.shell.update_dialog(&json!({"distance": "12 mm"}), true);
    app.frame(Vec::new());
    let params = app
        .shell
        .dialog()
        .expect("d")
        .params_json()
        .expect("params");
    assert_eq!(params["face"], "Box/end", "{params}");
    assert_eq!(params["body"], "Box");
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let d = app.wb().datums().to_vec();
    assert_eq!(d.len(), 1);
    let crate::datums::DatumShape::Plane(f) = d[0].shape else {
        panic!("plane")
    };
    assert!((f.origin.z - 32.0).abs() < 1e-6, "{f:?}");

    // Coque ouverte sur la face supérieure, répétition et symétrie de la plaque.
    run_dialog(
        &mut app,
        "design.shell",
        json!({"faces": ["Box/end"], "thickness": "2 mm", "target": "Box"}),
    );
    assert_eq!(app.wb().bodies()[0].tip_name, "Shell1");
    run_dialog(
        &mut app,
        "design.pattern",
        json!({"pattern": "linear", "direction": "X", "count": 2, "spacing": "70 mm"}),
    );
    run_dialog(&mut app, "design.mirror", json!({"plane": "YZ"}));
    let b = app.wb().bodies()[0].mesh.bounds();
    assert!(b.min.x < -100.0 && b.max.x > 120.0, "{b:?}");
    // Les changements de l'aperçu nomment les objets (pas d'identifiants bruts).
    app.shell.run_entry(&app.ctx.clone(), "design.extrude");
    app.frame(Vec::new());
    assert_eq!(app.shell.dialog().expect("d").op_id(), "design.extrude");
}

/// Host with a shaft Ø12 × 25 (`Shaft`) along Z.
fn shaft_host() -> DocumentHost {
    let mut h = crate::demo::new_host(gustave_document::Document::new("t"));
    for (op, p) in [
        ("sketch.create", json!({"name": "S"})),
        (
            "sketch.add_circle",
            json!({"sketch": "S", "center": [0, 0], "radius": 6}),
        ),
        (
            "design.extrude",
            json!({"name": "Shaft", "profile": "S", "distance": "25 mm"}),
        ),
    ] {
        h.execute(op, p, ExecOptions::default()).expect(op);
    }
    h
}

#[test]
fn thread_dialog_measures_the_face_and_threads_the_shaft() {
    let mut app = App::new(shaft_host());
    app.shell.run_entry(&app.ctx.clone(), "design.thread");
    app.frame(Vec::new());
    assert_eq!(app.shell.dialog().expect("dialog").op_id(), "design.thread");
    assert_eq!(app.wb().active_field(), Some("face"));
    // Clic sur la face cylindrique : face et corps cible, mesure Ø12 extérieur.
    let mesh = app.wb().bodies()[0].mesh.clone();
    let side = (0..256)
        .find(|&f| mesh.face_name(f).contains("side"))
        .expect("side");
    let spots: Vec<Vec3> = (0..24)
        .map(|i| {
            let a = f64::from(i) * std::f64::consts::TAU / 24.0;
            Vec3::new(6.0 * a.cos(), 6.0 * a.sin(), 12.5)
        })
        .collect();
    let at = app
        .find_spot(&spots, Element::Face(side))
        .expect("side face");
    app.click(at);
    app.frame(Vec::new());
    let params = app
        .shell
        .dialog()
        .expect("d")
        .params_json()
        .expect("params");
    assert!(
        params["face"].as_str().is_some_and(|f| f.contains("side")),
        "{params}"
    );
    assert_eq!(params["target"], "Shaft");
    let m = app
        .wb()
        .thread_face_measure()
        .expect("measured")
        .clone()
        .expect("round");
    assert!((m.diameter_mm - 12.0).abs() < 0.05 && !m.internal, "{m:?}");
    // Filtre des désignations : M12 convient, M10 et les taraudages non.
    assert!(crate::dialogs::row_fits("M12x1.75", &m));
    assert!(!crate::dialogs::row_fits("M10x1.5", &m));
    assert!(!crate::dialogs::row_fits("Rc 1/4", &m));
    // Aperçu puis application : une seule étape d'annulation.
    app.shell.update_dialog(
        &json!({"designation": "M12x1.75", "representation": "modeled"}),
        true,
    );
    app.frame(Vec::new());
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("dialog");
    assert!(d.preview_document().is_some(), "{:?}", d.preview_error());
    let undo_before = app.shell.host().doc().undo_labels().len();
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    assert_eq!(app.wb().bodies()[0].tip_name, "Thread1");
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo_before + 1);
    // Les faces modélisées portent leur rôle (infobulle, sélection).
    let faces = crate::model::thread_faces(app.shell.host().doc());
    let flank = faces
        .keys()
        .find(|f| f.contains("flank"))
        .expect("flank face");
    let label = crate::model::face_role_label(flank, &faces).expect("role");
    assert!(label.contains("M12x1.75"), "{label}");
}

#[test]
fn hidden_bodies_are_saved_and_left_out_of_the_view() {
    let mut app = App::new(shaft_host());
    let shaft = app.shell.host().doc().by_name("Shaft").expect("shaft").id;
    let doc = app.shell.host().doc().clone();
    app.shell.workbench_mut().toggle_hidden(&doc, shaft);
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(poncelet_core::is_hidden(
        app.shell.host().doc().get(shaft).expect("shaft")
    ));
    assert!(app.wb().hidden().contains(&shaft));
    let labels = app.shell.host().doc().undo_labels();
    assert!(
        labels.last().is_some_and(|l| l.contains("Shaft")),
        "{labels:?}"
    );
    // Second basculement : visible de nouveau.
    let doc = app.shell.host().doc().clone();
    app.shell.workbench_mut().toggle_hidden(&doc, shaft);
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(!app.wb().hidden().contains(&shaft));
}

#[test]
fn assembly_occurrences_are_shown_and_dragged_within_their_freedom() {
    use poncelet_core::kernel_api::gustave_math::Point3;
    let dir = std::env::temp_dir().join(format!("poncelet-asm-session-{}", std::process::id()));
    let mut app = App::new(crate::demo::assembly_host(&dir).expect("demo assembly"));
    // Corps placés des occurrences, nommés `<occurrence>/<corps>`.
    let names: Vec<String> = app.wb().bodies().iter().map(|b| b.name.clone()).collect();
    assert_eq!(names, ["Support1/Plaque", "Axe1/Axe", "Support2/Plaque"]);
    let rows = feature_rows(app.shell.host().doc());
    for m in ["Coaxiale1", "Appui1", "Pivot1"] {
        assert!(
            rows.iter()
                .any(|r| r.name == m && r.kind == "design.mate" && r.state == RowState::Ok),
            "{rows:?}"
        );
    }
    // État et interférences calculés par le worker.
    let a = crate::model::part_views(app.shell.host().views())
        .and_then(|v| v.assembly.clone())
        .expect("assembly view");
    assert_eq!(a.status.dof, 3, "{:?}", a.status);
    assert_eq!(a.interferences.len(), 1);
    assert_eq!(
        (a.interferences[0].a.as_str(), a.interferences[0].b.as_str()),
        ("Axe1", "Support2")
    );
    assert_eq!(a.meshes.len(), 1);
    assert!(a.summary().contains("Axe1"), "{}", a.summary());

    // Glisser le support libre : il tourne autour de son pivot (une étape d'annulation).
    app.shell.workbench_mut().set_move_mode(true);
    let doc = app.shell.host().doc();
    let s2 = doc.by_name("Support2").expect("occurrence");
    let before = s2.props.get("placement").cloned();
    let pose = poncelet_core::assembly::occurrence_pose(s2).expect("pose");
    let s1_before = doc
        .by_name("Support1")
        .and_then(|o| o.props.get("placement").cloned());
    let world = |x: f64, y: f64| {
        let p = pose.apply_point(Point3::new(x, y, 10.0));
        Vec3::new(p.x, p.y, p.z)
    };
    let mesh = app.wb().bodies()[2].mesh.clone();
    let top = mesh.face_index("Plaque/end").expect("top face");
    // Hors de l'aplomb de Support1 : Support2, dessiné en arêtes (il interfère avec
    // l'axe), laisse passer les clics vers la pièce du dessous (R-702).
    let spots: Vec<Vec3> = (0..24)
        .map(|i| world(62.0 + f64::from(i % 6) * 3.0, 31.0 + f64::from(i / 6) * 2.0))
        .collect();
    let from = app
        .find_spot(&spots, Element::Face(top))
        .expect("visible top face of Support2");
    let undo = app.shell.host().doc().undo_labels().len();
    let yaw = app.wb().view().camera.yaw;
    app.drag(from, from + vec2(-70.0, 90.0));
    assert_eq!(
        app.wb().view().camera.yaw,
        yaw,
        "the drag moved the occurrence, not the camera"
    );
    let doc = app.shell.host().doc();
    assert_eq!(doc.undo_labels().len(), undo + 1, "{:?}", toast_texts(&app));
    let s2 = doc.by_name("Support2").expect("occurrence");
    assert_ne!(s2.props.get("placement").cloned(), before);
    assert_eq!(
        doc.by_name("Support1")
            .and_then(|o| o.props.get("placement").cloned()),
        s1_before,
        "the fixed support does not move"
    );
    // Toujours sur son pivot : les liaisons restent satisfaites.
    let status = poncelet_core::assembly::assembly_status(doc);
    assert!(
        status
            .mates
            .iter()
            .all(|m| m.state == "ok" && m.residual_mm < 1e-6),
        "{:?}",
        status.mates
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sketch_suggestions_and_body_mass_reach_the_properties_panel() {
    let mut host = plate_host();
    // Esquisse tracée « à la main » : une ligne presque horizontale, non cotée.
    host.execute(
        "sketch.create",
        json!({"name": "Libre"}),
        ExecOptions::default(),
    )
    .expect("sketch");
    host.execute(
        "sketch.add_line",
        json!({"sketch": "Libre", "start": [0, 0], "end": [30, 0.2]}),
        ExecOptions::default(),
    )
    .expect("line");
    let mut app = App::new(host);
    // Masse de la plaque calculée par le worker (acier par défaut).
    let plate = app
        .wb()
        .bodies()
        .iter()
        .find(|b| b.name == "Plate")
        .and_then(|b| b.unit_mass)
        .expect("unit mass of the plate");
    let hole = std::f64::consts::PI * 9.0 * 8.0;
    assert!(
        (plate.volume - (60.0 * 40.0 * 8.0 - 4.0 * hole)).abs() < 0.02 * plate.volume,
        "{plate:?}"
    );
    let (grams, _) = crate::properties::scaled_mass(&plate, 7.85e-6);
    assert!(grams > 100.0 && grams < 160.0, "{grams}");

    let doc = app.shell.host().doc().clone();
    let libre = doc.by_name("Libre").expect("sketch");
    assert!(matches!(
        crate::properties::sketch_status(&doc, libre),
        gustave_canvas2d::ConstraintStatus::Under(4)
    ));
    let list = crate::properties::suggestions_of(&doc, libre.id);
    assert_eq!(list.iter().map(|s| s.removes).sum::<usize>(), 4, "{list:?}");
    // « Tout ajouter » : un core.batch, une seule étape d'annulation.
    let undo = doc.undo_labels().len();
    let steps: Vec<serde_json::Value> = list
        .iter()
        .map(|s| json!({"op": "sketch.add_constraint", "params": crate::properties::suggestion_params("Libre", s)}))
        .collect();
    app.shell.request(gustave_shell::ShellRequest::Execute {
        op: "core.batch".into(),
        params: json!({"steps": steps}),
    });
    app.frame(Vec::new());
    app.frame(Vec::new());
    let doc = app.shell.host().doc();
    assert_eq!(doc.undo_labels().len(), undo + 1);
    let libre = doc.by_name("Libre").expect("sketch");
    assert_eq!(
        crate::properties::sketch_status(doc, libre),
        gustave_canvas2d::ConstraintStatus::Fully
    );
    assert!(crate::properties::suggestions_of(doc, libre.id).is_empty());

    // Matériau changé : la masse suit (même masse unitaire, densité de l'aluminium).
    app.shell.request(gustave_shell::ShellRequest::Execute {
        op: "design.material.set".into(),
        params: json!({"body": "Plate", "material": "aluminium-6061"}),
    });
    app.frame(Vec::new());
    app.frame(Vec::new());
    let tip = app
        .wb()
        .bodies()
        .iter()
        .find(|b| b.name == "Plate")
        .expect("plate")
        .tip;
    let out = app.shell.host().doc().outputs(tip).expect("outputs");
    assert!(
        matches!(out.get("material"), Some(gustave_document::Value::Text(t)) if t == "aluminium-6061")
    );
}

fn press(app: &mut App, key: egui::Key) {
    app.frame(vec![Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    app.frame(Vec::new());
}

#[test]
fn sketch_mode_deletes_entities_not_the_sketch_and_finishes_from_the_keyboard() {
    let mut host = plate_host();
    host.execute(
        "sketch.create",
        json!({"name": "Croquis"}),
        ExecOptions::default(),
    )
    .expect("sketch");
    let r = host
        .execute(
            "sketch.draw",
            json!({"sketch": "Croquis", "shape": {"rectangle": {"corner": [0, 0], "opposite": [30, 20]}}}),
            ExecOptions::default(),
        )
        .expect("draw")
        .result;
    let line = r["entities"][0].as_u64().expect("line") as u32;
    let mut app = App::new(host);
    let id = app
        .shell
        .host()
        .doc()
        .by_name("Croquis")
        .expect("sketch")
        .id;
    app.shell.request(gustave_shell::ShellRequest::Select(
        gustave_shell::Selection {
            object: Some(id.to_string()),
            entity: Some(line),
        },
    ));
    app.frame(Vec::new());
    // Outil Ligne (barre contextuelle), mode esquisse ; Échap : retour à la sélection,
    // toujours en esquisse.
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.line");
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(app.wb().in_sketch());
    press(&mut app, egui::Key::Escape);
    assert!(app.wb().in_sketch());
    // Suppr : la ligne sélectionnée est supprimée (une étape), pas l'esquisse.
    let undo = app.shell.host().doc().undo_labels().len();
    press(&mut app, egui::Key::Delete);
    let doc = app.shell.host().doc();
    assert!(doc.by_name("Croquis").is_some(), "the sketch is kept");
    assert_eq!(doc.undo_labels().len(), undo + 1, "{:?}", doc.undo_labels());
    let s = gustave_sketch_tools::sketch_of(doc, "Croquis").expect("sketch");
    assert!(s.entity(gustave_sketch::EntityId(line)).is_none());
    // Échap sans rien en cours : l'esquisse reste ouverte (lot H1, R-1502).
    press(&mut app, egui::Key::Escape);
    assert!(app.wb().in_sketch());
}

// ------------------------------------------------------------------ ergonomie (doc 17)

fn key(k: egui::Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn toolbar_follows_the_context_and_finish_sketch_returns_to_the_part() {
    use gustave_shell::Workbench;
    let mut app = App::new(plate_host());
    assert_eq!(app.wb().toolbar_context(), Some("part"));
    // Pièce : « E » ouvre l'extrusion (raccourci de la barre contextuelle).
    app.frame(vec![key(egui::Key::E, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert_eq!(app.shell.open_operation(), Some("design.extrude"));
    app.frame(vec![key(egui::Key::Escape, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert_eq!(app.shell.open_operation(), None, "Esc cancels the dialog");
    // Un outil de tracé fait entrer dans l'esquisse sélectionnée (R-013 : il faut une
    // esquisse ciblée) : la barre change de contexte.
    let sketch = app
        .shell
        .host()
        .doc()
        .objects()
        .find(|o| o.kind == "sketch.sketch")
        .map(|o| o.name.clone())
        .expect("sketch");
    app.shell.select_by_name(&sketch);
    app.frame(Vec::new());
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.line");
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(app.wb().toolbar_context(), Some("sketch"));
    assert_eq!(app.wb().mode(), crate::workbench::Mode::Sketch);
    // Esquisse : « E » n'est plus l'extrusion (raccourci hors contexte ignoré).
    app.frame(vec![key(egui::Key::E, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert_eq!(app.shell.open_operation(), None);
    // « Terminer l'esquisse » (Ctrl+Entrée, bouton mis en avant) : retour à la pièce.
    app.frame(vec![key(egui::Key::Enter, Modifiers::COMMAND)]);
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(app.wb().toolbar_context(), Some("part"));
    assert_eq!(app.shell.active_tool(), None);
    // Le mode esquisse (chantier B) peut envoyer la même commande.
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.line");
    app.frame(Vec::new());
    app.shell.request(gustave_shell::ShellRequest::Command(
        crate::workbench::FINISH_SKETCH,
    ));
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(app.wb().toolbar_context(), Some("part"));
}

#[test]
fn box_selection_window_and_crossing_in_3d() {
    let mut app = App::new(plate_host());
    let rect = app.wb().view().last_rect().expect("rect");
    // Fenêtre (gauche → droite) autour de toute la vue : toutes les faces y sont.
    app.shell
        .workbench_mut()
        .set_filter(crate::workbench::SelFilter::Faces);
    app.frame(Vec::new());
    app.drag(
        rect.left_top() + vec2(20.0, 90.0),
        rect.right_bottom() - vec2(20.0, 40.0),
    );
    let all = app.wb().picks().len();
    assert!(all >= 6, "window around the plate: {all} faces");
    assert!(
        app.wb().picks().iter().all(|p| p.kind == PickedKind::Face),
        "filter: faces only"
    );
    // Petit rectangle au centre de la plaque : la fenêtre ne prend rien d'entier, la
    // capture (droite → gauche) prend ce qu'il touche (la face du dessus au moins).
    let c = app.screen_of(Vec3::new(30.0, 20.0, 8.0));
    let (a, b) = (c - vec2(12.0, 8.0), c + vec2(12.0, 8.0));
    app.drag(a, b);
    let window = app.wb().picks().len();
    app.drag(b, a);
    let crossing = app.wb().picks().to_vec();
    assert!(
        crossing.len() > window,
        "crossing {} > window {window}",
        crossing.len()
    );
    assert!(
        crossing.iter().any(|p| p.name == "Plate/end"),
        "{crossing:?}"
    );
    // Maj : le rectangle ajoute à la sélection.
    app.modifiers = Modifiers::SHIFT;
    app.drag(
        rect.left_top() + vec2(20.0, 90.0),
        rect.right_bottom() - vec2(20.0, 40.0),
    );
    app.modifiers = Modifiers::NONE;
    assert_eq!(app.wb().picks().len(), all);
    // Filtre « Arêtes » : la capture ne prend que des arêtes.
    app.shell
        .workbench_mut()
        .set_filter(crate::workbench::SelFilter::Edges);
    app.frame(Vec::new());
    app.drag(
        rect.right_bottom() - vec2(20.0, 40.0),
        rect.left_top() + vec2(20.0, 90.0),
    );
    assert!(!app.wb().picks().is_empty());
    assert!(app.wb().picks().iter().all(|p| p.kind == PickedKind::Edge));
    // Clic dans le vide : tout est désélectionné.
    app.click(rect.left_top() + vec2(30.0, rect.height() - 60.0));
    assert!(app.wb().picks().is_empty());
}

#[test]
fn fillet_on_a_box_selection_previews_on_every_field_change() {
    let mut app = App::new(plate_host());
    let rect = app.wb().view().last_rect().expect("rect");
    app.shell
        .workbench_mut()
        .set_filter(crate::workbench::SelFilter::Edges);
    app.frame(Vec::new());
    // Arêtes prises par une capture au coin de la plaque.
    let corner = app.screen_of(Vec3::new(60.0, 0.0, 4.0));
    app.drag(corner + vec2(14.0, 14.0), corner - vec2(14.0, 14.0));
    let edges = app.wb().picks().len();
    assert!(edges >= 1, "edges under the crossing box");
    let _ = rect;
    // Le congé reprend toutes les arêtes sélectionnées (F = Tout voir depuis R-503).
    app.shell.trigger_action(&app.ctx.clone(), "design.fillet");
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("fillet dialog");
    assert_eq!(d.op_id(), "design.fillet");
    assert_eq!(
        d.draft_params()["edges"].as_array().map(Vec::len),
        Some(edges)
    );
    // Chaque modification d'un champ relance l'aperçu (pas de bouton « Aperçu »).
    app.shell.update_dialog(&json!({"radius": "1 mm"}), false);
    app.frame(Vec::new());
    app.frame(Vec::new());
    let first = app
        .shell
        .dialog()
        .and_then(|d| d.preview_arc().cloned())
        .expect("preview after the first value");
    app.shell.update_dialog(&json!({"radius": "1.5 mm"}), false);
    app.frame(Vec::new());
    app.frame(Vec::new());
    let second = app
        .shell
        .dialog()
        .and_then(|d| d.preview_arc().cloned())
        .expect("preview after the second value");
    assert!(
        !std::sync::Arc::ptr_eq(&first, &second),
        "a new dry run for the new radius"
    );
    assert!(app.shell.host().doc().by_name("Fillet1").is_none());
    // Entrée valide : une opération, une étape d'annulation.
    let undo = app.shell.host().doc().undo_labels().len();
    app.frame(vec![key(egui::Key::Enter, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo + 1);
    assert!(app.shell.host().doc().by_name("Fillet1").is_some());
}

#[test]
fn value_fields_bind_and_create_parameters() {
    let mut h = plate_host();
    h.execute(
        "core.parameter.set",
        json!({"name": "rayon", "value": "2 mm"}),
        ExecOptions::default(),
    )
    .expect("param");
    let edges = vertical_edges(&mut h);
    let mut app = App::new(h);
    // Champ lié à un paramètre : l'aperçu l'évalue, la fonction garde l'expression.
    app.shell.run_entry(&app.ctx.clone(), "design.fillet");
    app.frame(Vec::new());
    app.shell.update_dialog(
        &json!({"target": "Plate", "edges": [edges[0]], "radius": "rayon"}),
        false,
    );
    app.frame(Vec::new());
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("dialog");
    assert!(d.preview_document().is_some(), "{:?}", d.preview_error());
    app.shell.apply_dialog();
    app.frame(Vec::new());
    let f = app.shell.host().doc().by_name("Fillet1").expect("fillet");
    assert_eq!(
        f.props.get("radius"),
        Some(&gustave_document::Value::Expr("rayon".into()))
    );
    // « Créer un paramètre depuis cette valeur » : le paramètre est créé (une étape), le
    // champ y est lié et l'aperçu suit.
    app.shell.run_entry(&app.ctx.clone(), "design.chamfer");
    app.frame(Vec::new());
    app.shell.update_dialog(
        &json!({"target": "Fillet1", "edges": [edges[1]], "distance": "1.5 mm"}),
        false,
    );
    app.frame(Vec::new());
    let undo = app.shell.host().doc().undo_labels().len();
    crate::dialogs::queue_creation(&app.ctx, "distance", "Distance1", "1.5 mm");
    app.shell
        .update_dialog(&json!({"distance": "Distance1"}), false);
    for _ in 0..4 {
        app.frame(Vec::new());
    }
    assert!(
        app.shell.host().doc().by_name("Distance1").is_some(),
        "{:?}",
        toast_texts(&app)
    );
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo + 1);
    let d = app.shell.dialog().expect("dialog");
    assert!(
        d.preview_document().is_some() && d.preview_error().is_none(),
        "{:?}",
        d.preview_error()
    );
}

#[test]
fn double_click_in_the_tree_edits_the_feature_with_its_dialog() {
    let mut app = App::new(crate::model::tests_support::plate_with_fillet());
    let at = row_center(&app, "Fillet1");
    app.frame(vec![Event::PointerMoved(at)]);
    for _ in 0..2 {
        app.button(at, true);
        app.button(at, false);
    }
    app.frame(Vec::new());
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("edit dialog");
    assert_eq!(d.op_id(), "design.fillet");
    assert_eq!(d.edited(), Some("Fillet1"));
    let params = d.draft_params();
    assert_eq!(params["radius"], "3 mm", "{params}");
    assert_eq!(params["edges"].as_array().map(Vec::len), Some(4));
    // Nouveau rayon : aperçu, puis Valider → une seule étape d'annulation.
    app.shell.update_dialog(&json!({"radius": "5 mm"}), false);
    app.frame(Vec::new());
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("edit dialog");
    assert!(d.preview_document().is_some(), "{:?}", d.preview_error());
    assert!(app.wb().ghosts().len() == 1, "ghost of the edited fillet");
    let undo = app.shell.host().doc().undo_labels().len();
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo + 1);
    let f = app.shell.host().doc().by_name("Fillet1").expect("fillet");
    assert_eq!(
        f.props.get("radius"),
        Some(&gustave_document::Value::Expr("5 mm".into()))
    );
    // Annuler (Ctrl+Z) rend le rayon d'origine d'un coup.
    app.frame(vec![key(egui::Key::Z, Modifiers::COMMAND)]);
    app.frame(Vec::new());
    let f = app.shell.host().doc().by_name("Fillet1").expect("fillet");
    assert_ne!(
        f.props.get("radius"),
        Some(&gustave_document::Value::Expr("5 mm".into()))
    );
}

/// Last sketch of the document and its support (`design.sketch.support`).
fn last_sketch(app: &mut App) -> (String, serde_json::Value) {
    let name = app
        .shell
        .host()
        .doc()
        .objects()
        .filter(|o| o.kind == "sketch.sketch")
        .last()
        .map(|o| o.name.clone())
        .expect("sketch");
    app.shell.wait_idle();
    let info = sketch_support_of(&app.shell, &name);
    (name, info)
}

fn sketch_support_of(shell: &Shell<PonceletWorkbench>, name: &str) -> serde_json::Value {
    let mut s = poncelet_core::session(shell.host().doc().clone(), "test");
    poncelet_core::registry()
        .execute(
            &mut s,
            "design.sketch.support",
            json!({"sketch": name}),
            ExecOptions::default(),
        )
        .expect("support")
        .result
}

/// Screen position of a point of the top face (`Plate/end`, z = 8) of the plate.
fn top_face_spot(app: &App) -> Pos2 {
    let mesh = app.wb().bodies()[0].mesh.clone();
    let top = mesh.face_index("Plate/end").expect("top");
    let spots: Vec<Vec3> = (0..30)
        .map(|i| Vec3::new(8.0 + (i % 6) as f64 * 9.0, 6.0 + (i / 6) as f64 * 6.0, 8.0))
        .collect();
    app.find_spot(&spots, Element::Face(top)).expect("top face")
}

#[test]
fn new_sketch_on_a_picked_face_or_after_choosing_the_support() {
    use crate::workbench::SupportChoice;
    let mut app = App::new(plate_host());
    // Rien de sélectionné : « Esquisse » (S) attend le support (E-10).
    app.frame(vec![key(egui::Key::S, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert_eq!(app.wb().support_choice(), Some(&SupportChoice::New));
    // Clic sur la face supérieure : esquisse créée dessus (une étape), mode esquisse.
    let undo = app.shell.host().doc().undo_labels().len();
    let at = top_face_spot(&app);
    app.click(at);
    assert!(app.wb().in_sketch(), "{:?}", toast_texts(&app));
    assert_eq!(app.wb().support_choice(), None);
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo + 1);
    let (first, info) = last_sketch(&mut app);
    assert_eq!(info["kind"], "face", "{info}");
    assert_eq!(info["support"], "Plate/end", "{info}");
    // Terminer (Ctrl+Entrée) ; face déjà sélectionnée : S crée l'esquisse directement.
    app.frame(vec![key(egui::Key::Enter, Modifiers::COMMAND)]);
    app.frame(Vec::new());
    assert!(!app.wb().in_sketch());
    let at = top_face_spot(&app);
    app.click(at);
    assert_eq!(app.wb().picks().len(), 1);
    app.frame(vec![key(egui::Key::S, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert!(app.wb().in_sketch());
    let (second, info) = last_sketch(&mut app);
    assert_ne!(first, second);
    assert_eq!(info["support"], "Plate/end", "{info}");
    // « Changer le support » : la vue attend le nouveau support ; Échap annule.
    app.frame(vec![key(egui::Key::Enter, Modifiers::COMMAND)]);
    app.frame(Vec::new());
    app.shell.workbench_mut().change_support(&second);
    app.frame(Vec::new());
    assert_eq!(
        app.wb().support_choice(),
        Some(&SupportChoice::Place(second.clone()))
    );
    app.frame(vec![key(egui::Key::Escape, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert_eq!(app.wb().support_choice(), None);
}

/// Plate with a sketch `Trous` on its top face holding two isolated points.
fn plate_with_hole_points() -> DocumentHost {
    let mut h = plate_host();
    h.execute(
        "design.sketch.create",
        json!({"name": "Trous", "face": "Plate/end", "body": "Plate"}),
        ExecOptions::default(),
    )
    .expect("sketch");
    for at in [[20.0, 20.0], [40.0, 20.0]] {
        h.execute(
            "sketch.draw",
            json!({"sketch": "Trous", "shape": {"point": {"at": at}}}),
            ExecOptions::default(),
        )
        .expect("point");
    }
    h
}

#[test]
fn hole_on_sketch_points_clicked_in_the_view() {
    let mut app = App::new(plate_with_hole_points());
    let doc = app.shell.host().doc().clone();
    let sketch = doc.by_name("Trous").expect("sketch").id;
    let points = poncelet_core::sketch_points(&doc, sketch).expect("points");
    assert_eq!(points.len(), 2);
    app.shell.run_entry(&app.ctx.clone(), "design.hole");
    app.frame(Vec::new());
    assert_eq!(app.wb().active_field(), Some("face"));
    // Clic sur un point d'esquisse (E-15) : la face vient du support de l'esquisse, les
    // clics suivants ajoutent des points.
    for (i, p) in points.iter().enumerate() {
        let at = app.screen_of(Vec3::new(p.position[0], p.position[1], p.position[2]));
        app.click(at);
        let params = app
            .shell
            .dialog()
            .expect("dialog")
            .params_json()
            .expect("params");
        assert_eq!(
            params["points"].as_array().map(Vec::len),
            Some(i + 1),
            "{params}"
        );
        assert_eq!(params["face"], "Plate/end", "{params}");
        assert_eq!(params["target"], "Plate", "{params}");
        assert_eq!(app.wb().active_field(), Some("points"));
    }
    app.shell.update_dialog(
        &json!({"hole_type": "tapped", "size": "M6", "depth": "10 mm"}),
        true,
    );
    app.frame(Vec::new());
    let undo = app.shell.host().doc().undo_labels().len();
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    assert_eq!(app.wb().bodies()[0].tip_name, "Hole1");
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo + 1);
    let hole = app
        .shell
        .host()
        .doc()
        .by_name("Hole1")
        .expect("hole")
        .clone();
    assert_eq!(
        hole.props.get("sketch"),
        Some(&gustave_document::Value::Ref(sketch))
    );
}

#[test]
fn readable_names_of_picked_elements() {
    use crate::model::{readable_element, readable_list};
    use gustave_widgets::Msg;
    let end = readable_element("Plate/end");
    assert_eq!(end, Msg::FaceOf.fmt(&[&Msg::FaceEnd.text(), &"Plate"]));
    let edge = readable_element("Plate/end & Plate/side[1:3]");
    assert!(edge.contains("Plate") && !edge.contains('['), "{edge}");
    // Numérotation affichée depuis 1 (R-317) : P3 est le 4e point.
    assert!(readable_element("Trous/P3").contains('4'));
    assert_eq!(readable_element("Plan1"), "Plan1");
    let four: Vec<(bool, String, String)> = (0..4)
        .map(|i| {
            (
                true,
                "Plate".to_string(),
                format!("Plate/end & Plate/side[1:{i}]"),
            )
        })
        .collect();
    assert_eq!(readable_list(&four), Msg::EdgesOf.fmt(&[&4, &"Plate"]));
}

// ------------------------------------------------------------------ premier utilisateur

/// Sketch coordinates of the model point `p` in the frame of the sketch `name`.
fn sketch_uv(app: &App, name: &str, p: [f64; 3]) -> (f64, f64) {
    let doc = app.shell.host().doc();
    let id = doc.by_name(name).expect("sketch").id;
    let f = poncelet_core::sketch_frame(doc, id).expect("frame");
    let d = [p[0] - f.origin.x, p[1] - f.origin.y, p[2] - f.origin.z];
    (
        d[0] * f.x.x + d[1] * f.x.y + d[2] * f.x.z,
        d[0] * f.y.x + d[1] * f.y.y + d[2] * f.y.z,
    )
}

/// Revue « premier utilisateur » (doc 17) : plaque 80 × 50 cotée par saisie dynamique,
/// extrusion, esquisse sur la face supérieure (deux cercles à `entraxe`), perçage taraudé
/// sur les centres cliqués en 3D, congé sur des arêtes prises au rectangle, paramètre
/// modifié, cercle utilisé supprimé avec reconstruction. Chaque opération : une étape.
#[test]
fn first_user_session_from_an_empty_part() {
    let mut h = crate::demo::new_host(gustave_document::Document::new("premier"));
    h.execute(
        "core.parameter.set",
        json!({"name": "entraxe", "value": "40 mm"}),
        ExecOptions::default(),
    )
    .expect("parameter");
    let mut app = App::new(h);
    let steps = |app: &App| app.shell.host().doc().undo_labels().len();

    // 1. « Esquisse » (S) sans sélection : choix du support ; clic dans le plan XY.
    app.frame(vec![key(egui::Key::S, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert!(app.wb().support_choice().is_some());
    let at = app.screen_of(Vec3::new(20.0, -20.0, 0.0));
    app.click(at);
    assert!(app.wb().in_sketch(), "{:?}", toast_texts(&app));
    let (plate_sketch, info) = last_sketch(&mut app);
    assert_eq!(info["kind"], "base_plane", "{info}");

    // 2. Rectangle tapé : 80 Tab 50 Entrée (cotes pilotantes, une étape).
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.rectangle");
    app.frame(Vec::new());
    app.frame(Vec::new());
    let o = app.wb().sketch_editor().screen_of(0.0, 0.0);
    app.click(o);
    let to = app.wb().sketch_editor().screen_of(30.0, 15.0);
    app.frame(vec![Event::PointerMoved(to)]);
    app.frame(vec![Event::Text("80".into())]);
    app.frame(vec![key(egui::Key::Tab, Modifiers::NONE)]);
    app.frame(vec![Event::Text("50".into())]);
    let before = steps(&app);
    app.frame(vec![key(egui::Key::Enter, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert_eq!(
        steps(&app),
        before + 1,
        "{:?}",
        app.shell.host().doc().undo_labels()
    );
    let s = gustave_sketch_tools::sketch_of(app.shell.host().doc(), &plate_sketch).expect("s");
    let lines = s
        .entities()
        .filter(|(_, e)| {
            !e.is_external() && matches!(e.kind, gustave_sketch::EntityKind::Line { .. })
        })
        .count();
    assert_eq!(lines, 4, "a rectangle");

    // 3. Terminer (Ctrl+Entrée), extrusion de 10 mm (E, dialogue, Entrée).
    app.frame(vec![key(egui::Key::Escape, Modifiers::NONE)]);
    app.frame(vec![key(egui::Key::Enter, Modifiers::COMMAND)]);
    app.frame(Vec::new());
    assert!(!app.wb().in_sketch());
    app.frame(vec![key(egui::Key::E, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert_eq!(app.shell.open_operation(), Some("design.extrude"));
    // Le profil est pré-rempli par l'esquisse qu'on vient de terminer.
    let draft = app.shell.dialog().expect("dialog").draft_params();
    assert_eq!(draft["profile"], plate_sketch.as_str(), "{draft}");
    app.shell.update_dialog(&json!({"distance": "10 mm"}), true);
    app.frame(Vec::new());
    let before = steps(&app);
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    assert_eq!(steps(&app), before + 1);
    let body = app.wb().bodies()[0].clone();
    let top = body
        .mesh
        .face_names
        .iter()
        .position(|f| f.ends_with("/end"))
        .expect("top face") as u32;
    let top_name = body.mesh.face_name(top).to_string();

    // 4. Clic sur la face supérieure puis S : l'esquisse est créée dessus.
    let spots: Vec<Vec3> = (0..30)
        .map(|i| {
            Vec3::new(
                10.0 + (i % 6) as f64 * 12.0,
                8.0 + (i / 6) as f64 * 8.0,
                10.0,
            )
        })
        .collect();
    let at = app.find_spot(&spots, Element::Face(top)).expect("top face");
    app.click(at);
    app.frame(vec![key(egui::Key::S, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert!(app.wb().in_sketch());
    let (holes_sketch, info) = last_sketch(&mut app);
    assert_eq!(info["support"], top_name.as_str(), "{info}");

    // 5. Deux cercles (outil Cercle : centre puis rayon), entraxe coté par le paramètre.
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.circle");
    app.frame(Vec::new());
    app.frame(Vec::new());
    for x in [20.0, 60.0] {
        let (u, v) = sketch_uv(&app, &holes_sketch, [x, 25.0, 10.0]);
        let (ru, rv) = sketch_uv(&app, &holes_sketch, [x + 4.0, 25.0, 10.0]);
        let c = app.wb().sketch_editor().screen_of(u, v);
        app.click(c);
        let r = app.wb().sketch_editor().screen_of(ru, rv);
        app.click(r);
    }
    let doc = app.shell.host().doc().clone();
    let sk = doc.by_name(&holes_sketch).expect("sketch").id;
    let centers: Vec<poncelet_core::SketchPoint> = poncelet_core::sketch_points(&doc, sk)
        .expect("points")
        .into_iter()
        .filter(|p| p.roles.contains(&poncelet_core::PointRole::Center))
        .collect();
    assert_eq!(centers.len(), 2, "two circles");
    let before = steps(&app);
    app.shell.request(gustave_shell::ShellRequest::Execute {
        op: "sketch.dimension".into(),
        params: json!({"sketch": holes_sketch, "entities": [centers[0].id, centers[1].id],
                       "kind": "horizontal", "value": "entraxe"}),
    });
    app.frame(Vec::new());
    assert_eq!(steps(&app), before + 1, "{:?}", toast_texts(&app));
    app.frame(vec![key(egui::Key::Escape, Modifiers::NONE)]);
    app.frame(vec![key(egui::Key::Enter, Modifiers::COMMAND)]);
    app.frame(Vec::new());
    assert!(!app.wb().in_sketch());

    // 6. Perçage taraudé M6 sur les deux centres cliqués dans la vue 3D (E-15). Le
    // dialogue couvre la droite de la vue : panoramique (Maj + milieu) vers la gauche.
    let rect = app.wb().view().last_rect().expect("rect");
    app.modifiers = Modifiers::SHIFT;
    app.drag_with(
        PointerButton::Middle,
        rect.center(),
        rect.center() - vec2(200.0, 0.0),
    );
    app.modifiers = Modifiers::NONE;
    app.shell.run_entry(&app.ctx.clone(), "design.hole");
    app.frame(Vec::new());
    let doc = app.shell.host().doc().clone();
    let centers: Vec<poncelet_core::SketchPoint> = poncelet_core::sketch_points(&doc, sk)
        .expect("points")
        .into_iter()
        .filter(|p| p.roles.contains(&poncelet_core::PointRole::Center))
        .collect();
    for p in &centers {
        let at = app.screen_of(Vec3::new(p.position[0], p.position[1], p.position[2]));
        app.click(at);
    }
    app.shell.update_dialog(
        &json!({"hole_type": "tapped", "size": "M6", "depth": "8 mm"}),
        true,
    );
    app.frame(Vec::new());
    let params = app
        .shell
        .dialog()
        .expect("dialog")
        .params_json()
        .expect("params");
    assert_eq!(
        params["points"].as_array().map(Vec::len),
        Some(2),
        "{params}"
    );
    assert_eq!(params["face"], top_name.as_str());
    let before = steps(&app);
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    assert_eq!(steps(&app), before + 1);
    assert_eq!(app.wb().bodies()[0].tip_name, "Hole1");

    // 7. Congé sur les arêtes d'un coin prises par une capture (filtre Arêtes), F, Entrée.
    app.shell
        .workbench_mut()
        .set_filter(crate::workbench::SelFilter::Edges);
    app.frame(Vec::new());
    let corner = app.screen_of(Vec3::new(80.0, 0.0, 5.0));
    app.drag(corner + vec2(12.0, 12.0), corner - vec2(12.0, 12.0));
    assert!(!app.wb().picks().is_empty());
    app.shell.trigger_action(&app.ctx.clone(), "design.fillet");
    app.frame(Vec::new());
    app.shell.update_dialog(&json!({"radius": "2 mm"}), true);
    app.frame(Vec::new());
    let before = steps(&app);
    app.frame(vec![key(egui::Key::Enter, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    assert_eq!(steps(&app), before + 1);
    app.shell
        .workbench_mut()
        .set_filter(crate::workbench::SelFilter::All);

    // 8. Paramètre modifié (une étape) : les trous suivent l'esquisse.
    let before = steps(&app);
    app.shell.request(gustave_shell::ShellRequest::Execute {
        op: "core.parameter.set".into(),
        params: json!({"name": "entraxe", "value": "50 mm"}),
    });
    app.frame(Vec::new());
    assert_eq!(steps(&app), before + 1);
    let doc = app.shell.host().doc().clone();
    let c: Vec<[f64; 3]> = poncelet_core::sketch_points(&doc, sk)
        .expect("points")
        .into_iter()
        .filter(|p| p.roles.contains(&poncelet_core::PointRole::Center))
        .map(|p| p.position)
        .collect();
    assert!(((c[0][0] - c[1][0]).abs() - 50.0).abs() < 1e-6, "{c:?}");
    assert!(app.shell.host().doc().by_name("Hole1").is_some());

    // 9. Suppression d'un cercle utilisé : boîte d'impact, Entrée = reconstruire.
    let circle = gustave_sketch_tools::sketch_of(&doc, &holes_sketch)
        .expect("sketch")
        .entities()
        .find(|(_, e)| matches!(e.kind, gustave_sketch::EntityKind::Circle { .. }))
        .map(|(id, _)| id.0)
        .expect("circle");
    app.shell.request(gustave_shell::ShellRequest::Select(
        gustave_shell::Selection {
            object: Some(sk.to_string()),
            entity: Some(circle),
        },
    ));
    app.frame(Vec::new());
    // Entrée en esquisse par un outil, Échap : retour à la sélection (le cercle reste
    // sélectionné).
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.line");
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(app.wb().in_sketch());
    press(&mut app, egui::Key::Escape);
    press(&mut app, egui::Key::Delete);
    app.frame(Vec::new());
    let d = app.wb().remove_dialog().expect("impact dialog");
    assert_eq!(d.target.entities, [circle]);
    let before = steps(&app);
    app.frame(vec![key(egui::Key::Enter, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert!(
        app.wb().remove_dialog().is_none(),
        "{:?}",
        toast_texts(&app)
    );
    assert_eq!(steps(&app), before + 1);
    let doc = app.shell.host().doc();
    assert!(
        doc.by_name("Hole1").is_some(),
        "the hole is rebuilt, not deleted"
    );
    let s = gustave_sketch_tools::sketch_of(doc, &holes_sketch).expect("sketch");
    assert!(s.entity(gustave_sketch::EntityId(circle)).is_none());
}

// ------------------------------------------------------------------ lot 0a (doc 19)

/// Plate with a sketch `Poche` (square 10 × 10) on its top face.
fn plate_with_pocket_sketch() -> DocumentHost {
    let mut h = plate_host();
    h.execute(
        "design.sketch.create",
        json!({"name": "Poche", "face": "Plate/end", "body": "Plate"}),
        ExecOptions::default(),
    )
    .expect("sketch");
    h.execute(
        "sketch.draw",
        json!({"sketch": "Poche", "shape": {"rectangle": {"corner": [5, 5], "opposite": [15, 15]}}}),
        ExecOptions::default(),
    )
    .expect("rectangle");
    h
}

#[test]
fn cut_action_opens_a_cut_into_the_body_of_the_sketch_face() {
    // R-001 : « Enlèvement » n'ouvre plus l'extrusion « Nouveau corps ».
    let mut app = App::new(plate_with_pocket_sketch());
    app.shell.select_by_name("Poche");
    app.frame(Vec::new());
    app.shell
        .trigger_action(&app.ctx.clone(), crate::CUT_ACTION);
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("dialog");
    assert_eq!(d.op_id(), "design.extrude");
    assert_eq!(d.title(), gustave_widgets::Msg::ToolCut.text());
    let p = d.draft_params();
    assert_eq!(p["operation"], "cut", "{p}");
    assert_eq!(p["profile"], "Poche", "{p}");
    assert_eq!(p["target"], "Plate", "{p}");
    // L'extrusion d'une esquisse posée sur une face ajoute au corps (R-318), par
    // l'opération « Automatique » depuis le lot K1.
    app.shell.trigger_action(&app.ctx.clone(), "design.extrude");
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("dialog");
    assert_eq!(d.draft_params()["operation"], "auto");
    assert_ne!(d.title(), gustave_widgets::Msg::ToolCut.text());
}

#[test]
fn dedicated_dialogs_write_the_values_their_lists_show() {
    // R-006 : dans chaque dialogue dédié, la valeur affichée par une liste est écrite.
    let mut h = plate_with_pocket_sketch();
    for (op, p) in [
        ("sketch.create", json!({"name": "Profil", "plane": "XZ"})),
        (
            "sketch.draw",
            json!({"sketch": "Profil", "shape": {"rectangle": {"corner": [0, 0], "opposite": [50, 10]}}}),
        ),
    ] {
        h.execute(op, p, ExecOptions::default()).expect(op);
    }
    let mut app = App::new(h);
    let shown = || crate::dialogs::SHOWN.with(|s| std::mem::take(&mut *s.borrow_mut()));
    for op in crate::dialogs::DEDICATED {
        shown();
        app.shell.run_entry(&app.ctx.clone(), op);
        app.frame(Vec::new());
        app.frame(Vec::new());
        let Some(d) = app.shell.dialog() else {
            continue;
        };
        let params = d.draft_params();
        for (key, value) in shown() {
            // Listes de choix locales au formulaire (méthode, type de chanfrein, corps
            // vérifié) : pas des paramètres de l'opération.
            if ["m", "k", "b"].contains(&key.as_str()) {
                continue;
            }
            assert_eq!(
                params[&key],
                value.as_str(),
                "{op}: `{key}` shown {value}: {params}"
            );
        }
    }
    // Révolution : l'axe affiché « X » est celui appliqué.
    app.shell.select_by_name("Profil");
    app.frame(Vec::new());
    app.shell.run_entry(&app.ctx.clone(), "design.revolve");
    app.frame(Vec::new());
    app.frame(Vec::new());
    let p = app.shell.dialog().expect("revolve").draft_params();
    assert_eq!(p["axis"], "X", "{p}");
    // Perçage : plus de taille écrite d'office (R-1201) ; une taille M6 (document
    // existant) donne M6x1 en Taraudé, puis M6 au retour.
    app.shell.run_entry(&app.ctx.clone(), "design.hole");
    app.frame(Vec::new());
    app.frame(Vec::new());
    let p = app.shell.dialog().expect("hole").draft_params();
    assert!(p.get("size").is_none_or(|v| v.is_null()), "{p}");
    app.shell.update_dialog(&json!({"size": "M6"}), false);
    app.shell
        .update_dialog(&json!({"hole_type": "tapped"}), false);
    app.frame(Vec::new());
    app.frame(Vec::new());
    let p = app.shell.dialog().expect("hole").draft_params();
    assert_eq!(p["size"], "M6x1", "{p}");
    app.shell
        .update_dialog(&json!({"hole_type": "simple"}), false);
    app.frame(Vec::new());
    app.frame(Vec::new());
    let p = app.shell.dialog().expect("hole").draft_params();
    assert_eq!(p["size"], "M6", "{p}");
}

#[test]
fn drawing_without_a_targeted_sketch_starts_a_new_sketch() {
    // R-013 : outil Ligne avec la fonction Plate sélectionnée → nouvelle esquisse.
    use crate::workbench::SupportChoice;
    let mut app = App::new(plate_host());
    let profile = app
        .shell
        .host()
        .doc()
        .objects()
        .find(|o| o.kind == "sketch.sketch")
        .map(|o| o.name.clone())
        .expect("profile sketch");
    let before = app
        .shell
        .host()
        .doc()
        .by_name(&profile)
        .expect("p")
        .props
        .clone();
    app.shell.select_by_name("Plate");
    app.frame(Vec::new());
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.line");
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(!app.wb().in_sketch(), "not drawing in {profile}");
    assert_eq!(app.wb().support_choice(), Some(&SupportChoice::New));
    // Le support choisi, l'esquisse est créée dessus et l'outil Ligne reprend.
    let at = top_face_spot(&app);
    app.click(at);
    assert!(app.wb().in_sketch(), "{:?}", toast_texts(&app));
    let (name, info) = last_sketch(&mut app);
    assert_ne!(name, profile);
    assert_eq!(info["support"], "Plate/end", "{info}");
    assert_eq!(app.shell.active_tool(), Some("line"));
    let after = app
        .shell
        .host()
        .doc()
        .by_name(&profile)
        .expect("p")
        .props
        .clone();
    assert_eq!(before, after, "the profile of Plate is untouched");
}

#[test]
fn new_sketch_support_prefers_the_visible_face_over_a_plane_behind() {
    // R-016 : la face visible l'emporte sur le bord d'un plan de base masqué par la pièce.
    let mut app = App::new(plate_host());
    app.frame(vec![key(egui::Key::S, Modifiers::NONE)]);
    app.frame(Vec::new());
    assert!(app.wb().support_choice().is_some());
    let mesh = app.wb().bodies()[0].mesh.clone();
    let top = mesh.face_index("Plate/end").expect("top");
    let scene = gustave_viewport::Scene {
        items: vec![gustave_viewport::SceneItem::solid(
            "Plate".to_string(),
            mesh,
        )],
        lines: Vec::new(),
    };
    let rect = app.wb().view().last_rect().expect("rect");
    let frame = *app.wb().view().last_frame().expect("frame");
    // Un point de la face supérieure sous lequel passe le bord d'un plan de base.
    let mut spot = None;
    'scan: for i in 1..60 {
        for j in 1..40 {
            let Some(s) = frame.project(Vec3::new(f64::from(i), f64::from(j), 8.0)) else {
                continue;
            };
            let Some(hit) = gustave_viewport::pick(
                &scene,
                &frame,
                s.x,
                s.y,
                gustave_viewport::pick::EDGE_TOLERANCE_PX,
                gustave_viewport::PickFilter::default(),
            ) else {
                continue;
            };
            if hit.pick.element != Element::Face(top) {
                continue;
            }
            let wb = app.shell.workbench_mut();
            // Sans tri par profondeur, le bord du plan serait pris ; il est derrière la face.
            if wb.datum_at(s.x, s.y, Some(f64::MAX)).is_some()
                && wb.datum_at(s.x, s.y, Some(hit.t)).is_none()
            {
                spot = Some(pos2(rect.left() + s.x as f32, rect.top() + s.y as f32));
                break 'scan;
            }
        }
    }
    let at = spot.expect("a plane border behind the top face");
    app.click(at);
    assert!(app.wb().in_sketch(), "{:?}", toast_texts(&app));
    let (_, info) = last_sketch(&mut app);
    assert_eq!(info["kind"], "face", "{info}");
    assert_eq!(info["support"], "Plate/end", "{info}");
}

/// Opens the thread dialog on `host` and clicks the side face of the shaft (radius `r`
/// along Z, 25 mm high).
fn thread_dialog_on_side(host: DocumentHost, r: f64) -> App {
    let mut app = App::new(host);
    app.shell.run_entry(&app.ctx.clone(), "design.thread");
    app.frame(Vec::new());
    let mesh = app.wb().bodies()[0].mesh.clone();
    let side = (0..256)
        .find(|&f| mesh.face_name(f).contains("side"))
        .expect("side");
    let spots: Vec<Vec3> = (0..24)
        .map(|i| {
            let a = f64::from(i) * std::f64::consts::TAU / 24.0;
            Vec3::new(r * a.cos(), r * a.sin(), 12.5)
        })
        .collect();
    let at = app
        .find_spot(&spots, Element::Face(side))
        .expect("side face");
    app.click(at);
    app.frame(Vec::new());
    app.frame(Vec::new());
    app
}

fn dialog_params(app: &App) -> serde_json::Value {
    app.shell
        .dialog()
        .expect("dialog")
        .params_json()
        .expect("params")
}

/// Host with a shaft Ø`2r` × 25 (`Shaft`) along Z.
fn shaft_host_r(r: f64) -> DocumentHost {
    let mut h = crate::demo::new_host(gustave_document::Document::new("t"));
    for (op, p) in [
        ("sketch.create", json!({"name": "S"})),
        (
            "sketch.add_circle",
            json!({"sketch": "S", "center": [0, 0], "radius": r}),
        ),
        (
            "design.extrude",
            json!({"name": "Shaft", "profile": "S", "distance": "25 mm"}),
        ),
    ] {
        h.execute(op, p, ExecOptions::default()).expect(op);
    }
    h
}

#[test]
fn thread_dialog_proposes_the_size_and_brings_the_face_to_size() {
    // Arbre Ø11 : M10 proposé, mise aux cotes cochée (enlèvement).
    let mut app = thread_dialog_on_side(shaft_host_r(5.5), 5.5);
    let params = dialog_params(&app);
    assert_eq!(params["designation"], "M10x1.5", "{params}");
    assert_eq!(params["sizing"], true, "{params}");
    // M12 : ajout de matière, la mise aux cotes reste cochée ; retour à M10.
    app.shell
        .update_dialog(&json!({"designation": "M12x1.75"}), false);
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(
        dialog_params(&app)["sizing"],
        true,
        "M12 needs material added"
    );
    app.shell
        .update_dialog(&json!({"designation": "M10x1.5"}), true);
    app.frame(Vec::new());
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("dialog");
    assert!(d.preview_document().is_some(), "{:?}", d.preview_error());
    let undo_before = app.shell.host().doc().undo_labels().len();
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let doc = app.shell.host().doc();
    assert_eq!(doc.undo_labels().len(), undo_before + 1);
    let t = doc.by_name("Thread1").expect("Thread1");
    match doc.outputs(t.id).and_then(|o| o.get("face_sizing")) {
        Some(gustave_document::Value::Json(z)) => {
            assert_eq!(z["action"], "remove");
            assert_eq!(z["to_diameter_mm"], 10.0);
        }
        other => panic!("face_sizing: {other:?}"),
    }
}

#[test]
fn thread_dialog_custom_thread_from_a_standard_size() {
    let mut app = thread_dialog_on_side(shaft_host_r(5.0), 5.0);
    let params = dialog_params(&app);
    assert_eq!(params["designation"], "M10x1.5", "{params}");
    assert_eq!(params["sizing"], false, "{params}");
    // Personnalisé à partir de M10 : pas 1,1.
    app.shell.update_dialog(
        &json!({"designation": null, "standard": "custom", "major_diameter": 10, "pitch": 1.1,
                "flank_angle": 60, "base": "M10x1.5"}),
        true,
    );
    app.frame(Vec::new());
    app.frame(Vec::new());
    let params = dialog_params(&app);
    assert_eq!(params["standard"], "custom", "{params}");
    let d = app.shell.dialog().expect("dialog");
    assert!(d.preview_document().is_some(), "{:?}", d.preview_error());
    app.shell.apply_dialog();
    app.frame(Vec::new());
    let doc = app.shell.host().doc();
    let t = doc.by_name("Thread1").expect("Thread1");
    match doc.outputs(t.id).and_then(|o| o.get("threads")) {
        Some(gustave_document::Value::Json(j)) => {
            assert_eq!(j[0]["designation"], "Ø10x1.1");
            assert_eq!(j[0]["family"], "custom");
        }
        other => panic!("threads: {other:?}"),
    }
    // Un pas normalisé ramène à la désignation de la table.
    let p = json!({"standard": "custom", "major_diameter": 10, "pitch": 1.25, "flank_angle": 60});
    assert_eq!(
        crate::dialogs::matching_standard(app.shell.host().doc(), &p).as_deref(),
        Some("M10x1.25")
    );
}

// Revue doc 19, lot 2 (sélection, arbre, suppression).
#[path = "session_tests_lot2.rs"]
mod lot2;
/// Sessions du lot 3 de la revue doc 19 (dialogues et saisie).
#[path = "session_tests_lot3.rs"]
mod lot3;
// Revue doc 19, lot 4 (textes et erreurs).
#[path = "session_tests_lot4.rs"]
mod lot4;
// Revue doc 19, lot 7 (assemblage).
#[path = "session_tests_lot7.rs"]
mod lot7;
// Revue doc 19, lot 9 : nouvelles fonctions (fichier propre au lot).
#[path = "session_tests_lot9.rs"]
mod lot9;
// Revue doc 19, lot 1b : esquisse (références, saisie, outils).
mod lot1b;
// Revue doc 19, lot 1a (fichier propre au lot).
mod lot1a {
    include!("session_tests_lot1a.rs");
}
// Revue doc 19, lot 5 (vue, navigation, mise en page ; fichier propre au lot).
mod lot5 {
    include!("session_tests_lot5.rs");
}
// Revue doc 19, lot 8 (cœur, reconstruction ; fichier propre au lot).
mod lot8 {
    include!("session_tests_lot8.rs");
}
// Revue doc 19, vague de contrôle, lot A (fichier propre au lot).
mod vague_a {
    include!("session_tests_vagueA.rs");
}
// Revue doc 19, vague de contrôle, lot C (textes et formats ; fichier propre au lot).
#[path = "session_tests_vagueC.rs"]
mod vague_c;
// Revue doc 19, vague de contrôle, lot D (fichier propre au lot).
mod vague_d {
    include!("session_tests_vagueD.rs");
}
// Revue doc 19, vague de contrôle, lot B (esquisse ; fichier propre au lot).
mod vague_b {
    include!("session_tests_vagueB.rs");
}
// Revue doc 19, lot F (reliquat de la vague de contrôle ; fichier propre au lot).
#[path = "session_tests_lotF.rs"]
mod lot_f;
// Revue doc 19, lot E (perçage et filetage ; fichier propre au lot).
#[allow(non_snake_case)]
mod lotE {
    include!("session_tests_lotE.rs");
}

// Revue doc 19, lot G (raccourci du Congé ; fichier propre au lot).
#[path = "session_tests_lotG.rs"]
mod lot_g;

// Revue doc 19, lot H1 (avant la 0.1 alpha : esquisse et environnement ; fichier propre au
// lot).
#[path = "session_tests_lotH1.rs"]
mod lot_h1;
// Revue doc 19, lot H (avant la 0.1 alpha), sous-partie H2 : perçage et filetage
// (fichier propre au lot).
#[path = "session_tests_lotH2.rs"]
mod lot_h2;
// Revue doc 19, lot H3 (avant la 0.1 alpha : modélisation de pièce ; fichier propre au lot).
#[path = "session_tests_lotH3.rs"]
mod lot_h3;
// Lot I, I2 (avant publication : valeur tapée sans cliquer, esquisse posée sur une face,
// surface modifiée hachurée ; fichier propre au lot).
#[path = "session_tests_lotI2.rs"]
mod lot_i2;
// Revue doc 19, lot I1 (avant publication : modes de construction, cotes nommées ;
// fichier propre au lot).
#[path = "session_tests_lotI1.rs"]
mod lot_i1;
// Lot I4 du doc 19 (demandes avant publication : outil Filetage ; fichier propre au lot).
#[path = "session_tests_lotI4.rs"]
mod lot_i4;
// Lot J, J1 (corrections de la vague 4 : Tab, frappe directe, virgule décimale ; fichier
// propre au lot).
#[path = "session_tests_lotJ1.rs"]
mod lot_j1;
// Lot J3 du doc 19 (vague 4 : perçage et filetage ; fichier propre au lot).
#[path = "session_tests_lotJ3.rs"]
mod lot_j3;
// Lot J2 du doc 19 (vague 4 : coque sans effet, sélection reprise à l'ouverture, message
// d'un formulaire incomplet ; fichier propre au lot).
#[path = "session_tests_lotJ2.rs"]
mod lot_j2;

// Lot K5 du doc 19 : bloc-notes rapide et capture de l'état (ADR-0030).
#[path = "session_tests_lotK5.rs"]
mod lot_k5;
// Lot K3 du doc 19 (retours avant publication : perçage aux modificateurs cumulables ;
// fichier propre au lot).
#[path = "session_tests_lotK3.rs"]
mod lot_k3;
// Lot K, K4 du doc 19 (choix à icônes, icônes de l'arbre, passe d'ergonomie ; fichier
// propre au lot).
#[path = "session_tests_lotK4.rs"]
mod lot_k4;
// Lot K2 du doc 19 (outil Filetage : gorge, longueurs, chanfrein, jeu d'impression,
// dialogue en sections ; fichier propre au lot).
#[path = "session_tests_lotK2.rs"]
mod lot_k2;
// Lot K1 du doc 19 (opération « Automatique » des fonctions additives ; fichier propre au
// lot).
#[path = "session_tests_lotK1.rs"]
mod lot_k1;
// Lot L2 du doc 19 (vissage en assemblage, nomenclature ; fichier propre au lot).
#[path = "session_tests_lotL2.rs"]
mod lot_l2;
// Lot L1 du doc 19 (éléments enregistrés : enregistrer un corps, bibliothèque, insertion ;
// fichier propre au lot).
#[path = "session_tests_lotL1.rs"]
mod lot_l1;
// Lot M1 du doc 19 (constructeur de plans complet, ADR-0034 ; fichier propre au lot).
#[path = "session_tests_lotM1.rs"]
mod lot_m1;
// Lot M2 du doc 19 (plusieurs projets en onglets, ADR-0035 ; fichier propre au lot).
#[path = "session_tests_lotM2.rs"]
mod lot_m2;
// Lot L3 du doc 19 (éléments enregistrés, suite : gabarits, gestion, partage ; fichier
// propre au lot).
#[path = "session_tests_lotL3.rs"]
mod lot_l3;
// Lot BJ (bijouterie, doc 22 : pierre, estimation, serti ; fichier propre au lot).
#[path = "session_tests_lotBJ.rs"]
mod lot_bj;
// Ruban à onglets (ADR-0041 ; fichier propre au lot).
#[path = "session_tests_ruban.rs"]
mod ruban;
// Bijouterie par le MCP (ADR-0040, ADR-0043 : les outils de bijouterie sont des
// opérations du registre, joignables par un modèle connecté ; fichier propre au lot).
#[path = "session_tests_mcp_bj.rs"]
mod mcp_bj;
