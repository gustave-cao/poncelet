//! Sketches with their own support (doc 17, E-10) and reusable sketch points (E-15).

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, ObjectState, Value};
use serde_json::{Value as J, json};

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J) -> Result<ExecResult, String> {
    poncelet_core::registry()
        .execute(
            s,
            op,
            p,
            ExecOptions {
                dry_run: false,
                confirmed: true,
            },
        )
        .map_err(|e| e.to_string())
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p).unwrap_or_else(|e| panic!("{op}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn json_out(s: &Session, name: &str, key: &str) -> J {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    match s.doc.outputs(o.id).and_then(|out| out.get(key)) {
        Some(Value::Json(j)) => j.clone(),
        other => panic!("{name}.{key}: {other:?} ({:?})", s.doc.state(o.id)),
    }
}

fn bbox_z(s: &Session, name: &str) -> (f64, f64) {
    let b = json_out(s, name, "bbox");
    (
        b["min"][2].as_f64().expect("z"),
        b["max"][2].as_f64().expect("z"),
    )
}

fn near(v: &J, want: [f64; 3]) -> bool {
    (0..3).all(|i| v[i].as_f64().is_some_and(|x| (x - want[i]).abs() < 1e-9))
}

fn state(s: &Session, name: &str) -> ObjectState {
    s.doc.state(s.doc.by_name(name).expect("object").id)
}

/// Block 60 × 40 × `h` (`h` = 20 mm), `Extrude1`.
fn block(s: &mut Session) {
    run(
        s,
        "core.parameter.set",
        json!({"name": "h", "value": "20 mm", "unit": "mm"}),
    );
    run(s, "sketch.create", json!({"name": "Sketch1"}));
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": "Sketch1", "corner": [0, 0], "width": "60 mm", "height": "40 mm"}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "h"}),
    );
}

fn square(s: &mut Session, sketch: &str, corner: [f64; 2], side: f64) {
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": sketch, "corner": corner, "width": format!("{side} mm"), "height": format!("{side} mm")}),
    );
}

#[test]
fn sketch_on_a_face_follows_the_face() {
    let mut s = session();
    block(&mut s);
    let r = run(
        &mut s,
        "design.sketch.create",
        json!({"name": "Top", "face": "Extrude1/end"}),
    );
    assert_eq!(r["support"]["kind"], "face");
    assert_eq!(r["support"]["support"], "Extrude1/end");
    assert_eq!(r["support"]["body"], "Extrude1");
    assert_eq!(r["support"]["frame"]["origin"], json!([0.0, 0.0, 20.0]));
    assert_eq!(r["support"]["frame"]["normal"], json!([0.0, 0.0, 1.0]));
    assert_eq!(r["support"]["view_direction"], json!([-0.0, -0.0, -1.0]));
    square(&mut s, "Top", [10.0, 10.0], 10.0);
    // The extrusion has no placement of its own: it takes the sketch support.
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Top", "distance": 5, "operation": "join"}),
    );
    assert_eq!(bbox_z(&s, "Extrude2"), (0.0, 25.0));
    // The face moves with the parameter: the sketch and the boss follow.
    run(
        &mut s,
        "core.parameter.set",
        json!({"name": "h", "value": "30 mm", "unit": "mm"}),
    );
    s.doc.recompute(&s.features);
    assert_eq!(bbox_z(&s, "Extrude2"), (0.0, 35.0));
    let q = run(&mut s, "design.sketch.support", json!({"sketch": "Top"}));
    assert_eq!(q["valid"], true);
    assert_eq!(q["frame"]["origin"], json!([0.0, 0.0, 30.0]));
    // Deterministic: same shape key after a full recompute.
    let key = |s: &Session| {
        let o = s.doc.by_name("Extrude2").expect("feature");
        s.doc.outputs(o.id).expect("out")["shape_key"].clone()
    };
    let k1 = key(&s);
    s.doc.mark_all_dirty();
    s.doc.recompute(&s.features);
    assert_eq!(key(&s), k1);
}

#[test]
fn support_query_checks_candidates_without_changing_anything() {
    let mut s = session();
    block(&mut s);
    run(&mut s, "sketch.create", json!({"name": "Disc"}));
    run(
        &mut s,
        "sketch.add_circle",
        json!({"sketch": "Disc", "center": [100, 0], "radius": 5}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Disc", "distance": 10}),
    );
    let n = s.doc.len();
    let xz = run(&mut s, "design.sketch.support", json!({"plane": "XZ"}));
    assert_eq!(xz["valid"], true);
    assert_eq!(xz["frame"]["normal"], json!([0.0, -1.0, 0.0]));
    assert_eq!(xz["view_direction"], json!([-0.0, 1.0, -0.0]));
    let faces = run(&mut s, "design.face.list", json!({"body": "Extrude2"}));
    let curved = faces["faces"]
        .as_array()
        .expect("faces")
        .iter()
        .find(|f| f["id"].as_str().is_some_and(|i| i.contains("side")))
        .expect("side face")["id"]
        .as_str()
        .expect("id")
        .to_string();
    let c = run(&mut s, "design.sketch.support", json!({"face": curved}));
    assert_eq!(c["valid"], false, "{c}");
    assert!(
        c["message"].as_str().expect("msg").contains("not planar"),
        "{c}"
    );
    let missing = run(
        &mut s,
        "design.sketch.support",
        json!({"face": "Extrude9/end"}),
    );
    assert_eq!(missing["valid"], false);
    let top = run(
        &mut s,
        "design.sketch.support",
        json!({"face": "Extrude1/end", "plane_offset": "2 mm"}),
    );
    assert_eq!(top["frame"]["origin"], json!([0.0, 0.0, 22.0]));
    assert_eq!(s.doc.len(), n, "nothing created");
    // A curved face cannot hold a new sketch either.
    assert!(exec(&mut s, "design.sketch.create", json!({"face": curved})).is_err());
    assert_eq!(s.doc.len(), n);
}

#[test]
fn lost_face_needs_repair_with_candidates_and_place_moves_the_sketch() {
    let mut s = session();
    block(&mut s);
    run(&mut s, "sketch.create", json!({"name": "Boss"}));
    square(&mut s, "Boss", [5.0, 5.0], 20.0);
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Boss", "face": "Extrude1/end", "distance": 5, "operation": "join"}),
    );
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "OnBoss", "face": "Extrude2/end"}),
    );
    square(&mut s, "OnBoss", [8.0, 8.0], 4.0);
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "OnBoss", "distance": 3, "operation": "join"}),
    );
    assert_eq!(bbox_z(&s, "Extrude3"), (0.0, 28.0));
    // Disabling the boss: its face disappears, the sketch needs repair.
    exec(
        &mut s,
        "core.object.suppress",
        json!({"object": "Extrude2", "suppressed": true}),
    )
    .expect("suppress");
    s.doc.recompute(&s.features);
    match state(&s, "OnBoss") {
        ObjectState::Error(m) => assert!(m.is(poncelet_core::codes::NEEDS_REPAIR), "{m}"),
        other => panic!("{other:?}"),
    }
    let list = exec(&mut s, "design.repair.list", json!({"feature": "OnBoss"}))
        .expect("list")
        .result;
    assert_eq!(list["features"][0]["state"], "needs repair", "{list}");
    let cands = &list["features"][0]["lost"][0]["candidates"];
    assert!(cands.as_array().is_some_and(|c| !c.is_empty()), "{list}");
    // Move the sketch onto the block's top face instead.
    let r = run(
        &mut s,
        "design.sketch.place",
        json!({"sketch": "OnBoss", "face": "Extrude1/end"}),
    );
    assert_eq!(r["support"]["valid"], true, "{r}");
    s.doc.recompute(&s.features);
    assert_eq!(bbox_z(&s, "Extrude3"), (0.0, 23.0));
    // One undo step back to the lost face.
    s.doc.undo().expect("undo");
    s.doc.recompute(&s.features);
    assert!(matches!(state(&s, "OnBoss"), ObjectState::Error(_)));
}

#[test]
fn disabled_feature_is_transparent_in_its_body_chain() {
    let mut s = session();
    block(&mut s);
    run(&mut s, "sketch.create", json!({"name": "Pocket"}));
    square(&mut s, "Pocket", [5.0, 5.0], 10.0);
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Pocket", "face": "Extrude1/end", "distance": 5, "direction": "reverse", "operation": "cut"}),
    );
    let faces = run(&mut s, "design.face.list", json!({}));
    let bottom = faces["faces"]
        .as_array()
        .expect("faces")
        .iter()
        .find(|f| f["normal"][2].as_f64().is_some_and(|z| z < -0.99))
        .expect("bottom")["id"]
        .clone();
    run(
        &mut s,
        "design.chamfer",
        json!({"faces": [bottom], "distance": 1}),
    );
    run(
        &mut s,
        "core.object.suppress",
        json!({"object": "Extrude2", "suppressed": true}),
    );
    s.doc.recompute(&s.features);
    // The chamfer builds on the block (the pocket is skipped).
    assert_eq!(state(&s, "Chamfer1"), ObjectState::Ok);
    let v = |s: &Session| {
        let o = s.doc.by_name("Chamfer1").expect("chamfer");
        s.doc.outputs(o.id).expect("out")["volume"]
            .as_quantity()
            .expect("volume")
            .base_value()
    };
    let without = v(&s);
    run(
        &mut s,
        "core.object.suppress",
        json!({"object": "Extrude2", "suppressed": false}),
    );
    s.doc.recompute(&s.features);
    assert!(
        (without - v(&s) - 500.0).abs() < 1e-6,
        "{without} {}",
        v(&s)
    );
}

#[test]
fn sketch_points_are_references_for_holes_and_construction_points() {
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "core.parameter.set",
        json!({"name": "px", "value": "30 mm", "unit": "mm"}),
    );
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "Holes", "face": "Extrude1/end"}),
    );
    let a = run(
        &mut s,
        "sketch.add_point",
        json!({"sketch": "Holes", "x": 10, "y": 10, "fixed": true}),
    )["entity"]
        .as_u64()
        .expect("id");
    let b = run(
        &mut s,
        "sketch.add_point",
        json!({"sketch": "Holes", "x": 25, "y": 10}),
    )["entity"]
        .as_u64()
        .expect("id");
    run(
        &mut s,
        "sketch.add_constraint",
        json!({"sketch": "Holes", "constraint": {"HorizontalDistance": {"a": a, "b": b, "value": 0}}, "value": "px"}),
    );
    run(
        &mut s,
        "sketch.add_constraint",
        json!({"sketch": "Holes", "constraint": {"VerticalDistance": {"a": a, "b": b, "value": 0}}, "value": "0 mm"}),
    );
    run(
        &mut s,
        "sketch.add_circle",
        json!({"sketch": "Holes", "center": [50, 30], "radius": 3, "construction": true}),
    );
    let pts = run(&mut s, "design.sketch.points", json!({"sketch": "Holes"}));
    let list = pts["points"].as_array().expect("points");
    assert_eq!(list.len(), 3, "{pts}");
    assert_eq!(list[0]["name"], format!("Holes/P{a}"));
    assert_eq!(list[0]["roles"], json!(["isolated"]));
    assert_eq!(list[1]["position"], json!([40.0, 10.0, 20.0]));
    assert_eq!(list[2]["roles"], json!(["center"]));
    assert_eq!(list[2]["construction"], true);
    // One by one.
    let r = run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "points": [format!("Holes/P{b}")], "size": "M5", "extent": "through_all"}),
    );
    assert_eq!(r["name"], "Hole1");
    assert!(near(
        &json_out(&s, "Hole1", "hole_axes")[0]["origin"],
        [40.0, 10.0, 20.0]
    ));
    // Every isolated point, then the centres (default: both, review R-804).
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "sketch": "Holes", "sketch_points": "isolated", "size": "M3", "depth": 5}),
    );
    assert_eq!(
        json_out(&s, "Hole2", "hole_axes").as_array().map(Vec::len),
        Some(2)
    );
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "sketch": "Holes", "sketch_points": "centers", "size": "M3", "depth": 5}),
    );
    assert!(near(
        &json_out(&s, "Hole3", "hole_axes")[0]["origin"],
        [50.0, 30.0, 20.0]
    ));
    // A construction point on a sketch point.
    run(
        &mut s,
        "design.point",
        json!({"name": "Pin", "sketch_point": format!("Holes/P{b}")}),
    );
    assert!(near(&json_out(&s, "Pin", "position"), [40.0, 10.0, 20.0]));
    // The sketch changes: holes and point follow.
    run(
        &mut s,
        "core.parameter.set",
        json!({"name": "px", "value": "20 mm", "unit": "mm"}),
    );
    s.doc.recompute(&s.features);
    assert!(near(
        &json_out(&s, "Hole1", "hole_axes")[0]["origin"],
        [30.0, 10.0, 20.0]
    ));
    assert!(near(&json_out(&s, "Pin", "position"), [30.0, 10.0, 20.0]));
    // Placing the sketch again on the top face: the face is taken on a body version
    // that does not use the sketch (the holes made from it would be a cycle).
    let r = run(
        &mut s,
        "design.sketch.place",
        json!({"sketch": "Holes", "face": "Extrude1/end"}),
    );
    assert_eq!(r["support"]["valid"], true, "{r}");
    assert_eq!(r["support"]["body"], "Extrude1", "{r}");
    // Wrong references are refused.
    assert!(
        exec(
            &mut s,
            "design.hole",
            json!({"face": "Extrude1/end", "points": ["Holes/P1", "Other/P2"], "size": "M3", "depth": 5}),
        )
        .is_err()
    );
    assert!(
        exec(
            &mut s,
            "design.hole",
            json!({"face": "Extrude1/end", "sketch": "Holes", "sketch_points": "corners", "size": "M3", "depth": 5}),
        )
        .is_err()
    );
}
