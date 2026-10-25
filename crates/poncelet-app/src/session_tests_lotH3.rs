//! Sessions du lot H3 de la revue doc 19 (avant la 0.1 alpha : modélisation de pièce,
//! rapport PIE3). Fichier propre au lot (inclus depuis session_tests.rs).

use super::{App, key};
use crate::model::tests_support::plate_host;
use egui::{Modifiers, RawInput, Rect, pos2, vec2};
use serde_json::json;

fn open(app: &mut App, entry: &str) {
    app.shell.run_entry(&app.ctx.clone(), entry);
    app.frame(Vec::new());
    app.frame(Vec::new());
}

fn press(app: &mut App, k: egui::Key) {
    app.frame(vec![key(k, Modifiers::NONE)]);
    app.frame(Vec::new());
}

/// Accessible nodes of the current frame: `(role, label, rect)`.
fn nodes(app: &mut App) -> Vec<(egui::accesskit::Role, String, Rect)> {
    app.ctx.enable_accesskit();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
        ..RawInput::default()
    };
    let shell = &mut app.shell;
    let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
    out.textures_delta.clear();
    app.shell.wait_idle();
    let mut all = Vec::new();
    if let Some(update) = &out.platform_output.accesskit_update {
        for (_, n) in &update.nodes {
            if let Some(b) = n.bounds() {
                all.push((
                    n.role(),
                    n.label().unwrap_or_default().to_string(),
                    Rect::from_min_max(
                        pos2(b.x0 as f32, b.y0 as f32),
                        pos2(b.x1 as f32, b.y1 as f32),
                    ),
                ));
            }
        }
    }
    all
}

/// Rectangles of the text fields of the frame, top to bottom.
fn text_fields(app: &mut App) -> Vec<Rect> {
    let mut r: Vec<Rect> = nodes(app)
        .into_iter()
        .filter(|(role, _, _)| {
            matches!(
                role,
                egui::accesskit::Role::TextInput | egui::accesskit::Role::SpinButton
            )
        })
        .map(|(_, _, r)| r)
        .collect();
    r.sort_by(|a, b| a.top().total_cmp(&b.top()));
    r
}

/// Rectangle of the widget named `label`.
fn named(app: &mut App, label: &str) -> Option<Rect> {
    nodes(app)
        .into_iter()
        .find(|(_, l, _)| l == label)
        .map(|(_, _, r)| r)
}

/// Types `text` in the first text field of the open dialog.
fn type_in_first_field(app: &mut App, text: &str) {
    let fields = text_fields(app);
    let dialog = fields.first().copied().expect("a text field in the dialog");
    app.click(dialog.center());
    app.frame(vec![key(egui::Key::A, Modifiers::COMMAND)]);
    app.frame(vec![egui::Event::Text(text.into())]);
    app.frame(Vec::new());
    assert!(app.ctx.text_edit_focused(), "the field has the focus");
}

/// R-1601 (PIE3-5) : Échap dans un champ d'un dialogue de fonction quitte le champ (sa
/// saisie est annulée), le dialogue reste ouvert ; Échap suivant, sur un dialogue modifié,
/// pose la question « Abandonner … ? » ; Échap sur la question vaut « Continuer » ;
/// « Abandonner » ferme le dialogue sans étape d'annulation.
#[test]
fn r1601_escape_in_a_field_leaves_the_field_then_asks() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.chamfer");
    app.shell
        .update_dialog(&json!({"distance": "1 mm", "faces": ["Plate/end"]}), false);
    app.frame(Vec::new());
    type_in_first_field(&mut app, "2");
    let undo = app.shell.host().doc().undo_labels().len();
    // Premier Échap : le champ perd le focus, le dialogue reste.
    press(&mut app, egui::Key::Escape);
    assert!(
        app.shell.dialog().is_some(),
        "Escape in a field keeps the dialog"
    );
    assert!(!app.ctx.text_edit_focused(), "the field lost the focus");
    assert!(!app.shell.pending_close(), "no question yet");
    // Échap suivant : dialogue modifié, la question est posée.
    press(&mut app, egui::Key::Escape);
    assert!(
        app.shell.dialog().is_some(),
        "the dialog waits for the answer"
    );
    assert!(app.shell.pending_close(), "« Abandon? » is asked");
    // Échap sur la question : « Continuer », saisie intacte.
    press(&mut app, egui::Key::Escape);
    assert!(!app.shell.pending_close());
    let d = app.shell.dialog().expect("dialog kept");
    assert_eq!(d.draft_params()["faces"], json!(["Plate/end"]));
    // Échap, puis « Abandonner » : fermé, rien d'écrit.
    press(&mut app, egui::Key::Escape);
    assert!(app.shell.pending_close());
    let at = named(&mut app, "Abandonner").expect("abandon button");
    app.click(at.center());
    assert!(app.shell.dialog().is_none(), "abandoned");
    assert!(!app.shell.pending_close());
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo);
}

/// R-1601 : un dialogue intact se ferme toujours d'un seul Échap, sans question.
#[test]
fn r1601_escape_closes_an_untouched_dialog_at_once() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.extrude");
    assert!(app.shell.dialog().is_some());
    press(&mut app, egui::Key::Escape);
    assert!(app.shell.dialog().is_none(), "untouched: closed at once");
    assert!(!app.shell.pending_close());
}

/// R-1603 (PIE3-2) : Congé et Chanfrein proposent « Propager aux arêtes tangentes »,
/// coché par défaut ; le décocher écrit `tangent = false`, que la modification relit.
#[test]
fn r1603_dressup_dialogs_offer_the_tangent_chain() {
    for op in ["design.fillet", "design.chamfer"] {
        let mut app = App::new(plate_host());
        open(&mut app, op);
        let all = nodes(&mut app);
        let (role, _, at) = all
            .iter()
            .find(|(_, l, _)| l == "Propager aux arêtes tangentes")
            .cloned()
            .unwrap_or_else(|| panic!("{op}: tangent option shown"));
        assert_eq!(role, egui::accesskit::Role::CheckBox, "{op}");
        let d = app.shell.dialog().expect("dialog");
        assert_eq!(d.draft_params()["tangent"], json!(true), "{op}: checked");
        app.click(at.center());
        let d = app.shell.dialog().expect("dialog");
        assert_eq!(d.draft_params()["tangent"], json!(false), "{op}");
    }
}

/// R-1607 (PIE3-7, reste de R-1145) : l'arête entre la face d'un congé et une face
/// d'extrusion se lit avec des noms d'interface, pas avec la référence interne.
#[test]
fn r1607_edge_of_a_fillet_face_reads_in_french() {
    let raw = "Congé1/fillet[Extrusion1/side[9:9] & Extrusion1/side[9:12]] & Extrusion1/end";
    let text = crate::model::readable_element(raw);
    assert!(!text.contains('['), "{text}");
    assert!(!text.contains('/') || text.contains(" / "), "{text}");
    assert!(text.starts_with("Arête "), "{text}");
    assert_eq!(text, "Arête congé (Congé1) / extrémité (Extrusion1)");
}

/// R-1608 (reste de R-1149) : dans une liste de sélection étroite, un nom long passe à la
/// ligne au lieu d'être coupé ; la croix de retrait reste à sa droite, dans la liste.
#[test]
fn r1608_selection_list_names_wrap_instead_of_being_cut() {
    fn walk(shape: &egui::Shape, out: &mut Vec<(String, Rect, usize)>) {
        match shape {
            egui::Shape::Text(t) => out.push((
                t.galley.text().to_string(),
                t.visual_bounding_rect(),
                t.galley.rows.len(),
            )),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let long = "Arête latérale 9 / latérale 12 (Extrusion1) entre deux faces".to_string();
    let ctx = egui::Context::default();
    let mut texts = Vec::new();
    for _ in 0..2 {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(240.0, 300.0))),
            ..RawInput::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            gustave_widgets::form_layout::selection_box_with_tips(
                ui,
                "edges",
                "Arêtes",
                std::slice::from_ref(&long),
                &[],
                false,
                "",
            );
        });
        out.textures_delta.clear();
        texts.clear();
        for c in &out.shapes {
            walk(&c.shape, &mut texts);
        }
    }
    let (_, name, rows) = texts
        .iter()
        .find(|(t, _, _)| t.starts_with("Arête latérale"))
        .cloned()
        .expect("name");
    assert!(
        texts.iter().any(|(t, _, _)| *t == long),
        "whole name painted: {texts:?}"
    );
    assert!(rows >= 2, "wrapped: {rows} rows");
    let cross = texts.iter().find(|(t, _, _)| t == "×").expect("cross").1;
    assert!(name.right() <= cross.left() + 0.5, "{name:?} / {cross:?}");
    assert!(cross.right() <= 240.0, "{cross:?}");
}

/// R-1609 (PIE3-8) : le dialogue Importer a un « Parcourir… » qui ouvre le sélecteur de
/// fichiers, comme Exporter et Insérer une pièce.
#[test]
fn r1609_import_dialog_has_a_browse_button() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.import");
    let at = named(&mut app, "Parcourir…").expect("Browse… in the import dialog");
    let chooser = |all: &[(egui::accesskit::Role, String, Rect)]| {
        all.iter().any(|(_, l, _)| l == "Dossier parent")
            && all.iter().any(|(_, l, _)| l == "Ouvrir")
    };
    assert!(!chooser(&nodes(&mut app)));
    app.click(at.center());
    app.frame(Vec::new());
    assert!(chooser(&nodes(&mut app)), "file chooser open");
}

/// R-1610 (PIE3-12) : la liste des formats d'export montre ses 7 entrées, 3MF compris,
/// sans défilement ; le format choisi est repris à l'ouverture suivante.
#[test]
fn r1610_export_formats_all_visible_and_the_last_one_kept() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.export");
    // Première liste déroulante du dialogue : le format.
    let combo = nodes(&mut app)
        .into_iter()
        .filter(|(role, _, _)| *role == egui::accesskit::Role::ComboBox)
        .map(|(_, _, r)| r)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .expect("format list");
    app.click(combo.center());
    app.frame(Vec::new());
    // 3MF, dernier de la liste : un clic en son milieu le prend (rogné sous le bord de
    // la liste, le clic tombait hors de la zone visible et rien ne changeait).
    let three = named(&mut app, "3MF (.3mf)").expect("3MF listed");
    app.click(three.center());
    app.frame(Vec::new());
    let p = app.shell.dialog().expect("dialog").draft_params();
    assert_eq!(p["format"], json!("3mf"), "{p}");
    press(&mut app, egui::Key::Escape);
    if app.shell.pending_close() {
        app.shell.resolve_close(true);
        app.frame(Vec::new());
    }
    assert!(app.shell.dialog().is_none());
    open(&mut app, "design.export");
    let p = app.shell.dialog().expect("dialog").draft_params();
    assert_eq!(p["format"], json!("3mf"), "{p}");
    assert!(
        p["path"].as_str().unwrap_or_default().ends_with(".3mf"),
        "{p}"
    );
}

/// R-1612 (PIE3-13) : une face gardée d'une fonction précédente (côté de la boîte qu'un
/// enlèvement a traversée, nommée sous lui) désigne la fonction qui l'a créée, pas la
/// dernière qui l'a touchée.
#[test]
fn r1612_a_kept_face_designates_the_feature_that_created_it() {
    let mut host = crate::demo::new_host(gustave_document::Document::new("t"));
    for (op, p) in [
        ("sketch.create", json!({"name": "Base"})),
        (
            "sketch.rectangle",
            json!({"sketch": "Base", "corner": [0.0, 0.0], "width": "80 mm", "height": "50 mm"}),
        ),
        (
            "design.extrude",
            json!({"profile": "Base", "distance": "20 mm"}),
        ),
        ("sketch.create", json!({"name": "Hole"})),
        (
            "sketch.add_circle",
            json!({"sketch": "Hole", "center": [40.0, 25.0], "radius": 6.0}),
        ),
        (
            "design.extrude",
            json!({"profile": "Hole", "operation": "cut", "extent": "through_all"}),
        ),
    ] {
        host.execute(op, p, gustave_api::ExecOptions::default())
            .unwrap_or_else(|e| panic!("{op}: {e}"));
    }
    let doc = host.doc();
    let names: Vec<String> = crate::model::body_views(doc, &mut crate::model::MeshCache::default())
        .iter()
        .flat_map(|b| b.mesh.face_names.clone())
        .collect();
    let (kept, creator) = names
        .iter()
        .find_map(|n| {
            let id = poncelet_core::parse_topo_id(n).ok()?;
            let root = id.root().feature.clone();
            (root != id.feature).then(|| (n.clone(), root))
        })
        .unwrap_or_else(|| panic!("a face kept from an earlier feature: {names:?}"));
    let wrapper = poncelet_core::parse_topo_id(&kept).expect("name").feature;
    assert_eq!(
        crate::workbench::feature_of_element(doc, &kept).as_deref(),
        Some(wrapper.as_str()),
        "{kept}"
    );
    assert_eq!(
        crate::workbench::creator_of_element(doc, &kept).as_deref(),
        Some(creator.as_str()),
        "{kept}"
    );
}

/// R-1606 (PIE3-6, reste de R-1302) : Coque et Chanfrein touchés (une face choisie, champ
/// obligatoire encore vide) disent « À compléter : … » une seule fois, sans le rouge
/// « Champ obligatoire manquant ».
#[test]
fn r1606_touched_dialog_says_the_missing_field_once() {
    for (entry, label) in [
        ("design.shell", "Épaisseur"),
        ("design.chamfer", "Distance"),
    ] {
        let mut app = App::new(crate::demo::demo_host());
        open(&mut app, entry);
        app.shell
            .request(gustave_shell::ShellRequest::UpdateDialog {
                params: json!({"faces": ["Plaque/end"]}),
                preview: true,
            });
        for _ in 0..4 {
            app.frame(Vec::new());
        }
        assert!(app.shell.dialog().expect("dialog").is_modified(), "{entry}");
        let texts = super::vague_c::shown_texts(&mut app);
        assert!(
            texts.iter().all(|t| !t.contains("Champ obligatoire")),
            "{entry}: {texts:?}"
        );
        let hint = format!("À compléter : {label}");
        assert!(texts.contains(&hint), "{entry}: {texts:?}");
    }
}
