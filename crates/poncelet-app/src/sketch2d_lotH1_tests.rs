// Tests de l'éditeur 2D de la revue doc 19, lot H1 (avant la 0.1 alpha : esquisse et
// environnement). Fichier propre au lot, inclus depuis `sketch2d.rs`.

use super::*;

/// Sketch `S` (XY, origin and axes) holding one horizontal line from (-20, 10) to
/// (20, 10), selected for editing with `tool`; fixed framing (5 px/mm, origin at the
/// centre of the view).
fn line_session(tool: Option<&'static str>) -> Harness {
    let mut h = Harness::new(tool);
    h.exec("design.sketch.create", json!({"name": "S", "references": true}));
    h.exec(
        "sketch.draw",
        json!({"sketch": "S", "shape": {"line": {"start": [-20.0, 10.0], "end": [20.0, 10.0]}}}),
    );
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

fn hint_count(h: &Harness) -> usize {
    h.toasts
        .items()
        .iter()
        .filter(|t| t.text == Msg::SkFinishHint.text())
        .count()
}

/// R-1502 : outil Cote, cote posée et validée par Entrée ; une Entrée de trop ne quitte
/// pas l'esquisse (l'outil reste, un rappel une seule fois), Échap désactive l'outil, puis
/// plus rien ne se passe.
#[test]
fn r1502_extra_enter_after_a_dimension_keeps_the_tool_and_the_sketch() {
    let mut h = line_session(Some(DIMENSION_TOOL));
    let on_line = h.screen(-10.0, 10.0);
    h.click(on_line, PointerButton::Primary);
    assert_eq!(h.wb.dim_tool.picks().len(), 1);
    let at = h.screen(-10.0, 25.0);
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(Vec::new());
    h.click(at, PointerButton::Primary);
    h.wb.editor.as_mut().expect("editor").text = "25".into();
    h.frame(Vec::new());
    let before = h.undo_count();
    h.key(Key::Enter);
    assert!(h.wb.editor.is_none());
    assert_eq!(h.undo_count(), before + 1);
    // Entrée de trop : l'outil Cote reste actif, l'esquisse aussi.
    h.key(Key::Enter);
    h.key(Key::Enter);
    assert_eq!(h.tool, Some(DIMENSION_TOOL));
    assert_eq!(h.wb.current_sketch(), Some("S"));
    assert_eq!(hint_count(&h), 1, "one hint per sketch session");
    // Échap : l'outil est désactivé ; Échap encore : rien (toujours dans l'esquisse).
    h.key(Key::Escape);
    assert_eq!(h.tool, None);
    h.key(Key::Escape);
    assert_eq!(h.wb.current_sketch(), Some("S"));
    assert_eq!(hint_count(&h), 1);
}

/// R-1502 : Échap vide d'abord la sélection (sans outil), et l'Échap suivant ne quitte pas
/// l'esquisse.
#[test]
fn r1502_escape_clears_the_selection_first() {
    let mut h = line_session(None);
    let on_line = h.screen(-10.0, 10.0);
    h.click(on_line, PointerButton::Primary);
    assert_eq!(h.wb.sel.len(), 1);
    h.key(Key::Escape);
    assert!(h.wb.sel.is_empty());
    assert_eq!(hint_count(&h), 0);
    h.key(Key::Escape);
    assert_eq!(h.wb.current_sketch(), Some("S"));
    assert_eq!(hint_count(&h), 1);
}

/// ESQ3-14 (R-1507) : le menu « Contraintes pour la sélection » se ferme dès que
/// l'esquisse change (contrainte posée par la barre de sélection, annulation) : resté
/// ouvert, il masquait les clics suivants.
#[test]
fn r1507_constraint_menu_closes_when_the_sketch_changes() {
    let mut h = line_session(None);
    h.click(h.screen(-10.0, 10.0), PointerButton::Primary);
    h.wb.request_constrain();
    h.frame(Vec::new());
    assert!(h.wb.constrain_menu);
    // Ce que fait la barre de sélection : une contrainte appliquée hors du menu.
    h.exec(
        "sketch.draw",
        json!({"sketch": "S", "shape": {"line": {"start": [-20.0, -10.0], "end": [20.0, -15.0]}}}),
    );
    h.frame(Vec::new());
    assert!(!h.wb.constrain_menu);
}

/// ESQ3-4 (R-1507) : une longueur à 0 est refusée comme une valeur négative (la ligne
/// serait réduite à un point) ; l'éditeur reste ouvert avec le message.
#[test]
fn r1507_zero_length_dimension_is_refused() {
    let mut h = line_session(Some(DIMENSION_TOOL));
    h.click(h.screen(-10.0, 10.0), PointerButton::Primary);
    let at = h.screen(-10.0, 25.0);
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(Vec::new());
    h.click(at, PointerButton::Primary);
    h.wb.editor.as_mut().expect("editor").text = "0".into();
    h.frame(Vec::new());
    let before = h.undo_count();
    h.key(Key::Enter);
    assert_eq!(h.undo_count(), before, "nothing created");
    let ed = h.wb.editor.as_ref().expect("editor stays open");
    let msg = ed.error.as_deref().unwrap_or_default();
    assert!(msg.contains("strictement positive"), "{msg}");
}
