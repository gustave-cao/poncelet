//! Sessions sans fenêtre du lot 6 de la revue (doc 19) : Nouveau (pièce / assemblage,
//! R-601), export proposé à côté du document et retour à l'utilisateur (R-604, R-605).

use crate::model::tests_support::plate_host;
use crate::workbench::{NEW_ASSEMBLY, NEW_PART, PonceletWorkbench};
use egui::{RawInput, Rect, pos2, vec2};
use gustave_api::ExecOptions;
use gustave_document::Document;
use gustave_shell::{
    DocumentHost, GuardedAction, Shell, ShellOptions, UnsavedChoice, Workbench,
};
use gustave_widgets::toast::ToastKind;
use serde_json::json;

struct App {
    ctx: egui::Context,
    shell: Shell<PonceletWorkbench>,
}

impl App {
    fn new(host: DocumentHost) -> App {
        let ctx = egui::Context::default();
        let shell = Shell::new(
            &ctx,
            crate::config("test".into()),
            PonceletWorkbench::default(),
            host,
            ShellOptions::default(),
        );
        let mut app = App { ctx, shell };
        app.frame();
        app.frame();
        app
    }

    fn frame(&mut self) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
            ..RawInput::default()
        };
        self.shell.wait_idle();
        let shell = &mut self.shell;
        let mut out = self.ctx.run_ui(input, |ui| shell.frame_ui(ui));
        out.textures_delta.clear();
        self.shell.wait_idle();
    }
}

#[test]
fn new_assembly_and_new_part_replace_the_document_in_their_context() {
    let mut app = App::new(plate_host());
    assert_eq!(app.shell.workbench().toolbar_context(), Some("part"));
    // Pièce modifiée : la question vient d'abord.
    app.shell
        .guard_unsaved(&app.ctx, GuardedAction::New(Some(NEW_ASSEMBLY)));
    assert!(app.shell.unsaved_prompt().is_some());
    app.shell.resolve_unsaved(&app.ctx, UnsavedChoice::Discard);
    app.frame();
    app.frame();
    assert_eq!(app.shell.host().doc().objects().count(), 0);
    assert_eq!(app.shell.workbench().toolbar_context(), Some("assembly"));
    assert_eq!(
        app.shell.workbench().mode_label(),
        Some(gustave_widgets::Msg::ModeAssembly)
    );
    // Nouvelle pièce : document vierge non modifié, aucune question.
    app.shell
        .guard_unsaved(&app.ctx, GuardedAction::New(Some(NEW_PART)));
    assert!(app.shell.unsaved_prompt().is_none());
    app.frame();
    assert_eq!(app.shell.workbench().toolbar_context(), Some("part"));
}

#[test]
fn the_file_section_and_the_assembly_mode_are_offered_on_a_part() {
    let config = crate::config("test".into());
    // Groupe « Fichier » de la disposition du ruban (ADR-0042), dans un onglet de la pièce.
    let layout = config.ribbon.clone().expect("layout");
    let file_in_part = layout.tabs.iter().any(|t| {
        t.shown_in(Some("part"))
            && t.groups.iter().any(|g| {
                g.title == gustave_widgets::Msg::SectionFile.into() && g.shown_in(Some("part"))
            })
    });
    assert!(file_in_part);
    assert!(
        config
            .modes
            .iter()
            .any(|(m, on)| *m == gustave_widgets::Msg::ModeAssembly && *on)
    );
    let wb = PonceletWorkbench::default();
    let ops: Vec<&str> = wb.file_operations().iter().map(|f| f.op).collect();
    assert_eq!(ops, ["design.import", "design.export"]);
    assert_eq!(wb.new_documents().len(), 2);
}

#[test]
fn the_export_is_proposed_next_to_the_document_and_reports_the_written_file() {
    let dir = std::env::temp_dir().join(format!("poncelet-lot6-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let mut host = crate::demo::new_host(Document::new(""));
    host.execute(
        "design.plate",
        json!({"width": 60, "height": 40, "thickness": "8 mm", "hole_diameter": "6 mm"}),
        ExecOptions::default(),
    )
    .expect("plate");
    host.save(Some(&dir.join("plaque.gustave"))).expect("save");
    let mut app = App::new(host);
    app.shell.run_entry(&app.ctx, "design.export");
    app.frame();
    let d = app.shell.dialog().expect("export dialog");
    let path = d.draft_params()["path"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(path, dir.join("plaque.step").display().to_string());
    app.shell.apply_dialog();
    app.frame();
    app.frame();
    assert!(dir.join("plaque.step").is_file());
    // Nom du fichier dans le texte, chemin complet au survol (R-1133).
    let toasts: Vec<(ToastKind, String)> = app
        .shell
        .toasts()
        .items()
        .iter()
        .map(|t| {
            (
                t.kind,
                format!("{} {}", t.text, t.detail.clone().unwrap_or_default()),
            )
        })
        .collect();
    assert!(
        toasts
            .iter()
            .any(|(k, t)| *k == ToastKind::Success && t.contains(&path) && t.contains('4')),
        "{toasts:?}"
    );
    let text = std::fs::read_to_string(dir.join("plaque.step")).expect("step");
    assert_eq!(text.matches("=CYLINDRICAL_SURFACE(").count(), 4);
    let _ = std::fs::remove_dir_all(&dir);
}
