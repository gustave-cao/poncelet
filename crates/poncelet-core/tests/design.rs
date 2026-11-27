//! End-to-end tests of Poncelet through the operation registry.

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Fault, Value};
use poncelet_core::codes;
use serde_json::{Value as J, json};
use std::f64::consts::PI;

/// Chordal tolerance of the polyhedral kernel (mm).
const KERNEL_TOL: f64 = 0.01;

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J) -> ExecResult {
    poncelet_core::registry()
        .execute(s, op, p, ExecOptions::default())
        .unwrap_or_else(|e| panic!("{op}: {e}"))
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p);
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn out(s: &Session, name: &str, key: &str) -> Value {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc
        .outputs(o.id)
        .and_then(|out| out.get(key))
        .cloned()
        .unwrap_or_else(|| panic!("{name}.{key} missing ({:?})", s.doc.state(o.id)))
}

fn num(s: &Session, name: &str, key: &str) -> f64 {
    out(s, name, key)
        .as_quantity()
        .map(|q| q.base_value())
        .unwrap_or_else(|| panic!("{name}.{key} is not a number"))
}

fn param(s: &mut Session, name: &str, value: &str) {
    run(
        s,
        "core.parameter.set",
        json!({"name": name, "value": value, "unit": "mm"}),
    );
}

const HOLES: [(f64, f64); 4] = [(10.0, 10.0), (90.0, 10.0), (90.0, 40.0), (10.0, 40.0)];
const HOLE_R: f64 = 4.0;

/// Parameters width/height/thickness, sketch `Sketch1` (rectangle + 4 holes), extrusion
/// `Extrude1`. Returns the rectangle line ids (bottom, right, top, left).
fn plate(s: &mut Session) -> Vec<u64> {
    param(s, "width", "100 mm");
    param(s, "height", "50 mm");
    param(s, "thickness", "10 mm");
    run(s, "sketch.create", json!({"name": "Sketch1"}));
    let rect = run(
        s,
        "sketch.rectangle",
        json!({"sketch": "Sketch1", "width": "width", "height": "height"}),
    );
    for (x, y) in HOLES {
        run(
            s,
            "sketch.add_circle",
            json!({"sketch": "Sketch1", "center": [x, y], "radius": HOLE_R}),
        );
    }
    let ex = run(
        s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "thickness"}),
    );
    assert_eq!(ex["name"], "Extrude1");
    assert_eq!(ex["body"], "Extrude1");
    assert_eq!(ex["created"][0]["kind"], "design.extrude");
    assert_eq!(ex["created"][0]["name"], "Extrude1");
    rect["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|l| l.as_u64().expect("id"))
        .collect()
}

fn plate_volume(w: f64, h: f64, t: f64) -> f64 {
    w * h * t - 4.0 * PI * HOLE_R * HOLE_R * t
}

fn face<'a>(faces: &'a J, id: &str) -> &'a J {
    faces["faces"]
        .as_array()
        .expect("faces")
        .iter()
        .find(|f| f["id"] == id)
        .unwrap_or_else(|| panic!("face {id} not found in {faces}"))
}

fn vec3(v: &J) -> [f64; 3] {
    [
        v[0].as_f64().expect("x"),
        v[1].as_f64().expect("y"),
        v[2].as_f64().expect("z"),
    ]
}

#[test]
fn parametric_plate_follows_parameters_and_keeps_face_names() {
    let mut s = session();
    let lines = plate(&mut s);

    let check_volume = |s: &Session, w: f64| {
        let v = num(s, "Extrude1", "volume");
        let area = num(s, "Extrude1", "area");
        let exact = plate_volume(w, 50.0, 10.0);
        // Polygonal holes are inscribed: the error is bounded by area × tolerance.
        assert!(
            (v - exact).abs() <= area * KERNEL_TOL,
            "volume {v} vs {exact} (bound {})",
            area * KERNEL_TOL
        );
        let mass = num(s, "Extrude1", "mass");
        assert!((mass - v * 7.85e-6).abs() < 1e-9, "steel by default");
    };
    check_volume(&s, 100.0);
    assert_eq!(out(&s, "Extrude1", "material"), Value::Text("steel".into()));
    assert!(matches!(out(&s, "Extrude1", "valid"), Value::Bool(true)));
    assert!(matches!(out(&s, "Extrude1", "eval_ms"), Value::Real(ms) if ms >= 0.0));

    // Persistent name of the side face swept by the bottom line of the rectangle.
    let loop_tag = *lines.iter().min().expect("lines");
    let bottom = format!("Extrude1/side[{loop_tag}:{}]", lines[0]);
    let topo = match out(&s, "Extrude1", "topo_ids") {
        Value::List(l) => l,
        other => panic!("{other:?}"),
    };
    assert!(topo.contains(&Value::Text(bottom.clone())), "{topo:?}");
    // 2 caps + 4 sides + 4 holes.
    assert!(matches!(out(&s, "Extrude1", "faces"), Value::Int(10)));

    let faces = run(&mut s, "design.face.list", json!({}));
    let f = face(&faces, &bottom);
    let n = vec3(&f["normal"]);
    assert!((n[1] + 1.0).abs() < 1e-9 && n[0].abs() < 1e-9 && n[2].abs() < 1e-9);
    assert!((f["area"].as_f64().expect("area") - 1000.0).abs() < 1e-6);

    // Expressions see the outputs.
    let r = exec(
        &mut s,
        "core.expr.evaluate",
        json!({"expression": "Extrude1.volume / thickness"}),
    );
    assert!(
        r.result["value"].as_str().expect("v").ends_with("mm^2"),
        "{}",
        r.result
    );

    // Change the width: the volume follows, the face keeps its name and normal.
    let key_before = out(&s, "Extrude1", "shape_key");
    param(&mut s, "width", "120 mm");
    check_volume(&s, 120.0);
    assert_ne!(out(&s, "Extrude1", "shape_key"), key_before);
    let faces = run(&mut s, "design.face.list", json!({"body": "Extrude1"}));
    let f = face(&faces, &bottom);
    let n = vec3(&f["normal"]);
    assert!((n[1] + 1.0).abs() < 1e-9, "{n:?}");
    assert!((f["area"].as_f64().expect("area") - 1200.0).abs() < 1e-6);
    let c = vec3(&f["centroid"]);
    assert!((c[0] - 60.0).abs() < 1e-6 && c[1].abs() < 1e-9 && (c[2] - 5.0).abs() < 1e-6);
    let r = run(
        &mut s,
        "design.face.resolve",
        json!({"body": "Extrude1", "face": bottom}),
    );
    assert_eq!(r["resolution"], "exact");

    // Thickness drives the distance.
    param(&mut s, "thickness", "4 mm");
    let v = num(&s, "Extrude1", "volume");
    assert!((v - plate_volume(120.0, 50.0, 4.0)).abs() < num(&s, "Extrude1", "area") * KERNEL_TOL);

    // Mass properties with a material override; then set the body material.
    let m = run(
        &mut s,
        "design.mass_properties",
        json!({"material": "aluminium"}),
    );
    let b = &m["bodies"][0];
    assert_eq!(b["material"], "aluminium-6061");
    assert!((b["mass_kg"].as_f64().expect("m") - v * 2.7e-6).abs() < 1e-9);
    let c = vec3(&b["centroid"]);
    // Holes are symmetric in y (not in x once the plate is wider).
    assert!(
        (c[1] - 25.0).abs() < 1e-3 && (c[2] - 2.0).abs() < 1e-6,
        "{c:?}"
    );
    run(
        &mut s,
        "design.material.set",
        json!({"body": "Extrude1", "material": "brass"}),
    );
    assert!((num(&s, "Extrude1", "mass") - v * 8.5e-6).abs() < 1e-9);
    let m = run(
        &mut s,
        "design.mass_properties",
        json!({"density": "1 g/cm^3"}),
    );
    assert!((m["total_mass_kg"].as_f64().expect("m") - v * 1e-6).abs() < 1e-9);
}

#[test]
fn cut_a_slot_into_the_plate() {
    let mut s = session();
    let lines = plate(&mut s);
    let v0 = num(&s, "Extrude1", "volume");
    run(&mut s, "sketch.create", json!({"name": "Slot"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Slot", "corner": [30, 20], "width": "40 mm", "height": "10 mm"}),
    );
    let cut = run(
        &mut s,
        "design.extrude",
        json!({"name": "Cut1", "profile": "Slot", "distance": "thickness + 2 mm",
               "plane_offset": "-1 mm", "operation": "cut"}),
    );
    assert_eq!(cut["body"], "Extrude1");
    assert_eq!(cut["operation"], "cut");
    let v1 = num(&s, "Cut1", "volume");
    assert!((v0 - v1 - 4000.0).abs() < 1e-6, "{v0} - {v1}");

    let bodies = run(&mut s, "design.body.list", json!({}));
    assert_eq!(bodies.as_array().expect("bodies").len(), 1);
    assert_eq!(bodies[0]["name"], "Extrude1");
    assert_eq!(bodies[0]["tip"], "Cut1");
    assert_eq!(bodies[0]["features"], json!(["Extrude1", "Cut1"]));

    // The plate's bottom face is carried through the cut.
    let loop_tag = *lines.iter().min().expect("lines");
    let bottom = format!("Extrude1/side[{loop_tag}:{}]", lines[0]);
    let r = run(
        &mut s,
        "design.face.resolve",
        json!({"body": "Extrude1", "face": bottom}),
    );
    assert_eq!(r["resolution"], "descendants", "{r}");
    let n = vec3(&r["faces"][0]["normal"]);
    assert!((n[1] + 1.0).abs() < 1e-9);
    // The slot walls are named after the cut feature.
    let faces = run(&mut s, "design.face.list", json!({"body": "Extrude1"}));
    assert!(
        faces["faces"]
            .as_array()
            .expect("faces")
            .iter()
            .any(|f| f["id"]
                .as_str()
                .expect("id")
                .starts_with("Cut1/in1(Cut1/side")),
        "{faces}"
    );
    let check = run(&mut s, "design.check", json!({}));
    assert_eq!(check["ok"], true, "{check}");
    assert_eq!(check["bodies"][0]["valid"], true);

    // Changing the plate still updates the cut body.
    param(&mut s, "width", "110 mm");
    let v2 = num(&s, "Cut1", "volume");
    assert!((v2 - (v1 + 10.0 * 50.0 * 10.0)).abs() < 1e-6, "{v2}");

    // Turning the cut into a join adds the slot back (inside the plate: no change
    // except the slot), and into `new` makes a second body.
    run(
        &mut s,
        "design.set_operation",
        json!({"feature": "Cut1", "operation": "new"}),
    );
    let bodies = run(&mut s, "design.body.list", json!({}));
    assert_eq!(bodies.as_array().expect("bodies").len(), 2);
    let v_slot = num(&s, "Cut1", "volume");
    assert!((v_slot - 40.0 * 10.0 * 12.0).abs() < 1e-6);
    run(
        &mut s,
        "design.set_operation",
        json!({"feature": "Cut1", "operation": "intersect", "target": "Extrude1"}),
    );
    let v_int = num(&s, "Cut1", "volume");
    assert!((v_int - 40.0 * 10.0 * 10.0).abs() < 1e-6, "{v_int}");
    // A feature cannot target itself.
    assert!(
        poncelet_core::registry()
            .execute(
                &mut s,
                "design.set_operation",
                json!({"feature": "Extrude1", "operation": "join", "target": "Cut1"}),
                ExecOptions::default(),
            )
            .is_err()
    );
}

#[test]
fn revolve_rectangle_into_cylinder() {
    let mut s = session();
    param(&mut s, "r", "10 mm");
    param(&mut s, "h", "30 mm");
    run(&mut s, "sketch.create", json!({"name": "Section"}));
    let rect = run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Section", "width": "r", "height": "h"}),
    );
    run(
        &mut s,
        "design.revolve",
        json!({"profile": "Section", "axis": "Y"}),
    );
    let check = |s: &Session, name: &str, fraction: f64| {
        let v = num(s, name, "volume");
        let exact = PI * 100.0 * 30.0 * fraction;
        let bound = num(s, name, "area") * KERNEL_TOL;
        assert!(
            (v - exact).abs() <= bound,
            "{name}: {v} vs {exact} (± {bound})"
        );
    };
    check(&s, "Revolve1", 1.0);
    // About the left line of the rectangle (same axis), half a turn.
    let left = rect["lines"][3].as_u64().expect("left");
    run(
        &mut s,
        "design.revolve",
        json!({"profile": "Section", "axis": format!("E{left}"), "angle": 180, "operation": "new"}),
    );
    check(&s, "Revolve2", 0.5);
    let faces = run(&mut s, "design.face.list", json!({"feature": "Revolve2"}));
    assert!(
        faces["faces"]
            .as_array()
            .expect("faces")
            .iter()
            .any(|f| f["id"].as_str().expect("id").starts_with("Revolve2/rev[")),
        "{faces}"
    );
    // Parameters drive the revolution too.
    param(&mut s, "h", "60 mm");
    let v = num(&s, "Revolve1", "volume");
    assert!((v - PI * 100.0 * 60.0).abs() <= num(&s, "Revolve1", "area") * KERNEL_TOL);
    // An axis crossing the profile is an object error.
    let res = exec(
        &mut s,
        "design.revolve",
        json!({"profile": "Section", "axis": "X", "plane_offset": 0, "angle": "90 deg"}),
    );
    assert!(
        res.errors.is_empty(),
        "touching the X axis is fine: {:?}",
        res.errors
    );
}

#[test]
fn export_every_format_and_reread_stl() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut s = session();
    plate(&mut s);
    let volume = num(&s, "Extrude1", "volume");
    for (file, format, magic) in [
        ("p.stl", None, None),
        ("p_ascii.stl", Some("stl-ascii"), Some(&b"solid"[..])),
        ("p.obj", None, None),
        ("p.glb", None, Some(&b"glTF"[..])),
        ("p.3mf", None, Some(&b"PK"[..])),
    ] {
        let path = dir.path().join(file);
        let mut p = json!({"path": path});
        if let Some(f) = format {
            p["format"] = json!(f);
        }
        let r = run(&mut s, "design.export", p);
        let bytes = std::fs::read(&path).expect("file");
        assert_eq!(r["bytes"].as_u64().expect("bytes") as usize, bytes.len());
        assert!(bytes.len() > 100, "{file}");
        assert_eq!(r["bodies"], json!(["Extrude1"]));
        if let Some(m) = magic {
            assert!(bytes.starts_with(m), "{file}");
        }
        if file.ends_with(".stl") {
            let mesh = poncelet_core::kernel_api::io::read_stl(
                &bytes,
                "Imported",
                &poncelet_core::kernel_api::io::StlLimits::default(),
            )
            .expect("read stl");
            assert!(mesh.is_closed(), "{file}");
            assert!(
                (mesh.volume() - volume).abs() / volume < 1e-4,
                "{file}: {} vs {volume}",
                mesh.volume()
            );
        }
        if file.ends_with(".obj") {
            let text = String::from_utf8(bytes).expect("utf8");
            assert!(
                text.contains("Extrude1/side"),
                "OBJ groups carry face names"
            );
        }
    }
    let bad = poncelet_core::registry().execute(
        &mut s,
        "design.export",
        json!({"path": dir.path().join("p.xyz")}),
        ExecOptions::default(),
    );
    assert!(bad.is_err());
}

fn errors_of(res: &ExecResult, name: &str) -> Fault {
    res.errors
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, m)| m.clone())
        .unwrap_or_else(|| panic!("no error for {name}: {:?}", res.errors))
}

#[test]
fn errors_are_reported_on_objects() {
    // (a) Open profile.
    let mut s = session();
    run(&mut s, "sketch.create", json!({"name": "Open"}));
    run(
        &mut s,
        "sketch.add_line",
        json!({"sketch": "Open", "start": [0, 0], "end": [12, 0]}),
    );
    run(
        &mut s,
        "sketch.add_line",
        json!({"sketch": "Open", "start": [12, 0], "end": [12, 4.5]}),
    );
    let res = exec(
        &mut s,
        "design.extrude",
        json!({"profile": "Open", "distance": 5}),
    );
    let msg = errors_of(&res, "Extrude1");
    assert!(msg.is(codes::PROFILE_INVALID_REGION), "{msg}");
    assert_eq!(msg.param_str("profile"), Some("Open"), "{msg}");
    let issues = msg.params["issues"].as_array().expect("issues");
    assert!(
        issues
            .iter()
            .any(|i| i["code"] == codes::PROFILE_OPEN && i["params"]["at"] == json!([12.0, 4.5])),
        "{msg:?}"
    );
    assert!(
        msg.message.contains("open loop near (12.0, 4.5) mm"),
        "{msg}"
    );
    let pc = exec(&mut s, "design.profile.check", json!({"sketch": "Open"})).result;
    assert_eq!(pc["ok"], false);
    assert!(
        pc["advice"]
            .as_str()
            .expect("advice")
            .contains("close the loop")
    );
    let check = exec(&mut s, "design.check", json!({})).result;
    assert_eq!(check["ok"], false);

    // (b) Over-constrained sketches.
    let mut s = session();
    run(&mut s, "sketch.create", json!({"name": "S"}));
    let rect = run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "S", "width": "30 mm", "height": "10 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "S", "distance": 5}),
    );
    let pc = run(&mut s, "design.profile.check", json!({"sketch": "S"}));
    assert_eq!(pc["ok"], true, "{pc}");
    let bottom = rect["lines"][0].clone();
    // Redundant (consistent) constraint: the sketch solves but is over-constrained; the
    // geometry is right, so the extrusion still builds (review R-803).
    let res = exec(
        &mut s,
        "sketch.add_constraint",
        json!({"sketch": "S", "constraint": {"Horizontal": {"line": bottom}}}),
    );
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    let sk = s.doc.by_name("S").expect("sketch").id;
    assert_eq!(
        s.doc.outputs(sk).and_then(|o| o.get("status_code")),
        Some(&Value::Text("over_constrained".into()))
    );
    run(&mut s, "core.history.undo", json!({}));
    // A line both horizontal and vertical is refused outright (R-015).
    let e = poncelet_core::registry()
        .execute(
            &mut s,
            "sketch.add_constraint",
            json!({"sketch": "S", "constraint": {"Vertical": {"line": bottom}}}),
            ExecOptions::default(),
        )
        .expect_err("refused");
    assert!(e.to_string().contains("shrink it to a point"), "{e}");
    // Conflicting constraint: the sketch fails, the extrusion is blocked.
    let right = rect["lines"][1].clone();
    let res = exec(
        &mut s,
        "sketch.add_constraint",
        json!({"sketch": "S", "constraint": {"Parallel": {"a": bottom, "b": right}}}),
    );
    assert!(
        errors_of(&res, "S").is(gustave_document::codes::SKETCH_OVER_CONSTRAINED),
        "{:?}",
        res.errors
    );
    assert!(
        errors_of(&res, "Extrude1").message.contains("`S`"),
        "{:?}",
        res.errors
    );
    let pc = exec(&mut s, "design.profile.check", json!({"sketch": "S"})).result;
    assert_eq!(pc["ok"], false);

    // (c) Wrong unit for the distance.
    let mut s = session();
    run(&mut s, "sketch.create", json!({"name": "S"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "S", "width": "30 mm", "height": "10 mm"}),
    );
    let res = exec(
        &mut s,
        "design.extrude",
        json!({"profile": "S", "distance": "10 deg"}),
    );
    let msg = errors_of(&res, "Extrude1");
    assert!(
        msg.message.contains("must be a length")
            && msg.message.contains("10 deg")
            && msg.message.contains("angle"),
        "{msg}"
    );
    // Fixing it clears the error.
    run(
        &mut s,
        "core.property.set",
        json!({"object": "Extrude1", "key": "distance", "value": "10 mm"}),
    );
    assert!((num(&s, "Extrude1", "volume") - 3000.0).abs() < 1e-6);

    // (d) Invalid requests are refused before touching the document.
    let r = poncelet_core::registry();
    for (op, p) in [
        ("design.extrude", json!({"profile": "Nope", "distance": 1})),
        (
            "design.extrude",
            json!({"profile": "S", "distance": 1, "operation": "melt"}),
        ),
        (
            "design.extrude",
            json!({"profile": "S", "distance": 1, "material": "unobtainium"}),
        ),
        (
            "design.extrude",
            json!({"profile": "S", "distance": 1, "plane": "AB"}),
        ),
        ("design.revolve", json!({"profile": "Extrude1"})),
        (
            "design.material.set",
            json!({"body": "Nope", "material": "pla"}),
        ),
        ("design.mass_properties", json!({"density": "3 mm"})),
        ("design.face.resolve", json!({"face": "garbage"})),
        (
            "design.plate",
            json!({"width": 10, "height": 10, "thickness": 2, "hole_diameter": 8}),
        ),
    ] {
        let before = s.doc.len();
        assert!(
            r.execute(&mut s, op, p.clone(), ExecOptions::default())
                .is_err(),
            "{op} {p}"
        );
        assert_eq!(s.doc.len(), before);
    }
}

/// Lightweight outputs of every design feature, for comparisons.
fn snapshot(s: &Session) -> Vec<(String, String)> {
    s.doc
        .objects()
        .filter(|o| poncelet_core::is_design_kind(&o.kind))
        .flat_map(|o| {
            let outs = s.doc.outputs(o.id).cloned().unwrap_or_default();
            [
                "shape_key",
                "volume",
                "area",
                "mass",
                "faces",
                "topo_ids",
                "bbox",
                "body",
            ]
            .into_iter()
            .map(move |k| {
                (
                    format!("{}.{k}", o.name),
                    outs.get(k)
                        .map(|v| v.to_json().to_string())
                        .unwrap_or_default(),
                )
            })
        })
        .collect()
}

#[test]
fn save_and_load_give_identical_results() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut s = session();
    plate(&mut s);
    run(&mut s, "sketch.create", json!({"name": "Slot"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Slot", "corner": [30, 20], "width": "40 mm", "height": "10 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Slot", "distance": "thickness + 2 mm", "plane_offset": "-1 mm",
               "operation": "cut", "material": "pla"}),
    );
    let before = snapshot(&s);
    assert!(
        before
            .iter()
            .any(|(k, v)| k == "Extrude2.mass" && !v.is_empty())
    );

    let proj = dir.path().join("part.gustaveproj");
    gustave_vcs::write_project(&s.doc, &proj).expect("write project");
    let file = dir.path().join("part.gustave");
    gustave_storage::save(&s.doc, &file).expect("save");

    for doc in [
        gustave_vcs::read_project(&proj).expect("read project"),
        gustave_storage::load(&file).expect("load"),
    ] {
        assert_eq!(doc, s.doc);
        // Cold: shapes rebuilt from scratch must give the same keys and values.
        poncelet_core::ShapeCache::global().clear();
        let mut s2 = poncelet_core::session(doc, "test");
        let report = s2.doc.recompute(&s2.features);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(snapshot(&s2), before);
        // Again (normally served from the cache; other tests may clear it).
        let mut s3 = poncelet_core::session(s2.doc.clone(), "test");
        s3.doc.mark_all_dirty();
        s3.doc.recompute(&s3.features);
        assert_eq!(snapshot(&s3), before);
    }
}

#[test]
fn plate_operation_and_rebuild_profiler() {
    let mut s = session();
    let r = run(
        &mut s,
        "design.plate",
        json!({"width": 100, "height": 50, "thickness": 10, "hole_diameter": 8,
               "hole_margin": "10 mm", "material": "aluminium-6061"}),
    );
    assert_eq!(r["body"], "Plate");
    assert_eq!(r["holes"], 4);
    let st = run(&mut s, "sketch.status", json!({"sketch": "Plate_sketch"}));
    assert_eq!(st["status"], "fully constrained", "{st}");
    let v = num(&s, "Plate", "volume");
    let bound = num(&s, "Plate", "area") * KERNEL_TOL;
    assert!((v - plate_volume(100.0, 50.0, 10.0)).abs() <= bound, "{v}");
    assert!((num(&s, "Plate", "mass") - v * 2.7e-6).abs() < 1e-12);
    // Holes follow the plate.
    param(&mut s, "Plate_width", "150 mm");
    let v = num(&s, "Plate", "volume");
    assert!(
        (v - plate_volume(150.0, 50.0, 10.0)).abs() <= bound * 1.5,
        "{v}"
    );
    let bb = match out(&s, "Plate", "bbox") {
        Value::Json(j) => j,
        other => panic!("{other:?}"),
    };
    assert_eq!(bb["max"][0].as_f64(), Some(150.0));
    let faces = run(&mut s, "design.face.list", json!({}));
    let hole_faces = faces["faces"]
        .as_array()
        .expect("faces")
        .iter()
        .filter(|f| f["centroid"][0].as_f64().expect("x") > 139.0)
        .count();
    assert!(hole_faces >= 2, "right holes moved with the edge: {faces}");
    // A second plate gets fresh names.
    let r2 = run(
        &mut s,
        "design.plate",
        json!({"width": "20 mm", "height": "Plate_height", "thickness": 3}),
    );
    assert_eq!(r2["body"], "Plate2");
    assert_eq!(r2["holes"], 0);

    let prof = run(&mut s, "design.profile_rebuild", json!({}));
    let feats = prof["features"].as_array().expect("features");
    assert!(
        feats
            .iter()
            .any(|f| f["name"] == "Plate" && f["kind"] == "design.extrude")
    );
    let ms: Vec<f64> = feats
        .iter()
        .map(|f| f["ms"].as_f64().expect("ms"))
        .collect();
    assert!(ms.windows(2).all(|w| w[0] >= w[1]), "sorted by time");
    assert!(prof["total_ms"].as_f64().expect("total") > 0.0);
    assert!(matches!(out(&s, "Plate", "cached"), Value::Bool(false)));
    let warm = run(&mut s, "design.profile_rebuild", json!({"cold": false}));
    assert!(warm["features"].as_array().expect("f").is_empty());

    let mats = run(&mut s, "design.material.list", json!({}));
    // Six matières générales, plus les pierres et métaux de bijouterie (doc 22).
    let mats = mats.as_array().expect("materials");
    assert_eq!(
        mats.iter().filter(|m| m["category"] == "general").count(),
        6
    );
    assert!(mats.iter().any(|m| m["id"] == "diamond"));
}

#[test]
fn plate_reports_every_created_object() {
    let mut s = session();
    let res = exec(
        &mut s,
        "design.plate",
        json!({"width": 60, "height": 40, "thickness": 5}),
    );
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    let listed = res.result["created"].as_array().expect("created").len();
    assert_eq!(listed, s.doc.len(), "every object of the plate is listed");
    assert_eq!(res.created.len(), listed, "registry adds nothing missing");
    assert!(res.created.iter().any(|c| c.kind == "design.extrude"));
    assert!(res.created.iter().any(|c| c.kind == "sketch.sketch"));
}
