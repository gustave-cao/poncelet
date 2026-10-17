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
