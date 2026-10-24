// Tests de la revue doc 19, vague de contrôle, lot A : bulle de l'éditeur de cote
// (`editor_ui`, R-1106 et R-1107). Fichier propre au lot, inclus depuis `sketch2d.rs`.

use super::*;

/// A 30 mm line with a driving length dimension, the value editor open on it (double
/// click on its label); returns the harness and the dimension.
fn editor_on_dimension() -> (Harness, u32) {
    let mut h = Harness::new(Some(DIMENSION_TOOL));
    h.exec("sketch.create", json!({"name": "S"}));
    let drawn = h.exec(
        "sketch.draw",
        json!({"sketch": "S", "shape": {"line": {"start": [0.0, 0.0], "end": [30.0, 0.0]}}}),
    );
    let l = drawn["entities"][0].clone();
    let r = h.exec(
        "sketch.dimension",
        json!({"sketch": "S", "entities": [l], "value": "30 mm", "at": [15.0, 8.0]}),
    );
    h.frame(Vec::new());
    h.frame(Vec::new());
    let id = r["constraint"].as_u64().expect("constraint") as u32;
    let at = h.dim_label(id);
    h.click(at, PointerButton::Primary);
    h.click(at, PointerButton::Primary);
    assert!(h.wb.editor.is_some(), "editor open");
    h.frame(Vec::new());
    (h, id)
}

fn bubble(h: &Harness) -> egui::Rect {
    let id = egui::Id::unique("sk-dim-editor").with("area");
    h.ctx
        .memory(|m| m.area_rect(id))
        .expect("dimension editor area")
}

// R-1106 (régression de R-113) : une valeur refusée (« abc » + Entrée) garde une bulle
// étroite et basse, posée dans le canevas ; le message se replie sur sa largeur.
#[test]
fn a_refused_value_keeps_a_narrow_bubble() {
    let (mut h, _) = editor_on_dimension();
    let normal = bubble(&h);
    let field = ValueField::edit_id("sk-dim-editor");
    h.ctx.memory_mut(|m| m.request_focus(field));
    h.frame(Vec::new());
    h.text("abc");
    for _ in 0..3 {
        h.frame(Vec::new());
    }
    let typed = bubble(&h);
    h.key(Key::Enter);
    for _ in 0..3 {
        h.frame(Vec::new());
    }
    assert!(h.wb.editor.as_ref().is_some_and(|e| e.error.is_some()));
    let refused = bubble(&h);
    for (what, r) in [("typed", typed), ("refused", refused)] {
        assert!(r.width() <= 340.0, "{what}: {r:?}");
        assert!(r.height() <= normal.height() + 80.0, "{what}: {r:?} vs {normal:?}");
        assert!((r.top() - normal.top()).abs() < 1.0, "{what}: {r:?} vs {normal:?}");
    }
}

// R-1107 (reste de R-116) : après un clic sur la case « Cote de référence » (le focus
// quitte le champ), Entrée applique la bascule.
#[test]
fn enter_after_the_reference_box_applies_the_switch() {
    let (mut h, id) = editor_on_dimension();
    // État après un clic sur la case : référence cochée, focus hors du champ.
    let field = ValueField::edit_id("sk-dim-editor");
    h.ctx.memory_mut(|m| m.surrender_focus(field));
    h.wb.editor.as_mut().expect("editor").reference = true;
    h.frame(Vec::new());
    assert!(!h.ctx.memory(|m| m.has_focus(field)));
    let before = h.undo_count();
    h.key(Key::Enter);
    assert!(h.wb.editor.is_none(), "{:?}", h.wb.editor);
    assert_eq!(h.undo_count(), before + 1);
    assert!(h.sketch_named("S").is_driven(ConstraintId(id)));
}
