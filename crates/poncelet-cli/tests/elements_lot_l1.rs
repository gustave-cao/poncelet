//! Lot L1 du doc 19 (ADR-0032) : éléments enregistrés depuis la ligne de commande —
//! enregistrer un corps, chercher dans la bibliothèque, insérer dans une autre pièce,
//! mettre à jour.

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
fn save_list_insert_and_update_an_element_from_the_command_line() {
    let dir = tempfile::tempdir().expect("tmp");
    let lib = dir.path().join("elements");
    let lib_s = lib.to_str().expect("utf8");
    let src = dir.path().join("patte.gustaveproj");
    let src_s = src.to_str().expect("utf8");
    poncelet(&["new", src_s]);
    poncelet(&[
        "run",
        "design.plate",
        "-d",
        src_s,
        "-p",
        r#"{"name":"Patte","width":40,"height":20,"thickness":5}"#,
    ]);
    let saved = poncelet(&[
        "run",
        "design.element.save",
        "-d",
        src_s,
        "-p",
        &serde_json::json!({"body": "Patte", "name": "Patte de fixation", "dir": lib_s,
                            "keywords": ["fixation"]})
        .to_string(),
    ]);
    let path = saved["result"]["path"].as_str().expect("path").to_string();
    assert!(path.ends_with("patte-de-fixation.cuvpkg"), "{path}");

    let host = dir.path().join("boitier.gustaveproj");
    let host_s = host.to_str().expect("utf8");
    poncelet(&["new", host_s]);
    poncelet(&[
        "run",
        "design.plate",
        "-d",
        host_s,
        "-p",
        r#"{"name":"Fond","width":100,"height":60,"thickness":4}"#,
    ]);
    let listed = poncelet(&[
        "run",
        "design.element.list",
        "-d",
        host_s,
        "-p",
        &serde_json::json!({"dirs": [lib_s], "query": "fixation"}).to_string(),
    ]);
    assert_eq!(listed["result"]["elements"][0]["path"], path.as_str());
    let inserted = poncelet(&[
        "run",
        "design.element",
        "-d",
        host_s,
        "-p",
        &serde_json::json!({"element": path, "face": "Fond/end", "name": "Patte1"}).to_string(),
    ]);
    assert_eq!(inserted["result"]["auto"]["result"], "merged");
    let mass = poncelet(&["run", "design.mass_properties", "-d", host_s]);
    let bodies = mass["result"]["bodies"].as_array().expect("bodies");
    assert_eq!(bodies.len(), 1, "{mass}");
    let v = bodies[0]["volume_mm3"].as_f64().expect("volume");
    assert!(
        (v - (100.0 * 60.0 * 4.0 + 40.0 * 20.0 * 5.0)).abs() < 1.0,
        "{v}"
    );
    let updated = poncelet(&[
        "run",
        "design.element.update",
        "-d",
        host_s,
        "-p",
        r#"{"feature":"Patte1"}"#,
    ]);
    assert_eq!(updated["result"]["changed"], false);
}
