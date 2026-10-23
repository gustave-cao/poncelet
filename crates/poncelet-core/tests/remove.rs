//! Deletion with rebuild (doc 17, E-50): `design.remove`, `design.remove.impact`.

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

fn state(s: &Session, name: &str) -> ObjectState {
    s.doc.state(s.doc.by_name(name).expect("object").id)
}

fn volume(s: &Session, name: &str) -> f64 {
    let o = s.doc.by_name(name).expect("object");
    s.doc.outputs(o.id).expect("outputs")["volume"]
        .as_quantity()
        .expect("volume")
        .base_value()
}

fn json_out(s: &Session, name: &str, key: &str) -> J {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    match s.doc.outputs(o.id).and_then(|out| out.get(key)) {
        Some(Value::Json(j)) => j.clone(),
        other => panic!("{name}.{key}: {other:?} ({:?})", s.doc.state(o.id)),
    }
}

fn impact<'a>(r: &'a J, name: &str) -> &'a J {
    r["impacts"]
        .as_array()
        .expect("impacts")
        .iter()
        .find(|i| i["name"] == name)
        .unwrap_or_else(|| panic!("no impact for {name}: {r}"))
}

fn suppressed(s: &Session, name: &str) -> bool {
    s.doc.by_name(name).expect("object").suppressed
}

/// Block 60 × 40 × 20 mm (`Extrude1`).
fn block(s: &mut Session) {
    run(s, "sketch.create", json!({"name": "Sketch1"}));
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": "Sketch1", "corner": [0, 0], "width": "60 mm", "height": "40 mm"}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": 20}),
    );
}

/// Block, then a 20 mm square boss on its top face (`Extrude2`).
fn block_and_boss(s: &mut Session) {
    block(s);
    run(s, "sketch.create", json!({"name": "Boss"}));
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": "Boss", "corner": [5, 5], "width": "20 mm", "height": "20 mm"}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "Boss", "face": "Extrude1/end", "distance": 5, "operation": "join"}),
    );
}

#[test]
fn deleting_sketch_entities_keeps_the_closed_contours() {
    let mut s = session();
    run(&mut s, "sketch.create", json!({"name": "Plate"}));
    let rect = run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Plate", "corner": [0, 0], "width": "60 mm", "height": "40 mm"}),
    );
    let circle = run(
        &mut s,
        "sketch.add_circle",
        json!({"sketch": "Plate", "center": [30, 20], "radius": 5}),
    )["entity"]
        .as_u64()
        .expect("circle");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Plate", "distance": 10}),
    );
    let full = 60.0 * 40.0 * 10.0;
    assert!(volume(&s, "Extrude1") < full - 700.0);

    // Removing the circle: the plate is rebuilt without its hole.
    let r = run(
        &mut s,
        "design.remove",
        json!({"sketch": "Plate", "entities": [format!("E{circle}")]}),
    );
    assert!(r["removed"].as_array().is_some_and(Vec::is_empty), "{r}");
    assert_eq!(impact(&r, "Extrude1")["outcome"], "rebuilt", "{r}");
    assert!((volume(&s, "Extrude1") - full).abs() < 1e-6);
    s.doc.undo().expect("undo");
    s.doc.recompute(&s.features);
    assert!(volume(&s, "Extrude1") < full - 700.0);

    // Removing one side of the rectangle: the circle is the only closed contour left.
    let side = rect["lines"][0].as_u64().expect("line");
    let r = run(
        &mut s,
        "design.remove",
        json!({"sketch": "Plate", "entities": [side]}),
    );
    let e = impact(&r, "Extrude1");
    assert_eq!(e["outcome"], "references_dropped", "{r}");
    assert!(
        e["detail"]
            .as_str()
            .expect("detail")
            .contains("closed contours")
    );
    assert_eq!(state(&s, "Extrude1"), ObjectState::Ok);
    let disc = std::f64::consts::PI * 25.0 * 10.0;
    assert!(
        (volume(&s, "Extrude1") - disc).abs() / disc < 0.01,
        "{}",
        volume(&s, "Extrude1")
    );
    // The end points of the removed line, used by nothing else, are gone too.
    // (a rectangle side has its own end points, held by coincidences).
    assert!(
        r["entities"].as_array().is_some_and(|v| v.len() == 3),
        "{r}"
    );

    // Removing the circle as well: nothing closed is left, the extrusion is disabled.
    let r = run(
        &mut s,
        "design.remove",
        json!({"sketch": "Plate", "entities": [circle]}),
    );
    assert_eq!(impact(&r, "Extrude1")["outcome"], "disabled", "{r}");
    assert!(suppressed(&s, "Extrude1"));
    assert_eq!(r["disabled"], 1);
}

#[test]
fn fillet_keeps_the_edges_that_still_resolve() {
    let mut s = session();
    block_and_boss(&mut s);
    let edges = run(&mut s, "design.edge.list", json!({}));
    let list = edges["edges"].as_array().expect("edges");
    let pick = |pred: &dyn Fn(&str) -> bool| -> String {
        list.iter()
            .map(|e| e["id"].as_str().expect("id").to_string())
            .find(|id| pred(id))
            .unwrap_or_else(|| panic!("{edges}"))
    };
    let block_edge = pick(&|id: &str| id.contains("in0(Extrude1/start)"));
    let boss_edge = pick(&|id: &str| id.contains("in1(Extrude2/end)"));
    run(
        &mut s,
        "design.fillet",
        json!({"edges": [block_edge, boss_edge], "radius": 1}),
    );
    let r = run(&mut s, "design.remove", json!({"feature": "Extrude2"}));
    assert_eq!(r["removed"], json!(["Extrude2"]), "{r}");
    let f = impact(&r, "Fillet1");
    assert_eq!(f["outcome"], "references_dropped", "{r}");
    assert_eq!(state(&s, "Fillet1"), ObjectState::Ok);
    assert!(!suppressed(&s, "Fillet1"));
    let o = s.doc.by_name("Fillet1").expect("fillet");
    match o.props.get("edges") {
        Some(Value::Json(j)) => assert_eq!(j.as_array().map(Vec::len), Some(1)),
        other => panic!("{other:?}"),
    }
    // The sketch of the boss stays (nothing uses it any more).
    assert!(s.doc.by_name("Boss").is_some());
    // One undo step.
    s.doc.undo().expect("undo");
    s.doc.recompute(&s.features);
    assert!(s.doc.by_name("Extrude2").is_some());
    assert_eq!(state(&s, "Fillet1"), ObjectState::Ok);
}

#[test]
fn deleting_the_first_feature_promotes_the_next_and_freezes_expressions() {
    let mut s = session();
    block(&mut s);
    run(&mut s, "sketch.create", json!({"name": "Top"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Top", "corner": [0, 0], "width": "10 mm", "height": "10 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Top", "plane": "XY", "plane_offset": 20, "distance": "Extrude1.distance / 4", "operation": "join"}),
    );
    let r = run(&mut s, "design.remove", json!({"feature": "Extrude1"}));
    let e = impact(&r, "Extrude2");
    assert_eq!(e["outcome"], "reconnected", "{r}");
    assert!(e["detail"].as_str().expect("d").contains("own body"), "{r}");
    assert!(e["detail"].as_str().expect("d").contains("Extrude1"), "{r}");
    assert_eq!(state(&s, "Extrude2"), ObjectState::Ok);
    let o = s.doc.by_name("Extrude2").expect("boss");
    assert_eq!(o.props.get("operation"), Some(&Value::Text("new".into())));
    match o.props.get("distance") {
        Some(Value::Expr(src)) => assert!(!src.contains("Extrude1"), "{src}"),
        other => panic!("{other:?}"),
    }
    assert!((volume(&s, "Extrude2") - 500.0).abs() < 1e-6);
}

#[test]
fn holes_lose_only_the_deleted_points() {
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "Holes", "face": "Extrude1/end"}),
    );
    let mut ids = Vec::new();
    for x in [10, 30, 50] {
        ids.push(
            run(
                &mut s,
                "sketch.add_point",
                json!({"sketch": "Holes", "x": x, "y": 20, "fixed": true}),
            )["entity"]
                .as_u64()
                .expect("id"),
        );
    }
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "sketch": "Holes", "size": "M3", "depth": 5}),
    );
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "points": [format!("Holes/P{}", ids[0]), format!("Holes/P{}", ids[1])], "size": "M4", "depth": 5}),
    );
    run(
        &mut s,
        "design.point",
        json!({"name": "Pin", "sketch_point": format!("Holes/P{}", ids[2])}),
    );
    let axes = |s: &Session, n: &str| json_out(s, n, "hole_axes").as_array().map(Vec::len);
    assert_eq!(axes(&s, "Hole1"), Some(3));
    assert_eq!(axes(&s, "Hole2"), Some(2));

    let r = run(
        &mut s,
        "design.remove",
        json!({"sketch": "Holes", "entities": [format!("P{}", ids[0])]}),
    );
    assert_eq!(impact(&r, "Hole1")["outcome"], "references_dropped", "{r}");
    assert_eq!(impact(&r, "Hole2")["outcome"], "references_dropped", "{r}");
    assert_eq!(axes(&s, "Hole1"), Some(2));
    assert_eq!(axes(&s, "Hole2"), Some(1));
    assert_eq!(state(&s, "Pin"), ObjectState::Ok);

    let r = run(
        &mut s,
        "design.remove",
        json!({"sketch": "Holes", "entities": [ids[2]]}),
    );
    assert_eq!(impact(&r, "Pin")["outcome"], "disabled", "{r}");
    assert!(suppressed(&s, "Pin"));
    assert_eq!(axes(&s, "Hole1"), Some(1));
    assert_eq!(axes(&s, "Hole2"), Some(1));
}

#[test]
fn impact_changes_nothing_and_cascade_deletes_the_dependants() {
    let build = || {
        let mut s = session();
        block(&mut s);
        run(
            &mut s,
            "design.plane",
            json!({"name": "High", "base": "XY", "distance": 20}),
        );
        run(
            &mut s,
            "design.sketch.create",
            json!({"name": "Up", "plane": "High"}),
        );
        run(
            &mut s,
            "sketch.rectangle",
            json!({"sketch": "Up", "corner": [0, 0], "width": "10 mm", "height": "10 mm"}),
        );
        run(
            &mut s,
            "design.extrude",
            json!({"profile": "Up", "distance": 5, "operation": "join"}),
        );
        let edges = run(&mut s, "design.edge.list", json!({}));
        let bottom = edges["edges"]
            .as_array()
            .expect("edges")
            .iter()
            .map(|e| e["id"].as_str().expect("id").to_string())
            .find(|id| id.contains("in0(Extrude1/start)"))
            .unwrap_or_else(|| panic!("{edges}"));
        run(
            &mut s,
            "design.chamfer",
            json!({"edges": [bottom], "distance": 1}),
        );
        s
    };
    let mut s = build();
    let n = s.doc.len();
    let undo = s.doc.undo_labels().len();
    let q = run(&mut s, "design.remove.impact", json!({"feature": "High"}));
    assert_eq!(s.doc.len(), n, "the impact query changes nothing");
    assert_eq!(s.doc.undo_labels().len(), undo);
    assert_eq!(impact(&q["rebuild"], "Up")["outcome"], "disabled", "{q}");
    assert_eq!(
        impact(&q["rebuild"], "Extrude2")["outcome"],
        "disabled",
        "{q}"
    );
    assert_eq!(
        impact(&q["rebuild"], "Chamfer1")["outcome"],
        "rebuilt",
        "{q}"
    );
    assert_eq!(
        q["cascade"]["removed"],
        json!(["High", "Up", "Extrude2"]),
        "{q}"
    );
    assert_eq!(
        impact(&q["cascade"], "Chamfer1")["outcome"],
        "reconnected",
        "{q}"
    );
    assert!(
        q["rebuild"]["summary"]
            .as_str()
            .is_some_and(|t| t.contains("`High`"))
    );
    // Same answer twice (deterministic).
    let q2 = run(&mut s, "design.remove.impact", json!({"feature": "High"}));
    assert_eq!(q, q2);

    let r = run(
        &mut s,
        "design.remove",
        json!({"feature": "High", "mode": "cascade"}),
    );
    assert_eq!(r["removed"], q["cascade"]["removed"]);
    assert_eq!(r["impacts"], q["cascade"]["impacts"]);
    assert!(s.doc.by_name("Up").is_none() && s.doc.by_name("Extrude2").is_none());
    assert_eq!(state(&s, "Chamfer1"), ObjectState::Ok);
    // Object ids differ between documents: compare the geometry, bit for bit.
    let key = |s: &Session| {
        (
            volume(s, "Chamfer1").to_bits(),
            json_out(s, "Chamfer1", "bbox"),
        )
    };
    // Bit for bit: the same deletion on an identical document gives the same result.
    let mut t = build();
    let r2 = run(
        &mut t,
        "design.remove",
        json!({"feature": "High", "mode": "cascade"}),
    );
    assert_eq!(r, r2);
    assert_eq!(key(&s), key(&t));
    // One undo step restores everything.
    s.doc.undo().expect("undo");
    s.doc.recompute(&s.features);
    assert_eq!(s.doc.len(), n);
    assert_eq!(state(&s, "Extrude2"), ObjectState::Ok);

    // Rebuild mode: the sketch and the extrusion are disabled, the chamfer still holds.
    let r = run(&mut s, "design.remove", json!({"feature": "High"}));
    assert_eq!(r["disabled"], 2, "{r}");
    assert!(suppressed(&s, "Up") && suppressed(&s, "Extrude2"));
    assert_eq!(state(&s, "Chamfer1"), ObjectState::Ok);
    let o = s.doc.by_name("Extrude2").expect("extrusion");
    assert!(matches!(
        o.props.get(poncelet_core::DISABLED_REASON),
        Some(Value::Text(t)) if t.contains("Up")
    ));
}

#[test]
fn a_sketch_losing_its_face_is_disabled_until_repaired() {
    let mut s = session();
    block_and_boss(&mut s);
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "OnBoss", "face": "Extrude2/end"}),
    );
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "OnBoss", "corner": [8, 8], "width": "4 mm", "height": "4 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "OnBoss", "distance": 3, "operation": "join"}),
    );
    let r = run(&mut s, "design.remove", json!({"feature": "Extrude2"}));
    let sk = impact(&r, "OnBoss");
    // Nothing else breaks: whatever could not be kept is disabled, the rest is OK.
    for o in s.doc.objects() {
        assert!(
            o.suppressed || matches!(s.doc.state(o.id), ObjectState::Ok),
            "{}: {:?}",
            o.name,
            s.doc.state(o.id)
        );
    }
    if sk["outcome"] == "to_repair" {
        let list = exec(&mut s, "design.repair.list", json!({"feature": "OnBoss"}))
            .expect("list")
            .result;
        assert_eq!(list["features"][0]["state"], "needs repair", "{list}");
        let fix = run(
            &mut s,
            "design.repair",
            json!({"feature": "OnBoss", "key": "face", "reference": 0, "face": "Extrude1/end"}),
        );
        assert_eq!(fix["state"], "ok", "{fix}");
        assert!(!suppressed(&s, "OnBoss"));
        // The extrusion disabled only because it used the sketch comes back with it.
        assert!(!suppressed(&s, "Extrude3"));
        assert_eq!(state(&s, "Extrude3"), ObjectState::Ok);
        assert!(
            s.doc
                .by_name("OnBoss")
                .expect("sketch")
                .props
                .get(poncelet_core::DISABLED_REASON)
                .is_none()
        );
    } else {
        assert_eq!(sk["outcome"], "reconnected", "{r}");
        assert_eq!(state(&s, "OnBoss"), ObjectState::Ok);
    }
}
