//! Sessions du lot L2 du doc 19 (ADR-0033) : vissage en assemblage. Le dialogue
//! « Visser » propose la vis d'après le trou sans rien préremplir (indications grisées),
//! un clic sur la paroi d'un trou le choisit, une autre face est refusée avec la raison,
//! l'application pose une vis dans chaque trou du perçage en une étape d'annulation ; la
//! nomenclature liste la visserie avec sa désignation ; la liaison hélicoïdale est
//! proposée dans le dialogue Liaison. Fichier propre au lot (inclus depuis
//! session_tests.rs).

use super::vague_c::shown_texts;
use super::{App, key};
use crate::dialogs::{PickEvent, apply_pick, default_active, lot_l2};
use crate::workbench::{Picked, PickedKind};
use gustave_api::ExecOptions;
use gustave_shell::DocumentHost;
use gustave_widgets::Msg;
use serde_json::{Value as Json, json};

/// Temporary folder removed by the guard.
struct Dir(std::path::PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(h: &mut DocumentHost, op: &str, params: Json) -> Json {
    h.execute(op, params, ExecOptions::default())
        .unwrap_or_else(|e| panic!("{op}: {e}"))
        .result
}

/// Assembly with one occurrence `socle1` of a 40 × 40 × 20 block with two M6 tapped
/// holes 15 mm deep (`Hole1`).
fn drilled_assembly(tag: &str) -> (App, Dir) {
    let dir =
        Dir(std::env::temp_dir().join(format!("poncelet-lotL2-{tag}-{}", std::process::id())));
    std::fs::create_dir_all(&dir.0).expect("dir");
    let mut part = crate::demo::new_host(gustave_document::Document::new("socle"));
    run(&mut part, "sketch.create", json!({"name": "B"}));
    run(
        &mut part,
        "sketch.rectangle",
        json!({"sketch": "B", "corner": [0, 0], "width": "40 mm", "height": "40 mm"}),
    );
    run(
        &mut part,
        "design.extrude",
        json!({"profile": "B", "distance": "20 mm"}),
    );
    run(
        &mut part,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[10, 20], [30, 20]],
               "hole_type": "tapped", "size": "M6", "depth": "15 mm"}),
    );
    let path = dir.0.join("socle.gustave");
    gustave_shell::host::save(part.doc(), &path).expect("save");
    let mut asm = crate::demo::new_host(gustave_document::Document::new("vissage"));
    run(
        &mut asm,
        "design.occurrence.insert",
        json!({"path": path.display().to_string()}),
    );
    (App::new(asm), dir)
}

fn settle(app: &mut App) {
    for _ in 0..4 {
        app.frame(Vec::new());
        app.shell.wait_idle();
    }
}

fn open_with(app: &mut App, op: &str, params: Json) {
    app.shell.request(gustave_shell::ShellRequest::Invoke {
        op: op.into(),
        params,
        preview: false,
    });
    settle(app);
}

fn face_pick(body: &str, name: &str) -> PickEvent {
    PickEvent {
        picked: Picked {
            body: body.into(),
            kind: PickedKind::Face,
            name: name.into(),
        },
        point: None,
        face_uv: None,
        support: None,
    }
}

fn occurrence_kinds(app: &App) -> Vec<String> {
    let doc = app.shell.host().doc();
    poncelet_core::assembly::occurrences(doc)
        .into_iter()
        .map(|o| o.name.clone())
        .collect()
}

#[test]
fn l2_the_fasten_dialog_proposes_without_prefilling() {
    let (mut app, _dir) = drilled_assembly("propose");
    open_with(&mut app, "design.fasten", json!({"occurrence": "socle1"}));
    assert_eq!(app.shell.open_operation(), Some("design.fasten"));
    let p = app.shell.dialog().expect("dialog").draft_params();
    // Rien de prérempli : ni taille ni longueur dans les paramètres.
    assert!(p.get("size").is_none_or(Json::is_null), "{p}");
    assert!(p.get("length").is_none_or(Json::is_null), "{p}");
    assert_eq!(p["screw"], "iso4762", "{p}");
    assert_eq!(p["hole"], "Hole1", "{p}");
    let texts = shown_texts(&mut app);
    let all = texts.join("\n");
    // La proposition s'affiche en indication, et le résumé dit ce qui sera posé.
    assert!(all.contains("M6 d'après le trou"), "{all}");
    assert!(all.contains("proposée"), "{all}");
    assert!(all.contains(Msg::FastenSummary.text()), "{all}");
    assert!(all.contains("2 × "), "{all}");
    assert!(all.contains("vissée dans"), "{all}");
    assert!(!all.contains("assembly."), "no raw code: {all}");
}

#[test]
fn l2_applying_screws_every_hole_in_one_undo_step() {
    let (mut app, _dir) = drilled_assembly("apply");
    let depth = app.shell.host().doc().undo_depth();
    open_with(
        &mut app,
        "design.fasten",
        json!({"occurrence": "socle1", "hole": "Hole1", "length": 10}),
    );
    app.shell.apply_dialog();
    settle(&mut app);
    let doc = app.shell.host().doc();
    assert_eq!(doc.undo_depth(), depth + 1, "one undo step");
    let occs = occurrence_kinds(&app);
    assert_eq!(occs.len(), 3, "{occs:?}");
    // Les liaisons créées portent le nom français de l'interface.
    assert!(doc.by_name("Liaison1").is_some(), "{occs:?}");
    // Nomenclature : la vis avec sa désignation normalisée.
    let bom = poncelet_core::assembly::fasten::bill_of_materials(doc);
    let text = lot_l2::bom_text(&serde_json::to_value(&bom).expect("bom"));
    assert!(text.contains("2 × Vis CHC M6x10 (type ISO 4762)"), "{text}");
    assert!(text.contains("3 pièces en tout"), "{text}");
    // Une étape d'annulation : tout part d'un coup.
    app.frame(vec![key(egui::Key::Z, egui::Modifiers::COMMAND)]);
    settle(&mut app);
    assert_eq!(occurrence_kinds(&app).len(), 1);
}

#[test]
fn l2_a_click_on_the_wall_of_a_hole_chooses_it() {
    let (app, _dir) = drilled_assembly("pick");
    let doc = app.shell.host().doc();
    assert_eq!(
        default_active("design.fasten", &json!({})),
        Some("hole_face")
    );
    let mut params = json!({});
    let ev = face_pick("socle1/Extrude1", "Hole1/rev[2:1]");
    assert_eq!(lot_l2::fasten_pick_refusal(doc, "hole_face", &ev), None);
    assert!(apply_pick("design.fasten", "hole_face", &ev, &mut params));
    assert_eq!(params["occurrence"], "socle1");
    assert_eq!(params["hole"], "Hole1");
    assert_eq!(params["index"], 2);
    // Une face qui n'est pas un trou est refusée, avec la raison.
    let flat = face_pick("socle1/Extrude1", "Extrude1/end");
    assert_eq!(
        lot_l2::fasten_pick_refusal(doc, "hole_face", &flat).as_deref(),
        Some(Msg::FastenPickNotHole.text())
    );
    let loose = face_pick("Extrude1", "Hole1/rev[1:1]");
    assert_eq!(
        lot_l2::fasten_pick_refusal(doc, "hole_face", &loose).as_deref(),
        Some(Msg::MatePickNotOccurrence.text())
    );
}

#[test]
fn l2_warnings_are_worded_from_their_codes() {
    let (mut app, _dir) = drilled_assembly("warn");
    // Vis de 30 mm dans un taraudage borgne de 15 mm sous un bloc : trop longue.
    open_with(
        &mut app,
        "design.fasten",
        json!({"occurrence": "socle1", "hole": "Hole1", "index": 1, "length": 30}),
    );
    let all = shown_texts(&mut app).join("\n");
    assert!(all.contains("Vis trop longue pour le trou borgne"), "{all}");
    assert!(!all.contains("screw_too_long"), "{all}");
}

#[test]
fn l2_the_mate_dialog_offers_the_screw_mate() {
    assert!(crate::model::MATE_KINDS.contains(&"screw"));
    assert_eq!(crate::model::mate_label("screw"), Msg::MateScrew.text());
    let (mut app, _dir) = drilled_assembly("mate");
    open_with(&mut app, "design.mate", json!({"mate": "screw"}));
    let all = shown_texts(&mut app).join("\n");
    assert!(all.contains(Msg::FieldMatePitch.text()), "{all}");
    assert!(all.contains(Msg::MatePitchHint.text()), "{all}");
}

#[test]
fn l2_the_bill_of_materials_reads_in_french() {
    let empty = lot_l2::bom_text(&json!({"lines": [], "total": 0}));
    assert_eq!(empty, Msg::BomEmpty.text());
    let r = json!({"lines": [
        {"item": 1, "component": "socle", "designation": "", "quantity": 1, "kind": "part"},
        {"item": 2, "component": "ISO4762_M6x10", "designation": "ISO 4762 M6x10",
         "quantity": 2, "kind": "screw"}
    ], "total": 3});
    assert_eq!(
        crate::result_text::result_text("design.assembly.bom", &r).as_deref(),
        Some("1 × socle\n2 × ISO 4762 M6x10\n3 pièces en tout")
    );
}
