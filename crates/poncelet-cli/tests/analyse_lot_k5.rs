//! Lot K5 (ADR-0030) : `poncelet-cli analyse` sur un instantané conforme (code 0), sur un
//! instantané à défaut injecté (code 1) et sur un fichier qui n'en est pas un (code 2).

use gustave_api::ExecOptions;
use gustave_document::Document;
use poncelet_core::snapshot::privacy::Privacy;
use poncelet_core::snapshot::{AppInfo, CaptureInput, Snapshot};
use serde_json::json;
use std::path::Path;
use std::process::Command;

fn snapshot() -> Snapshot {
    let mut s = poncelet_core::session(Document::new("test"), "test");
    let reg = poncelet_core::registry();
    for (op, p) in [
        ("sketch.create", json!({"name": "Sketch1"})),
        (
            "sketch.rectangle",
            json!({"sketch": "Sketch1", "corner": [0, 0], "width": "40 mm", "height": "30 mm"}),
        ),
        (
            "design.extrude",
            json!({"profile": "Sketch1", "distance": "10 mm"}),
        ),
    ] {
        reg.execute(
            &mut s,
            op,
            p,
            ExecOptions {
                dry_run: false,
                confirmed: true,
            },
        )
        .unwrap_or_else(|e| panic!("{op}: {e}"));
    }
    Snapshot::capture(
        AppInfo::current("poncelet", env!("CARGO_PKG_VERSION")),
        &s.doc,
        &poncelet_core::features(),
        CaptureInput {
            reason: "manual".into(),
            ..CaptureInput::default()
        },
    )
}

fn analyse(path: &Path, extra: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_poncelet-cli"))
        .arg("analyse")
        .arg(path)
        .args(extra)
        .output()
        .expect("run poncelet-cli");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr),
    )
}

#[test]
fn analyse_reports_and_sets_the_exit_code() {
    let dir = tempfile::tempdir().expect("tempdir");
    let good = dir.path().join("bon.json");
    let snap = snapshot();
    snap.write(&good, &Privacy::default()).expect("write");
    let doc_out = dir.path().join("rejeu.gustaveproj");
    let (code, text) = analyse(&good, &["--document", doc_out.to_str().expect("utf-8")]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("reconstruction déterministe"), "{text}");
    assert!(text.contains("code de sortie 0"), "{text}");
    assert!(doc_out.exists(), "document written for Poncelet");

    // Défaut injecté : l'empreinte de la capture ne correspond plus au rejeu.
    let mut bad = snap.clone();
    for b in bad.expected.bodies.values_mut() {
        b.mesh = "ffffffffffffffff".into();
    }
    let bad_path = dir.path().join("mauvais.json");
    bad.write(&bad_path, &Privacy::default()).expect("write");
    let (code, text) = analyse(&bad_path, &[]);
    assert_eq!(code, 1, "{text}");
    assert!(
        text.contains("analyse.rebuild_differs_from_capture"),
        "{text}"
    );
    let (code, json) = analyse(&bad_path, &["--json"]);
    assert_eq!(code, 1);
    let v: serde_json::Value = serde_json::from_str(&json).expect("JSON report");
    assert!(
        v["findings"]
            .as_array()
            .expect("findings")
            .iter()
            .any(|f| f["code"] == "analyse.rebuild_differs_from_capture"
                && f["severity"] == "anomaly"),
        "{json}"
    );

    // Pas un instantané.
    let junk = dir.path().join("autre.json");
    std::fs::write(&junk, "{\"bonjour\": 1}").expect("write");
    let (code, text) = analyse(&junk, &[]);
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("n'est pas un instantané"), "{text}");
}
