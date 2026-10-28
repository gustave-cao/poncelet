//! Sessions du lot L1 du doc 19 : éléments enregistrés (ADR-0032, doc 21). Un corps
//! s'enregistre comme élément depuis le menu contextuel (arbre et vue 3D) ; le dialogue
//! « Insérer un élément » liste la bibliothèque (recherche, vignettes), pose l'élément
//! sur une face et l'ajoute en une seule étape d'annulation ; la fonction se modifie
//! comme une autre et se met à jour depuis la bibliothèque. Fichier propre au lot
//! (inclus depuis session_tests.rs).

use super::vague_c::shown_texts;
use super::{App, key, plate_host};
use egui::Modifiers;
use gustave_api::ExecOptions;
use gustave_shell::{DocumentHost, ShellRequest};
use gustave_widgets::Msg;
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

static SEQ: AtomicU32 = AtomicU32::new(0);

/// Fresh user library folder of this test (thread-local override).
fn library() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "poncelet-l1-{}-{}",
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

fn open(app: &mut App, entry: &str) {
    app.shell.run_entry(&app.ctx.clone(), entry);
    settle(app);
}

/// Screen rectangle of the widget whose accessible name is `label`.
fn widget_rect(app: &mut App, label: &str) -> Option<egui::Rect> {
    app.ctx.enable_accesskit();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1280.0, 800.0),
        )),
        ..egui::RawInput::default()
    };
    let shell = &mut app.shell;
    let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
    out.textures_delta.clear();
    app.shell.wait_idle();
    let update = out.platform_output.accesskit_update?;
    update.nodes.iter().find_map(|(_, n)| {
        let b = n.bounds()?;
        (n.label() == Some(label)).then(|| {
            egui::Rect::from_min_max(
                egui::pos2(b.x0 as f32, b.y0 as f32),
                egui::pos2(b.x1 as f32, b.y1 as f32),
            )
        })
    })
}

fn toast_texts(app: &App) -> Vec<String> {
    app.shell
        .toasts()
        .items()
        .iter()
        .map(|t| t.text.clone())
        .collect()
}

fn bodies(app: &App) -> Vec<String> {
    poncelet_core::bodies(app.shell.host().doc())
        .into_iter()
        .map(|b| b.name)
        .collect()
}

/// The plate and, away from it, a small block « Clip » (its own body).
fn plate_and_clip() -> DocumentHost {
    let mut h = plate_host();
    h.execute(
        "design.sketch.create",
        json!({"name": "ClipSk", "plane": "XY"}),
        ExecOptions::default(),
    )
    .expect("sketch");
    h.execute(
        "sketch.draw",
        json!({"sketch": "ClipSk", "shape": {"rectangle": {"corner": [100, 0], "opposite": [110, 6]}}}),
        ExecOptions::default(),
    )
    .expect("rectangle");
    h.execute(
        "design.extrude",
        json!({"profile": "ClipSk", "distance": "5 mm", "operation": "new", "name": "Clip"}),
        ExecOptions::default(),
    )
    .expect("extrude");
    h
}

fn save_clip(app: &mut App) {
    app.shell.request(ShellRequest::Invoke {
        op: "design.element.save".into(),
        params: json!({"body": "Clip"}),
        preview: false,
    });
    settle(app);
    app.shell
        .update_dialog(&json!({"name": "Clip 10", "keywords": ["clip"]}), false);
    settle(app);
    app.shell.apply_dialog();
    settle(app);
}

#[test]
fn l1_the_view_menu_saves_the_picked_body_in_my_library() {
    let lib = library();
    let mut app = App::new(plate_and_clip());
    // Le menu contextuel de la vue propose « Enregistrer comme élément… » pour un corps.
    app.shell
        .workbench_mut()
        .set_picks(vec![crate::workbench::Picked {
            body: "Clip".into(),
            kind: crate::workbench::PickedKind::Face,
            name: "Clip/end".into(),
        }]);
    let actions = app
        .shell
        .workbench()
        .view_actions(app.shell.host().doc(), app.shell.selection());
    assert!(
        actions
            .iter()
            .any(|(_, label, a)| label == Msg::MenuSaveElement.text()
                && *a == crate::workbench::ViewAction::SaveElement("Clip".into())),
        "{:?}",
        actions.iter().map(|a| &a.1).collect::<Vec<_>>()
    );
    // Le dialogue : corps prérempli, bibliothèque personnelle par défaut, nom à saisir.
    app.shell.request(ShellRequest::Invoke {
        op: "design.element.save".into(),
        params: json!({"body": "Clip"}),
        preview: false,
    });
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog");
    let p = d.draft_params();
    assert_eq!(p["body"], "Clip", "{p}");
    assert_eq!(p["dir"], lib.display().to_string(), "{p}");
    assert_eq!(d.missing_hint(), Some(Msg::MissingElementName.text()));
    let texts = shown_texts(&mut app);
    assert!(
        texts.iter().any(|t| t == Msg::LibraryUser.text()),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|t| t == Msg::LibraryProjectUnsaved.text()),
        "unsaved part: the project library is explained: {texts:?}"
    );
    app.shell
        .update_dialog(&json!({"name": "Clip 10", "keywords": ["clip"]}), false);
    settle(&mut app);
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    assert!(lib.join("clip-10.cuvpkg").join("cuvpkg.toml").is_file());
    let toasts = toast_texts(&app);
    assert!(
        toasts
            .iter()
            .any(|t| t == &Msg::ElementSavedToast.fmt(&[&"Clip 10", &Msg::LibraryUser.text()])),
        "{toasts:?}"
    );
    // Rien dans la pièce : enregistrer n'est pas une modification du document.
    assert_eq!(bodies(&app), ["Plate", "Clip"]);
    let _ = std::fs::remove_dir_all(lib);
}

#[test]
fn l1_insert_lists_the_library_and_poses_on_a_face_in_one_undo_step() {
    let lib = library();
    let mut app = App::new(plate_and_clip());
    save_clip(&mut app);
    open(&mut app, "design.element");
    app.shell.update_dialog(&json!({"x": 10}), true);
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog");
    assert_eq!(
        d.missing_hint(),
        Some(Msg::ElementChooseFirst.text()),
        "{} {} {:?}",
        d.op_id(),
        d.draft_params(),
        d.shown_error()
    );
    let texts = shown_texts(&mut app);
    assert!(texts.iter().any(|t| t == "Clip 10"), "{texts:?}");
    assert!(
        texts.iter().any(|t| t == Msg::ElementPoseHint.text()),
        "{texts:?}"
    );
    let path = lib.join("clip-10.cuvpkg").display().to_string();
    // Un clic sur la ligne de la liste choisit l'élément.
    let row = widget_rect(&mut app, "Clip 10").expect("row of the element");
    app.click(row.center());
    settle(&mut app);
    let p = app.shell.dialog().expect("dialog").draft_params();
    assert_eq!(p["element"], path, "{p}");
    app.shell.update_dialog(
        &json!({"face": "Plate/end", "body": "Plate", "x": 10, "y": 8}),
        true,
    );
    settle(&mut app);
    assert_eq!(app.shell.dialog().expect("dialog").missing_hint(), None);
    let before = bodies(&app);
    app.shell.apply_dialog();
    settle(&mut app);
    if let Some(d) = app.shell.dialog() {
        panic!(
            "{:?} {:?} {}",
            d.shown_error(),
            toast_texts(&app),
            d.draft_params()
        );
    }
    let doc = app.shell.host().doc();
    let e = doc
        .objects()
        .find(|o| o.kind == poncelet_core::element::ELEMENT_KIND)
        .expect("inserted element");
    assert_eq!(e.name, "Clip_10");
    // Fusion automatique : l'élément posé sur la plaque s'y ajoute.
    assert_eq!(bodies(&app).len(), before.len(), "{:?}", toast_texts(&app));
    // Une seule étape d'annulation.
    app.frame(vec![key(egui::Key::Z, Modifiers::COMMAND)]);
    settle(&mut app);
    assert!(
        app.shell
            .host()
            .doc()
            .objects()
            .all(|o| o.kind != poncelet_core::element::ELEMENT_KIND)
    );
    let _ = std::fs::remove_dir_all(lib);
}

#[test]
fn l1_an_inserted_element_is_edited_like_a_feature_and_updated_from_the_library() {
    let lib = library();
    let mut app = App::new(plate_and_clip());
    save_clip(&mut app);
    let path = lib.join("clip-10.cuvpkg").display().to_string();
    app.shell.request(ShellRequest::Execute {
        op: "design.element".into(),
        params: json!({"element": path, "face": "Plate/end", "body": "Plate", "x": 10, "y": 8}),
    });
    settle(&mut app);
    // Modifier… : le formulaire ne montre pas la géométrie figée, il rappelle la version.
    let dialog = crate::edit::edit_dialog(app.shell.host().doc(), "Clip_10").expect("editable");
    assert!(dialog.params.get("frozen").is_none(), "{}", dialog.params);
    app.shell.request(ShellRequest::Edit("Clip_10".into()));
    settle(&mut app);
    let texts = shown_texts(&mut app);
    let note = Msg::ElementFrozenNote.fmt(&[&"Clip 10", &"1.0.0"]);
    assert!(texts.iter().any(|t| t == &note), "{texts:?}");
    app.shell.update_dialog(&json!({"angle": "90 deg"}), true);
    settle(&mut app);
    {
        let d = app.shell.dialog().expect("dialog");
        assert_eq!(d.shown_error(), None, "{}", d.draft_params());
        assert_eq!(d.missing_hint(), None, "{}", d.draft_params());
        assert!(d.is_modified(), "{}", d.draft_params());
    }
    app.shell.apply_dialog();
    settle(&mut app);
    if let Some(d) = app.shell.dialog() {
        let params = d.draft_params();
        let t = crate::edit::translate(app.shell.host().doc(), "Clip_10", &dialog.params, &params);
        panic!(
            "{:?} {:?} {params} {t:?}",
            d.shown_error(),
            toast_texts(&app)
        );
    }
    let doc = app.shell.host().doc();
    let o = doc.by_name("Clip_10").expect("element");
    assert!(o.props.contains_key("angle"), "{:?}", o.props.keys());
    // Propriétés : à jour ; la bibliothèque change (version 1.1.0) : le bouton paraît.
    app.shell.select_by_name("Clip_10");
    settle(&mut app);
    let texts = shown_texts(&mut app);
    assert!(
        texts.iter().any(|t| t == Msg::ElementUpToDate.text()),
        "{texts:?}"
    );
    // Aucune clé interne (la géométrie figée, le chemin) n'est montrée comme « Autre
    // propriété ».
    assert!(
        !texts.iter().any(|t| t == Msg::PropInternalKey.text()),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|t| t == Msg::FieldElementSource.text()),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t == Msg::ElementUpdate.text()),
        "{texts:?}"
    );
    app.shell.request(ShellRequest::Execute {
        op: "design.element.save".into(),
        params: json!({"body": "Plate", "name": "Clip 10", "dir": lib.display().to_string(), "overwrite": true}),
    });
    settle(&mut app);
    crate::dialogs::lot_l1::invalidate();
    app.shell.select_by_name("Clip_10");
    settle(&mut app);
    let texts = shown_texts(&mut app);
    let newer = Msg::ElementLibraryNewer.fmt(&[&"1.1.0"]);
    assert!(texts.iter().any(|t| t == &newer), "{texts:?}");
    assert!(
        texts.iter().any(|t| t == Msg::ElementUpdate.text()),
        "{texts:?}"
    );
    app.shell.request(ShellRequest::Execute {
        op: "design.element.update".into(),
        params: json!({"feature": "Clip_10"}),
    });
    settle(&mut app);
    let def = poncelet_core::element::element_def(
        app.shell.host().doc().by_name("Clip_10").expect("element"),
    )
    .expect("frozen");
    assert_eq!(def.version, "1.1.0");
    // Bibliothèque supprimée : la pièce garde l'élément, le panneau le dit.
    let _ = std::fs::remove_dir_all(&lib);
    crate::dialogs::lot_l1::invalidate();
    settle(&mut app);
    let texts = shown_texts(&mut app);
    assert!(
        texts.iter().any(|t| t == Msg::ElementLibraryMissing.text()),
        "{texts:?}"
    );

    let _ = std::fs::remove_dir_all(lib);
}

#[test]
fn l1_a_click_on_a_face_poses_the_element_where_clicked() {
    use crate::dialogs::{PickEvent, apply_pick};
    use crate::workbench::{Picked, PickedKind};
    let ev = PickEvent {
        picked: Picked {
            body: "Plate".into(),
            kind: PickedKind::Face,
            name: "Plate/end".into(),
        },
        point: Some([12.0, 7.0, 8.0]),
        face_uv: Some([12.00049, -7.0]),
        support: None,
    };
    let mut p = json!({"element": "x.cuvpkg", "plane": "XY"});
    assert!(apply_pick("design.element", "face", &ev, &mut p));
    assert_eq!(p["face"], "Plate/end");
    assert_eq!(p["body"], "Plate");
    assert!(p["plane"].is_null(), "{p}");
    assert_eq!(p["x"], 12.0);
    assert_eq!(p["y"], -7.0);
    // Enregistrer : la face d'appui du corps.
    let mut p = json!({"body": "Plate", "anchor": "face"});
    assert!(apply_pick(
        "design.element.save",
        "anchor_face",
        &ev,
        &mut p
    ));
    assert_eq!(p["anchor_face"], "Plate/end");
    assert_eq!(
        crate::dialogs::default_active("design.element", &json!({})),
        Some("face")
    );
}
