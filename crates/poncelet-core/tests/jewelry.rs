//! Bijouterie (doc 22, ADR-0040) : pierres paramétriques, estimations d'achat et sertis
//! dans un document — création, poids, suivi de la pierre, « à réparer ».

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Fault, ObjectState, Value};
use serde_json::{Value as J, json};

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J) -> Result<ExecResult, Fault> {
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
        .map_err(|e| e.fault())
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p).unwrap_or_else(|e| panic!("{op}: {e:?}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn out(s: &Session, name: &str, key: &str) -> Value {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc
        .outputs(o.id)
        .and_then(|out| out.get(key))
        .cloned()
        .unwrap_or_else(|| panic!("{name}.{key} ({:?})", s.doc.state(o.id)))
}

fn real(s: &Session, name: &str, key: &str) -> f64 {
    match out(s, name, key) {
        Value::Real(x) => x,
        Value::Int(i) => i as f64,
        Value::Quantity(q) => q.base_value(),
        other => panic!("{name}.{key}: {other:?}"),
    }
}

fn state(s: &Session, name: &str) -> ObjectState {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc.state(o.id)
}

#[test]
fn a_round_brilliant_of_6_5_mm_weighs_one_carat() {
    let mut s = session();
    let r = run(
        &mut s,
        "design.gem",
        json!({"cut": "rond brillant", "diameter": 6.5}),
    );
    assert_eq!(r["name"], "Gem1");
    let ct = real(&s, "Gem1", "carats");
    assert!((ct - 1.0).abs() < 0.08, "{ct}");
    // Masse = volume × densité du diamant ; 1 ct = 0,2 g.
    let mass_g = real(&s, "Gem1", "mass") * 1000.0;
    assert!((mass_g / 0.2 - ct).abs() < 1e-6);
    assert_eq!(real(&s, "Gem1", "faces") as usize, 58);
    match out(&s, "Gem1", "facets") {
        Value::List(l) => assert_eq!(l[0], Value::Text("table".into())),
        other => panic!("{other:?}"),
    }
}

#[test]
fn estimate_gives_dimensions_weight_and_calibrated_sizes() {
    let mut s = session();
    let e = run(
        &mut s,
        "design.gem.estimate",
        json!({"cut": "ovale", "length": 7.1, "width": 5.05, "material": "saphir"}),
    );
    assert_eq!(e["calibrated"][0]["label"], "7×5");
    assert!(e["dimensions"]["depth_mm"].as_f64().expect("depth") > 2.8);
    let ct = e["carats_trade"].as_f64().expect("ct");
    // Ovale 7 × 5 en saphir : 0,8 ct à la formule (pierre de couleur bien taillée).
    assert!((0.7..1.3).contains(&ct), "{ct}");
    let inv = run(
        &mut s,
        "design.gem.estimate",
        json!({"cut": "round", "carats": 2}),
    );
    assert_eq!(inv["from_weight"], true);
    let d = inv["length"].as_f64().expect("d");
    assert!((d - 8.1).abs() < 0.2, "{d}");
    // Rien n'est créé.
    assert_eq!(s.doc.objects().count(), 0);
    let cuts = run(&mut s, "design.gem.cuts", json!({}));
    assert!(cuts["cuts"].as_array().expect("cuts").len() >= 17);
    assert!(cuts["styles"].as_array().expect("styles").len() >= 9);
}

#[test]
fn every_standalone_setting_builds_around_a_round_stone() {
    for style in [
        "prong",
        "bezel",
        "half_bezel",
        "channel",
        "tension",
        "illusion",
    ] {
        let mut s = session();
        run(
            &mut s,
            "design.gem",
            json!({"cut": "round", "diameter": 6.0}),
        );
        let r = run(
            &mut s,
            "design.setting",
            json!({"gem": "Gem1", "style": style}),
        );
        assert_eq!(r["name"], "Setting1");
        assert_eq!(state(&s, "Setting1"), ObjectState::Ok, "{style}");
        assert!(real(&s, "Setting1", "volume") > 1.0, "{style}");
        assert!(
            matches!(out(&s, "Setting1", "valid"), Value::Bool(true)),
            "{style}"
        );
        assert_eq!(
            out(&s, "Setting1", "material"),
            Value::Text("gold-18k-yellow".into())
        );
        let pt = run(&mut s, "design.material.list", json!({}));
        assert!(
            pt.as_array()
                .expect("list")
                .iter()
                .any(|m| m["id"] == "platinum-950")
        );
    }
}

#[test]
fn prong_heads_for_fancy_shapes() {
    for (cut, l, w) in [
        ("pear", 8.0, 5.0),
        ("marquise", 10.0, 5.0),
        ("princess", 5.0, 5.0),
        ("emerald", 7.0, 5.0),
        ("heart", 6.0, 6.0),
        ("trillion", 7.0, 6.06),
        ("oval", 8.0, 6.0),
    ] {
        let mut s = session();
        run(
            &mut s,
            "design.gem",
            json!({"cut": cut, "length": l, "width": w}),
        );
        let r = exec(
            &mut s,
            "design.setting",
            json!({"gem": "Gem1", "style": "prong"}),
        )
        .expect("setting");
        assert!(r.errors.is_empty(), "{cut}: {:?}", r.errors);
        assert_eq!(state(&s, "Setting1"), ObjectState::Ok, "{cut}");
        assert!(real(&s, "Setting1", "volume") > 1.0, "{cut}");
    }
}

#[test]
fn bead_seat_is_cut_into_a_plate() {
    let mut s = session();
    run(
        &mut s,
        "design.plate",
        json!({"name": "Plate", "width": 20, "height": 20, "thickness": 3}),
    );
    let v0 = real(&s, "Plate", "volume");
    // Rond de 3 mm, table à fleur de la face supérieure.
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 3, "x": 10, "y": 10, "plane_offset": 2.48}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "bead", "target": "Plate"}),
    );
    assert_eq!(state(&s, "Setting1"), ObjectState::Ok);
    let v1 = real(&s, "Setting1", "volume");
    assert!(v1 < v0 - 5.0, "seat removed {}", v0 - v1);
    assert_eq!(out(&s, "Setting1", "body"), Value::Text("Plate".into()));
    // Sans cible : refus codé.
    let e = exec(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "seat"}),
    )
    .expect_err("no target");
    assert!(e.is("setting.needs_target"), "{e:?}");
}

#[test]
fn the_setting_follows_its_stone_and_needs_repair_when_it_no_longer_fits() {
    let mut s = session();
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 5.0}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "bezel"}),
    );
    let v5 = real(&s, "Setting1", "volume");
    run(
        &mut s,
        "core.property.set",
        json!({"object": "Gem1", "key": "length", "value": "7 mm"}),
    );
    assert_eq!(state(&s, "Setting1"), ObjectState::Ok);
    let v7 = real(&s, "Setting1", "volume");
    assert!(v7 > v5 * 1.3, "{v5} → {v7}");
    // Un cabochon convient au serti clos, pas au serti grain.
    run(
        &mut s,
        "core.property.set",
        json!({"object": "Gem1", "key": "cut", "value": "cabochon"}),
    );
    assert_eq!(state(&s, "Setting1"), ObjectState::Ok);
    let _ = exec(
        &mut s,
        "core.property.set",
        json!({"object": "Gem1", "key": "cut", "value": "briolette"}),
    );
    match state(&s, "Setting1") {
        ObjectState::Error(f) => {
            assert!(f.is("feature.needs_repair"), "{f:?}");
            assert_eq!(f.params.get("select"), Some(&json!("gem")));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn bad_stones_are_refused_with_codes() {
    let mut s = session();
    let e = exec(
        &mut s,
        "design.gem",
        json!({"cut": "potato", "diameter": 5}),
    )
    .expect_err("cut");
    assert!(e.is("gem.unknown_cut"));
    let e = exec(
        &mut s,
        "design.gem",
        json!({"cut": "pear", "length": 5, "width": 5}),
    )
    .expect_err("pear");
    assert!(e.is("gem.invalid"));
    assert_eq!(e.params.get("key"), Some(&json!("length")));
    let e = exec(&mut s, "design.gem", json!({"cut": "round"})).expect_err("size");
    assert!(e.is("object.missing_property"));
}

#[test]
fn every_cut_takes_every_setting_it_suits() {
    every_cut_takes_every_setting_in(None);
}

#[test]
fn every_cut_takes_every_open_setting_it_suits() {
    every_cut_takes_every_setting_in(Some("open"));
}

fn every_cut_takes_every_setting_in(state_param: Option<&str>) {
    let cuts = poncelet_core::jewelry::cut::CUTS;
    let mut failures = Vec::new();
    for &cut in cuts {
        for style in [
            "prong",
            "bezel",
            "half_bezel",
            "channel",
            "tension",
            "illusion",
        ] {
            let mut s = session();
            run(
                &mut s,
                "design.gem",
                json!({"cut": cut.id(), "length": 7.0}),
            );
            let mut p = json!({"gem": "Gem1", "style": style});
            if let Some(st) = state_param {
                p["state"] = json!(st);
            }
            let r = exec(&mut s, "design.setting", p);
            match (r, state(&s, "Setting1")) {
                (Ok(_), ObjectState::Ok) => {}
                (Ok(_), ObjectState::Error(f)) if f.is("feature.needs_repair") => {
                    // Incompatibilité attendue (briolette, dos plat).
                    assert!(
                        cut.id() == "briolette"
                            || cut.id().starts_with("cabochon")
                            || cut.id() == "rose",
                        "{} / {style}: {f:?}",
                        cut.id()
                    );
                }
                (r, st) => failures.push(format!("{} / {style}: {:?} {st:?}", cut.id(), r.err())),
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn a_solitaire_ring_from_its_size_its_stone_and_its_head() {
    let mut s = session();
    let sizes = run(
        &mut s,
        "design.ring.size",
        json!({"system": "us", "size": "7"}),
    );
    assert_eq!(sizes["uk"], "N½");
    assert_eq!(sizes["fr"], "54.5");
    run(
        &mut s,
        "design.ring",
        json!({"system": "fr", "size": "54", "material": "platinum-950"}),
    );
    let top = real(&s, "Ring1", "top_z");
    let d = real(&s, "Ring1", "inside_diameter");
    assert!((d - 54.0 / std::f64::consts::PI).abs() < 0.01);
    // Masse du corps de bague en platine : quelques grammes.
    let grams = real(&s, "Ring1", "mass") * 1000.0;
    assert!((2.0..8.0).contains(&grams), "{grams} g");
    // Pierre posée au-dessus du corps de bague, le fil de base du chaton noyé dans le
    // corps de bague (pas de contact rasant), chaton fusionné avec lui.
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 6.5, "plane_offset": top + 2.6}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "prong", "target": "Ring1"}),
    );
    assert_eq!(state(&s, "Setting1"), ObjectState::Ok);
    assert_eq!(out(&s, "Setting1", "body"), Value::Text("Ring1".into()));
    let e = exec(&mut s, "design.ring", json!({"system": "uk", "size": "?"})).expect_err("size");
    assert!(e.is("ring.invalid"), "{e:?}");
}

/// Volume (mm³) and top (z, mm) of a body, from design.mass_properties.
fn volume_and_top(s: &mut Session, body: &str) -> (f64, f64) {
    let m = run(s, "design.mass_properties", json!({"body": body}));
    let b = &m["bodies"][0];
    (
        b["volume_mm3"].as_f64().expect("volume"),
        b["bbox"][1][2].as_f64().expect("top"),
    )
}

#[test]
fn a_setting_is_open_before_setting_and_closed_after() {
    let mut s = session();
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 6.5}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "prong"}),
    );
    let (v_set, top_set) = volume_and_top(&mut s, "Setting1");
    let table = real(&s, "Gem1", "carats"); // la pierre existe et se calcule
    assert!(table > 0.9);
    // Les deux états d'un même serti, par l'opération d'ensemble (une étape).
    let r = run(&mut s, "design.setting.state", json!({"state": "ouvert"}));
    assert_eq!(r["changed"], json!(["Setting1"]));
    assert_eq!(state(&s, "Setting1"), ObjectState::Ok);
    let (v_open, top_open) = volume_and_top(&mut s, "Setting1");
    // Griffes ouvertes : plus longues (au-dessus de la table) et plus épaisses
    // (surépaisseur de reprise).
    assert!(top_open > top_set + 0.8, "{top_open} vs {top_set}");
    assert!(v_open > v_set * 1.05, "{v_open} vs {v_set}");
    let again = run(&mut s, "design.setting.state", json!({"state": "open"}));
    assert_eq!(again["changed"], json!([]));
    run(&mut s, "core.history.undo", json!({}));
    let (v_back, _) = volume_and_top(&mut s, "Setting1");
    assert!((v_back - v_set).abs() < 1e-6 * v_set.max(1.0));
    assert!(exec(&mut s, "design.setting.state", json!({"state": "half"})).is_err());

    // Export : l'état imposé ne change pas la pièce ; les pierres restent dehors.
    let dir = std::env::temp_dir().join(format!("bj-state-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let open_stl = dir.join("open.stl");
    let set_stl = dir.join("set.stl");
    let e = run(
        &mut s,
        "design.export",
        json!({"path": open_stl.display().to_string(), "setting_state": "open",
               "exclude_stones": true}),
    );
    assert_eq!(e["setting_state"], json!("open"));
    assert_eq!(e["bodies"], json!(["Setting1"]));
    assert_eq!(e["stones_left_out"], json!(["Gem1"]));
    let e2 = run(
        &mut s,
        "design.export",
        json!({"path": set_stl.display().to_string(), "body": "Setting1"}),
    );
    assert!(e2.get("setting_state").is_none());
    assert_ne!(e["triangles"], e2["triangles"]);
    let o = s.doc.by_name("Setting1").expect("setting");
    assert!(o.props.get("state").is_none(), "the part is unchanged");
    let (v_after, _) = volume_and_top(&mut s, "Setting1");
    assert!((v_after - v_set).abs() < 1e-6 * v_set.max(1.0));
    let _ = std::fs::remove_dir_all(&dir);
}
