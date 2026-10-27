//! Quick notepad (lot K5 of doc 19): ideas and problems noted on the fly (F9).
//!
//! Conception (français) : demande ferme de l'utilisateur. F9 (ou ☰ › Bloc-notes) ouvre
//! un panneau flottant, non modal : on note une idée ou un problème sans quitter ce
//! qu'on fait. Chaque note porte son texte libre, sa catégorie (Idée / Problème), son
//! horodatage (UTC) et un contexte pris d'office (mode, outil, dialogue ouvert, document,
//! version de Poncelet) ; une note « Problème » peut joindre l'état actuel d'un clic
//! (instantané de l'ADR-0030, chemin noté dans la note). Les notes vivent dans le
//! dossier de configuration (`poncelet/notes.json`), jamais dans le document ; elles
//! se modifient et se suppriment dans la liste, et s'exportent en texte UTF-8 lisible,
//! triées par date et regroupées par catégorie. Fermé, le panneau ne prend pas le
//! clavier ; ouvert, Échap le ferme (même quand son champ a le focus).

use gustave_shell::file_dialog::{FileDialog, FileOutcome};
use gustave_widgets::controls::{self, Button};
use gustave_widgets::{Icon, Msg};
use poncelet_core::snapshot::time;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Category of a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// An improvement idea.
    #[default]
    Idea,
    /// A problem.
    Problem,
}

impl Category {
    /// Label in the interface language.
    pub fn label(self) -> &'static str {
        match self {
            Category::Idea => Msg::NotepadIdea.text(),
            Category::Problem => Msg::NotepadProblem.text(),
        }
    }
}

/// Context captured with a note.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteContext {
    /// Tool-bar context (`part`, `sketch`, `assembly`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Active tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// Operation of the open dialog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialog: Option<String>,
    /// Document (file name or display name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
    /// Version of Poncelet.
    #[serde(default)]
    pub version: String,
}

impl NoteContext {
    /// One readable line (`Pièce · outil … · document plaque.gustave · Poncelet 0.1`).
    pub fn line(&self) -> String {
        let mut parts = Vec::new();
        if let Some(m) = &self.mode {
            parts.push(mode_label(m));
        }
        if let Some(t) = &self.tool {
            parts.push(format!("outil {t}"));
        }
        if let Some(d) = &self.dialog {
            parts.push(format!("dialogue {d}"));
        }
        if let Some(d) = &self.document {
            parts.push(format!("document {d}"));
        }
        if !self.version.is_empty() {
            parts.push(format!("Poncelet {}", self.version));
        }
        parts.join(" · ")
    }
}

fn mode_label(mode: &str) -> String {
    match mode {
        "part" => Msg::ModePart.text().to_string(),
        "sketch" => Msg::ModeSketch.text().to_string(),
        "assembly" => Msg::ModeAssembly.text().to_string(),
        other => other.to_string(),
    }
}

/// A note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// Identifier (unique in the notebook).
    pub id: u64,
    /// When (ISO 8601 UTC).
    pub created: String,
    /// Category.
    pub category: Category,
    /// Free text.
    pub text: String,
    /// Context at the moment of the note.
    #[serde(default)]
    pub context: NoteContext,
    /// Attached state snapshot (path, home folder written `~`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<String>,
}

/// File of the notes.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct NotesFile {
    #[serde(default)]
    notes: Vec<Note>,
}

/// The notes, with the file they live in (`None`: memory only).
#[derive(Debug, Clone, Default)]
pub struct NoteBook {
    path: Option<PathBuf>,
    notes: Vec<Note>,
}

/// A path for display and storage: the home folder written `~`.
pub fn tilde(path: &Path) -> String {
    let p = path.display().to_string();
    match gustave_shell::file_dialog::home_dir() {
        Some(h) => {
            let h = h.display().to_string();
            match p.strip_prefix(&h) {
                Some(rest) if !h.is_empty() => format!("~{rest}"),
                _ => p,
            }
        }
        None => p,
    }
}

impl NoteBook {
    #[cfg(test)]
    /// Notebook kept in memory (scenarios, tests without folder).
    pub fn in_memory() -> NoteBook {
        NoteBook::default()
    }

    /// Reads the notebook of `path` (missing file: empty notebook).
    pub fn load(path: &Path) -> Result<NoteBook, String> {
        let notes = match std::fs::read_to_string(path) {
            Ok(text) => {
                serde_json::from_str::<NotesFile>(&text)
                    .map_err(|e| e.to_string())?
                    .notes
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.to_string()),
        };
        Ok(NoteBook {
            path: Some(path.to_path_buf()),
            notes,
        })
    }

    /// The notes, in the order they were written.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// Adds a note now; returns its id.
    pub fn add(&mut self, category: Category, text: &str, context: NoteContext) -> u64 {
        let id = self.notes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        self.notes.push(Note {
            id,
            created: time::iso_utc_now(),
            category,
            text: text.trim().to_string(),
            context,
            snapshot: None,
        });
        id
    }

    /// Changes the text and the category of a note.
    pub fn update(&mut self, id: u64, category: Category, text: &str) -> bool {
        match self.notes.iter_mut().find(|n| n.id == id) {
            Some(n) => {
                n.category = category;
                n.text = text.trim().to_string();
                true
            }
            None => false,
        }
    }

    /// Attaches a snapshot to a note.
    pub fn attach(&mut self, id: u64, snapshot: &Path) {
        if let Some(n) = self.notes.iter_mut().find(|n| n.id == id) {
            n.snapshot = Some(tilde(snapshot));
        }
    }

    /// Removes a note.
    pub fn remove(&mut self, id: u64) -> bool {
        let n = self.notes.len();
        self.notes.retain(|x| x.id != id);
        self.notes.len() != n
    }

    /// Writes the notebook to its file (atomically); nothing to do in memory.
    pub fn save(&self) -> Result<(), String> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(&NotesFile {
            notes: self.notes.clone(),
        })
        .map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    /// Readable text of the notes: a header, then one section per category (Ideas,
    /// Problems), each sorted by date; every note gives its date, text, context and
    /// attached state.
    pub fn export_text(&self, exported_at: &str) -> String {
        let mut s = String::new();
        let title = Msg::NotepadFileHeader.fmt(&[&time::readable(exported_at)]);
        s.push_str(&title);
        s.push('\n');
        s.push_str(&"=".repeat(title.chars().count()));
        s.push_str("\n\n");
        for (cat, heading) in [
            (Category::Idea, Msg::NotepadIdeas),
            (Category::Problem, Msg::NotepadProblems),
        ] {
            let mut notes: Vec<&Note> = self.notes.iter().filter(|n| n.category == cat).collect();
            notes.sort_by(|a, b| a.created.cmp(&b.created).then(a.id.cmp(&b.id)));
            s.push_str(&format!("{} ({})\n", heading.text(), notes.len()));
            s.push_str(&"-".repeat(heading.text().chars().count()));
            s.push('\n');
            if notes.is_empty() {
                s.push_str(&format!("{}\n", Msg::NotepadEmpty.text()));
            }
            for n in notes {
                s.push_str(&format!("\n[{}]\n", time::readable(&n.created)));
                for line in n.text.lines() {
                    s.push_str(&format!("  {line}\n"));
                }
                let ctx = n.context.line();
                if !ctx.is_empty() {
                    s.push_str(&format!("  {}\n", Msg::NotepadContext.fmt(&[&ctx])));
                }
                if let Some(p) = &n.snapshot {
                    s.push_str(&format!("  {}\n", Msg::NotepadSnapshot.fmt(&[p])));
                }
            }
            s.push('\n');
        }
        s
    }
}

/// What the notepad asks the workbench at the end of a frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotepadRequest {
    /// Attach a snapshot of the current state to this note.
    Attach(u64),
}

/// The notepad panel.
#[derive(Debug, Default)]
pub struct Notepad {
    /// The notes.
    pub book: NoteBook,
    open: bool,
    draft: String,
    category: Category,
    attach: bool,
    /// Note being edited: (id, category, text).
    editing: Option<(u64, Category, String)>,
    export: Option<FileDialog>,
    /// Give the focus to the text field at the next frame.
    focus: bool,
    /// Folder of the last export.
    export_dir: Option<PathBuf>,
}

/// Id of the text field of the notepad.
pub fn draft_id() -> egui::Id {
    egui::Id::unique("poncelet.notepad.draft")
}

impl Notepad {
    /// Notepad over `book`.
    pub fn new(book: NoteBook) -> Notepad {
        Notepad {
            book,
            ..Notepad::default()
        }
    }

    #[cfg(test)]
    /// Is the panel shown?
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens or closes the panel.
    pub fn toggle(&mut self, ctx: &egui::Context) {
        if self.open {
            self.close(ctx);
        } else {
            self.open = true;
            self.focus = true;
        }
    }

    /// Closes the panel and gives the keyboard back.
    pub fn close(&mut self, ctx: &egui::Context) {
        self.open = false;
        self.editing = None;
        self.export = None;
        ctx.memory_mut(|m| m.surrender_focus(draft_id()));
    }

    #[cfg(test)]
    /// Text being typed (tests).
    pub fn draft(&self) -> &str {
        &self.draft
    }

    /// Sets the draft as typed in the panel (tests).
    #[cfg(test)]
    pub fn set_draft(&mut self, category: Category, text: &str, attach: bool) {
        self.category = category;
        self.draft = text.into();
        self.attach = attach;
        self.focus = true;
    }

    /// Adds the draft as a note of the chosen category; returns its id.
    pub fn commit_draft(&mut self, context: NoteContext) -> Option<(u64, bool)> {
        let text = self.draft.trim();
        if text.is_empty() {
            return None;
        }
        let id = self.book.add(self.category, text, context);
        let attach = self.attach && self.category == Category::Problem;
        self.draft.clear();
        self.attach = false;
        Some((id, attach))
    }

    /// Shows the panel (when open); handles Esc. `context` is captured with a new note.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        context: &NoteContext,
        toasts: &mut gustave_widgets::toast::Toasts,
    ) -> Vec<NotepadRequest> {
        let mut requests = Vec::new();
        if !self.open {
            return requests;
        }
        // Échap : d'abord le choix du fichier d'export, sinon le panneau.
        if self.export.is_none()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.close(ctx);
            return requests;
        }
        let mut changed = false;
        let mut remove = None;
        let mut save_edit = None;
        let mut open_export = false;
        let mut close = false;
        let t = gustave_widgets::style::theme(ctx);
        let frame = egui::Frame::new()
            .fill(t.palette.bg_elevated.to_egui())
            .stroke(egui::Stroke::new(1.0, t.palette.border.to_egui()))
            .corner_radius(egui::CornerRadius::same(gustave_design_tokens::radius::L))
            .inner_margin(egui::Margin::same(gustave_design_tokens::spacing::M as i8))
            .shadow(egui::Shadow {
                offset: [0, 6],
                blur: 18,
                spread: 0,
                color: egui::Color32::from_black_alpha(60),
            });
        egui::Window::new(Msg::MenuNotepad.text())
            .id(egui::Id::unique("poncelet.notepad"))
            .title_bar(false)
            .frame(frame)
            .collapsible(false)
            .resizable(true)
            .default_width(400.0)
            .default_pos(ctx.content_rect().left_top() + egui::vec2(320.0, 120.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    controls::title(ui, Msg::MenuNotepad.text());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::icon_button(ui, Icon::Close, Msg::NotepadCloseHint.text())
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    for c in [Category::Idea, Category::Problem] {
                        if controls::choice(ui, self.category == c, c.label()).clicked() {
                            self.category = c;
                            // On continue d'écrire après avoir choisi la catégorie.
                            self.focus = true;
                        }
                    }
                });
                let edit = egui::TextEdit::multiline(&mut self.draft)
                    .id(draft_id())
                    .hint_text(Msg::NotepadPlaceholder.text())
                    .desired_rows(3)
                    .desired_width(f32::INFINITY);
                let resp = ui.add(edit);
                if self.focus {
                    resp.request_focus();
                    self.focus = false;
                }
                let submit = resp.has_focus()
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
                ui.horizontal(|ui| {
                    let can = !self.draft.trim().is_empty();
                    let add = Button::new(Msg::NotepadAdd.text())
                        .primary()
                        .icon(Icon::Plus)
                        .enabled(can)
                        .show(ui);
                    if (add.clicked() || submit) && can {
                        if let Some((id, attach)) = self.commit_draft(context.clone()) {
                            changed = true;
                            if attach {
                                requests.push(NotepadRequest::Attach(id));
                            }
                        }
                        self.focus = true;
                    }
                    if self.category == Category::Problem {
                        if controls::checkbox(ui, &mut self.attach, Msg::NotepadAttach.text())
                            .on_hover_text(Msg::NotepadAttachHint.text())
                            .changed()
                        {
                            self.focus = true;
                        }
                    }
                });
                controls::separator(ui);
                ui.horizontal(|ui| {
                    let n = self.book.notes().len();
                    let count = if n == 1 {
                        Msg::NotepadCountOne.text().to_string()
                    } else {
                        Msg::NotepadCount.fmt(&[&n])
                    };
                    controls::muted(ui, count);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Button::new(Msg::NotepadExport.text())
                            .ghost()
                            .icon(Icon::Export)
                            .enabled(!self.book.notes().is_empty())
                            .show(ui)
                            .clicked()
                        {
                            open_export = true;
                        }
                    });
                });
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if self.book.notes().is_empty() {
                            controls::muted(ui, Msg::NotepadEmpty.text());
                        }
                        // Les plus récentes en haut.
                        for n in self.book.notes().iter().rev() {
                            controls::card(ui, |ui| {
                                ui.set_width(ui.available_width());
                                match self.editing.as_mut() {
                                    Some((id, cat, text)) if *id == n.id => {
                                        ui.horizontal(|ui| {
                                            for c in [Category::Idea, Category::Problem] {
                                                if controls::choice(ui, *cat == c, c.label())
                                                    .clicked()
                                                {
                                                    *cat = c;
                                                }
                                            }
                                        });
                                        ui.add(
                                            egui::TextEdit::multiline(text)
                                                .desired_rows(2)
                                                .desired_width(f32::INFINITY),
                                        );
                                        ui.horizontal(|ui| {
                                            if Button::new(Msg::Save.text())
                                                .primary()
                                                .show(ui)
                                                .clicked()
                                            {
                                                save_edit = Some((*id, *cat, text.clone()));
                                            }
                                            if Button::new(Msg::Cancel.text())
                                                .ghost()
                                                .show(ui)
                                                .clicked()
                                            {
                                                save_edit = Some((u64::MAX, *cat, String::new()));
                                            }
                                        });
                                    }
                                    _ => {
                                        ui.horizontal(|ui| {
                                            let color = match n.category {
                                                Category::Idea => t.palette.accent_fg,
                                                Category::Problem => t.palette.warning,
                                            };
                                            controls::badge(ui, n.category.label(), color);
                                            controls::muted(ui, time::readable(&n.created));
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if controls::icon_button(
                                                        ui,
                                                        Icon::Erase,
                                                        Msg::Delete.text(),
                                                    )
                                                    .clicked()
                                                    {
                                                        remove = Some(n.id);
                                                    }
                                                    if controls::icon_button(
                                                        ui,
                                                        Icon::Text,
                                                        Msg::NotepadEdit.text(),
                                                    )
                                                    .clicked()
                                                    {
                                                        self.editing = Some((
                                                            n.id,
                                                            n.category,
                                                            n.text.clone(),
                                                        ));
                                                    }
                                                },
                                            );
                                        });
                                        controls::paragraph(ui, &n.text);
                                        let line = n.context.line();
                                        if !line.is_empty() {
                                            controls::muted(ui, line);
                                        }
                                        if let Some(p) = &n.snapshot {
                                            // Nom du fichier, chemin complet au survol.
                                            let name = p.rsplit(['/', '\\']).next().unwrap_or(p);
                                            controls::muted(ui, Msg::NotepadSnapshot.fmt(&[&name]))
                                                .on_hover_text(p);
                                        }
                                    }
                                }
                            });
                            ui.add_space(4.0);
                        }
                    });
                controls::separator(ui);
                controls::muted(ui, Msg::NotepadPrivacy.text());
            });
        if close {
            self.close(ctx);
        }
        if let Some((id, cat, text)) = save_edit {
            if id != u64::MAX && !text.trim().is_empty() {
                changed |= self.book.update(id, cat, &text);
            }
            self.editing = None;
        }
        if let Some(id) = remove {
            changed |= self.book.remove(id);
            if self.editing.as_ref().is_some_and(|e| e.0 == id) {
                self.editing = None;
            }
        }
        if changed && let Err(e) = self.book.save() {
            toasts.push(
                gustave_widgets::toast::ToastKind::Error,
                Msg::NotepadSaveFailed.fmt(&[&e]),
            );
        }
        if open_export {
            let dir = self
                .export_dir
                .clone()
                .or_else(gustave_shell::file_dialog::home_dir)
                .unwrap_or_else(std::env::temp_dir);
            let name = format!(
                "notes-poncelet-{}.txt",
                &time::file_stamp(time::unix_now())[..8]
            );
            self.export = Some(FileDialog::save(
                Msg::NotepadExportTitle.text(),
                dir,
                &name,
                &["txt"],
                Msg::NotepadFileTxt.text(),
            ));
        }
        if let Some(fd) = self.export.as_mut() {
            match fd.show(ctx) {
                FileOutcome::Pending => {}
                FileOutcome::Cancelled => self.export = None,
                FileOutcome::Chosen(path) => {
                    self.export = None;
                    self.export_dir = path.parent().map(Path::to_path_buf);
                    match self.export_to(&path) {
                        Ok(()) => toasts.push_detailed(
                            gustave_widgets::toast::ToastKind::Success,
                            Msg::NotepadExported.fmt(&[&path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default()]),
                            Some(tilde(&path)),
                        ),
                        Err(e) => toasts.push(
                            gustave_widgets::toast::ToastKind::Error,
                            Msg::NotepadExportFailed.fmt(&[&e]),
                        ),
                    }
                }
            }
        }
        requests
    }

    /// Writes the notes as text to `path` (UTF-8).
    pub fn export_to(&self, path: &Path) -> Result<(), String> {
        std::fs::write(path, self.book.export_text(&time::iso_utc_now())).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> NoteContext {
        NoteContext {
            mode: Some("part".into()),
            tool: None,
            dialog: Some("design.thread".into()),
            document: Some("plaque.gustave".into()),
            version: "0.1.0-alpha.1".into(),
        }
    }

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "poncelet-notes-{tag}-{}-{}",
            std::process::id(),
            time::unix_now()
        ));
        std::fs::create_dir_all(&d).expect("dir");
        d
    }

    #[test]
    fn notes_persist_between_sessions() {
        let d = dir("persist");
        let path = d.join("poncelet").join("notes.json");
        let mut book = NoteBook::load(&path).expect("missing file = empty");
        assert!(book.notes().is_empty());
        let a = book.add(Category::Idea, "  Plan tangent à un cercle  ", ctx());
        let b = book.add(Category::Problem, "Le chanfrein refuse le taraudage", ctx());
        book.attach(b, Path::new("/tmp/instantane-1.json"));
        book.save().expect("save");
        // Nouvelle session.
        let mut again = NoteBook::load(&path).expect("load");
        assert_eq!(again.notes(), book.notes());
        assert_eq!(again.notes()[0].text, "Plan tangent à un cercle", "trimmed");
        assert!(again.update(a, Category::Problem, "Plan tangent (outil)"));
        assert!(again.remove(b));
        again.save().expect("save");
        let third = NoteBook::load(&path).expect("load");
        assert_eq!(third.notes().len(), 1);
        assert_eq!(third.notes()[0].category, Category::Problem);
        assert_eq!(third.notes()[0].text, "Plan tangent (outil)");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn export_is_sorted_by_date_and_grouped_by_category() {
        let mut book = NoteBook::in_memory();
        book.add(Category::Problem, "Deuxième problème", ctx());
        book.add(Category::Idea, "Une idée\nsur deux lignes", ctx());
        book.add(Category::Problem, "Premier problème", ctx());
        // Dates imposées : l'ordre d'écriture n'est pas l'ordre chronologique.
        book.notes[0].created = "2026-10-27T10:00:00Z".into();
        book.notes[1].created = "2026-10-27T09:00:00Z".into();
        book.notes[2].created = "2026-10-26T08:30:00Z".into();
        book.notes[0].snapshot = Some("~/.config/gustave/poncelet/instantanes/a.json".into());
        let text = book.export_text("2026-10-27T12:00:00Z");
        let ideas = text.find("Idées (1)").expect("ideas section");
        let problems = text.find("Problèmes (2)").expect("problems section");
        assert!(ideas < problems, "{text}");
        let first = text.find("Premier problème").expect("first");
        let second = text.find("Deuxième problème").expect("second");
        assert!(problems < first && first < second, "sorted by date: {text}");
        assert!(text.contains("[26/10/2026 08:30 UTC]"), "{text}");
        assert!(text.contains("  Une idée\n  sur deux lignes\n"), "{text}");
        assert!(
            text.contains("Contexte : Pièce · dialogue design.thread"),
            "{text}"
        );
        assert!(text.contains("État joint : ~/.config"), "{text}");
        assert!(text.starts_with("Bloc-notes de Poncelet — exporté le 27/10/2026 12:00 UTC"));
        // Écrit en UTF-8.
        let d = dir("export");
        let n = Notepad::new(book);
        let p = d.join("notes.txt");
        n.export_to(&p).expect("export");
        let back = std::fs::read(&p).expect("read");
        assert!(
            String::from_utf8(back)
                .expect("UTF-8")
                .contains("Problèmes")
        );
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn only_a_problem_attaches_the_state() {
        let mut n = Notepad::new(NoteBook::in_memory());
        n.draft = "Idée".into();
        n.attach = true;
        assert_eq!(n.commit_draft(ctx()).map(|r| r.1), Some(false));
        n.category = Category::Problem;
        n.draft = "Problème".into();
        n.attach = true;
        assert_eq!(n.commit_draft(ctx()).map(|r| r.1), Some(true));
        n.draft = "   ".into();
        assert!(n.commit_draft(ctx()).is_none(), "empty text: no note");
    }
}
