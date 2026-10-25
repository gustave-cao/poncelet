//! Smoke test of the Poncelet V1 workflow, end to end through the `design.*` operations:
//! sketch → extrusion → tapped hole → thread → fillet → shell → STEP / STL export →
//! re-import → assembly of two occurrences with a coaxial mate → interferences →
//! save / load. Run twice: every exported file must be identical byte for byte (STEP
//! header time stamp and working folder aside).

use gustave_api::{ExecOptions, Session};
use gustave_document::{Document, Value};
use serde_json::{Value as J, json};
use std::path::Path;

fn session(title: &str) -> Session {
    poncelet_core::session(Document::new(title), "test")
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = poncelet_core::registry()
        .execute(
            s,
            op,
            p,
            ExecOptions {
                confirmed: true,
                ..ExecOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{op}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn volume(s: &Session, name: &str) -> f64 {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc
        .outputs(o.id)
        .and_then(|out| out.get("volume"))
        .and_then(Value::as_quantity)
        .map(|q| q.base_value())
        .unwrap_or_else(|| panic!("{name}.volume ({:?})", s.doc.state(o.id)))
}

fn topo_ids(s: &Session, name: &str) -> Vec<String> {
    let o = s.doc.by_name(name).expect("feature");
    match s.doc.outputs(o.id).and_then(|out| out.get("topo_ids")) {
        Some(Value::List(l)) => l
            .iter()
            .map(|v| match v {
                Value::Text(t) => t.clone(),
                other => other.to_string(),
            })
            .collect(),
        other => panic!("{name}.topo_ids: {other:?}"),
    }
}

/// Files written by one run of the workflow, and its key figures.
struct Outcome {
    files: Vec<(String, Vec<u8>)>,
    figures: Vec<String>,
}

fn workflow(dir: &Path) -> Outcome {
    let mut files = Vec::new();
    let mut figures = Vec::new();
    let mut s = session("bride");
    // 1. Esquisse entièrement contrainte, extrusion.
    run(&mut s, "sketch.create", json!({"name": "Base"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Base", "corner": [0, 0], "width": "60 mm", "height": "40 mm", "fix_corner": true}),
    );
    let st = run(&mut s, "sketch.status", json!({"sketch": "Base"}));
    assert_eq!(st["status"], "fully constrained", "{st}");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Base", "distance": "20 mm"}),
    );
    // Un téton sur la face supérieure, joint au corps.
    run(&mut s, "sketch.create", json!({"name": "Pin"}));
    run(
        &mut s,
        "sketch.add_circle",
        json!({"sketch": "Pin", "center": [45, 20], "radius": 5}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Pin", "face": "Extrude1/end", "distance": 15, "operation": "join", "target": "Extrude1"}),
    );
    // 2. Perçage taraudé M10.
    let hole = run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[15, 20]], "hole_type": "tapped", "size": "M10", "depth": "12 mm"}),
    );
    assert_eq!(hole["name"], "Hole1", "{hole}");
    // 3. Filetage cosmétique M10 sur le téton.
    let pin_side = topo_ids(&s, "Hole1")
        .into_iter()
        .find(|t| t.contains("(Extrude2/side"))
        .expect("pin side face");
    let thread = run(
        &mut s,
        "design.thread",
        json!({"face": pin_side, "designation": "M10x1.5-6g", "extent": "length", "length": "10 mm"}),
    );
    assert_eq!(thread["details"]["threads"][0]["kind"], "external");
    // 4. Congés sur les arêtes verticales du bloc.
    let edges = run(&mut s, "design.edge.list", json!({}));
    let vertical: Vec<String> = edges["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .filter(|e| {
            e["convex"].as_bool() == Some(true)
                && e["length"]
                    .as_f64()
                    .is_some_and(|l| (l - 20.0).abs() < 1e-6)
                && e["direction"][2].as_f64().is_some_and(|z| z.abs() > 0.999)
        })
        .filter_map(|e| e["id"].as_str().map(String::from))
        .collect();
    assert_eq!(vertical.len(), 4, "{vertical:?}");
    run(
        &mut s,
        "design.fillet",
        json!({"edges": vertical, "radius": "3 mm"}),
    );
    // 5. Coque ouverte par-dessous (le perçage borgne garde sa paroi).
    let shell = run(
        &mut s,
        "design.shell",
        json!({"faces": ["Extrude1/start"], "thickness": "2 mm"}),
    );
    assert_eq!(shell["name"], "Shell1", "{shell}");
    let check = run(&mut s, "design.check", json!({}));
    assert_eq!(check["ok"], true, "{check}");
    let v = volume(&s, "Shell1");
    figures.push(format!("volume {v:.9}"));
    let mass = run(&mut s, "design.mass_properties", json!({}));
    figures.push(format!("mass {}", mass["total_mass_kg"]));

    // 6. Exports STEP et STL, puis réimport.
    for file in ["bride.step", "bride.stl"] {
        let path = dir.join(file);
        run(&mut s, "design.export", json!({"path": path}));
        let mut t = session("relu");
        let r = run(&mut t, "design.import", json!({"path": path}));
        let name = r["bodies"][0]["name"].as_str().expect("body").to_string();
        let back = volume(&t, &name);
        // STEP : perçages et congés en cylindres exacts (R-605, R-1137, ADR-0022), relus à
        // 0,01 mm près ; le volume relu est celui de la géométrie exacte, pas du polygone
        // affiché. Depuis R-1137, davantage de faces restent exactes (cylindres voisins
        // d'un perçage borgne, cônes) : l'écart avec le volume facetté atteint 1,2e-4,
        // d'où la tolérance de 2e-4.
        let tol = if file.ends_with(".step") { 2e-4 } else { 1e-6 };
        assert!((back - v).abs() < tol * v, "{file}: {back} vs {v}");
        let c = run(&mut t, "design.check", json!({}));
        assert_eq!(c["ok"], true, "{file}: {c}");
        files.push((file.into(), std::fs::read(&path).expect("export")));
    }
    // Sauvegarde et rechargement de la pièce : la forme recalculée est identique au bit
    // près (les identifiants d'objets, horodatés, diffèrent d'une exécution à l'autre :
    // les fichiers `.gustave` ne sont donc pas comparés octet par octet).
    let part = dir.join("bride.gustave");
    gustave_storage::save(&s.doc, &part).expect("save part");
    let mut reloaded = poncelet_core::session(gustave_storage::load(&part).expect("load"), "test");
    let again = dir.join("bride-relue.stl");
    run(&mut reloaded, "design.export", json!({"path": again}));
    assert!(
        std::fs::read(&again).expect("stl") == std::fs::read(dir.join("bride.stl")).expect("stl"),
        "the reloaded part exports the same STL"
    );

    // 7. Assemblage : le téton fileté de la seconde bride dans le taraudage de la
    //    première (liaison coaxiale, appariement M10 contrôlé), faces supérieures en
    //    appui : le téton (15 mm) est plus long que le taraudage (12 mm).
    // Face supérieure du bloc, renommée par la jonction du téton.
    let top = "Extrude2/in0(Extrude1/end)";
    let mut a = session("montage");
    run(&mut a, "design.occurrence.insert", json!({"path": part}));
    run(
        &mut a,
        "design.occurrence.insert",
        json!({"path": part, "translate": [0, 0, 60]}),
    );
    let m = run(
        &mut a,
        "design.mate",
        json!({"mate": "coaxial",
               "first": {"occurrence": "bride1", "datum": "Hole1.hole_axes[0]"},
               "second": {"occurrence": "bride2", "face": pin_side}}),
    );
    assert_eq!(m["thread_pairing"]["verdict"], "ok", "{m}");
    run(
        &mut a,
        "design.mate",
        json!({"mate": "planar", "flip": true,
               "first": {"occurrence": "bride1", "face": top},
               "second": {"occurrence": "bride2", "face": top}}),
    );
    let status = run(&mut a, "design.assembly.status", json!({}));
    figures.push(format!("assembly {}", status["status"]));
    let itf = run(&mut a, "design.interference", json!({}));
    let list = itf["interferences"].as_array().expect("interferences");
    assert_eq!(list.len(), 1, "the pin bottoms in the tapped hole: {itf}");
    figures.push(format!("interference {}", list[0]["volume_mm3"]));
    let asm = dir.join("montage.gustave");
    gustave_storage::save(&a.doc, &asm).expect("save assembly");

    // 8. Rechargement : même état, mêmes interférences.
    let doc = gustave_storage::load(&asm).expect("load assembly");
    let mut b = poncelet_core::session(doc, "test");
    let again = run(&mut b, "design.interference", json!({}));
    assert_eq!(again["interferences"], itf["interferences"]);
    let st2 = run(&mut b, "design.assembly.status", json!({}));
    assert_eq!(
        st2["dof"],
        run(&mut a, "design.assembly.status", json!({}))["dof"]
    );
    let export = dir.join("montage.step");
    run(&mut b, "design.export", json!({"path": export}));
    files.push(("montage.step".into(), std::fs::read(&export).expect("step")));
    // Les fichiers peuvent citer le dossier de travail (chemin des pièces insérées) et
    // l'en-tête STEP porte l'heure d'écriture : les deux sont neutralisés avant
    // comparaison, tout le reste doit être identique.
    let root = dir.to_string_lossy().into_owned();
    let files = files
        .into_iter()
        .map(|(n, bytes)| match String::from_utf8(bytes) {
            Ok(text) => {
                let text: Vec<String> = text
                    .replace(&root, "<dir>")
                    .lines()
                    .map(|l| {
                        if l.starts_with("FILE_NAME(") {
                            "FILE_NAME(<horodatage>)".to_string()
                        } else {
                            l.to_string()
                        }
                    })
                    .collect();
                (n, text.join("\n").into_bytes())
            }
            Err(e) => (n, e.into_bytes()),
        })
        .collect();
    Outcome { files, figures }
}

#[test]
fn v1_workflow_is_complete_and_deterministic() {
    let d1 = tempfile::tempdir().expect("tmp");
    let d2 = tempfile::tempdir().expect("tmp");
    let first = workflow(d1.path());
    let second = workflow(d2.path());
    assert_eq!(first.figures, second.figures);
    assert_eq!(first.files.len(), second.files.len());
    for ((name, a), (_, b)) in first.files.iter().zip(&second.files) {
        if a != b {
            let (ta, tb) = (String::from_utf8_lossy(a), String::from_utf8_lossy(b));
            let diff: Vec<_> = ta
                .lines()
                .zip(tb.lines())
                .filter(|(x, y)| x != y)
                .take(3)
                .collect();
            panic!("{name} differs between two runs: {diff:?}");
        }
    }
}
