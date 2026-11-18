//! Sessions du lot L3 du doc 19 : éléments enregistrés, suite (doc 21, ADR-0032 révisé).
//! Le dialogue « Insérer un élément » demande les paramètres d'un gabarit ; les dialogues
//! de la bibliothèque (renommer, partager, supprimer, ouverts par le menu d'une ligne)
//! appellent les opérations du cœur. Fichier propre au lot (inclus depuis
//! session_tests.rs).

use super::vague_c::shown_texts;
use super::{App, plate_host};
use gustave_api::{ExecOptions, Session};
use gustave_shell::ShellRequest;
use gustave_widgets::Msg;
use serde_json::{Value as J, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static SEQ: AtomicU32 = AtomicU32::new(0);

/// Fresh user library folder of this test (thread-local override).
fn library() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "poncelet-l3-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("library dir");
    crate::dialogs::lot_l1::set_user_dir(Some(dir.clone()));
    dir
}

fn settle(app: &mut App) {
    for _ in 0..4 {
        app.frame(Vec::new());
        app.shell.wait_idle();
    }
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let r = poncelet_core::registry()
        .execute(s, op, p, ExecOptions::default())
        .unwrap_or_else(|e| panic!("{op}: {e:?}"));
    assert!(r.errors.is_empty(), "{op}: {:?}", r.errors);
    r.result
}

/// A template « Plot » (a block `10 × 10 × h`, `h` = 8 mm exposed, 2 to 30 mm) saved in
/// `lib`; returns its package folder.
fn save_template(lib: &Path) -> String {
    let mut s = poncelet_core::session(gustave_document::Document::new("src"), "test");
    run(
        &mut s,
        "core.parameter.set",
        json!({"name": "h", "value": "8 mm"}),
    );
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "S", "plane": "XY"}),
    );
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "S", "corner": [0, 0], "width": "10 mm", "height": "10 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"name": "Plot", "profile": "S", "distance": "h", "operation": "new"}),
    );
    run(
        &mut s,
        "design.element.save",
        json!({"body": "Plot", "name": "Plot", "dir": lib, "nature": "template",
               "category": "Pieds",
               "parameters": [{"name": "h", "description": "Hauteur", "min": 2, "max": 30}]}),
    )["path"]
        .as_str()
        .expect("path")
        .to_string()
}

#[test]
fn l3_insert_dialog_asks_the_template_parameters() {
    let lib = library();
    let pkg = save_template(&lib);
    let mut app = App::new(plate_host());
    app.shell.run_entry(&app.ctx.clone(), "design.element");
    settle(&mut app);
    app.shell.update_dialog(
        &json!({"element": pkg, "face": "Plate/end", "body": "Plate"}),
        true,
    );
    settle(&mut app);
    let texts = shown_texts(&mut app);
    // Le champ du paramètre dit la valeur enregistrée ; la ligne de la liste dit
    // « gabarit paramétrique » ; le filtre de catégorie est là (titres de groupe en
    // capitales et lignes hors de la zone visible ne sont pas lus de façon fiable).
    for t in [
        Msg::ElementParamDefault.fmt(&[&"8 mm"]),
        Msg::ElementTemplateNote.text().to_string(),
        Msg::FieldCategory.text().to_string(),
    ] {
        assert!(texts.contains(&t), "{t} not in {texts:?}");
    }
    app.shell
        .update_dialog(&json!({"parameters": {"h": "12 mm"}}), true);
    settle(&mut app);
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "dialog still open");
    let doc = app.shell.host().doc();
    let e = doc
        .objects()
        .find(|o| o.kind == poncelet_core::element::ELEMENT_KIND)
        .expect("inserted element");
    assert_eq!(
        e.props.get("param_h"),
        Some(&gustave_document::Value::Expr("12 mm".into()))
    );
    // Modifié comme une fonction : le dialogue reprend la valeur (propriété
    // `param_h`, rangée dans `parameters` par le formulaire).
    let edit = crate::edit::edit_dialog(doc, &e.name).expect("edit dialog");
    assert!(
        edit.params["param_h"] == "12 mm" || edit.params["parameters"]["h"] == "12 mm",
        "{}",
        edit.params
    );
    crate::dialogs::lot_l1::set_user_dir(None);
}

#[test]
fn l3_the_library_dialogs_describe_share_and_delete() {
    let lib = library();
    let pkg = save_template(&lib);
    let mut app = App::new(plate_host());
    // « Renommer, décrire… » (menu d'une ligne de la liste).
    app.shell.request(ShellRequest::Invoke {
        op: "design.element.describe".into(),
        params: json!({"element": pkg, "name": "Plot"}),
        preview: false,
    });
    settle(&mut app);
    app.shell.update_dialog(
        &json!({"name": "Plot réglable", "category": "Pieds"}),
        false,
    );
    settle(&mut app);
    app.shell.apply_dialog();
    settle(&mut app);
    let renamed = lib.join("plot-reglable.cuvpkg");
    assert!(renamed.is_dir(), "renamed package");
    assert!(!Path::new(&pkg).exists());
    let toasts: Vec<String> = app
        .shell
        .toasts()
        .items()
        .iter()
        .map(|t| t.text.clone())
        .collect();
    assert!(
        toasts
            .iter()
            .any(|t| *t == Msg::ElementDescribedToast.fmt(&[&"Plot réglable", &"1.0.1"])),
        "{toasts:?}"
    );

    // « Partager… » : la licence manque d'abord (dit sans rouge), puis l'archive est écrite.
    let archive = lib.join("partage.cuvpkg");
    app.shell.request(ShellRequest::Invoke {
        op: "design.element.share".into(),
        params: json!({"element": renamed.display().to_string()}),
        preview: false,
    });
    settle(&mut app);
    assert_eq!(
        app.shell.dialog().expect("share dialog").missing_hint(),
        Some(Msg::MissingLicense.text())
    );
    app.shell.update_dialog(
        &json!({"license": "CC-BY-4.0", "authors": ["Camille"],
                "output": archive.display().to_string()}),
        false,
    );
    settle(&mut app);
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(archive.is_file(), "archive written");

    // « Supprimer de la bibliothèque » : opération destructive, confirmée dans le dialogue.
    app.shell.request(ShellRequest::Invoke {
        op: "design.element.delete".into(),
        params: json!({"element": renamed.display().to_string()}),
        preview: false,
    });
    settle(&mut app);
    let texts = shown_texts(&mut app);
    assert!(texts.iter().any(|t| t == "Plot réglable"), "{texts:?}");
    app.shell.apply_dialog();
    settle(&mut app);
    if app.shell.dialog().is_some() {
        // Confirmation de l'opération destructive.
        app.shell.apply_dialog();
        settle(&mut app);
    }
    assert!(!renamed.exists(), "package deleted");
    crate::dialogs::lot_l1::set_user_dir(None);
}
