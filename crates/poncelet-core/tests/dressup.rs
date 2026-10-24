//! Fillets, chamfers, edge references and the "needs repair" state, end to end.

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, ObjectState, Value};
use serde_json::{Value as J, json};
use std::f64::consts::PI;

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J, dry_run: bool) -> Result<ExecResult, String> {
    poncelet_core::registry()
        .execute(
            s,
            op,
            p,
            ExecOptions {
                dry_run,
                ..ExecOptions::default()
            },
        )
        .map_err(|e| e.to_string())
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p, false).unwrap_or_else(|e| panic!("{op}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

/// Runs an operation whose recompute may leave objects in error.
fn run_any(s: &mut Session, op: &str, p: J) -> J {
    exec(s, op, p, false)
        .unwrap_or_else(|e| panic!("{op}: {e}"))
        .result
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

/// Block `width × 40 × 20` (`Extrude1`, sketch `Sketch1`); returns the line ids
/// (bottom, right, top, left) and the loop tag.
fn block(s: &mut Session) -> (Vec<u64>, u64) {
    param(s, "width", "60 mm");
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
    (lines, tag)
}

fn edge_ids(r: &J) -> Vec<String> {
    r["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .map(|e| e["id"].as_str().expect("id").to_string())
        .collect()
}

#[test]
fn edges_are_listed_with_persistent_names() {
    let mut s = session();
    let (lines, tag) = block(&mut s);
    let all = run(&mut s, "design.edge.list", json!({}));
    assert_eq!(all["edges"].as_array().expect("edges").len(), 12);
    assert_eq!(all["vertices"], 8);
    let top = run(&mut s, "design.edge.list", json!({"face": "Extrude1/end"}));
    let ids = edge_ids(&top);
    assert_eq!(ids.len(), 4);
    let front = format!("Extrude1/end & Extrude1/side[{tag}:{}]", lines[0]);
    assert!(ids.contains(&front), "{ids:?}");
    assert!(top["edges"][0]["convex"].as_bool().expect("convex"));
    // Names do not change with a dimension.
    param(&mut s, "width", "80 mm");
    let again = run(&mut s, "design.edge.list", json!({"face": "Extrude1/end"}));
    assert_eq!(edge_ids(&again), ids);
}

#[test]
fn fillet_and_chamfer_follow_parameters() {
    let mut s = session();
    let (lines, tag) = block(&mut s);
    param(&mut s, "r", "3 mm");
    let front = format!("Extrude1/end & Extrude1/side[{tag}:{}]", lines[0]);
    let r = run(
        &mut s,
        "design.fillet",
        json!({"edges": [front], "radius": "r"}),
    );
    assert_eq!(r["name"], "Fillet1");
    assert_eq!(r["body"], "Extrude1");
    assert_eq!(r["operation"], "fillet");
    assert_eq!(r["created"][0]["kind"], "design.fillet");
    let exact = |w: f64, rad: f64| w * 40.0 * 20.0 - (1.0 - PI / 4.0) * rad * rad * w;
    // Inscribed facets: error below the round's area × kernel tolerance (0.01 mm).
    let bound = |w: f64, rad: f64| 0.5 * PI * rad * w * 0.01;
    let v = num(&s, "Fillet1", "volume");
    assert!((v - exact(60.0, 3.0)).abs() < bound(60.0, 3.0), "{v}");
    // The fillet is now the tip of the body.
    let bodies = run(&mut s, "design.body.list", json!({}));
    assert_eq!(bodies[0]["tip"], "Fillet1", "{bodies}");
    // Parameters drive both the base and the fillet; the reference stays exact.
    param(&mut s, "width", "80 mm");
    param(&mut s, "r", "5 mm");
    let v = num(&s, "Fillet1", "volume");
    assert!((v - exact(80.0, 5.0)).abs() < bound(80.0, 5.0), "{v}");
    let o = s.doc.by_name("Fillet1").expect("fillet");
    let refs = s
        .doc
        .outputs(o.id)
        .and_then(|x| x.get("references"))
        .cloned();
    let Some(Value::Json(refs)) = refs else {
        panic!("references output missing");
    };
    assert_eq!(refs[0]["step"], "exact");
    // Chamfer on the bottom face edges at 2 mm, then one with an angle.
    let r = run(
        &mut s,
        "design.chamfer",
        json!({"faces": ["Extrude1/start"], "distance": 2}),
    );
    assert_eq!(r["edges"].as_array().expect("edges").len(), 4);
    let before = num(&s, "Fillet1", "volume");
    let v = num(&s, "Chamfer1", "volume");
    // Closed loop of four bottom edges with mitred corners: ½d² · perimeter − 8 · ½d² ·
    // d/3 (the bevel's centroid lies d/3 from each face).
    let removed = 0.5 * 4.0 * (2.0 * 80.0 + 2.0 * 40.0) - 4.0 * (8.0 / 3.0);
    assert!(
        (before - v - removed).abs() < 1e-6,
        "{} vs {removed}",
        before - v
    );
    let back = format!("Extrude1/end & Extrude1/side[{tag}:{}]", lines[2]);
    run(
        &mut s,
        "design.chamfer",
        json!({"edges": [back], "distance": "4 mm", "angle": "30 deg", "reference_face": "Extrude1/end"}),
    );
    let v2 = num(&s, "Chamfer2", "volume");
    let exact = 0.5 * 4.0 * 4.0 * (30f64).to_radians().tan() * 80.0;
    assert!((v - v2 - exact).abs() < 1e-6, "{} vs {exact}", v - v2);
    // The part is valid.
    let check = run(&mut s, "design.check", json!({}));
    assert_eq!(check["ok"], true, "{check}");
}

#[test]
fn failed_or_previewed_blends_create_nothing() {
    let mut s = session();
    let (lines, tag) = block(&mut s);
    let front = format!("Extrude1/end & Extrude1/side[{tag}:{}]", lines[0]);
    let n = s.doc.len();
    // Radius larger than the 20 mm side: refused, nothing kept.
    let e = exec(
        &mut s,
        "design.fillet",
        json!({"edges": [front.clone()], "radius": 30}),
        false,
    )
    .expect_err("too large");
    assert!(e.contains("too large"), "{e}");
    assert_eq!(s.doc.len(), n);
    // Unknown edge.
    let e = exec(
        &mut s,
        "design.fillet",
        json!({"edges": ["Extrude1/end & Extrude1/start"], "radius": 1}),
        false,
    )
    .expect_err("unknown");
    assert!(e.contains("has no edge"), "{e}");
    // Preview (dry run): the result is computed, the document is unchanged.
    let r = exec(
        &mut s,
        "design.fillet",
        json!({"edges": [front], "radius": 2}),
        true,
    )
    .expect("preview");
    assert!(r.dry_run);
    assert_eq!(r.result["name"], "Fillet1");
    assert_eq!(s.doc.len(), n);
}

/// A pocket whose floor edges are rounded; making the pocket go through removes the
/// floor: the fillet needs repair, is listed with candidates and reconnected.
#[test]
fn lost_references_need_repair_and_can_be_reconnected() {
    let mut s = session();
    block(&mut s);
    param(&mut s, "depth", "8 mm");
    run(&mut s, "sketch.create", json!({"name": "Pocket"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Pocket", "width": "20 mm", "height": "10 mm", "corner": [20, 15]}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Pocket", "distance": "depth", "plane_offset": "20 mm",
               "direction": "reverse", "operation": "cut", "target": "Extrude1"}),
    );
    let floor = "Extrude2/in1(Extrude2/end)";
    let edges = run(&mut s, "design.edge.list", json!({"face": floor}));
    assert_eq!(edge_ids(&edges).len(), 4);
    assert_eq!(
        edges["edges"][0]["convex"], false,
        "floor edges are concave"
    );
    let v0 = num(&s, "Extrude2", "volume");
    run(
        &mut s,
        "design.fillet",
        json!({"faces": [floor], "radius": 2}),
    );
    // Concave: material is added (less than the full spandrels along the perimeter).
    let added = num(&s, "Fillet1", "volume") - v0;
    let full = (1.0 - PI / 4.0) * 4.0 * 60.0;
    assert!(added > 0.5 * full && added < full, "{added} vs {full}");
    // Through pocket: the floor face disappears.
    let res = exec(
        &mut s,
        "core.parameter.set",
        json!({"name": "depth", "value": "30 mm", "unit": "mm"}),
        false,
    )
    .expect("set");
    let err = res
        .errors
        .iter()
        .find(|(o, _)| o == "Fillet1")
        .map(|(_, m)| m.clone())
        .expect("fillet in error");
    assert!(err.is(poncelet_core::codes::NEEDS_REPAIR), "{err}");
    let list = run_any(&mut s, "design.repair.list", json!({}));
    assert_eq!(list["needs_repair"], 1, "{list}");
    let f = &list["features"][0];
    assert_eq!(f["state"], "needs repair");
    let lost = &f["lost"][0];
    assert_eq!(lost["index"], 0);
    assert_eq!(lost["select"], "face");
    let cands = lost["candidates"].as_array().expect("candidates");
    assert!(!cands.is_empty());
    // design.check reports it too.
    let check = run_any(&mut s, "design.check", json!({}));
    assert_eq!(check["ok"], false);
    // Reconnect to the edges of the plate's bottom face (now pierced by the pocket).
    let r = run(
        &mut s,
        "design.repair",
        json!({"feature": "Fillet1", "reference": 0, "face": "Extrude2/in0(Extrude1/start)"}),
    );
    assert_eq!(r["state"], "ok", "{r}");
    let id = s.doc.by_name("Fillet1").expect("fillet").id;
    assert_eq!(s.doc.state(id), ObjectState::Ok);
    let list = run(&mut s, "design.repair.list", json!({}));
    assert_eq!(list["needs_repair"], 0);
    // Undo restores the broken reference; redo the repair.
    s.doc.undo().expect("undo");
    s.doc.recompute(&s.features);
    assert!(
        matches!(s.doc.state(id), ObjectState::Error(m) if m.is(poncelet_core::codes::NEEDS_REPAIR))
    );
}

#[test]
fn filleted_body_exports_to_step() {
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.fillet",
        json!({"faces": ["Extrude1/end"], "radius": 2}),
    );
    let dir = std::env::temp_dir().join(format!("poncelet-fillet-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("rounded.step");
    let r = run(
        &mut s,
        "design.export",
        json!({"path": path.to_str().expect("utf8")}),
    );
    assert_eq!(r["format"], "step");
    let v = num(&s, "Fillet1", "volume");
    let mut t = session();
    run(
        &mut t,
        "design.import",
        json!({"path": path.to_str().expect("utf8")}),
    );
    let imported = t
        .doc
        .objects()
        .find(|o| o.kind == "design.import")
        .map(|o| o.name.clone())
        .expect("imported body");
    let vi = num(&t, &imported, "volume");
    assert!((v - vi).abs() < 1e-6 * v, "{v} vs {vi}");
    let _ = std::fs::remove_dir_all(&dir);
}
