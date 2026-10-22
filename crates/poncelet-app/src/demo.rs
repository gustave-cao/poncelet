//! In-memory demo document, built with registry operations exactly as a user (or the CLI)
//! would: parameters, a parametric profile with a centred hole, its extrusion, a fillet
//! of the four vertical edges, plus a free circle (under-constrained sketch).

use gustave_api::ExecOptions;
use gustave_document::Document;
use gustave_shell::DocumentHost;
use serde_json::{Value, json};

/// Object selected when the demo opens.
pub const SELECTED: &str = "Conge1";

fn run(h: &mut DocumentHost, op: &str, params: Value) -> Value {
    match h.execute(op, params, ExecOptions::default()) {
        Ok(r) => r.result,
        Err(e) => {
            // The demo only uses known-good operations; report rather than panic.
            eprintln!("poncelet: demo step `{op}` failed: {e}");
            Value::Null
        }
    }
}

/// Hosts a document with the built-in operations (including `sketch.draw` and
/// `sketch.drag_point`, the operations of the sketching tools) and Poncelet's
/// `design.*` operations and features (`poncelet_core`).
pub fn new_host(doc: Document) -> DocumentHost {
    // Maillages d'affichage produits par le worker (jamais sur le thread de l'interface).
    DocumentHost::with_registry(
        poncelet_core::session(doc, gustave_shell::host::GUI_ORIGIN),
        poncelet_core::registry(),
    )
    .with_views(crate::model::view_builder())
}

/// Builds the demo document.
pub fn demo_host() -> DocumentHost {
    let mut h = new_host(Document::new("support-moteur"));
    run(
        &mut h,
        "core.parameter.set",
        json!({"name": "largeur", "value": "80 mm", "unit": "mm"}),
    );
    run(
        &mut h,
        "core.parameter.set",
        json!({"name": "hauteur", "value": "largeur / 2", "unit": "mm"}),
    );
    run(
        &mut h,
        "core.parameter.set",
        json!({"name": "percage", "value": "12 mm", "unit": "mm"}),
    );
    run(&mut h, "sketch.create", json!({"name": "Profil"}));
    let rect = run(
        &mut h,
        "sketch.rectangle",
        json!({"sketch": "Profil", "width": "largeur", "height": "hauteur"}),
    );
    let hole = run(
        &mut h,
        "sketch.add_circle",
        json!({"sketch": "Profil", "center": [40, 20], "radius": "6 mm"}),
    );
    let corner = rect["corners"][0].clone();
    let center = hole["points"][0].clone();
    let circle = hole["entity"].clone();
    run(
        &mut h,
        "sketch.add_constraint",
        json!({"sketch": "Profil",
               "constraint": {"HorizontalDistance": {"a": corner, "b": center, "value": 1.0}},
               "value": "largeur / 2"}),
    );
    run(
        &mut h,
        "sketch.add_constraint",
        json!({"sketch": "Profil",
               "constraint": {"VerticalDistance": {"a": corner, "b": center, "value": 1.0}},
               "value": "hauteur / 2"}),
    );
    run(
        &mut h,
        "sketch.add_constraint",
        json!({"sketch": "Profil",
               "constraint": {"Diameter": {"circle": {"Circle": circle}, "value": 1.0}},
               "value": "percage"}),
    );
    run(
        &mut h,
        "core.parameter.set",
        json!({"name": "epaisseur", "value": "10 mm", "unit": "mm"}),
    );
    run(
        &mut h,
        "design.extrude",
        json!({"name": "Plaque", "profile": "Profil", "distance": "epaisseur"}),
    );
    // Round the four vertical edges (persistent names from design.edge.list).
    let edges = run(&mut h, "design.edge.list", json!({"body": "Plaque"}));
    let vertical: Vec<Value> = edges["edges"]
        .as_array()
        .map(|l| {
            l.iter()
                .filter(|e| {
                    e["direction"].as_array().is_some_and(|d| {
                        d.get(2)
                            .and_then(Value::as_f64)
                            .is_some_and(|z| z.abs() > 0.99)
                    })
                })
                .map(|e| e["id"].clone())
                .collect()
        })
        .unwrap_or_default();
    run(
        &mut h,
        "design.fillet",
        json!({"name": "Conge1", "edges": vertical, "radius": "6 mm"}),
    );
    // A second, under-constrained sketch (free fixing hole).
    run(&mut h, "sketch.create", json!({"name": "Fixation"}));
    run(
        &mut h,
        "sketch.add_circle",
        json!({"sketch": "Fixation", "center": [-22, 20], "radius": "4 mm"}),
    );
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_is_valid_and_parametric() {
        let h = demo_host();
        assert!(h.errors().is_empty(), "{:?}", h.errors());
        let doc = h.doc();
        let profil = doc.by_name("Profil").expect("profil");
        let status = doc
            .outputs(profil.id)
            .and_then(|o| o.get("status"))
            .map(|v| v.to_string())
            .unwrap_or_default();
        assert!(status.contains("fully"), "{status}");
        let fixation = doc.by_name("Fixation").expect("fixation");
        let status = doc
            .outputs(fixation.id)
            .and_then(|o| o.get("status"))
            .map(|v| v.to_string())
            .unwrap_or_default();
        assert!(status.contains("under"), "{status}");
        assert!(doc.undo_labels().len() >= 10);
        // The part: plate then fillet, one body whose tip is the fillet.
        let bodies = poncelet_core::bodies(doc);
        assert_eq!(bodies.len(), 1);
        assert_eq!(bodies[0].features, ["Plaque", "Conge1"]);
        let fillet = doc.by_name("Conge1").expect("fillet");
        assert_eq!(doc.state(fillet.id), gustave_document::ObjectState::Ok);
    }
}
