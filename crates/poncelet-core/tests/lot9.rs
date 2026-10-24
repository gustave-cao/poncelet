//! Revue doc 19, lot 9 (nouvelles fonctions) : mesure (R-901), régions de profil
//! (R-902), axe de révolution, balayage et lissage (R-903).

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Fault, ObjectState, Value};
use poncelet_core::codes;
use serde_json::{Value as J, json};

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J) -> Result<ExecResult, gustave_api::OpError> {
    poncelet_core::registry().execute(s, op, p, ExecOptions::default())
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p.clone()).unwrap_or_else(|e| panic!("{op} {p}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn run_any(s: &mut Session, op: &str, p: J) -> ExecResult {
    exec(s, op, p.clone()).unwrap_or_else(|e| panic!("{op} {p}: {e}"))
}

fn refused(s: &mut Session, op: &str, p: J) -> Fault {
    match exec(s, op, p.clone()) {
        Ok(r) => panic!("{op} {p} should be refused, got {}", r.result),
        Err(gustave_api::OpError::Failed(f)) => f,
        Err(e) => panic!("{op} {p}: unexpected {e:?}"),
    }
}

fn state(s: &Session, name: &str) -> ObjectState {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc.state(o.id).clone()
}

fn num(s: &Session, name: &str, key: &str) -> f64 {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc
        .outputs(o.id)
        .and_then(|out| out.get(key))
        .and_then(Value::as_quantity)
        .map(|q| q.base_value())
        .unwrap_or_else(|| panic!("{name}.{key} ({:?})", s.doc.state(o.id)))
}

fn rect(s: &mut Session, sketch: &str, corner: [f64; 2], w: &str, h: &str) -> Vec<u64> {
    if s.doc.by_name(sketch).is_none() {
        run(s, "sketch.create", json!({"name": sketch}));
    }
    let r = run(
        s,
        "sketch.rectangle",
        json!({"sketch": sketch, "corner": corner, "width": w, "height": h}),
    );
    r["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|l| l.as_u64().expect("id"))
        .collect()
}

fn line(s: &mut Session, sketch: &str, a: [f64; 2], b: [f64; 2]) -> u64 {
    if s.doc.by_name(sketch).is_none() {
        run(s, "sketch.create", json!({"name": sketch}));
    }
    run(
        s,
        "sketch.add_line",
        json!({"sketch": sketch, "start": a, "end": b}),
    )["entity"]
        .as_u64()
        .expect("id")
}

fn circle(s: &mut Session, sketch: &str, c: [f64; 2], r: f64) -> u64 {
    if s.doc.by_name(sketch).is_none() {
        run(s, "sketch.create", json!({"name": sketch}));
    }
    run(
        s,
        "sketch.add_circle",
        json!({"sketch": sketch, "center": c, "radius": r}),
    )["entity"]
        .as_u64()
        .expect("id")
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

// ------------------------------------------------------------------ R-901

/// Block 60 × 40 × 20 with a Ø10 through hole at (15, 20).
fn holed_block(s: &mut Session) {
    rect(s, "Sketch1", [0.0, 0.0], "60 mm", "40 mm");
    circle(s, "Sketch1", [15.0, 20.0], 5.0);
    run(
        s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "20 mm", "name": "Bloc"}),
    );
}

fn faces(s: &mut Session) -> Vec<J> {
    run(s, "design.face.list", json!({}))["faces"]
        .as_array()
        .expect("faces")
        .clone()
}

#[test]
fn measure_distances_angles_radii_lengths_and_areas() {
    let mut s = session();
    holed_block(&mut s);
    // Épaisseur : distance entre les deux faces planes, angle nul.
    let m = run(
        &mut s,
        "design.measure",
        json!({"a": "Bloc/start", "b": "Bloc/end"}),
    );
    assert!(
        close(m["distance_mm"].as_f64().expect("d"), 20.0, 1e-9),
        "{m}"
    );
    assert!(
        close(m["angle_deg"].as_f64().expect("angle"), 0.0, 1e-6),
        "{m}"
    );
    assert_eq!(m["a"]["shape"], "plane");
    assert!(
        close(
            m["a"]["area_mm2"].as_f64().expect("area"),
            2400.0 - 25.0 * std::f64::consts::PI,
            0.5
        ),
        "{m}"
    );
    let dz = m["delta"][2].as_f64().expect("dz").abs();
    assert!(close(dz, 20.0, 1e-9), "{m}");
    // Face latérale et face du dessus : perpendiculaires.
    let all = faces(&mut s);
    let side = all
        .iter()
        .map(|f| f["id"].as_str().expect("id").to_string())
        .find(|n| n.contains("side") && !n.contains(&format!("side[{0}:{0}]", 5)))
        .expect("side");
    let m = run(
        &mut s,
        "design.measure",
        json!({"a": "Bloc/end", "b": side}),
    );
    assert!(
        close(m["angle_deg"].as_f64().expect("angle"), 90.0, 1e-6),
        "{m}"
    );
    assert_eq!(m["distance_mm"], 0.0, "adjacent faces touch: {m}");
    // Trou : face cylindrique Ø10.
    let hole = all
        .iter()
        .find(|f| {
            f["normal"]
                .as_array()
                .is_some_and(|n| n.iter().all(|c| c.as_f64().unwrap_or(1.0).abs() < 0.5))
        })
        .and_then(|f| f["id"].as_str())
        .expect("hole face")
        .to_string();
    let m = run(&mut s, "design.measure", json!({"a": hole}));
    assert_eq!(m["a"]["shape"], "cylinder", "{m}");
    assert!(
        close(m["a"]["diameter_mm"].as_f64().expect("d"), 10.0, 0.02),
        "{m}"
    );
    // Arête circulaire du trou sur la face du dessus : rayon 5, longueur ≈ 2π5.
    let edges = run(&mut s, "design.edge.list", json!({"face": hole}))["edges"]
        .as_array()
        .expect("edges")
        .clone();
    let rim = edges[0]["id"].as_str().expect("id").to_string();
    let m = run(&mut s, "design.measure", json!({"a": rim.clone()}));
    assert_eq!(m["a"]["shape"], "circle", "{m}");
    assert!(
        close(m["a"]["radius_mm"].as_f64().expect("r"), 5.0, 0.02),
        "{m}"
    );
    assert!(
        close(
            m["a"]["length_mm"].as_f64().expect("l"),
            std::f64::consts::TAU * 5.0,
            0.05
        ),
        "{m}"
    );
    // Point et corps : distance du point au corps, entraxe trou – point absent.
    let m = run(
        &mut s,
        "design.measure",
        json!({"a": [15.0, 20.0, 50.0], "b": "Bloc"}),
    );
    // Le point est au-dessus du trou : le plus proche est sur le bord du trou.
    assert!(
        close(
            m["distance_mm"].as_f64().expect("d"),
            (30.0f64 * 30.0 + 5.0 * 5.0).sqrt(),
            0.02
        ),
        "{m}"
    );
    assert!(
        close(
            m["b"]["volume_mm3"].as_f64().expect("v"),
            20.0 * (2400.0 - 25.0 * std::f64::consts::PI),
            5.0
        ),
        "{m}"
    );
    // Les deux arêtes circulaires du trou : coaxiales, entraxe nul, distance 20.
    let rims: Vec<String> = edges
        .iter()
        .map(|e| e["id"].as_str().expect("id").to_string())
        .collect();
    assert_eq!(rims.len(), 2, "{edges:?}");
    let m = run(
        &mut s,
        "design.measure",
        json!({"a": rims[0], "b": rims[1]}),
    );
    assert!(
        close(m["center_distance_mm"].as_f64().expect("c"), 0.0, 1e-6),
        "{m}"
    );
    assert!(
        close(m["distance_mm"].as_f64().expect("d"), 20.0, 1e-6),
        "{m}"
    );
    // Élément inconnu : code stable.
    let f = refused(&mut s, "design.measure", json!({"a": "Rien/start"}));
    assert!(f.is(codes::MEASURE_UNKNOWN_ELEMENT), "{f}");
}

#[test]
fn measure_is_deterministic_and_read_only() {
    let mut s = session();
    holed_block(&mut s);
    let before = s.doc.undo_depth();
    let p = json!({"a": "Bloc", "b": [100.0, 3.0, 7.0]});
    let m1 = run(&mut s, "design.measure", p.clone());
    let m2 = run(&mut s, "design.measure", p);
    assert_eq!(m1.to_string(), m2.to_string());
    assert!(
        close(m1["distance_mm"].as_f64().expect("d"), 40.0, 1e-9),
        "{m1}"
    );
    assert_eq!(s.doc.undo_depth(), before);
}
