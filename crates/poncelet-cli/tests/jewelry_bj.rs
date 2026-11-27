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

/// Doc 22 §3.7–3.8 : faire correspondre le modèle à sa pierre (mesures, ajustement sur
/// points, forme avancée) puis comparer (feuille 1:1, mire, gabarits 3D).
#[test]
fn match_the_model_to_a_real_stone_from_the_command_line() {
    let dir = tempfile::tempdir().expect("tmp");
    let doc = dir.path().join("pierre.gustaveproj");
    let d = doc.to_str().expect("utf8");
    poncelet(&["new", d]);
    // Un saphir ovale du commerce mesuré au pied à coulisse et pesé.
    poncelet(&[
        "run",
        "design.gem",
        "-d",
        d,
        "-p",
        r#"{"cut":"oval","length":7.05,"width":5.02,"material":"saphir","quality":"commercial","shoulders":2.4,"depth":3.6,"carats_measured":1.0}"#,
    ]);
    // Ajustement d'un contour sur 8 points (mm).
    let fit = poncelet(&[
        "run",
        "design.gem.fit_outline",
        "-d",
        d,
        "-p",
        r#"{"gem":"Gem1","points":[[3.6,0],[2.7,1.9],[0,2.52],[-2.7,1.9],[-3.6,0],[-2.7,-1.9],[0,-2.52],[2.7,-1.9]]}"#,
    ]);
    let l = fit["result"]["apply"]["length"].as_f64().expect("length");
    assert!((l - 7.2).abs() < 0.15, "{l}");
    assert!(fit["result"]["max_mm"].as_f64().expect("max") < 0.2);
    // Feuille 1:1, mire et gabarits.
    for (op, params) in [
        (
            "design.gem.print",
            format!(
                r#"{{"gem":"Gem1","path":"{}"}}"#,
                dir.path().join("o.pdf").display()
            ),
        ),
        (
            "design.gem.print",
            format!(
                r#"{{"gem":"Gem1","path":"{}","lang":"en"}}"#,
                dir.path().join("o.svg").display()
            ),
        ),
        (
            "design.gem.target",
            format!(r#"{{"path":"{}"}}"#, dir.path().join("mire.pdf").display()),
        ),
        (
            "design.gem.print3d",
            format!(
                r#"{{"gem":"Gem1","kind":"gauge","path":"{}"}}"#,
                dir.path().join("g.stl").display()
            ),
        ),
        (
            "design.gem.print3d",
            format!(
                r#"{{"gem":"Gem1","kind":"stone","scale":3,"path":"{}"}}"#,
                dir.path().join("s.stl").display()
            ),
        ),
        (
            "design.gem.print3d",
            format!(
                r#"{{"gem":"Gem1","kind":"profile","path":"{}"}}"#,
                dir.path().join("p.stl").display()
            ),
        ),
    ] {
        let r = poncelet(&["run", op, "-d", d, "-p", &params]);
        let path = r["result"]["path"].as_str().expect("path").to_string();
        let bytes = std::fs::read(&path).expect("written");
        assert!(bytes.len() > 500, "{op}: {} bytes", bytes.len());
    }
    let svg = std::fs::read_to_string(dir.path().join("o.svg")).expect("svg");
    assert!(svg.contains("width=\"210mm\""));
    // L'estimation compare le modèle au poids pesé.
    let e = poncelet(&[
        "run",
        "design.gem.estimate",
        "-d",
        d,
        "-p",
        r#"{"cut":"oval","length":7,"width":5,"material":"saphir","depth":3.5,"carats_measured":1.05}"#,
    ]);
    assert!(
        e["result"]["weight_check"]["deviation_pct"]
            .as_f64()
            .is_some(),
        "{e}"
    );
    let ops = poncelet(&["ops", "describe", "design.gem.print3d"]);
    assert!(ops.to_string().contains("clearance"));
}

/// Doc 23 : les ajouts P1 depuis la ligne de commande — contrôle avant la fonte, pose
/// dans le métal, récapitulatif en PDF, export pour la fonte avec retrait ; et une sortie
/// coupée (`| head`) ne fait plus paniquer (E-38).
#[test]
fn casting_check_place_summary_and_export_from_the_command_line() {
    let dir = tempfile::tempdir().expect("tmp");
    let doc = dir.path().join("plaque.gustaveproj");
    let d = doc.to_str().expect("utf8");
    poncelet(&["new", d]);
    for (op, p) in [
        (
            "design.plate",
            r#"{"name":"Plate","width":20,"height":20,"thickness":3}"#,
        ),
        (
            "design.gem",
            r#"{"cut":"round","diameter":3,"x":10,"y":10,"plane_offset":3}"#,
        ),
        (
            "design.setting",
            r#"{"gem":"Gem1","style":"bead","target":"Plate"}"#,
        ),
    ] {
        poncelet(&["run", op, "-d", d, "-p", p]);
    }
    let r = poncelet(&[
        "run",
        "design.gem.place",
        "-d",
        d,
        "-p",
        r#"{"gem":"Gem1"}"#,
    ]);
    assert_eq!(r["result"]["how"], "flush", "{r}");
    let c = poncelet(&["run", "design.casting.check", "-d", d, "-p", "{}"]);
    assert_eq!(c["result"]["ok"], true, "{c}");
    let pdf = dir.path().join("recap.pdf");
    let s = poncelet(&[
        "run",
        "design.jewel.summary",
        "-d",
        d,
        "-p",
        &format!(r#"{{"price_per_gram":1.2,"path":"{}"}}"#, pdf.display()),
    ]);
    assert_eq!(s["result"]["stone_count"], 1, "{s}");
    assert!(std::fs::read(&pdf).expect("pdf").starts_with(b"%PDF"));
    let stl = dir.path().join("fonte.stl");
    let e = poncelet(&[
        "run",
        "design.export",
        "-d",
        d,
        "-p",
        &format!(
            r#"{{"path":"{}","for_casting":true,"shrink_pct":1.5}}"#,
            stl.display()
        ),
    ]);
    assert!(e["result"]["shrink_scale"].as_f64().expect("scale") > 1.0);
    // E-38 : `ops describe … | head` — la sortie se ferme avant la fin.
    let mut child = Command::new(env!("CARGO_BIN_EXE_poncelet-cli"))
        .args(["ops", "describe", "design.casting.check"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn");
    drop(child.stdout.take());
    let out = child.wait_with_output().expect("wait");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("panicked"), "{err}");
}

#[test]
fn phase3_resize_print_sprue_render_and_hallmark_from_the_command_line() {
    // Doc 23, P3 : chaque ajout passe par la ligne de commande (et donc par MCP, qui
    // expose le même registre d'opérations).
    let dir = tempfile::tempdir().expect("tmp");
    let doc = dir.path().join("p3.gustaveproj");
    let d = doc.to_str().expect("utf8");
    poncelet(&["new", d]);
    for (op, p) in [
        ("design.ring", r#"{"size":"54"}"#),
        ("design.gem", r#"{"cut":"round","diameter":5}"#),
        (
            "design.setting",
            r#"{"gem":"Gem1","style":"prong","target":"Ring1"}"#,
        ),
        ("design.gem.place", r#"{"gem":"Gem1","how":"head"}"#),
    ] {
        poncelet(&["run", op, "-d", d, "-p", p]);
    }
    let r = poncelet(&[
        "run",
        "design.ring.resize",
        "-d",
        d,
        "-p",
        r#"{"size":"57"}"#,
    ]);
    assert_eq!(r["result"]["after"]["fr"], "57", "{r}");
    let png = dir.path().join("pierre.png");
    let g = poncelet(&[
        "run",
        "design.gem.render",
        "-d",
        d,
        "-p",
        &format!(r#"{{"size":64,"path":"{}"}}"#, png.display()),
    ]);
    assert!(g["result"]["light_return"].as_f64() > Some(0.4), "{g}");
    assert!(std::fs::read(&png).expect("png").starts_with(b"\x89PNG"));
    let p = poncelet(&["run", "design.print.advice", "-d", d, "-p", "{}"]);
    assert_eq!(p["result"]["body"], "Ring1", "{p}");
    let s = poncelet(&["run", "design.jewel.summary", "-d", d, "-p", "{}"]);
    assert_eq!(s["result"]["legal"][0]["fineness"], 750, "{s}");
    let t = poncelet(&["run", "design.casting.sprue", "-d", d, "-p", "{}"]);
    assert_eq!(t["result"]["body"], "Ring1", "{t}");
    let c = poncelet(&["run", "design.casting.check", "-d", d, "-p", "{}"]);
    assert_eq!(c["result"]["ok"], true, "{c}");
}
