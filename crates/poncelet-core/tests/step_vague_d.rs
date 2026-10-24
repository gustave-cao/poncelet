//! Revue doc 19, vague de contrôle, lot D — R-1137 : l'export STEP garde les cylindres
//! exacts des perçages borgnes (pointe de foret) et des arbres chanfreinés ; la pointe et
//! le chanfrein deviennent des cônes exacts.

use gustave_api::{ExecOptions, Session};
use gustave_document::Document;
use serde_json::{Value as J, json};

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = poncelet_core::registry()
        .execute(s, op, p, ExecOptions::default())
        .unwrap_or_else(|e| panic!("{op}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn export(s: &mut Session) -> J {
    let dir = tempfile::tempdir().expect("tmp");
    let path = dir.path().join("p.step");
    run(s, "design.export", json!({ "path": path }))
}

#[test]
fn blind_tapped_holes_and_countersinks_keep_exact_cylinders_and_cones() {
    let mut s = session();
    run(&mut s, "sketch.create", json!({"name": "Sketch1"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Sketch1", "corner": [0, 0], "width": "60 mm", "height": "40 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "20 mm"}),
    );
    // Deux taraudages borgnes M6 (pointe de foret à 118°).
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[10, 10], [50, 30]],
               "hole_type": "tapped", "size": "M6", "depth": "12 mm"}),
    );
    let r = export(&mut s);
    assert_eq!(r["cylindrical_faces"], 2, "{r}");
    assert_eq!(r["conical_faces"], 2, "{r}");
    assert_eq!(r["faceted_curved"], 0, "{r}");
    // Fraisure débouchante : un cône et un cylindre de plus.
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[30, 20]],
               "hole_type": "countersink", "size": "M5", "extent": "through_all"}),
    );
    let r = export(&mut s);
    assert_eq!(r["cylindrical_faces"], 3, "{r}");
    assert_eq!(r["conical_faces"], 3, "{r}");
    assert_eq!(r["faceted_curved"], 0, "{r}");
}

#[test]
fn a_chamfered_shaft_keeps_its_exact_cylinder() {
    let mut s = session();
    run(&mut s, "sketch.create", json!({"name": "Sketch1"}));
    run(
        &mut s,
        "sketch.add_circle",
        json!({"sketch": "Sketch1", "center": [0, 0], "radius": 5}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "50 mm"}),
    );
    run(
        &mut s,
        "design.chamfer",
        json!({"faces": ["Extrude1/end"], "distance": 1}),
    );
    let r = export(&mut s);
    assert_eq!(r["cylindrical_faces"], 1, "{r}");
    assert_eq!(r["conical_faces"], 1, "{r}");
    assert_eq!(r["faceted_curved"], 0, "{r}");
}
