//! Revue doc 19, lot F (reliquat de la vague de contrôle) : valeur manquante codée,
//! migration des références d'esquisse à l'ouverture.

use gustave_api::{ExecOptions, Session};
use gustave_document::{Document, codes};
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

fn rectangle(s: &mut Session, name: &str) {
    run(s, "sketch.create", json!({"name": name}));
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": name, "corner": [0.0, 0.0], "width": "40 mm", "height": "20 mm"}),
    );
}

/// R-1301 : une extrusion borgne sans distance (absente ou vide) est refusée avec le code
/// `object.missing_property` et la clé `distance`, pas un échec générique.
#[test]
fn an_extrusion_without_distance_reports_the_missing_value() {
    let mut s = session();
    rectangle(&mut s, "Sketch1");
    for params in [
        json!({"profile": "Sketch1"}),
        json!({"profile": "Sketch1", "distance": ""}),
        json!({"profile": "Sketch1", "distance": "  "}),
    ] {
        let e = poncelet_core::registry()
            .execute(
                &mut s,
                "design.extrude",
                params.clone(),
                ExecOptions::default(),
            )
            .expect_err("refused");
        assert!(e.is(codes::OBJECT_MISSING_PROPERTY), "{params}: {e:?}");
        assert_eq!(
            e.fault().params.get("key"),
            Some(&json!("distance")),
            "{params}"
        );
    }
}

/// Volume of every body, in document order.
fn volumes(s: &mut Session) -> Vec<f64> {
    let r = run(s, "design.body.list", json!({}));
    r.as_array()
        .expect("bodies")
        .iter()
        .map(|b| b["volume_mm3"].as_f64().unwrap_or(f64::NAN))
        .collect()
}

/// The objects of `s` reread as from a file: no history.
fn reread(s: &Session) -> Session {
    let objects: Vec<gustave_document::Object> = s.doc.objects().cloned().collect();
    let doc = Document::from_parts(s.doc.meta.clone(), objects).expect("doc");
    poncelet_core::session(doc, "test")
}

/// R-1115 : un document enregistré avant les références (esquisse sur XY, esquisse sur
/// une face) reçoit ses références à l'ouverture, hors historique : aucune étape
/// d'annulation, formes calculées inchangées, et `design.sketch.references` n'a plus
/// rien à ajouter (l'éditeur n'écrit plus d'étape « Références »).
#[test]
fn opening_an_older_document_adds_the_sketch_references_outside_the_history() {
    let mut s = session();
    rectangle(&mut s, "Sketch1");
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "10 mm"}),
    );
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "Dessus", "face": "Extrude1/end"}),
    );
    run(
        &mut s,
        "sketch.add_circle",
        json!({"sketch": "Dessus", "center": [20.0, 10.0], "radius": "3 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Dessus", "distance": "4 mm", "operation": "cut"}),
    );
    // Relu comme depuis un fichier : il n'a pas encore ses références.
    let mut old = reread(&s);
    let before = volumes(&mut old);
    for name in ["Sketch1", "Dessus"] {
        let r = run(
            &mut old,
            "design.sketch.references",
            json!({"sketch": name}),
        );
        assert!(
            !r["added"].as_array().expect("added").is_empty(),
            "{name}: no reference yet"
        );
    }
    // Le même document relu, puis migré.
    let mut opened = reread(&s);
    assert_eq!(poncelet_core::sketch_refs::migrate_on_open(&mut opened), 2);
    assert_eq!(opened.doc.undo_depth(), 0, "{:?}", opened.doc.undo_labels());
    let after = volumes(&mut opened);
    assert!(
        !before.is_empty() && before.len() == after.len(),
        "{before:?} / {after:?}"
    );
    for (a, b) in before.iter().zip(&after) {
        assert!((a - b).abs() < 1e-9, "{before:?} → {after:?}");
    }
    for name in ["Sketch1", "Dessus"] {
        let r = run(
            &mut opened,
            "design.sketch.references",
            json!({"sketch": name}),
        );
        assert_eq!(r["added"], json!([]), "{name}: {r}");
    }
    let r = run(
        &mut opened,
        "design.sketch.references",
        json!({"sketch": "Dessus"}),
    );
    let keys: Vec<&str> = r["references"]
        .as_array()
        .expect("refs")
        .iter()
        .filter_map(|p| p[1].as_str())
        .collect();
    assert!(keys.iter().any(|k| k.starts_with("edge:")), "{keys:?}");
    assert_eq!(opened.doc.undo_depth(), 0);
    // Une seconde migration ne change rien.
    assert_eq!(poncelet_core::sketch_refs::migrate_on_open(&mut opened), 0);
}

/// R-1137 (reste) : un perçage qui débouche dans la paroi d'une poche garde un cylindre
/// exact quand sa pointe reste sous le fond de la poche (la paroi ne coupe que le
/// cylindre). Pointe coupée par la paroi : bord hyperbolique, la pointe et le cylindre
/// restent en facettes (comptés).
#[test]
fn a_hole_opening_into_a_pocket_wall_keeps_its_cylinder() {
    let mut s = session();
    run(&mut s, "sketch.create", json!({"name": "Base"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Base", "corner": [0, 0], "width": "60 mm", "height": "40 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Base", "distance": "20 mm"}),
    );
    // Poche ouverte x < 30, 8 mm de profondeur : paroi x = 30.
    run(&mut s, "sketch.create", json!({"name": "Pocket"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Pocket", "corner": [-5, -5], "width": "35 mm", "height": "50 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Pocket", "distance": "8 mm", "plane_offset": "20 mm",
               "direction": "reverse", "operation": "cut", "target": "Extrude1"}),
    );
    // Taraudage M6 borgne de 15 mm dont l'axe est à 1,3 mm de la paroi : la paroi coupe
    // le cylindre jusqu'au fond de la poche ; la pointe est 7 mm plus bas.
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "target": "Extrude2", "positions": [[31.3, 20]],
               "hole_type": "tapped", "size": "M6", "depth": "15 mm"}),
    );
    let dir = tempfile::tempdir().expect("tmp");
    let r = run(
        &mut s,
        "design.export",
        json!({ "path": dir.path().join("p.step") }),
    );
    assert_eq!(r["cylindrical_faces"], 1, "{r}");
    assert_eq!(r["conical_faces"], 1, "{r}");
    assert_eq!(r["faceted_curved"], 0, "{r}");
}
