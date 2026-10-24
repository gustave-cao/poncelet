//! External references of a sketch (revue doc 19, R-102 / R-107): origin, axes and the
//! edges of the support face, usable as ordinary entities by constraints and dimensions,
//! following the part.

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Value};
use gustave_sketch::{EntityId, EntityKind, LineId, PointId, Sketch};
use serde_json::{Value as J, json};

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J) -> Result<ExecResult, String> {
    poncelet_core::registry()
        .execute(
            s,
            op,
            p,
            ExecOptions {
                dry_run: false,
                confirmed: true,
            },
        )
        .map_err(|e| e.to_string())
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p).unwrap_or_else(|e| panic!("{op}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn solved(s: &mut Session, name: &str) -> Sketch {
    s.doc.recompute(&s.features);
    let o = s.doc.by_name(name).expect("sketch");
    match s.doc.outputs(o.id).and_then(|out| out.get("solved")) {
        Some(Value::Json(j)) => serde_json::from_value(j.clone()).expect("sketch"),
        other => panic!("{name}: {other:?} ({:?})", s.doc.state(o.id)),
    }
}

/// Plate `w` × 40 × 10 with a Ø12 hole at (20, 20), `Extrude1`.
fn plate(s: &mut Session) {
    run(
        s,
        "core.parameter.set",
        json!({"name": "w", "value": "60 mm", "unit": "mm"}),
    );
    run(s, "sketch.create", json!({"name": "Profil"}));
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": "Profil", "corner": [0, 0], "width": "w", "height": "40 mm"}),
    );
    run(
        s,
        "sketch.add_circle",
        json!({"sketch": "Profil", "center": [20, 20], "radius": "6 mm"}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "Profil", "distance": "10 mm"}),
    );
}

/// Entity whose external key starts with `edge:` and whose geometry matches `pred`.
fn edge_ref(sk: &Sketch, pred: impl Fn(&Sketch, EntityId) -> bool) -> Option<EntityId> {
    sk.externals()
        .into_iter()
        .find(|(id, k)| k.starts_with("edge:") && pred(sk, *id))
        .map(|(id, _)| id)
}

fn right_edge(sk: &Sketch, x: f64) -> Option<EntityId> {
    edge_ref(sk, |sk, id| {
        sk.line(LineId(id))
            .is_ok_and(|(a, b)| (a.x - x).abs() < 1e-6 && (b.x - x).abs() < 1e-6)
    })
}

#[test]
fn face_sketch_gets_edges_origin_and_axes_and_follows_the_part() {
    let mut s = session();
    plate(&mut s);
    let undo = s.doc.undo_labels().len();
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "Dessus", "face": "Extrude1/end", "references": true}),
    );
    assert_eq!(
        s.doc.undo_labels().len(),
        undo + 1,
        "created with its references"
    );
    let sk = solved(&mut s, "Dessus");
    let keys: Vec<String> = sk.externals().into_iter().map(|(_, k)| k).collect();
    assert!(keys.contains(&"origin".to_string()), "{keys:?}");
    assert!(keys.contains(&"x_axis".to_string()) && keys.contains(&"y_axis".to_string()));
    // 4 straight edges and the hole of the top face.
    let edges: Vec<EntityId> = sk
        .externals()
        .into_iter()
        .filter(|(_, k)| k.starts_with("edge:"))
        .map(|(id, _)| id)
        .collect();
    assert_eq!(edges.len(), 5, "{keys:?}");
    let hole = edge_ref(&sk, |sk, id| {
        matches!(
            sk.entity(id).map(|e| &e.kind),
            Some(EntityKind::Circle { .. })
        )
    })
    .expect("hole projected as a circle");
    let (c, r) = sk.circle(gustave_sketch::CircleId(hole)).expect("circle");
    assert!((c.x - 20.0).abs() < 1e-6 && (c.y - 20.0).abs() < 1e-6 && (r - 6.0).abs() < 1e-6);
    // Idempotent: nothing written the second time.
    let undo = s.doc.undo_labels().len();
    let res = run(
        &mut s,
        "design.sketch.references",
        json!({"sketch": "Dessus"}),
    );
    assert_eq!(res["added"], json!([]));
    assert_eq!(s.doc.undo_labels().len(), undo);
    // The references are neither sketch points nor profile geometry.
    let pts = run(&mut s, "design.sketch.points", json!({"sketch": "Dessus"}));
    assert_eq!(pts["points"], json!([]), "{pts}");

    // A circle dimensioned 10 mm from the right edge of the part (an external line):
    // ordinary `sketch.dimension`, no special case.
    let circle = run(
        &mut s,
        "sketch.draw",
        json!({"sketch": "Dessus", "shape": {"circle": {"center": [45, 20], "radius": 3}}}),
    );
    let circle_id = circle["entities"][0].as_u64().expect("id") as u32;
    let center = circle["handles"]["center"].as_u64().expect("center") as u32;
    let edge = right_edge(&sk, 60.0).expect("right edge");
    run(
        &mut s,
        "sketch.dimension",
        json!({"sketch": "Dessus", "entities": [center, edge.0], "value": "10"}),
    );
    // Hole centre on the X axis of the part's hole: vertical distance from the origin.
    let origin = sk.external("origin").expect("origin");
    run(
        &mut s,
        "sketch.dimension",
        json!({"sketch": "Dessus", "entities": [origin.0, center], "kind": "vertical", "value": "20"}),
    );
    let sk = solved(&mut s, "Dessus");
    let p = sk.point(PointId(EntityId(center))).expect("centre");
    assert!(
        (p.x - 50.0).abs() < 1e-6 && (p.y - 20.0).abs() < 1e-6,
        "{p:?}"
    );
    // References cannot be deleted.
    let refused = poncelet_core::registry()
        .execute(
            &mut s,
            "sketch.delete",
            json!({"sketch": "Dessus", "entities": [edge.0]}),
            ExecOptions {
                dry_run: false,
                confirmed: true,
            },
        )
        .expect_err("references cannot be deleted");
    assert!(refused.is("sketch.reference_geometry"), "{refused}");

    // The part gets wider: the projected edge follows, and the circle with it.
    run(
        &mut s,
        "core.parameter.set",
        json!({"name": "w", "value": "80 mm", "unit": "mm"}),
    );
    s.doc.recompute(&s.features);
    let sk = solved(&mut s, "Dessus");
    assert!(right_edge(&sk, 80.0).is_some(), "edge moved with the part");
    let p = sk.point(PointId(EntityId(center))).expect("centre");
    assert!((p.x - 70.0).abs() < 1e-6, "{p:?}");
    let _ = circle_id;
}

#[test]
fn plane_sketches_get_origin_and_axes() {
    let mut s = session();
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "S", "plane": "XZ"}),
    );
    let res = run(&mut s, "design.sketch.references", json!({"sketch": "S"}));
    assert_eq!(res["added"].as_array().map(Vec::len), Some(3), "{res}");
    let sk = solved(&mut s, "S");
    assert_eq!(sk.externals().len(), 3);
    // A point tied to the origin is fully constrained without any « Fix ».
    let p = run(
        &mut s,
        "sketch.draw",
        json!({"sketch": "S", "shape": {"point": {"at": [0.2, 0.1]}},
               "coincident": [{"handle": "point", "point": sk.external("origin").expect("o").0}]}),
    );
    assert!(p["handles"]["point"].is_u64());
    let st = run(&mut s, "sketch.status", json!({"sketch": "S"}));
    assert_eq!(st["dof"], 0, "{st}");
}
