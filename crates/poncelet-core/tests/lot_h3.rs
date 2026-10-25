//! Revue doc 19, lot H3 (avant la 0.1 alpha : modélisation de pièce, rapport PIE3).

use gustave_api::{ExecOptions, Session};
use gustave_document::{Document, Value};
use serde_json::{Value as J, json};

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = poncelet_core::registry()
        .execute(s, op, p.clone(), ExecOptions::default())
        .unwrap_or_else(|e| panic!("{op} {p}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn volume(s: &Session, name: &str) -> f64 {
    let o = s.doc.by_name(name).expect("object");
    s.doc
        .outputs(o.id)
        .and_then(|out| out.get("volume"))
        .and_then(Value::as_quantity)
        .map(|q| q.base_value())
        .unwrap_or_else(|| panic!("{name}.volume ({:?})", s.doc.state(o.id)))
}

/// Box 80 × 50 × 20 (`Extrude1`), Plane1 at z = 30 above it, a Ø 12 circle centred on
/// the box in a sketch on Plane1.
fn box_and_circle_above(s: &mut Session) {
    run(s, "sketch.create", json!({"name": "Base"}));
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": "Base", "corner": [0.0, 0.0], "width": "80 mm", "height": "50 mm"}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "Base", "distance": "20 mm"}),
    );
    run(
        s,
        "design.plane",
        json!({"base": "XY", "distance": "30 mm"}),
    );
    run(
        s,
        "design.sketch.create",
        json!({"name": "Hole", "plane": "Plane1"}),
    );
    run(
        s,
        "sketch.add_circle",
        json!({"sketch": "Hole", "center": [40.0, 25.0], "radius": 6.0}),
    );
}

/// R-1602 (PIE3-1) : un enlèvement « À travers tout » depuis un plan au-dessus de la
/// pièce, sens automatique, part vers la matière ; un enlèvement borgne aussi (25 mm
/// depuis z = 30 : 15 mm de matière enlevés).
#[test]
fn r1602_automatic_cut_from_a_plane_above_goes_towards_the_body() {
    let area = std::f64::consts::PI * 36.0;
    for (params, depth) in [
        (json!({"extent": "through_all"}), 20.0),
        (json!({"distance": "25 mm"}), 15.0),
    ] {
        let mut s = session();
        box_and_circle_above(&mut s);
        let before = volume(&s, "Extrude1");
        let mut p = json!({"profile": "Hole", "operation": "cut"});
        for (k, v) in params.as_object().expect("object") {
            p[k] = v.clone();
        }
        let r = run(&mut s, "design.extrude", p);
        let name = r["name"].as_str().expect("name").to_string();
        let removed = before - volume(&s, &name);
        let expected = area * depth;
        assert!(
            (removed - expected).abs() < 0.02 * expected,
            "{params}: removed {removed}, expected {expected}"
        );
    }
}

/// R-1602 : dans le sens qui ne rencontre pas la matière (choisi à la main), l'erreur dit
/// pourquoi (code `extent.misses_body`, sens fautif), pas un échec générique.
#[test]
fn r1602_cut_away_from_the_body_says_why() {
    for extent in ["through_all", "up_to_next"] {
        let mut s = session();
        box_and_circle_above(&mut s);
        let res = poncelet_core::registry()
            .execute(
                &mut s,
                "design.extrude",
                json!({"profile": "Hole", "operation": "cut", "extent": extent,
                       "direction": "normal"}),
                ExecOptions::default(),
            )
            .expect("added, in error");
        let (_, e) = res.errors.first().expect("the cut is in error");
        assert!(
            e.is(poncelet_core::codes::EXTENT_MISSES_BODY),
            "{extent}: {e:?}"
        );
        let p = &e.params;
        assert_eq!(p.get("extent"), Some(&json!(extent)));
        assert_eq!(p.get("direction"), Some(&json!("normal")));
        assert_eq!(p.get("body"), Some(&json!("Extrude1")));
    }
}

/// Edges of the current body, as `design.edge.list` gives them.
fn edge_list(s: &mut Session) -> Vec<J> {
    run(s, "design.edge.list", json!({}))["edges"]
        .as_array()
        .expect("edges")
        .clone()
}

/// Box 60 × 40 × 20 (`Extrude1`) whose four vertical edges are rounded (R 5, `Fillet1`);
/// returns the name of the straight top edge along the front face (y = 0).
fn rounded_box(s: &mut Session) -> String {
    run(s, "sketch.create", json!({"name": "Base"}));
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": "Base", "corner": [0.0, 0.0], "width": "60 mm", "height": "40 mm"}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "Base", "distance": "20 mm"}),
    );
    let vertical: Vec<String> = edge_list(s)
        .iter()
        .filter(|e| e["direction"][2].as_f64().is_some_and(|z| z.abs() > 0.99))
        .map(|e| e["id"].as_str().expect("id").to_string())
        .collect();
    assert_eq!(vertical.len(), 4);
    run(
        s,
        "design.fillet",
        json!({"edges": vertical, "radius": "5 mm"}),
    );
    let front_top: Vec<String> = edge_list(s)
        .iter()
        .filter(|e| {
            let m = &e["midpoint"];
            (m[1].as_f64().expect("y")).abs() < 1e-6
                && (m[2].as_f64().expect("z") - 20.0).abs() < 1e-6
                && e["segments"] == 1
        })
        .map(|e| e["id"].as_str().expect("id").to_string())
        .collect();
    assert_eq!(front_top.len(), 1, "{front_top:?}");
    front_top[0].clone()
}

/// R-1603 (PIE3-2) : un chanfrein (ou un congé) sur une arête droite du bord d'une boîte
/// aux coins arrondis suit les arcs tangents et fait tout le tour (8 arêtes : 4 droites,
/// 4 arcs), volume enlevé ≈ ½ d² × périmètre ; « tangent = false » garde l'arête seule.
/// Le résultat est identique d'un calcul à l'autre (ordre déterministe).
#[test]
fn r1603_chamfer_and_fillet_follow_the_tangent_chain() {
    let perimeter = 2.0 * (50.0 + 30.0) + std::f64::consts::TAU * 5.0;
    let mut first: Option<J> = None;
    for _ in 0..2 {
        let mut s = session();
        let edge = rounded_box(&mut s);
        let before = volume(&s, "Fillet1");
        let r = run(
            &mut s,
            "design.chamfer",
            json!({"edges": [edge], "distance": "1 mm"}),
        );
        let blended = r["edges"].as_array().expect("edges").len();
        assert_eq!(blended, 8, "{r}");
        let removed = before - volume(&s, "Chamfer1");
        let expected = 0.5 * perimeter;
        assert!(
            (removed - expected).abs() < 0.03 * expected,
            "removed {removed}, expected {expected}"
        );
        match &first {
            None => first = Some(r["edges"].clone()),
            Some(f) => assert_eq!(f, &r["edges"], "deterministic order"),
        }
    }
    // Arête seule.
    let mut s = session();
    let edge = rounded_box(&mut s);
    let before = volume(&s, "Fillet1");
    let r = run(
        &mut s,
        "design.chamfer",
        json!({"edges": [edge], "distance": "1 mm", "tangent": false}),
    );
    assert_eq!(r["edges"].as_array().expect("edges").len(), 1, "{r}");
    let removed = before - volume(&s, "Chamfer1");
    assert!(removed < 0.5 * 52.0, "one edge only: {removed}");
    // Congé : même chaîne.
    let mut s = session();
    let edge = rounded_box(&mut s);
    let r = run(
        &mut s,
        "design.fillet",
        json!({"edges": [edge], "radius": "1 mm"}),
    );
    assert_eq!(r["edges"].as_array().expect("edges").len(), 8, "{r}");
}

fn export(s: &mut Session) -> J {
    let dir = tempfile::tempdir().expect("tmp");
    let path = dir.path().join("p.step");
    run(s, "design.export", json!({ "path": path }))
}

/// R-1604 (PIE3-3) : boîte aux coins arrondis puis coque ouverte en haut : les congés
/// intérieurs (cylindres décalés de la coque, R 3) restent des cylindres exacts au STEP,
/// comme les congés extérieurs ; aucune surface courbe facettée.
#[test]
fn r1604_shelled_rounded_box_keeps_exact_cylinders_in_step() {
    let mut s = session();
    rounded_box(&mut s);
    let r = export(&mut s);
    assert_eq!(r["cylindrical_faces"], 4, "{r}");
    run(
        &mut s,
        "design.shell",
        json!({"faces": ["Extrude1/end"], "thickness": "2 mm"}),
    );
    let r = export(&mut s);
    assert_eq!(r["faceted_curved"], 0, "{r}");
    assert_eq!(r["cylindrical_faces"], 8, "{r}");
}
