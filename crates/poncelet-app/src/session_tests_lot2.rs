//! Headless sessions of the review lot 2 (doc 19: selection, tree, deletion): stale
//! selection after an undo (R-201), one notion of the target of a face click (R-202),
//! edges picked near their line (R-203), one deletion path (R-204 to R-206), fillet
//! dialog fed by merging (R-207), support choice answers (R-208), « Edit… » and the 3D
//! context menu (R-210), rollback bar grab and forbidden moves (R-211).

use super::*;
use crate::model::tests_support::plate_with_fillet;
use crate::workbench::{SelFilter, ViewAction, merge_dressup};

/// Screen spots on the top face (`Plate/end`) of the first body.
fn top_face_spot(app: &App) -> Pos2 {
    let mesh = app.wb().bodies()[0].mesh.clone();
    let top = mesh.face_index("Plate/end").expect("top face");
    let centre = mesh.face_center(top).expect("centre");
    let spots: Vec<Vec3> = (0..40)
        .map(|i| centre + Vec3::new(i as f64 * 1.3 - 20.0, (i % 5) as f64 * 2.0 - 4.0, 0.0))
        .collect();
    app.find_spot(&spots, Element::Face(top))
        .expect("visible top face")
}

fn press(app: &mut App, k: egui::Key) {
    app.frame(vec![Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: app.modifiers,
    }]);
    app.frame(vec![Event::Key {
        key: k,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: app.modifiers,
    }]);
    app.frame(Vec::new());
}

fn selected_name(app: &App) -> Option<String> {
    let doc = app.shell.host().doc();
    gustave_shell::doc_view::selected_object(doc, app.shell.selection()).map(|o| o.name.clone())
}

#[test]
fn r201_picks_are_dropped_when_their_face_vanishes() {
    let mut app = App::new(plate_host());
    let at = top_face_spot(&app);
    app.click(at);
    assert_eq!(app.wb().picks().len(), 1);
    // Ctrl+Z : la plaque disparaît, la sélection aussi.
    app.shell.run_entry(&app.ctx.clone(), "core.history.undo");
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(app.wb().bodies().is_empty());
    assert!(app.wb().picks().is_empty(), "{:?}", app.wb().picks());
    assert!(selected_name(&app).is_none());
    assert!(app.shell.selection().object.is_none(), "no stale selection");
}

#[test]
fn r202_face_click_selects_its_feature_and_esc_clears_everything() {
    let mut app = App::new(plate_with_fillet());
    let at = top_face_spot(&app);
    app.click(at);
    // La face supérieure a été créée par la plaque : arbre, propriétés et Suppr la visent.
    assert_eq!(selected_name(&app).as_deref(), Some("Plate"));
    let doc = app.shell.host().doc();
    let target = app.wb().delete_target(doc, app.shell.selection());
    assert_eq!(target.features, vec!["Plate".to_string()]);
    press(&mut app, egui::Key::Escape);
    assert!(app.wb().picks().is_empty());
    assert!(
        app.shell.selection().object.is_none(),
        "Esc clears the tree selection too"
    );
}

#[test]
fn r203_an_edge_is_picked_a_few_pixels_beside_its_line() {
    let mut h = plate_host();
    let names = vertical_edges(&mut h);
    let app = App::new(h);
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
    let mut tried = 0;
    for name in &names {
        let ei = mesh.edge_index(name).expect("edge");
        let pts = &mesh.edges[ei as usize].points;
        let (a, b) = (Vec3::from_f32(pts[0]), Vec3::from_f32(pts[pts.len() - 1]));
        let mid = a.lerp(b, 0.5);
        let Some(s) = frame.project(mid) else {
            continue;
        };
        // Arête visible ? (pas de face devant elle au point exact)
        let exact = gustave_viewport::pick(
            &scene,
            frame,
            s.x,
            s.y,
            gustave_viewport::pick::EDGE_TOLERANCE_PX,
            gustave_viewport::PickFilter::default(),
        );
        if exact.map(|h| h.pick.element) != Some(Element::Edge(ei)) {
            continue;
        }
        tried += 1;
        for dx in [-5.0, -3.0, 3.0, 5.0] {
            let hit = gustave_viewport::pick(
                &scene,
                frame,
                s.x + dx,
                s.y,
                gustave_viewport::pick::EDGE_TOLERANCE_PX,
                gustave_viewport::PickFilter::default(),
            );
            assert!(
                matches!(hit.map(|h| h.pick.element), Some(Element::Edge(_))),
                "{name} at {dx} px: {hit:?} (rect {rect:?})"
            );
        }
    }
    assert!(tried >= 2, "visible vertical edges: {tried}");
}

#[test]
fn r204_properties_and_palette_deletions_open_the_impact_dialog() {
    let mut app = App::new(plate_with_fillet());
    app.shell.select_by_name("Fillet1");
    app.frame(Vec::new());
    // Bouton « Supprimer » des propriétés (core.object.delete) et palette
    // (design.delete) : la même boîte d'impact que Suppr, pas l'opération brute.
    for op in ["core.object.delete", "design.delete"] {
        app.shell.run_entry(&app.ctx.clone(), op);
        app.frame(Vec::new());
        app.frame(Vec::new());
        assert!(
            app.shell.dialog().is_none(),
            "{op}: no raw operation dialog"
        );
        let d = app.wb().remove_dialog().expect("impact dialog");
        assert_eq!(d.target.features, vec!["Fillet1".to_string()], "{op}");
        press(&mut app, egui::Key::Escape);
        assert!(app.wb().remove_dialog().is_none());
        assert!(app.shell.host().doc().by_name("Fillet1").is_some());
    }
    // Une entité d'esquisse sélectionnée : Supprimer vise l'entité, pas l'esquisse.
    let doc = app.shell.host().doc();
    let sketch = doc.by_name("Plate_sketch").expect("sketch");
    let entity = gustave_shell::doc_view::object_sketch(doc, sketch)
        .and_then(|s| s.entities().next().map(|e| e.0.0))
        .expect("entity");
    let sel = gustave_shell::Selection {
        object: Some(sketch.id.to_string()),
        entity: Some(entity),
    };
    let target = app.wb().delete_target(doc, &sel);
    assert_eq!(target.sketch.as_deref(), Some("Plate_sketch"));
    assert_eq!(target.entities, vec![entity]);
    assert!(target.features.is_empty());
}

#[test]
fn r205_deletion_selects_its_target_and_reports_in_a_toast() {
    let mut app = App::new(plate_with_fillet());
    app.shell.select_by_name("Plate_sketch");
    app.frame(Vec::new());
    app.shell.request(gustave_shell::ShellRequest::Command(
        crate::workbench::DELETE,
    ));
    // La commande arrive à l'image suivante ; l'impact, à celle d'après.
    app.frame(Vec::new());
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(selected_name(&app).as_deref(), Some("Plate_sketch"));
    let d = app.wb().remove_dialog().expect("dialog");
    assert!(
        d.report("rebuild").is_some(),
        "impact computed on the worker: {:?} {}",
        d.error(),
        d.is_computing()
    );
    press(&mut app, egui::Key::Enter);
    assert!(app.wb().remove_dialog().is_none());
    assert!(app.shell.host().doc().by_name("Plate_sketch").is_none());
    let toasts = toast_texts(&app);
    assert!(
        toasts
            .iter()
            .any(|t| t.contains("Plate_sketch") && t.contains("reconstruite")),
        "{toasts:?}"
    );
}

#[test]
fn r206_a_picked_body_deletes_all_its_features() {
    let mut app = App::new(plate_with_fillet());
    app.shell.workbench_mut().set_filter(SelFilter::Bodies);
    app.frame(Vec::new());
    let at = top_face_spot(&app);
    app.click(at);
    assert_eq!(app.wb().picks()[0].kind, PickedKind::Body);
    let doc = app.shell.host().doc();
    let target = app.wb().delete_target(doc, app.shell.selection());
    assert_eq!(
        target.features,
        vec!["Plate".to_string(), "Fillet1".to_string()]
    );
}

#[test]
fn r207_dressup_picks_are_merged_never_replace() {
    let draft = json!({"target": "Plate", "edges": ["a"], "faces": [], "radius": "2 mm"});
    let picked = |edges: serde_json::Value, faces: serde_json::Value| json!({"target": "Plate", "edges": edges, "faces": faces});
    // Rien d'utile (corps, plan) : rien ne change.
    assert!(merge_dressup(draft.clone(), &picked(json!([]), json!([]))).is_none());
    // Une arête de plus s'ajoute à la liste.
    let p = merge_dressup(draft.clone(), &picked(json!(["b"]), json!([]))).expect("merged");
    assert_eq!(p["edges"], json!(["a", "b"]));
    assert_eq!(p["radius"], "2 mm");
    // Déjà listée : rien ne change ; autre corps : ignoré.
    assert!(merge_dressup(draft.clone(), &picked(json!(["a"]), json!([]))).is_none());
    let other = json!({"target": "Other", "edges": ["x"], "faces": []});
    assert!(merge_dressup(draft, &other).is_none());
    // Dialogue vide : la cible vient du clic.
    let p = merge_dressup(json!({}), &picked(json!([]), json!(["f"]))).expect("merged");
    assert_eq!(p["target"], "Plate");
}

#[test]
fn r208_a_useless_click_while_choosing_a_support_says_why() {
    let mut app = App::new(plate_host());
    app.shell.request(gustave_shell::ShellRequest::Command(
        crate::workbench::NEW_SKETCH,
    ));
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(app.wb().support_choice().is_some());
    // Clic dans le vide (coin bas gauche de la vue).
    let rect = app.wb().view().last_rect().expect("rect");
    app.click(rect.left_bottom() + vec2(30.0, -60.0));
    assert!(app.wb().support_choice().is_some(), "still waiting");
    let hint = gustave_widgets::Msg::SupportPickHint.text();
    assert!(
        toast_texts(&app).iter().any(|t| t == hint),
        "{:?}",
        toast_texts(&app)
    );
}

#[test]
fn r209_multiple_sketch_selection_is_summed_up_by_kind() {
    let mut app = App::new(plate_host());
    app.shell.select_by_name("Plate_sketch");
    app.frame(Vec::new());
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.line");
    app.frame(Vec::new());
    assert!(app.wb().in_sketch());
    press(&mut app, egui::Key::Escape);
    // Rectangle de capture (de droite à gauche) sur la plaque. Ruban à onglets (ADR-0041) :
    // la vue, plus basse, est cadrée plus large ; le coin de départ (70, 50) reste à l'écart
    // des cotes, le coin gauche dans la vue (pas sur la poignée du panneau de l'arbre).
    let a = app.wb().sketch_editor().screen_of(-5.0, -5.0);
    let b = app.wb().sketch_editor().screen_of(70.0, 50.0);
    let a = pos2(a.x.max(272.0), a.y);
    app.drag(pos2(b.x, a.y.min(b.y)), pos2(a.x, a.y.max(b.y)));
    assert!(app.wb().in_sketch());
    let (sketch, entities, dims) = app
        .wb()
        .sketch_editor()
        .selection()
        .unwrap_or_else(|| panic!("selection after a box from {a:?} to {b:?}"));
    assert!(entities.len() > 1, "{entities:?}");
    let doc = app.shell.host().doc();
    let (title, detail) = crate::workbench::selection_summary(doc, &sketch, &entities, dims.len());
    assert_eq!(
        title,
        format!("Sélection : {} entités", entities.len() + dims.len())
    );
    assert!(
        detail.contains("lignes") || detail.contains("cercle"),
        "{detail}"
    );
    let (one, _) = crate::workbench::selection_summary(doc, &sketch, &entities[..1], 0);
    assert_eq!(one, "Sélection : 1 entité");
}

#[test]
fn r210_right_click_picks_and_offers_the_applicable_actions() {
    let mut app = App::new(plate_with_fillet());
    let at = top_face_spot(&app);
    app.frame(vec![Event::PointerMoved(at)]);
    for pressed in [true, false] {
        app.frame(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    app.frame(Vec::new());
    assert_eq!(
        app.wb().picks().len(),
        1,
        "the right-clicked face is picked"
    );
    assert_eq!(selected_name(&app).as_deref(), Some("Plate"));
    let doc = app.shell.host().doc();
    let actions: Vec<ViewAction> = app
        .wb()
        .view_actions(doc, app.shell.selection())
        .into_iter()
        .map(|a| a.2)
        .collect();
    for a in [
        ViewAction::Edit("Plate".into()),
        ViewAction::Invoke("design.fillet"),
        ViewAction::NewSketch,
        ViewAction::Delete,
    ] {
        assert!(actions.contains(&a), "{a:?} in {actions:?}");
    }
}

#[test]
fn r211_bar_grabbed_beside_its_line_and_forbidden_moves() {
    let mut app = App::new(plate_with_fillet());
    let rows = feature_rows(app.shell.host().doc());
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Plate_sketch", "Plate", "Fillet1"]);
    // Emplacements interdits : le congé avant la plaque qu'il utilise, l'esquisse après
    // la plaque qui l'utilise.
    let doc = app.shell.host().doc();
    let deps = doc.dependency_map();
    let uses = |i: usize| deps.get(&rows[i].id).cloned().unwrap_or_default();
    let why = crate::workbench::move_blocked(doc, &uses(2), &rows, 2, 0).expect("blocked");
    assert!(why.contains("Fillet1") && why.contains("Plate"), "{why}");
    assert!(crate::workbench::move_blocked(doc, &uses(0), &rows, 0, 3).is_some());
    // Un glisser commencé 7 px sous le trait de la barre (sur la ligne voisine) la
    // déplace, sans déplacer de fonction.
    let bar = app.wb().tree().last_bar.expect("bar");
    let top = app.wb().tree().rows_top.expect("rows");
    let from = bar.center() + vec2(40.0, 7.0);
    let target = pos2(from.x, top + 2.0 * ROW_H + BAR_H * 0.5);
    app.drag(from, target);
    let rows = feature_rows(app.shell.host().doc());
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        ["Plate_sketch", "Plate", "Fillet1"],
        "no feature moved"
    );
    assert_eq!(bar_index(&rows), 2, "{:?}", toast_texts(&app));
}
