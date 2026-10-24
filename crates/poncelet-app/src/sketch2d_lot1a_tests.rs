// Tests de session de la revue doc 19, lot 1a (esquisse : cotes et contraintes).
//
// R-101 : chaque paire d'entités du tableau de la revue est cotée par des clics naturels
// (choix des entités, clic dans le vide pour poser, Entrée), une étape d'annulation par
// cote. Suivent R-110 (types de cote), R-116 (bascule pilotante ↔ référence), R-104
// (symboles des contraintes), R-105 (contraintes en trop), R-106 (bouton « Contrainte »)
// et R-121 (suppression des contraintes sélectionnées avec les entités).

use super::*;
use gustave_sketch::Constraint;

/// A dimension-tool session on sketch `S` holding `shapes`; returns the harness and the
/// `sketch.draw` results.
fn setup(shapes: &[serde_json::Value]) -> (Harness, Vec<serde_json::Value>) {
    let mut h = Harness::new(Some(DIMENSION_TOOL));
    h.exec("sketch.create", json!({"name": "S"}));
    let drawn = shapes
        .iter()
        .map(|shape| h.exec("sketch.draw", json!({"sketch": "S", "shape": shape})))
        .collect();
    h.frame(Vec::new());
    h.frame(Vec::new());
    // Recul : de la place autour des formes pour poser les cotes.
    h.wb
        .view
        .transform
        .zoom_at(ScreenPt::new(400.0, 300.0), 0.5);
    h.frame(Vec::new());
    (h, drawn)
}

fn line(a: [f64; 2], b: [f64; 2]) -> serde_json::Value {
    json!({"line": {"start": a, "end": b}})
}

fn point(at: [f64; 2]) -> serde_json::Value {
    json!({"point": {"at": at}})
}

fn circle(c: [f64; 2], r: f64) -> serde_json::Value {
    json!({"circle": {"center": c, "radius": r}})
}

fn arc(c: [f64; 2], a: [f64; 2], b: [f64; 2]) -> serde_json::Value {
    json!({"arc": {"center": c, "start": a, "end": b}})
}

/// Picks every position of `picks` with the dimension tool.
fn pick_all(h: &mut Harness, picks: &[egui::Pos2]) {
    for p in picks {
        h.click(*p, PointerButton::Primary);
    }
    assert_eq!(
        h.wb.dim_tool.picks().len(),
        picks.len(),
        "{:?}",
        h.wb.script_state()
    );
}

/// Moves to `place`, clicks there and validates the value editor with Enter (a refused
/// driving dimension becomes a reference one); exactly one undo step.
fn place(h: &mut Harness, at: egui::Pos2) {
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(Vec::new());
    h.click(at, PointerButton::Primary);
    assert!(h.wb.editor.is_some(), "{:?}", h.wb.script_state());
    let before = h.undo_count();
    h.frame(Vec::new());
    h.key(Key::Enter);
    if h.wb.editor.as_ref().is_some_and(|e| e.over) {
        h.wb.editor.as_mut().expect("editor").focus = true;
        h.frame(Vec::new());
        h.key(Key::Enter);
    }
    assert!(h.wb.editor.is_none(), "{:?}", h.wb.editor);
    assert_eq!(h.undo_count(), before + 1, "one undo step");
}

/// The constraint added since `before` (constraint ids of the sketch).
fn added(h: &Harness, before: &[u32]) -> (Constraint, bool) {
    let s = h.sketch_named("S");
    let (id, c) = s
        .constraints()
        .find(|(id, _)| !before.contains(&id.0))
        .expect("new dimension");
    (c.clone(), s.is_driven(id))
}

fn ids(h: &Harness) -> Vec<u32> {
    h.sketch_named("S").constraints().map(|(id, _)| id.0).collect()
}

/// Full pair session: picks, placement, validation; the kind of the new constraint.
fn dimension(h: &mut Harness, picks: &[egui::Pos2], at: egui::Pos2) -> Constraint {
    let before = ids(h);
    pick_all(h, picks);
    place(h, at);
    added(h, &before).0
}

/// Moves the screen point `p` by `(dx, dy)` pixels.
fn off(p: egui::Pos2, dx: f32, dy: f32) -> egui::Pos2 {
    egui::pos2(p.x + dx, p.y + dy)
}

#[test]
fn point_point() {
    let (mut h, _) = setup(&[point([0.0, 0.0]), point([30.0, 20.0])]);
    let (a, b, at) = (h.screen(0.0, 0.0), h.screen(30.0, 20.0), h.screen(10.6, 16.7));
    let c = dimension(&mut h, &[a, b], at);
    assert_eq!(c.kind_name(), "distance");
}

#[test]
fn point_line() {
    let (mut h, _) = setup(&[point([10.0, 20.0]), line([0.0, 0.0], [40.0, 0.0])]);
    let (a, b, at) = (h.screen(10.0, 20.0), h.screen(25.0, 0.0), h.screen(30.0, 10.0));
    let c = dimension(&mut h, &[a, b], at);
    assert_eq!(c.kind_name(), "point-line-distance");
}

#[test]
fn end_point_and_another_line() {
    let (mut h, _) = setup(&[
        line([0.0, 0.0], [0.0, 20.0]),
        line([10.0, 0.0], [40.0, 0.0]),
    ]);
    let (a, b, at) = (h.screen(0.0, 20.0), h.screen(25.0, 0.0), h.screen(20.0, 12.0));
    let c = dimension(&mut h, &[a, b], at);
    assert_eq!(c.kind_name(), "point-line-distance");
    assert!((c.value().expect("value") - 20.0).abs() < 1e-6);
}

#[test]
fn line_and_its_own_end_point_give_the_length() {
    let (mut h, _) = setup(&[line([0.0, 0.0], [30.0, 10.0])]);
    let (a, b, at) = (h.screen(15.0, 5.0), h.screen(30.0, 10.0), h.screen(20.0, 2.0));
    let c = dimension(&mut h, &[a, b], at);
    assert_eq!(c.kind_name(), "distance");
    assert!((c.value().expect("value") - 1000f64.sqrt()).abs() < 1e-6);
}

#[test]
fn point_circle() {
    let (mut h, _) = setup(&[circle([0.0, 0.0], 10.0), point([30.0, 20.0])]);
    let (a, b, at) = (h.screen(30.0, 20.0), h.screen(0.0, 10.0), h.screen(12.0, 18.0));
    let c = dimension(&mut h, &[a, b], at);
    assert_eq!(c.kind_name(), "distance");
}

#[test]
fn point_and_centre_under_a_diameter_dimension() {
    let (mut h, drawn) = setup(&[circle([0.0, 0.0], 10.0), point([30.0, 20.0])]);
    let circle_id = drawn[0]["entities"][0].clone();
    h.exec(
        "sketch.dimension",
        json!({"sketch": "S", "entities": [circle_id], "kind": "diameter"}),
    );
    h.frame(Vec::new());
    // The centre is clicked where the diameter line crosses it: the centre point wins.
    let (a, b, at) = (h.screen(30.0, 20.0), h.screen(0.0, 0.0), h.screen(12.0, 18.0));
    let c = dimension(&mut h, &[a, b], at);
    assert_eq!(c.kind_name(), "distance");
    assert!((c.value().expect("value") - 1300f64.sqrt()).abs() < 1e-6);
}

#[test]
fn circle_line() {
    let (mut h, _) = setup(&[circle([0.0, 20.0], 5.0), line([-10.0, 0.0], [30.0, 0.0])]);
    let (a, b, at) = (h.screen(0.0, 25.0), h.screen(20.0, 0.0), h.screen(20.0, 10.0));
    let c = dimension(&mut h, &[a, b], at);
    assert_eq!(c.kind_name(), "point-line-distance");
}

#[test]
fn circle_circle_clicked_six_pixels_off() {
    let (mut h, _) = setup(&[circle([0.0, 0.0], 5.0), circle([40.0, 10.0], 5.0)]);
    let a = off(h.screen(-5.0, 0.0), -6.0, 0.0);
    let b = off(h.screen(45.0, 10.0), 6.0, 0.0);
    let at = h.screen(25.0, 2.0);
    let c = dimension(&mut h, &[a, b], at);
    assert_eq!(c.kind_name(), "distance");
    assert!((c.value().expect("value") - 1700f64.sqrt()).abs() < 1e-6);
}

#[test]
fn parallel_lines() {
    let (mut h, _) = setup(&[
        line([0.0, 0.0], [40.0, 0.0]),
        line([0.0, 15.0], [40.0, 15.0]),
    ]);
    let (a, b, at) = (h.screen(20.0, 0.0), h.screen(20.0, 15.0), h.screen(45.0, 7.0));
    let c = dimension(&mut h, &[a, b], at);
    assert_eq!(c.kind_name(), "point-line-distance");
    assert!((c.value().expect("value") - 15.0).abs() < 1e-6);
}

#[test]
fn crossing_lines_angle_follows_the_cursor_sector() {
    let shapes = [
        line([0.0, 0.0], [40.0, 0.0]),
        line([0.0, 0.0], [30.0, 30.0]),
    ];
    let (mut h, _) = setup(&shapes);
    let (a, b) = (h.screen(30.0, 0.0), h.screen(20.0, 20.0));
    let at = h.screen(25.0, 10.0);
    let c = dimension(&mut h, &[a, b], at);
    assert_eq!(c.kind_name(), "angle");
    let s = h.sketch_named("S");
    let v = s.measure(&c).expect("measure").abs();
    assert!((v.to_degrees() - 45.0).abs() < 1e-6, "{}", v.to_degrees());
    // Dans le secteur supplémentaire : 135°.
    let (mut h, _) = setup(&shapes);
    let (a, b) = (h.screen(30.0, 0.0), h.screen(20.0, 20.0));
    let at = h.screen(-10.0, 25.0);
    let c = dimension(&mut h, &[a, b], at);
    assert_eq!(c.kind_name(), "angle");
    let s = h.sketch_named("S");
    let v = s.measure(&c).expect("measure").abs();
    assert!((v.to_degrees() - 135.0).abs() < 1e-6, "{}", v.to_degrees());
}

#[test]
fn single_line_length_or_inclination_from_the_kind_bar() {
    let (mut h, _) = setup(&[line([0.0, 0.0], [30.0, 10.0])]);
    let (a, at) = (h.screen(15.0, 5.0), h.screen(20.0, 2.0));
    let c = dimension(&mut h, &[a], at);
    assert_eq!(c.kind_name(), "distance");
    // Au-dessus : horizontale.
    let at = h.screen(15.0, 20.0);
    let c = dimension(&mut h, &[a], at);
    assert_eq!(c.kind_name(), "horizontal-distance");
    // R-110 : l'inclinaison est proposée et choisie dans la barre des types.
    let before = ids(&h);
    pick_all(&mut h, &[a]);
    let s = h.sketch_named("S");
    let kinds = h.wb.dim_tool.kinds(&s);
    assert!(kinds.contains(&DimensionKind::Angle), "{kinds:?}");
    h.wb.dim_tool.set_kind(&s, Some(DimensionKind::Angle));
    let at = h.screen(20.0, -8.0);
    place(&mut h, at);
    assert_eq!(added(&h, &before).0.kind_name(), "inclination");
}

#[test]
fn circle_alone_diameter_or_radius() {
    let (mut h, _) = setup(&[circle([0.0, 0.0], 10.0)]);
    let (a, at) = (h.screen(10.0, 0.0), h.screen(20.0, 15.0));
    let c = dimension(&mut h, &[a], at);
    assert_eq!(c.kind_name(), "diameter");
    let before = ids(&h);
    pick_all(&mut h, &[a]);
    let s = h.sketch_named("S");
    h.wb.dim_tool.set_kind(&s, Some(DimensionKind::Radius));
    let at = h.screen(-20.0, 15.0);
    place(&mut h, at);
    assert_eq!(added(&h, &before).0.kind_name(), "radius");
}

#[test]
fn arc_alone_angle_inside_its_sector_radius_outside() {
    let (mut h, _) = setup(&[arc([0.0, 0.0], [10.0, 0.0], [0.0, 10.0])]);
    let a = h.screen(10.0 * 0.5f64.sqrt(), 10.0 * 0.5f64.sqrt());
    let at = h.screen(3.0, 3.0);
    let c = dimension(&mut h, &[a], at);
    assert_eq!(c.kind_name(), "arc-angle");
    let at = h.screen(15.0, 15.0);
    let c = dimension(&mut h, &[a], at);
    assert_eq!(c.kind_name(), "radius");
}

#[test]
fn point_arc_and_line_arc() {
    let (mut h, _) = setup(&[
        arc([0.0, 0.0], [10.0, 0.0], [0.0, 10.0]),
        point([30.0, 20.0]),
        line([-10.0, -10.0], [30.0, -10.0]),
    ]);
    let on_arc = h.screen(10.0 * 0.5f64.sqrt(), 10.0 * 0.5f64.sqrt());
    let (p, at) = (h.screen(30.0, 20.0), h.screen(12.0, 18.0));
    let c = dimension(&mut h, &[p, on_arc], at);
    assert_eq!(c.kind_name(), "distance");
    let (l, at) = (h.screen(20.0, -10.0), h.screen(25.0, -3.0));
    let c = dimension(&mut h, &[on_arc, l], at);
    assert_eq!(c.kind_name(), "point-line-distance");
}

#[test]
fn nearest_and_farthest_edges_from_the_kind_bar() {
    for (kind, max) in [
        (DimensionKind::MinDistance, false),
        (DimensionKind::MaxDistance, true),
    ] {
        let (mut h, _) = setup(&[circle([0.0, 0.0], 5.0), line([-10.0, -15.0], [20.0, -15.0])]);
        let before = ids(&h);
        let (a, b) = (h.screen(0.0, 5.0), h.screen(10.0, -15.0));
        pick_all(&mut h, &[a, b]);
        let s = h.sketch_named("S");
        assert!(h.wb.dim_tool.kinds(&s).contains(&kind));
        h.wb.dim_tool.set_kind(&s, Some(kind));
        let at = h.screen(15.0, -5.0);
        place(&mut h, at);
        let (c, _) = added(&h, &before);
        match c {
            Constraint::EdgeDistance { max: m, value, .. } => {
                assert_eq!(m, max);
                let expected = if max { 20.0 } else { 10.0 };
                assert!((value - expected).abs() < 1e-6, "{value}");
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn preselection_then_dimension_tool() {
    let (mut h, _) = setup(&[point([10.0, 20.0]), line([0.0, 0.0], [40.0, 0.0])]);
    h.tool = None;
    h.frame(Vec::new());
    h.click(h.screen(25.0, 0.0), PointerButton::Primary);
    h.mods = Modifiers::SHIFT;
    h.click(h.screen(10.0, 20.0), PointerButton::Primary);
    h.mods = Modifiers::NONE;
    assert_eq!(h.wb.sel.len(), 2);
    // D : l'outil Cote reprend la sélection comme ses deux choix.
    h.tool = Some(DIMENSION_TOOL);
    h.frame(Vec::new());
    assert_eq!(h.wb.dim_tool.picks().len(), 2);
    assert!(h.wb.sel.is_empty());
    let before = ids(&h);
    let at = h.screen(30.0, 10.0);
    place(&mut h, at);
    assert_eq!(added(&h, &before).0.kind_name(), "point-line-distance");
}

#[test]
fn a_single_click_on_a_dimension_does_not_edit_it() {
    let (mut h, drawn) = setup(&[line([0.0, 0.0], [30.0, 0.0])]);
    let l = drawn[0]["entities"][0].clone();
    let r = h.exec(
        "sketch.dimension",
        json!({"sketch": "S", "entities": [l], "value": "30 mm", "at": [15.0, 8.0]}),
    );
    let id = r["constraint"].as_u64().expect("constraint") as u32;
    h.frame(Vec::new());
    let at = h.dim_label(id);
    h.click(at, PointerButton::Primary);
    assert!(h.wb.editor.is_none(), "single click: no editor");
    // Clic dans le vide sans choix : rien.
    h.click(h.screen(15.0, -20.0), PointerButton::Primary);
    assert!(h.wb.editor.is_none());
    // Double clic : modification en place.
    h.click(at, PointerButton::Primary);
    h.click(at, PointerButton::Primary);
    assert!(h.wb.editor.is_some());
}

/// A 30 mm line with a driving length dimension; returns the harness and the dimension.
fn dimensioned_line() -> (Harness, u32) {
    let (mut h, drawn) = setup(&[line([0.0, 0.0], [30.0, 0.0])]);
    let l = drawn[0]["entities"][0].clone();
    let r = h.exec(
        "sketch.dimension",
        json!({"sketch": "S", "entities": [l], "value": "30 mm", "at": [15.0, 8.0]}),
    );
    h.frame(Vec::new());
    (h, r["constraint"].as_u64().expect("constraint") as u32)
}

#[test]
fn reference_box_switches_driving_and_reference_in_one_step() {
    let (mut h, id) = dimensioned_line();
    let at = h.dim_label(id);
    h.click(at, PointerButton::Primary);
    h.click(at, PointerButton::Primary);
    let ed = h.wb.editor.as_mut().expect("editor");
    assert!(!ed.reference);
    ed.reference = true;
    ed.focus = true;
    let before = h.undo_count();
    h.frame(Vec::new());
    h.key(Key::Enter);
    assert!(h.wb.editor.is_none(), "{:?}", h.wb.editor);
    assert_eq!(h.undo_count(), before + 1);
    assert!(h.sketch_named("S").is_driven(ConstraintId(id)));
    // Et retour en pilotante, avec une nouvelle valeur.
    h.click(at, PointerButton::Primary);
    h.click(at, PointerButton::Primary);
    let ed = h.wb.editor.as_mut().expect("editor");
    assert!(ed.reference);
    ed.reference = false;
    ed.text = "42".into();
    ed.focus = true;
    h.frame(Vec::new());
    h.key(Key::Enter);
    assert!(h.wb.editor.is_none(), "{:?}", h.wb.editor);
    assert_eq!(h.undo_count(), before + 2);
    let s = h.sketch_named("S");
    assert!(!s.is_driven(ConstraintId(id)));
    let line = s
        .entities()
        .find(|(_, e)| matches!(e.kind, gustave_sketch::EntityKind::Line { .. }))
        .expect("line")
        .0;
    assert!((line_len(&s, line.0) - 42.0).abs() < 1e-6);
    // Entrée sans changement : l'éditeur se ferme, rien n'est appliqué.
    h.click(at, PointerButton::Primary);
    h.click(at, PointerButton::Primary);
    h.wb.editor.as_mut().expect("editor").focus = true;
    h.frame(Vec::new());
    h.key(Key::Enter);
    assert!(h.wb.editor.is_none());
    assert_eq!(h.undo_count(), before + 2);
}

#[test]
fn right_click_on_a_dimension_opens_its_menu() {
    let (mut h, id) = dimensioned_line();
    let at = h.dim_label(id);
    h.click(at, PointerButton::Secondary);
    assert_eq!(h.wb.dim_menu.map(|(d, _)| d.constraint), Some(id));
    assert_eq!(h.tool, Some(DIMENSION_TOOL), "the menu does not leave the tool");
    h.key(Key::Escape);
    assert!(h.wb.dim_menu.is_none());
    assert_eq!(h.tool, Some(DIMENSION_TOOL));
}

#[test]
fn constraint_symbols_are_selectable_and_deletable() {
    let (mut h, drawn) = setup(&[line([0.0, 0.0], [30.0, 5.0])]);
    let l = drawn[0]["entities"][0].clone();
    let r = h.exec(
        "sketch.constrain",
        json!({"sketch": "S", "kind": "horizontal", "entities": [l]}),
    );
    let _ = r;
    h.tool = None;
    h.frame(Vec::new());
    let scenes = sketch_scenes(h.host.doc());
    let g = gustave_canvas2d::display::glyph_layouts(&scenes[0], &h.wb.view.transform);
    assert_eq!(g.len(), 1, "one symbol for the horizontal constraint");
    let at = egui::pos2(g[0].center.x, g[0].center.y);
    h.click(at, PointerButton::Primary);
    assert_eq!(h.wb.sel_dims.len(), 1, "{:?}", h.wb.script_state());
    let before = h.undo_count();
    h.key(Key::Delete);
    assert_eq!(h.undo_count(), before + 1);
    assert_eq!(h.sketch_named("S").constraints().count(), 0);
    // Les symboles se masquent : plus rien à pointer.
    h.wb.hide_glyphs = true;
    h.frame(Vec::new());
    assert!(!h.wb.view.glyphs);
}

#[test]
fn over_constraining_constraints_are_designated() {
    let (mut h, drawn) = setup(&[line([0.0, 0.0], [30.0, 0.0])]);
    let l = drawn[0]["entities"][0].clone();
    h.exec(
        "sketch.dimension",
        json!({"sketch": "S", "entities": [l], "value": "30 mm"}),
    );
    // Une seconde cote pilotante de la même longueur, forcée par l'opération bas niveau.
    let s = h.sketch_named("S");
    let (_, c) = s.constraints().next().expect("dimension");
    let c = c.clone();
    let r = h.host.execute(
        "sketch.add_constraint",
        json!({"sketch": "S", "constraint": c}),
        ExecOptions::default(),
    );
    assert!(r.is_ok(), "{r:?}");
    h.frame(Vec::new());
    let scenes = sketch_scenes(h.host.doc());
    assert!(!scenes[0].faulty.is_empty(), "faulty constraints are designated");
}

#[test]
fn constraint_button_without_selection_explains_then_opens_the_menu() {
    let (mut h, _) = setup(&[line([0.0, 0.0], [30.0, 5.0])]);
    h.tool = None;
    h.frame(Vec::new());
    h.wb.request_constrain();
    h.frame(Vec::new());
    assert!(!h.wb.constrain_menu);
    assert!(
        h.toasts
            .items()
            .iter()
            .any(|t| t.text == Msg::SkConstrainNeedSelection.text()),
        "toast"
    );
    h.click(h.screen(15.0, 2.5), PointerButton::Primary);
    h.wb.request_constrain();
    h.frame(Vec::new());
    assert!(h.wb.constrain_menu);
    let (_, rows) = h.wb.constrain_rows.clone().expect("rows");
    let horizontal = rows
        .iter()
        .find(|(k, _, _)| *k == ConstrainKind::Horizontal)
        .expect("horizontal row");
    assert!(horizontal.2.is_none(), "horizontal applies to a line");
    let tangent = rows
        .iter()
        .find(|(k, _, _)| *k == ConstrainKind::Tangent)
        .expect("tangent row");
    assert!(tangent.2.is_some(), "tangent needs a circle");
}

#[test]
fn deleting_entities_of_a_used_sketch_takes_the_selected_dimensions() {
    let mut h = Harness::new(None);
    h.exec("sketch.create", json!({"name": "S"}));
    h.exec(
        "sketch.rectangle",
        json!({"sketch": "S", "corner": [0, 0], "width": "60 mm", "height": "40 mm"}),
    );
    let c = h.exec(
        "sketch.add_circle",
        json!({"sketch": "S", "center": [30, 20], "radius": 5}),
    )["entity"]
        .as_u64()
        .expect("circle") as u32;
    let d = h.exec(
        "sketch.dimension",
        json!({"sketch": "S", "entities": [c], "kind": "diameter", "value": "10 mm",
               "at": [45.0, 32.0]}),
    )["constraint"]
        .as_u64()
        .expect("dimension") as u32;
    h.exec("design.extrude", json!({"profile": "S", "distance": 10}));
    h.frame(Vec::new());
    h.frame(Vec::new());
    // La cote d'abord, puis le cercle avec Maj (R-121).
    let label = h.dim_label(d);
    h.click(label, PointerButton::Primary);
    h.mods = Modifiers::SHIFT;
    h.click(h.screen(25.0, 20.0), PointerButton::Primary);
    h.mods = Modifiers::NONE;
    assert_eq!(
        (h.wb.sel.len(), h.wb.sel_dims.len()),
        (1, 1),
        "{:?}",
        h.wb.script_state()
    );
    h.key(Key::Delete);
    let t = h.wb.take_remove_request().expect("impact dialog");
    assert_eq!(t.entities, vec![c]);
    assert_eq!(t.constraints, vec![d]);
}
