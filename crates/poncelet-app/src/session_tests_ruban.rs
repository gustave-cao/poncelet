//! Ruban à onglets (ADR-0041) : onglets de la pièce, de l'assemblage et de l'esquisse,
//! chaque outil dans un seul onglet, raccourcis et palette indépendants de l'onglet.
//! Fichier propre au lot (inclus depuis session_tests.rs).

use super::App;
use crate::{TAB_FABRICATION, TAB_INSPECT, TAB_JEWELRY, TAB_MODEL, TAB_SKETCH, TAB_TOOLS};
use egui::{Event, Key, Modifiers};
use gustave_shell::ToolEntry;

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
fn every_tool_of_the_ribbon_has_one_tab_and_one_palette_entry() {
    let config = crate::config("test".into());
    let tabs = config.entry_tabs();
    let mut ids = Vec::new();
    for (e, t) in config.toolbar.iter().zip(&tabs) {
        let id = match e {
            ToolEntry::Action(a) => a.id().to_string(),
            ToolEntry::Mode(m) => m.command.to_string(),
            _ => continue,
        };
        assert!(
            matches!(
                *t,
                Some(
                    TAB_SKETCH
                        | TAB_MODEL
                        | TAB_JEWELRY
                        | TAB_FABRICATION
                        | TAB_INSPECT
                        | TAB_TOOLS
                )
            ),
            "{id}: {t:?}"
        );
        assert!(!ids.contains(&id), "{id} twice");
        ids.push(id);
    }
    // La palette propose chaque outil, quel que soit l'onglet affiché.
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

#[test]
fn the_part_shows_solid_inspect_and_tools_tabs() {
    let mut app = App::new(crate::demo::demo_host());
    let texts = painted(&mut app);
    assert_eq!(
        app.shell.ribbon_tabs(),
        [
            TAB_MODEL,
            TAB_JEWELRY,
            TAB_FABRICATION,
            TAB_INSPECT,
            TAB_TOOLS
        ]
    );
    assert_eq!(app.shell.ribbon_tab(), Some(TAB_MODEL));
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
    assert!(!texts.iter().any(|s| s == "Extrusion"), "{texts:?}");
    assert!(app.shell.set_ribbon_tab(TAB_TOOLS));
    let texts = painted(&mut app);
    for t in ["Paramètres", "Importer", "Exporter", "Fichier"] {
        assert!(texts.iter().any(|s| s == t), "{t} in {texts:?}");
    }
}

/// Lot BJ : l'onglet Bijouterie de la pièce et l'onglet Fabrication (doc 23, phase 3),
/// sans repli à 1280 px ; absents de l'assemblage.
#[test]
fn the_jewelry_tab_groups_stones_settings_rings_and_casting() {
    let mut app = App::new(crate::demo::demo_host());
    assert!(app.shell.set_ribbon_tab(TAB_JEWELRY));
    let texts = painted(&mut app);
    for t in [
        "Bijouterie",
        "Pierres",
        "Pierre",
        "Estimer une pierre",
        "Sertis",
        "Serti",
        "Ouvrir / sertir",
        "Bagues",
        "Bague",
        "Tailles de bague",
        "Changer la taille",
        "Voir la pierre briller",
    ] {
        assert!(texts.iter().any(|s| s == t), "{t} in {texts:?}");
    }
    assert!(!texts.iter().any(|s| s.ends_with('▾')), "{texts:?}");
    // Doc 23, phase 3 : la fabrication a son onglet, lui aussi sans repli à 1280 px.
    assert!(app.shell.set_ribbon_tab(TAB_FABRICATION));
    let texts = painted(&mut app);
    for t in [
        "Fabrication",
        "Fonte",
        "Exporter pour la fonte",
        "Vérifier avant la fonte",
        "Récapitulatif",
        "Tige de coulée",
        "Impression 3D",
        "Conseils d'impression",
    ] {
        assert!(texts.iter().any(|s| s == t), "{t} in {texts:?}");
    }
    assert!(!texts.iter().any(|s| s.ends_with('▾')), "{texts:?}");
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
    ] {
        assert!(texts.iter().any(|s| s == t), "{t} in {texts:?}");
    }
    app.shell.request(gustave_shell::ShellRequest::Command(
        crate::workbench::FINISH_SKETCH,
    ));
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(app.shell.ribbon_tab(), Some(TAB_TOOLS));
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
        "Visser",
        "Supprimer",
    ] {
        assert!(texts.iter().any(|s| s == t), "{t} in {texts:?}");
    }
    assert!(!texts.iter().any(|s| s == "Solide"), "{texts:?}");
    assert!(app.shell.set_ribbon_tab(TAB_INSPECT));
    let texts = painted(&mut app);
    for t in ["Interférences", "Nomenclature", "Rapports"] {
        assert!(texts.iter().any(|s| s == t), "{t} in {texts:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
