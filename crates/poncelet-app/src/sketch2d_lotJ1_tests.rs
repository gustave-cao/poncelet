// Tests de l'éditeur 2D du lot J, J1 (corrections de la vague 4 : Tab, frappe directe,
// arc tangent, clic sur une cote pendant le tracé). Fichier propre au lot, inclus depuis
// `sketch2d.rs`.

use super::*;
use gustave_sketch_tools::DrawMode;

/// Empty sketch `S` (XY, origin and axes) edited with `tool`; 5 px/mm, origin at the
/// centre of the view.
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

impl SketchEditor {
    /// Line shown under the field of the open value editor.
    fn editor_line(&self, doc: &Document) -> Option<(String, bool)> {
        let ed = self.editor.as_ref()?;
        editor_line(doc, &self.locals, &self.pending_of(&ed.sketch), ed)
    }
}

fn hover(h: &mut Harness, at: egui::Pos2) {
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(Vec::new());
}

/// Tab as a keyboard sends it.
fn tab(h: &mut Harness) {
    h.key(Key::Tab);
    h.frame(Vec::new());
}

fn texts(h: &Harness) -> Vec<String> {
    h.wb.dyn_input.texts.clone()
}

/// R-1901 (ESQ4-3) : le premier champ a le focus implicite de la frappe directe ; le
/// premier Tab, avant toute saisie, va donc déjà au deuxième champ (rectangle : hauteur).
#[test]
fn r1901_first_tab_goes_to_the_second_field() {
    let mut h = empty_sketch("rectangle");
    h.click(h.screen(0.0, 0.0), PointerButton::Primary);
    let at = h.screen(30.0, 20.0);
    hover(&mut h, at);
    tab(&mut h);
    h.text("50");
    h.frame(Vec::new());
    assert_eq!(texts(&h), vec![String::new(), "50".to_string()]);
    // R-1907 (ESQ4-4) : polygone, « 20 » tapé tout de suite est le diamètre, plus le
    // nombre de côtés ; Tab mène ensuite aux côtés.
    let mut h = empty_sketch("polygon");
    h.click(h.screen(0.0, 0.0), PointerButton::Primary);
    let at = h.screen(10.0, 5.0);
    hover(&mut h, at);
    h.text("20");
    h.frame(Vec::new());
    tab(&mut h);
    h.text("5");
    h.frame(Vec::new());
    let t = h.wb.sketcher.tool_state().expect("tool");
    assert_eq!(
        t.input_fields(),
        &[InputField::Diameter, InputField::Sides],
        "the dimension first"
    );
    assert_eq!(texts(&h), vec!["20".to_string(), "5".to_string()]);
}

/// R-1901 (ESQ4-3) : Tab sélectionne tout le texte du champ atteint, y compris quand il
/// est seul (rainure hors tout : « 40 Tab 10 » donnait « 4010 ») ; la frappe suivante
/// remplace la valeur.
#[test]
fn r1901_tab_in_a_single_field_selects_its_text() {
    let mut h = empty_sketch("slot");
    assert!(h.wb.choose_mode(DrawMode::SlotOverall));
    h.click(h.screen(0.0, 0.0), PointerButton::Primary);
    let at = h.screen(30.0, 0.0);
    hover(&mut h, at);
    h.text("40");
    h.frame(Vec::new());
    tab(&mut h);
    h.text("10");
    h.frame(Vec::new());
    assert_eq!(texts(&h), vec!["10".to_string()]);
    // Deux champs : Tab revient au premier, texte sélectionné.
    let mut h = empty_sketch("line");
    h.click(h.screen(0.0, 0.0), PointerButton::Primary);
    let at = h.screen(30.0, 5.0);
    hover(&mut h, at);
    h.text("12");
    h.frame(Vec::new());
    tab(&mut h);
    h.text("30");
    h.frame(Vec::new());
    tab(&mut h);
    h.text("25");
    h.frame(Vec::new());
    assert_eq!(texts(&h), vec!["25".to_string(), "30".to_string()]);
}

/// R-1905 (PIE4-7) : la virgule décimale française démarre aussi la saisie dans
/// l'esquisse, en tête de nombre (`,5` = 0,5).
#[test]
fn r1905_a_leading_comma_starts_the_value() {
    let mut h = empty_sketch("circle");
    h.click(h.screen(0.0, 0.0), PointerButton::Primary);
    let at = h.screen(10.0, 0.0);
    hover(&mut h, at);
    h.text(",5");
    h.frame(Vec::new());
    assert_eq!(texts(&h), vec![",5".to_string()]);
    let before = h.undo_count();
    h.key(Key::Enter);
    assert_eq!(h.undo_count(), before + 1, "the circle is drawn");
    let s = h.sketch_named("S");
    let r = s
        .entities()
        .find_map(|(_, e)| match e.kind {
            gustave_sketch::EntityKind::Circle { radius, .. } if e.external.is_none() => {
                s.param(radius).ok()
            }
            _ => None,
        })
        .expect("circle");
    assert!((r - 0.25).abs() < 1e-9, "Ø 0,5 mm: r = {r}");
}

/// R-1902 (ESQ4-1) : une ligne qui finit sur l'origine ; l'arc tangent cliqué sur ce
/// bout part de la ligne (l'origine, point de référence confondu, ne l'emporte pas).
#[test]
fn r1902_tangent_arc_from_a_line_ending_on_the_origin() {
    let mut h = empty_sketch("line");
    h.click(h.screen(-30.0, 0.0), PointerButton::Primary);
    h.click(h.screen(0.0, 0.0), PointerButton::Primary);
    h.key(Key::Escape);
    h.key(Key::Escape);
    h.tool = Some("arc");
    h.frame(Vec::new());
    assert!(h.wb.choose_mode(DrawMode::ArcTangent));
    h.click(h.screen(0.0, 0.0), PointerButton::Primary);
    assert!(
        !h.toasts
            .items()
            .iter()
            .any(|t| t.text == Msg::HintArcTangentRefused.text()),
        "not refused"
    );
    assert_eq!(
        h.wb.sketcher.tool_state().expect("tool").placed().len(),
        1,
        "the arc starts at the end of the line"
    );
    let before = h.undo_count();
    h.click(h.screen(10.0, 10.0), PointerButton::Primary);
    assert_eq!(h.undo_count(), before + 1);
    assert!(
        kinds(&h.sketch_named("S"))
            .iter()
            .any(|k| k.contains("tangent")),
        "{:?}",
        kinds(&h.sketch_named("S"))
    );
}

/// R-1903 (ESQ4-2) : pendant un tracé, un clic sur le texte d'une cote insère son nom
/// dans le champ actif, sans saisie préalable ; il ne place pas de point.
#[test]
fn r1903_a_click_on_a_dimension_text_inserts_its_name_without_typing_first() {
    let mut h = empty_sketch("line");
    let drawn = h.exec(
        "sketch.draw",
        json!({"sketch": "S", "shape": {"line": {"start": [-20.0, 10.0], "end": [20.0, 10.0]}}}),
    );
    let l = drawn["entities"][0].clone();
    let r = h.exec(
        "sketch.dimension",
        json!({"sketch": "S", "entities": [l], "at": [0.0, 18.0], "value": "40 mm"}),
    );
    let c = r["constraint"].as_u64().expect("constraint") as u32;
    h.frame(Vec::new());
    h.tool = Some("circle");
    h.frame(Vec::new());
    h.click(h.screen(0.0, -30.0), PointerButton::Primary);
    let at = h.screen(5.0, -30.0);
    hover(&mut h, at);
    assert!(h.wb.dyn_input.focus_last.is_none(), "no field focused yet");
    h.click(h.dim_label(c), PointerButton::Primary);
    assert_eq!(
        h.wb.sketcher.tool_state().expect("tool").placed().len(),
        1,
        "no point placed on the dimension"
    );
    assert_eq!(texts(&h), vec!["d1".to_string()]);
}

/// R-1910 (ESQ4-7) : la barre « Tracer par » reste à gauche de la colonne des
/// notifications (un toast ne la couvre plus).
#[test]
fn r1910_the_mode_bar_stays_clear_of_the_toasts() {
    let mut h = empty_sketch("rectangle");
    h.frame(Vec::new());
    h.frame(Vec::new());
    let bar = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::unique("sk-mode-bar")))
        .expect("mode bar");
    assert!(bar.right() <= 800.0 - TOAST_COLUMN_PX, "{bar:?}");
}

/// Sketch `S` with two horizontal lines and their length dimensions (40 mm, 30 mm), the
/// second one written `d1 - 10 mm` (the first one named `d1`); no tool.
fn dependent_dimensions() -> (Harness, u32, u32) {
    let mut h = empty_sketch("line");
    h.tool = None;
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
    h.exec(
        "core.batch",
        json!({"steps": [
            {"op": "sketch.name_dimension", "params": {"sketch": "S", "constraint": dims[0]}},
            {"op": "sketch.set_dimension",
             "params": {"sketch": "S", "constraint": dims[1], "value": "d1 - 10 mm"}}]}),
    );
    h.frame(Vec::new());
    h.frame(Vec::new());
    (h, dims[0], dims[1])
}

/// R-1906 (ESQ4-9) : un cycle de cotes est signalé dès l'aperçu, et le même message
/// reste après le refus (il ne devient pas « d2 n'est pas un paramètre connu »).
#[test]
fn r1906_a_dimension_cycle_is_shown_in_the_preview() {
    let (mut h, c1, c2) = dependent_dimensions();
    let at = h.dim_label(c1);
    h.click(at, PointerButton::Primary);
    h.click(at, PointerButton::Primary);
    assert!(h.wb.editor.is_some(), "editor open");
    h.frame(Vec::new());
    h.click(h.dim_label(c2), PointerButton::Primary);
    let ed = h.wb.editor.as_ref().expect("editor stays open");
    let name = ed.text.clone();
    assert!(name.starts_with('d'), "{name}");
    let text = format!("{name} * 2");
    h.wb.editor.as_mut().expect("editor").text = text.clone();
    ValueField::replace_text(&h.ctx, "sk-dim-editor", &text);
    h.frame(Vec::new());
    let line = h.wb.editor_line(h.host.doc());
    assert!(
        line.as_ref()
            .is_some_and(|(t, refused)| *refused && t.contains("circulaire")),
        "{line:?}"
    );
    h.key(Key::Enter);
    h.frame(Vec::new());
    h.frame(Vec::new());
    assert!(h.wb.editor.is_some(), "refused: the editor stays open");
    let line = h.wb.editor_line(h.host.doc());
    assert!(
        line.as_ref()
            .is_some_and(|(t, refused)| *refused && t.contains("circulaire")),
        "{line:?} / {:?}",
        h.wb.editor.as_ref().and_then(|e| e.error.clone())
    );
}
