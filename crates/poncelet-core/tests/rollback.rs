//! Rollback bar: inserting design features in the middle of the tree, then rolling
//! forward (later features rebuild on top, re-resolve their references or need repair).

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, ObjectState, Value};
use poncelet_core::codes;
use serde_json::{Value as J, json};
use std::f64::consts::PI;

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J) -> Result<ExecResult, String> {
    poncelet_core::registry()
        .execute(s, op, p, ExecOptions::default())
        .map_err(|e| e.to_string())
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p).unwrap_or_else(|e| panic!("{op}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn run_any(s: &mut Session, op: &str, p: J) -> ExecResult {
    exec(s, op, p).unwrap_or_else(|e| panic!("{op}: {e}"))
}

fn names(s: &Session) -> Vec<String> {
    s.doc.objects().map(|o| o.name.clone()).collect()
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

fn target(s: &Session, name: &str) -> String {
    let o = s.doc.by_name(name).expect("feature");
    match o.props.get("target") {
        Some(Value::Ref(id)) => s.doc.get(*id).map(|t| t.name.clone()).unwrap_or_default(),
        other => panic!("{name}.target = {other:?}"),
    }
}

/// Block 60 × 40 × 20 (`Extrude1`) with its top front edge rounded (`Fillet1`, r = 3).
fn plate_with_fillet(s: &mut Session) {
    run(
        s,
        "core.parameter.set",
        json!({"name": "width", "value": "60 mm", "unit": "mm"}),
    );
    run(s, "sketch.create", json!({"name": "Sketch1"}));
    let rect = run(
        s,
        "sketch.rectangle",
        json!({"sketch": "Sketch1", "width": "width", "height": "40 mm"}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "20 mm"}),
    );
    let lines: Vec<u64> = rect["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|l| l.as_u64().expect("id"))
        .collect();
    let tag = *lines.iter().min().expect("tag");
    let front = format!("Extrude1/end & Extrude1/side[{tag}:{}]", lines[0]);
    run(
        s,
        "design.fillet",
        json!({"edges": [front], "radius": "3 mm"}),
    );
}

/// Pocket sketch + cut from the top face (`depth` deep), default target (the tip at the
/// bar).
fn pocket(s: &mut Session, sketch: &str, w: f64, h: f64, corner: [f64; 2], depth: &str) -> J {
    run(s, "sketch.create", json!({"name": sketch}));
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": sketch, "width": format!("{w} mm"), "height": format!("{h} mm"), "corner": corner}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": sketch, "distance": depth, "plane_offset": "20 mm",
               "direction": "reverse", "operation": "cut"}),
    )
}

#[test]
fn feature_inserted_before_a_fillet_rebuilds_under_it() {
    let mut s = session();
    plate_with_fillet(&mut s);
    let full = num(&s, "Fillet1", "volume");
    run(&mut s, "core.rollback.set", json!({"position": "Fillet1"}));
    // At the bar, the body is the plain block.
    let bodies = run(&mut s, "design.body.list", json!({}));
    assert_eq!(bodies[0]["tip"], "Extrude1", "{bodies}");
    let fillet = s.doc.by_name("Fillet1").expect("fillet").id;
    assert!(s.doc.is_rolled_back(fillet));
    assert!(s.doc.outputs(fillet).is_none());

    // Insert a pocket (sketch + cut): placed above the bar, the fillet now builds on it.
    let depth = s.doc.undo_labels().len();
    let r = pocket(&mut s, "Pocket", 20.0, 10.0, [20.0, 15.0], "8 mm");
    assert_eq!(r["name"], "Extrude2");
    assert_eq!(
        names(&s),
        [
            "width", "Sketch1", "Extrude1", "Pocket", "Extrude2", "Fillet1"
        ]
    );
    assert_eq!(target(&s, "Extrude2"), "Extrude1");
    assert_eq!(target(&s, "Fillet1"), "Extrude2", "spliced into the chain");
    assert_eq!(
        s.doc.undo_labels().len(),
        depth + 3,
        "one undo step per operation"
    );
    let pocket_volume = num(&s, "Extrude1", "volume") - num(&s, "Extrude2", "volume");
    assert!(
        (pocket_volume - 20.0 * 10.0 * 8.0).abs() < 1e-6,
        "{pocket_volume}"
    );
    let bodies = run(&mut s, "design.body.list", json!({}));
    assert_eq!(bodies[0]["tip"], "Extrude2", "{bodies}");

    // Roll forward: the fillet re-resolves its edge on the pocketed block.
    run(&mut s, "core.rollback.set", json!({"position": "end"}));
    assert_eq!(s.doc.state(fillet), ObjectState::Ok);
    let v = num(&s, "Fillet1", "volume");
    assert!((full - pocket_volume - v).abs() < 1e-6, "{v}");
    let bodies = run(&mut s, "design.body.list", json!({}));
    assert_eq!(
        bodies[0]["features"],
        json!(["Extrude1", "Extrude2", "Fillet1"]),
        "{bodies}"
    );
    let check = run(&mut s, "design.check", json!({}));
    assert_eq!(check["ok"], true, "{check}");

    // The chain is linear now: the fillet cannot move above the pocket it builds on.
    let e = exec(
        &mut s,
        "core.object.move",
        json!({"object": "Fillet1", "before": "Extrude2"}),
    )
    .expect_err("dependency");
    assert!(e.contains("`Fillet1` depends on `Extrude2`"), "{e}");

    // Undo the roll forward and the cut: the fillet targets the block again.
    s.doc.undo().expect("undo end");
    s.doc.undo().expect("undo cut");
    assert_eq!(target(&s, "Fillet1"), "Extrude1");
    assert!(s.doc.by_name("Extrude2").is_none());
}

#[test]
fn inserted_feature_that_removes_a_reference_puts_later_fillet_in_repair() {
    let mut s = session();
    plate_with_fillet(&mut s);
    // Pocket, fillet of its floor edges (Fillet2), then roll back before Fillet2.
    pocket(&mut s, "Pocket", 20.0, 10.0, [20.0, 15.0], "8 mm");
    let floor = "Extrude2/in1(Extrude2/end)";
    run(
        &mut s,
        "design.fillet",
        json!({"faces": [floor], "radius": 2}),
    );
    assert_eq!(target(&s, "Extrude2"), "Fillet1");
    run(&mut s, "core.rollback.set", json!({"position": "Fillet2"}));
    // Insert a through hole that swallows the pocket floor.
    let r = pocket(&mut s, "Hole", 30.0, 20.0, [15.0, 10.0], "30 mm");
    assert_eq!(r["name"], "Extrude3");
    assert_eq!(target(&s, "Fillet2"), "Extrude3");
    let res = run_any(&mut s, "core.rollback.set", json!({"position": "end"}));
    let err = res
        .errors
        .iter()
        .find(|(o, _)| o == "Fillet2")
        .map(|(_, m)| m.clone())
        .expect("Fillet2 in error");
    assert!(err.is(codes::NEEDS_REPAIR), "{err}");
    let list = run_any(&mut s, "design.repair.list", json!({}));
    assert_eq!(list.result["needs_repair"], 1, "{}", list.result);
    // Undo the roll forward: rolled back again, nothing in repair at the bar.
    s.doc.undo().expect("undo");
    let list = run(&mut s, "design.repair.list", json!({}));
    assert_eq!(list["needs_repair"], 0, "{list}");
    let check = run(&mut s, "design.check", json!({}));
    assert_eq!(check["ok"], true, "{check}");
    let status = run(&mut s, "core.object.get", json!({"object": "Fillet2"}));
    assert_eq!(status["state"], "rolled_back");
}

#[test]
fn rolled_back_features_have_no_shape_and_fillet_area_is_exact_again() {
    let mut s = session();
    plate_with_fillet(&mut s);
    let v0 = num(&s, "Fillet1", "volume");
    let expected = 60.0 * 40.0 * 20.0 - (1.0 - PI / 4.0) * 9.0 * 60.0;
    assert!((v0 - expected).abs() < 0.5 * PI * 3.0 * 60.0 * 0.01, "{v0}");
    run(&mut s, "core.rollback.set", json!({"position": "Fillet1"}));
    let e =
        exec(&mut s, "design.face.list", json!({"feature": "Fillet1"})).expect_err("rolled back");
    assert!(e.contains("rollback bar"), "{e}");
    // Mass properties at the bar: the plain block.
    let m = run(&mut s, "design.mass_properties", json!({}));
    assert_eq!(m["bodies"][0]["feature"], "Extrude1", "{m}");
    assert!((m["bodies"][0]["volume_mm3"].as_f64().expect("v") - 48_000.0).abs() < 1e-6);
    // A parameter changed at the bar drives the later fillet once rolled forward.
    run(
        &mut s,
        "core.parameter.set",
        json!({"name": "width", "value": "80 mm", "unit": "mm"}),
    );
    run(&mut s, "core.rollback.set", json!({"position": "end"}));
    let v = num(&s, "Fillet1", "volume");
    let expected = 80.0 * 40.0 * 20.0 - (1.0 - PI / 4.0) * 9.0 * 80.0;
    assert!((v - expected).abs() < 0.5 * PI * 3.0 * 80.0 * 0.01, "{v}");
}
