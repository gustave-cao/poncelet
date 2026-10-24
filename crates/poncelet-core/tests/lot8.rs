//! Revue doc 19, lot 8 (cœur, reconstruction) : erreurs isolées (R-801), solveur
//! (R-802, R-803), perçage depuis une esquisse (R-804), noms d'arêtes (R-805), corps
//! en contact (R-806), ajout de références en modification (R-807).

use gustave_api::{ExecOptions, ExecResult, OpError, Session};
use gustave_document::{Document, ObjectState, Value};
use serde_json::{Value as J, json};

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J) -> Result<ExecResult, OpError> {
    poncelet_core::registry().execute(
        s,
        op,
        p,
        ExecOptions {
            dry_run: false,
            confirmed: true,
        },
    )
}

/// Runs an operation that must succeed (errors of the recompute are allowed).
fn run(s: &mut Session, op: &str, p: J) -> J {
    exec(s, op, p.clone())
        .unwrap_or_else(|e| panic!("{op} {p}: {e}"))
        .result
}

fn param(s: &mut Session, name: &str, value: &str) {
    run(
        s,
        "core.parameter.set",
        json!({"name": name, "value": value, "unit": "mm"}),
    );
}

fn state(s: &Session, name: &str) -> ObjectState {
    s.doc.state(s.doc.by_name(name).expect(name).id)
}

fn output(s: &Session, name: &str, key: &str) -> Option<Value> {
    let o = s.doc.by_name(name)?;
    s.doc.outputs(o.id)?.get(key).cloned()
}

fn volume(s: &Session, name: &str) -> f64 {
    output(s, name, "volume")
        .and_then(|v| v.as_quantity())
        .map(|q| q.base_value())
        .unwrap_or_else(|| panic!("{name} has no volume"))
}

/// Plate 60 × 40 × h, profile `Sketch1`, width driven by `w`.
fn block(s: &mut Session) -> Vec<u64> {
    param(s, "h", "20 mm");
    param(s, "w", "60 mm");
    run(s, "sketch.create", json!({"name": "Sketch1"}));
    let r = run(
        s,
        "sketch.rectangle",
        json!({"sketch": "Sketch1", "corner": [0, 0], "width": "w", "height": "40 mm"}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "h"}),
    );
    r["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|l| l.as_u64().expect("id"))
        .collect()
}

fn edges(s: &mut Session, face: &str) -> Vec<String> {
    let r = run(s, "design.edge.list", json!({ "face": face }));
    r["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .map(|e| e["id"].as_str().expect("id").to_string())
        .collect()
}

/// R-801 : a fillet in error no longer blocks the hole and the boss built after it;
/// they are computed without it (`bypassed`) and the mass stays computable.
#[test]
fn a_feature_in_error_only_blocks_what_really_depends_on_it() {
    let mut s = session();
    block(&mut s);
    param(&mut s, "r", "3 mm");
    let top = edges(&mut s, "Extrude1/end");
    run(
        &mut s,
        "design.fillet",
        json!({"edges": [top[0].clone()], "radius": "r"}),
    );
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[30, 20]], "diameter": "8 mm", "depth": "10 mm"}),
    );
    run(&mut s, "sketch.create", json!({"name": "Boss"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Boss", "corner": [100, 0], "width": "10 mm", "height": "10 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Boss", "distance": "5 mm", "operation": "join"}),
    );
    let healthy = volume(&s, "Extrude2");
    let all = run(&mut s, "design.edge.list", json!({}));
    let boss_top: Vec<String> = all["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .filter_map(|e| e["id"].as_str())
        .filter(|e| e.starts_with("Extrude2/in1(Extrude2/end)"))
        .map(str::to_string)
        .collect();
    param(&mut s, "r", "30 mm");
    assert!(matches!(state(&s, "Fillet1"), ObjectState::Error(_)));
    assert_eq!(state(&s, "Hole1"), ObjectState::Ok);
    assert_eq!(state(&s, "Extrude2"), ObjectState::Ok);
    assert_eq!(
        output(&s, "Hole1", "bypassed"),
        Some(Value::List(vec![Value::Text("Fillet1".into())]))
    );
    assert_eq!(output(&s, "Extrude2", "bypassed"), None);
    // Sans le congé, un peu plus de matière qu'avec.
    assert!(volume(&s, "Extrude2") > healthy);
    let mass = run(&mut s, "design.mass_properties", json!({}));
    assert_eq!(mass["bodies"][0]["feature"], "Extrude2");
    // Pointe en erreur : la masse porte sur la dernière version valide.
    param(&mut s, "r2", "1 mm");
    run(
        &mut s,
        "design.fillet",
        json!({"edges": [boss_top[0].clone()], "radius": "r2"}),
    );
    param(&mut s, "r2", "30 mm");
    assert!(matches!(state(&s, "Fillet2"), ObjectState::Error(_)));
    let mass = run(&mut s, "design.mass_properties", json!({}));
    assert_eq!(mass["bodies"][0]["feature"], "Extrude2");
    assert_eq!(mass["bodies"][0]["bypassed"], json!(["Fillet2"]));
    // Réparé : tout revient, sans trace de passage.
    run(&mut s, "core.object.delete", json!({"object": "Fillet2"}));
    param(&mut s, "r", "3 mm");
    assert_eq!(state(&s, "Fillet1"), ObjectState::Ok);
    assert_eq!(output(&s, "Hole1", "bypassed"), None);
    assert_eq!(volume(&s, "Extrude2").to_bits(), healthy.to_bits());
}

/// R-801 : a sketch on a face that still exists is not blocked by a failed fillet of
/// its support body.
#[test]
fn a_sketch_on_a_face_survives_a_failed_feature_of_its_support() {
    let mut s = session();
    let lines = block(&mut s);
    param(&mut s, "r", "3 mm");
    let top = edges(&mut s, "Extrude1/end");
    let target = top
        .iter()
        .find(|e| e.contains(&format!(":{}]", lines[1])))
        .expect("edge")
        .clone();
    run(
        &mut s,
        "design.fillet",
        json!({"edges": [target], "radius": "r"}),
    );
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "OnSide", "face": format!("Extrude1/side[2:{}]", lines[3])}),
    );
    run(
        &mut s,
        "sketch.add_circle",
        json!({"sketch": "OnSide", "center": [0, 0], "radius": 3}),
    );
    param(&mut s, "r", "30 mm");
    assert!(matches!(state(&s, "Fillet1"), ObjectState::Error(_)));
    assert_eq!(state(&s, "OnSide"), ObjectState::Ok);
    assert_eq!(
        output(&s, "OnSide", "bypassed"),
        Some(Value::List(vec![Value::Text("Fillet1".into())]))
    );
}

/// R-801 : a failed feature that starts its body has no earlier version: what is
/// built on it stays blocked.
#[test]
fn a_failed_first_feature_still_blocks_its_body() {
    let mut s = session();
    block(&mut s);
    let top = edges(&mut s, "Extrude1/end");
    run(
        &mut s,
        "design.fillet",
        json!({"edges": [top[0].clone()], "radius": "2 mm"}),
    );
    param(&mut s, "h", "0 mm");
    assert!(matches!(state(&s, "Extrude1"), ObjectState::Error(_)));
    assert!(matches!(state(&s, "Fillet1"), ObjectState::Blocked(_)));
}

/// R-805 : the edges returned by design.fillet / design.chamfer are plain names,
/// usable as a selection again.
#[test]
fn fillet_returns_plain_edge_names() {
    let mut s = session();
    block(&mut s);
    let top = edges(&mut s, "Extrude1/end");
    let r = run(
        &mut s,
        "design.fillet",
        json!({"edges": [top[0].clone()], "radius": "2 mm"}),
    );
    assert_eq!(r["edges"], json!([top[0].clone()]));
    let r = run(
        &mut s,
        "design.chamfer",
        json!({"edges": [top[2].clone()], "distance": "1 mm"}),
    );
    assert_eq!(r["edges"], json!([top[2].clone()]));
}

/// R-807 : one more edge added to an existing fillet (`design.repair` with `add`), in
/// one undo step; a duplicate or a single-reference key is refused.
#[test]
fn a_reference_can_be_added_to_an_existing_fillet() {
    let mut s = session();
    block(&mut s);
    let top = edges(&mut s, "Extrude1/end");
    run(
        &mut s,
        "design.fillet",
        json!({"edges": [top[0].clone()], "radius": "2 mm"}),
    );
    let before = volume(&s, "Fillet1");
    let undo = s.doc.undo_labels().len();
    let r = run(
        &mut s,
        "design.repair",
        json!({"feature": "Fillet1", "add": true, "edge": top[2].clone()}),
    );
    assert_eq!(r["state"], "ok", "{r}");
    assert_eq!(r["references"].as_array().map(Vec::len), Some(2));
    assert_eq!(s.doc.undo_labels().len(), undo + 1);
    assert!(volume(&s, "Fillet1") < before);
    let dup = exec(
        &mut s,
        "design.repair",
        json!({"feature": "Fillet1", "add": true, "edge": top[2].clone()}),
    );
    assert!(dup.is_err());
}

/// R-804 : a hole placed from a sketch made of circles uses their centres by default.
#[test]
fn a_hole_from_a_sketch_of_circles_uses_their_centres() {
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "Holes", "face": "Extrude1/end"}),
    );
    for x in [15.0, 45.0] {
        run(
            &mut s,
            "sketch.add_circle",
            json!({"sketch": "Holes", "center": [x, 20], "radius": 3}),
        );
    }
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "sketch": "Holes", "diameter": "5 mm", "depth": "8 mm"}),
    );
    assert_eq!(state(&s, "Hole1"), ObjectState::Ok);
    let hole = s.doc.by_name("Hole1").expect("hole");
    assert_eq!(
        hole.props.get("sketch_points"),
        Some(&Value::Text("isolated_and_centers".into()))
    );
    // Règle explicite sans point : code dédié (phrase française côté interface).
    let id = hole.id.to_string();
    run(
        &mut s,
        "core.property.set",
        json!({"object": id, "key": "sketch_points", "value": {"text": "isolated"}}),
    );
    match state(&s, "Hole1") {
        ObjectState::Error(f) => {
            assert!(f.is(poncelet_core::codes::HOLE_NO_POINTS), "{f:?}");
            assert_eq!(f.param_str("rule"), Some("isolated"));
        }
        other => panic!("{other:?}"),
    }
}

/// R-806 : two bodies meeting along an edge give a dedicated code, not the kernel's
/// technical report.
#[test]
fn bodies_touching_along_an_edge_get_a_dedicated_code() {
    let mut s = session();
    block(&mut s);
    run(&mut s, "sketch.create", json!({"name": "Corner"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Corner", "corner": [60, 40], "width": "10 mm", "height": "10 mm"}),
    );
    let fault = match exec(
        &mut s,
        "design.extrude",
        json!({"profile": "Corner", "distance": "h", "operation": "join"}),
    ) {
        Err(e) => e.fault().clone(),
        Ok(r) => match state(&s, "Extrude2") {
            ObjectState::Error(f) => f,
            other => panic!("{other:?} {:?}", r.errors),
        },
    };
    assert!(
        fault.is(poncelet_core::codes::KERNEL_BODIES_TOUCHING),
        "{fault:?}"
    );
}

/// R-810 : the impact of a deletion can be asked for one mode only.
#[test]
fn removal_impact_for_one_mode_only() {
    let mut s = session();
    block(&mut s);
    let both = run(
        &mut s,
        "design.remove.impact",
        json!({"feature": "Extrude1"}),
    );
    assert!(both.get("rebuild").is_some() && both.get("cascade").is_some());
    let one = run(
        &mut s,
        "design.remove.impact",
        json!({"feature": "Extrude1", "mode": "cascade"}),
    );
    assert!(one.get("rebuild").is_none(), "{one}");
    assert_eq!(one["cascade"], both["cascade"]);
}
