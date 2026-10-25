// Sessions sans fenêtre du lot H de la revue doc 19 (avant la 0.1 alpha), sous-partie H2 :
// perçage et filetage (R-1551 et suivantes, rapport FIL du testeur). Fichier propre au
// lot (inclus depuis session_tests.rs).

use super::{App, toast_texts};
use crate::model::tests_support::plate_host;
use gustave_api::ExecOptions;
use gustave_document::{Document, ObjectState, Value};
use gustave_shell::DocumentHost;
use gustave_widgets::Msg;
use serde_json::json;

fn open(app: &mut App, op: &str) {
    app.shell.run_entry(&app.ctx.clone(), op);
    app.frame(Vec::new());
    app.frame(Vec::new());
}

fn draft(app: &App) -> serde_json::Value {
    app.shell.dialog().expect("dialog").draft_params()
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.frame(Vec::new());
    }
}

fn exec(h: &mut DocumentHost, op: &str, p: serde_json::Value) -> serde_json::Value {
    h.execute(op, p, ExecOptions::default())
        .unwrap_or_else(|e| panic!("{op}: {e}"))
        .result
}

/// Name of the side face of the feature `feature` (output `topo_ids`).
fn side_of(doc: &Document, feature: &str) -> String {
    let o = doc.by_name(feature).expect("feature");
    match doc.outputs(o.id).and_then(|out| out.get("topo_ids")) {
        Some(Value::List(l)) => l
            .iter()
            .find_map(|v| match v {
                Value::Text(t) if t.contains("side") => Some(t.clone()),
                _ => None,
            })
            .expect("side"),
        other => panic!("{other:?}"),
    }
}

/// Shaft Ø12 × 25 (`Shaft`) along Z.
fn shaft() -> DocumentHost {
    let mut h = crate::demo::new_host(Document::new("t"));
    exec(&mut h, "sketch.create", json!({"name": "S"}));
    exec(
        &mut h,
        "sketch.add_circle",
        json!({"sketch": "S", "center": [0, 0], "radius": 6}),
    );
    exec(
        &mut h,
        "design.extrude",
        json!({"name": "Shaft", "profile": "S", "distance": "25 mm"}),
    );
    h
}

/// Plate 60 × 40 × 8 with the sketch `Trous` of two points on its top face.
fn plate_with_points() -> DocumentHost {
    let mut h = plate_host();
    exec(
        &mut h,
        "design.sketch.create",
        json!({"name": "Trous", "face": "Plate/end", "body": "Plate"}),
    );
    for at in [[20.0, 20.0], [40.0, 20.0]] {
        exec(
            &mut h,
            "sketch.draw",
            json!({"sketch": "Trous", "shape": {"point": {"at": at}}}),
        );
    }
    h
}

// R-1555 (FIL-5) — Propriétés du perçage et du filetage : un libellé français pour
// chaque propriété, aucune valeur interne (« custom », « basic »).

/// Rows of the properties panel of `name`.
fn property_rows(doc: &Document, name: &str) -> Vec<gustave_widgets::property_grid::PropRow> {
    use gustave_shell::doc_view::{Selection, property_sections_with};
    let o = doc.by_name(name).expect("object");
    let sel = Selection {
        object: Some(o.id.to_string()),
        entity: None,
    };
    property_sections_with(doc, &sel, &crate::present::PonceletPresenter)
        .into_iter()
        .flat_map(|s| s.rows)
        .collect()
}

#[test]
fn every_hole_and_thread_property_has_a_french_label() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut h = plate_with_points();
    // Perçages lamé et fraisé à cotes libres.
    exec(
        &mut h,
        "design.hole",
        json!({"face": "Plate/end", "positions": [[10, 10]], "hole_type": "counterbore",
               "diameter": "6.6 mm", "cbore_diameter": "11 mm", "cbore_depth": "3 mm",
               "extent": "through_all"}),
    );
    exec(
        &mut h,
        "design.hole",
        json!({"face": "Plate/end", "positions": [[50, 10]], "hole_type": "countersink",
               "diameter": "5.5 mm", "csink_diameter": "10.4 mm", "csink_angle": "90 deg",
               "depth": "6 mm", "drill_point": "118 deg"}),
    );
    // Perçage taraudé personnalisé aux points (limites, nom, entrées, sens).
    exec(
        &mut h,
        "design.thread",
        json!({"points": ["Trous/P0", "Trous/P1"], "target": "Plate", "standard": "custom",
               "major_diameter": "10 mm", "pitch": "1.1 mm", "flank_angle": "55 deg",
               "depth": "0.6 mm", "pitch_min": "9.2 mm", "pitch_max": "9.4 mm",
               "custom_name": "Spécial 10", "starts": 2, "hand": "left",
               "base": "M10x1.5", "hole_prefix": "Perçage"}),
    );
    // Filetages d'arbre : personnalisé modélisé (profil), normalisé avec toutes les
    // options.
    exec(&mut h, "sketch.create", json!({"name": "S"}));
    exec(
        &mut h,
        "sketch.add_circle",
        json!({"sketch": "S", "center": [100, 0], "radius": 6}),
    );
    exec(
        &mut h,
        "design.extrude",
        json!({"name": "Shaft", "profile": "S", "distance": "25 mm", "operation": "new"}),
    );
    let side = side_of(h.doc(), "Shaft");
    exec(
        &mut h,
        "design.thread",
        json!({"face": side, "standard": "custom", "major_diameter": "12 mm",
               "pitch": "1.1 mm", "flank_angle": "55 deg", "taper": "none",
               "custom_name": "Spécial 12", "major_min": "11.8 mm", "major_max": "12 mm",
               "minor_min": "10.4 mm", "minor_max": "10.6 mm", "pitch_min": "11 mm",
               "pitch_max": "11.2 mm", "representation": "modeled", "profile": "basic",
               "chamfer": "0.5 mm", "length": "10 mm", "extent": "length",
               "start_offset": "1 mm", "runout": "1 mm", "reverse": true}),
    );
    exec(&mut h, "sketch.create", json!({"name": "S2"}));
    exec(
        &mut h,
        "sketch.add_circle",
        json!({"sketch": "S2", "center": [140, 0], "radius": 5.5}),
    );
    exec(
        &mut h,
        "design.extrude",
        json!({"name": "Shaft2", "profile": "S2", "distance": "25 mm", "operation": "new"}),
    );
    let side = side_of(h.doc(), "Shaft2");
    exec(
        &mut h,
        "design.thread",
        json!({"face": side, "designation": "M10x1.5", "sizing": true,
               "tolerance_class": "6g", "starts": 2, "representation": "modeled",
               "profile": "print", "clearance": "0.05 mm"}),
    );
    let doc = h.doc().clone();
    let features: Vec<String> = doc
        .objects()
        .filter(|o| o.kind == "design.hole" || o.kind == "design.thread")
        .map(|o| o.name.clone())
        .collect();
    assert_eq!(features.len(), 5, "{features:?}");
    let other = Msg::PropInternalKey.text();
    for f in &features {
        assert!(
            matches!(doc.state(doc.by_name(f).expect("f").id), ObjectState::Ok),
            "{f}: {:?}",
            doc.state(doc.by_name(f).expect("f").id)
        );
        for r in property_rows(&doc, f) {
            assert_ne!(r.label, other, "{f}: key {} has no label", r.key);
            assert_ne!(r.label, Msg::FieldProfile.text(), "{f}: {}", r.key);
            let shown = format!("{:?}", r.value);
            for raw in ["\"custom\"", "\"basic\"", "\"print\"", "\"left\""] {
                assert!(!shown.contains(raw), "{f}: {} = {shown}", r.key);
            }
        }
    }
}

#[allow(dead_code)]
fn unused(app: &App) -> Vec<String> {
    let _ = (draft, settle, open as fn(&mut App, &str), shaft as fn() -> DocumentHost);
    toast_texts(app)
}
