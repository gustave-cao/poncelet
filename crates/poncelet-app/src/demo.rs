//! In-memory demo document, built with registry operations exactly as a user (or the CLI)
//! would: parameters, a parametric profile with a centred hole, its extrusion, a fillet
//! of the four vertical edges, plus a free circle (under-constrained sketch); and a demo
//! assembly built from it (`--demo-assembly`).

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

/// Operation registry of the application: `poncelet_core::registry()` and the operations
/// of the installed plugins (ADR-0031, PL0), loaded once per run — the plugin processes
/// are shared by every document. Failing plugins are reported on the error output and
/// skipped. Tests use no plugin.
pub fn registry() -> gustave_api::Registry {
    static REGISTRY: std::sync::OnceLock<gustave_api::Registry> = std::sync::OnceLock::new();
    REGISTRY
        .get_or_init(|| {
            let mut r = poncelet_core::registry();
            if !cfg!(test) {
                let report = gustave_plugin::load_installed(&mut r, "poncelet");
                for (s, f) in report.failures() {
                    eprintln!(
                        "poncelet: plugin {} not loaded [{}]: {}",
                        s.id.clone().unwrap_or_else(|| s.dir.display().to_string()),
                        f.code,
                        f.message
                    );
                }
            }
            r
        })
        .clone()
}

/// Hosts a document with the built-in operations (including `sketch.draw` and
/// `sketch.drag_point`, the operations of the sketching tools) and Poncelet's
/// `design.*` operations and features (`poncelet_core`), plus the operations of the
/// installed plugins ([`registry`]).
pub fn new_host(doc: Document) -> DocumentHost {
    // Maillages d'affichage produits par le worker (jamais sur le thread de l'interface).
    DocumentHost::with_registry(
        poncelet_core::session(doc, gustave_shell::host::GUI_ORIGIN),
        registry(),
    )
    .with_views(crate::model::view_builder())
    // Références des esquisses d'un fichier ancien ajoutées à l'ouverture, hors
    // historique (revue doc 19, lot F, R-1115).
    .with_open_migration(|s| {
        poncelet_core::sketch_refs::migrate_on_open(s);
    })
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
    // Références (origine, axes) créées avec l'esquisse : les ouvrir n'ajoute pas d'étape
    // (revue doc 19, vague de contrôle, R-1115).
    run(
        &mut h,
        "design.sketch.create",
        json!({"name": "Profil", "references": true}),
    );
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
    run(
        &mut h,
        "design.sketch.create",
        json!({"name": "Fixation", "references": true}),
    );
    run(
        &mut h,
        "sketch.add_circle",
        json!({"sketch": "Fixation", "center": [-22, 20], "radius": "4 mm"}),
    );
    h
}

/// Hole face of an occurrence of the demo support: the cylindrical face whose axis
/// passes through the centre of the plate (40, 20).
fn hole_face(h: &mut DocumentHost, occurrence: &str, centre: [f64; 2]) -> Option<String> {
    let r = run(
        h,
        "design.occurrence.entities",
        json!({"occurrence": occurrence}),
    );
    r["entities"].as_array()?.iter().find_map(|e| {
        let p = e["point"].as_array()?;
        let (x, y) = (p.first()?.as_f64()?, p.get(1)?.as_f64()?);
        (e["select"] == "face" && e["kind"] == "axis" && (x - centre[0]).hypot(y - centre[1]) < 0.5)
            .then(|| e["name"].as_str().map(String::from))
            .flatten()
    })
}

/// Builds the demo assembly: writes the demo support and a pin (Ø12.4, slightly larger
/// than the Ø12 holes) in `dir`, then inserts the support twice and the pin, with mates
/// on their persistent faces: the pin coaxial in the hole of the fixed support, the
/// second support plane on plane and coaxial on the first one (one rotation left),
/// turned by 30°. The pin crosses the upper support: an interference.
pub fn assembly_host(dir: &std::path::Path) -> Result<DocumentHost, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let support = dir.join("support.gustave");
    gustave_shell::host::save(demo_host().doc(), &support)?;
    let mut pin = new_host(Document::new("axe"));
    run(
        &mut pin,
        "design.sketch.create",
        json!({"name": "Section", "references": true}),
    );
    run(
        &mut pin,
        "sketch.add_circle",
        json!({"sketch": "Section", "center": [0, 0], "radius": "6.2 mm"}),
    );
    run(
        &mut pin,
        "design.extrude",
        json!({"name": "Axe", "profile": "Section", "distance": "28 mm"}),
    );
    let pin_path = dir.join("axe.gustave");
    gustave_shell::host::save(pin.doc(), &pin_path)?;

    let mut h = new_host(Document::new("assemblage-demo"));
    let path = |p: &std::path::Path| p.display().to_string();
    run(
        &mut h,
        "design.occurrence.insert",
        json!({"path": path(&support), "name": "Support1",
               "placement": {"origin": [0, 0, 0], "x": [1, 0, 0], "y": [0, 1, 0]}}),
    );
    run(
        &mut h,
        "design.occurrence.insert",
        json!({"path": path(&pin_path), "name": "Axe1",
               "placement": {"origin": [40, 20, 12], "x": [1, 0, 0], "y": [0, 1, 0]}}),
    );
    run(
        &mut h,
        "design.occurrence.insert",
        json!({"component": "support", "name": "Support2",
               "placement": {"origin": [0, 0, 10], "x": [1, 0, 0], "y": [0, 1, 0]},
               "rotate": {"axis": [0, 0, 1], "angle": 30, "point": [40, 20, 0]}}),
    );
    let hole1 = hole_face(&mut h, "Support1", [40.0, 20.0]).ok_or("no hole in Support1")?;
    let hole2 = hole_face(&mut h, "Support2", [40.0, 20.0]).ok_or("no hole in Support2")?;
    let pin_face = run(
        &mut h,
        "design.occurrence.entities",
        json!({"occurrence": "Axe1"}),
    )["entities"]
        .as_array()
        .and_then(|l| {
            l.iter()
                .find(|e| e["select"] == "face" && e["kind"] == "axis")
                .and_then(|e| e["name"].as_str().map(String::from))
        })
        .ok_or("no cylindrical face on the pin")?;
    run(
        &mut h,
        "design.mate",
        json!({"name": "Coaxiale1", "mate": "coaxial",
               "first": {"occurrence": "Axe1", "face": pin_face},
               "second": {"occurrence": "Support1", "face": hole1}}),
    );
    run(
        &mut h,
        "design.mate",
        json!({"name": "Appui1", "mate": "planar",
               "first": {"occurrence": "Support2", "face": "Plaque/start"},
               "second": {"occurrence": "Support1", "face": "Plaque/end"}}),
    );
    run(
        &mut h,
        "design.mate",
        json!({"name": "Pivot1", "mate": "coaxial",
               "first": {"occurrence": "Support2", "face": hole2},
               "second": {"occurrence": "Support1", "face": hole1}}),
    );
    Ok(h)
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
            .and_then(|o| o.get("status_code"))
            .map(|v| v.to_string())
            .unwrap_or_default();
        assert_eq!(status, "\"fully_constrained\"");
        let fixation = doc.by_name("Fixation").expect("fixation");
        let status = doc
            .outputs(fixation.id)
            .and_then(|o| o.get("status_code"))
            .map(|v| v.to_string())
            .unwrap_or_default();
        assert_eq!(status, "\"under_constrained\"");
        assert!(doc.undo_labels().len() >= 10);
        // The part: plate then fillet, one body whose tip is the fillet.
        let bodies = poncelet_core::bodies(doc);
        assert_eq!(bodies.len(), 1);
        assert_eq!(bodies[0].features, ["Plaque", "Conge1"]);
        let fillet = doc.by_name("Conge1").expect("fillet");
        assert_eq!(doc.state(fillet.id), gustave_document::ObjectState::Ok);
    }
}
