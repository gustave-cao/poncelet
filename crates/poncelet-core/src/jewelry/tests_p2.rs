//! Phase 2 of the jewellery review (doc 23, P2): rows of stones, shoulders and heads,
//! keel, weight range… Every addition: closed geometry, no stone in the metal in both
//! states, a clean casting check on the nominal cases.

use super::inspect::{Bvh, shells, stone_in_metal};
use super::tests_seats::{body_mesh, exec, run, session};
use gustave_api::Session;
use serde_json::{Value as J, json};

/// Stones of `stones` inside the metal of `body` (points 0.02 mm inside the stone).
pub(super) fn stones_in_metal(s: &mut Session, body: &str, stones: &[String]) -> Vec<String> {
    let metal = body_mesh(s, body).unwrap_or_else(|| panic!("{body} in error"));
    assert!(metal.edge_stats().is_closed_manifold(), "{body} not closed");
    assert_eq!(shells(&metal).len(), 1, "{body} in pieces");
    let bvh = Bvh::new(&metal);
    stones
        .iter()
        .filter_map(|g| {
            let m = body_mesh(s, g).expect("stone");
            let p = stone_in_metal(&m, &bvh, 0.02);
            (p.inside > 0 && p.depth_mm > 0.025).then(|| format!("{g}: {p:?}"))
        })
        .collect()
}

/// `true` when the list of notes has one of `kind` (its stable kind, not a text).
pub(super) fn has_note(notes: &J, kind: &str) -> bool {
    notes
        .as_array()
        .is_some_and(|a| a.iter().any(|n| n["kind"] == kind))
}

pub(super) fn names(v: &J) -> Vec<String> {
    v.as_array()
        .expect("names")
        .iter()
        .map(|n| n.as_str().expect("name").to_string())
        .collect()
}

/// Both states: closed, one piece, no stone in the metal; casting check without
/// errors.
pub(super) fn check_both_states(s: &mut Session, body: &str, stones: &[String]) {
    let has_settings = s.doc.objects().any(|o| o.kind == super::SETTING_KIND);
    for state in ["set", "open"] {
        if has_settings {
            run(s, "design.setting.state", json!({"state": state}));
        }
        if state == "open" {
            // Siège ouvert à 100 % pour ce contrôle : à 95–98 %, il est volontairement
            // plus petit que la pierre (repris à la fraise), comme pour E-22.
            let settings: Vec<String> = s
                .doc
                .objects()
                .filter(|o| o.kind == super::SETTING_KIND)
                .map(|o| o.name.clone())
                .collect();
            for n in settings {
                run(
                    s,
                    "core.property.set",
                    json!({"object": n, "key": "seat_pct", "value": 100}),
                );
            }
        }
        let bad = stones_in_metal(s, body, stones);
        assert!(bad.is_empty(), "{state}: {bad:#?}");
    }
    let r = run(s, "design.casting.check", json!({}));
    let errors: Vec<&J> = r["issues"]
        .as_array()
        .expect("issues")
        .iter()
        .filter(|i| i["severity"] == "error")
        .collect();
    let short: Vec<String> = errors
        .iter()
        .map(|i| format!("{} {} {} at {}", i["kind"], i["body"], i["values"], i["at"]))
        .collect();
    assert!(errors.is_empty(), "{} errors: {short:#?}", errors.len());
}

#[test]
fn a08_full_eternity_band() {
    // US 7 (17,3 mm), anneau plat de 3 × 2 mm, ronds de 2 mm sertis grain.
    let mut s = session();
    run(
        &mut s,
        "design.ring",
        json!({"system": "us", "size": "7", "width": 3.2, "thickness": 2.0, "profile": "flat"}),
    );
    let r = run(
        &mut s,
        "design.gem.row",
        json!({"layout": "ring", "cut": "round", "diameter": 2.0}),
    );
    let n = r["count"].as_u64().expect("count") as usize;
    // Tour au niveau des rondistes ÷ (2 + 0,2 mm).
    let expect = (r["length_mm"].as_f64().expect("len") / 2.2).floor() as usize;
    assert!(n.abs_diff(expect) <= 1, "{n} vs {expect}");
    assert!(r["gap_mm"].as_f64().expect("gap") >= 0.2 - 1e-6, "{r}");
    assert!(has_note(&r["notes"], "not_resizable"), "{r}");
    let stones = names(&r["stones"]);
    assert_eq!(stones.len(), n);
    assert_eq!(names(&r["settings"]).len(), n);
    // Une étape d'annulation.
    run(&mut s, "core.history.undo", json!({}));
    assert!(s.doc.by_name("Gem1").is_none());
    run(&mut s, "core.history.redo", json!({}));
    check_both_states(&mut s, "Ring1", &stones);
}

#[test]
fn a08_half_eternity_and_too_many_stones() {
    let mut s = session();
    run(
        &mut s,
        "design.ring",
        json!({"size": "54", "width": 3.0, "thickness": 2.0, "profile": "flat"}),
    );
    let r = run(
        &mut s,
        "design.gem.row",
        json!({"cut": "round", "diameter": 1.8, "arc": 120, "style": "seat"}),
    );
    assert!(!has_note(&r["notes"], "domed_band"), "{r}");
    assert_eq!(r["layout"], json!("ring"));
    assert!(!has_note(&r["notes"], "not_resizable"));
    let stones = names(&r["stones"]);
    check_both_states(&mut s, "Ring1", &stones);
    // Écart sous 0,15 mm et trop de pierres : refusés, rien n'est créé.
    let before = s.doc.objects().count();
    for p in [
        json!({"cut": "round", "diameter": 1.8, "gap": 0.1}),
        json!({"cut": "round", "diameter": 1.8, "count": 80}),
    ] {
        let e = exec(&mut s, "design.gem.row", p).expect_err("refused");
        assert!(e.contains("row.invalid"), "{e}");
    }
    assert_eq!(s.doc.objects().count(), before);
}

#[test]
fn a08_simple_pave_in_a_plate() {
    let mut s = session();
    run(
        &mut s,
        "design.plate",
        json!({"name": "Plate", "width": 12, "height": 10, "thickness": 2.5}),
    );
    let r = run(
        &mut s,
        "design.gem.row",
        json!({"layout": "grid", "cut": "round", "diameter": 1.5, "count": 4, "rows": 3,
               "stagger": true, "x": 3, "y": 5, "target": "Plate"}),
    );
    assert_eq!(r["count"], json!(12));
    let stones = names(&r["stones"]);
    check_both_states(&mut s, "Plate", &stones);
}

#[test]
fn a08_channel_rail_on_a_ring() {
    let mut s = session();
    run(
        &mut s,
        "design.ring",
        json!({"size": "54", "width": 3.0, "thickness": 1.8, "profile": "flat"}),
    );
    let r = run(
        &mut s,
        "design.gem.row",
        json!({"cut": "round", "diameter": 2.0, "arc": 90, "style": "channel"}),
    );
    let stones = names(&r["stones"]);
    check_both_states(&mut s, "Ring1", &stones);
}

#[test]
fn a16_halo_round_a_centre_stone() {
    let mut s = session();
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 6.5}),
    );
    let r = run(
        &mut s,
        "design.gem.row",
        json!({"layout": "halo", "around": "Gem1", "cut": "round", "diameter": 1.2}),
    );
    let n = r["count"].as_u64().expect("count");
    assert!((16..=24).contains(&n), "{r}");
    let frame = r["frame"].as_str().expect("frame").to_string();
    let mut stones = names(&r["stones"]);
    stones.push("Gem1".into());
    check_both_states(&mut s, &frame, &stones);
    // Le halo suit la pierre centrale.
    let before = body_mesh(&mut s, "Gem2").expect("gem2").bbox().min.x;
    run(
        &mut s,
        "core.property.set",
        json!({"object": "Gem1", "key": "x", "value": "5 mm"}),
    );
    let after = body_mesh(&mut s, "Gem2").expect("gem2").bbox().min.x;
    assert!((after - before - 5.0).abs() < 1e-6, "{before} → {after}");
}

#[test]
fn a09_shoulders_seat_and_cathedral_under_a_basket_head() {
    for (cathedral, galleries) in [(0.0, 2), (1.5, 1), (1.5, 2)] {
        let mut s = session();
        run(
            &mut s,
            "design.ring",
            json!({"size": "54", "width": 2.0, "thickness": 1.6, "top_width": 3.2,
                   "top_thickness": 2.2, "seat": 4.0, "cathedral": cathedral}),
        );
        let ring = body_mesh(&mut s, "Ring1").expect("ring");
        assert!(ring.edge_stats().is_closed_manifold());
        assert_eq!(shells(&ring).len(), 1);
        // Plus large et plus épais en haut qu'en bas.
        let bb = ring.bbox();
        assert!((bb.max.z - (54.0 / std::f64::consts::PI / 2.0 + 2.2)).abs() < 0.05 + cathedral);
        run(
            &mut s,
            "design.gem",
            json!({"cut": "round", "diameter": 6.0}),
        );
        run(
            &mut s,
            "design.setting",
            json!({"gem": "Gem1", "style": "prong", "target": "Ring1", "galleries": galleries}),
        );
        run(
            &mut s,
            "design.gem.place",
            json!({"gem": "Gem1", "how": "head"}),
        );
        check_both_states(&mut s, "Ring1", &["Gem1".to_string()]);
    }
}

#[test]
fn a09_a_basket_has_two_galleries_or_says_why_not() {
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
    let one = body_mesh(&mut s, "Setting1").expect("one").volume();
    run(
        &mut s,
        "core.property.set",
        json!({"object": "Setting1", "key": "galleries", "value": 2}),
    );
    let two = body_mesh(&mut s, "Setting1").expect("two").volume();
    assert!(two > one * 1.05, "{one} → {two}");
    let mut s = session();
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 1.5}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "prong", "galleries": 2}),
    );
    let o = s.doc.by_name("Setting1").expect("setting");
    let alerts = s
        .doc
        .outputs(o.id)
        .and_then(|out| out.get("alerts"))
        .cloned();
    assert!(
        format!("{alerts:?}").contains("gallery_close"),
        "{alerts:?}"
    );
}

#[test]
fn a10_a_trade_oval_has_a_keel_and_its_seat_follows() {
    use super::cut::Cut;
    use super::gem::GemSpec;
    for pavilion in [
        super::shape::PavilionStyle::Brilliant,
        super::shape::PavilionStyle::Step,
    ] {
        let mut spec = GemSpec::new(Cut::Oval, 7.0, Some(5.0));
        spec.shape.pavilion = Some(pavilion);
        let point = spec.build().expect("point");
        spec.shape.keel_pct = Some(20.0);
        let keel = spec.build().expect("keel");
        let m = keel.mesh("K").expect("mesh");
        assert!(m.edge_stats().is_closed_manifold(), "{pavilion:?}");
        // La colette est une arête le long de la longueur : à peu près 20 % de 7 mm.
        let low: Vec<f64> = m
            .positions
            .iter()
            .filter(|p| p.z < keel.bottom + 0.02)
            .map(|p| p.x)
            .collect();
        let span = low.iter().cloned().fold(f64::MIN, f64::max)
            - low.iter().cloned().fold(f64::MAX, f64::min);
        assert!((0.8..=1.6).contains(&span), "{pavilion:?}: keel {span}");
        assert!(
            m.volume() > point.mesh("P").expect("p").volume(),
            "{pavilion:?}"
        );
    }
    // Refus au-delà de 40 % ; pas de quille sur un rond.
    let mut spec = GemSpec::new(Cut::Oval, 7.0, Some(5.0));
    spec.shape.keel_pct = Some(60.0);
    assert!(spec.build().is_err());
    for style in ["prong", "bezel"] {
        let mut s = session();
        run(
            &mut s,
            "design.gem",
            json!({"cut": "oval", "length": 7, "width": 5, "keel_pct": 20, "material": "corundum"}),
        );
        run(
            &mut s,
            "design.setting",
            json!({"gem": "Gem1", "style": style}),
        );
        check_both_states(&mut s, "Setting1", &["Gem1".to_string()]);
    }
}

#[test]
fn a11_coloured_stones_take_trade_depths_and_a_depth_range() {
    let mut s = session();
    let sap = run(
        &mut s,
        "design.gem.estimate",
        json!({"cut": "oval", "length": 7, "width": 5, "material": "corundum"}),
    );
    // Profondeur des pierres de couleur : 60 à 70 % (JCK) ; la qualité « commerciale »
    // est au haut de la plage (environ 70 %).
    let d = sap["dimensions"]["depth_pct"].as_f64().expect("depth");
    assert!((60.0..=71.0).contains(&d), "{d}");
    let r = &sap["carats_depth_range"];
    let (lo, hi) = (r[0].as_f64().expect("lo"), r[1].as_f64().expect("hi"));
    // Saphir ovale 7 × 5 du commerce : 0,67 à 1,04 ct (GemSelect) ; la fourchette du
    // modèle tombe dedans.
    assert!(lo > 0.6 && hi < 1.1 && hi > lo, "{lo} … {hi}");
    // Le diamant garde les proportions bien taillées, sans fourchette de profondeur.
    let dia = run(
        &mut s,
        "design.gem.estimate",
        json!({"cut": "oval", "length": 7, "width": 5}),
    );
    assert!(dia["carats_depth_range"].is_null());
    assert!(dia["dimensions"]["depth_pct"].as_f64().expect("d") < d);
    // Profondeur mesurée : plus de fourchette.
    let m = run(
        &mut s,
        "design.gem.estimate",
        json!({"cut": "oval", "length": 7, "width": 5, "material": "corundum", "depth": 3.2}),
    );
    assert!(m["carats_depth_range"].is_null());
    // La pierre créée garde la qualité prise d'office, et une qualité donnée l'emporte.
    run(
        &mut s,
        "design.gem",
        json!({"cut": "oval", "length": 7, "width": 5, "material": "corundum"}),
    );
    let q = s
        .doc
        .by_name("Gem1")
        .and_then(|o| o.props.get("quality").cloned());
    assert_eq!(q, Some(gustave_document::Value::Text("commercial".into())));
    let p = run(
        &mut s,
        "design.gem.estimate",
        json!({"cut": "oval", "length": 7, "width": 5, "material": "corundum", "quality": "precision"}),
    );
    assert!(p["dimensions"]["depth_pct"].as_f64().expect("p") < d);
}

#[test]
fn a13_openings_under_the_stones_take_four_shapes() {
    let mut volumes = Vec::new();
    for shape in ["outline", "round", "square", "cone"] {
        let mut s = session();
        run(
            &mut s,
            "design.gem",
            json!({"cut": "round", "diameter": 5.0}),
        );
        run(
            &mut s,
            "design.setting",
            json!({"gem": "Gem1", "style": "bezel", "hole_pct": 50, "hole_shape": shape}),
        );
        volumes.push(body_mesh(&mut s, "Setting1").expect("bezel").volume());
        check_both_states(&mut s, "Setting1", &["Gem1".to_string()]);
    }
    // Le carré (côté = diamètre) enlève plus que le rond ; le cône plus que le rond.
    assert!(
        volumes[2] < volumes[1] && volumes[3] < volumes[1],
        "{volumes:?}"
    );
    // Un ajour de 0,4 mm est sous le minimum de 0,5 mm.
    let mut s = session();
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 2.0}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "bezel", "hole_pct": 20, "hole_shape": "round"}),
    );
    let o = s.doc.by_name("Setting1").expect("setting");
    let alerts = s
        .doc
        .outputs(o.id)
        .and_then(|out| out.get("alerts"))
        .cloned();
    assert!(format!("{alerts:?}").contains("hole_small"), "{alerts:?}");
    assert!(
        exec(
            &mut s,
            "design.setting",
            json!({"gem": "Gem1", "style": "bezel", "hole_shape": "star"})
        )
        .is_err()
    );
}

#[test]
fn a12_the_edge_is_found_on_a_target_photo_and_fitted() {
    // Mire (carré noir de 20 mm) à 15 px/mm, ovale 7,4 × 5,2 mm sombre avec un reflet.
    let (w, h, k) = (900u32, 560u32, 15.0);
    let (cx, cy) = (620.0, 280.0);
    let img = image::GrayImage::from_fn(w, h, |x, y| {
        let (xf, yf) = (f64::from(x), f64::from(y));
        let mut v = if x % 15 == 0 || y % 15 == 0 { 200 } else { 236 };
        if (60.0..360.0).contains(&xf) && (130.0..430.0).contains(&yf) {
            v = 15;
        }
        let e = ((xf - cx) / (3.7 * k)).powi(2) + ((yf - cy) / (2.6 * k)).powi(2);
        if e <= 1.0 {
            v = if e < 0.05 { 200 } else { 45 };
        }
        image::Luma([v])
    });
    let dir = std::env::temp_dir().join(format!("bj-p2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("ovale.png");
    img.save(&path).expect("png");
    let mut s = session();
    let r = run(
        &mut s,
        "design.gem.photo_edge",
        json!({"path": path.to_string_lossy(), "cut": "oval"}),
    );
    let scale = r["px_per_mm"].as_f64().expect("scale");
    assert!((scale - k).abs() < 0.2, "{scale}");
    assert!(r["points"].as_array().expect("points").len() >= 24, "{r}");
    let (l, wd) = (
        r["fit"]["length"].as_f64().expect("l"),
        r["fit"]["width"].as_f64().expect("w"),
    );
    assert!(
        (l - 7.4).abs() < 0.1 && (wd - 5.2).abs() < 0.1,
        "{l} × {wd}"
    );
    assert!(r["apply"]["length"].is_number());
    // Une photo sans pierre : refusée avec un message.
    let blank = image::GrayImage::from_pixel(200, 200, image::Luma([236]));
    let p2 = dir.join("vide.png");
    blank.save(&p2).expect("png");
    assert!(
        exec(
            &mut s,
            "design.gem.photo_edge",
            json!({"path": p2.to_string_lossy(), "px_per_mm": 10})
        )
        .is_err()
    );
}

#[test]
fn a15_a_bail_on_a_pendant_and_a_post_pad_on_an_earring() {
    let mut s = session();
    run(
        &mut s,
        "design.plate",
        json!({"name": "Pendant", "width": 12, "height": 16, "thickness": 1.5}),
    );
    // Bélière au milieu du haut de la plaque, chaîne de 2,5 mm.
    let r = run(
        &mut s,
        "design.finding",
        json!({"type": "bail", "chain": 2.5, "x": 6, "y": 16, "z": 0.75, "target": "Pendant"}),
    );
    assert_eq!(r["body"], json!("Pendant"));
    let o = s.doc.by_name("Finding1").expect("bail");
    let d = s
        .doc
        .outputs(o.id)
        .and_then(|out| out.get("inside_diameter").cloned());
    assert_eq!(d, Some(gustave_document::Value::Real(4.25)));
    let m = body_mesh(&mut s, "Pendant").expect("pendant");
    assert!(m.edge_stats().is_closed_manifold());
    assert_eq!(shells(&m).len(), 1);
    assert!(m.bbox().max.y > 16.0 + 4.25, "{:?}", m.bbox());
    check_both_states(&mut s, "Pendant", &[]);
    // Boucle d'oreille : plot de tige au dos ; lourde, elle est signalée.
    for (t, heavy) in [(1.0, false), (6.0, true)] {
        let mut s = session();
        run(
            &mut s,
            "design.plate",
            json!({"name": "Earring", "width": 10, "height": 10, "thickness": t}),
        );
        run(
            &mut s,
            "design.finding",
            json!({"type": "post", "x": 5, "y": 5, "z": 0, "target": "Earring"}),
        );
        let m = body_mesh(&mut s, "Earring").expect("earring");
        assert!(m.edge_stats().is_closed_manifold());
        assert_eq!(shells(&m).len(), 1);
        assert!(m.bbox().min.z < -1.5, "{:?}", m.bbox());
        check_both_states(&mut s, "Earring", &[]);
        let sum = run(&mut s, "design.jewel.summary", json!({}));
        assert_eq!(has_note(&sum["notes"], "earring_heavy"), heavy, "{sum}");
    }
}

#[test]
fn phase1_leftovers_tiny_marquise_and_large_emerald() {
    // Restes de la phase 1 (doc 23, E-04) : navette de 1,5 × 0,75 mm sertie à griffes,
    // émeraude de 27 × 20 mm sertie.
    for (cut, l, w, state) in [
        ("marquise", 1.5, 0.75, "set"),
        ("marquise", 1.5, 0.75, "open"),
        ("emerald", 27.0, 20.0, "set"),
        ("emerald", 27.0, 20.0, "open"),
    ] {
        let mut s = session();
        run(
            &mut s,
            "design.gem",
            json!({"cut": cut, "length": l, "width": w}),
        );
        run(
            &mut s,
            "design.setting",
            json!({"gem": "Gem1", "style": "prong", "state": state, "seat_pct": 100}),
        );
        let bad = stones_in_metal(&mut s, "Setting1", &["Gem1".to_string()]);
        assert!(bad.is_empty(), "{cut} {state}: {bad:?}");
    }
}
