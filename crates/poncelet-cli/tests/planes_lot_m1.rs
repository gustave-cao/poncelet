//! Lot M1 du doc 19 (ADR-0034) : constructeur de plans depuis la ligne de commande —
//! plan médian entre deux faces, redéfinition en place, aperçu à blanc.

use std::process::Command;

fn poncelet(args: &[&str]) -> serde_json::Value {
    let mut all = vec!["--json"];
    all.extend_from_slice(args);
    let out = Command::new(env!("CARGO_BIN_EXE_poncelet-cli"))
        .args(&all)
        .output()
        .expect("run");
    assert!(
        out.status.success(),
        "poncelet-cli {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if out.stdout.iter().all(u8::is_ascii_whitespace) {
        return serde_json::Value::Null;
    }
    serde_json::from_slice(&out.stdout).expect("json output")
}

#[test]
fn midplane_then_redefined_in_place_from_the_command_line() {
    let dir = tempfile::tempdir().expect("tmp");
    let doc = dir.path().join("plans.gustaveproj");
    let d = doc.to_str().expect("utf8");
    let run =
        |op: &str, p: serde_json::Value| poncelet(&["run", op, "-d", d, "-p", &p.to_string()]);
    poncelet(&["new", d]);
    run(
        "design.plate",
        serde_json::json!({"width": 100, "height": 60, "thickness": "10 mm"}),
    );
    let mid = run(
        "design.plane",
        serde_json::json!({"method": "midplane", "face": "Plate/start", "face2": "Plate/end"}),
    );
    assert_eq!(mid["result"]["name"], "Plane1", "{mid}");
    let z = |r: &serde_json::Value| r["result"]["geometry"]["origin"][2].as_f64().expect("z");
    let normal = mid["result"]["geometry"]["normal"].clone();
    assert_eq!(normal, serde_json::json!([0.0, 0.0, 1.0]), "{mid}");
    let z_mid = z(&mid);
    // Aperçu à blanc d'une redéfinition : rien n'est écrit.
    let preview = poncelet(&[
        "run",
        "design.plane",
        "-d",
        d,
        "--dry-run",
        "-p",
        r#"{"replace":"Plane1","base":"XY","distance":"40 mm"}"#,
    ]);
    assert_eq!(preview["dry_run"], true);
    // Redéfinition en place : même nom, nouvelle méthode.
    let r = run(
        "design.plane",
        serde_json::json!({"replace": "Plane1", "base": "XY", "distance": "40 mm"}),
    );
    assert_eq!(r["result"]["name"], "Plane1");
    assert_eq!(z(&r), 40.0, "{r}");
    let objects = run("core.object.list", serde_json::json!({}));
    let planes = objects.to_string().matches("design.plane").count();
    assert!(planes >= 1, "{objects}");
    assert!(!objects.to_string().contains("Plane2"), "{objects}");
    assert!((z_mid - 5.0).abs() < 1e-9, "{z_mid}");
}
