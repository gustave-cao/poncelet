//! Revue doc 19, vague de contrôle, lot B (esquisse) : diagnostic de profil (R-1122).

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, ObjectState};
use poncelet_core::codes;
use serde_json::{Value as J, json};

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = run_any(s, op, p.clone());
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn run_any(s: &mut Session, op: &str, p: J) -> ExecResult {
    poncelet_core::registry()
        .execute(s, op, p.clone(), ExecOptions::default())
        .unwrap_or_else(|e| panic!("{op} {p}: {e}"))
}

fn issue_codes(f: &J) -> Vec<String> {
    f.as_array()
        .expect("issues")
        .iter()
        .map(|i| i["code"].as_str().unwrap_or("").to_string())
        .collect()
}

/// Rectangle 100 × 50 and a line `a`–`b` in `Sketch1`; returns the line id.
fn rectangle_and_line(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> u64 {
    run(s, "sketch.create", json!({"name": "Sketch1"}));
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": "Sketch1", "corner": [0.0, 0.0], "width": "100 mm", "height": "50 mm"}),
    );
    run(
        s,
        "sketch.add_line",
        json!({"sketch": "Sketch1", "start": a, "end": b}),
    )["entity"]
        .as_u64()
        .expect("id")
}

// R-1122 : segment libre sous le rectangle, sans contact. L'extrusion échoue sur « un
// segment n'est relié à aucun contour », pas sur « les éléments se croisent et délimitent
// des régions ».
#[test]
fn a_free_segment_is_reported_as_such_not_as_regions() {
    let mut s = session();
    let seg = rectangle_and_line(&mut s, [10.0, -20.0], [60.0, -20.0]);
    run_any(
        &mut s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "10 mm", "name": "Plaque"}),
    );
    let o = s.doc.by_name("Plaque").expect("feature");
    let ObjectState::Error(f) = s.doc.state(o.id).clone() else {
        panic!("a free segment is not a valid profile");
    };
    assert_eq!(f.code, codes::PROFILE_INVALID_REGION);
    let issues = issue_codes(&f.params["issues"]);
    assert_eq!(issues, [codes::PROFILE_FREE_CURVE], "{issues:?}");
    let issue = &f.params["issues"][0]["params"];
    assert_eq!(issue["entity"], json!(seg));
    let ends: Vec<f64> = issue["ends"]
        .as_array()
        .expect("ends")
        .iter()
        .flat_map(|e| {
            e.as_array()
                .expect("end")
                .iter()
                .map(|v| v.as_f64().expect("x"))
        })
        .collect();
    let want = [10.0, -20.0, 60.0, -20.0];
    assert!(
        ends.len() == 4 && ends.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-9),
        "{ends:?}"
    );
    // Vérifier le profil donne le même diagnostic.
    let r = run_any(&mut s, "design.profile.check", json!({"sketch": "Sketch1"})).result;
    assert_eq!(issue_codes(&r["issues"]), [codes::PROFILE_FREE_CURVE]);
}

// Une ligne qui traverse le rectangle se coupe avec lui : les régions restent proposées.
#[test]
fn a_crossing_line_still_offers_the_regions() {
    let mut s = session();
    rectangle_and_line(&mut s, [30.0, -10.0], [30.0, 60.0]);
    let r = run(&mut s, "design.profile.check", json!({"sketch": "Sketch1"}));
    let issues = issue_codes(&r["issues"]);
    assert!(
        issues.iter().any(|c| c == codes::PROFILE_REGIONS_AVAILABLE),
        "{issues:?}"
    );
    assert!(
        !issues.iter().any(|c| c == codes::PROFILE_FREE_CURVE),
        "{issues:?}"
    );
}
