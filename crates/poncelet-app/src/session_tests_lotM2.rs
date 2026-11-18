//! Sessions du lot M2 du doc 19 : plusieurs projets ouverts en onglets. « Ouvrir la
//! pièce » d'un assemblage l'ouvre dans un onglet de la même fenêtre ; chaque onglet a
//! son plan de travail (mode, vue) et son historique ; le bloc-notes suit l'onglet
//! affiché ; Ctrl+Tab passe à l'onglet suivant. Fichier propre au lot (inclus depuis
//! session_tests.rs).

use super::App;
use crate::workbench::PonceletWorkbench;
use egui::{Event, Key, Modifiers};
use gustave_shell::{Shell, ShellOptions, ShellRequest};

struct Dir(std::path::PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The demo assembly in an application whose « Open the part » opens a tab.
fn app(tag: &str) -> (App, Dir) {
    let dir = Dir(std::env::temp_dir().join(format!("poncelet-m2-{tag}-{}", std::process::id())));
    let host = crate::demo::assembly_host(&dir.0).expect("demo assembly");
    let ctx = egui::Context::default();
    let shell = Shell::new(
        &ctx,
        crate::config("test".into()),
        PonceletWorkbench::default().spawning_windows(true),
        host,
        ShellOptions::default(),
    );
    let mut app = App {
        ctx,
        shell,
        modifiers: Modifiers::NONE,
    };
    app.frame(Vec::new());
    app.frame(Vec::new());
    (app, dir)
}

fn open_part(app: &mut App, occurrence: &str) {
    let id = app
        .shell
        .host()
        .doc()
        .by_name(occurrence)
        .expect("occurrence")
        .id;
    app.shell
        .request(ShellRequest::Select(gustave_shell::Selection {
            object: Some(id.to_string()),
            entity: None,
        }));
    app.shell
        .request(ShellRequest::Command(crate::workbench::OPEN_PART));
    for _ in 0..3 {
        app.frame(Vec::new());
    }
}

#[test]
fn m2_open_the_part_opens_a_tab_with_its_own_document_and_history() {
    let (mut app, dir) = app("open");
    let occurrences = |app: &App| {
        app.shell
            .host()
            .doc()
            .objects()
            .filter(|o| o.kind == "design.occurrence")
            .count()
    };
    assert!(occurrences(&app) > 0);
    open_part(&mut app, "Support2");
    assert_eq!(app.shell.tab_count(), 2);
    assert_eq!(app.shell.active_tab(), 1);
    let tabs = app.shell.tabs();
    assert_eq!(
        tabs[1].path.as_deref(),
        Some(dir.0.join("support.gustave").as_path()),
        "{tabs:?}"
    );
    // Le document de la pièce, son historique propre (rien à annuler à l'ouverture).
    assert_eq!(occurrences(&app), 0);
    assert!(!app.shell.host().doc().is_empty());
    assert!(app.shell.host().doc().undo_labels().is_empty());
    // Même pièce une seconde fois : son onglet, pas un troisième.
    app.shell.switch_tab(0);
    app.frame(Vec::new());
    open_part(&mut app, "Support2");
    assert_eq!((app.shell.tab_count(), app.shell.active_tab()), (2, 1));
    // Ctrl+Tab : l'onglet suivant (l'assemblage).
    app.modifiers = Modifiers::COMMAND;
    app.frame(vec![Event::Key {
        key: Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    }]);
    app.modifiers = Modifiers::NONE;
    app.frame(Vec::new());
    assert_eq!(app.shell.active_tab(), 0);
    assert!(occurrences(&app) > 0);
    // La barre d'onglets montre les deux documents.
    let texts = super::vague_c::shown_texts(&mut app);
    assert!(texts.iter().any(|t| t.contains("support")), "{texts:?}");
}

#[test]
fn m2_closing_the_part_tab_keeps_the_assembly() {
    let (mut app, _dir) = app("close");
    let assembly_objects = app.shell.host().doc().len();
    open_part(&mut app, "Support2");
    assert_eq!(app.shell.tab_count(), 2);
    let ctx = app.ctx.clone();
    app.shell.close_tab(&ctx, 1);
    app.frame(Vec::new());
    assert_eq!(app.shell.unsaved_prompt(), None);
    assert_eq!(app.shell.tab_count(), 1);
    assert_eq!(app.shell.host().doc().len(), assembly_objects);
}
