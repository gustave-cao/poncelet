// Tests de session de la revue doc 19, vague de contrôle, lot B (esquisse).
//
// Le tableau des paires de l'outil Cote du testeur (rapport ESQ2, 34 lignes) est rejoué
// ici en entier, **une paire = un test** (`pair_NN_…`), axes compris : choix des entités
// par des clics naturels sur une esquisse créée comme dans l'application
// (`design.sketch.create`, donc avec son origine et ses axes), déplacement du curseur,
// clic de pose, Entrée ; une étape d'annulation par cote. Les paires « face » rejouent la
// démo (esquisse sur la face du dessus de la plaque, arêtes projetées). Suivent les
// autres entrées du lot B (R-1109 à R-1125).

use super::*;
use gustave_sketch::{Constraint, EntityId, EntityKind};

/// A dimension-tool session on sketch `S` (XY, with origin and axes) holding `shapes`;
/// returns the harness and the `sketch.draw` results.
fn setup(shapes: &[serde_json::Value]) -> (Harness, Vec<serde_json::Value>) {
    let mut h = Harness::new(Some(DIMENSION_TOOL));
    h.exec("design.sketch.create", json!({"name": "S", "references": true}));
    let drawn = shapes
        .iter()
        .map(|shape| h.exec("sketch.draw", json!({"sketch": "S", "shape": shape})))
        .collect();
    let id = h.host.doc().by_name("S").expect("sketch").id.to_string();
    h.selection = Selection {
        object: Some(id),
        entity: None,
    };
    h.frame(Vec::new());
    h.frame(Vec::new());
    // Cadrage fixe : 5 px/mm, origine au centre de la vue (mêmes positions écran quel
    // que soit l'encombrement des formes).
    h.wb.view.transform = gustave_canvas2d::transform::ViewTransform {
        scale: 5.0,
        origin_x: 400.0,
        origin_y: 300.0,
    };
    h.wb.view.fit_pending = false;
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

/// World point (mm) of the sketch plane.
type W = [f64; 2];

fn w(x: f64, y: f64) -> W {
    [x, y]
}

/// Screen position of a world point in the current view.
fn sp(h: &Harness, p: W) -> egui::Pos2 {
    h.screen(p[0], p[1])
}

/// Clicks the world point `p`.
fn click_w(h: &mut Harness, p: W) {
    let at = sp(h, p);
    h.click(at, PointerButton::Primary);
}

/// The world point `dx`, `dy` pixels away from `p` on screen.
fn px(h: &Harness, p: W, dx: f64, dy: f64) -> W {
    let k = h.wb.view.transform.scale;
    [p[0] + dx / k, p[1] - dy / k]
}

/// Picks every position of `picks` with the dimension tool; checks the picked entities.
fn pick_all(h: &mut Harness, picks: &[W]) {
    for p in picks {
        click_w(h, *p);
    }
    assert_eq!(
        h.wb.dim_tool.picks().len(),
        picks.len(),
        "{:?}",
        h.wb.script_state()
    );
}

/// Moves to `at` (the ghost follows), clicks there and validates the value editor with
/// Enter (a refused driving dimension becomes a reference one); exactly one undo step.
fn place(h: &mut Harness, at: W) {
    let at = sp(h, at);
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(Vec::new());
    assert!(h.wb.dim_preview.is_some(), "ghost: {:?}", h.wb.script_state());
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

fn ids(h: &Harness, sketch: &str) -> Vec<u32> {
    h.sketch_named(sketch)
        .constraints()
        .map(|(id, _)| id.0)
        .collect()
}

/// The constraint added since `before`, with its measured value.
fn added(h: &Harness, sketch: &str, before: &[u32]) -> (Constraint, f64) {
    let s = h.sketch_named(sketch);
    let (_, c) = s
        .constraints()
        .find(|(id, _)| !before.contains(&id.0))
        .expect("new dimension");
    let v = s.measure(c).expect("measure");
    (c.clone(), v)
}

/// Full pair session on `S`: picks, placement, validation; the new constraint and its
/// value (mm or radians).
fn dimension(h: &mut Harness, picks: &[W], at: W) -> (Constraint, f64) {
    let before = ids(h, "S");
    pick_all(h, picks);
    place(h, at);
    added(h, "S", &before)
}

/// Same as [`dimension`] with a kind imposed in the « Type de cote » bar.
fn dimension_kind(
    h: &mut Harness,
    picks: &[W],
    kind: DimensionKind,
    at: W,
) -> (Constraint, f64) {
    let name = selected_sketch(h);
    let before = ids(h, &name);
    pick_all(h, picks);
    let s = h.sketch_named(&name);
    let offered = h.wb.dim_tool.kinds(&s);
    assert!(offered.contains(&kind), "{kind:?} not in {offered:?}");
    h.wb.dim_tool.set_kind(&s, Some(kind));
    place(h, at);
    added(h, &name, &before)
}

/// Name of the sketch selected in the harness (the one being edited).
fn selected_sketch(h: &Harness) -> String {
    let id = h.selection.object.clone().expect("selected sketch");
    h.host
        .doc()
        .objects()
        .find(|o| o.id.to_string() == id)
        .expect("object")
        .name
        .clone()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Entity id of the X (`false`) or Y (`true`) axis of sketch `name`.
fn axis(h: &Harness, name: &str, vertical: bool) -> u32 {
    let key = if vertical {
        gustave_sketch::EXTERNAL_Y_AXIS
    } else {
        gustave_sketch::EXTERNAL_X_AXIS
    };
    h.sketch_named(name).external(key).expect("axis").0
}

/// Id of the external origin point of sketch `name`.
fn origin(h: &Harness, name: &str) -> u32 {
    h.sketch_named(name)
        .external(gustave_sketch::EXTERNAL_ORIGIN)
        .expect("origin")
        .0
}

// ---------------------------------------------------------------------------------------
// Tableau des paires (une ligne du tableau du testeur = un test).
// ---------------------------------------------------------------------------------------

#[test]
fn pair_01_point_point_aligned_and_horizontal_forced() {
    let (mut h, _) = setup(&[point([-20.0, -10.0]), point([10.0, 10.0])]);
    let (a, b) = (w(-20.0, -10.0), w(10.0, 10.0));
    let (c, v) = dimension(&mut h, &[a, b], w(-12.0, 8.0));
    assert_eq!(c.kind_name(), "distance");
    assert!(close(v, 1300f64.sqrt()), "{v}");
    let (c, v) = dimension_kind(&mut h, &[a, b], DimensionKind::Horizontal, w(-5.0, 20.0));
    assert_eq!(c.kind_name(), "horizontal-distance");
    assert!(close(v.abs(), 30.0), "{v}");
}

#[test]
fn pair_02_point_line() {
    let (mut h, _) = setup(&[point([10.0, 20.0]), line([-20.0, -10.0], [30.0, -10.0])]);
    let (a, b) = (w(10.0, 20.0), w(20.0, -10.0));
    let (c, v) = dimension(&mut h, &[a, b], w(25.0, 5.0));
    assert_eq!(c.kind_name(), "point-line-distance");
    assert!(close(v, 30.0), "{v}");
}

#[test]
fn pair_03_end_point_and_another_line() {
    let (mut h, _) = setup(&[
        line([-20.0, -10.0], [-20.0, 20.0]),
        line([-10.0, -10.0], [30.0, -10.0]),
    ]);
    let (a, b) = (w(-20.0, 20.0), w(20.0, -10.0));
    let (c, v) = dimension(&mut h, &[a, b], w(10.0, 12.0));
    assert_eq!(c.kind_name(), "point-line-distance");
    assert!(close(v, 30.0), "{v}");
}

#[test]
fn pair_04_line_and_its_own_end_point_give_the_length() {
    let (mut h, _) = setup(&[line([-20.0, -10.0], [10.0, 0.0])]);
    let (a, b) = (w(-5.0, -5.0), w(10.0, 0.0));
    let (c, v) = dimension(&mut h, &[a, b], w(15.0, -15.0));
    assert_eq!(c.kind_name(), "distance");
    assert!(close(v, 1000f64.sqrt()), "{v}");
}

#[test]
fn pair_05_point_circle_edge_centre_nearest_farthest() {
    let shapes = [circle([-20.0, -10.0], 10.0), point([20.0, 20.0])];
    let d = 2500f64.sqrt();
    for (kind, expected) in [
        (None, d),
        (Some(DimensionKind::MinDistance), d - 10.0),
        (Some(DimensionKind::MaxDistance), d + 10.0),
    ] {
        let (mut h, _) = setup(&shapes);
        let (a, b, at) = (w(20.0, 20.0), w(-20.0, 0.0), w(-8.0, 18.0));
        let (_, v) = match kind {
            None => dimension(&mut h, &[a, b], at),
            Some(k) => dimension_kind(&mut h, &[a, b], k, at),
        };
        assert!(close(v, expected), "{kind:?}: {v}");
    }
}

#[test]
fn pair_06_point_circle_centre() {
    let (mut h, _) = setup(&[circle([-20.0, -10.0], 5.0), point([20.0, 20.0])]);
    let (a, b) = (w(20.0, 20.0), w(-20.0, -10.0));
    let (c, v) = dimension(&mut h, &[a, b], w(-8.0, 18.0));
    assert_eq!(c.kind_name(), "distance");
    assert!(close(v, 50.0), "{v}");
}

#[test]
fn pair_07_point_and_centre_of_a_circle_with_a_diameter() {
    let (mut h, drawn) = setup(&[circle([-20.0, -10.0], 5.0), point([20.0, 20.0])]);
    let c0 = drawn[0]["entities"][0].clone();
    h.exec(
        "sketch.dimension",
        json!({"sketch": "S", "entities": [c0], "kind": "diameter"}),
    );
    h.frame(Vec::new());
    let (a, b) = (w(20.0, 20.0), w(-20.0, -10.0));
    let (c, v) = dimension(&mut h, &[a, b], w(-8.0, 18.0));
    assert_eq!(c.kind_name(), "distance");
    assert!(close(v, 50.0), "{v}");
}

#[test]
fn pair_08_circle_line_centre_and_farthest() {
    let shapes = [circle([-10.0, 20.0], 5.0), line([-30.0, -10.0], [30.0, -10.0])];
    let (mut h, _) = setup(&shapes);
    let (a, b, at) = (w(-10.0, 25.0), w(20.0, -10.0), w(20.0, 10.0));
    let (c, v) = dimension(&mut h, &[a, b], at);
    assert_eq!(c.kind_name(), "point-line-distance");
    assert!(close(v, 30.0), "{v}");
    let (_, v) = dimension_kind(&mut h, &[a, b], DimensionKind::MaxDistance, at);
    assert!(close(v, 35.0), "{v}");
}

#[test]
fn pair_09_circle_circle_centres_and_nearest_edges() {
    let shapes = [circle([-20.0, 0.0], 5.0), circle([20.0, 0.0], 4.0)];
    let (mut h, _) = setup(&shapes);
    let (a, b, at) = (w(-20.0, 5.0), w(20.0, 4.0), w(30.0, 12.0));
    let (c, v) = dimension(&mut h, &[a, b], at);
    assert_eq!(c.kind_name(), "distance");
    assert!(close(v, 40.0), "{v}");
    let (_, v) = dimension_kind(&mut h, &[a, b], DimensionKind::MinDistance, at);
    assert!(close(v, 31.0), "{v}");
}

#[test]
fn pair_10_circle_circle_second_click_six_pixels_off() {
    let (mut h, _) = setup(&[circle([-20.0, 0.0], 5.0), circle([20.0, 10.0], 5.0)]);
    let a = px(&h, w(-25.0, 0.0), -6.0, 0.0);
    let b = px(&h, w(25.0, 10.0), 6.0, 0.0);
    let (c, v) = dimension(&mut h, &[a, b], w(5.0, 2.0));
    assert_eq!(c.kind_name(), "distance");
    assert!(close(v, 1700f64.sqrt()), "{v}");
}

#[test]
fn pair_11_parallel_lines() {
    let (mut h, _) = setup(&[
        line([-20.0, -10.0], [20.0, -10.0]),
        line([-20.0, 15.0], [20.0, 15.0]),
    ]);
    let (a, b) = (w(10.0, -10.0), w(10.0, 15.0));
    let (c, v) = dimension(&mut h, &[a, b], w(28.0, 2.0));
    assert_eq!(c.kind_name(), "point-line-distance");
    assert!(close(v, 25.0), "{v}");
}

#[test]
fn pair_12_crossing_lines_angle() {
    let (mut h, _) = setup(&[
        line([-20.0, -10.0], [20.0, -10.0]),
        line([-20.0, -10.0], [10.0, 20.0]),
    ]);
    let (a, b) = (w(10.0, -10.0), w(0.0, 10.0));
    let (c, v) = dimension(&mut h, &[a, b], w(5.0, 0.0));
    assert_eq!(c.kind_name(), "angle");
    assert!(close(v.abs().to_degrees(), 45.0), "{}", v.to_degrees());
}

#[test]
fn pair_13_single_line_length_and_inclination() {
    let (mut h, _) = setup(&[line([-20.0, -10.0], [10.0, 0.0])]);
    let a = w(-5.0, -5.0);
    let (c, v) = dimension(&mut h, &[a], w(15.0, -15.0));
    assert_eq!(c.kind_name(), "distance");
    assert!(close(v, 1000f64.sqrt()), "{v}");
    let (c, v) = dimension_kind(&mut h, &[a], DimensionKind::Angle, w(20.0, 10.0));
    assert_eq!(c.kind_name(), "inclination");
    assert!(close(v.to_degrees(), (1f64 / 3.0).atan().to_degrees()), "{v}");
}

#[test]
fn pair_14_single_circle_diameter_and_radius() {
    let (mut h, _) = setup(&[circle([-10.0, 0.0], 8.0)]);
    let a = w(-2.0, 0.0);
    let (c, v) = dimension(&mut h, &[a], w(10.0, 15.0));
    assert_eq!(c.kind_name(), "diameter");
    assert!(close(v, 16.0), "{v}");
    let (c, v) = dimension_kind(&mut h, &[a], DimensionKind::Radius, w(-30.0, 15.0));
    assert_eq!(c.kind_name(), "radius");
    assert!(close(v, 8.0), "{v}");
}

#[test]
fn pair_15_single_arc_radius_angle_diameter() {
    let shape = arc([-10.0, -10.0], [10.0, -10.0], [-10.0, 10.0]);
    let (mut h, _) = setup(&[shape]);
    let on_arc = w(-10.0 + 20.0 * 0.5f64.sqrt(), -10.0 + 20.0 * 0.5f64.sqrt());
    let (c, v) = dimension(&mut h, &[on_arc], w(-4.0, -4.0));
    assert_eq!(c.kind_name(), "arc-angle");
    assert!(close(v.to_degrees(), 90.0), "{}", v.to_degrees());
    let (c, v) = dimension(&mut h, &[on_arc], w(15.0, 15.0));
    assert_eq!(c.kind_name(), "radius");
    assert!(close(v, 20.0), "{v}");
    let (c, v) = dimension_kind(&mut h, &[on_arc], DimensionKind::Diameter, w(20.0, 5.0));
    assert_eq!(c.kind_name(), "diameter");
    assert!(close(v, 40.0), "{v}");
}

#[test]
fn pair_16_point_arc() {
    let (mut h, _) = setup(&[
        arc([-20.0, -10.0], [-10.0, -10.0], [-20.0, 0.0]),
        point([20.0, 20.0]),
    ]);
    let on_arc = w(-20.0 + 10.0 * 0.5f64.sqrt(), -10.0 + 10.0 * 0.5f64.sqrt());
    let (c, v) = dimension(&mut h, &[w(20.0, 20.0), on_arc], w(-5.0, 18.0));
    assert_eq!(c.kind_name(), "distance");
    assert!(close(v, 50.0), "{v}");
}

#[test]
fn pair_17_line_arc_centre_and_nearest() {
    let shapes = [
        arc([-10.0, 10.0], [0.0, 10.0], [-10.0, 20.0]),
        line([-30.0, -10.0], [30.0, -10.0]),
    ];
    let (mut h, _) = setup(&shapes);
    let on_arc = w(-10.0 + 10.0 * 0.5f64.sqrt(), 10.0 + 10.0 * 0.5f64.sqrt());
    let (l, at) = (w(20.0, -10.0), w(20.0, 5.0));
    let (c, v) = dimension(&mut h, &[l, on_arc], at);
    assert_eq!(c.kind_name(), "point-line-distance");
    assert!(close(v, 20.0), "{v}");
    let (_, v) = dimension_kind(&mut h, &[l, on_arc], DimensionKind::MinDistance, at);
    assert!(close(v, 10.0), "{v}");
}

#[test]
fn pair_18_arc_circle() {
    let (mut h, _) = setup(&[
        arc([-20.0, -10.0], [-10.0, -10.0], [-20.0, 0.0]),
        circle([20.0, 20.0], 5.0),
    ]);
    let on_arc = w(-20.0 + 10.0 * 0.5f64.sqrt(), -10.0 + 10.0 * 0.5f64.sqrt());
    let (c, v) = dimension(&mut h, &[on_arc, w(20.0, 25.0)], w(-5.0, 18.0));
    assert_eq!(c.kind_name(), "distance");
    assert!(close(v, 50.0), "{v}");
}

#[test]
fn pair_19_point_origin() {
    let (mut h, _) = setup(&[point([15.0, 20.0])]);
    let o = origin(&h, "S");
    let (a, b) = (w(15.0, 20.0), w(0.0, 0.0));
    pick_all(&mut h, &[a, b]);
    assert_eq!(h.wb.dim_tool.picks()[1], o);
    h.key(Key::Escape);
    let (c, v) = dimension(&mut h, &[a, b], w(2.0, 18.0));
    assert_eq!(c.kind_name(), "distance");
    assert!(close(v, 25.0), "{v}");
}

#[test]
fn pair_20_circle_origin() {
    let (mut h, _) = setup(&[circle([-15.0, 20.0], 5.0)]);
    let (a, b) = (w(-15.0, 25.0), w(0.0, 0.0));
    let (c, v) = dimension(&mut h, &[a, b], w(-14.0, 6.0));
    assert_eq!(c.kind_name(), "distance");
    assert!(close(v, 25.0), "{v}");
}

#[test]
fn pair_21_end_point_origin() {
    let (mut h, _) = setup(&[line([20.0, 15.0], [30.0, 25.0])]);
    let (a, b) = (w(20.0, 15.0), w(0.0, 0.0));
    let (c, v) = dimension(&mut h, &[a, b], w(6.0, 14.0));
    assert_eq!(c.kind_name(), "distance");
    assert!(close(v, 25.0), "{v}");
}

// R-1108 : les axes X et Y se pointent partout le long de la droite, et le clic sur
// l'axe n'est jamais pris pour « le vide » (qui poserait la cote de la 1ʳᵉ entité).
#[test]
fn pair_22a_point_x_axis() {
    let (mut h, _) = setup(&[point([15.0, 20.0])]);
    let x = axis(&h, "S", false);
    let (a, b) = (w(15.0, 20.0), w(-40.0, 0.0));
    pick_all(&mut h, &[a, b]);
    assert_eq!(h.wb.dim_tool.picks()[1], x, "the X axis is picked");
    assert!(h.wb.editor.is_none(), "a click on the axis is not a click in empty space");
    h.key(Key::Escape);
    let (c, v) = dimension(&mut h, &[a, b], w(25.0, 8.0));
    assert_eq!(c.kind_name(), "point-line-distance");
    assert!(close(v, 20.0), "{v}");
}

#[test]
fn pair_22b_point_y_axis() {
    let (mut h, _) = setup(&[point([15.0, 20.0])]);
    let y = axis(&h, "S", true);
    let (a, b) = (w(15.0, 20.0), w(0.0, -40.0));
    pick_all(&mut h, &[a, b]);
    assert_eq!(h.wb.dim_tool.picks()[1], y, "the Y axis is picked");
    h.key(Key::Escape);
    let (c, v) = dimension(&mut h, &[a, b], w(8.0, 30.0));
    assert_eq!(c.kind_name(), "point-line-distance");
    assert!(close(v, 15.0), "{v}");
}

#[test]
fn pair_23_line_x_axis_angle_or_distance() {
    // Oblique : l'angle avec l'axe X ; le clic sur l'axe n'ouvre pas l'éditeur de la
    // longueur de la ligne (constat ESQ2-2).
    let (mut h, _) = setup(&[line([10.0, 10.0], [30.0, 30.0])]);
    let x = axis(&h, "S", false);
    let (l, ax) = (w(20.0, 20.0), w(-40.0, 0.0));
    pick_all(&mut h, &[l, ax]);
    assert_eq!(h.wb.dim_tool.picks(), &[h.wb.dim_tool.picks()[0], x]);
    assert!(h.wb.editor.is_none(), "{:?}", h.wb.editor);
    h.key(Key::Escape);
    let (c, v) = dimension(&mut h, &[l, ax], w(30.0, 8.0));
    assert_eq!(c.kind_name(), "angle");
    let deg = v.abs().to_degrees();
    assert!(close(deg, 45.0) || close(deg, 135.0), "{deg}");
    // Parallèle : la distance à l'axe.
    let (mut h, _) = setup(&[line([-20.0, 12.0], [20.0, 12.0])]);
    let (l, ax) = (w(10.0, 12.0), w(-40.0, 0.0));
    let (c, v) = dimension(&mut h, &[l, ax], w(30.0, 6.0));
    assert_eq!(c.kind_name(), "point-line-distance");
    assert!(close(v, 12.0), "{v}");
}

// ---------------------------------------------------------------------------------------
// Paires sur la face du dessus de la plaque de la démo (arêtes projetées).
// ---------------------------------------------------------------------------------------

/// The demo document with a sketch `F` on the top face of the plate (80 × 40 mm, Ø12
/// hole at (40, 20), 6 mm fillets) holding a circle of radius 3 at (60, 25); the view
/// shows the plate at 5 px/mm with the face origin at the bottom-left of the view.
fn face_setup() -> Harness {
    let mut h = Harness::new(Some(DIMENSION_TOOL));
    h.host = crate::demo::demo_host();
    h.host.wait_idle();
    h.exec(
        "design.sketch.create",
        json!({"name": "F", "face": "Plaque/end", "references": true}),
    );
    h.exec(
        "sketch.draw",
        json!({"sketch": "F", "shape": {"circle": {"center": [60, 25], "radius": 3}}}),
    );
    h.host.wait_idle();
    let id = h.host.doc().by_name("F").expect("sketch").id.to_string();
    h.selection = Selection {
        object: Some(id),
        entity: None,
    };
    h.frame(Vec::new());
    h.frame(Vec::new());
    h.wb.view.transform = gustave_canvas2d::transform::ViewTransform {
        scale: 5.0,
        origin_x: 200.0,
        origin_y: 400.0,
    };
    h.wb.view.fit_pending = false;
    h.frame(Vec::new());
    h
}

/// Projected edge of sketch `F` whose geometry satisfies `pred`.
fn face_ref(h: &Harness, pred: impl Fn(&gustave_sketch::Sketch, u32) -> bool) -> u32 {
    let s = h.sketch_named("F");
    s.externals()
        .into_iter()
        .map(|(e, _)| e.0)
        .find(|e| pred(&s, *e))
        .expect("projected edge")
}

/// Full pair session on `F`.
fn face_dimension(
    h: &mut Harness,
    picks: &[W],
    kind: Option<DimensionKind>,
    at: W,
) -> (Constraint, f64) {
    match kind {
        Some(k) => dimension_kind(h, picks, k, at),
        None => {
            let before = ids(h, "F");
            pick_all(h, picks);
            place(h, at);
            added(h, "F", &before)
        }
    }
}

#[test]
fn pair_24_face_circle_right_projected_edge_typed_value() {
    let mut h = face_setup();
    let right = face_ref(&h, |s, e| {
        s.line(gustave_sketch::LineId(EntityId(e)))
            .is_ok_and(|(a, b)| close(a.x, 80.0) && close(b.x, 80.0))
    });
    let (c, e) = (w(63.0, 25.0), w(80.0, 20.0));
    let before = ids(&h, "F");
    pick_all(&mut h, &[c, e]);
    assert_eq!(h.wb.dim_tool.picks()[1], right);
    let at = sp(&h, w(70.0, 33.0));
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(Vec::new());
    h.click(at, PointerButton::Primary);
    // La valeur tapée remplace la mesure : le cercle se place à 12 mm du bord.
    let ed = h.wb.editor.as_mut().expect("editor");
    ed.text = "12".into();
    ed.focus = true;
    h.frame(Vec::new());
    h.key(Key::Enter);
    assert!(h.wb.editor.is_none(), "{:?}", h.wb.editor);
    let (c, v) = added(&h, "F", &before);
    assert_eq!(c.kind_name(), "point-line-distance");
    assert!(close(v, 12.0), "{v}");
    let s = h.sketch_named("F");
    let circle = s
        .entities()
        .find(|(_, e)| !e.is_external() && matches!(e.kind, EntityKind::Circle { .. }))
        .expect("circle")
        .0;
    let (centre, _) = s.circle(gustave_sketch::CircleId(circle)).expect("circle");
    assert!(close(centre.x, 68.0), "{centre:?}");
}

#[test]
fn pair_25_face_circle_projected_hole_edge() {
    let mut h = face_setup();
    let (c, hole) = (w(63.0, 25.0), w(46.0, 20.0));
    let (c0, v) = face_dimension(&mut h, &[c, hole], None, w(66.0, 33.0));
    assert_eq!(c0.kind_name(), "distance");
    assert!(close(v, 425f64.sqrt()), "{v}");
}

#[test]
fn pair_26_face_circle_projected_fillet_arc() {
    let mut h = face_setup();
    // Congé du coin haut droit : centre (74, 34), rayon 6.
    let on = w(74.0 + 6.0 * 0.5f64.sqrt(), 34.0 + 6.0 * 0.5f64.sqrt());
    let (c, v) = face_dimension(
        &mut h,
        &[w(63.0, 25.0), on],
        Some(DimensionKind::Horizontal),
        w(68.0, 45.0),
    );
    assert_eq!(c.kind_name(), "horizontal-distance");
    assert!(close(v.abs(), 14.0), "{v}");
}

#[test]
fn pair_27_face_circle_bottom_projected_edge() {
    let mut h = face_setup();
    let (c, e) = (w(63.0, 25.0), w(40.0, 0.0));
    let (c0, v) = face_dimension(&mut h, &[c, e], None, w(66.0, 12.0));
    assert_eq!(c0.kind_name(), "point-line-distance");
    assert!(close(v, 25.0), "{v}");
}

#[test]
fn pair_28_face_centre_face_origin() {
    let mut h = face_setup();
    let (c, o) = (w(60.0, 25.0), w(0.0, 0.0));
    // Le centre du cercle (et non le cercle) : clic au centre.
    let before = ids(&h, "F");
    pick_all(&mut h, &[c, o]);
    let s = h.sketch_named("F");
    assert!(
        s.entity(EntityId(h.wb.dim_tool.picks()[0]))
            .is_some_and(|e| matches!(e.kind, EntityKind::Point { .. }))
    );
    place(&mut h, w(30.0, 20.0));
    let (c0, v) = added(&h, "F", &before);
    assert_eq!(c0.kind_name(), "distance");
    assert!(close(v, 4225f64.sqrt()), "{v}");
}

// R-1109 : deux entités choisies, fantôme affiché ; le clic de pose tombe sur une arête
// projetée : il pose la cote au lieu de recommencer la sélection.
#[test]
fn pair_29_face_centre_fillet_centre_placed_on_an_edge() {
    let mut h = face_setup();
    let s = h.sketch_named("F");
    let fillet_centre = s
        .entities()
        .find(|(id, e)| {
            e.is_external()
                && s.point(gustave_sketch::PointId(*id))
                    .is_ok_and(|p| close(p.x, 74.0) && close(p.y, 34.0))
        })
        .expect("projected fillet centre")
        .0
         .0;
    let (c, f) = (w(60.0, 25.0), w(74.0, 34.0));
    let before = ids(&h, "F");
    pick_all(&mut h, &[c, f]);
    assert_eq!(h.wb.dim_tool.picks()[1], fillet_centre);
    // Clic de pose sur l'arête droite projetée.
    let on_edge = w(80.0, 15.0);
    place(&mut h, on_edge);
    let (c0, v) = added(&h, "F", &before);
    assert!(
        matches!(
            c0.kind_name(),
            "distance" | "horizontal-distance" | "vertical-distance"
        ),
        "{c0:?}"
    );
    assert!(v.abs() > 1.0, "{v}");
    assert!(h.wb.dim_tool.picks().len() <= 2);
}

#[test]
fn pair_30_entity_of_another_sketch_is_not_pickable() {
    let (mut h, _) = setup(&[point([15.0, 20.0])]);
    h.exec("design.sketch.create", json!({"name": "T", "references": true}));
    h.exec(
        "sketch.draw",
        json!({"sketch": "T", "shape": {"line": {"start": [-30, -20], "end": [30, -20]}}}),
    );
    h.frame(Vec::new());
    h.frame(Vec::new());
    pick_all(&mut h, &[w(15.0, 20.0)]);
    // La ligne de T, grisée : un clic dessus ne la choisit pas et ne remet pas la
    // sélection à zéro.
    click_w(&mut h, w(10.0, -20.0));
    assert_eq!(h.wb.dim_tool.picks().len(), 1, "{:?}", h.wb.script_state());
    assert_eq!(h.wb.dim_tool.sketch(), Some("S"));
}

#[test]
fn pair_31_preselection_then_dimension_tool() {
    let (mut h, _) = setup(&[point([10.0, 20.0]), line([-20.0, -10.0], [30.0, -10.0])]);
    h.tool = None;
    h.frame(Vec::new());
    click_w(&mut h, w(20.0, -10.0));
    h.mods = Modifiers::SHIFT;
    click_w(&mut h, w(10.0, 20.0));
    h.mods = Modifiers::NONE;
    assert_eq!(h.wb.sel.len(), 2);
    h.tool = Some(DIMENSION_TOOL);
    h.frame(Vec::new());
    assert_eq!(h.wb.dim_tool.picks().len(), 2);
    let before = ids(&h, "S");
    place(&mut h, w(25.0, 5.0));
    let (c, v) = added(&h, "S", &before);
    assert_eq!(c.kind_name(), "point-line-distance");
    assert!(close(v, 30.0), "{v}");
}

#[test]
fn pair_32_single_click_on_a_dimension_then_double_click() {
    let (mut h, drawn) = setup(&[line([-20.0, -10.0], [20.0, -10.0])]);
    let l = drawn[0]["entities"][0].clone();
    let r = h.exec(
        "sketch.dimension",
        json!({"sketch": "S", "entities": [l], "value": "40 mm", "at": [0.0, -5.0]}),
    );
    let id = r["constraint"].as_u64().expect("constraint") as u32;
    h.frame(Vec::new());
    let at = h.dim_label(id);
    h.click(at, PointerButton::Primary);
    assert!(h.wb.editor.is_none(), "single click: no editor");
    h.click(at, PointerButton::Primary);
    h.click(at, PointerButton::Primary);
    let ed = h.wb.editor.as_ref().expect("double click: editor");
    assert!(matches!(ed.target, EditTarget::Existing { constraint, .. } if constraint == id));
}

#[test]
fn pair_33_redundant_dimension_offers_a_reference() {
    let (mut h, drawn) = setup(&[circle([-10.0, 0.0], 8.0)]);
    let c0 = drawn[0]["entities"][0].clone();
    h.exec(
        "sketch.dimension",
        json!({"sketch": "S", "entities": [c0], "kind": "diameter", "value": "16 mm"}),
    );
    h.frame(Vec::new());
    let before = ids(&h, "S");
    let a = w(-2.0, 0.0);
    pick_all(&mut h, &[a]);
    let s = h.sketch_named("S");
    h.wb.dim_tool.set_kind(&s, Some(DimensionKind::Radius));
    let at = sp(&h, w(-30.0, 15.0));
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(Vec::new());
    h.click(at, PointerButton::Primary);
    h.frame(Vec::new());
    h.key(Key::Enter);
    let ed = h.wb.editor.as_ref().expect("editor stays open");
    assert!(ed.over, "a reference is offered: {ed:?}");
    h.wb.editor.as_mut().expect("editor").focus = true;
    h.frame(Vec::new());
    h.key(Key::Enter);
    assert!(h.wb.editor.is_none());
    let s = h.sketch_named("S");
    let (id, c) = s
        .constraints()
        .find(|(id, _)| !before.contains(&id.0))
        .expect("reference");
    assert_eq!(c.kind_name(), "radius");
    assert!(s.is_driven(id));
}

/// Clicks item `index` of the context menu of a dimension (right click).
fn click_dim_menu_item(h: &mut Harness, index: usize) {
    let rect = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::unique("sk-dim-menu")))
        .expect("menu shown");
    let style = h.ctx.global_style();
    let step = 24.0 + style.spacing.item_spacing.y;
    let y = rect.top() + style.spacing.menu_margin.top as f32 + index as f32 * step + 12.0;
    h.click(egui::pos2(rect.center().x, y), PointerButton::Primary);
}

#[test]
fn pair_34_reference_and_driving_from_the_context_menu() {
    let (mut h, drawn) = setup(&[line([-20.0, -10.0], [20.0, -10.0])]);
    let l = drawn[0]["entities"][0].clone();
    let r = h.exec(
        "sketch.dimension",
        json!({"sketch": "S", "entities": [l], "value": "40 mm", "at": [0.0, -5.0]}),
    );
    let id = r["constraint"].as_u64().expect("constraint") as u32;
    h.tool = None;
    h.frame(Vec::new());
    for driven in [true, false] {
        let at = h.dim_label(id);
        let before = h.undo_count();
        h.click(at, PointerButton::Secondary);
        assert!(h.wb.dim_menu.is_some());
        h.frame(Vec::new());
        click_dim_menu_item(&mut h, 1);
        assert!(h.wb.dim_menu.is_none());
        assert_eq!(h.undo_count(), before + 1);
        assert_eq!(h.sketch_named("S").is_driven(ConstraintId(id)), driven);
    }
}

// ---------------------------------------------------------------------------------------
// Autres entrées du lot B.
// ---------------------------------------------------------------------------------------

// R-1110 : une esquisse neuve n'est pas « Totalement contrainte · 7 entités » ; ses
// références ne sont ni comptées, ni listées, ni numérotées.
#[test]
fn r1110_references_are_not_counted_as_geometry() {
    use gustave_shell::doc_view;
    fn find(n: &gustave_widgets::tree::TreeNode) -> Option<gustave_widgets::tree::TreeNode> {
        if n.label == "S" {
            return Some(n.clone());
        }
        n.children.iter().find_map(find)
    }
    let sketch_node = |doc: &Document| {
        doc_view::tree_nodes(doc)
            .iter()
            .find_map(find)
            .expect("sketch node")
    };
    let (mut h, _) = setup(&[]);
    let theme = gustave_design_tokens::Theme::light();
    let doc = h.host.doc();
    let o = doc.by_name("S").expect("sketch").clone();
    let sk = doc_view::object_sketch(doc, &o).expect("sketch");
    assert!(sk.entities().count() >= 7, "origin and axes are there");
    assert_eq!(doc_view::sketch_counts(&sk), (0, 0));
    assert_eq!(
        doc_view::sketch_status_text(doc, &o).as_deref(),
        Some(Msg::SketchEmpty.text())
    );
    let scenes = sketch_scenes(doc);
    let (chip, color) = status_chip(&scenes[0], &theme);
    assert!(chip.ends_with(Msg::SketchEmpty.text()), "{chip}");
    assert_eq!(color, theme.palette.text_muted);
    assert!(sketch_node(doc).children.is_empty(), "no reference listed");
    // Un segment : 3 entités (2 points, 1 ligne) numérotées depuis 1.
    h.exec(
        "sketch.draw",
        json!({"sketch": "S", "shape": {"line": {"start": [5, 5], "end": [25, 5]}}}),
    );
    h.frame(Vec::new());
    let doc = h.host.doc();
    let o = doc.by_name("S").expect("sketch").clone();
    let sk = doc_view::object_sketch(doc, &o).expect("sketch");
    assert_eq!(doc_view::sketch_counts(&sk).0, 3);
    let labels: Vec<String> = sketch_node(doc)
        .children
        .iter()
        .map(|c| c.label.clone())
        .collect();
    assert_eq!(
        labels,
        [
            format!("{} 1", Msg::Point.text()),
            format!("{} 2", Msg::Point.text()),
            format!("{} 3", Msg::Line.text()),
        ]
    );
    assert_ne!(
        doc_view::sketch_status_text(doc, &o).as_deref(),
        Some(Msg::SketchEmpty.text())
    );
    let x = axis(&h, "S", false);
    assert_eq!(doc_view::entity_number(&sk, x), None);
    let scenes = sketch_scenes(doc);
    assert!(!status_chip(&scenes[0], &theme).0.ends_with(Msg::SketchEmpty.text()));
}
// R-1113 : un segment long tracé presque horizontal (2°) reçoit la contrainte H ; un
// point survolé sert ensuite de repère d'alignement (même X), sans contrainte.
#[test]
fn r1113_nearly_horizontal_segment_and_alignment_with_a_hovered_point() {
    let mut h = Harness::new(Some("line"));
    h.frame(Vec::new());
    let first = h.screen(0.0, 0.0);
    h.click(first, PointerButton::Primary);
    h.frame(Vec::new());
    h.frame(Vec::new());
    let k = h.wb.view.transform.scale;
    // Second point 2° au-dessus de l'horizontale, à 60 mm.
    let end = h.screen(60.0, 60.0 * 2f64.to_radians().tan());
    h.frame(vec![Event::PointerMoved(end)]);
    h.click(end, PointerButton::Primary);
    let s = h.sketch();
    assert!(
        s.constraints().any(|(_, c)| c.kind_name() == "horizontal"),
        "{:?} (scale {k})",
        kinds(&s)
    );
    // Survol du point de départ, puis curseur 4 px à droite de sa verticale : le point
    // posé est exactement à x = 0.
    let start = h.screen(0.0, 0.0);
    h.frame(vec![Event::PointerMoved(start)]);
    h.frame(Vec::new());
    let target = h.screen(0.0, 30.0);
    let aside = egui::pos2(target.x + 4.0, target.y);
    h.frame(vec![Event::PointerMoved(aside)]);
    h.frame(Vec::new());
    assert!(
        matches!(
            h.wb.sketcher.hover().map(|s| s.kind),
            Some(SnapKind::Aligned { vertical: true, .. })
        ),
        "{:?}",
        h.wb.sketcher.hover()
    );
    let before = h.sketch().constraints().count();
    h.click(aside, PointerButton::Primary);
    let s = h.sketch();
    let last = s
        .entities()
        .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
        .map(|(id, _)| id)
        .last()
        .expect("line");
    let (_, b) = s.line(gustave_sketch::LineId(last)).expect("line");
    assert!(b.x.abs() < 1e-9, "{b:?}");
    assert!(
        s.constraints().count() >= before,
        "no constraint is removed by the alignment"
    );
}
// R-1114 : deux lignes horizontales sélectionnées. « Horizontal » est déjà présente (pas
// « sélection attendue : des lignes ») ; « Fixe » n'est pas « déjà présente » mais
// redondante avec les horizontales ; un point seul donne bien « sélection attendue ».
#[test]
fn r1114_constraint_menu_gives_the_real_reason() {
    use gustave_sketch::{Constraint as C, Sketch};
    let mut s = Sketch::new();
    let l1 = s.add_line_xy(Point2::new(-25.0, 30.0), Point2::new(25.0, 30.0));
    let l2 = s.add_line_xy(Point2::new(-25.0, 0.0), Point2::new(25.0, 0.0));
    s.add_constraint(C::Horizontal { line: l1 }).expect("h1");
    s.add_constraint(C::Horizontal { line: l2 }).expect("h2");
    let _ = s.solve();
    let sel = [l1.0.0, l2.0.0];
    let reason = |k: ConstrainKind, sel: &[u32]| {
        constrain_rows(&s, sel)
            .into_iter()
            .find(|(kind, _, _)| *kind == k)
            .and_then(|(_, _, r)| r)
    };
    assert_eq!(
        constraint_verdict(&s, ConstrainKind::Horizontal, &sel),
        ConstrainVerdict::Present
    );
    assert_eq!(
        reason(ConstrainKind::Horizontal, &sel).as_deref(),
        Some(Msg::SkConstrainPresent.text())
    );
    assert_eq!(
        constraint_verdict(&s, ConstrainKind::Fix, &sel),
        ConstrainVerdict::Redundant
    );
    assert_eq!(
        reason(ConstrainKind::Fix, &sel).as_deref(),
        Some(Msg::SkConstrainRedundant.text())
    );
    // Parallèle : déjà implicite par les deux horizontales.
    assert_eq!(
        constraint_verdict(&s, ConstrainKind::Parallel, &sel),
        ConstrainVerdict::Redundant
    );
    // Vertical sur une horizontale : la ligne serait réduite à un point, pas « sélection
    // attendue ».
    assert_eq!(
        constraint_verdict(&s, ConstrainKind::Vertical, &sel[..1]),
        ConstrainVerdict::Collapses
    );
    // Mauvais type de sélection : la raison dit ce qui est attendu.
    let p = s
        .entity(l1.0)
        .expect("line")
        .referenced_points()
        .first()
        .copied()
        .expect("point");
    assert_eq!(
        constraint_verdict(&s, ConstrainKind::Horizontal, &[p.0.0]),
        ConstrainVerdict::WrongSelection
    );
    assert_eq!(
        reason(ConstrainKind::Horizontal, &[p.0.0]),
        Some(Msg::SkConstrainExpects.fmt(&[&Msg::SkExpectLines.text()]))
    );
    // Une ligne libre : tout s'applique.
    let l3 = s.add_line_xy(Point2::new(40.0, 0.0), Point2::new(50.0, 20.0));
    assert_eq!(
        constraint_verdict(&s, ConstrainKind::Horizontal, &[l3.0.0]),
        ConstrainVerdict::Applies
    );
}
// R-1121 : la barre « Type de cote » d'un arc propose la longueur développée ; la cote
// posée vaut rayon × balayage et s'affiche avec le signe ⌒.
#[test]
fn r1121_arc_length_dimension() {
    let shape = arc([-10.0, -10.0], [10.0, -10.0], [-10.0, 10.0]);
    let (mut h, _) = setup(&[shape]);
    let on_arc = w(-10.0 + 20.0 * 0.5f64.sqrt(), -10.0 + 20.0 * 0.5f64.sqrt());
    let (c, v) = dimension_kind(&mut h, &[on_arc], DimensionKind::ArcLength, w(15.0, 15.0));
    assert_eq!(c.kind_name(), "arc-length");
    assert!(close(v, 20.0 * std::f64::consts::FRAC_PI_2), "{v}");
    let scenes = sketch_scenes(h.host.doc());
    let texts: Vec<&str> = scenes[0].dims.iter().map(|d| d.text.as_str()).collect();
    assert!(
        texts.iter().any(|t| t.starts_with("⌒ ") && t.contains("31,416")),
        "{texts:?}"
    );
    // Une ligne n'a pas de longueur d'arc.
    let (mut h, _) = setup(&[line([0.0, 20.0], [30.0, 20.0])]);
    pick_all(&mut h, &[w(15.0, 20.0)]);
    let s = h.sketch_named("S");
    assert!(!h.wb.dim_tool.kinds(&s).contains(&DimensionKind::ArcLength));
}
// R-1116 : le champ « Côtés » du polygone affiche 6 en texte d'aide, puis le dernier
// nombre tapé pour le polygone suivant.
#[test]
fn r1116_polygon_sides_hint_shows_the_default_then_the_last_value() {
    let mut h = Harness::new(Some("polygon"));
    h.frame(Vec::new());
    let sides_hint = |h: &Harness, at: Point2| {
        let t = h.wb.sketcher.tool_state().expect("tool").clone();
        // Lot I1 : le diamètre se tape aussi ; lot J1 (R-1907) : il vient en premier.
        assert_eq!(t.input_fields()[1], InputField::Sides);
        live_value(&t, InputField::Sides, at).map(|v| short(v, false))
    };
    let centre = h.screen(0.0, 0.0);
    h.click(centre, PointerButton::Primary);
    let at = h.screen(20.0, 0.0);
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(Vec::new());
    assert_eq!(sides_hint(&h, Point2::new(20.0, 0.0)).as_deref(), Some("6"));
    // Tab mène au nombre de côtés (lot J1, R-1901).
    h.key(Key::Tab);
    h.frame(Vec::new());
    h.text("5");
    h.frame(Vec::new());
    assert_eq!(h.wb.dyn_input.texts, ["", "5"]);
    h.click(at, PointerButton::Primary);
    h.frame(Vec::new());
    let lines = h
        .sketch()
        .entities()
        .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
        .count();
    assert_eq!(lines, 5, "pentagon");
    let centre = h.screen(60.0, 0.0);
    h.click(centre, PointerButton::Primary);
    h.frame(vec![Event::PointerMoved(h.screen(80.0, 0.0))]);
    h.frame(Vec::new());
    assert_eq!(sides_hint(&h, Point2::new(80.0, 0.0)).as_deref(), Some("5"));
}
// R-1117 : premier point posé, « abc » tapé. Échap 1 vide le champ, Échap 2 abandonne le
// segment (pas un Échap « à vide » qui ne fait que retirer le focus).
#[test]
fn r1117_two_escapes_abandon_the_segment_being_typed() {
    let mut h = Harness::new(Some("line"));
    h.frame(Vec::new());
    h.click(h.screen(0.0, 0.0), PointerButton::Primary);
    h.frame(vec![Event::PointerMoved(h.screen(30.0, 10.0))]);
    h.frame(Vec::new());
    h.text("abc");
    h.frame(Vec::new());
    assert_eq!(h.wb.dyn_input.texts[0], "abc");
    let placed = |h: &Harness| h.wb.sketcher.tool_state().map_or(0, |t| t.placed().len());
    assert_eq!(placed(&h), 1);
    h.key(Key::Escape);
    h.frame(Vec::new());
    assert!(h.wb.dyn_input.texts.iter().all(String::is_empty), "{:?}", h.wb.dyn_input.texts);
    assert_eq!(placed(&h), 1, "first Esc only clears the field");
    h.key(Key::Escape);
    h.frame(Vec::new());
    assert_eq!(placed(&h), 0, "second Esc abandons the segment");
    assert!(h.tool.is_some(), "the tool stays active");
}
// R-1118 : à fort zoom (72 px/mm), ligne « 2,54 » tapée : la cote de longueur est à
// 30 px de la ligne, dans la vue, et non à 2 mm (144 px) ou plus.
#[test]
fn r1118_typed_dimension_is_placed_30_px_from_the_shape() {
    let mut h = Harness::new(Some("line"));
    h.frame(Vec::new());
    h.wb.view.transform = gustave_canvas2d::transform::ViewTransform {
        scale: 72.0,
        origin_x: 300.0,
        origin_y: 300.0,
    };
    h.wb.view.fit_pending = false;
    h.frame(Vec::new());
    h.click(h.screen(0.0, 0.0), PointerButton::Primary);
    h.frame(vec![Event::PointerMoved(h.screen(2.0, 0.3))]);
    h.frame(Vec::new());
    h.text("2,54");
    h.frame(Vec::new());
    h.key(Key::Enter);
    h.frame(Vec::new());
    let doc = h.host.doc();
    let scenes = sketch_scenes(doc);
    let d = scenes[0]
        .dims
        .iter()
        .find(|d| matches!(d.kind, gustave_canvas2d::DimKind::Aligned(..)))
        .expect("length dimension");
    assert!(d.text.contains("2,54"), "{}", d.text);
    let (dx, dy) = d.offset.expect("placed by the draw operation");
    let px = dx.hypot(dy) * 72.0;
    assert!((px - 30.0).abs() < 1.0, "{px} px from the line");
    let layout = gustave_canvas2d::display::dimension_layouts(&scenes[0], &h.wb.view.transform);
    let t = layout[0].text_pos;
    let mid = h.screen(d.anchor.x, d.anchor.y);
    let gap = egui::pos2(t.x, t.y).distance(mid);
    assert!(gap < 35.0, "text {gap} px from the line middle");
}
// R-1120 : clic sur un symbole « H » : la sélection désigne la contrainte et Propriétés
// titre « Contrainte : Horizontale · Ligne 3 » (numéro de l'arbre, hors références).
#[test]
fn r1120_selected_constraint_symbol_has_a_properties_title() {
    let (mut h, drawn) = setup(&[line([0.0, 0.0], [30.0, 5.0])]);
    let l = drawn[0]["entities"][0].clone();
    h.exec(
        "sketch.constrain",
        json!({"sketch": "S", "kind": "horizontal", "entities": [l]}),
    );
    h.tool = None;
    h.frame(Vec::new());
    let scenes = sketch_scenes(h.host.doc());
    let g = gustave_canvas2d::display::glyph_layouts(&scenes[0], &h.wb.view.transform);
    assert_eq!(g.len(), 1);
    h.click(egui::pos2(g[0].center.x, g[0].center.y), PointerButton::Primary);
    let (sketch, entities, dims) = h.wb.selection().expect("selection");
    assert_eq!((sketch.as_str(), entities.len(), dims.len()), ("S", 0, 1));
    // Pilote P-20 : le vidage compte le symbole parmi les contraintes, pas les cotes.
    assert!(
        h.wb
            .script_state()
            .contains(&"sketch.selected: 0 entities, 0 dimensions, 1 constraints".to_string()),
        "{:?}",
        h.wb.script_state()
    );
    let s = h.sketch_named("S");
    let c = s
        .constraint(gustave_sketch::ConstraintId(dims[0]))
        .expect("constraint");
    let line_id = l.as_u64().expect("id") as u32;
    let n = gustave_shell::doc_view::entity_number(&s, line_id).expect("number");
    assert_eq!(
        crate::constraint_list::constraint_title(&s, c),
        format!(
            "Contrainte : {} · Ligne {n}",
            Msg::SkConstrainHorizontal.text()
        )
    );
}
// R-1124 : près du bord gauche, les champs de saisie dynamique restent dans le canevas ;
// un champ qui contient une expression est assez large pour la lire ; les barres du bas
// laissent la colonne des notifications libre quand le canevas est large.
#[test]
fn r1124_floating_bars_stay_in_the_canvas_and_fields_fit_expressions() {
    let mut h = Harness::new(Some("line"));
    h.frame(Vec::new());
    // Premier point à 40 px du bord gauche, curseur à sa gauche : la bulle s'ouvre vers
    // la gauche, au-delà du bord.
    let start = egui::pos2(40.0, 300.0);
    h.click(start, PointerButton::Primary);
    let cursor = egui::pos2(12.0, 330.0);
    h.frame(vec![Event::PointerMoved(cursor)]);
    h.frame(Vec::new());
    let r = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::unique("sk-dyn-area")))
        .expect("dynamic input shown");
    assert!(r.min.x >= 0.0, "{r:?} cut by the left edge");
    // Largeurs des champs.
    assert_eq!(dyn_field_width("12,5"), 112.0);
    assert_eq!(dyn_field_width("-3.25"), 112.0);
    assert!(dyn_field_width("hauteur/4") >= 120.0);
    assert!(dyn_field_width("hauteur/4") >= "hauteur/4".len() as f32 * 7.5);
    // Barres du bas : largeur libre de la colonne des notifications sur un grand canevas.
    let wide = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1600.0, 900.0));
    let w = bottom_bar_width(wide);
    assert!(800.0 + w / 2.0 <= 1600.0 - TOAST_COLUMN_PX, "{w}");
    let narrow = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
    assert_eq!(bottom_bar_width(narrow), 760.0);
}
// R-1123 : hexagone tracé à l'outil Polygone : un seul symbole « =6 » pour ses égalités ;
// le bouton « Coïncidences » masque les symboles de coïncidence (les contraintes restent).
#[test]
fn r1123_polygon_symbols_are_grouped_and_coincidences_can_be_hidden() {
    let mut h = Harness::new(Some("polygon"));
    h.frame(Vec::new());
    h.click(h.screen(0.0, 0.0), PointerButton::Primary);
    let at = h.screen(20.0, 0.0);
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(Vec::new());
    h.click(at, PointerButton::Primary);
    h.frame(Vec::new());
    let scenes = sketch_scenes(h.host.doc());
    let symbols: Vec<gustave_canvas2d::ConstraintSymbol> =
        scenes[0].glyphs.iter().map(|g| g.symbol).collect();
    use gustave_canvas2d::ConstraintSymbol as S;
    let equal = symbols
        .iter()
        .filter(|s| matches!(s, S::Equal | S::EqualGroup(_)))
        .count();
    assert_eq!(equal, 1, "{symbols:?}");
    assert!(symbols.contains(&S::EqualGroup(6)), "{symbols:?}");
    let coincident = symbols.iter().filter(|s| **s == S::Coincident).count();
    let constraints = h.sketch().constraints().count();
    let mut filtered = scenes.clone();
    h.wb.hide_coincident = true;
    h.wb.filter_glyphs(&mut filtered);
    assert!(
        filtered[0].glyphs.iter().all(|g| g.symbol != S::Coincident),
        "coincidences hidden"
    );
    assert_eq!(
        filtered[0].glyphs.len(),
        scenes[0].glyphs.len() - coincident
    );
    assert_eq!(h.sketch().constraints().count(), constraints, "constraints stay");
}
// FIN-DES-TESTS-VAGUE-B

