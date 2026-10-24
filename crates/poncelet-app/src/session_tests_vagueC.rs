//! Sessions de la vague de contrôle de la revue doc 19, lot C (textes et formats,
//! R-1126 à R-1135) : en interface française, aucun mot anglais, aucune clé interne et
//! aucun nombre à point décimal dans ce qui est peint ou lu par un lecteur d'écran.

use super::App;
use crate::model::tests_support::plate_host;
use egui::{RawInput, Rect, pos2, vec2};
use gustave_shell::{GuardedAction, ShellRequest, ToolEntry};
use serde_json::json;

/// Typical English words, internal keys and egui texts that must not reach a French
/// interface (whole words, case-sensitive unless noted).
const ENGLISH: &[&str] = &[
    " must ",
    "invalid",
    "Invalid",
    "not found",
    "unresolved",
    " reference ",
    " the ",
    " is ",
    " not ",
    "missing",
    "failed",
    "cannot",
    "expected",
    "error",
    "Error",
    "Resize",
    "Close window",
    "Delete",
    "Backspace",
    "Enter",
    "Escape",
    "design.",
    "core.",
    "sketch.",
    "entity1",
    "entity2",
    "`",
    "{",
    " right",
    " full",
    "cosmetic",
    "Interferences",
    "Errors",
    "Threads",
    "Tolerance",
    "Volume mm3",
    "Applied",
];

/// `text` with the first English word or English decimal number found, if any.
fn english_in(text: &str) -> Option<String> {
    let padded = format!(" {text} ");
    if let Some(w) = ENGLISH.iter().find(|w| padded.contains(**w)) {
        return Some(format!("« {w} »"));
    }
    // Nombre à point décimal (`12.5`), hors d'un nom (`v1.2`).
    let c: Vec<char> = text.chars().collect();
    for i in 1..c.len().saturating_sub(1) {
        if c[i] == '.' && c[i - 1].is_ascii_digit() && c[i + 1].is_ascii_digit() {
            let mut j = i;
            while j > 0 && (c[j - 1].is_ascii_digit() || c[j - 1] == '.') {
                j -= 1;
            }
            if j == 0 || !(c[j - 1].is_alphabetic() || c[j - 1] == '_') {
                return Some("nombre à point décimal".into());
            }
        }
    }
    None
}

/// Every text painted during one frame, plus the accessible names, descriptions and
/// values of the widgets (tooltips of the tool bar, screen reader).
pub(super) fn shown_texts(app: &mut App) -> Vec<String> {
    fn walk(shape: &egui::Shape, texts: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => texts.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, texts)),
            _ => {}
        }
    }
    app.ctx.enable_accesskit();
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
    if let Some(update) = &out.platform_output.accesskit_update {
        for (_, node) in &update.nodes {
            // Les valeurs numériques brutes d'AccessKit (`numeric_value`) ne sont pas
            // lues comme du texte : seuls libellés, descriptions et valeurs textuelles.
            for t in [node.label(), node.description(), node.value()]
                .into_iter()
                .flatten()
            {
                texts.push(t.to_string());
            }
        }
    }
    texts
}

/// Texts shown that contain English or an English decimal number (`where`: context of
/// the failure message).
fn check(app: &mut App, place: &str, bad: &mut Vec<String>) {
    for t in shown_texts(app) {
        if let Some(w) = english_in(&t) {
            bad.push(format!("{place}: {w} in « {t} »"));
        }
    }
}

/// Ids of the tool-bar actions of Poncelet.
fn action_ids() -> Vec<&'static str> {
    crate::config("test".into())
        .toolbar
        .iter()
        .filter_map(|e| match e {
            ToolEntry::Action(a) => Some(a.id()),
            _ => None,
        })
        .collect()
}

/// Closes the operation dialog, if any (answering « abandon » when asked).
fn close_dialog(app: &mut App) {
    for _ in 0..3 {
        if app.shell.dialog().is_none() {
            return;
        }
        app.frame(vec![super::key(egui::Key::Escape, egui::Modifiers::NONE)]);
        if app.shell.pending_replacement().is_some() {
            app.shell.resolve_replacement(true);
        }
        app.frame(Vec::new());
    }
}

fn exec(app: &mut App, op: &str, params: serde_json::Value) {
    app.shell.request(ShellRequest::Execute {
        op: op.into(),
        params,
    });
    app.frame(Vec::new());
    app.frame(Vec::new());
}

#[test]
fn french_session_shows_no_english_nor_decimal_point() {
    // Garde globale (R-1126, R-1127, R-1128, R-1131, R-1134, R-1135) : chaque dialogue
    // de la barre à son ouverture, l'esquisse, les erreurs courantes et Propriétés.
    let mut app = App::new(plate_host());
    let mut bad = Vec::new();
    check(&mut app, "start", &mut bad);
    let ctx = app.ctx.clone();
    for id in action_ids() {
        close_dialog(&mut app);
        app.shell.trigger_action(&ctx, id);
        app.frame(Vec::new());
        app.frame(Vec::new());
        check(&mut app, id, &mut bad);
        // R-1131 : pas d'erreur rouge à l'ouverture d'un dialogue.
        if let Some(e) = app.shell.dialog().and_then(|d| d.shown_error()) {
            bad.push(format!("{id}: error at opening: {e}"));
        }
    }
    close_dialog(&mut app);
    // Erreurs courantes : distance nulle, expression inconnue, prolongement impossible.
    exec(
        &mut app,
        "design.sketch.create",
        json!({"name": "Esquisse9", "plane": "XY"}),
    );
    exec(
        &mut app,
        "sketch.draw",
        json!({"sketch": "Esquisse9", "shape": {"line": {"start": [0, 0], "end": [10, 0]}}}),
    );
    exec(
        &mut app,
        "sketch.extend",
        json!({"sketch": "Esquisse9", "entity": 1, "at": [10, 0]}),
    );
    exec(
        &mut app,
        "core.parameter.set",
        json!({"name": "largeur", "value": "abc * 2"}),
    );
    check(&mut app, "errors", &mut bad);
    // Propriétés de chaque objet.
    let names: Vec<String> = app
        .shell
        .host()
        .doc()
        .objects()
        .map(|o| o.name.clone())
        .collect();
    for n in &names {
        app.shell.select_by_name(n);
        app.frame(Vec::new());
        check(&mut app, &format!("properties {n}"), &mut bad);
    }
    // Ouvrir un fichier qui n'est pas un document Gustave.
    let dir = std::env::temp_dir().join(format!("poncelet-vague-c-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let fake = dir.join("faux.gustave");
    std::fs::write(&fake, "pas un document").expect("write");
    let fake_path = fake.clone();
    app.shell.guard_unsaved(&ctx, GuardedAction::Open(fake));
    if app.shell.unsaved_prompt().is_some() {
        app.shell
            .resolve_unsaved(&ctx, gustave_shell::UnsavedChoice::Discard);
    }
    app.frame(Vec::new());
    app.frame(Vec::new());
    check(&mut app, "open", &mut bad);
    // R-1133 : nom du fichier dans le toast, chemin complet au survol.
    let opened = app
        .shell
        .toasts()
        .items()
        .iter()
        .find(|t| t.text.contains("faux.gustave"))
        .map(|t| (t.text.clone(), t.detail.clone()));
    match opened {
        Some((text, detail)) => {
            assert!(!text.contains(&dir.display().to_string()), "{text}");
            assert_eq!(detail, Some(fake_path.display().to_string()));
        }
        None => bad.push("open: no toast naming faux.gustave".into()),
    }
    let _ = std::fs::remove_dir_all(&dir);
    bad.dedup();
    assert!(bad.is_empty(), "{} texts:\n{}", bad.len(), bad.join("\n"));
}

/// A block with a pin, a tapped hole, a cosmetic thread, a sweep, a loft and a
/// revolution (failures are reported, not fatal: only what exists is inspected).
fn rich_host() -> gustave_shell::DocumentHost {
    use gustave_api::ExecOptions;
    let mut h = crate::demo::new_host(gustave_document::Document::new("t"));
    let run = |h: &mut gustave_shell::DocumentHost, op: &str, p: serde_json::Value| match h.execute(
        op,
        p,
        ExecOptions::default(),
    ) {
        Ok(r) => r.result,
        Err(e) => {
            eprintln!("rich_host: {op}: {e}");
            serde_json::Value::Null
        }
    };
    run(&mut h, "sketch.create", json!({"name": "Base"}));
    run(
        &mut h,
        "sketch.rectangle",
        json!({"sketch": "Base", "width": "60 mm", "height": "40 mm"}),
    );
    run(
        &mut h,
        "design.extrude",
        json!({"profile": "Base", "distance": "20 mm"}),
    );
    run(&mut h, "sketch.create", json!({"name": "Pin"}));
    run(
        &mut h,
        "sketch.add_circle",
        json!({"sketch": "Pin", "center": [45, 20], "radius": 5}),
    );
    run(
        &mut h,
        "design.extrude",
        json!({"profile": "Pin", "face": "Extrude1/end", "distance": 15,
               "operation": "join", "target": "Extrude1"}),
    );
    run(
        &mut h,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[15, 20]], "hole_type": "tapped",
               "size": "M10", "depth": "12 mm"}),
    );
    let faces = run(&mut h, "design.face.list", json!({}));
    let side = faces["faces"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["id"].as_str())
        .find(|t| t.contains("Extrude2/side"))
        .map(String::from);
    if let Some(side) = side {
        run(
            &mut h,
            "design.thread",
            json!({"face": side, "designation": "M10x1.5-6g", "extent": "full"}),
        );
    }
    run(
        &mut h,
        "design.sketch.create",
        json!({"name": "Sec", "plane": "XZ"}),
    );
    run(
        &mut h,
        "sketch.add_circle",
        json!({"sketch": "Sec", "center": [100, 0], "radius": 2}),
    );
    run(&mut h, "sketch.create", json!({"name": "Path"}));
    run(
        &mut h,
        "sketch.add_line",
        json!({"sketch": "Path", "start": [100, 0], "end": [100, 30]}),
    );
    run(
        &mut h,
        "design.sweep",
        json!({"profile": "Sec", "path": "Path"}),
    );
    run(&mut h, "sketch.create", json!({"name": "Bas"}));
    run(
        &mut h,
        "sketch.add_circle",
        json!({"sketch": "Bas", "center": [-50, 0], "radius": 8}),
    );
    run(
        &mut h,
        "design.sketch.create",
        json!({"name": "Haut", "plane": "XY", "plane_offset": "10 mm"}),
    );
    run(
        &mut h,
        "sketch.add_circle",
        json!({"sketch": "Haut", "center": [-50, 0], "radius": 4}),
    );
    run(&mut h, "design.loft", json!({"sections": ["Bas", "Haut"]}));
    h
}

#[test]
fn properties_and_results_read_in_french() {
    // R-1126, R-1128 : Propriétés de chaque objet d'une pièce riche (filetage, perçage,
    // balayage, lissage) en mots français, sans nombre à point.
    let mut app = App::new(rich_host());
    let mut bad = Vec::new();
    let names: Vec<String> = app
        .shell
        .host()
        .doc()
        .objects()
        .map(|o| o.name.clone())
        .collect();
    assert!(names.len() > 10, "{names:?}");
    for n in &names {
        app.shell.select_by_name(n);
        app.frame(Vec::new());
        check(&mut app, &format!("properties {n}"), &mut bad);
    }
    // R-1129 : résultat de Vérifier lisible, verdict en tête.
    let ctx = app.ctx.clone();
    app.shell.trigger_action(&ctx, "design.check");
    app.frame(Vec::new());
    app.shell.apply_dialog();
    app.frame(Vec::new());
    app.frame(Vec::new());
    check(&mut app, "check", &mut bad);
    bad.dedup();
    assert!(bad.is_empty(), "{} texts:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn assembly_session_reads_in_french() {
    // R-1126 à R-1129 en assemblage : arbre (écart), Propriétés d'occurrence (origine) et
    // de liaison (faces), Vérifier et Interférences, infobulle d'Annuler.
    let dir = std::env::temp_dir().join(format!("poncelet-vague-c-asm-{}", std::process::id()));
    let mut app = App::new(crate::demo::assembly_host(&dir).expect("demo assembly"));
    let mut bad = Vec::new();
    check(&mut app, "assembly", &mut bad);
    let names: Vec<String> = app
        .shell
        .host()
        .doc()
        .objects()
        .map(|o| o.name.clone())
        .collect();
    for n in &names {
        app.shell.select_by_name(n);
        app.frame(Vec::new());
        check(&mut app, &format!("properties {n}"), &mut bad);
    }
    let ctx = app.ctx.clone();
    for id in ["design.check", "design.interference"] {
        close_dialog(&mut app);
        app.shell.trigger_action(&ctx, id);
        app.frame(Vec::new());
        app.shell.apply_dialog();
        app.frame(Vec::new());
        app.frame(Vec::new());
        check(&mut app, id, &mut bad);
        // Verdict rédigé en tête du résultat (R-1129).
        let shown = shown_texts(&mut app).join("\n");
        assert!(
            ["problème", "Aucun problème", "interférence"]
                .iter()
                .any(|w| shown.contains(w)),
            "{id}: no verdict in\n{shown}"
        );
    }
    close_dialog(&mut app);
    let _ = std::fs::remove_dir_all(&dir);
    bad.dedup();
    assert!(bad.is_empty(), "{} texts:\n{}", bad.len(), bad.join("\n"));
}

/// Screen rectangles of the numeric fields with arrows (`DragValue`) shown in one frame,
/// read from the accessibility tree.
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
    // Ordre de lecture : de haut en bas, puis de gauche à droite.
    rects.sort_by(|a, b| {
        (a.top(), a.left())
            .partial_cmp(&(b.top(), b.left()))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    rects
}

#[test]
fn typed_comma_numbers_are_kept_in_numeric_fields() {
    // R-1126 : « 12,5 » tapé dans un champ à flèches (Déplacer : X, Y, Z, angle) donne
    // 12,5 et jamais 0 ; chaque champ numérique du dialogue est balayé.
    let dir = std::env::temp_dir().join(format!("poncelet-vague-c-move-{}", std::process::id()));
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
    // Du dernier au premier : Tab après Z donne le focus à la liste des axes.
    for (i, r) in fields.iter().enumerate().take(4).rev() {
        app.click(r.center());
        app.frame(vec![super::key(egui::Key::A, egui::Modifiers::COMMAND)]);
        app.frame(vec![egui::Event::Text("12,5".into())]);
        app.frame(vec![super::key(egui::Key::Tab, egui::Modifiers::NONE)]);
        app.frame(Vec::new());
        let p = app.shell.dialog().expect("move dialog").draft_params();
        let v = if i < 3 {
            p["translate"][i].as_f64()
        } else {
            p["rotate"]["angle"].as_f64()
        };
        assert_eq!(v, Some(12.5), "field {i}: {p}");
    }
    // Affichage : « 12,5 mm », jamais « 12.5 ».
    let mut bad = Vec::new();
    check(&mut app, "move", &mut bad);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn objects_created_from_the_interface_get_french_names() {
    // R-1130 : noms par défaut français pour ce que crée l'interface ; un document
    // existant garde ses noms (`Sketch1`), le suivant prend le premier numéro libre.
    let mut host = crate::demo::new_host(gustave_document::Document::new("t"));
    host.execute("sketch.create", json!({}), Default::default())
        .expect("sketch");
    let host = host.with_default_names(crate::default_names::default_name_prefix);
    let mut app = App::new(host);
    exec(&mut app, "sketch.create", json!({}));
    exec(&mut app, "sketch.create", json!({}));
    exec(
        &mut app,
        "sketch.rectangle",
        json!({"sketch": "Esquisse1", "width": "20 mm", "height": "10 mm"}),
    );
    exec(
        &mut app,
        "design.extrude",
        json!({"profile": "Esquisse1", "distance": "5 mm"}),
    );
    let names: Vec<String> = app
        .shell
        .host()
        .doc()
        .objects()
        .map(|o| o.name.clone())
        .collect();
    for n in ["Sketch1", "Esquisse1", "Esquisse2", "Extrusion1"] {
        assert!(names.iter().any(|x| x == n), "{n} not in {names:?}");
    }
    // Un nom donné est respecté.
    exec(&mut app, "sketch.create", json!({"name": "Profil"}));
    assert!(app.shell.host().doc().by_name("Profil").is_some());
}

#[test]
fn check_form_without_threads_shows_no_pairing() {
    // R-1129 : sans filetage, pas de section d'appariement ; « Tous les corps » par défaut.
    let mut app = App::new(plate_host());
    let ctx = app.ctx.clone();
    app.shell.trigger_action(&ctx, "design.check");
    app.frame(Vec::new());
    app.frame(Vec::new());
    let shown = shown_texts(&mut app).join("\n");
    assert!(
        shown.contains(gustave_widgets::Msg::ExportAllBodies.text()),
        "{shown}"
    );
    assert!(
        !shown.contains(gustave_widgets::Msg::ChecksPairing.text()),
        "{shown}"
    );
}
