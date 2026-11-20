//! Lot BJ (doc 22, ADR-0040) : bijouterie depuis la ligne de commande — estimer une
//! pierre avant l'achat, la créer, la sertir, changer la pierre, exporter le métal en STL.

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
fn estimate_create_set_and_export_a_stone_from_the_command_line() {
    let dir = tempfile::tempdir().expect("tmp");
    let doc = dir.path().join("bague.gustaveproj");
    let d = doc.to_str().expect("utf8");
    poncelet(&["new", d]);

    let e = poncelet(&[
        "run",
        "design.gem.estimate",
        "-d",
        d,
        "-p",
        r#"{"cut":"ovale","length":7,"width":5,"material":"saphir"}"#,
    ]);
    assert_eq!(e["result"]["calibrated"][0]["label"], "7×5");
    assert!(e["result"]["carats_trade"].as_f64().expect("ct") > 0.5);
    let inv = poncelet(&[
        "run",
        "design.gem.estimate",
        "-d",
        d,
        "-p",
        r#"{"cut":"round","carats":1}"#,
    ]);
    let mm = inv["result"]["length"].as_f64().expect("mm");
    assert!((mm - 6.45).abs() < 0.15, "{mm}");

    poncelet(&[
        "run",
        "design.gem",
        "-d",
        d,
        "-p",
        r#"{"cut":"round","diameter":6.5}"#,
    ]);
    let set = poncelet(&[
        "run",
        "design.setting",
        "-d",
        d,
        "-p",
        r#"{"gem":"Gem1","style":"prong","prongs":6,"material":"platinum-950"}"#,
    ]);
    assert_eq!(set["result"]["name"], "Setting1");
    poncelet(&[
        "run",
        "core.property.set",
        "-d",
        d,
        "-p",
        r#"{"object":"Gem1","key":"length","value":"7 mm"}"#,
    ]);
    poncelet(&["check", "-d", d]);
    let stl = dir.path().join("chaton.stl");
    poncelet(&[
        "run",
        "design.export",
        "-d",
        d,
        "-p",
        &serde_json::json!({"body": "Setting1", "path": stl.to_str().expect("utf8")}).to_string(),
    ]);
    assert!(std::fs::metadata(&stl).expect("stl").len() > 1000);
    // Pour la fonte : l'état ouvert (avant sertissage), sans la pierre, sans changer la
    // pièce ; puis la pièce elle-même passée à l'état ouvert.
    let cast = dir.path().join("fonte.stl");
    let r = poncelet(&[
        "run",
        "design.export",
        "-d",
        d,
        "-p",
        &serde_json::json!({"path": cast.to_str().expect("utf8"),
                            "setting_state": "ouvert", "exclude_stones": true})
        .to_string(),
    ]);
    assert_eq!(r["result"]["setting_state"], "open");
    assert_eq!(r["result"]["stones_left_out"], serde_json::json!(["Gem1"]));
    assert!(
        std::fs::metadata(&cast).expect("stl").len()
            > std::fs::metadata(&stl).expect("stl").len() / 2
    );
    let st = poncelet(&[
        "run",
        "design.setting.state",
        "-d",
        d,
        "-p",
        r#"{"state":"open"}"#,
    ]);
    assert_eq!(st["result"]["changed"], serde_json::json!(["Setting1"]));
    poncelet(&["check", "-d", d]);
    let ops = poncelet(&["ops", "list"]);
    let text = ops.to_string();
    for id in [
        "design.gem",
        "design.gem.estimate",
        "design.gem.cuts",
        "design.setting",
        "design.setting.state",
    ] {
        assert!(text.contains(id), "{id} missing from ops list");
    }
}
