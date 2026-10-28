//! Lot L2 du doc 19 (ADR-0033) : vissage en assemblage depuis la ligne de commande
//! (`design.fasten.plan`, `design.fasten`, `design.fastener.insert`,
//! `design.assembly.bom`).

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
fn screw_into_a_tapped_hole_from_the_command_line() {
    let dir = tempfile::tempdir().expect("tmp");
    let part = dir.path().join("socle.gustave");
    let p = part.to_str().expect("utf8");
    poncelet(&["new", p]);
    let on_part = |op: &str, params: &str| json(&["run", op, "-d", p, "-p", params]);
    on_part("sketch.create", r#"{"name":"B"}"#);
    on_part(
        "sketch.rectangle",
        r#"{"sketch":"B","corner":[0,0],"width":"40 mm","height":"40 mm"}"#,
    );
    on_part("design.extrude", r#"{"profile":"B","distance":"20 mm"}"#);
    on_part(
        "design.hole",
        r#"{"face":"Extrude1/end","positions":[[10,20],[30,20]],"hole_type":"tapped","size":"M6","depth":"15 mm"}"#,
    );
    let asm = dir.path().join("vissage.gustaveproj");
    let d = asm.to_str().expect("utf8");
    poncelet(&["new", d]);
    let ops = poncelet(&["ops", "list"]);
    for op in [
        "design.fasten",
        "design.fasten.plan",
        "design.fastener.insert",
        "design.assembly.bom",
    ] {
        assert!(ops.contains(op), "{op} missing");
    }
    let run = |op: &str, params: &str| json(&["run", op, "-d", d, "-p", params]);
    let path_json = serde_json::to_string(p).expect("json");
    run(
        "design.occurrence.insert",
        &format!(r#"{{"path":{path_json}}}"#),
    );
    let plan = run(
        "design.fasten.plan",
        r#"{"occurrence":"socle1","hole":"Hole1"}"#,
    );
    assert_eq!(plan["result"]["proposed_size"], "M6", "{plan}");
    let r = run(
        "design.fasten",
        r#"{"occurrence":"socle1","hole":"Hole1","length":10,"washer":true}"#,
    );
    assert_eq!(
        r["result"]["screws"].as_array().map(Vec::len),
        Some(2),
        "{r}"
    );
    run(
        "design.fastener.insert",
        r#"{"family":"iso4032","size":"M6"}"#,
    );
    let bom = run("design.assembly.bom", "{}");
    let lines = bom["result"]["lines"].as_array().expect("lines");
    let summary: Vec<(String, u64)> = lines
        .iter()
        .map(|l| {
            (
                l["component"].as_str().expect("component").to_string(),
                l["quantity"].as_u64().expect("quantity"),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("socle".to_string(), 1),
            ("ISO4032_M6".to_string(), 1),
            ("ISO4762_M6x10".to_string(), 2),
            ("ISO7089_M6".to_string(), 2),
        ],
        "{bom}"
    );
    poncelet(&["check", "-d", d]);
}
