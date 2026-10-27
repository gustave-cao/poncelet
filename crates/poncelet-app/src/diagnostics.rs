//! Notepad and state capture hooked into the workbench (lot K5 of doc 19, ADR-0030).
//!
//! Conception (français) : tout le lot K5 côté interface passe par ce module, pour
//! limiter les points d'accroche dans `workbench.rs` (un appel par image, les entrées du
//! menu ☰, l'aide des raccourcis, les préférences). Raccourcis : **F9** ouvre ou ferme
//! le bloc-notes, **Maj+F9** capture l'état ; les touches de fonction ne servent à rien
//! d'autre dans Poncelet (F2 renomme dans l'arbre, F seul est « Tout voir ») et
//! n'insèrent pas de texte : elles marchent même pendant une saisie.

use crate::blackbox::{AUTO_CAPTURE_KEY, BlackBox, MAX_AUTO, Situation};
use crate::notepad::{NoteBook, NoteContext, Notepad, NotepadRequest, tilde};
use egui::{Key, KeyboardShortcut, Modifiers};
use gustave_api::{ExecResult, OpError};
use gustave_shell::{MenuEntry, ViewportContext};
use gustave_widgets::toast::ToastKind;
use gustave_widgets::{Icon, Msg};
use std::collections::BTreeMap;

/// Workbench command: open or close the notepad.
pub const NOTEPAD: &str = "ui.poncelet.notepad";
/// Workbench command: capture the state.
pub const CAPTURE: &str = "ui.poncelet.capture_state";
/// Shortcut of the notepad.
pub const NOTEPAD_KEYS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F9);
/// Shortcut of the state capture.
pub const CAPTURE_KEYS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::SHIFT, Key::F9);

/// Notepad and black box of the session.
#[derive(Debug, Default)]
pub struct Diagnostics {
    /// The notepad.
    pub notepad: Notepad,
    /// The black box.
    pub blackbox: BlackBox,
}

impl Diagnostics {
    /// Notepad and black box in the configuration folder of the user (interactive
    /// sessions); memory only when there is none.
    pub fn from_config() -> Diagnostics {
        let Some(dir) = crate::blackbox::config_dir() else {
            return Diagnostics::default();
        };
        let path = dir.join("notes.json");
        let book = match NoteBook::load(&path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("poncelet: {}: {e}", path.display());
                NoteBook::default()
            }
        };
        Diagnostics {
            notepad: Notepad::new(book),
            blackbox: BlackBox::with_dir(&dir),
        }
    }

    /// Entries of the main menu.
    pub fn menu_entries() -> Vec<MenuEntry> {
        vec![
            MenuEntry {
                icon: Some(Icon::Text),
                label: Msg::MenuNotepad,
                keys: Some(NOTEPAD_KEYS),
                command: NOTEPAD,
            },
            MenuEntry {
                icon: Some(Icon::Report),
                label: Msg::MenuCaptureState,
                keys: Some(CAPTURE_KEYS),
                command: CAPTURE,
            },
        ]
    }

    /// Lines of the shortcuts help: `(group, label, keys)`.
    pub fn shortcut_lines() -> Vec<(String, String, String)> {
        let group = Msg::ShortcutsGeneral.text().to_string();
        let shift = match gustave_widgets::i18n::lang() {
            gustave_widgets::Lang::Fr => "Maj",
            gustave_widgets::Lang::En => "Shift",
        };
        vec![
            (
                group.clone(),
                Msg::MenuNotepad.text().to_string(),
                "F9".into(),
            ),
            (
                group,
                Msg::MenuCaptureState.text().to_string(),
                format!("{shift}+F9"),
            ),
        ]
    }

    /// An operation finished on the worker.
    pub fn executed(&mut self, op: &str, result: &Result<ExecResult, OpError>) {
        self.blackbox.executed(op, result);
    }

    /// One frame: commands of the menu and shortcuts, black box, automatic capture,
    /// notepad panel.
    pub fn frame(
        &mut self,
        ctx: &egui::Context,
        cx: &mut ViewportContext<'_>,
        mode: Option<&'static str>,
    ) {
        let situation = Situation {
            mode: mode.map(String::from),
            tool: cx.active_tool.map(String::from),
            dialog: cx.dialog.as_ref().map(|d| d.op.to_string()),
            editing: cx.dialog.as_ref().and_then(|d| d.editing).map(String::from),
            selection: cx
                .selection
                .object
                .as_ref()
                .and_then(|id| id.parse::<gustave_document::ObjectId>().ok())
                .and_then(|id| cx.host.doc().get(id))
                .map(|o| o.name.clone()),
        };
        let version = env!("CARGO_PKG_VERSION");
        let dialog = cx.dialog.as_ref().map(|d| (d.op, d.preview_fault));
        self.blackbox.observe(cx.host, dialog, version);
        for c in cx.commands {
            match *c {
                NOTEPAD => self.notepad.toggle(ctx),
                CAPTURE => match self.capture("manual", cx, &situation) {
                    Ok(path) => cx.toasts.push_detailed(
                        ToastKind::Success,
                        Msg::CaptureDone.fmt(&[&path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default()]),
                        Some(tilde(&path)),
                    ),
                    Err(e) => cx
                        .toasts
                        .push(ToastKind::Error, Msg::CaptureFailed.fmt(&[&e])),
                },
                _ => {}
            }
        }
        // Capture automatique d'un échec d'opération (préférence, dossier configuré).
        if self.blackbox.take_pending_failure().is_some()
            && self.blackbox.auto_capture
            && self.blackbox.has_dir()
            && let Err(e) = self.capture("auto", cx, &situation)
        {
            eprintln!("poncelet: capture automatique : {e}");
        }
        let context = NoteContext {
            mode: situation.mode.clone(),
            tool: situation.tool.clone(),
            dialog: situation.dialog.clone(),
            document: Some(
                cx.host
                    .path()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| cx.host.display_name(Msg::Untitled.text())),
            ),
            version: version.into(),
        };
        for r in self.notepad.show(ctx, &context, cx.toasts) {
            match r {
                NotepadRequest::Attach(id) => match self.capture("note", cx, &situation) {
                    Ok(path) => {
                        self.notepad.book.attach(id, &path);
                        if let Err(e) = self.notepad.book.save() {
                            cx.toasts
                                .push(ToastKind::Error, Msg::NotepadSaveFailed.fmt(&[&e]));
                        }
                    }
                    Err(e) => cx
                        .toasts
                        .push(ToastKind::Error, Msg::CaptureFailed.fmt(&[&e])),
                },
            }
        }
    }

    fn capture(
        &mut self,
        reason: &str,
        cx: &ViewportContext<'_>,
        situation: &Situation,
    ) -> Result<std::path::PathBuf, String> {
        let p = cx.prefs;
        let mut prefs = BTreeMap::new();
        prefs.insert("language".into(), p.language.clone());
        prefs.insert("navigation".into(), p.navigation.clone());
        prefs.insert("developer".into(), p.developer.to_string());
        prefs.insert("show_dimensions".into(), p.show_dimensions.to_string());
        for (k, v) in &p.workspace {
            if k.starts_with("poncelet.") {
                prefs.insert(k.clone(), v.clone());
            }
        }
        self.blackbox.capture(reason, cx.host, situation, prefs)
    }

    /// Section « Diagnostic » of the preferences; `true` when changed.
    pub fn preferences_ui(&mut self, ui: &mut egui::Ui) -> bool {
        gustave_widgets::controls::section_header(ui, Msg::PrefDiagnostics.text());
        let changed = gustave_widgets::controls::checkbox(
            ui,
            &mut self.blackbox.auto_capture,
            Msg::PrefAutoCapture.text(),
        )
        .changed();
        gustave_widgets::controls::muted(ui, Msg::PrefAutoCaptureHint.fmt(&[&MAX_AUTO]));
        changed
    }

    /// Saves the preference of the automatic capture.
    pub fn save_workspace(&self, workspace: &mut BTreeMap<String, String>) {
        workspace.insert(
            AUTO_CAPTURE_KEY.into(),
            if self.blackbox.auto_capture {
                "on"
            } else {
                "off"
            }
            .into(),
        );
    }

    /// Restores the preference of the automatic capture.
    pub fn load_workspace(&mut self, workspace: &BTreeMap<String, String>) {
        if let Some(v) = workspace.get(AUTO_CAPTURE_KEY) {
            self.blackbox.auto_capture = v != "off";
        }
    }
}
