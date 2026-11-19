//! Construction geometry, extrusion extents, patterns, mirrors, shells, holes and
//! deletion, end to end through the `design.*` operations.

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, ObjectState, Value};
use poncelet_core::codes;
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
                confirmed: true,
            },
        )
        .map_err(|e| e.to_string())
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p, false).unwrap_or_else(|e| panic!("{op}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn fails(s: &mut Session, op: &str, p: J) -> String {
    let n = s.doc.len();
    let e = exec(s, op, p, false).expect_err("should fail");
    assert_eq!(s.doc.len(), n, "nothing created");
    e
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

fn json_out(s: &Session, name: &str, key: &str) -> J {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    match s.doc.outputs(o.id).and_then(|out| out.get(key)) {
        Some(Value::Json(j)) => j.clone(),
        other => panic!("{name}.{key}: {other:?} ({:?})", s.doc.state(o.id)),
    }
}

fn topo_ids(s: &Session, name: &str) -> Vec<String> {
    let o = s.doc.by_name(name).expect("feature");
    match s.doc.outputs(o.id).and_then(|out| out.get("topo_ids")) {
        Some(Value::List(l)) => l
            .iter()
            .map(|v| match v {
                Value::Text(t) => t.clone(),
                other => other.to_string(),
            })
            .collect(),
        _ => panic!("no topo_ids for {name}: {:?}", s.doc.state(o.id)),
    }
}

fn bbox(s: &Session, name: &str) -> ([f64; 3], [f64; 3]) {
    let b = json_out(s, name, "bbox");
    let v = |k: &str| {
        let a = b[k].as_array().expect("bbox");
        [
            a[0].as_f64().expect("x"),
            a[1].as_f64().expect("y"),
            a[2].as_f64().expect("z"),
        ]
    };
    (v("min"), v("max"))
}

fn param(s: &mut Session, name: &str, value: &str) {
    run(
        s,
        "core.parameter.set",
        json!({"name": name, "value": value, "unit": "mm"}),
    );
}

fn rect(s: &mut Session, name: &str, corner: [f64; 2], w: &str, h: &str) -> Vec<u64> {
    run(s, "sketch.create", json!({"name": name}));
    let r = run(
        s,
        "sketch.rectangle",
        json!({"sketch": name, "corner": corner, "width": w, "height": h}),
    );
    r["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|l| l.as_u64().expect("id"))
        .collect()
}

fn circle(s: &mut Session, name: &str, c: [f64; 2], r: f64) {
    run(s, "sketch.create", json!({"name": name}));
    run(
        s,
        "sketch.add_circle",
        json!({"sketch": name, "center": c, "radius": r}),
    );
}

/// Block 60 × 40 × `h` (`h` = 20 mm) named `Extrude1`.
fn block(s: &mut Session) -> Vec<u64> {
    param(s, "h", "20 mm");
    let lines = rect(s, "Sketch1", [0.0, 0.0], "60 mm", "40 mm");
    run(
        s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "h"}),
    );
    lines
}

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1.0)
}

#[test]
fn construction_planes_place_sketches_and_follow_parameters() {
    let mut s = session();
    block(&mut s);
    let r = run(
        &mut s,
        "design.plane",
        json!({"base": "XY", "distance": "30 mm"}),
    );
    assert_eq!(r["name"], "Plane1");
    assert_eq!(r["created"][0]["kind"], "design.plane");
    assert_eq!(r["geometry"]["origin"], json!([0.0, 0.0, 30.0]));
    rect(&mut s, "Boss", [5.0, 5.0], "10 mm", "10 mm");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Boss", "plane": "Plane1", "distance": 5}),
    );
    let (lo, hi) = bbox(&s, "Extrude2");
    assert!(
        close(lo[2], 30.0, 1e-12) && close(hi[2], 35.0, 1e-12),
        "{lo:?} {hi:?}"
    );
    assert_eq!(lo[0], 5.0);
    // Plane on a face: follows the block height.
    run(
        &mut s,
        "design.plane",
        json!({"face": "Extrude1/end", "distance": "2 mm"}),
    );
    let z = |s: &Session| json_out(s, "Plane2", "origin")[2].as_f64().expect("z");
    assert!(close(z(&s), 22.0, 1e-12));
    param(&mut s, "h", "25 mm");
    assert!(close(z(&s), 27.0, 1e-12));
    // Three points and angle planes.
    run(
        &mut s,
        "design.plane",
        json!({"method": "three_points", "points": [[0, 0, 10], [10, 0, 10], [0, 10, 10]]}),
    );
    let n = json_out(&s, "Plane3", "normal");
    assert!(close(n[2].as_f64().expect("z"), 1.0, 1e-12), "{n}");
    run(
        &mut s,
        "design.plane",
        json!({"method": "angle", "base": "XY", "axis": "X", "angle": "90 deg"}),
    );
    let n = json_out(&s, "Plane4", "normal");
    assert!(close(n[1].as_f64().expect("y").abs(), 1.0, 1e-12), "{n}");
    let e = fails(
        &mut s,
        "design.plane",
        json!({"method": "three_points", "points": [[0, 0, 0], [1, 0, 0], [2, 0, 0]]}),
    );
    assert!(e.contains("aligned"), "{e}");
    let e = fails(&mut s, "design.plane", json!({"base": "Nope"}));
    assert!(e.contains("construction plane"), "{e}");
}

#[test]
fn sketch_on_a_face_and_extrusion_extents() {
    let mut s = session();
    block(&mut s);
    let v0 = num(&s, "Extrude1", "volume");
    // A pin on the top face, joined.
    circle(&mut s, "Pin", [30.0, 20.0], 3.0);
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Pin", "face": "Extrude1/end", "distance": 5, "operation": "join", "target": "Extrude1"}),
    );
    let (_, hi) = bbox(&s, "Extrude2");
    assert!(close(hi[2], 25.0, 1e-12), "{hi:?}");
    let pin = num(&s, "Extrude2", "volume") - v0;
    assert!(close(pin, PI * 9.0 * 5.0, 1e-2), "{pin}");
    let frame = json_out(&s, "Extrude2", "frame");
    assert_eq!(frame["origin"], json!([0.0, 0.0, 20.0]));
    // The pin follows the block height (its face reference is persistent).
    param(&mut s, "h", "30 mm");
    assert!(close(bbox(&s, "Extrude2").1[2], 35.0, 1e-12));
    param(&mut s, "h", "20 mm");
    // Through all: a slot from the top face downwards.
    rect(&mut s, "Slot", [5.0, 5.0], "10 mm", "5 mm");
    let before = num(&s, "Extrude2", "volume");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Slot", "plane_offset": "h", "direction": "reverse", "operation": "cut", "extent": "through_all"}),
    );
    let removed = before - num(&s, "Extrude3", "volume");
    assert!(close(removed, 10.0 * 5.0 * 20.0, 1e-9), "{removed}");
    // Up to next: a round cut from the top face stops at the next face (the bottom).
    circle(&mut s, "Bore", [45.0, 30.0], 2.0);
    let before = num(&s, "Extrude3", "volume");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Bore", "face": "Extrude1/end", "direction": "reverse", "operation": "cut", "extent": "up_to_next"}),
    );
    let removed = before - num(&s, "Extrude4", "volume");
    assert!(close(removed, PI * 4.0 * 20.0, 1e-2), "{removed}");
    // Up to a face: a foot under the block, from 10 mm below up to the bottom face.
    rect(&mut s, "Foot", [40.0, 5.0], "10 mm", "10 mm");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Foot", "plane_offset": "-10 mm", "operation": "join", "up_to_face": "Extrude1/start"}),
    );
    let (lo, _) = bbox(&s, "Extrude5");
    assert!(close(lo[2], -10.0, 1e-12), "{lo:?}");
    // Up to a construction plane, new body.
    run(
        &mut s,
        "design.plane",
        json!({"base": "XY", "distance": "50 mm"}),
    );
    rect(&mut s, "Mast", [100.0, 0.0], "4 mm", "4 mm");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Mast", "extent": "up_to", "up_to": "Plane1"}),
    );
    assert!(close(num(&s, "Extrude6", "volume"), 16.0 * 50.0, 1e-9));
    // Draft: a 20 × 20 × 10 boss tapered by 5°.
    rect(&mut s, "Taper", [200.0, 0.0], "20 mm", "20 mm");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Taper", "distance": 10, "draft": "5 deg"}),
    );
    let e = 10.0 * 5f64.to_radians().tan();
    let a = |k: f64| (20.0 - 2.0 * k * e).powi(2);
    let exact = 10.0 / 6.0 * (a(0.0) + 4.0 * a(0.5) + a(1.0));
    assert!(close(num(&s, "Extrude7", "volume"), exact, 1e-9));
    // Errors.
    let e = fails(
        &mut s,
        "design.extrude",
        json!({"profile": "Taper", "extent": "through_all", "operation": "new"}),
    );
    assert!(e.contains("needs a target body"), "{e}");
    let e = fails(&mut s, "design.extrude", json!({"profile": "Taper"}));
    assert!(e.contains("missing `distance`"), "{e}");
    let e = fails(
        &mut s,
        "design.extrude",
        json!({"profile": "Taper", "face": "Extrude1/nope", "distance": 1}),
    );
    assert!(
        e.contains("not a valid face name") || e.contains("no face"),
        "{e}"
    );
}

#[test]
fn revolve_about_construction_axes() {
    let mut s = session();
    rect(&mut s, "Sec", [10.0, 0.0], "5 mm", "20 mm");
    run(
        &mut s,
        "design.axis",
        json!({"points": [[0, 0, 0], [0, 0, 1]]}),
    );
    run(
        &mut s,
        "design.revolve",
        json!({"profile": "Sec", "plane": "XZ", "axis": "Axis1"}),
    );
    let v = num(&s, "Revolve1", "volume");
    assert!(close(v, PI * (225.0 - 100.0) * 20.0, 1e-2), "{v}");
    // Axis of a cylindrical face: the inner bore of the ring is the Z axis.
    let faces = topo_ids(&s, "Revolve1");
    let inner = faces
        .iter()
        .find(|f| {
            let r = run(
                &mut s,
                "design.face.resolve",
                json!({"feature": "Revolve1", "face": f}),
            );
            let c = &r["faces"][0]["centroid"];
            c[0].as_f64().expect("x").hypot(c[1].as_f64().expect("y")) < 1e-6
                && r["faces"][0]["area"].as_f64().expect("area") > 1000.0
                && (r["faces"][0]["area"].as_f64().expect("area") - 2.0 * PI * 10.0 * 20.0).abs()
                    < 20.0
        })
        .cloned()
        .expect("inner face");
    run(
        &mut s,
        "design.axis",
        json!({"method": "cylinder", "face": inner}),
    );
    let d = json_out(&s, "Axis2", "direction");
    let o = json_out(&s, "Axis2", "origin");
    assert!(close(d[2].as_f64().expect("z").abs(), 1.0, 1e-9), "{d}");
    assert!(
        o[0].as_f64().expect("x").abs() < 1e-6 && o[1].as_f64().expect("y").abs() < 1e-6,
        "{o}"
    );
    // Intersection of two planes: XZ ∩ YZ = Z axis.
    run(
        &mut s,
        "design.axis",
        json!({"method": "planes", "planes": ["XZ", "YZ"]}),
    );
    let d = json_out(&s, "Axis3", "direction");
    assert!(close(d[2].as_f64().expect("z").abs(), 1.0, 1e-12), "{d}");
    // An axis outside the sketch plane is refused with a clear message.
    run(
        &mut s,
        "design.axis",
        json!({"points": [[0, 0, 0], [0, 1, 0]]}),
    );
    rect(&mut s, "Sec2", [10.0, 0.0], "5 mm", "5 mm");
    let r = exec(
        &mut s,
        "design.revolve",
        json!({"profile": "Sec2", "plane": "XZ", "axis": "Axis4"}),
        false,
    )
    .expect("created");
    let err = &r.errors.first().expect("revolve in error").1;
    assert!(err.is(codes::REVOLVE_AXIS_OFF_PLANE), "{err}");
    assert_eq!(err.param_str("profile"), Some("Sec2"), "{err}");
}

#[test]
fn patterns_and_mirrors_repeat_features_with_stable_names() {
    let mut s = session();
    block(&mut s);
    rect(&mut s, "Pocket", [5.0, 5.0], "5 mm", "5 mm");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Pocket", "face": "Extrude1/end", "distance": 5, "direction": "reverse", "operation": "cut"}),
    );
    let v1 = num(&s, "Extrude2", "volume");
    let r = run(
        &mut s,
        "design.pattern",
        json!({"seeds": ["Extrude2"], "direction": "X", "count": 4, "spacing": "12 mm"}),
    );
    assert_eq!(r["operation"], "pattern");
    assert_eq!(r["details"]["instances"], 4);
    let v = num(&s, "Pattern1", "volume");
    assert!(close(v1 - v, 3.0 * 125.0, 1e-9), "{}", v1 - v);
    let ids = topo_ids(&s, "Pattern1");
    assert!(ids.iter().any(|f| f.starts_with("Pattern1/i3(")), "{ids:?}");
    // The seed's faces keep their names (no boolean wrapper).
    assert!(
        ids.iter().any(|f| f == "Extrude2/in1(Extrude2/end)"),
        "{ids:?}"
    );
    // Deterministic: a cold rebuild gives the same names and key.
    let key = s
        .doc
        .outputs(s.doc.by_name("Pattern1").expect("p").id)
        .and_then(|o| o.get("shape_key").cloned());
    run(&mut s, "design.profile_rebuild", json!({}));
    assert_eq!(topo_ids(&s, "Pattern1"), ids);
    assert_eq!(
        s.doc
            .outputs(s.doc.by_name("Pattern1").expect("p").id)
            .and_then(|o| o.get("shape_key").cloned()),
        key
    );
    // Two directions.
    run(
        &mut s,
        "design.pattern",
        json!({"seeds": ["Extrude2"], "direction": "X", "count": 2, "spacing": 12, "direction2": "Y", "count2": 2, "spacing2": 20}),
    );
    let v2 = num(&s, "Pattern2", "volume");
    // The (0, 0) and (1, 0) instances overlap the earlier pockets: one new pocket per
    // row-2 instance.
    assert!(close(v - v2, 2.0 * 125.0, 1e-9), "{}", v - v2);
    // Mirror of a pocket across a construction plane at x = 30.
    run(
        &mut s,
        "design.plane",
        json!({"base": "YZ", "distance": "30 mm"}),
    );
    run(
        &mut s,
        "design.mirror",
        json!({"seeds": ["Extrude2"], "plane": "Plane1"}),
    );
    let v3 = num(&s, "Mirror1", "volume");
    assert!(close(v2 - v3, 125.0, 1e-9), "{}", v2 - v3);
    assert!(
        topo_ids(&s, "Mirror1")
            .iter()
            .any(|f| f.starts_with("Mirror1/i1("))
    );
    // Mirror of the whole body across YZ (touching the plane): the volume doubles.
    run(&mut s, "design.mirror", json!({"plane": "YZ"}));
    assert!(close(num(&s, "Mirror2", "volume"), 2.0 * v3, 1e-9));
    let (lo, hi) = bbox(&s, "Mirror2");
    assert!(close(lo[0], -60.0, 1e-12) && close(hi[0], 60.0, 1e-12));
    // Circular pattern of a separate body (whole body, disjoint copies).
    rect(&mut s, "Tooth", [100.0, -2.0], "10 mm", "4 mm");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Tooth", "distance": 3}),
    );
    run(
        &mut s,
        "design.pattern",
        json!({"pattern": "circular", "axis": "Z", "count": 6, "target": "Extrude3"}),
    );
    assert!(close(num(&s, "Pattern3", "volume"), 6.0 * 120.0, 1e-9));
    // Preview (dry run) changes nothing.
    let n = s.doc.len();
    let r = exec(
        &mut s,
        "design.pattern",
        json!({"pattern": "circular", "axis": "Z", "count": 3, "angle": "90 deg", "target": "Pattern3"}),
        true,
    )
    .expect("preview");
    assert!(r.dry_run);
    assert_eq!(s.doc.len(), n);
    let e = fails(
        &mut s,
        "design.pattern",
        json!({"direction": "X", "count": 1, "spacing": 5}),
    );
    assert!(e.contains("single instance"), "{e}");
}

#[test]
fn shell_hollows_a_body_and_refuses_impossible_walls() {
    let mut s = session();
    block(&mut s);
    param(&mut s, "wall", "2 mm");
    let r = run(
        &mut s,
        "design.shell",
        json!({"faces": ["Extrude1/end"], "thickness": "wall"}),
    );
    assert_eq!(r["name"], "Shell1");
    let v = num(&s, "Shell1", "volume");
    assert!(
        close(v, 60.0 * 40.0 * 20.0 - 56.0 * 36.0 * 18.0, 1e-9),
        "{v}"
    );
    let ids = topo_ids(&s, "Shell1");
    assert!(
        ids.contains(&"Shell1/offset(Extrude1/start)".to_string()),
        "{ids:?}"
    );
    assert!(ids.contains(&"Extrude1/start".to_string()));
    // Follows the parameters.
    param(&mut s, "wall", "3 mm");
    let v = num(&s, "Shell1", "volume");
    assert!(
        close(v, 60.0 * 40.0 * 20.0 - 54.0 * 34.0 * 17.0, 1e-9),
        "{v}"
    );
    // Too thick: refused, nothing created.
    let e = fails(
        &mut s,
        "design.shell",
        json!({"target": "Extrude1", "faces": ["Extrude1/end"], "thickness": 25}),
    );
    assert!(e.contains("too large"), "{e}");
    // A cone: every facet plane meets at the offset apex, so the apex is supported.
    let mut t = session();
    run(&mut t, "sketch.create", json!({"name": "Tri"}));
    for (a, b) in [([0, 0], [10, 0]), ([10, 0], [0, 10]), ([0, 10], [0, 0])] {
        run(
            &mut t,
            "sketch.add_line",
            json!({"sketch": "Tri", "start": a, "end": b}),
        );
    }
    run(
        &mut t,
        "design.axis",
        json!({"points": [[0, 0, 0], [0, 0, 1]]}),
    );
    run(
        &mut t,
        "design.revolve",
        json!({"profile": "Tri", "plane": "XZ", "axis": "Axis1"}),
    );
    run(
        &mut t,
        "design.shell",
        json!({"faces": [], "thickness": 0.5}),
    );
    // Inner cone: apex 0.5·√2 lower, base 0.5 higher, scale (10 − 0.5 − 0.5·√2) / 10.
    let k: f64 = (10.0 - 0.5 - 0.5 * 2f64.sqrt()) / 10.0;
    let cone = num(&t, "Revolve1", "volume");
    assert!(close(
        num(&t, "Shell1", "volume"),
        cone * (1.0 - k.powi(3)),
        2e-2
    ));
}

#[test]
fn hole_wizard_iso_holes() {
    let mut s = session();
    block(&mut s);
    let v0 = num(&s, "Extrude1", "volume");
    let r = run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[10, 10], [50, 30]], "hole_type": "tapped", "size": "M6", "depth": "12 mm"}),
    );
    assert_eq!(r["operation"], "hole");
    assert_eq!(r["details"]["holes"], 2);
    let th = &r["details"]["threads"][0];
    assert_eq!(th["designation"], "M6x1-6H");
    assert_eq!(th["size"], "M6");
    assert_eq!(th["kind"], "internal");
    assert_eq!(th["starts"], 1);
    assert_eq!(th["form"]["angle_deg"], 60.0);
    assert_eq!(th["table_ref"]["row"], "M6x1");
    assert_eq!(th["standard"], "ISO 261 / ISO 262 / ISO 965-1");
    assert_eq!(th["pitch_mm"], 1.0);
    assert_eq!(th["tap_drill_mm"], 5.0);
    assert_eq!(th["length_mm"], 9.0);
    assert_eq!(th["size"], "M6");
    assert_eq!(th["kind"], "internal");
    assert_eq!(th["form"]["angle_deg"], 60.0);
    assert_eq!(th["table_ref"]["row"], "M6x1");
    assert_eq!(th["faces"], json!(["Hole1/rev[1:4]", "Hole1/rev[2:4]"]));
    // Repère du trou (sortie `frame`) et un axe par trou, vers la matière.
    let f = json_out(&s, "Hole1", "frame");
    assert_eq!(f["origin"], json!([10.0, 10.0, 20.0]));
    assert_eq!(f["normal"], json!([0.0, 0.0, 1.0]));
    let axes = json_out(&s, "Hole1", "hole_axes");
    assert_eq!(axes[1]["origin"], json!([50.0, 30.0, 20.0]));
    assert_eq!(axes[1]["direction"], json!([0.0, 0.0, -1.0]));
    let ids = topo_ids(&s, "Hole1");
    assert!(ids.contains(&"Hole1/rev[2:4]".to_string()), "{ids:?}");
    assert!(ids.contains(&"Extrude1/end".to_string()), "{ids:?}");
    // Tap drill Ø5 × 12 + 118° point, twice.
    let r5 = 2.5;
    let tip = r5 / 59f64.to_radians().tan();
    let one = PI * r5 * r5 * 12.0 + PI * r5 * r5 * tip / 3.0;
    let removed = v0 - num(&s, "Hole1", "volume");
    assert!(
        close(removed, 2.0 * one, 1e-2),
        "{removed} vs {}",
        2.0 * one
    );
    // Counterbored M8 through: Ø9 (ISO 273 medium) and Ø15 × 8.5 (DIN 974-1 / ISO 4762
    // k + 0.5).
    let v1 = num(&s, "Hole1", "volume");
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[30, 20]], "hole_type": "counterbore", "size": "M8", "extent": "through_all"}),
    );
    let removed = v1 - num(&s, "Hole2", "volume");
    let exact = PI * 4.5 * 4.5 * 20.0 + PI * (7.5 * 7.5 - 4.5 * 4.5) * 8.5;
    assert!(close(removed, exact, 1e-2), "{removed} vs {exact}");
    // Countersunk M5 through, ISO 7046 head: Ø5.5, 90° to Ø10.4 (ISO 15065).
    let v2 = num(&s, "Hole2", "volume");
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[45, 10]], "hole_type": "countersink", "size": "M5", "csink_head": "iso7721", "extent": "through_all"}),
    );
    let (r, rc) = (2.75, 5.2);
    let hc = rc - r;
    let exact = PI * r * r * 20.0 + PI * hc / 3.0 * (rc * rc + rc * r + r * r) - PI * r * r * hc;
    let removed = v2 - num(&s, "Hole3", "volume");
    assert!(close(removed, exact, 1e-2), "{removed} vs {exact}");
    // Default head ISO 10642 (DIN 74 F): M5 countersunk to Ø11.47.
    let v3 = num(&s, "Hole3", "volume");
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[8, 30]], "hole_type": "countersink", "size": "M5", "extent": "through_all"}),
    );
    let rc = 0.5 * 11.47;
    let hc = rc - r;
    let exact = PI * r * r * 20.0 + PI * hc / 3.0 * (rc * rc + rc * r + r * r) - PI * r * r * hc;
    let removed = v3 - num(&s, "Hole4", "volume");
    assert!(close(removed, exact, 1e-2), "{removed} vs {exact}");
    // Holes at the points of a sketch, simple custom diameter.
    run(&mut s, "sketch.create", json!({"name": "HP"}));
    for (x, y) in [(20, 30), (40, 30)] {
        run(
            &mut s,
            "sketch.add_point",
            json!({"sketch": "HP", "x": x, "y": y}),
        );
    }
    let r = run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "sketch": "HP", "diameter": 3, "extent": "through_all"}),
    );
    assert_eq!(r["details"]["holes"], 2);
    // Errors.
    let e = fails(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[5, 5]], "hole_type": "tapped", "size": "M13", "depth": 5}),
    );
    assert!(e.contains("M13") && e.contains("M12"), "{e}");
    let e = fails(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[5, 5]], "size": "M3"}),
    );
    assert!(e.contains("missing `depth`"), "{e}");
}

#[test]
fn lost_hole_face_needs_repair_and_is_reconnected() {
    let mut s = session();
    block(&mut s);
    param(&mut s, "depth", "8 mm");
    rect(&mut s, "Pocket", [20.0, 15.0], "20 mm", "10 mm");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Pocket", "distance": "depth", "plane_offset": "20 mm",
               "direction": "reverse", "operation": "cut", "target": "Extrude1"}),
    );
    let floor = "Extrude2/in1(Extrude2/end)";
    run(
        &mut s,
        "design.hole",
        json!({"face": floor, "positions": [[30, 20]], "diameter": 2, "depth": 3}),
    );
    // The pocket goes through: its floor disappears.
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
        .find(|(o, _)| o == "Hole1")
        .map(|(_, m)| m.clone())
        .expect("hole in error");
    assert!(err.is(codes::NEEDS_REPAIR), "{err}");
    assert_eq!(err.param_str("key"), Some("face"), "{err}");
    assert_eq!(err.param_str("feature"), Some("Hole1"), "{err}");
    let list = exec(&mut s, "design.repair.list", json!({}), false)
        .expect("list")
        .result;
    assert_eq!(list["needs_repair"], 1, "{list}");
    let f = list["features"]
        .as_array()
        .expect("features")
        .iter()
        .find(|f| f["feature"] == "Hole1")
        .expect("hole");
    assert_eq!(f["lost"][0]["key"], "face");
    let r = exec(
        &mut s,
        "design.repair",
        json!({"feature": "Hole1", "key": "face", "reference": 0, "face": "Extrude2/in0(Extrude1/end)"}),
        false,
    )
    .expect("repair")
    .result;
    // The hole is now drilled from the top face, at the same position… inside the
    // through pocket: nothing left to drill there (an error, not a silent success), so
    // move it.
    assert_eq!(r["state"], "error", "{r}");
    let id = s.doc.by_name("Hole1").expect("hole").id;
    assert!(
        matches!(s.doc.state(id), ObjectState::Error(m) if m.is(codes::NO_EFFECT)),
        "{:?}",
        s.doc.state(id)
    );
    run(
        &mut s,
        "core.property.set",
        json!({"object": "Hole1", "key": "positions", "value": {"json": [[5, 5]]}}),
    );
    s.doc.recompute(&s.features);
    assert_eq!(s.doc.state(id), ObjectState::Ok, "{:?}", s.doc.state(id));
}

#[test]
fn delete_reconnects_the_body_chain_or_names_the_dependants() {
    let mut s = session();
    block(&mut s);
    rect(&mut s, "P1", [5.0, 5.0], "5 mm", "5 mm");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "P1", "face": "Extrude1/end", "distance": 5, "direction": "reverse", "operation": "cut"}),
    );
    rect(&mut s, "P2", [20.0, 5.0], "5 mm", "5 mm");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "P2", "distance": 30, "plane_offset": -5, "operation": "cut", "target": "Extrude2"}),
    );
    let v_all = num(&s, "Extrude3", "volume");
    // Deleting the first pocket re-attaches the second to the block.
    let r = run(&mut s, "design.delete", json!({"feature": "Extrude2"}));
    assert_eq!(r["deleted"], json!(["Extrude2"]));
    assert_eq!(r["reconnected"], json!([["Extrude3", "Extrude1"]]));
    assert!(close(num(&s, "Extrude3", "volume"), v_all + 125.0, 1e-9));
    // The block starts its body and is used by the sketch-on-face… refused.
    let e = exec(
        &mut s,
        "design.delete",
        json!({"feature": "Extrude1"}),
        false,
    )
    .expect_err("refused");
    assert!(
        e.contains("Extrude3") && e.contains("starts its body"),
        "{e}"
    );
    // A sketch used as a profile is refused too.
    let e = exec(&mut s, "design.delete", json!({"feature": "P2"}), false).expect_err("refused");
    assert!(e.contains("Extrude3"), "{e}");
    // Undo restores the deleted feature and the chain in one step.
    s.doc.undo().expect("undo");
    s.doc.recompute(&s.features);
    assert!(s.doc.by_name("Extrude2").is_some());
    assert!(close(num(&s, "Extrude3", "volume"), v_all, 1e-9));
    // Refusing to reconnect.
    let e = exec(
        &mut s,
        "design.delete",
        json!({"feature": "Extrude2", "reconnect": false}),
        false,
    )
    .expect_err("refused");
    assert!(e.contains("used by `Extrude3`"), "{e}");
}

#[test]
fn new_features_are_inserted_at_the_rollback_bar() {
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.chamfer",
        json!({"faces": ["Extrude1/end"], "distance": 1}),
    );
    run(&mut s, "core.rollback.set", json!({"position": "Chamfer1"}));
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[30, 20]], "diameter": 6, "extent": "through_all"}),
    );
    let hole = s.doc.by_name("Hole1").expect("hole").id;
    let chamfer = s.doc.by_name("Chamfer1").expect("chamfer");
    assert_eq!(chamfer.props.get("target"), Some(&Value::Ref(hole)));
    run(&mut s, "core.rollback.set", json!({"position": "end"}));
    // The chamfer of "every edge of the top face" now also bevels the hole rim.
    let id = s.doc.by_name("Chamfer1").expect("chamfer").id;
    assert_eq!(s.doc.state(id), ObjectState::Ok, "{:?}", s.doc.state(id));
    let edges = match s.doc.outputs(id).and_then(|o| o.get("edges")) {
        Some(Value::List(l)) => l.len(),
        _ => 0,
    };
    assert_eq!(edges, 5);
}

#[test]
fn construction_point_on_a_vertex_follows_and_is_repairable() {
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.point",
        json!({"vertex": "Extrude1/end & Extrude1/side[2:2] & Extrude1/side[2:11]"}),
    );
    assert_eq!(json_out(&s, "Point1", "position"), json!([0.0, 0.0, 20.0]));
    param(&mut s, "h", "25 mm");
    assert_eq!(json_out(&s, "Point1", "position"), json!([0.0, 0.0, 25.0]));
    let list = run(&mut s, "design.repair.list", json!({"feature": "Point1"}));
    let f = &list["features"][0];
    assert_eq!(f["resolved"][0]["key"], "vertex", "{list}");
    run(
        &mut s,
        "design.repair",
        json!({"feature": "Point1", "key": "vertex", "reference": 0,
               "vertex": "Extrude1/end & Extrude1/side[2:2] & Extrude1/side[2:5]"}),
    );
    let p = json_out(&s, "Point1", "position");
    assert!(
        close(p[0].as_f64().expect("x"), 60.0, 1e-12) && p[2] == 25.0,
        "{p}"
    );
    let e = fails(
        &mut s,
        "design.point",
        json!({"vertex": "Extrude1/end & Extrude1/start & Extrude1/side[2:5]"}),
    );
    assert!(e.contains("no vertex"), "{e}");
}

#[test]
fn shell_of_a_drilled_body_keeps_a_tube_around_each_hole() {
    // Coque d'une pièce percée : les faces planes trouées sont retriangulées par le
    // noyau ; un trou débouchant garde une paroi d'épaisseur autour de lui.
    for (extent, open) in [
        ("through_all", "Extrude1/end"),
        ("through_all", "Extrude1/start"),
        ("blind", "Extrude1/end"),
        ("blind", "Extrude1/start"),
    ] {
        let mut s = session();
        block(&mut s);
        run(
            &mut s,
            "design.hole",
            json!({"face": "Extrude1/end", "positions": [[20, 20]], "size": "M6", "extent": extent, "depth": "10 mm"}),
        );
        run(
            &mut s,
            "design.shell",
            json!({"faces": [open], "thickness": 2}),
        );
        let v = num(&s, "Shell1", "volume");
        assert!(v > 0.0, "{extent} {open}");
        if extent == "through_all" {
            // Ø6.6 (ISO 273 moyen) agrandi à Ø10.6 dans la cavité de 56 × 36 × 18.
            let drilled = num(&s, "Hole1", "volume");
            let cavity = 56.0 * 36.0 * 18.0 - PI * 5.3 * 5.3 * 18.0;
            assert!(close(v, drilled - cavity, 2e-3), "{open}: {v}");
        }
        let ids = topo_ids(&s, "Shell1");
        assert!(
            ids.iter()
                .any(|f| f.starts_with("Shell1/offset(Hole1/rev[1:")),
            "{ids:?}"
        );
    }
}

#[test]
fn visibility_is_saved_in_the_document_as_one_undo_step() {
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.plane",
        json!({"base": "XY", "distance": "30 mm"}),
    );
    let key = json_out_text(&s, "Extrude1", "shape_key");
    let undo = s.doc.undo_labels().len();
    let r = run(
        &mut s,
        "design.visibility.set",
        json!({"objects": ["Extrude1", "Plane1", "Sketch1"], "hidden": true}),
    );
    assert_eq!(r["changed"], json!(["Extrude1", "Plane1", "Sketch1"]));
    assert_eq!(s.doc.undo_labels().len(), undo + 1, "one undo step");
    for n in ["Extrude1", "Plane1", "Sketch1"] {
        assert!(
            poncelet_core::is_hidden(s.doc.by_name(n).expect("object")),
            "{n}"
        );
    }
    assert!(poncelet_core::bodies(&s.doc)[0].hidden);
    assert_eq!(
        json_out_text(&s, "Extrude1", "shape_key"),
        key,
        "same solid"
    );
    // Already hidden: nothing to undo.
    let r = run(
        &mut s,
        "design.visibility.set",
        json!({"objects": ["Extrude1"], "hidden": true}),
    );
    assert_eq!(r["changed"], json!([]));
    assert_eq!(s.doc.undo_labels().len(), undo + 1);
    // Shown again: the property is removed.
    run(
        &mut s,
        "design.visibility.set",
        json!({"objects": ["Plane1"], "hidden": false}),
    );
    let plane = s.doc.by_name("Plane1").expect("plane");
    assert!(!plane.props.contains_key(poncelet_core::HIDDEN_KEY));
    let e = fails(
        &mut s,
        "design.visibility.set",
        json!({"objects": ["h"], "hidden": true}),
    );
    assert!(e.contains("parameter"), "{e}");
}

fn json_out_text(s: &Session, name: &str, key: &str) -> String {
    let o = s.doc.by_name(name).expect("object");
    match s.doc.outputs(o.id).and_then(|out| out.get(key)) {
        Some(Value::Text(t)) => t.clone(),
        other => panic!("{name}.{key}: {other:?}"),
    }
}
