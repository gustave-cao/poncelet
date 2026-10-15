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
