//! Ruban à onglets (ADR-0041, ADR-0042) : onglets de la pièce, de l'assemblage et de
//! l'esquisse, boutons à menu, chaque outil placé par la disposition `ribbon.toml`,
//! raccourcis et palette indépendants de l'onglet et des menus, rien de replié à 1280 px.
//! Fichier propre au lot (inclus depuis session_tests.rs).

use super::App;
use crate::{TAB_INSPECT, TAB_JEWELRY, TAB_MODEL, TAB_SKETCH, TAB_TOOLS};
use egui::{Event, Key, Modifiers};
use gustave_shell::tool_entry_id;

fn painted(app: &mut App) -> Vec<String> {
    fn walk(shape: &egui::Shape, texts: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => texts.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, texts)),
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for _ in 0..4 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1280.0, 800.0),
            )),
            ..egui::RawInput::default()
        };
        app.shell.wait_idle();
        let shell = &mut app.shell;
        let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
        out.textures_delta.clear();
        app.shell.wait_idle();
        texts.clear();
        for c in &out.shapes {
            walk(&c.shape, &mut texts);
        }
    }
    texts
}

#[test]
fn every_tool_is_placed_by_the_layout_and_has_one_palette_entry() {
    let config = crate::config("test".into());
    let layout = config.ribbon.clone().expect("layout");
    let mut ids: Vec<String> = Vec::new();
    for e in &config.toolbar {
        let Some(id) = tool_entry_id(e) else { continue };
        assert!(!ids.iter().any(|i| i == id), "{id} twice in the catalogue");
        ids.push(id.to_string());
    }
    // La disposition ne nomme que des outils du catalogue, avec des titres traduits, et
    // place chaque outil du catalogue.
    let problems = layout.problems(|t| ids.iter().any(|i| i == t), false);
    assert!(problems.is_empty(), "{problems:?}");
    let placed = layout.tool_ids();
    for id in &ids {
        assert!(placed.contains(&id.as_str()), "{id} is not in ribbon.toml");
    }
    for t in &layout.tabs {
        assert!(
            matches!(
                t.id.as_str(),
                TAB_SKETCH | TAB_MODEL | TAB_JEWELRY | TAB_INSPECT | TAB_TOOLS
            ),
            "{}",
            t.id
        );
    }
    // La palette propose chaque outil, quel que soit l'onglet affiché ou le menu.
    let app = App::new(crate::demo::demo_host());
    let palette: Vec<String> = app
        .shell
        .palette_entries(&app.ctx)
        .into_iter()
        .map(|i| i.id)
        .collect();
    for id in &ids {
        assert!(
            palette
                .iter()
                .any(|p| p == id || p.strip_prefix("ui.action.") == Some(id)),
            "{id} in the palette"
        );
    }
}

/// No group folded into « Title ▾ » and no label cut (R-1143, ADR-0041).
fn assert_unfolded(texts: &[String]) {
    assert!(
        !texts.iter().any(|t| t.ends_with(" ▾")),
        "a group is folded at 1280 px: {texts:?}"
    );
}

#[test]
fn split_buttons_show_their_main_tool_and_keep_the_others_shortcuts() {
    let mut app = App::new(crate::demo::demo_host());
    let texts = painted(&mut app);
    // Créer › Extrusion ▾ (Enlèvement), Révolution ▾ (Balayage, Lissage), Perçage ▾
    // (Filetage) ; Modifier › Congé ▾ (Chanfrein) ; Construire › Plan ▾ (Axe, Point 3D).
    for t in [
        "Extrusion",
        "Révolution",
        "Perçage",
        "Congé",
        "Répétition",
        "Plan",
    ] {
        assert!(texts.iter().any(|s| s == t), "{t} in {texts:?}");
    }
    for t in [
        "Enlèvement",
        "Balayage",
        "Lissage",
        "Filetage",
        "Chanfrein",
        "Symétrie",
        "Axe",
    ] {
        assert!(!texts.iter().any(|s| s == t), "{t} is in a menu: {texts:?}");
    }
    assert_unfolded(&texts);
    // Maj+F (Congé) et le menu : le choix d'un outil du menu le rend principal.
    app.shell
        .choose_ribbon_menu_tool("design.fillet", "design.chamfer");
    let texts = painted(&mut app);
    assert!(texts.iter().any(|s| s == "Chanfrein"), "{texts:?}");
    assert_eq!(
        app.shell.ribbon_menu_tool("design.fillet").as_deref(),
        Some("design.chamfer")
    );
}

#[test]
fn the_part_shows_solid_inspect_and_tools_tabs() {
    let mut app = App::new(crate::demo::demo_host());
    let texts = painted(&mut app);
    assert_eq!(
        app.shell.ribbon_tabs(),
        [TAB_MODEL, TAB_JEWELRY, TAB_INSPECT, TAB_TOOLS]
    );
    assert_eq!(app.shell.ribbon_tab().as_deref(), Some(TAB_MODEL));
    // « Solide » n'a pas de sous-onglets : pas de second bandeau (ADR-0042) ; la
    // Bijouterie, elle, en a.
    assert!(!app.shell.ribbon_pages_row());
    assert!(app.shell.set_ribbon_tab(TAB_JEWELRY));
    assert!(app.shell.ribbon_pages_row());
    assert!(app.shell.set_ribbon_tab(TAB_MODEL));
    for t in [
        "Solide",
        "Inspecter",
        "Outils",
        "Créer",
        "Modifier",
        "Répétitions",
        "Construire",
    ] {
        assert!(texts.iter().any(|s| s == t), "{t} in {texts:?}");
    }
    // Mesurer est dans « Inspecter » : pas peint, mais M l'active toujours.
    assert!(!texts.iter().any(|s| s == "Mesurer"), "{texts:?}");
    app.frame(vec![Event::Key {
        key: Key::M,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    app.frame(Vec::new());
    assert!(app.wb().measuring(), "M starts the measure");
    assert!(app.shell.set_ribbon_tab(TAB_INSPECT));
    let texts = painted(&mut app);
    for t in ["Mesurer", "Vérifier", "Contrôler"] {
        assert!(texts.iter().any(|s| s == t), "{t} in {texts:?}");
    }
    assert_unfolded(&texts);
    assert!(!texts.iter().any(|s| s == "Extrusion"), "{texts:?}");
    assert!(app.shell.set_ribbon_tab(TAB_TOOLS));
    let texts = painted(&mut app);
    for t in ["Paramètres", "Importer", "Exporter", "Fichier"] {
        assert!(texts.iter().any(|s| s == t), "{t} in {texts:?}");
    }
}

/// Lot BJ (ADR-0042) : l'onglet Bijouterie de la pièce a quatre pages sur le second
/// bandeau — Pierres, Sertis, Bagues et apprêts, Fabrication —, chacune sans repli à
/// 1280 px ; absent de l'assemblage.
#[test]
fn the_jewelry_tab_has_pages_for_stones_settings_rings_and_fabrication() {
    let mut app = App::new(crate::demo::demo_host());
    assert!(app.shell.set_ribbon_tab(TAB_JEWELRY));
    let texts = painted(&mut app);
    assert_eq!(
        app.shell.ribbon_pages(),
        ["stones", "settings", "rings", "fabrication"]
    );
    assert_eq!(app.shell.ribbon_path().as_deref(), Some("jewelry/stones"));
    for t in [
        "Bijouterie",
        "Pierres",
        "Sertis",
        "Bagues et apprêts",
        "Fabrication",
        "Pierre",
        "Estimer une pierre",
        "Comparer 1:1",
        "Voir la pierre briller",
    ] {
        assert!(texts.iter().any(|s| s == t), "{t} in {texts:?}");
    }
    // Gabarits 3D et Mire photo : dans le menu de « Comparer 1:1 ».
    for t in ["Gabarits 3D", "Mire photo"] {
        assert!(!texts.iter().any(|s| s == t), "{t} is in a menu: {texts:?}");
    }
    assert_unfolded(&texts);
    let pages: [(&str, &[&str]); 3] = [
        (
            "jewelry/settings",
            &["Serti", "Poser dans le métal", "Ouvrir / sertir"],
        ),
        (
            "jewelry/rings",
            &[
                "Bague",
                "Changer la taille",
                "Tailles de bague",
                "Apprêts",
                "Bélière ou tige",
            ],
        ),
        (
            "jewelry/fabrication",
            &[
                "Fonte",
                "Vérifier avant la fonte",
                "Exporter pour la fonte",
                "Tige de coulée",
                "Récapitulatif",
                "Impression 3D",
                "Conseils d'impression",
            ],
        ),
    ];
    for (path, shown) in pages {
        assert!(app.shell.set_ribbon_tab(path), "{path}");
        let texts = painted(&mut app);
        for t in shown {
            assert!(texts.iter().any(|s| s == t), "{path}: {t} in {texts:?}");
        }
        assert_unfolded(&texts);
    }
    // La page choisie revient avec l'onglet.
    assert!(app.shell.set_ribbon_tab(TAB_MODEL));
    assert!(app.shell.set_ribbon_tab(TAB_JEWELRY));
    assert_eq!(
        app.shell.ribbon_path().as_deref(),
        Some("jewelry/fabrication")
    );
    app.shell
        .trigger_action(&app.ctx.clone(), crate::CASTING_EXPORT_ACTION);
    app.frame(Vec::new());
    assert_eq!(app.shell.open_operation(), Some("design.export"));
    let params = app
        .shell
        .dialog()
        .and_then(|d| d.params_json())
        .expect("params");
    assert_eq!(params["setting_state"], "open");
    assert_eq!(params["exclude_stones"], true);
    assert_eq!(params["format"], "stl");
}

#[test]
fn the_sketch_shows_its_own_tab_and_gives_the_previous_one_back() {
    let mut app = App::new(crate::demo::demo_host());
    assert!(app.shell.set_ribbon_tab(TAB_TOOLS));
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
    let texts = painted(&mut app);
    assert_eq!(app.shell.ribbon_tabs(), [TAB_SKETCH]);
    for t in [
        "Esquisse",
        "Ligne",
        "Ajuster",
        "Contraindre",
        "Terminer l'esquisse",
        "Rectangle",
        "Cercle",
    ] {
        assert!(texts.iter().any(|s| s == t), "{t} in {texts:?}");
    }
    // Polygone, Rainure, Arc, Prolonger : dans les menus, leur raccourci reste.
    for t in ["Polygone", "Rainure", "Arc", "Prolonger"] {
        assert!(!texts.iter().any(|s| s == t), "{t} is in a menu: {texts:?}");
    }
    assert_unfolded(&texts);
    app.shell.request(gustave_shell::ShellRequest::Command(
        crate::workbench::FINISH_SKETCH,
    ));
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(app.shell.ribbon_tab().as_deref(), Some(TAB_TOOLS));
}

#[test]
fn the_assembly_names_its_main_tab_assembly() {
    let dir = std::env::temp_dir().join(format!("poncelet-ruban-{}", std::process::id()));
    let host = crate::demo::assembly_host(&dir).expect("assembly");
    let mut app = App::new(host);
    let texts = painted(&mut app);
    assert_eq!(app.shell.ribbon_tabs(), [TAB_MODEL, TAB_INSPECT, TAB_TOOLS]);
    for t in [
        "Assemblage",
        "Composants",
        "Liaisons",
        "Insérer",
        "Liaison",
        "Supprimer",
    ] {
        assert!(texts.iter().any(|s| s == t), "{t} in {texts:?}");
    }
    assert!(!texts.iter().any(|s| s == "Solide"), "{texts:?}");
    assert!(app.shell.set_ribbon_tab(TAB_INSPECT));
    let texts = painted(&mut app);
    // Interférences : dans le menu de « Vérifier ».
    for t in ["Vérifier", "Nomenclature", "Rapports"] {
        assert!(texts.iter().any(|s| s == t), "{t} in {texts:?}");
    }
    assert!(!texts.iter().any(|s| s == "Interférences"), "{texts:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
