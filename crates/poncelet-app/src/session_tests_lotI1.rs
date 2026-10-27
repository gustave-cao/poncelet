//! Sessions du lot I1 de la revue doc 19 (avant publication : modes de construction
//! R-1701, cote reprise par une autre R-1702). Fichier propre au lot (inclus depuis
//! session_tests.rs).

use super::{App, key};
use crate::model::tests_support::plate_host;
use egui::{Event, Modifiers};
use gustave_api::ExecOptions;
use gustave_document::Value;
use gustave_shell::{DocumentHost, Workbench};
use serde_json::json;

fn run(h: &mut DocumentHost, op: &str, p: serde_json::Value) -> serde_json::Value {
    h.execute(op, p, ExecOptions::default())
        .unwrap_or_else(|e| panic!("{op}: {e}"))
        .result
}

/// Sketch `S` with two circles: Ø 16 named `d1`, and one whose diameter is `d1 / 2`.
/// Returns the host, the two diameter dimensions and the first circle.
fn named_circles() -> (DocumentHost, u32, u32, serde_json::Value) {
    let mut h = crate::demo::new_host(gustave_document::Document::new("cotes"));
    run(
        &mut h,
        "design.sketch.create",
        json!({"name": "S", "references": true}),
    );
    let mut dims = Vec::new();
    let mut first = serde_json::Value::Null;
    for (x, d) in [(0.0, "16 mm"), (30.0, "10 mm")] {
        let drawn = run(
            &mut h,
            "sketch.draw",
            json!({"sketch": "S", "shape": {"circle": {"center": [x, 0.0], "radius": 5.0}}}),
        );
        let c = drawn["entities"][0].clone();
        if first.is_null() {
            first = c.clone();
        }
        let r = run(
            &mut h,
            "sketch.dimension",
            json!({"sketch": "S", "entities": [c], "kind": "diameter", "value": d}),
        );
        dims.push(r["constraint"].as_u64().expect("constraint") as u32);
    }
    run(
        &mut h,
        "core.batch",
        json!({"steps": [
            {"op": "sketch.name_dimension", "params": {"sketch": "S", "constraint": dims[0]}},
            {"op": "sketch.set_dimension",
             "params": {"sketch": "S", "constraint": dims[1], "value": "d1 / 2"}}]}),
    );
    (h, dims[0], dims[1], first)
}

fn prop(h: &DocumentHost, key: &str) -> Option<Value> {
    h.doc().by_name("S").and_then(|o| o.props.get(key).cloned())
}

fn radius_of(h: &DocumentHost, x: f64) -> f64 {
    let s = gustave_sketch_tools::sketch_of(h.doc(), "S").expect("sketch");
    s.entities()
        .find_map(|(_, e)| match e.kind {
            gustave_sketch::EntityKind::Circle { center, radius } => {
                let c = s.point(center).ok()?;
                ((c.x - x).abs() < 1e-6)
                    .then(|| s.param(radius).ok())
                    .flatten()
            }
            _ => None,
        })
        .expect("circle")
}

/// R-1702 : un fichier avec des cotes nommées se rouvre à l'identique (noms et
/// expressions) et la cote dépendante suit encore sa source.
#[test]
fn r1702_named_dimensions_survive_save_and_reopen() {
    let (h, d1, d2, _) = named_circles();
    assert!((radius_of(&h, 30.0) - 4.0).abs() < 1e-6);
    let dir = std::env::temp_dir().join(format!("poncelet-lotI1-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("cotes.gustave");
    gustave_shell::host::save(h.doc(), &path).expect("save");
    let mut h2 = crate::demo::new_host(gustave_document::Document::new(""));
    h2.open(&path).expect("open");
    assert_eq!(
        prop(&h2, &format!("dimname_{d1}")),
        Some(Value::Text("d1".into()))
    );
    assert_eq!(
        prop(&h2, &format!("dim_{d2}")),
        Some(Value::Expr("d1 / 2".into()))
    );
    // Même contenu d'esquisse qu'avant l'enregistrement (sérialisation déterministe).
    let props = |h: &DocumentHost| {
        serde_json::to_string(&h.doc().by_name("S").expect("sketch").props).expect("json")
    };
    assert_eq!(props(&h), props(&h2));
    run(
        &mut h2,
        "sketch.set_dimension",
        json!({"sketch": "S", "constraint": d1, "value": "20 mm"}),
    );
    assert!((radius_of(&h2, 30.0) - 5.0).abs() < 1e-6);
    let _ = std::fs::remove_dir_all(&dir);
}

/// R-1702 : supprimer la géométrie de la cote source par le chemin de suppression avec
/// reconstruction (`design.remove`) garde la valeur de la cote qui l'utilisait.
#[test]
fn r1702_design_remove_keeps_the_value_of_the_users() {
    let (mut h, d1, d2, first) = named_circles();
    // Ce que valide la boîte d'impact (suppression confirmée, mode « reconstruire »).
    h.execute(
        "design.remove",
        json!({"sketch": "S", "entities": [first], "mode": "rebuild"}),
        ExecOptions {
            confirmed: true,
            ..ExecOptions::default()
        },
    )
    .expect("design.remove");
    assert_eq!(prop(&h, &format!("dimname_{d1}")), None);
    assert_eq!(
        prop(&h, &format!("dim_{d2}")),
        Some(Value::Expr("16 mm / 2".into()))
    );
    assert!((radius_of(&h, 30.0) - 4.0).abs() < 1e-6);
}

/// R-1701 : dans l'application, la touche M change le mode de l'outil Rectangle (elle
/// n'est pas prise par un raccourci) et le mode est enregistré avec l'espace de travail.
#[test]
fn r1701_m_key_in_the_application_and_saved_workspace() {
    let mut app = App::new(plate_host());
    let sketch = app
        .shell
        .host()
        .doc()
        .objects()
        .find(|o| o.kind == "sketch.sketch")
        .map(|o| o.name.clone())
        .expect("sketch");
    app.shell.select_by_name(&sketch);
    app.frame(Vec::new());
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.rectangle");
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(app.wb().in_sketch());
    let state = |app: &App| app.wb().sketch_editor().script_state();
    assert!(
        state(&app).contains(&"sketch.mode: corners".to_string()),
        "{:?}",
        state(&app)
    );
    app.frame(vec![
        key(egui::Key::M, Modifiers::NONE),
        Event::Text("m".into()),
    ]);
    app.frame(Vec::new());
    assert!(
        state(&app).contains(&"sketch.mode: center".to_string()),
        "{:?}",
        state(&app)
    );
    assert!(app.wb().in_sketch(), "M is not the 3D Measure here");
    let mut ws = std::collections::BTreeMap::new();
    app.shell.workbench().save_workspace(&mut ws);
    assert_eq!(
        ws.get("poncelet.sketch_modes").map(String::as_str),
        Some("rectangle=center")
    );
}

/// R-1702 : le panneau de propriétés d'une esquisse évalue `d1 / 2` avec les noms de ses
/// cotes (le champ ne le marque pas « paramètre inconnu ») et nomme la ligne « d1 · … ».
#[test]
fn r1702_properties_panel_knows_the_dimension_names() {
    let (h, d1, _, _) = named_circles();
    let doc = h.doc();
    let o = doc.by_name("S").expect("sketch");
    let q = gustave_shell::doc_view::evaluate_text_in(doc, Some(o), "d1 / 2").expect("value");
    assert!((q.base_value() - 8.0).abs() < 1e-9, "{q}");
    assert!(gustave_shell::doc_view::evaluate_text(doc, "d1 / 2").is_err());
    let sel = gustave_shell::Selection {
        object: Some(o.id.to_string()),
        entity: None,
    };
    let sections = gustave_shell::doc_view::property_sections(doc, &sel);
    let key = format!("dim_{d1}");
    let row = sections
        .iter()
        .flat_map(|s| s.rows.iter())
        .find(|r| r.key == key)
        .expect("dimension row");
    assert!(row.label.starts_with("d1 · "), "{}", row.label);
}
