//! Revue doc 19, lot 1a, R-121 : les contraintes et cotes sélectionnées avec des entités
//! d'une esquisse utilisée partent avec elles, dans la même étape d'annulation.

use gustave_api::{ExecOptions, Session};
use gustave_document::{Document, Value};
use gustave_sketch::{ConstraintId, EntityId, Sketch};
use serde_json::{Value as J, json};

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = poncelet_core::registry()
        .execute(
            s,
            op,
            p,
            ExecOptions {
                dry_run: false,
                confirmed: true,
            },
        )
        .unwrap_or_else(|e| panic!("{op}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn solved(s: &Session, name: &str) -> Sketch {
    let o = s.doc.by_name(name).expect("sketch");
    match s.doc.outputs(o.id).and_then(|out| out.get("solved")) {
        Some(Value::Json(j)) => serde_json::from_value(j.clone()).expect("sketch"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn selected_constraints_go_with_the_entities_in_one_step() {
    let mut s = poncelet_core::session(Document::new("test"), "test");
    run(&mut s, "sketch.create", json!({"name": "Plate"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Plate", "corner": [0, 0], "width": "60 mm", "height": "40 mm"}),
    );
    let add_circle = |s: &mut Session, x: f64| {
        run(
            s,
            "sketch.add_circle",
            json!({"sketch": "Plate", "center": [x, 20], "radius": 5}),
        )["entity"]
            .as_u64()
            .expect("circle")
    };
    let c1 = add_circle(&mut s, 15.0);
    let c2 = add_circle(&mut s, 45.0);
    let d2 = run(
        &mut s,
        "sketch.dimension",
        json!({"sketch": "Plate", "entities": [c2], "kind": "diameter", "value": "8 mm"}),
    )["constraint"]
        .as_u64()
        .expect("dimension") as u32;
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Plate", "distance": 10}),
    );
    let undo = s.doc.undo_labels().len();
    // Le premier cercle et la cote du second, choisis ensemble.
    let r = run(
        &mut s,
        "design.remove",
        json!({"sketch": "Plate", "entities": [c1], "constraints": [d2]}),
    );
    assert_eq!(s.doc.undo_labels().len(), undo + 1, "one undo step: {r}");
    let sk = solved(&s, "Plate");
    assert!(sk.entity(EntityId(c1 as u32)).is_none());
    assert!(
        sk.entity(EntityId(c2 as u32)).is_some(),
        "the second circle stays"
    );
    assert!(
        sk.constraint(ConstraintId(d2)).is_none(),
        "its dimension is gone"
    );
    let plate = s.doc.by_name("Plate").expect("sketch");
    assert!(!plate.props.contains_key(&format!("dim_{d2}")));
    // Une annulation rend les deux.
    s.doc.undo().expect("undo");
    s.doc.recompute(&s.features);
    let sk = solved(&s, "Plate");
    assert!(sk.entity(EntityId(c1 as u32)).is_some());
    assert!(sk.constraint(ConstraintId(d2)).is_some());
}
