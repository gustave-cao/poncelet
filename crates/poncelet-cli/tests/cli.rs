//! End-to-end test of the `poncelet-cli` binary.

use std::process::Command;

fn poncelet(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_poncelet-cli"))
        .args(args)
        .output()
        .expect("run");
    assert!(
        out.status.success(),
        "poncelet-cli {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn json(args: &[&str]) -> serde_json::Value {
    let mut all = vec!["--json"];
    all.extend_from_slice(args);
    serde_json::from_str(&poncelet(&all)).expect("json output")
}

#[test]
fn build_a_plate_and_export_3mf_from_the_command_line() {
    let dir = tempfile::tempdir().expect("tmp");
    let doc = dir.path().join("plate.gustaveproj");
    let d = doc.to_str().expect("utf8");
    poncelet(&["new", d]);
    let ops = poncelet(&["ops", "list"]);
    for op in [
        "design.extrude",
        "design.revolve",
        "design.plate",
        "design.export",
        "design.face.list",
        "design.profile_rebuild",
    ] {
        assert!(ops.contains(op), "{op} missing");
    }
    poncelet(&[
        "run",
        "design.plate",
        "-d",
        d,
        "-p",
        r#"{"width":120,"height":60,"thickness":"8 mm","hole_diameter":"6.5 mm"}"#,
    ]);
    // Parameters are ordinary parameters: change one from the command line.
    poncelet(&[
        "run",
        "core.parameter.set",
        "-d",
        d,
        "-p",
        r#"{"name":"Plate_thickness","value":"10 mm","unit":"mm"}"#,
    ]);
    let mass = json(&["run", "design.mass_properties", "-d", d]);
    let b = &mass["result"]["bodies"][0];
    assert_eq!(b["body"], "Plate");
    let v = b["volume_mm3"].as_f64().expect("volume");
    let exact = 120.0 * 60.0 * 10.0 - 4.0 * std::f64::consts::PI * 3.25 * 3.25 * 10.0;
    assert!((v - exact).abs() < 10.0, "{v} vs {exact}");

    let out = dir.path().join("plate.3mf");
    let res = json(&[
        "run",
        "design.export",
        "-d",
        d,
        "-p",
        &format!(r#"{{"path":{:?}}}"#, out),
    ]);
    assert_eq!(res["result"]["format"], "3mf");
    let bytes = std::fs::read(&out).expect("3mf written");
    assert!(bytes.starts_with(b"PK"), "3MF is a ZIP package");
    assert!(bytes.len() > 1000);

    let faces = json(&["run", "design.face.list", "-d", d]);
    assert!(
        faces["result"]["faces"]
            .as_array()
            .expect("faces")
            .iter()
            .any(|f| f["id"] == "Plate/end")
    );
    poncelet(&["check", "-d", d]);
}

#[test]
fn errors_exit_with_a_message() {
    let dir = tempfile::tempdir().expect("tmp");
    let doc = dir.path().join("bad.gustave");
    let d = doc.to_str().expect("utf8");
    poncelet(&["new", d]);
    poncelet(&["run", "sketch.create", "-d", d, "-p", r#"{"name":"S"}"#]);
    poncelet(&[
        "run",
        "sketch.add_line",
        "-d",
        d,
        "-p",
        r#"{"sketch":"S","start":[0,0],"end":[10,0]}"#,
    ]);
    let out = Command::new(env!("CARGO_BIN_EXE_poncelet-cli"))
        .args([
            "run",
            "design.extrude",
            "-d",
            d,
            "-p",
            r#"{"profile":"S","distance":5}"#,
        ])
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("open loop near"), "{err}");
}

#[test]
fn step_export_and_import_from_the_command_line() {
    let dir = tempfile::tempdir().expect("tmp");
    let doc = dir.path().join("plate.gustaveproj");
    let d = doc.to_str().expect("utf8");
    poncelet(&["new", d]);
    let ops = poncelet(&["ops", "list"]);
    assert!(ops.contains("design.import"));
    poncelet(&[
        "run",
        "design.plate",
        "-d",
        d,
        "-p",
        r#"{"width":60,"height":40,"thickness":5,"hole_diameter":5}"#,
    ]);
    let step = dir.path().join("plate.step");
    let params = format!(r#"{{"path":{:?}}}"#, step);
    // Dry run: the result is computed, nothing is written.
    let dry = json(&["run", "design.export", "-d", d, "-p", &params, "--dry-run"]);
    assert_eq!(dry["dry_run"], true);
    assert_eq!(dry["result"]["format"], "step");
    assert!(!step.exists());
    let res = json(&["run", "design.export", "-d", d, "-p", &params]);
    assert!(res["result"]["brep_faces"].as_u64().expect("faces") > 6);
    let text = std::fs::read_to_string(&step).expect("STEP written");
    assert!(text.starts_with("ISO-10303-21;"));
    assert!(text.contains("MANIFOLD_SOLID_BREP('Plate'"));

    // Import into a new document.
    let doc2 = dir.path().join("imported.gustaveproj");
    let d2 = doc2.to_str().expect("utf8");
    poncelet(&["new", d2]);
    let imp = format!(r#"{{"path":{:?},"name":"Copy"}}"#, step);
    let dry = json(&["run", "design.import", "-d", d2, "-p", &imp, "--dry-run"]);
    assert_eq!(dry["result"]["bodies"][0]["name"], "Copy");
    let bodies = json(&["run", "design.body.list", "-d", d2]);
    assert_eq!(
        bodies["result"],
        serde_json::json!([]),
        "dry run kept nothing"
    );
    json(&["run", "design.import", "-d", d2, "-p", &imp]);
    let mass = json(&["run", "design.mass_properties", "-d", d2]);
    let b = &mass["result"]["bodies"][0];
    assert_eq!(b["body"], "Copy");
    let orig = json(&["run", "design.mass_properties", "-d", d]);
    let v0 = orig["result"]["bodies"][0]["volume_mm3"]
        .as_f64()
        .expect("v0");
    let v1 = b["volume_mm3"].as_f64().expect("v1");
    assert!((v0 - v1).abs() < 1e-6 * v0, "{v0} vs {v1}");
    poncelet(&["check", "-d", d2]);
}

#[test]
fn mesh_export_and_import_from_the_command_line() {
    let dir = tempfile::tempdir().expect("tmp");
    let doc = dir.path().join("plate.gustaveproj");
    let d = doc.to_str().expect("utf8");
    poncelet(&["new", d]);
    poncelet(&[
        "run",
        "design.plate",
        "-d",
        d,
        "-p",
        r#"{"width":60,"height":40,"thickness":5,"hole_diameter":5}"#,
    ]);
    let orig = json(&["run", "design.mass_properties", "-d", d]);
    let v0 = orig["result"]["bodies"][0]["volume_mm3"]
        .as_f64()
        .expect("v0");
    for ext in ["stl", "obj", "3mf", "glb"] {
        let file = dir.path().join(format!("plate.{ext}"));
        json(&[
            "run",
            "design.export",
            "-d",
            d,
            "-p",
            &format!(r#"{{"path":{:?}}}"#, file),
        ]);
        let doc2 = dir.path().join(format!("imported-{ext}.gustaveproj"));
        let d2 = doc2.to_str().expect("utf8");
        poncelet(&["new", d2]);
        let imp = format!(r#"{{"path":{:?},"name":"Copy"}}"#, file);
        json(&["run", "design.import", "-d", d2, "-p", &imp]);
        let mass = json(&["run", "design.mass_properties", "-d", d2]);
        let b = &mass["result"]["bodies"][0];
        assert_eq!(b["body"], "Copy", "{ext}");
        let v1 = b["volume_mm3"].as_f64().expect("v1");
        assert!((v0 - v1).abs() < 1e-4 * v0, "{ext}: {v0} vs {v1}");
        poncelet(&["check", "-d", d2]);
    }
}

#[test]
fn fillet_chamfer_and_repair_from_the_command_line() {
    let dir = tempfile::tempdir().expect("tmp");
    let doc = dir.path().join("rounded.gustaveproj");
    let d = doc.to_str().expect("utf8");
    poncelet(&["new", d]);
    let ops = poncelet(&["ops", "list"]);
    for op in [
        "design.edge.list",
        "design.fillet",
        "design.chamfer",
        "design.repair.list",
        "design.repair",
    ] {
        assert!(ops.contains(op), "{op} missing");
    }
    let describe = json(&["ops", "describe", "design.fillet"]);
    assert!(describe.to_string().contains("radius"), "{describe}");
    poncelet(&[
        "run",
        "design.plate",
        "-d",
        d,
        "-p",
        r#"{"width":80,"height":50,"thickness":10,"hole_diameter":8}"#,
    ]);
    // Edges of the top face: 4 straight outer edges and 4 closed hole rims.
    let top = json(&[
        "run",
        "design.edge.list",
        "-d",
        d,
        "-p",
        r#"{"face":"Plate/end"}"#,
    ]);
    let edges = top["result"]["edges"].as_array().expect("edges");
    assert_eq!(edges.len(), 8, "{top}");
    assert_eq!(edges.iter().filter(|e| e["closed"] == true).count(), 4);
    // Preview, then round every edge of the top face (the document is saved between
    // calls: the references go through the file).
    let p = r#"{"faces":["Plate/end"],"radius":"1.5 mm"}"#;
    let dry = json(&["run", "design.fillet", "-d", d, "-p", p, "--dry-run"]);
    assert_eq!(dry["dry_run"], true);
    let bodies = json(&["run", "design.body.list", "-d", d]);
    assert_eq!(bodies["result"][0]["tip"], "Plate", "dry run kept nothing");
    let r = json(&["run", "design.fillet", "-d", d, "-p", p]);
    assert_eq!(r["result"]["name"], "Fillet1");
    assert_eq!(r["result"]["edges"].as_array().expect("edges").len(), 8);
    let mass = |d: &str| {
        json(&["run", "design.mass_properties", "-d", d])["result"]["bodies"][0]["volume_mm3"]
            .as_f64()
            .expect("volume")
    };
    let v1 = mass(d);
    // A parameter change rebuilds the fillet from the stored references.
    poncelet(&[
        "run",
        "core.parameter.set",
        "-d",
        d,
        "-p",
        r#"{"name":"Plate_thickness","value":"12 mm","unit":"mm"}"#,
    ]);
    let v2 = mass(d);
    let hole = std::f64::consts::PI * 16.0;
    assert!(
        (v2 - v1 - 2.0 * (80.0 * 50.0 - 4.0 * hole)).abs() < 5.0,
        "{v1} → {v2}"
    );
    // Chamfer one bottom edge, 2 mm on the bottom face at 30°.
    let bottom = json(&[
        "run",
        "design.edge.list",
        "-d",
        d,
        "-p",
        r#"{"face":"Plate/start"}"#,
    ]);
    let straight = bottom["result"]["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .find(|e| e["closed"] == false)
        .and_then(|e| e["id"].as_str())
        .expect("straight edge")
        .to_string();
    let p = serde_json::json!({
        "edges": [straight],
        "distance": 2,
        "angle": 30,
        "reference_face": "Plate/start",
    })
    .to_string();
    let r = json(&["run", "design.chamfer", "-d", d, "-p", &p]);
    assert_eq!(r["result"]["operation"], "chamfer");
    let list = json(&["run", "design.repair.list", "-d", d]);
    assert_eq!(list["result"]["needs_repair"], 0, "{list}");
    poncelet(&["check", "-d", d]);
    let step = dir.path().join("rounded.step");
    let params = format!(r#"{{"path":{:?}}}"#, step);
    json(&["run", "design.export", "-d", d, "-p", &params]);
    let text = std::fs::read_to_string(&step).expect("STEP written");
    assert!(text.contains("MANIFOLD_SOLID_BREP"));
    // A repair of a reference that does not exist fails with the reason.
    let out = Command::new(env!("CARGO_BIN_EXE_poncelet-cli"))
        .args([
            "run",
            "design.repair",
            "-d",
            d,
            "-p",
            r#"{"feature":"Fillet1","reference":5}"#,
        ])
        .output()
        .expect("run");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("does not exist"));
}

/// Rollback bar from the command line: plate → fillet; roll back before the fillet,
/// insert a pocket, roll forward: the fillet rebuilds on the pocketed plate.
#[test]
fn insert_a_pocket_before_a_fillet_from_the_command_line() {
    let dir = tempfile::tempdir().expect("tmp");
    for name in ["part.gustave", "part.gustaveproj"] {
        let doc = dir.path().join(name);
        let d = doc.to_str().expect("utf8");
        let run = |op: &str, p: &str| json(&["run", op, "-d", d, "-p", p]);
        poncelet(&["new", d]);
        run(
            "design.plate",
            r#"{"width":100,"height":60,"thickness":"10 mm"}"#,
        );
        run(
            "design.fillet",
            r#"{"faces":["Plate/end"],"radius":"2 mm"}"#,
        );
        let full = run("design.mass_properties", "{}")["result"]["bodies"][0]["volume_mm3"]
            .as_f64()
            .expect("volume");
        let bar = run("core.rollback.set", r#"{"position":"Fillet1"}"#);
        assert_eq!(bar["result"]["rolled_back"], serde_json::json!(["Fillet1"]));
        // Each command is a new process: the bar was saved with the document.
        run("sketch.create", r#"{"name":"Pocket"}"#);
        run(
            "sketch.rectangle",
            r#"{"sketch":"Pocket","width":"30 mm","height":"20 mm","corner":[35,20]}"#,
        );
        let cut = run(
            "design.extrude",
            r#"{"profile":"Pocket","distance":"4 mm","plane_offset":"10 mm","direction":"reverse","operation":"cut"}"#,
        );
        let cut_name = cut["result"]["name"].as_str().expect("name").to_string();
        let list = run("core.object.list", "{}");
        let order: Vec<&str> = list["result"]
            .as_array()
            .expect("list")
            .iter()
            .filter_map(|o| o["name"].as_str())
            .collect();
        assert_eq!(order.last(), Some(&"Fillet1"), "{order:?}");
        assert_eq!(order[order.len() - 2], cut_name, "{order:?}");
        let summary = poncelet(&["summary", "-d", d, "--markdown"]);
        assert!(
            summary.contains("Rollback bar before **Fillet1**"),
            "{summary}"
        );

        run("core.rollback.set", r#"{"position":"end"}"#);
        let bodies = run("design.body.list", "{}");
        assert_eq!(
            bodies["result"][0]["features"],
            serde_json::json!(["Plate", cut_name, "Fillet1"]),
            "{bodies}"
        );
        let v = run("design.mass_properties", "{}")["result"]["bodies"][0]["volume_mm3"]
            .as_f64()
            .expect("volume");
        // The pocket removes 30 × 20 × 4 mm³, and its rim is rounded too: the fillet takes
        // every edge of the top face, re-resolved on the new solid (convex rim of 100 mm:
        // (1 − π/4)·r² per mm; facets within the kernel tolerance).
        let rim = (1.0 - std::f64::consts::PI / 4.0) * 4.0 * 100.0;
        let removed = full - v;
        assert!((removed - 2400.0 - rim).abs() < 10.0, "{removed}");
        poncelet(&["check", "-d", d]);
    }
}

#[test]
fn shell_holes_and_pattern_from_the_command_line() {
    let dir = tempfile::tempdir().expect("tmp");
    let doc = dir.path().join("box.gustaveproj");
    let d = doc.to_str().expect("utf8");
    let run = |op: &str, p: &str| json(&["run", op, "-d", d, "-p", p]);
    poncelet(&["new", d]);
    let ops = poncelet(&["ops", "list"]);
    for op in [
        "design.plane",
        "design.axis",
        "design.point",
        "design.shell",
        "design.hole",
        "design.pattern",
        "design.mirror",
        "design.delete",
        "design.visibility.set",
    ] {
        assert!(ops.contains(op), "{op} missing");
    }
    run(
        "design.plate",
        r#"{"width":100,"height":60,"thickness":"10 mm"}"#,
    );
    let shell = run(
        "design.shell",
        r#"{"faces":["Plate/end"],"thickness":"2 mm"}"#,
    );
    assert_eq!(shell["result"]["created"][0]["kind"], "design.shell");
    // Preview: nothing is written.
    let preview = json(&[
        "run",
        "design.hole",
        "-d",
        d,
        "--dry-run",
        "-p",
        r#"{"face":"Plate/start","positions":[[20,-30]],"size":"M6","extent":"through_all"}"#,
    ]);
    assert_eq!(preview["dry_run"], true);
    let hole = run(
        "design.hole",
        r#"{"face":"Plate/start","positions":[[20,-30]],"size":"M6","extent":"through_all"}"#,
    );
    assert_eq!(hole["result"]["name"], "Hole1");
    assert_eq!(hole["result"]["details"]["hole_diameter"], "6.6 mm");
    assert_eq!(
        hole["result"]["details"]["hole_axes"][0]["direction"],
        serde_json::json!([0.0, 0.0, 1.0]),
        "{hole}"
    );
    run(
        "design.pattern",
        r#"{"seeds":["Hole1"],"direction":"X","count":3,"spacing":"30 mm"}"#,
    );
    let v = run("design.mass_properties", "{}")["result"]["bodies"][0]["volume_mm3"]
        .as_f64()
        .expect("volume");
    let exact =
        100.0 * 60.0 * 10.0 - 96.0 * 56.0 * 8.0 - 3.0 * std::f64::consts::PI * 3.3 * 3.3 * 2.0;
    assert!((v - exact).abs() < 0.01 * exact, "{v} vs {exact}");
    let faces = run("design.face.list", "{}");
    assert!(
        faces["result"]["faces"]
            .as_array()
            .expect("faces")
            .iter()
            .any(|f| f["id"] == "Pattern1/i2(Hole1/rev[1:4])"),
        "{faces}"
    );
    // Deleting the pattern (destructive: confirmed with --yes) leaves the single hole.
    let del = json(&[
        "run",
        "design.delete",
        "-d",
        d,
        "--yes",
        "-p",
        r#"{"feature":"Pattern1"}"#,
    ]);
    assert_eq!(del["result"]["deleted"], serde_json::json!(["Pattern1"]));
    let v1 = run("design.mass_properties", "{}")["result"]["bodies"][0]["volume_mm3"]
        .as_f64()
        .expect("volume");
    let hole = std::f64::consts::PI * 3.3 * 3.3 * 2.0;
    assert!((v1 - v - 2.0 * hole).abs() < 0.02 * hole, "{v1} {v}");
    // Visibilité enregistrée dans le document (relue à l'appel suivant).
    let vis = run(
        "design.visibility.set",
        r#"{"objects":["Hole1"],"hidden":true}"#,
    );
    assert_eq!(
        vis["result"]["changed"],
        serde_json::json!(["Plate"]),
        "{vis}"
    );
    let bodies = run("design.body.list", "{}");
    assert_eq!(bodies["result"][0]["hidden"], true, "{bodies}");
    let again = run(
        "design.visibility.set",
        r#"{"objects":["Plate"],"hidden":true}"#,
    );
    assert_eq!(again["result"]["changed"], serde_json::json!([]));
    poncelet(&["check", "-d", d]);
}

#[test]
fn threads_from_the_command_line() {
    let dir = tempfile::tempdir().expect("tmp");
    let doc = dir.path().join("fitting.gustaveproj");
    let d = doc.to_str().expect("utf8");
    let run = |op: &str, p: &str| json(&["run", op, "-d", d, "-p", p]);
    poncelet(&["new", d]);
    let ops = poncelet(&["ops", "list"]);
    for op in [
        "design.thread",
        "design.thread.check",
        "design.thread.report",
        "design.thread.sizes",
    ] {
        assert!(ops.contains(op), "{op} missing");
    }
    run(
        "design.plate",
        r#"{"width":40,"height":40,"thickness":"20 mm"}"#,
    );
    // Taraudage 1/4-20 UNC, puis filetage de l'alésage par design.thread.
    let hole = run(
        "design.hole",
        r#"{"face":"Plate/end","positions":[[20,20]],"hole_type":"tapped","size":"1/4-20 UNC","extent":"through_all"}"#,
    );
    let t = &hole["result"]["details"]["threads"][0];
    assert_eq!(t["designation"], "1/4-20 UNC-2B", "{hole}");
    assert_eq!(t["family"], "unc");
    let wall = t["faces"][0].as_str().expect("face").to_string();
    // Diamètre qui ne convient pas : code de sortie non nul, candidats cités.
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_poncelet-cli"))
        .args([
            "run",
            "design.thread",
            "-d",
            d,
            "-p",
            &format!(r#"{{"face":"{wall}","designation":"M10"}}"#),
        ])
        .output()
        .expect("run");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("needs repair") && err.contains("candidates"),
        "{err}"
    );
    let th = run(
        "design.thread",
        &format!(r#"{{"face":"{wall}","designation":"1/4-20 UNC-2B","representation":"modeled"}}"#),
    );
    assert_eq!(th["result"]["operation"], "thread", "{th}");
    assert_eq!(th["result"]["details"]["threads"][0]["kind"], "internal");
    let check = run("design.thread.check", "{}");
    assert_eq!(check["result"]["ok"], true, "{check}");
    let pair = run(
        "design.thread.check",
        r#"{"pair":["1/4-20 UNC-2A","Thread1"]}"#,
    );
    assert_eq!(pair["result"]["pairing"]["verdict"], "ok", "{pair}");
    let report = run("design.thread.report", r#"{"family":"g"}"#);
    assert_eq!(report["result"]["ok"], true, "{report}");
    assert_eq!(report["result"]["families"][0]["id"], "g");
    poncelet(&["check", "-d", d]);
}

#[test]
fn simple_assembly_from_the_command_line() {
    let dir = tempfile::tempdir().expect("tmp");
    let part = dir.path().join("plaque.gustave");
    let p = part.to_str().expect("utf8");
    poncelet(&["new", p]);
    poncelet(&[
        "run",
        "design.plate",
        "-d",
        p,
        "-p",
        r#"{"width":60,"height":40,"thickness":"8 mm","hole_diameter":"6.5 mm"}"#,
    ]);
    let asm = dir.path().join("assemblage.gustaveproj");
    let d = asm.to_str().expect("utf8");
    let run = |op: &str, params: &str| json(&["run", op, "-d", d, "-p", params]);
    poncelet(&["new", d]);
    let ops = poncelet(&["ops", "list"]);
    for op in [
        "design.occurrence.insert",
        "design.mate",
        "design.assembly.status",
        "design.interference",
        "design.component.reload",
    ] {
        assert!(ops.contains(op), "{op} missing");
    }
    let path_json = serde_json::to_string(p).expect("json");
    run(
        "design.occurrence.insert",
        &format!(r#"{{"path":{path_json}}}"#),
    );
    run(
        "design.occurrence.insert",
        r#"{"component":"plaque","translate":[0,0,30]}"#,
    );
    let ents = run("design.occurrence.entities", r#"{"occurrence":"plaque2"}"#);
    assert!(
        ents["result"]["entities"]
            .as_array()
            .expect("entities")
            .iter()
            .any(|e| e["name"] == "Plate/end" && e["kind"] == "plane"),
        "{ents}"
    );
    let m = run(
        "design.mate",
        r#"{"mate":"plan","first":{"occurrence":"plaque1","face":"Plate/end"},"second":{"occurrence":"plaque2","face":"Plate/start"}}"#,
    );
    assert_eq!(m["result"]["mate"], "planar", "{m}");
    let st = run("design.assembly.status", "{}");
    let occ = &st["result"]["occurrences"][1];
    assert_eq!(occ["name"], "plaque2");
    assert_eq!(occ["dof"], 3, "{st}");
    let itf = run("design.interference", "{}");
    assert!(
        itf["result"]["interferences"]
            .as_array()
            .expect("list")
            .is_empty(),
        "{itf}"
    );
    // The plates rest on each other: the second one starts at the top of the first.
    let ents = run("design.occurrence.entities", r#"{"occurrence":"plaque2"}"#);
    let start = ents["result"]["entities"]
        .as_array()
        .expect("entities")
        .iter()
        .find(|e| e["name"] == "Plate/start")
        .expect("start face");
    assert!(
        (start["point"][2].as_f64().expect("z") - 8.0).abs() < 1e-9,
        "{start}"
    );
    assert!(
        (start["direction"][2].as_f64().expect("z") + 1.0).abs() < 1e-9,
        "{start}"
    );
    poncelet(&["check", "-d", d]);
}
