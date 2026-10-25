//! Sessions du lot F de la revue doc 19 (reliquat de la vague de contrôle) : valeurs
//! manquantes nommées dans les dialogues, arête en cause d'un congé, migration des
//! références d'esquisse, cibles du pilote. Fichier propre au lot (inclus depuis
//! session_tests.rs).

use super::vague_c::shown_texts;
use super::{App, key};
use egui::{Modifiers, RawInput, Rect, pos2, vec2};
use gustave_shell::ShellRequest;
use serde_json::json;

fn open(app: &mut App, entry: &str) {
    app.shell.run_entry(&app.ctx.clone(), entry);
    app.frame(Vec::new());
    app.frame(Vec::new());
}

fn press(app: &mut App, k: egui::Key) {
    app.frame(vec![key(k, Modifiers::NONE)]);
    app.frame(Vec::new());
    app.frame(Vec::new());
}

/// Texts painted during one frame (not the accessible names).
fn painted_texts(app: &mut App) -> Vec<String> {
    fn walk(shape: &egui::Shape, texts: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => texts.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, texts)),
            _ => {}
        }
    }
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
        ..RawInput::default()
    };
    let shell = &mut app.shell;
    let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
    out.textures_delta.clear();
    app.shell.wait_idle();
    let mut texts = Vec::new();
    for c in &out.shapes {
        walk(&c.shape, &mut texts);
    }
    texts
}

/// Texts shown that contain `needle`.
fn shown_with(app: &mut App, needle: &str) -> Vec<String> {
    shown_texts(app)
        .into_iter()
        .filter(|t| t.contains(needle))
        .collect()
}

/// R-1301 : Extrusion (et Enlèvement) ouverte puis Entrée sans distance : le dialogue
/// nomme le champ à remplir, sans l'erreur générique « Opération impossible ».
#[test]
fn r1301_extrusion_without_distance_names_the_missing_field() {
    for entry in ["extrude", "cut"] {
        let mut app = App::new(crate::demo::demo_host());
        if entry == "cut" {
            // Action « Enlèvement » : la même opération, préremplie (`operation = cut`).
            app.shell.request(ShellRequest::Invoke {
                op: "design.extrude".into(),
                params: json!({"operation": "cut"}),
                preview: false,
            });
            app.frame(Vec::new());
            app.frame(Vec::new());
        } else {
            open(&mut app, "design.extrude");
        }
        assert_eq!(
            app.shell.open_operation(),
            Some("design.extrude"),
            "{entry}"
        );
        press(&mut app, egui::Key::Enter);
        assert!(app.shell.dialog().is_some(), "{entry}: not applied");
        let d = app.shell.dialog().expect("dialog");
        let fault = d.preview_fault().expect("fault");
        assert!(
            fault.is(gustave_document::codes::OBJECT_MISSING_PROPERTY),
            "{entry}: {fault:?}"
        );
        assert_eq!(fault.params.get("key"), Some(&json!("distance")));
        let generic = shown_with(&mut app, "Opération impossible");
        assert!(generic.is_empty(), "{entry}: {generic:?}");
        let hint = shown_with(&mut app, "À compléter : Distance");
        assert!(!hint.is_empty(), "{entry}: no hint");
    }
}

/// R-1302 : chanfrein sans distance : « À compléter : Distance », une seule fois, sans
/// « Champ obligatoire manquant » répété.
#[test]
fn r1302_chamfer_missing_distance_is_said_once() {
    let mut app = App::new(crate::demo::demo_host());
    open(&mut app, "design.chamfer");
    let painted: Vec<String> = painted_texts(&mut app)
        .into_iter()
        .filter(|t| t.contains("Distance"))
        .collect();
    assert!(
        painted.iter().all(|t| !t.contains("Champ obligatoire")),
        "{painted:?}"
    );
    let hints: Vec<&String> = painted
        .iter()
        .filter(|t| t.starts_with("À compléter"))
        .collect();
    assert_eq!(hints.len(), 1, "{painted:?}");
    assert_eq!(hints[0], "À compléter : Distance");
}

/// Screen rectangles of the numeric fields with arrows (`DragValue`), in reading order.
fn spin_buttons(app: &mut App) -> Vec<Rect> {
    app.ctx.enable_accesskit();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
        ..RawInput::default()
    };
    let shell = &mut app.shell;
    let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
    out.textures_delta.clear();
    app.shell.wait_idle();
    let mut rects = Vec::new();
    if let Some(update) = &out.platform_output.accesskit_update {
        for (_, node) in &update.nodes {
            if node.role() == egui::accesskit::Role::SpinButton
                && let Some(b) = node.bounds()
            {
                rects.push(Rect::from_min_max(
                    pos2(b.x0 as f32, b.y0 as f32),
                    pos2(b.x1 as f32, b.y1 as f32),
                ));
            }
        }
    }
    rects.sort_by(|a, b| {
        (a.top(), a.left())
            .partial_cmp(&(b.top(), b.left()))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    rects
}

/// R-1303 : Déplacer une occurrence, Z tapé, Tab, puis un seul clic dans le champ
/// d'angle : le clic donne le focus au champ (il n'est pas perdu) et la valeur tapée y
/// va ; Entrée dans ce champ valide le dialogue avec la valeur tapée (voulu : même règle
/// que les champs à expression, « Entrée : valider »).
#[test]
fn r1303_move_dialog_tab_then_one_click_reaches_the_angle_field() {
    let dir = std::env::temp_dir().join(format!("poncelet-lotF-move-{}", std::process::id()));
    let mut app = App::new(crate::demo::assembly_host(&dir).expect("demo assembly"));
    app.shell.request(ShellRequest::Invoke {
        op: "design.occurrence.move".into(),
        params: json!({"occurrence": "Axe1"}),
        preview: true,
    });
    app.frame(Vec::new());
    app.frame(Vec::new());
    let fields = spin_buttons(&mut app);
    assert!(fields.len() >= 4, "{fields:?}");
    // Z, puis Tab (le focus passe à la liste des axes de rotation).
    app.click(fields[2].center());
    app.frame(vec![key(egui::Key::A, Modifiers::COMMAND)]);
    app.frame(vec![egui::Event::Text("5".into())]);
    app.frame(vec![key(egui::Key::Tab, Modifiers::NONE)]);
    app.frame(Vec::new());
    // Un seul clic dans le champ d'angle, puis la frappe.
    let fields = spin_buttons(&mut app);
    app.click(fields[3].center());
    app.frame(vec![key(egui::Key::A, Modifiers::COMMAND)]);
    app.frame(vec![egui::Event::Text("30".into())]);
    app.frame(Vec::new());
    let p = app.shell.dialog().expect("move dialog").draft_params();
    assert_eq!(p["translate"][2].as_f64(), Some(5.0), "{p}");
    assert_eq!(p["rotate"]["angle"].as_f64(), Some(30.0), "{p}");
    // Entrée dans le champ : valide le dialogue, avec l'angle tapé.
    let undo = app.shell.host().doc().undo_labels().len();
    press(&mut app, egui::Key::Enter);
    assert!(app.shell.dialog().is_none(), "Enter validates the dialog");
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo + 1);
    let placement = app
        .shell
        .host()
        .doc()
        .by_name("Axe1")
        .and_then(|o| o.props.get("placement").cloned())
        .expect("placement");
    let gustave_document::Value::Json(j) = &placement else {
        panic!("{placement:?}");
    };
    let cos = j["x"][0].as_f64().expect("x axis");
    assert!((cos - 30f64.to_radians().cos()).abs() < 1e-9, "{j}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Screen rectangle of the widget whose accessible name is `label`.
fn widget_rect(app: &mut App, label: &str) -> Option<Rect> {
    app.ctx.enable_accesskit();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
        ..RawInput::default()
    };
    let shell = &mut app.shell;
    let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
    out.textures_delta.clear();
    app.shell.wait_idle();
    let update = out.platform_output.accesskit_update?;
    update.nodes.iter().find_map(|(_, n)| {
        let b = n.bounds()?;
        (n.label().as_deref() == Some(label)).then(|| {
            Rect::from_min_max(
                pos2(b.x0 as f32, b.y0 as f32),
                pos2(b.x1 as f32, b.y1 as f32),
            )
        })
    })
}

/// Plate with a fillet dialog open on its four vertical edges, radius 30 mm (too large
/// for the 60 × 40 plate): the kernel refuses it on one edge.
fn refused_fillet_dialog() -> (App, Vec<String>) {
    let mut h = crate::model::tests_support::plate_host();
    let vertical = crate::model::tests_support::vertical_edges(&mut h);
    let mut app = App::new(h);
    app.shell.request(ShellRequest::Invoke {
        op: "design.fillet".into(),
        params: json!({"edges": vertical, "radius": "30 mm"}),
        preview: true,
    });
    for _ in 0..4 {
        app.frame(Vec::new());
    }
    (app, vertical)
}

/// R-1145 : l'erreur d'aperçu d'un congé refusé porte le `Fault` (code et arête en
/// cause), pas seulement son texte ; la vue surligne cette arête en rouge et le
/// dialogue propose « Retirer cette arête », qui la retire de la liste.
#[test]
fn r1145_failing_blend_edge_is_highlighted_and_can_be_removed() {
    let (mut app, vertical) = refused_fillet_dialog();
    let d = app.shell.dialog().expect("dialog");
    let fault = d.preview_fault().cloned().expect("preview fault");
    let edge = fault
        .params
        .get("edge")
        .and_then(|e| e.as_str())
        .map(String::from)
        .expect("edge parameter");
    assert!(vertical.contains(&edge), "{edge} / {vertical:?}");
    // Surbrillance rouge dans la vue.
    assert_eq!(app.wb().failing_edge(), Some(edge.as_str()));
    // « Retirer cette arête » dans le dialogue.
    let shown = painted_texts(&mut app);
    assert!(
        shown.iter().any(|t| t == "Retirer cette arête"),
        "{shown:?}"
    );
    let at = widget_rect(&mut app, "Retirer cette arête").expect("remove button");
    app.click(at.center());
    for _ in 0..4 {
        app.frame(Vec::new());
    }
    let p = app.shell.dialog().expect("dialog").draft_params();
    let edges: Vec<String> = p["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .filter_map(|e| e.as_str().map(String::from))
        .collect();
    assert_eq!(edges.len(), vertical.len() - 1, "{p}");
    assert!(!edges.contains(&edge), "{p}");
}

/// R-1115 : un fichier enregistré avant les références (esquisses créées sans elles)
/// s'ouvre non modifié ; « Modifier l'esquisse » n'ajoute ni étape « Références » ni
/// marque de modification, et les axes sont déjà là.
#[test]
fn r1115_an_older_file_opens_its_sketches_without_a_references_step() {
    let dir = std::env::temp_dir().join(format!("poncelet-lotF-refs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("ancien.gustave");
    {
        let mut h = crate::demo::new_host(gustave_document::Document::new("ancien"));
        let run = |h: &mut gustave_shell::DocumentHost, op: &str, p: serde_json::Value| {
            h.execute(op, p, gustave_api::ExecOptions::default())
                .unwrap_or_else(|e| panic!("{op}: {e}"));
        };
        run(&mut h, "sketch.create", json!({"name": "Profil"}));
        run(
            &mut h,
            "sketch.rectangle",
            json!({"sketch": "Profil", "corner": [0.0, 0.0], "width": "40 mm", "height": "20 mm"}),
        );
        run(
            &mut h,
            "design.extrude",
            json!({"profile": "Profil", "distance": "5 mm"}),
        );
        let s = gustave_sketch_tools::sketch_of(h.doc(), "Profil").expect("sketch");
        assert!(
            s.external(gustave_sketch::EXTERNAL_X_AXIS).is_none(),
            "older file"
        );
        gustave_shell::host::save(h.doc(), &path).expect("save");
    }
    let mut h = crate::demo::new_host(gustave_document::Document::new(""));
    h.open(&path).expect("open");
    let mut app = App::new(h);
    assert!(!app.shell.host().is_modified());
    let undo = app.shell.host().doc().undo_depth();
    app.shell.select_by_name("Profil");
    app.frame(Vec::new());
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.line");
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    assert_eq!(app.wb().mode(), crate::workbench::Mode::Sketch);
    let doc = app.shell.host().doc();
    assert_eq!(doc.undo_depth(), undo, "{:?}", doc.undo_labels());
    assert!(
        !app.shell.host().is_modified(),
        "consulting a sketch modifies nothing"
    );
    let s = gustave_sketch_tools::sketch_of(doc, "Profil").expect("sketch");
    assert!(s.external(gustave_sketch::EXTERNAL_X_AXIS).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Accessible `(role, name)` of every node of one frame.
fn accessible_nodes(app: &mut App) -> Vec<(egui::accesskit::Role, String)> {
    app.ctx.enable_accesskit();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
        ..RawInput::default()
    };
    let shell = &mut app.shell;
    let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
    out.textures_delta.clear();
    app.shell.wait_idle();
    out.platform_output
        .accesskit_update
        .map(|u| {
            u.nodes
                .iter()
                .filter_map(|(_, n)| Some((n.role(), n.label()?.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// Lot F (pilote, P-7 / P-12) : les lignes de l'arbre portent le nom de leur objet
/// (rôle `TreeItem`), les points de la frise d'historique un nom préfixé « Historique : » ;
/// `click_label = "Profil"` atteint donc l'arbre, plus la frise (« Références (Profil) »).
#[test]
fn tree_rows_and_history_dots_have_distinct_accessible_names() {
    let mut app = App::new(crate::demo::demo_host());
    let nodes = accessible_nodes(&mut app);
    for name in ["Profil", "Plaque", "Fixation", "largeur"] {
        assert!(
            nodes
                .iter()
                .any(|(r, n)| *r == egui::accesskit::Role::TreeItem && n == name),
            "no tree item {name}: {nodes:?}"
        );
    }
    // Les points de la frise : « Historique : <étape> », jamais l'étape seule.
    assert!(
        nodes
            .iter()
            .any(|(_, n)| n == "Historique : Ajouter un cercle (Fixation)"),
        "{nodes:?}"
    );
    assert!(
        !nodes
            .iter()
            .any(|(_, n)| n == "Ajouter un cercle (Fixation)"),
        "{nodes:?}"
    );
}

/// R-1145 : arête en cause venue d'une face de la liste (« une face pour toutes ses
/// arêtes ») : « Retirer cette arête » remplace la face par ses autres arêtes.
#[test]
fn r1145_failing_edge_of_a_listed_face_is_removed_by_listing_the_others() {
    let mut app = App::new(crate::demo::demo_host());
    app.shell.request(ShellRequest::Invoke {
        op: "design.chamfer".into(),
        params: json!({"target": "Plaque", "faces": ["Plaque/end"], "distance": "15 mm"}),
        preview: true,
    });
    for _ in 0..4 {
        app.frame(Vec::new());
    }
    let edge = app
        .wb()
        .failing_edge()
        .map(String::from)
        .expect("failing edge");
    let at = widget_rect(&mut app, "Retirer cette arête").expect("remove button");
    app.click(at.center());
    for _ in 0..4 {
        app.frame(Vec::new());
    }
    let p = app.shell.dialog().expect("dialog").draft_params();
    assert_eq!(p["faces"], json!([]), "{p}");
    let edges: Vec<&str> = p["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .filter_map(|e| e.as_str())
        .collect();
    assert!(edges.len() >= 4, "{p}");
    assert!(!edges.contains(&edge.as_str()), "{p}");
    assert!(edges.iter().all(|e| e.contains("Plaque/end")), "{p}");
}

/// R-1145 : les faces d'une arête se lisent au niveau supérieur seulement (un nom de face
/// peut contenir lui-même « [A & B] »).
#[test]
fn r1145_edge_faces_split_at_the_top_level_only() {
    use crate::workbench::edge_faces;
    assert_eq!(
        edge_faces("Conge1/fillet[Plaque/side[9:9] & Plaque/side[9:12]] & Plaque/end #2"),
        vec![
            "Conge1/fillet[Plaque/side[9:9] & Plaque/side[9:12]]".to_string(),
            "Plaque/end".to_string()
        ]
    );
    assert_eq!(edge_faces("A & B"), vec!["A".to_string(), "B".to_string()]);
    assert!(edge_faces("Plaque/end").is_empty());
}

/// R-1127 (reste) : un profil à plusieurs régions dit de cliquer les régions, sans
/// « n'est pas une région fermée valide » ni compte de problèmes.
#[test]
fn r1127_a_profile_with_several_regions_says_to_click_them() {
    use gustave_api::ExecOptions;
    let mut h = crate::demo::new_host(gustave_document::Document::new("t"));
    for (op, p) in [
        ("sketch.create", json!({"name": "S"})),
        (
            "sketch.rectangle",
            json!({"sketch": "S", "corner": [0, 0], "width": "100 mm", "height": "50 mm"}),
        ),
        (
            "sketch.add_circle",
            json!({"sketch": "S", "center": [100, 25], "radius": "20 mm"}),
        ),
    ] {
        h.execute(op, p, ExecOptions::default()).expect(op);
    }
    let mut app = App::new(h);
    open(&mut app, "design.extrude");
    app.shell
        .update_dialog(&json!({"profile": "S", "distance": "10 mm"}), true);
    for _ in 0..4 {
        app.frame(Vec::new());
    }
    // L'aperçu réussit avec la fonction en erreur : la phrase est sous « Erreurs après
    // recalcul », en français, et dit quoi faire.
    let shown = shown_with(&mut app, "gion");
    assert!(
        shown
            .iter()
            .any(|t| t.contains("délimite 3 régions") && t.contains("cliquez dans la vue")),
        "{shown:?}"
    );
    assert!(
        !shown
            .iter()
            .any(|t| t.contains("valid region") || t.contains("n'est pas une région fermée")),
        "{shown:?}"
    );
    assert_eq!(app.wb().active_field(), Some("regions"));
}

/// R-1132 et R-1129 (restes) : un assemblage vide garde son groupe « Composants » (avec
/// quoi faire) au lieu d'un arbre « Fonctions » vide ; l'infobulle de Vérifier dit ce
/// qu'elle contrôle dans chaque mode.
#[test]
fn an_empty_assembly_shows_its_components_group_and_check_says_what_it_checks() {
    use gustave_shell::{GuardedAction, Workbench};
    let mut app = App::new(crate::demo::demo_host());
    let part_hint = app.wb().action_hint("design.check");
    assert_eq!(part_hint, None, "part: the configured hint");
    app.shell.guard_unsaved(
        &app.ctx.clone(),
        GuardedAction::New(Some(crate::workbench::NEW_ASSEMBLY)),
    );
    if app.shell.unsaved_prompt().is_some() {
        app.shell
            .resolve_unsaved(&app.ctx.clone(), gustave_shell::UnsavedChoice::Discard);
    }
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    assert_eq!(app.wb().toolbar_context(), Some("assembly"));
    let texts = painted_texts(&mut app);
    assert!(texts.iter().any(|t| t == "COMPOSANTS"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "FONCTIONS"), "{texts:?}");
    let hint = app.wb().action_hint("design.check").expect("assembly hint");
    assert!(hint.contains("assemblage"), "{hint}");
}

/// R-1128 (reste) : le fichier d'un composant n'est dit qu'une fois, en entier, sous la
/// grille ; plus de ligne de grille coupée en « Fichier de la … ».
#[test]
fn a_component_shows_its_part_file_once_and_whole() {
    let dir = std::env::temp_dir().join(format!("poncelet-lot-f-asm-{}", std::process::id()));
    let mut app = App::new(crate::demo::assembly_host(&dir).expect("demo assembly"));
    app.frame(Vec::new());
    app.shell.select_by_name("support");
    app.frame(Vec::new());
    app.frame(Vec::new());
    let labels: Vec<String> = painted_texts(&mut app)
        .into_iter()
        .filter(|t| t.starts_with("Fichier de la"))
        .collect();
    assert_eq!(labels.len(), 1, "{labels:?}");
    assert!(
        shown_with(&mut app, "support.gustave").len() >= 1,
        "the whole path is shown"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// R-1128 (reste) : l'axe d'une révolution pris sur une ligne de l'esquisse se lit
/// « Ligne de l'esquisse », jamais « E15 » (l'identifiant reste en infobulle).
#[test]
fn a_revolution_axis_on_a_sketch_line_reads_in_words() {
    use gustave_document::{Document, Object, Value};
    use gustave_shell::ObjectPresenter;
    use gustave_widgets::property_grid::PropValue;
    let doc = Document::new("t");
    let o = Object::new("design.revolve", "Revolution1").with("axis", Value::Int(15));
    let rows = crate::present::PonceletPresenter
        .property_rows(&doc, &o, "axis", &Value::Int(15))
        .expect("rows");
    let PropValue::Text(t) = &rows[0].value else {
        panic!("{:?}", rows[0].value)
    };
    assert_eq!(t, "Ligne de l'esquisse");
    assert_eq!(rows[0].label, "Axe");
}

/// Pilote P-13 : `Num0`…`Num9` sont acceptées, comme l'annonce README-scenarios.md.
#[test]
fn scenario_numeric_keys_accept_their_documented_names() {
    use crate::script::parse_key;
    use egui::Key;
    for (name, k) in [("Num0", Key::Num0), ("num7", Key::Num7), ("5", Key::Num5)] {
        assert_eq!(parse_key(name), Ok(k), "{name}");
    }
    assert!(parse_key("Num12").is_err());
}

/// Pilote P-16 (en partie) : le vidage nomme l'arête en cause d'un congé refusé.
#[test]
fn the_dump_names_the_failing_edge() {
    let (app, _) = refused_fillet_dialog();
    let edge = app
        .wb()
        .failing_edge()
        .map(String::from)
        .expect("failing edge");
    let state = app.wb().script_state();
    assert!(
        state
            .iter()
            .any(|l| *l == format!("workbench.failing_edge: {edge}")),
        "{state:?}"
    );
}
