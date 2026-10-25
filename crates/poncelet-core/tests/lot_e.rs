//! Revue doc 19, lot E (perçage et filetage) : filetage depuis des points (R-1202),
//! plusieurs faces en une étape (R-1203), limites d'un filetage personnalisé (R-1204),
//! appariement mâle / femelle sur les cotes (R-1206).

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Fault, Value};
use poncelet_core::codes;
use poncelet_core::threads::{
    CustomInput, CustomLimits, Hand, PairingVerdict, Thread, ThreadKind, custom_spec, find_size,
    pairing,
};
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

fn fails(s: &mut Session, op: &str, p: J) -> Fault {
    let n = s.doc.len();
    let e = poncelet_core::registry()
        .execute(
            s,
            op,
            p,
            ExecOptions {
                dry_run: false,
                confirmed: true,
            },
        )
        .expect_err("should fail");
    assert_eq!(s.doc.len(), n, "nothing created");
    e.fault()
}

fn out(s: &Session, name: &str, key: &str) -> Value {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc
        .outputs(o.id)
        .and_then(|out| out.get(key))
        .cloned()
        .unwrap_or_else(|| panic!("{name}.{key} ({:?})", s.doc.state(o.id)))
}

fn threads_of(s: &Session, name: &str) -> Vec<Thread> {
    match out(s, name, "threads") {
        Value::Json(j) => serde_json::from_value(j).expect("threads"),
        other => panic!("{other:?}"),
    }
}

fn volume(s: &Session, name: &str) -> f64 {
    out(s, name, "volume")
        .as_quantity()
        .map(|q| q.base_value())
        .expect("volume")
}

/// Circle of radius `r` at `c`, extruded `h` (a new body each time); returns the side.
fn shaft_at(s: &mut Session, sketch: &str, c: [f64; 2], r: f64, h: f64) -> String {
    run(s, "sketch.create", json!({"name": sketch}));
    run(
        s,
        "sketch.add_circle",
        json!({"sketch": sketch, "center": c, "radius": r}),
    );
    let res = run(
        s,
        "design.extrude",
        json!({"profile": sketch, "distance": format!("{h} mm"), "operation": "new"}),
    );
    let name = res["name"].as_str().expect("name").to_string();
    match out(s, &name, "topo_ids") {
        Value::List(l) => l
            .iter()
            .filter_map(|v| match v {
                Value::Text(t) if t.contains("side") => Some(t.clone()),
                _ => None,
            })
            .next()
            .expect("side"),
        other => panic!("{other:?}"),
    }
}

/// Block 40 × 40 × 20 (`Extrude1`).
fn block(s: &mut Session) {
    run(s, "sketch.create", json!({"name": "B"}));
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": "B", "corner": [0, 0], "width": "40 mm", "height": "40 mm"}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "B", "distance": "20 mm"}),
    );
}

#[test]
fn several_faces_are_threaded_in_one_undo_step() {
    let mut s = session();
    let a = shaft_at(&mut s, "S1", [0.0, 0.0], 5.0, 20.0);
    let b = shaft_at(&mut s, "S2", [30.0, 0.0], 4.0, 20.0);
    let n0 = s.doc.len();
    // Ø10 et Ø8 : chaque face sa désignation (proposition par face, R-1001).
    let r = run(
        &mut s,
        "design.thread",
        json!({"faces": [a, {"face": b, "designation": "M8"}], "designation": "M10"}),
    );
    assert_eq!(
        r["details"]["features"],
        json!(["Thread1", "Thread2"]),
        "{r}"
    );
    assert_eq!(r["created"].as_array().map(Vec::len), Some(2), "{r}");
    assert_eq!(threads_of(&s, "Thread1")[0].designation, "M10x1.5-6g");
    assert_eq!(threads_of(&s, "Thread2")[0].designation, "M8x1.25-6g");
    assert_eq!(s.doc.len(), n0 + 2);
    // Une seule étape d'annulation.
    run(&mut s, "core.history.undo", json!({}));
    assert_eq!(s.doc.len(), n0);
    // Tout ou rien : une face qui ne convient pas annule l'ensemble.
    let e = fails(
        &mut s,
        "design.thread",
        json!({"faces": [a, b], "designation": "M10"}),
    );
    assert!(e.is(codes::NEEDS_REPAIR), "{e}");
}

#[test]
fn points_are_drilled_and_tapped_in_one_step() {
    let mut s = session();
    block(&mut s);
    let v0 = volume(&s, "Extrude1");
    let n0 = s.doc.len();
    // Deux points sur la face du dessus (coordonnées) : un perçage taraudé M6.
    let r = run(
        &mut s,
        "design.thread",
        json!({"points": [[10, 10, 20], [30, 30, 20]], "designation": "M6"}),
    );
    assert_eq!(r["operation"], "hole", "{r}");
    assert_eq!(s.doc.len(), n0 + 1);
    let t = &threads_of(&s, "Hole1")[0];
    assert!(t.is_internal());
    assert_eq!(t.designation, "M6x1-6H");
    assert_eq!(t.faces.len(), 2);
    // Filet 1,5 × d = 9 mm, perçage 9 + 3 pas = 12 mm au Ø de taraudage (5 mm).
    assert_eq!(t.length_mm, Some(9.0));
    let tip = 2.5 / 59f64.to_radians().tan();
    let drilled = 2.0 * std::f64::consts::PI * 2.5 * 2.5 * (12.0 + tip / 3.0);
    let removed = v0 - volume(&s, "Hole1");
    assert!(
        (removed - drilled).abs() < 0.02 * drilled,
        "{removed} vs {drilled}"
    );
    run(&mut s, "core.history.undo", json!({}));
    assert_eq!(s.doc.len(), n0);
    // Points d'esquisse posée sur la face : perçage associatif (esquisse + ids).
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "P", "face": "Extrude1/end"}),
    );
    let mut refs = Vec::new();
    for (x, y) in [(10, 10), (30, 10)] {
        let id = run(
            &mut s,
            "sketch.add_point",
            json!({"sketch": "P", "x": x, "y": y}),
        )["entity"]
            .as_u64()
            .expect("id");
        refs.push(format!("P/P{id}"));
    }
    // Filetage personnalisé, longueur et profondeur de perçage réglées.
    run(
        &mut s,
        "design.thread",
        json!({"points": refs, "standard": "custom", "major_diameter": "8 mm", "pitch": "1.1 mm",
               "length": "10 mm", "hole_depth": "14 mm", "custom_name": "Spécial 8"}),
    );
    let hole = s.doc.by_name("Hole1").expect("hole");
    assert!(matches!(hole.props.get("sketch"), Some(Value::Ref(_))));
    let t = &threads_of(&s, "Hole1")[0];
    assert_eq!(t.family, "custom");
    assert_eq!(t.designation, "Ø8x1.1");
    assert_eq!(t.length_mm, Some(10.0));
    assert_eq!(
        t.custom.as_ref().and_then(|c| c.name.as_deref()),
        Some("Spécial 8")
    );
    assert_eq!(t.faces.len(), 2);
}

#[test]
fn faces_and_points_together_and_refusals() {
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[20, 20]], "diameter": 8.5, "extent": "through_all"}),
    );
    let n0 = s.doc.len();
    let r = run(
        &mut s,
        "design.thread",
        json!({"face": "Hole1/rev[1:4]", "points": [[8, 8, 20]], "designation": "M10"}),
    );
    assert_eq!(r["details"]["features"], json!(["Thread1", "Hole2"]), "{r}");
    run(&mut s, "core.history.undo", json!({}));
    assert_eq!(s.doc.len(), n0);
    // Noms donnés par l'interface : le préfixe du premier nom, celui des perçages.
    let r = run(
        &mut s,
        "design.thread",
        json!({"name": "Filetage1", "face": "Hole1/rev[1:4]", "points": [[8, 8, 20]],
               "designation": "M10", "hole_prefix": "Perçage"}),
    );
    assert_eq!(
        r["details"]["features"],
        json!(["Filetage1", "Perçage1"]),
        "{r}"
    );
    run(&mut s, "core.history.undo", json!({}));
    let e = fails(
        &mut s,
        "design.thread",
        json!({"points": [[8, 8, 20]], "designation": "M6", "representation": "modeled"}),
    );
    assert!(e.is(codes::THREAD_POINT_REFUSED), "{e}");
    assert_eq!(e.param_str("reason"), Some("modeled"));
    let e = fails(
        &mut s,
        "design.thread",
        json!({"points": ["Nowhere"], "designation": "M6"}),
    );
    assert_eq!(e.param_str("reason"), Some("unknown"), "{e}");
    let e = fails(
        &mut s,
        "design.thread",
        json!({"points": [[8, 8, 50]], "designation": "M6"}),
    );
    assert_eq!(e.param_str("reason"), Some("no_face"), "{e}");
}

fn custom(
    major: f64,
    pitch: f64,
    limits: Option<CustomLimits>,
) -> poncelet_core::threads::ThreadSpec {
    custom_spec(&CustomInput {
        major_mm: major,
        pitch_mm: Some(pitch),
        limits,
        ..CustomInput::default()
    })
    .expect("spec")
}

fn side(spec: &poncelet_core::threads::ThreadSpec, internal: bool) -> Thread {
    Thread::from_spec(
        spec,
        if internal {
            ThreadKind::Internal
        } else {
            ThreadKind::External
        },
        "",
        Hand::Right,
        1,
    )
    .expect("thread")
}

#[test]
fn custom_limits_are_recorded_and_validated() {
    let l = CustomLimits {
        major_min: Some(9.7),
        major_max: Some(9.9),
        pitch_max: Some(9.0),
        ..CustomLimits::default()
    };
    let t = side(&custom(10.0, 1.5, Some(l)), false);
    let lim = t.limits.expect("limits");
    let major = lim.major.expect("major");
    assert_eq!((major.min, major.max), (9.7, 9.9));
    assert_eq!(lim.pitch.expect("pitch").max, 9.0);
    // Aller-retour JSON : la définition complète est dans l'attribut.
    let j = serde_json::to_value(&t).expect("json");
    let back: Thread = serde_json::from_value(j).expect("back");
    assert_eq!(back.spec(), t.spec());
    // min > max refusé.
    let bad = custom_spec(&CustomInput {
        major_mm: 10.0,
        pitch_mm: Some(1.5),
        limits: Some(CustomLimits {
            pitch_min: Some(9.2),
            pitch_max: Some(9.0),
            ..CustomLimits::default()
        }),
        ..CustomInput::default()
    })
    .expect_err("refused");
    assert!(bad.contains("pitch_min"), "{bad}");
    // Propriétés du document : bornes et nom relus par la fonction.
    let mut s = session();
    let face = shaft_at(&mut s, "S", [0.0, 0.0], 5.0, 20.0);
    run(
        &mut s,
        "design.thread",
        json!({"face": face, "standard": "custom", "major_diameter": 10, "pitch": 1.5,
               "major_min": "9.7 mm", "major_max": "9.95 mm", "custom_name": "Arbre"}),
    );
    let t = &threads_of(&s, "Thread1")[0];
    let m = t.limits.and_then(|l| l.major).expect("major");
    assert_eq!((m.min, m.max), (9.7, 9.95));
    assert_eq!(
        t.custom.as_ref().and_then(|c| c.name.as_deref()),
        Some("Arbre")
    );
}

#[test]
fn custom_pairing_is_judged_on_the_dimensions() {
    // Femelle Ø10 × 1,5 (zones indicatives), mâle Ø10 × 1,5 jeu 0,1 sur le diamètre.
    let female = side(&custom(10.0, 1.5, None), true);
    let male = side(&custom(9.9, 1.5, None), false);
    let v = pairing(&male, &female);
    assert_eq!(v.verdict, PairingVerdict::Ok, "{v:?}");
    assert_eq!(v.code, "dimensions_ok");
    assert_eq!(v.params["gap_mm"], json!("0.1"), "{v:?}");
    // Mâle au même diamètre de base : jeu nul, contact sans interférence ; un
    // avertissement « sans jeu » depuis le lot H2 (R-1553), plus un « bon » sans réserve.
    let v = pairing(&side(&custom(10.0, 1.5, None), false), &female);
    assert_eq!(
        (v.verdict, v.code),
        (PairingVerdict::Warning, "no_clearance"),
        "{v:?}"
    );
    // Mâle trop gros : interférence, diamètre fautif et écart.
    let big = side(&custom(10.2, 1.5, None), false);
    let v = pairing(&big, &female);
    assert_eq!(v.verdict, PairingVerdict::Error);
    assert_eq!(v.code, "clearance", "{v:?}");
    assert_eq!(v.params["gap_mm"], json!("-0.2"), "{v:?}");
    // Pas différents.
    let v = pairing(&side(&custom(10.0, 1.25, None), false), &female);
    assert_eq!((v.verdict, v.code), (PairingVerdict::Error, "pitch"));
    assert_eq!(v.params["gap_mm"], json!("0.25"));
    // Angle différent.
    let w55 = custom_spec(&CustomInput {
        major_mm: 9.9,
        pitch_mm: Some(1.5),
        flank_angle_deg: Some(55.0),
        ..CustomInput::default()
    })
    .expect("55");
    let v = pairing(&side(&w55, false), &female);
    assert_eq!(v.code, "angle", "{v:?}");
    // Mâle trop petit : plus d'engagement radial.
    let v = pairing(&side(&custom(8.0, 1.5, None), false), &female);
    assert_eq!(v.code, "engagement", "{v:?}");
    // Bornes saisies : diamètre moyen maxi du mâle au-dessus du mini de la femelle.
    let tight = side(
        &custom(
            10.0,
            1.5,
            Some(CustomLimits {
                pitch_max: Some(9.1),
                ..CustomLimits::default()
            }),
        ),
        false,
    );
    let v = pairing(&tight, &female);
    assert_eq!(v.code, "clearance");
    assert_eq!(v.params["diameter"], json!("pitch"), "{v:?}");
    // Une vis M10 de table dans un taraudage personnalisé Ø10 × 1,5.
    let m10 = side(find_size("M10").expect("M10"), false);
    let v = pairing(&m10, &female);
    assert_eq!(v.verdict, PairingVerdict::Ok, "{v:?}");
    // Sens et entrées restent vérifiés avant les cotes.
    let lh = Thread::from_spec(
        &custom(9.9, 1.5, None),
        ThreadKind::External,
        "",
        Hand::Left,
        1,
    )
    .expect("lh");
    assert_eq!(pairing(&lh, &female).code, "hand");
}

#[test]
fn old_documents_read_the_same() {
    // Un taraudage normalisé garde un attribut sans `custom`, une entrée et la même
    // longueur par défaut (profondeur − 3 pas).
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[10, 10]], "hole_type": "tapped", "size": "M6", "depth": "12 mm"}),
    );
    let t = &threads_of(&s, "Hole1")[0];
    assert_eq!(t.starts, 1);
    assert!(t.custom.is_none());
    assert_eq!(t.length_mm, Some(9.0));
    let j = serde_json::to_value(t).expect("json");
    assert!(j.get("custom").is_none());
}

/// Thread built from the dimensions of [`poncelet_core::threads::mating_thread`].
fn from_mating(m: &poncelet_core::threads::MatingThread) -> Thread {
    let spec = custom_spec(&CustomInput {
        major_mm: m.major_mm,
        pitch_mm: m.pitch_mm,
        tpi: m.tpi,
        flank_angle_deg: Some(m.flank_angle_deg),
        depth_mm: m.depth_mm,
        limits: Some(m.limits),
        ..CustomInput::default()
    })
    .expect("mating spec");
    side(&spec, m.internal)
}

#[test]
fn a_mating_thread_has_exactly_the_clearance_asked() {
    use poncelet_core::threads::mating_thread;
    // Mâle personnalisé Ø12 × 1,25 à 55°, diamètre moyen borné.
    let male_spec = custom_spec(&CustomInput {
        major_mm: 12.0,
        pitch_mm: Some(1.25),
        flank_angle_deg: Some(55.0),
        limits: Some(CustomLimits {
            pitch_min: Some(11.1),
            pitch_max: Some(11.18),
            ..CustomLimits::default()
        }),
        ..CustomInput::default()
    })
    .expect("male");
    let male = side(&male_spec, false);
    let f = mating_thread(&male, 0.05).expect("female");
    assert!(f.internal && f.designation.is_none());
    assert_eq!((f.pitch_mm, f.flank_angle_deg), (Some(1.25), 55.0));
    assert_eq!(f.limits.pitch_min, Some(11.23));
    let v = pairing(&male, &from_mating(&f));
    assert_eq!(
        (v.verdict, v.code),
        (PairingVerdict::Ok, "dimensions_ok"),
        "{v:?}"
    );
    assert_eq!(v.params["gap_mm"], json!("0.05"), "{v:?}");
    // Dans l'autre sens : un mâle pour cette femelle, jeu nul.
    let female = from_mating(&f);
    let m = mating_thread(&female, 0.0).expect("male again");
    assert!(!m.internal);
    let v = pairing(&from_mating(&m), &female);
    // Jeu nul : contact « sans jeu », pas une interférence (lot H2, R-1553).
    assert_eq!(
        (v.verdict, v.code),
        (PairingVerdict::Warning, "no_clearance"),
        "{v:?}"
    );
    assert_eq!(v.params["gap_mm"], json!("0"), "{v:?}");
    // Une vis de table, jeu nul : la désignation de la même ligne.
    let m10 = side(find_size("M10").expect("M10"), false);
    let t = mating_thread(&m10, 0.0).expect("tap");
    assert_eq!(t.designation.as_deref(), Some("M10x1.5"));
    // Jeu négatif refusé.
    assert!(mating_thread(&m10, -0.1).is_err());
}
