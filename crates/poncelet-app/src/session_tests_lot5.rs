// Sessions complètes de la revue doc 19, lot 5 : vue, navigation, mise en page (R-501 à
// R-516). Fichier propre au lot, inclus depuis `session_tests.rs`.

use super::*;
use gustave_viewport::StandardView;

/// Enters the sketch mode on the first sketch of the plate.
fn enter_sketch(app: &mut App) {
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
    assert_eq!(app.wb().mode(), crate::workbench::Mode::Sketch);
}

// R-501 : en sortant de l'esquisse, la vue normale au plan cède la place à une vue
// isométrique cadrée (esquisse et pièce visibles).
#[test]
fn finishing_a_sketch_returns_to_a_framed_iso_view() {
    let mut app = App::new(plate_host());
    app.shell
        .workbench_mut()
        .view_mut()
        .set_view(StandardView::Top);
    app.frame(Vec::new());
    enter_sketch(&mut app);
    app.shell.request(gustave_shell::ShellRequest::Command(
        crate::workbench::FINISH_SKETCH,
    ));
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    assert_eq!(app.wb().mode(), crate::workbench::Mode::Model);
    assert_eq!(
        app.wb().view().camera.current_view(),
        Some(StandardView::Iso)
    );
    // Cadrée : la plaque entière est à l'écran.
    let rect = app.wb().view().last_rect().expect("rect");
    for p in [Vec3::new(0.0, 0.0, 0.0), Vec3::new(60.0, 40.0, 8.0)] {
        let s = app.screen_of(p);
        assert!(rect.contains(s), "{p:?} at {s:?} outside {rect:?}");
    }
}

// R-501 : une extrusion ouverte dans une vue alignée sur un axe passe en isométrique.
#[test]
fn extrusion_opened_in_an_axis_view_turns_to_iso() {
    let mut app = App::new(plate_host());
    app.shell
        .workbench_mut()
        .view_mut()
        .set_view(StandardView::Front);
    app.frame(Vec::new());
    app.shell.trigger_action(&app.ctx.clone(), "design.extrude");
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(app.shell.open_operation(), Some("design.extrude"));
    assert_eq!(
        app.wb().view().camera.current_view(),
        Some(StandardView::Iso)
    );
}

// R-502 : le dialogue ancré occupe la colonne de droite, à la place de Propriétés ; la
// vue (et son cube, dans son coin haut droit) reste entièrement dégagée.
#[test]
fn docked_dialog_fills_the_properties_column_clear_of_the_view() {
    let mut app = App::new(plate_host());
    app.shell.trigger_action(&app.ctx.clone(), "design.fillet");
    app.frame(Vec::new());
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("fillet dialog");
    assert!(d.is_docked());
    let dock = d.dock_rect().expect("docked in the column");
    let view = app.wb().view().last_rect().expect("view");
    assert!(
        dock.left() >= view.right() - 1.0,
        "dialog {dock:?} over the view {view:?}"
    );
    assert!((dock.right() - 1280.0).abs() < 1.0, "{dock:?}");
    assert!(dock.width() >= 280.0, "room for the fields: {dock:?}");
}

// R-503 : F = Tout voir partout, le congé n'a plus de raccourci ; aide groupée sans
// doublon, avec les touches de la vue 3D.
#[test]
fn f_fits_everywhere_and_the_help_is_grouped() {
    let mut app = App::new(plate_host());
    app.frame(vec![Event::Key {
        key: egui::Key::F,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    app.frame(Vec::new());
    assert_eq!(app.shell.open_operation(), None, "F no longer opens Fillet");
    let groups = app.shell.shortcut_groups(&app.ctx);
    let general = &groups[0].1;
    assert!(
        general.iter().any(|(l, k)| l == "Tout voir" && k == "F"),
        "{general:?}"
    );
    let redo: Vec<_> = general.iter().filter(|(l, _)| l == "Rétablir").collect();
    assert_eq!(redo.len(), 1, "one line per command: {general:?}");
    assert!(redo[0].1.contains(" / "), "both keys: {redo:?}");
    let all: Vec<&(String, String)> = groups.iter().flat_map(|(_, l)| l).collect();
    // Congé : Maj+F depuis le lot G (R-1401), jamais F seul.
    assert!(all.iter().any(|(l, k)| l == "Congé" && k == "Maj+F"));
    let titles: Vec<&str> = groups.iter().map(|(t, _)| t.as_str()).collect();
    assert!(titles.contains(&"Esquisse"), "{titles:?}");
    assert!(titles.contains(&"Vue 3D"), "{titles:?}");
    let view = &groups.iter().find(|(t, _)| t == "Vue 3D").expect("view").1;
    assert!(
        view.iter().any(|(l, k)| l == "Vue arrière" && k == "Ctrl+1"),
        "{view:?}"
    );
}

// R-511 : la palette propose les commandes de l'interface en français, avec leurs
// raccourcis ; aucune opération brute hors mode développeur.
#[test]
fn palette_lists_user_commands_not_the_api() {
    let app = App::new(plate_host());
    let items = app.shell.palette_entries(&app.ctx);
    assert!(
        !items.iter().any(|i| i.id.starts_with("core.") || i.risk.is_some()),
        "raw operations hidden"
    );
    let extrude = items
        .iter()
        .find(|i| i.title == "Extrusion")
        .expect("Extrusion");
    assert_eq!(extrude.shortcut.as_deref(), Some("E"));
    assert!(!extrude.description.is_empty(), "French hint");
    // Les actions du contexte courant (pièce) viennent avant celles de l'esquisse.
    let pos = |t: &str| items.iter().position(|i| i.title == t).expect(t);
    assert!(pos("Extrusion") < pos("Ligne"));
    // Choisir l'entrée ouvre l'opération comme le bouton de la barre.
    let mut app = app;
    app.shell.run_entry(&app.ctx.clone(), &extrude.id.clone());
    app.frame(Vec::new());
    assert_eq!(app.shell.open_operation(), Some("design.extrude"));
}

// R-514 : retour d'état de la tâche en cours dans la vue 3D.
#[test]
fn the_3d_view_says_what_it_expects() {
    let mut app = App::new(plate_host());
    assert_eq!(app.wb().task_hint(None), None, "nothing going on");
    let hint = app.wb().task_hint(Some("design.fillet")).expect("dialog hint");
    assert!(hint.contains("panneau de droite"), "{hint}");
    app.shell.request(gustave_shell::ShellRequest::Command(
        crate::workbench::NEW_SKETCH,
    ));
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(app.wb().support_choice().is_some(), "support asked");
    let hint = app.wb().task_hint(None).expect("hint");
    assert!(hint.contains("face plane"), "{hint}");
}

// R-510 : le bouton d'orbite (droit) fait le panoramique en esquisse.
#[test]
fn sketch_pans_with_the_orbit_button_of_the_preference() {
    assert_eq!(
        crate::sketch2d::sketch_pan_button("right"),
        Some(egui::PointerButton::Secondary)
    );
    assert_eq!(crate::sketch2d::sketch_pan_button("middle"), None);
    assert_eq!(crate::sketch2d::sketch_pan_button("left"), None);
}

// R-516 : un filetage cosmétique se voit dans la vue 3D (anneaux au pas sur la face).
#[test]
fn cosmetic_thread_is_drawn_on_the_threaded_face() {
    let mut app = App::new(shaft_host());
    let mesh = app.wb().bodies()[0].mesh.clone();
    let side = (0..256)
        .map(|f| mesh.face_name(f).to_string())
        .find(|n| n.contains("side"))
        .expect("side");
    let face = mesh.face_index(&side).expect("face");
    let (_, axis, r, (t0, t1)) = crate::model::cylinder_of_face(&mesh, face).expect("cylinder");
    assert!((r.abs() - 6.0).abs() < 0.05, "radius {r}");
    assert!(axis.z.abs() > 0.99 && (t1 - t0 - 25.0).abs() < 0.1);
    let before = {
        let bodies = vec![(app.wb().bodies()[0].name.clone(), mesh.clone())];
        crate::model::cosmetic_thread_lines(app.shell.host().doc(), &bodies, [0, 0, 0, 255])
    };
    assert!(before.is_empty());
    app.shell.request(gustave_shell::ShellRequest::Execute {
        op: "design.thread".into(),
        params: json!({"target": "Shaft", "face": side, "designation": "M12x1.75"}),
    });
    app.frame(Vec::new());
    app.frame(Vec::new());
    let body = &app.wb().bodies()[0];
    let bodies = vec![(body.name.clone(), body.mesh.clone())];
    let lines =
        crate::model::cosmetic_thread_lines(app.shell.host().doc(), &bodies, [0, 0, 0, 255]);
    // 25 mm au pas de 1,75 : 14 anneaux, plus les deux cercles du fond.
    assert!(lines.len() >= 12, "{} lines", lines.len());
    let p = lines[0].points[0];
    assert!(
        ((p.x * p.x + p.y * p.y).sqrt() - 6.0).abs() < 0.1,
        "ring on the surface: {p:?}"
    );
}

// R-503 / R-506 : les touches de vue marchent sans que le pointeur soit sur la vue.
#[test]
fn view_keys_work_without_hovering_the_view() {
    let mut app = App::new(plate_host());
    app.frame(vec![Event::Key {
        key: egui::Key::Num1,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    assert_eq!(
        app.wb().view().camera.current_view(),
        Some(StandardView::Front)
    );
}

// R-505 : Ctrl++ n'agrandit plus toute l'interface.
#[test]
fn ctrl_plus_no_longer_scales_the_whole_interface() {
    let mut app = App::new(plate_host());
    let before = app.ctx.zoom_factor();
    for _ in 0..2 {
        app.frame(vec![Event::Key {
            key: egui::Key::Plus,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }]);
    }
    assert_eq!(app.ctx.zoom_factor(), before);
}

/// Every text painted during one frame.
fn painted_texts(app: &mut App) -> Vec<String> {
    fn walk(shape: &egui::Shape, texts: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => texts.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, texts)),
            _ => {}
        }
    }
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
        ..RawInput::default()
    };
    let shell = &mut app.shell;
    let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
    out.textures_delta.clear();
    app.shell.wait_idle();
    let mut texts = Vec::new();
    for c in &out.shapes {
        walk(&c.shape, &mut texts);
    }
    texts
}

// R-502 : Perçage montre type, taille et profondeur avant la liste des positions.
// Lot K3 du doc 19 (demande de l'utilisateur, ADR-0028) : l'ordre devient celui du perçage
// réel, Position → Entrée → Trou → Fond ; la position vient donc en premier.
#[test]
fn hole_dialog_puts_the_position_then_the_entry() {
    let mut app = App::new(plate_host());
    app.shell.trigger_action(&app.ctx.clone(), "design.hole");
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(app.shell.open_operation(), Some("design.hole"));
    let texts = painted_texts(&mut app);
    let pos = |t: &str| {
        texts
            .iter()
            .position(|s| s == t)
            .unwrap_or_else(|| panic!("{t} in {texts:?}"))
    };
    assert!(pos("POSITION") < pos("Positions des trous"));
    assert!(pos("Positions des trous") < pos("ENTRÉE DU TROU"));
    assert!(pos("ENTRÉE DU TROU") < pos("Lamage"));
}

// R-507 : à 1280 px, le ruban garde ses titres de groupes et ses libellés ; en esquisse
// aussi, sans changer de langue. Ruban à onglets (ADR-0041) : onglet « Solide ».
#[test]
fn compact_ribbon_keeps_titles_and_labels() {
    let mut app = App::new(plate_host());
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    let texts = painted_texts(&mut app);
    for t in ["Solide", "Créer", "Modifier", "Perçage"] {
        assert!(texts.iter().any(|s| s == t), "{t} in {texts:?}");
    }
    enter_sketch(&mut app);
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    let texts = painted_texts(&mut app);
    assert!(texts.iter().any(|s| s == "Ligne"), "{texts:?}");
    assert!(texts.iter().any(|s| s == "Terminer l'esquisse"), "{texts:?}");
}

// R-512 : un objet sélectionné : un seul titre « Propriétés », actions sous le nom.
#[test]
fn properties_title_is_not_repeated() {
    let mut app = App::new(plate_host());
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
    let texts = painted_texts(&mut app);
    let n = texts.iter().filter(|s| s.as_str() == "Propriétés").count();
    assert!(n <= 1, "{texts:?}");
    let pos = |t: &str| texts.iter().position(|s| s == t).expect(t);
    assert!(pos("Désactiver") < pos("Nom"), "{texts:?}");
}

// R-513 : plus de bibliothèque « bientôt » dans le panneau gauche.
#[test]
fn no_dead_library_placeholder_in_the_tree_panel() {
    let mut app = App::new(plate_host());
    let texts = painted_texts(&mut app);
    assert!(
        texts.iter().any(|t| t.contains("Plate")),
        "tree drawn: {texts:?}"
    );
    assert!(
        !texts
            .iter()
            .any(|t| t.contains("Bibliothèque") || t.contains("bientôt")),
        "{texts:?}"
    );
}
