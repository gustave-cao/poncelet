//! Integrity checks (review doc 19, lot 0): wrong geometry must never be reported as a
//! valid result. Each test reproduces a finding of the review (R-xxx).

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Fault, ObjectState, Value};
use poncelet_core::codes;
use serde_json::{Value as J, json};

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J) -> Result<ExecResult, gustave_api::OpError> {
    poncelet_core::registry().execute(s, op, p, ExecOptions::default())
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p.clone()).unwrap_or_else(|e| panic!("{op} {p}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

/// Runs an operation whose recompute may leave objects in error.
fn run_any(s: &mut Session, op: &str, p: J) -> ExecResult {
    exec(s, op, p.clone()).unwrap_or_else(|e| panic!("{op} {p}: {e}"))
}

fn state(s: &Session, name: &str) -> ObjectState {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc.state(o.id).clone()
}

fn error_of(s: &Session, name: &str) -> Fault {
    match state(s, name) {
        ObjectState::Error(m) => m,
        other => panic!("{name} should be in error, got {other:?}"),
    }
}

fn num(s: &Session, name: &str, key: &str) -> f64 {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc
        .outputs(o.id)
        .and_then(|out| out.get(key))
        .and_then(Value::as_quantity)
        .map(|q| q.base_value())
        .unwrap_or_else(|| panic!("{name}.{key} ({:?})", s.doc.state(o.id)))
}

fn param(s: &mut Session, name: &str, value: &str) {
    run(
        s,
        "core.parameter.set",
        json!({"name": name, "value": value, "unit": "mm"}),
    );
}

fn rect(s: &mut Session, sketch: &str, corner: [f64; 2], w: &str, h: &str) -> Vec<u64> {
    if s.doc.by_name(sketch).is_none() {
        run(s, "sketch.create", json!({"name": sketch}));
    }
    let r = run(
        s,
        "sketch.rectangle",
        json!({"sketch": sketch, "corner": corner, "width": w, "height": h}),
    );
    r["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|l| l.as_u64().expect("id"))
        .collect()
}

/// Block `w × 40 × h` (parameters `w` = 60 mm, `h` = 20 mm), sketch `Sketch1`,
/// extrusion `Extrude1`. Returns the rectangle line ids.
fn block(s: &mut Session) -> Vec<u64> {
    param(s, "h", "20 mm");
    param(s, "w", "60 mm");
    let l = rect(s, "Sketch1", [0.0, 0.0], "w", "40 mm");
    run(
        s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "h"}),
    );
    l
}

fn edges(s: &mut Session, face: Option<&str>) -> Vec<String> {
    let p = match face {
        Some(f) => json!({ "face": f }),
        None => json!({}),
    };
    let r = run(s, "design.edge.list", p);
    r["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .map(|e| e["id"].as_str().expect("id").to_string())
        .collect()
}

// R-004 — contours qui se chevauchent.
#[test]
fn overlapping_contours_are_refused() {
    let mut s = session();
    rect(&mut s, "S", [0.0, 0.0], "40 mm", "40 mm");
    rect(&mut s, "S", [20.0, 20.0], "40 mm", "40 mm");
    let check = run(&mut s, "design.profile.check", json!({"sketch": "S"}));
    assert_eq!(check["ok"], false, "{check}");
    let issues = check["issues"].as_array().expect("issues");
    assert!(
        issues.iter().any(|i| i["code"] == codes::PROFILE_CROSSING),
        "{check}"
    );
    run_any(
        &mut s,
        "design.extrude",
        json!({"profile": "S", "distance": "10 mm"}),
    );
    let m = error_of(&s, "Extrude1");
    assert!(m.is(codes::PROFILE_INVALID_REGION), "{m}");
    assert!(
        m.params["issues"]
            .as_array()
            .expect("issues")
            .iter()
            .any(|i| i["code"] == codes::PROFILE_CROSSING),
        "{m:?}"
    );
    // Disjoint and nested contours are still accepted.
    let mut s = session();
    rect(&mut s, "S", [0.0, 0.0], "10 mm", "10 mm");
    rect(&mut s, "S", [20.0, 0.0], "10 mm", "10 mm");
    rect(&mut s, "S", [40.0, 0.0], "40 mm", "40 mm");
    rect(&mut s, "S", [50.0, 10.0], "20 mm", "20 mm");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "S", "distance": "10 mm"}),
    );
    let v = num(&s, "Extrude1", "volume");
    assert!(
        (v - (100.0 + 100.0 + 1600.0 - 400.0) * 10.0).abs() < 1e-6,
        "{v}"
    );
}

// R-005 — renommer une fonction ne casse pas les références aval.
#[test]
fn renaming_a_feature_keeps_downstream_references() {
    for (pn, pv) in [("w", "200 mm"), ("h", "60 mm"), ("w", "20 mm")] {
        let mut s = session();
        block(&mut s);
        let top = edges(&mut s, Some("Extrude1/end"));
        run(
            &mut s,
            "design.fillet",
            json!({"edges": [top[0].clone()], "radius": "3 mm"}),
        );
        run(
            &mut s,
            "design.sketch.create",
            json!({"name": "Top", "face": "Extrude1/end"}),
        );
        run(
            &mut s,
            "core.object.rename",
            json!({"object": "Extrude1", "name": "Plaque"}),
        );
        let fillet = s.doc.by_name("Fillet1").expect("fillet");
        let stored = fillet.props.get("edges").expect("edges").clone();
        let text = format!("{stored:?}");
        assert!(
            text.contains("Plaque/end") && !text.contains("Extrude1/"),
            "{text}"
        );
        param(&mut s, pn, pv);
        assert_eq!(state(&s, "Fillet1"), ObjectState::Ok, "{pn}={pv}");
        assert_eq!(state(&s, "Top"), ObjectState::Ok, "{pn}={pv}");
        // One undo step restores the old name and the old references.
        s.doc.undo().expect("undo param");
        s.doc.undo().expect("undo rename");
        assert!(s.doc.by_name("Extrude1").is_some());
        let fillet = s.doc.by_name("Fillet1").expect("fillet");
        let text = format!("{:?}", fillet.props.get("edges"));
        assert!(text.contains("Extrude1/end"), "{text}");
    }
}

// R-005 — une référence perdue dont un seul candidat est exactement à sa place (0 mm,
// même direction) est reprise sans réparation manuelle.
#[test]
fn unique_exact_candidate_is_taken_automatically() {
    let mut s = session();
    block(&mut s);
    let top = edges(&mut s, Some("Extrude1/end"));
    run(
        &mut s,
        "design.fillet",
        json!({"edges": [top[0].clone()], "radius": "3 mm"}),
    );
    // Name that no longer exists (e.g. written by an older version), same signature.
    let id = s.doc.by_name("Fillet1").expect("fillet").id;
    let Some(Value::Json(mut sel)) = s.doc.get(id).and_then(|o| o.props.get("edges").cloned())
    else {
        panic!("edges")
    };
    let stored = sel[0]["id"]
        .as_str()
        .expect("id")
        .replace("Extrude1", "Gone");
    sel[0]["id"] = json!(stored);
    s.doc
        .transact("edit", "test", |t| {
            t.set(id, "edges", Some(Value::Json(sel)))
        })
        .expect("set");
    param(&mut s, "w", "200 mm");
    assert_eq!(state(&s, "Fillet1"), ObjectState::Ok);
}

// R-007 — congé trop grand : erreur, pas de géométrie fausse.
#[test]
fn oversized_fillet_is_an_error() {
    let mut s = session();
    rect(&mut s, "Sketch1", [0.0, 0.0], "80 mm", "40 mm");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "10 mm"}),
    );
    let vertical: Vec<String> = edges(&mut s, None)
        .into_iter()
        .filter(|e| !e.contains("/end") && !e.contains("/start"))
        .collect();
    assert_eq!(vertical.len(), 4, "{vertical:?}");
    run(
        &mut s,
        "design.fillet",
        json!({"edges": vertical, "radius": "5 mm"}),
    );
    assert_eq!(state(&s, "Fillet1"), ObjectState::Ok);
    for r in ["30 mm", "20.5 mm"] {
        run_any(
            &mut s,
            "core.property.set",
            json!({"object": "Fillet1", "key": "radius", "value": r}),
        );
        let m = error_of(&s, "Fillet1");
        assert!(m.message.contains("radius"), "{r}: {m}");
    }
    run_any(
        &mut s,
        "core.property.set",
        json!({"object": "Fillet1", "key": "radius", "value": "-2 mm"}),
    );
    let m = error_of(&s, "Fillet1");
    assert!(m.is(codes::NOT_POSITIVE), "{m}");
    assert_eq!(m.param_str("key"), Some("radius"), "{m}");
    run(
        &mut s,
        "core.property.set",
        json!({"object": "Fillet1", "key": "radius", "value": "19 mm"}),
    );
    assert_eq!(state(&s, "Fillet1"), ObjectState::Ok);
}

// R-008 — enlèvement depuis une face : vers la matière ; sans effet : erreur.
#[test]
fn cut_from_a_face_goes_into_the_material_and_no_op_cuts_are_errors() {
    let mut s = session();
    block(&mut s);
    let before = num(&s, "Extrude1", "volume");
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "N", "face": "Extrude1/end"}),
    );
    rect(&mut s, "N", [10.0, 10.0], "10 mm", "10 mm");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "N", "distance": "5 mm", "operation": "cut"}),
    );
    let after = num(&s, "Extrude2", "volume");
    assert!((before - after - 500.0).abs() < 1e-6, "{before} → {after}");
    // Explicit direction away from the material: nothing removed → error.
    run_any(
        &mut s,
        "core.property.set",
        json!({"object": "Extrude2", "key": "direction", "value": "normal"}),
    );
    let m = error_of(&s, "Extrude2");
    assert!(m.is(codes::NO_EFFECT), "{m}");
    // Hole outside the face: error.
    let mut s = session();
    block(&mut s);
    let r = exec(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[70, 20]], "diameter": "8 mm", "depth": "10 mm"}),
    );
    let m = match r {
        Err(e) => e.fault(),
        Ok(_) => error_of(&s, "Hole1"),
    };
    assert!(m.is(codes::NO_EFFECT), "{m}");
}

// R-010 — un nombre sans unité dans un champ d'angle est en degrés.
#[test]
fn plain_numbers_in_angle_properties_are_degrees() {
    let mut s = session();
    run(&mut s, "sketch.create", json!({"name": "R"}));
    rect(&mut s, "R", [10.0, 0.0], "10 mm", "20 mm");
    run(
        &mut s,
        "design.revolve",
        json!({"profile": "R", "axis": "Y", "angle": "90"}),
    );
    let quarter = num(&s, "Revolve1", "volume");
    run(
        &mut s,
        "core.property.set",
        json!({"object": "Revolve1", "key": "angle", "value": "= 180 / 2"}),
    );
    assert_eq!(state(&s, "Revolve1"), ObjectState::Ok);
    assert!((num(&s, "Revolve1", "volume") - quarter).abs() < 1e-6);
    run(
        &mut s,
        "core.property.set",
        json!({"object": "Revolve1", "key": "angle", "value": "90 deg"}),
    );
    assert!((num(&s, "Revolve1", "volume") - quarter).abs() < 1e-6);
}

// R-014 — le repère d'une esquisse sur face ne pivote pas.
#[test]
fn face_sketch_frame_does_not_jump() {
    let mut s = session();
    let lines = block(&mut s);
    run(
        &mut s,
        "core.parameter.set",
        json!({"name": "a", "value": "30 deg", "unit": "deg"}),
    );
    let edge = format!("Extrude1/end & Extrude1/side[2:{}]", lines[1]);
    run(
        &mut s,
        "design.chamfer",
        json!({"edges": [edge], "distance": "5 mm", "angle": "a",
               "reference_face": format!("Extrude1/side[2:{}]", lines[1])}),
    );
    let faces = run(&mut s, "design.face.list", json!({"feature": "Chamfer1"}));
    let cf = faces["faces"]
        .as_array()
        .expect("faces")
        .iter()
        .map(|f| f["id"].as_str().expect("id").to_string())
        .find(|f| f.contains("chamfer["))
        .expect("chamfer face");
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "K", "face": cf}),
    );
    let mut prev: Option<[f64; 3]> = None;
    for a in ["30 deg", "10 deg", "8.5 deg", "8 deg", "7.5 deg", "5 deg"] {
        run(
            &mut s,
            "core.parameter.set",
            json!({"name": "a", "value": a, "unit": "deg"}),
        );
        let q = run(&mut s, "design.sketch.support", json!({"sketch": "K"}));
        let x = &q["frame"]["x"];
        let x = [
            x[0].as_f64().expect("x"),
            x[1].as_f64().expect("y"),
            x[2].as_f64().expect("z"),
        ];
        if let Some(p) = prev {
            let dot = p[0] * x[0] + p[1] * x[1] + p[2] * x[2];
            assert!(dot > 0.9, "a = {a}: x axis jumped from {p:?} to {x:?}");
        }
        prev = Some(x);
    }
}
