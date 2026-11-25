//! Phase 3 of the jewellery review (doc 23, P3): resizing, legal marks, printing,
//! sprues… Every addition: closed geometry and a clean casting check on the nominal
//! cases.

use super::tests_p2::{check_both_states, has_note, names};
use super::tests_seats::{body_mesh, exec, run, session};
use gustave_api::{ExecOptions, Session};
use serde_json::{Value as J, json};

fn dry(s: &mut Session, op: &str, p: J) -> J {
    crate::registry()
        .execute(
            s,
            op,
            p,
            ExecOptions {
                dry_run: true,
                confirmed: true,
            },
        )
        .map(|r| r.result)
        .unwrap_or_else(|e| panic!("{op}: {:?}", e.fault()))
}

fn notes_of(r: &J, kind: &str) -> Vec<J> {
    r["notes"]
        .as_array()
        .expect("notes")
        .iter()
        .filter(|n| n["kind"] == kind)
        .cloned()
        .collect()
}

fn solitaire(s: &mut Session) {
    run(
        s,
        "design.ring",
        json!({"size": "54", "width": 2.0, "thickness": 1.6, "top_width": 3.0,
               "top_thickness": 2.0}),
    );
    run(s, "design.gem", json!({"cut": "round", "diameter": 6.0}));
    run(
        s,
        "design.setting",
        json!({"gem": "Gem1", "style": "prong", "target": "Ring1"}),
    );
    run(s, "design.gem.place", json!({"gem": "Gem1", "how": "head"}));
}

#[test]
fn a24_a_solitaire_resized_keeps_its_stone_on_the_metal() {
    let mut s = session();
    solitaire(&mut s);
    let z0 = body_mesh(&mut s, "Gem1").expect("gem").bbox().min.z;
    // L'essai à blanc ne change rien.
    let d = dry(&mut s, "design.ring.resize", json!({"size": "58"}));
    assert_eq!(names(&d["moved"]), vec!["Gem1".to_string()], "{d}");
    let z = body_mesh(&mut s, "Gem1").expect("gem").bbox().min.z;
    assert!((z - z0).abs() < 1e-9);
    let r = run(&mut s, "design.ring.resize", json!({"size": "58"}));
    let delta = 4.0 / std::f64::consts::PI / 2.0;
    assert!(
        (r["radial_mm"].as_f64().expect("radial") - delta).abs() < 2e-3,
        "{r}"
    );
    assert_eq!(r["after"]["fr"], json!("58"));
    assert!(!notes_of(&r, "rebuilt").is_empty(), "{r}");
    assert!(
        r["mass_after_g"].as_f64() > r["mass_before_g"].as_f64(),
        "{r}"
    );
    assert!(r["issues"].as_array().expect("issues").is_empty(), "{r}");
    let z1 = body_mesh(&mut s, "Gem1").expect("gem").bbox().min.z;
    assert!((z1 - z0 - delta).abs() < 2e-3, "{z0} → {z1}");
    // Une seule étape d'annulation.
    run(&mut s, "core.history.undo", json!({}));
    let z2 = body_mesh(&mut s, "Gem1").expect("gem").bbox().min.z;
    assert!((z2 - z0).abs() < 1e-6, "{z0} → {z2}");
    run(&mut s, "core.history.redo", json!({}));
    check_both_states(&mut s, "Ring1", &["Gem1".to_string()]);
}

#[test]
fn a24_an_eternity_band_says_what_cannot_follow() {
    let mut s = session();
    run(
        &mut s,
        "design.ring",
        json!({"system": "us", "size": "7", "width": 3.2, "thickness": 2.0, "profile": "flat"}),
    );
    let row = run(
        &mut s,
        "design.gem.row",
        json!({"layout": "ring", "cut": "round", "diameter": 2.0}),
    );
    let stones = names(&row["stones"]);
    // Plus grand : les pierres suivent, l'écart grandit, le rang ne se remet pas à taille.
    let r = run(
        &mut s,
        "design.ring.resize",
        json!({"system": "us", "size": "7 1/2"}),
    );
    assert_eq!(names(&r["moved"]).len(), stones.len(), "{r}");
    assert!(has_note(&r["notes"], "not_resizable"), "{r}");
    let gap = notes_of(&r, "row_gap");
    assert!(
        gap[0]["values"]["gap_change_mm"].as_f64().expect("gap") > 0.0,
        "{r}"
    );
    check_both_states(&mut s, "Ring1", &stones);
    // Plus petit : les pierres se rapprochent, le contrôle le dit.
    let r = exec(
        &mut s,
        "design.ring.resize",
        json!({"system": "us", "size": "5"}),
    )
    .expect("resize");
    let close = r["issues"]
        .as_array()
        .expect("issues")
        .iter()
        .any(|i| i["kind"] == "stones_close");
    assert!(close, "{r}");
    run(&mut s, "core.history.undo", json!({}));
    // Bien plus petit : les pierres se chevaucheraient ; la mise à taille est refusée et
    // la bague reste à sa taille (doc 24, F-14).
    let before = body_mesh(&mut s, "Ring1").expect("ring").volume();
    let e = exec(
        &mut s,
        "design.ring.resize",
        json!({"system": "us", "size": "3"}),
    )
    .expect_err("refused");
    assert!(e.contains("ring.resize_overlap"), "{e}");
    let after = body_mesh(&mut s, "Ring1").expect("ring").volume();
    assert!((before - after).abs() < 1e-6);
}

#[test]
fn a24_a_finding_on_the_band_is_listed() {
    let mut s = session();
    run(&mut s, "design.ring", json!({"size": "54"}));
    run(
        &mut s,
        "design.finding",
        json!({"type": "bail", "chain": 2.0, "target": "Ring1", "z": 10.0}),
    );
    let r = run(&mut s, "design.ring.resize", json!({"size": "60"}));
    let fixed = notes_of(&r, "fixed_position");
    assert!(fixed.iter().any(|n| n["feature"] == "Finding1"), "{r}");
    assert!(r["moved"].as_array().expect("moved").is_empty());
}

#[test]
fn a23_the_summary_recalls_the_french_title_and_hallmark() {
    let mut s = session();
    run(
        &mut s,
        "design.ring",
        json!({"size": "54", "width": 4.0, "thickness": 2.0}),
    );
    let r = run(&mut s, "design.jewel.summary", json!({}));
    let l = &r["legal"][0];
    assert_eq!(l["fineness"], json!(750), "{r}");
    assert_eq!(l["legal_title"], json!(true));
    let g = r["metals"][0]["mass_finished_g"].as_f64().expect("mass");
    let expect = if g < 3.0 { "exempt" } else { "required" };
    assert_eq!(l["hallmark"], json!(expect), "{g} g");
    // Une bague d'argent de quelques grammes est dispensée du poinçon de garantie.
    let mut s = session();
    run(
        &mut s,
        "design.ring",
        json!({"size": "54", "material": "silver-925"}),
    );
    let r = run(&mut s, "design.jewel.summary", json!({}));
    assert_eq!(r["legal"][0]["hallmark"], json!("exempt"), "{r}");
    // Titanium : pas de ligne.
    let mut s = session();
    run(
        &mut s,
        "design.ring",
        json!({"size": "54", "material": "titanium"}),
    );
    let r = run(&mut s, "design.jewel.summary", json!({}));
    assert!(r["legal"].as_array().expect("legal").is_empty(), "{r}");
}

#[test]
fn a20_a_solitaire_prints_tilted_with_its_islands_marked() {
    let mut s = session();
    solitaire(&mut s);
    let dir = std::env::temp_dir().join(format!("pc-print-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("ring.stl");
    let r = run(
        &mut s,
        "design.print.advice",
        json!({"path": path.to_string_lossy()}),
    );
    assert_eq!(r["body"], json!("Ring1"), "{r}");
    let best = &r["best"];
    // Griffes : la meilleure orientation leur laisse une dépouille.
    assert_eq!(best["prongs_without_draft"], json!(0), "{best}");
    assert!(r["as_is"]["prongs_without_draft"].as_u64() > Some(0), "{r}");
    assert!(!best["minima"].as_array().expect("minima").is_empty());
    assert!(
        best["score"].as_f64() <= r["as_is"]["score"].as_f64(),
        "{best} vs {}",
        r["as_is"]
    );
    // Le STL tourné est fermé et posé sur z = 0.
    let bytes = std::fs::read(&path).expect("stl");
    let m = kernel_api::io::read_stl(&bytes, "p", &Default::default()).expect("read");
    assert!(m.bbox().min.z.abs() < 1e-6);
    let mut w = m.clone();
    w.merge_vertices(1e-6);
    assert!(w.edge_stats().is_closed_manifold());
    let _ = std::fs::remove_dir_all(&dir);
    // La pièce n'a pas changé : contrôle avant la fonte propre.
    check_both_states(&mut s, "Ring1", &["Gem1".to_string()]);
}

/// Distance from the stone axis to the stone and to the metal, towards −X (the cleft of
/// a heart pointing to +X), at the middle of the girdle.
fn cleft_reach(s: &mut Session, metal: &str) -> (f64, f64) {
    use super::inspect::Bvh;
    use kernel_api::gustave_math::{Point3, Vec3};
    let info = super::casting::gem_info(s, "Gem1").expect("gem");
    let t = info.transform;
    let z = 0.5 * (info.girdle_top + info.girdle_bottom);
    let o = Point3::new(t[0][3], t[1][3], t[2][3] + z);
    let stone = Bvh::new(&body_mesh(s, "Gem1").expect("stone"));
    let metal = Bvh::new(&body_mesh(s, metal).expect("metal"));
    let d = Vec3::new(-1.0, 0.0, 0.0);
    let gem = stone.first_hit(o, d, 50.0).expect("stone hit");
    let hits = metal.hits(o, d, 50.0);
    let m = hits
        .into_iter()
        .filter(|h| *h > 0.0)
        .fold(f64::INFINITY, f64::min);
    (gem, m)
}

#[test]
fn a22_a_heart_bezel_follows_the_cleft() {
    // Le demi-clos d'un cœur garde des arêtes minces au bout des coupes (0,2 à 0,3 mm,
    // déjà avant A-22) : son creux est vérifié, pas le contrôle avant la fonte.
    for style in ["bezel", "half_bezel"] {
        let mut s = session();
        run(
            &mut s,
            "design.gem",
            json!({"cut": "heart", "length": 7.0, "width": 7.0}),
        );
        run(
            &mut s,
            "design.setting",
            json!({"gem": "Gem1", "style": style}),
        );
        let (gem, metal) = cleft_reach(&mut s, "Setting1");
        // Le métal entre dans le creux : au jeu près (0,05 mm), pas à la corde des lobes.
        assert!(metal - gem < 0.15, "{style}: stone {gem}, metal {metal}");
        if style == "bezel" {
            check_both_states(&mut s, "Setting1", &["Gem1".to_string()]);
        }
    }
}

#[test]
fn a22_heart_seats_in_a_plate_follow_the_cleft() {
    for style in ["seat", "flush", "bead"] {
        let mut s = session();
        run(
            &mut s,
            "design.plate",
            json!({"name": "Plate", "width": 14, "height": 14, "thickness": 3.0}),
        );
        run(
            &mut s,
            "design.gem",
            json!({"cut": "heart", "length": 5.0, "width": 5.0, "x": 7, "y": 7}),
        );
        run(
            &mut s,
            "design.setting",
            json!({"gem": "Gem1", "style": style, "target": "Plate"}),
        );
        run(
            &mut s,
            "design.gem.place",
            json!({"gem": "Gem1", "how": "flush"}),
        );
        check_both_states(&mut s, "Plate", &["Gem1".to_string()]);
    }
}

#[test]
fn a19_a_sprue_on_the_thickest_part_casts_in_one_piece() {
    // Anneau de 2,5 × 1,8 mm : section ≈ 4,5 mm², tige de même section ≈ 2,4 mm, bornée à
    // 75 % de la largeur de l'anneau (1,875 mm ; doc 24, F-13).
    let mut s = session();
    run(
        &mut s,
        "design.ring",
        json!({"size": "54", "profile": "flat"}),
    );
    let r = run(&mut s, "design.casting.sprue", json!({}));
    let d = r["diameter_mm"].as_f64().expect("d");
    assert!((1.8..1.9).contains(&d), "{r}");
    assert!((r["end_diameter_mm"].as_f64().expect("e") / d - 1.1).abs() < 1e-6);
    assert!(names(&json!(r["notes"])).contains(&"service_refuses".to_string()));
    let m = body_mesh(&mut s, "Ring1").expect("ring");
    assert!(m.edge_stats().is_closed_manifold());
    assert_eq!(super::inspect::shells(&m).len(), 1);
    check_both_states(&mut s, "Ring1", &[]);
    // Sur un solitaire aussi.
    let mut s = session();
    solitaire(&mut s);
    let r = run(&mut s, "design.casting.sprue", json!({"section_pct": 80}));
    assert_eq!(r["body"], json!("Ring1"));
    check_both_states(&mut s, "Ring1", &["Gem1".to_string()]);
    // Tige donnée à la main par design.finding.
    let mut s = session();
    run(
        &mut s,
        "design.plate",
        json!({"name": "Plate", "width": 10, "height": 10, "thickness": 2}),
    );
    run(
        &mut s,
        "design.finding",
        json!({"type": "sprue", "target": "Plate", "x": 5, "y": 0, "z": 1,
               "dx": 0, "dy": -1, "dz": 0, "inside": 2.0, "length": 5}),
    );
    check_both_states(&mut s, "Plate", &[]);
}

#[test]
fn a18_a_stone_is_traced_and_its_picture_written() {
    let mut s = session();
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 6.5}),
    );
    let dir = std::env::temp_dir().join(format!("pc-render-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("gem.png");
    let r = run(
        &mut s,
        "design.gem.render",
        json!({"size": 96, "path": path.to_string_lossy()}),
    );
    assert!(r["light_return"].as_f64() > Some(0.5), "{r}");
    assert_eq!(r["dispersion"], json!(0.044));
    let img = image::open(&path).expect("png").to_rgb8();
    assert_eq!(img.width(), r["size"][0].as_u64().expect("w") as u32);
    let _ = std::fs::remove_dir_all(&dir);
    // Une matière sans dispersion connue : une seule longueur d'onde.
    run(
        &mut s,
        "core.property.set",
        json!({"object": "Gem1", "key": "material", "value": "opal"}),
    );
    let r = run(&mut s, "design.gem.render", json!({"size": 64}));
    assert!(r["dispersion"].is_null(), "{r}");
}
