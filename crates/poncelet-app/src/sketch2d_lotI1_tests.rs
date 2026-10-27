// Tests de l'éditeur 2D de la revue doc 19, lot I1 (avant publication : modes de
// construction R-1701, cote reprise par une autre R-1702). Fichier propre au lot, inclus
// depuis `sketch2d.rs`.

use super::*;
use gustave_sketch_tools::DrawMode;

/// Sketch `S` (XY, origin and axes) holding two horizontal lines, (-20, 10)–(20, 10)
/// and (-20, -10)–(10, -10), each with a driving length dimension; edited with `tool`;
/// 5 px/mm, origin at the centre of the view. Returns the harness and the two
/// dimensions (40 mm, 30 mm).
fn two_dimensions(tool: Option<&'static str>) -> (Harness, u32, u32) {
    let mut h = Harness::new(tool);
    h.exec("design.sketch.create", json!({"name": "S", "references": true}));
    let mut dims = Vec::new();
    for (y, x1, at) in [(10.0, 20.0, 18.0), (-10.0, 10.0, -18.0)] {
        let drawn = h.exec(
            "sketch.draw",
            json!({"sketch": "S", "shape": {"line": {"start": [-20.0, y], "end": [x1, y]}}}),
        );
        let l = drawn["entities"][0].clone();
        let r = h.exec(
            "sketch.dimension",
            json!({"sketch": "S", "entities": [l], "at": [0.0, at],
                   "value": format!("{} mm", x1 + 20.0)}),
        );
        dims.push(r["constraint"].as_u64().expect("constraint") as u32);
    }
    let id = h.host.doc().by_name("S").expect("sketch").id.to_string();
    h.selection = Selection {
        object: Some(id),
        entity: None,
    };
    h.frame(Vec::new());
    h.frame(Vec::new());
    h.wb.view.transform = gustave_canvas2d::transform::ViewTransform {
        scale: 5.0,
        origin_x: 400.0,
        origin_y: 300.0,
    };
    h.wb.view.fit_pending = false;
    h.frame(Vec::new());
    (h, dims[0], dims[1])
}

/// Empty sketch `S` edited with `tool` (same framing as [`two_dimensions`]).
fn empty_sketch(tool: &'static str) -> Harness {
    let mut h = Harness::new(Some(tool));
    h.exec("design.sketch.create", json!({"name": "S", "references": true}));
    let id = h.host.doc().by_name("S").expect("sketch").id.to_string();
    h.selection = Selection {
        object: Some(id),
        entity: None,
    };
    h.frame(Vec::new());
    h.frame(Vec::new());
    h.wb.view.transform = gustave_canvas2d::transform::ViewTransform {
        scale: 5.0,
        origin_x: 400.0,
        origin_y: 300.0,
    };
    h.wb.view.fit_pending = false;
    h.frame(Vec::new());
    h
}

/// Key M as a keyboard sends it: the key and the text.
fn press_m(h: &mut Harness) {
    h.frame(vec![
        Event::Key {
            key: Key::M,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        },
        Event::Text("m".into()),
    ]);
    h.frame(Vec::new());
}

fn mode(h: &Harness) -> DrawMode {
    h.wb.sketcher.tool_state().expect("tool").mode()
}

/// Points of the sketch `S` drawn by the user (not the references).
fn drawn_points(h: &Harness) -> Vec<Point2> {
    let s = h.sketch_named("S");
    s.entities()
        .filter(|(_, e)| {
            e.external.is_none() && matches!(e.kind, gustave_sketch::EntityKind::Point { .. })
        })
        .filter_map(|(id, _)| s.point(gustave_sketch::PointId(id)).ok())
        .collect()
}

fn has_point(pts: &[Point2], x: f64, y: f64) -> bool {
    pts.iter().any(|p| p.distance(Point2::new(x, y)) < 1e-6)
}

fn dim_expr(h: &Harness, c: u32) -> Option<String> {
    match h
        .host
        .doc()
        .by_name("S")
        .and_then(|o| o.props.get(&format!("dim_{c}")))
    {
        Some(Value::Expr(e)) => Some(e.clone()),
        _ => None,
    }
}

fn dim_name(h: &Harness, c: u32) -> Option<String> {
    h.host
        .doc()
        .by_name("S")
        .and_then(|o| gustave_features::sketch_refs::dimension_name(o, c))
}

fn line_length(h: &Harness, y: f64) -> f64 {
    let s = h.sketch_named("S");
    s.entities()
        .filter_map(|(_, e)| match e.kind {
            gustave_sketch::EntityKind::Line { start, end } if e.external.is_none() => {
                let (a, b) = (s.point(start).ok()?, s.point(end).ok()?);
                ((a.y - y).abs() < 1e-6).then(|| a.distance(b))
            }
            _ => None,
        })
        .next()
        .expect("line")
}

/// R-1701 : la touche M passe au mode suivant, la barre d'état suit ; un rectangle tracé
/// par le centre est symétrique autour du premier clic, en une étape d'annulation.
#[test]
fn r1701_m_key_switches_to_the_centre_rectangle() {
    let mut h = empty_sketch("rectangle");
    assert_eq!(mode(&h), DrawMode::RectCorners);
    press_m(&mut h);
    assert_eq!(mode(&h), DrawMode::RectCenter);
    assert_eq!(h.wb.mode_aware_hint(), Msg::HintRectCenter);
    assert!(h.wb.has_modes());
    let before = h.undo_count();
    h.click(h.screen(0.0, 0.0), PointerButton::Primary);
    h.click(h.screen(20.0, 10.0), PointerButton::Primary);
    assert_eq!(h.undo_count(), before + 1, "one undo step");
    let pts = drawn_points(&h);
    for (x, y) in [(-20.0, -10.0), (20.0, -10.0), (20.0, 10.0), (-20.0, 10.0)] {
        assert!(has_point(&pts, x, y), "corner ({x}, {y}) in {pts:?}");
    }
    // Le centre tient au milieu d'une diagonale (contrainte de milieu).
    assert!(kinds(&h.sketch_named("S")).iter().any(|k| k == "midpoint"));
}

/// R-1701 : M au milieu d'une forme garde le premier clic ; une valeur tapée garde la
/// lettre pour le champ (pas de changement de mode).
#[test]
fn r1701_m_mid_shape_keeps_the_first_click_and_typing_wins() {
    let mut h = empty_sketch("line");
    h.click(h.screen(0.0, 0.0), PointerButton::Primary);
    press_m(&mut h);
    assert_eq!(mode(&h), DrawMode::LineMidpoint);
    assert_eq!(h.wb.sketcher.tool_state().expect("tool").placed().len(), 1);
    h.click(h.screen(10.0, 0.0), PointerButton::Primary);
    let pts = drawn_points(&h);
    assert!(has_point(&pts, -10.0, 0.0) && has_point(&pts, 10.0, 0.0), "{pts:?}");
    // Valeur tapée : M ne change plus le mode.
    h.key(Key::Escape);
    let mut h = empty_sketch("circle");
    h.click(h.screen(0.0, 0.0), PointerButton::Primary);
    h.text("2");
    h.frame(Vec::new());
    assert_eq!(h.wb.dyn_input.texts.first().map(String::as_str), Some("2"));
    press_m(&mut h);
    assert_eq!(mode(&h), DrawMode::CircleCenter);
}

/// R-1701 : le mode choisi est retenu par outil (changer d'outil puis revenir le garde),
/// enregistré dans l'espace de travail et relu au démarrage.
#[test]
fn r1701_the_last_mode_is_remembered_and_saved() {
    let mut h = empty_sketch("circle");
    assert!(h.wb.choose_mode(DrawMode::CircleThreePoints));
    h.tool = Some("line");
    h.frame(Vec::new());
    assert_eq!(mode(&h), DrawMode::LineTwoPoints);
    h.tool = Some("circle");
    h.frame(Vec::new());
    assert_eq!(mode(&h), DrawMode::CircleThreePoints);
    let mut ws = std::collections::BTreeMap::new();
    h.wb.save_modes(&mut ws);
    assert_eq!(
        ws.get(modes::MODES_KEY).map(String::as_str),
        Some("circle=three_points")
    );
    let mut other = SketchEditor::default();
    other.load_modes(&ws);
    other.sketcher.set_tool(Some(ToolKind::Circle));
    assert_eq!(
        other.sketcher.tool_state().expect("tool").mode(),
        DrawMode::CircleThreePoints
    );
    // Valeur d'une version future : ignorée.
    assert!(modes::parse_modes("circle=spiral;rectangle=center").len() == 1);
}

/// R-1701 : l'arc tangent part du bout d'une courbe ; un premier clic dans le vide est
/// refusé avec une explication.
#[test]
fn r1701_tangent_arc_starts_at_a_curve_end() {
    let (mut h, _, _) = two_dimensions(Some("arc"));
    assert!(h.wb.choose_mode(DrawMode::ArcTangent));
    h.click(h.screen(0.0, 30.0), PointerButton::Primary);
    assert!(
        h.toasts
            .items()
            .iter()
            .any(|t| t.text == Msg::HintArcTangentRefused.text()),
        "refusal explained"
    );
    assert!(h.wb.sketcher.tool_state().expect("tool").is_idle());
    let before = h.undo_count();
    h.click(h.screen(20.0, 10.0), PointerButton::Primary);
    h.click(h.screen(20.0, 30.0), PointerButton::Primary);
    assert_eq!(h.undo_count(), before + 1);
    assert!(
        kinds(&h.sketch_named("S"))
            .iter()
            .any(|k| k.contains("tangent")),
        "{:?}",
        kinds(&h.sketch_named("S"))
    );
}

/// R-1701 : la barre des modes n'apparaît qu'avec un outil à plusieurs modes ; un script
/// de capture choisit le mode (`draw:rectangle@center:…`).
#[test]
fn r1701_mode_bar_and_scripted_mode() {
    let h = empty_sketch("rectangle");
    let bar = egui::Id::unique("sk-mode-bar");
    assert!(h.ctx.memory(|m| m.area_rect(bar)).is_some(), "mode bar shown");
    let mut h = empty_sketch("point");
    h.frame(Vec::new());
    assert!(!h.wb.has_modes());
    assert!(h.ctx.memory(|m| m.area_rect(bar)).is_none(), "no bar for the point");
    let s = Script::parse("draw:rectangle@center:0,0;10,5").expect("script");
    assert_eq!(s.mode, Some(DrawMode::RectCenter));
    assert!(Script::parse("draw:rectangle@spiral:0,0;10,5").is_none());
    assert_eq!(
        Script::parse("draw:slot@arc:0,0;10,0;0,10;4,4")
            .expect("script")
            .mode,
        Some(DrawMode::SlotArc)
    );
    h.frame(Vec::new());
}

/// R-1702 : pendant la saisie d'une valeur, un clic sur une autre cote insère son nom
/// (`d1`, donné à cette occasion) ; la validation fait une étape d'annulation ; la cote
/// suit ensuite sa source.
#[test]
fn r1702_click_on_a_dimension_inserts_its_name_and_follows_it() {
    let (mut h, c1, c2) = two_dimensions(None);
    let at = h.dim_label(c2);
    h.click(at, PointerButton::Primary);
    h.click(at, PointerButton::Primary);
    assert!(h.wb.editor.is_some(), "editor open");
    h.frame(Vec::new());
    h.click(h.dim_label(c1), PointerButton::Primary);
    let ed = h.wb.editor.as_ref().expect("editor stays open");
    assert_eq!(ed.text, "d1");
    // Aperçu : la valeur de d1 est connue avant la validation.
    h.frame(Vec::new());
    assert_eq!(h.wb.locals.get("d1").map(|q| q.base_value()), Some(40.0));
    // Le champ a le focus : il garde sa copie du texte.
    h.wb.editor.as_mut().expect("editor").text = "d1 / 2".into();
    ValueField::replace_text(&h.ctx, "sk-dim-editor", "d1 / 2");
    h.frame(Vec::new());
    let before = h.undo_count();
    h.key(Key::Enter);
    assert!(h.wb.editor.is_none(), "{:?}", h.wb.editor);
    assert_eq!(h.undo_count(), before + 1, "name and value: one step");
    assert_eq!(dim_name(&h, c1).as_deref(), Some("d1"));
    assert_eq!(dim_expr(&h, c2).as_deref(), Some("d1 / 2"));
    assert!((line_length(&h, -10.0) - 20.0).abs() < 1e-6);
    // La source change : la cote dépendante suit.
    h.exec(
        "sketch.set_dimension",
        json!({"sketch": "S", "constraint": c1, "value": "60 mm"}),
    );
    assert!((line_length(&h, -10.0) - 30.0).abs() < 1e-6);
    // Affichage : « fx d1 / 2 » sur la cote dépendante, « d1 = » sur la source.
    let scenes = sketch_scenes(h.host.doc());
    let text_of = |c: u32| {
        scenes
            .iter()
            .flat_map(|s| s.dims.iter())
            .find(|d| d.constraint == c)
            .map(|d| d.text.clone())
            .unwrap_or_default()
    };
    assert!(text_of(c1).starts_with("d1 = "), "{}", text_of(c1));
    assert!(text_of(c2).contains("d1 / 2"), "{}", text_of(c2));
}

/// R-1702 : le champ « Nom » de l'éditeur renomme la cote ; les cotes qui l'utilisaient
/// prennent le nouveau nom.
#[test]
fn r1702_the_name_field_renames_the_dimension_and_its_users() {
    let (mut h, c1, c2) = two_dimensions(None);
    h.exec(
        "core.batch",
        json!({"steps": [
            {"op": "sketch.name_dimension", "params": {"sketch": "S", "constraint": c1}},
            {"op": "sketch.set_dimension",
             "params": {"sketch": "S", "constraint": c2, "value": "d1 - 10 mm"}}]}),
    );
    h.frame(Vec::new());
    let at = h.dim_label(c1);
    h.click(at, PointerButton::Primary);
    h.click(at, PointerButton::Primary);
    let ed = h.wb.editor.as_mut().expect("editor");
    assert_eq!(ed.name, "d1");
    ed.name = "largeur".into();
    ed.focus = true;
    h.frame(Vec::new());
    h.key(Key::Enter);
    assert!(h.wb.editor.is_none(), "{:?}", h.wb.editor);
    assert_eq!(dim_name(&h, c1).as_deref(), Some("largeur"));
    assert_eq!(dim_expr(&h, c2).as_deref(), Some("largeur - 10 mm"));
}

/// R-1702 : une cote de référence (mesurée) ou la cote éditée elle-même ne s'insèrent
/// pas : le message le dit tout de suite.
#[test]
fn r1702_reference_and_self_are_refused_with_a_message() {
    let (mut h, c1, c2) = two_dimensions(None);
    h.exec(
        "sketch.set_driven",
        json!({"sketch": "S", "constraint": c1, "driven": true}),
    );
    h.frame(Vec::new());
    let at = h.dim_label(c2);
    h.click(at, PointerButton::Primary);
    h.click(at, PointerButton::Primary);
    h.frame(Vec::new());
    h.click(h.dim_label(c1), PointerButton::Primary);
    let ed = h.wb.editor.as_ref().expect("editor stays open");
    let msg = ed.error.clone().unwrap_or_default();
    assert!(msg.contains("référence"), "{msg}");
    assert_ne!(ed.text, "d1");
    // La cote éditée elle-même (son texte est sous la bulle : appel direct).
    let doc = h.host.doc();
    match h.wb.pick_dimension(doc, "S", c2, Some(c2)) {
        dim_refs::Pick::Refused(m) => assert_eq!(m, Msg::SkDimSelfReference.text()),
        dim_refs::Pick::Name(n) => panic!("self reference accepted: {n}"),
    }
}

/// R-1702 : pendant le tracé, un clic sur une cote insère son nom dans le champ ; le
/// nom est déclaré avec la forme (une étape d'annulation).
#[test]
fn r1702_a_dimension_name_in_a_dynamic_field_while_drawing() {
    let (mut h, c1, _) = two_dimensions(Some("line"));
    // Premier point sous les lignes : les champs (près du curseur) ne couvrent pas la
    // cote du haut.
    h.click(h.screen(-20.0, -40.0), PointerButton::Primary);
    h.text("0");
    h.frame(Vec::new());
    h.text(".5 *");
    h.frame(Vec::new());
    assert_eq!(h.wb.dyn_input.texts[0], "0.5 *");
    h.click(h.dim_label(c1), PointerButton::Primary);
    assert_eq!(h.wb.dyn_input.texts[0], "0.5 * d1");
    assert_eq!(h.wb.sketcher.tool_state().expect("tool").placed().len(), 1);
    h.frame(Vec::new());
    let before = h.undo_count();
    h.key(Key::Enter);
    assert_eq!(h.undo_count(), before + 1, "shape and name: one step");
    assert_eq!(dim_name(&h, c1).as_deref(), Some("d1"));
    let o = h.host.doc().by_name("S").expect("sketch");
    let uses: Vec<String> = o
        .props
        .iter()
        .filter_map(|(k, v)| match v {
            // Virgule décimale de l'interface en français : relue par l'analyseur.
            Value::Expr(e) if k.starts_with("dim_") && e.contains("d1") => {
                Some(e.replace(',', "."))
            }
            _ => None,
        })
        .collect();
    assert_eq!(uses, vec!["0.5 * d1".to_string()]);
    // La nouvelle ligne mesure la moitié de d1 (40 mm).
    let s = h.sketch_named("S");
    let lengths: Vec<f64> = s
        .entities()
        .filter_map(|(_, e)| match e.kind {
            gustave_sketch::EntityKind::Line { start, end } if e.external.is_none() => {
                Some(s.point(start).ok()?.distance(s.point(end).ok()?))
            }
            _ => None,
        })
        .collect();
    assert!(lengths.iter().any(|l| (l - 20.0).abs() < 1e-6), "{lengths:?}");
}

/// R-1702 : supprimer la cote source garde la valeur des cotes qui l'utilisaient, avec
/// un message.
#[test]
fn r1702_deleting_the_source_keeps_the_value_with_a_message() {
    let (mut h, c1, c2) = two_dimensions(None);
    h.exec(
        "core.batch",
        json!({"steps": [
            {"op": "sketch.name_dimension", "params": {"sketch": "S", "constraint": c1}},
            {"op": "sketch.set_dimension",
             "params": {"sketch": "S", "constraint": c2, "value": "d1 / 2"}}]}),
    );
    h.frame(Vec::new());
    h.click(h.dim_label(c1), PointerButton::Primary);
    assert_eq!(h.wb.sel_dims.len(), 1);
    h.key(Key::Delete);
    assert!(
        h.toasts
            .items()
            .iter()
            .any(|t| t.text.contains("d1") && t.text.contains("dernière valeur")),
        "{:?}",
        h.toasts.items().iter().map(|t| t.text.clone()).collect::<Vec<_>>()
    );
    assert_eq!(dim_expr(&h, c2).as_deref(), Some("40 mm / 2"));
    assert!((line_length(&h, -10.0) - 20.0).abs() < 1e-6);
}
