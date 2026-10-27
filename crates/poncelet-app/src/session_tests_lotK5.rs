//! Sessions du lot K5 du doc 19 : bloc-notes rapide (F9) et capture de l'état
//! (Maj+F9, capture automatique d'un échec), ADR-0030. Fichier propre au lot (inclus
//! depuis session_tests.rs).

use super::{App, key};
use crate::blackbox::BlackBox;
use crate::diagnostics::Diagnostics;
use crate::model::tests_support::plate_host;
use crate::notepad::{Category, NoteBook, Notepad};
use egui::{Event, Key, Modifiers};
use gustave_shell::ShellRequest;
use poncelet_core::snapshot::Snapshot;
use serde_json::json;
use std::path::{Path, PathBuf};

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "poncelet-k5-session-{tag}-{}-{}",
        std::process::id(),
        poncelet_core::snapshot::time::unix_now()
    ));
    std::fs::create_dir_all(&d).expect("dir");
    d
}

/// Application whose notepad and snapshots live in `dir`.
fn app_in(dir: &Path) -> App {
    let mut app = App::new(plate_host());
    let book = NoteBook::load(&dir.join("notes.json")).expect("notes");
    *app.shell.workbench_mut().diagnostics_mut() = Diagnostics {
        notepad: Notepad::new(book),
        blackbox: BlackBox::with_snapshot_dir(&dir.join("instantanes")),
    };
    app.frame(Vec::new());
    app
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.frame(Vec::new());
        app.shell.wait_idle();
    }
}

fn press(app: &mut App, k: Key, m: Modifiers) {
    app.frame(vec![key(k, m)]);
    settle(app);
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        let mut events = Vec::new();
        if let Some(k) = Key::from_name(&c.to_string()) {
            events.push(key(k, Modifiers::NONE));
        }
        events.push(Event::Text(c.to_string()));
        app.frame(events);
    }
    settle(app);
}

fn notepad_open(app: &App) -> bool {
    app.wb().diagnostics().notepad.is_open()
}

fn snapshots(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

#[test]
fn k5_f9_opens_the_notepad_takes_the_keys_and_esc_gives_them_back() {
    let dir = temp_dir("keys");
    let mut app = app_in(&dir);
    assert!(!notepad_open(&app));
    // Fermé : la touche E ouvre toujours l'extrusion (le bloc-notes ne prend rien).
    press(&mut app, Key::F9, Modifiers::NONE);
    assert!(notepad_open(&app), "F9 opens the notepad");
    assert!(
        app.ctx.memory(|m| m.has_focus(crate::notepad::draft_id())),
        "its text field has the keyboard"
    );
    // Les lettres vont au texte, pas aux raccourcis (E = Extrusion).
    type_text(&mut app, "Plan tangent");
    assert_eq!(app.wb().diagnostics().notepad.draft(), "Plan tangent");
    assert!(app.shell.dialog().is_none(), "no extrusion dialog");
    // Échap ferme et rend le clavier.
    press(&mut app, Key::Escape, Modifiers::NONE);
    assert!(!notepad_open(&app), "Esc closes the notepad");
    assert!(!app.ctx.memory(|m| m.has_focus(crate::notepad::draft_id())));
    press(&mut app, Key::E, Modifiers::NONE);
    assert!(
        app.shell
            .dialog()
            .is_some_and(|d| d.op_id() == "design.extrude"),
        "E opens the extrusion again once the notepad is closed"
    );
    // Aide des raccourcis : F9 et Maj+F9.
    let help: Vec<String> = app
        .shell
        .shortcut_groups(&app.ctx.clone())
        .into_iter()
        .flat_map(|(_, lines)| lines.into_iter().map(|(l, k)| format!("{l} {k}")))
        .collect();
    assert!(help.iter().any(|l| l == "Bloc-notes F9"), "{help:?}");
    assert!(
        help.iter().any(|l| l == "Capturer l'état Maj+F9"),
        "{help:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn k5_a_note_is_added_with_its_context_and_kept_for_the_next_session() {
    let dir = temp_dir("notes");
    let mut app = app_in(&dir);
    press(&mut app, Key::F9, Modifiers::NONE);
    type_text(&mut app, "Lamage et taraudage");
    press(&mut app, Key::Enter, Modifiers::COMMAND);
    let notes = app.wb().diagnostics().notepad.book.notes().to_vec();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].text, "Lamage et taraudage");
    assert_eq!(notes[0].category, Category::Idea);
    assert_eq!(notes[0].context.mode.as_deref(), Some("part"));
    assert_eq!(notes[0].context.version, env!("CARGO_PKG_VERSION"));
    assert!(notes[0].created.ends_with('Z'), "{}", notes[0].created);
    assert!(app.wb().diagnostics().notepad.draft().is_empty());
    // Session suivante : la note est relue du dossier de configuration.
    let again = NoteBook::load(&dir.join("notes.json")).expect("notes");
    assert_eq!(again.notes(), &notes[..]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn k5_shift_f9_writes_a_snapshot_that_replays_without_anomaly() {
    let dir = temp_dir("capture");
    let mut app = app_in(&dir);
    press(&mut app, Key::F9, Modifiers::SHIFT);
    let files = snapshots(&dir.join("instantanes"));
    assert_eq!(files.len(), 1, "one snapshot");
    // Le bloc-notes ne s'est pas ouvert (Maj+F9 n'est pas F9).
    assert!(!notepad_open(&app));
    let text = std::fs::read_to_string(&files[0]).expect("read");
    if let Some(home) = std::env::var_os("HOME").map(|h| h.to_string_lossy().into_owned())
        && home.len() > 1
    {
        assert!(!text.contains(&home), "no home folder in the snapshot");
    }
    let snap = Snapshot::read(&files[0]).expect("snapshot");
    assert_eq!(snap.reason, "manual");
    assert_eq!(snap.document.objects.len(), app.shell.host().doc().len());
    assert_eq!(snap.context.mode.as_deref(), Some("part"));
    assert!(
        snap.trace.iter().any(|e| e.kind == "session"),
        "{:?}",
        snap.trace
    );
    // Le rejeu complet (`analyse`, qui vide le cache global des formes) est vérifié
    // par poncelet-core/tests/lot_k5.rs et la CLI, hors de ce processus de tests.
    assert!(snap.document.document().is_ok());
    assert_eq!(snap.expected.bodies.len(), 1, "{:?}", snap.expected);
    // Un toast le dit, sans rien envoyer.
    assert!(
        app.shell
            .toasts()
            .log()
            .iter()
            .any(|(_, t)| t.contains("reste sur cet ordinateur")),
        "{:?}",
        app.shell.toasts().log()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn k5_a_failed_operation_is_traced_and_captured_automatically() {
    let dir = temp_dir("auto");
    let mut app = app_in(&dir);
    // Coque plus épaisse que la plaque : refusée (shell.too_thick).
    let params = json!({"faces": ["Extrude1/end"], "thickness": "500 mm"});
    app.shell.request(ShellRequest::Execute {
        op: "design.shell".into(),
        params: params.clone(),
    });
    settle(&mut app);
    let failed: Vec<_> = app
        .wb()
        .diagnostics()
        .blackbox
        .events()
        .filter(|e| e.kind == "op_failed")
        .cloned()
        .collect();
    assert_eq!(failed.len(), 1, "traced");
    assert_eq!(failed[0].op.as_deref(), Some("design.shell"));
    let code = failed[0].code.clone().expect("structured error code");
    let files = snapshots(&dir.join("instantanes").join("auto"));
    assert_eq!(files.len(), 1, "captured automatically");
    let snap = Snapshot::read(&files[0]).expect("snapshot");
    assert_eq!(snap.reason, "auto");
    let f = snap.failure.as_ref().expect("failure");
    assert_eq!(f.op, "design.shell");
    assert_eq!(f.params["thickness"], "500 mm", "{:?}", f.params);
    assert_eq!(f.fault.as_ref().map(|x| x.code.clone()), Some(code));
    assert!(snap.trace.iter().any(|e| e.kind == "op_failed"));
    // Préférence coupée : plus de capture automatique.
    app.shell
        .workbench_mut()
        .diagnostics_mut()
        .blackbox
        .auto_capture = false;
    app.shell.request(ShellRequest::Execute {
        op: "design.shell".into(),
        params,
    });
    settle(&mut app);
    assert_eq!(snapshots(&dir.join("instantanes").join("auto")).len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn k5_a_problem_note_attaches_the_state_in_one_click() {
    let dir = temp_dir("attach");
    let mut app = app_in(&dir);
    press(&mut app, Key::F9, Modifiers::NONE);
    {
        let n = &mut app.shell.workbench_mut().diagnostics_mut().notepad;
        n.set_draft(Category::Problem, "Le chanfrein ne s'applique pas", true);
    }
    press(&mut app, Key::Enter, Modifiers::COMMAND);
    let notes = app.wb().diagnostics().notepad.book.notes().to_vec();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].category, Category::Problem);
    let attached = notes[0].snapshot.clone().expect("state attached");
    assert!(attached.ends_with(".json"), "{attached}");
    let files = snapshots(&dir.join("instantanes"));
    assert_eq!(files.len(), 1);
    let snap = Snapshot::read(&files[0]).expect("snapshot");
    assert_eq!(snap.reason, "note");
    let _ = std::fs::remove_dir_all(dir);
}
