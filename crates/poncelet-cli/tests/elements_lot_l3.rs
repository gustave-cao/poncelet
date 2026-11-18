//! Lot L3 du doc 19 (ADR-0032 révisé, doc 21) : éléments enregistrés depuis la ligne de
//! commande — gabarit paramétrique, repères sur arête, gestion de la bibliothèque,
//! partage par Cuvier.

use serde_json::json;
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

fn op(doc: &str, name: &str, params: serde_json::Value) -> serde_json::Value {
    poncelet(&["run", name, "-d", doc, "-p", &params.to_string()])
}

/// A part with a plate whose thickness is the parameter `t` (5 mm), and a host plate
/// 100 × 60 × 4; returns (source, host).
fn parts(dir: &std::path::Path) -> (String, String) {
    let src = dir.join("patte.gustaveproj");
    let src = src.to_str().expect("utf8").to_string();
    poncelet(&["new", &src]);
    op(
        &src,
        "core.parameter.set",
        json!({"name": "t", "value": "5 mm"}),
    );
    op(
        &src,
        "design.plate",
        json!({"name": "Patte", "width": 40, "height": 20, "thickness": "t"}),
    );
    let host = dir.join("boitier.gustaveproj");
    let host = host.to_str().expect("utf8").to_string();
    poncelet(&["new", &host]);
    op(
        &host,
        "design.plate",
        json!({"name": "Fond", "width": 100, "height": 60, "thickness": 4}),
    );
    (src, host)
}

fn volume(doc: &str) -> f64 {
    let mass = poncelet(&["run", "design.mass_properties", "-d", doc]);
    mass["result"]["bodies"][0]["volume_mm3"]
        .as_f64()
        .expect("volume")
}

#[test]
fn a_template_is_saved_and_inserted_with_its_parameters() {
    let dir = tempfile::tempdir().expect("tmp");
    let lib = dir.path().join("elements");
    let lib_s = lib.to_str().expect("utf8");
    let (src, host) = parts(dir.path());
    let saved = op(
        &src,
        "design.element.save",
        json!({"body": "Patte", "name": "Patte réglable", "dir": lib_s,
               "nature": "template", "parameters": [{"name": "t", "min": 1, "max": 20}]}),
    );
    assert_eq!(saved["result"]["nature"], "template");
    let path = saved["result"]["path"].as_str().expect("path").to_string();
    op(
        &host,
        "design.element",
        json!({"element": path, "face": "Fond/end", "name": "Patte1",
               "parameters": {"t": 12}}),
    );
    let v = volume(&host);
    assert!(
        (v - (100.0 * 60.0 * 4.0 + 40.0 * 20.0 * 12.0)).abs() < 1.0,
        "{v}"
    );
}

#[test]
fn an_element_is_classified_shared_and_installed_from_the_command_line() {
    let dir = tempfile::tempdir().expect("tmp");
    let lib = dir.path().join("elements");
    let other = dir.path().join("autre");
    let archive = dir.path().join("partage").join("patte.cuvpkg");
    let lib_s = lib.to_str().expect("utf8");
    let (src, host) = parts(dir.path());
    let saved = op(
        &src,
        "design.element.save",
        json!({"body": "Patte", "name": "Patte", "dir": lib_s}),
    );
    let path = saved["result"]["path"].as_str().expect("path").to_string();
    let d = op(
        &host,
        "design.element.describe",
        json!({"element": path, "category": "Fixations"}),
    );
    assert_eq!(d["result"]["version"], "1.0.1");
    let l = op(
        &host,
        "design.element.list",
        json!({"dirs": [lib_s], "category": "fixations"}),
    );
    assert_eq!(l["result"]["categories"], json!(["Fixations"]));
    let sh = op(
        &host,
        "design.element.share",
        json!({"element": path, "license": "CC-BY-4.0", "authors": ["Camille"],
               "output": archive}),
    );
    assert_eq!(sh["result"]["license"], "CC-BY-4.0");
    let i = op(
        &host,
        "design.element.install",
        json!({"archive": archive, "dir": other, "allow_unsigned": true}),
    );
    let installed = i["result"]["path"].as_str().expect("path").to_string();
    op(
        &host,
        "design.element",
        json!({"element": installed, "face": "Fond/end", "name": "Patte1"}),
    );
    let v = volume(&host);
    assert!(
        (v - (100.0 * 60.0 * 4.0 + 40.0 * 20.0 * 5.0)).abs() < 1.0,
        "{v}"
    );
    // Supprimer est destructif : la ligne de commande demande `--yes`.
    poncelet(&[
        "run",
        "design.element.delete",
        "-d",
        &host,
        "--yes",
        "-p",
        &json!({"element": path}).to_string(),
    ]);
    assert!(!std::path::Path::new(&path).exists());
}
