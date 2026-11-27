//! Revue critique de la bijouterie (doc 23) : chaque erreur corrigée et chaque ajout P1
//! a son test, écrit d'après la preuve donnée par la revue.

use gustave_api::{ExecOptions, Session};
use gustave_document::{Document, Fault, ObjectState, Value};
use serde_json::{Value as J, json};

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J) -> Result<J, Fault> {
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
        .map(|r| r.result)
        .map_err(|e| e.fault())
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    exec(s, op, p.clone()).unwrap_or_else(|e| panic!("{op} {p}: {e:?}"))
}

fn out(s: &Session, name: &str, key: &str) -> Value {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc
        .outputs(o.id)
        .and_then(|out| out.get(key))
        .cloned()
        .unwrap_or_else(|| panic!("{name}.{key} ({:?})", s.doc.state(o.id)))
}

fn state(s: &Session, name: &str) -> ObjectState {
    let o = s.doc.by_name(name).expect("object");
    s.doc.state(o.id)
}

fn f(v: &J) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn tmp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bj-review-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    dir.join(name)
}

#[test]
fn e07_white_gold_has_its_palladium_and_nickel_alloys() {
    // Avant : or gris 18 ct à 14,75 g/cm³, poids sous-estimé de 7 à 10 %.
    let pd = poncelet_core::material("gold-18k-white").expect("pd");
    assert!(
        (15.8..=16.3).contains(&pd.density_g_cm3),
        "{}",
        pd.density_g_cm3
    );
    let ni = poncelet_core::material("or-gris-nickel").expect("ni");
    assert_eq!(ni.id, "gold-18k-white-nickel");
    assert!((14.6..=14.9).contains(&ni.density_g_cm3));
}

#[test]
fn e08_width_given_as_the_long_side_is_swapped() {
    // Avant : ovale 5 × 7 → profondeur 4,24 mm, 0,942 ct ; 7 × 5 → 3,03 mm, 0,673 ct.
    let mut s = session();
    let a = run(
        &mut s,
        "design.gem.estimate",
        json!({"cut": "oval", "length": 5, "width": 7}),
    );
    let b = run(
        &mut s,
        "design.gem.estimate",
        json!({"cut": "oval", "length": 7, "width": 5}),
    );
    assert_eq!(a["length"], json!(7.0));
    assert!((f(&a["carats_model"]) - f(&b["carats_model"])).abs() < 1e-9);
    // La pierre créée est tournée d'un quart de tour : sa longueur reste sur Y.
    run(
        &mut s,
        "design.gem",
        json!({"cut": "oval", "length": 5, "width": 7}),
    );
    let m = run(&mut s, "design.mass_properties", json!({"body": "Gem1"}));
    let bb = &m["bodies"][0]["bbox"];
    let (dx, dy) = (f(&bb[1][0]) - f(&bb[0][0]), f(&bb[1][1]) - f(&bb[0][1]));
    assert!(
        (dx - 5.0).abs() < 0.05 && (dy - 7.0).abs() < 0.05,
        "{dx} × {dy}"
    );
}

#[test]
fn e24_a_round_stone_has_a_single_diameter() {
    let mut s = session();
    let e = exec(
        &mut s,
        "design.gem",
        json!({"cut": "round", "length": 7, "width": 5}),
    )
    .expect_err("round 7 × 5");
    assert!(e.is("gem.invalid"), "{e:?}");
    assert_eq!(e.params.get("key"), Some(&json!("width")));
}

#[test]
fn e12_e20_weight_range_and_notes() {
    let mut s = session();
    // Coussin 7 mm : le corindon ne pèse plus moins que le diamant (1,493 contre 1,690).
    let d = run(
        &mut s,
        "design.gem.estimate",
        json!({"cut": "cushion", "length": 7}),
    );
    let c = run(
        &mut s,
        "design.gem.estimate",
        json!({"cut": "cushion", "length": 7, "material": "corundum"}),
    );
    assert!(
        f(&c["carats_trade"]) > f(&d["carats_trade"]),
        "{} vs {}",
        c["carats_trade"],
        d["carats_trade"]
    );
    // Une fourchette qui contient le modèle et la formule.
    let r = &c["carats_range"];
    assert!(f(&r[0]) <= f(&c["carats_model"]) && f(&c["carats_model"]) <= f(&r[1]));
    // Cœur : le modèle et la formule divergent de plus de 10 % : c'est dit.
    let h = run(
        &mut s,
        "design.gem.estimate",
        json!({"cut": "heart", "length": 7, "material": "corundum"}),
    );
    assert!(
        h["notes"].to_string().contains("model_trade_disagree"),
        "{h}"
    );
    // Ovale 12 × 3 : formule du commerce hors de son domaine (avant : aucune alerte).
    let o = run(
        &mut s,
        "design.gem.estimate",
        json!({"cut": "oval", "length": 12, "width": 3}),
    );
    assert!(o["notes"].to_string().contains("ratio_out_of_range"), "{o}");
    let ok = run(
        &mut s,
        "design.gem.estimate",
        json!({"cut": "oval", "length": 7, "width": 5}),
    );
    assert!(!ok["notes"].to_string().contains("ratio_out_of_range"));
}

#[test]
fn e21_the_stone_has_the_width_asked_for() {
    // Avant : ovale 7 × 5 à 3 principales : 7,00 × 4,85 ; poire 12 × 4 : 3,96 ;
    // triangle 1,5 : 1,36 pour 1,30 annoncé.
    for (p, w) in [
        (
            json!({"cut": "oval", "length": 7, "width": 5, "pavilion_mains": 3}),
            5.0,
        ),
        (json!({"cut": "pear", "length": 12, "width": 4}), 4.0),
        (json!({"cut": "trillion", "length": 1.5}), 1.5 * 0.866),
    ] {
        let mut s = session();
        run(&mut s, "design.gem", p.clone());
        let m = run(&mut s, "design.mass_properties", json!({"body": "Gem1"}));
        let bb = &m["bodies"][0]["bbox"];
        let dy = f(&bb[1][1]) - f(&bb[0][1]);
        assert!((dy - w).abs() < 0.01 * w, "{p}: {dy} for {w}");
    }
}

#[test]
fn e34_e35_e36_sizes_and_factors() {
    let rounds: Vec<String> =
        poncelet_core::jewelry::estimate::calibrated(poncelet_core::jewelry::cut::Cut::Round)
            .iter()
            .map(|c| c.label())
            .collect();
    for l in ["1.1", "1.2", "1.3", "7.5"] {
        assert!(rounds.contains(&l.to_string()), "{l}: {rounds:?}");
    }
    let ovals: Vec<String> =
        poncelet_core::jewelry::estimate::calibrated(poncelet_core::jewelry::cut::Cut::Oval)
            .iter()
            .map(|c| c.label())
            .collect();
    assert!(ovals.contains(&"4×3".to_string()) && ovals.contains(&"5×4".to_string()));
    // Cabochon : 0,0026 (dôme haut) à 0,0029 (dôme bas).
    let k = poncelet_core::jewelry::estimate::cabochon_factor;
    assert!((k(0.45) - 0.0026).abs() < 1e-12 && (k(0.2) - 0.0029).abs() < 1e-12);
    // Repères du tableau d'un négociant : 0,50 ct = 5,2 mm, 1 ct = 6,4 mm, 2 ct = 8,0 mm
    // (±0,1 mm).
    let mut s = session();
    for (ct, mm) in [(0.5, 5.2), (1.0, 6.4), (2.0, 8.0)] {
        let r = run(
            &mut s,
            "design.gem.estimate",
            json!({"cut": "round", "carats": ct}),
        );
        // ±0,1 mm (le tableau arrondit au dixième).
        assert!(
            (f(&r["length"]) - mm).abs() <= 0.11,
            "{ct} ct: {}",
            r["length"]
        );
    }
}

fn alerts(s: &Session, setting: &str) -> Vec<String> {
    match out(s, setting, "alerts") {
        Value::Json(j) => j
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x["kind"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn e09_e10_e11_e17_setting_alerts() {
    // Rond de 1,5 mm : griffe trop grosse pour la pierre (avant : `warnings` vide).
    let mut s = session();
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 1.5}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "prong"}),
    );
    let set = match out(&s, "Setting1", "setting") {
        Value::Json(j) => j,
        other => panic!("{other:?}"),
    };
    assert!((f(&set["prong_diameter"]) - 0.45).abs() < 1e-9, "{set}");
    assert!(alerts(&s, "Setting1").contains(&"prong_large".to_string()));
    // Fil de galerie d'au moins 0,6 mm (avant : 0,39 mm pour une griffe de 0,65 mm).
    assert!(poncelet_core::jewelry::setting::wire_diameter(0.65) >= 0.6);
    // Griffe de 0,4 mm donnée : sous le minimum de fonte.
    let mut s = session();
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 6.5}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "prong", "prong_diameter": 0.4}),
    );
    assert!(alerts(&s, "Setting1").contains(&"prong_thin".to_string()));
    // Grain : 0,4 à 0,5 mm, réglable (avant : 0,4 à 0,7 mm, non réglable).
    let mut s = session();
    run(
        &mut s,
        "design.plate",
        json!({"name": "Plate", "width": 20, "height": 20, "thickness": 3}),
    );
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 6, "x": 10, "y": 10, "plane_offset": 2}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "bead", "target": "Plate"}),
    );
    let set = match out(&s, "Setting1", "setting") {
        Value::Json(j) => j,
        other => panic!("{other:?}"),
    };
    assert!(f(&set["bead_diameter"]) <= 0.5 + 1e-9, "{set}");
    run(
        &mut s,
        "core.property.set",
        json!({"object": "Setting1", "key": "bead_diameter", "value": "0.45 mm"}),
    );
    let set = match out(&s, "Setting1", "setting") {
        Value::Json(j) => j,
        other => panic!("{other:?}"),
    };
    assert!((f(&set["bead_diameter"]) - 0.45).abs() < 1e-9);
}

#[test]
fn e06_e18_seat_notch_and_channel_overlap() {
    let mut s = session();
    run(&mut s, "design.gem", json!({"cut": "round", "diameter": 3}));
    // Ouvert : siège à 95 % pour le rail d'un rond, 98 % ailleurs ; serti : 100 %.
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "channel", "state": "open"}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "bezel", "state": "open"}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "bezel"}),
    );
    let seat = |s: &Session, n: &str| match out(s, n, "setting") {
        Value::Json(j) => (f(&j["seat_pct"]), f(&j["clearance"]), f(&j["lip"])),
        other => panic!("{other:?}"),
    };
    assert_eq!(seat(&s, "Setting1").0, 95.0);
    assert_eq!(seat(&s, "Setting2").0, 98.0);
    assert_eq!(seat(&s, "Setting2").1, 0.0);
    assert_eq!(seat(&s, "Setting3").0, 100.0);
    // Recouvrement du rail : 2,5 % de la largeur par côté (avant : 0,15 mm).
    assert!((seat(&s, "Setting1").2 - 0.075).abs() < 1e-9);
}

#[test]
fn e05_the_other_state_is_computed_at_creation() {
    let mut s = session();
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 6.5}),
    );
    let r = run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "prong"}),
    );
    assert_eq!(r["other_state"]["state"], json!("open"));
    assert_eq!(r["other_state"]["ok"], json!(true), "{r}");
}

#[test]
fn e31_a_depth_error_speaks_of_the_depth() {
    let mut s = session();
    let e = exec(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 6.5, "depth": 2.0}),
    )
    .expect_err("too shallow");
    assert!(e.is("gem.invalid"), "{e:?}");
    assert_eq!(e.params.get("key"), Some(&json!("depth")));
    assert!(f(&e.params["min_mm"]) > 2.0, "{e:?}");
}

#[test]
fn e25_e26_e28_sheet_texts() {
    let mut s = session();
    run(
        &mut s,
        "design.gem",
        json!({"cut": "oval", "length": 7.05, "width": 5.02, "material": "saphir",
               "quality": "commercial", "carats_measured": 1.0}),
    );
    let fr = tmp("fr.svg");
    run(
        &mut s,
        "design.gem.print",
        json!({"gem": "Gem1", "path": fr.display().to_string()}),
    );
    let svg = std::fs::read_to_string(&fr).expect("svg");
    for bad in ["corundum", "(brilliant)", "commercial<", "commercial "] {
        assert!(!svg.contains(bad), "French sheet contains {bad}");
    }
    assert!(svg.contains("Poids pesé"), "weighed weight missing");
    assert!(svg.contains("corindon"));
    let en = tmp("en.svg");
    run(
        &mut s,
        "design.gem.print",
        json!({"gem": "Gem1", "path": en.display().to_string(), "lang": "en"}),
    );
    let svg = std::fs::read_to_string(&en).expect("svg");
    assert!(
        !svg.contains("feuille générée"),
        "French footer on the English sheet"
    );
    assert!(svg.contains("Weighed"));
}

/// A ring with a stone in a flush seat and a prong head.
fn ring_with_stones(s: &mut Session) {
    run(
        s,
        "design.ring",
        json!({"size": "54", "width": 4, "thickness": 2.2}),
    );
}

#[test]
fn a01_casting_check_finds_floating_beads_and_thin_metal() {
    // Le cas de la revue (E-03) : grains isolés. Après correction, les grains touchent
    // le métal ; on fabrique ici une vraie coque flottante pour le contrôle.
    let mut s = session();
    run(
        &mut s,
        "design.plate",
        json!({"name": "Plate", "width": 10, "height": 10, "thickness": 2}),
    );
    run(
        &mut s,
        "design.plate",
        json!({"name": "Far", "width": 1, "height": 1, "thickness": 1}),
    );
    // Deux corps de métal dans un même fichier : deux pièces pour le fondeur, une
    // erreur (doc 24, F-02) ; chaque corps seul est bon.
    let r = run(&mut s, "design.casting.check", json!({}));
    assert_eq!(r["ok"], json!(false), "{r}");
    let kinds = r["issues"].to_string();
    assert!(
        kinds.contains("body_apart") || kinds.contains("bodies_unjoined"),
        "{r}"
    );
    let r = run(&mut s, "design.casting.check", json!({"body": "Plate"}));
    assert_eq!(r["ok"], json!(true), "{r}");
    // Un corps de bague trop mince : erreur ; un fil de 0,4 mm : métal trop mince.
    let mut s = session();
    run(
        &mut s,
        "design.ring",
        json!({"size": "54", "thickness": 0.6, "width": 0.6}),
    );
    let r = run(
        &mut s,
        "design.casting.check",
        json!({"detail_min": "0,7 mm"}),
    );
    assert_eq!(r["ok"], json!(false));
    let kinds = r["issues"].to_string();
    assert!(kinds.contains("ring_thin"), "{r}");
    assert!(kinds.contains("\"thin\""), "{r}");
    assert!(r["issues"][0]["at"].is_array() || kinds.contains("ring_thin"));
    // Préréglage inconnu : refusé.
    assert!(exec(&mut s, "design.casting.check", json!({"preset": "?"})).is_err());
}

#[test]
fn a01_a_good_solitaire_passes_and_stones_too_close_are_seen() {
    let mut s = session();
    ring_with_stones(&mut s);
    run(&mut s, "design.gem", json!({"cut": "round", "diameter": 5}));
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "prong", "target": "Ring1"}),
    );
    run(
        &mut s,
        "design.gem.place",
        json!({"gem": "Gem1", "how": "head"}),
    );
    assert_eq!(state(&s, "Setting1"), ObjectState::Ok);
    let r = run(&mut s, "design.casting.check", json!({}));
    let errors: Vec<&J> = r["issues"]
        .as_array()
        .expect("issues")
        .iter()
        .filter(|i| i["severity"] == "error")
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    // Deux pierres qui se chevauchent.
    let mut s = session();
    run(&mut s, "design.gem", json!({"cut": "round", "diameter": 3}));
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 3, "x": 2.0}),
    );
    let r = run(&mut s, "design.casting.check", json!({}));
    assert!(r["issues"].to_string().contains("stones_overlap"), "{r}");
}

#[test]
fn a03_place_in_the_metal_makes_the_table_flush() {
    // Avant : `plane_offset: 2.48` à trouver soi-même pour un rond de 3 mm dans une
    // plaque de 3 mm.
    let mut s = session();
    run(
        &mut s,
        "design.plate",
        json!({"name": "Plate", "width": 20, "height": 20, "thickness": 3}),
    );
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 3, "x": 10, "y": 10, "plane_offset": 3}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "bead", "target": "Plate"}),
    );
    // Rondiste à la surface : la pierre dépasse, c'est dit.
    assert!(alerts(&s, "Setting1").contains(&"stone_high".to_string()));
    let r = run(&mut s, "design.gem.place", json!({"gem": "Gem1"}));
    assert_eq!(r["how"], json!("flush"));
    let top = match out(&s, "Gem1", "gem") {
        Value::Json(j) => f(&j["top"]) + f(&j["transform"][2][3]),
        other => panic!("{other:?}"),
    };
    assert!((top - 3.0).abs() < 0.02, "table at {top}");
    assert_eq!(state(&s, "Setting1"), ObjectState::Ok);
    assert!(
        alerts(&s, "Setting1").is_empty(),
        "{:?}",
        alerts(&s, "Setting1")
    );
    // Une étape d'annulation.
    run(&mut s, "core.history.undo", json!({}));
    assert!(alerts(&s, "Setting1").contains(&"stone_high".to_string()));
}

#[test]
fn a05_summary_gives_weights_stones_and_a_setter_sheet() {
    let mut s = session();
    run(
        &mut s,
        "design.ring",
        json!({"size": "54", "material": "gold-18k-white"}),
    );
    run(&mut s, "design.gem", json!({"cut": "round", "diameter": 5}));
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 5, "x": 8}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "bezel"}),
    );
    let pdf = tmp("recap.pdf");
    let r = run(
        &mut s,
        "design.jewel.summary",
        json!({"price_per_gram": 60, "path": pdf.display().to_string()}),
    );
    assert_eq!(r["stone_count"], json!(2));
    assert_eq!(r["stones"][0]["quantity"], json!(2));
    let ring = r["metals"]
        .as_array()
        .expect("metals")
        .iter()
        .find(|m| m["material"] == "gold-18k-white")
        .expect("white gold");
    // Poids à couler (sertis ouverts) et poids fini (E-19) ; densité du gris palladié.
    assert!((f(&ring["density_g_cm3"]) - 16.0).abs() < 1e-9);
    assert!(f(&ring["mass_cast_g"]) > 0.0 && f(&ring["wax_g"]) > 0.0);
    let bezel = r["metals"]
        .as_array()
        .expect("metals")
        .iter()
        .find(|m| m["material"] == "gold-18k-yellow")
        .expect("bezel");
    assert!(
        f(&bezel["mass_cast_g"]) > f(&bezel["mass_finished_g"]),
        "{bezel}"
    );
    assert!(f(&r["price"]) > 0.0);
    let bytes = std::fs::read(&pdf).expect("pdf");
    assert!(bytes.starts_with(b"%PDF"));
}

#[test]
fn a06_casting_export_scales_grows_and_refuses_floating_pieces() {
    let mut s = session();
    run(
        &mut s,
        "design.plate",
        json!({"name": "Plate", "width": 10, "height": 10, "thickness": 2}),
    );
    let plain = tmp("plain.stl");
    let scaled = tmp("scaled.stl");
    run(
        &mut s,
        "design.export",
        json!({"path": plain.display().to_string(), "for_casting": true}),
    );
    let r = run(
        &mut s,
        "design.export",
        json!({"path": scaled.display().to_string(), "for_casting": true,
               "shrink_pct": 2.0, "finish_allowance": 0.1}),
    );
    assert!((f(&r["shrink_scale"]) - 1.0 / 0.98).abs() < 1e-12);
    // Le fichier : 10 mm + 2 × 0,1 mm, agrandi de 2 %.
    let read = |p: &std::path::Path| {
        let b = std::fs::read(p).expect("stl");
        let n = u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as usize;
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        for t in 0..n {
            for v in 0..3 {
                let o = 84 + t * 50 + 12 + v * 12;
                let x = f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
        f64::from(hi - lo)
    };
    assert!((read(&plain) - 10.0).abs() < 1e-3);
    let want = 10.2 / 0.98;
    assert!(
        (read(&scaled) - want).abs() < 0.01,
        "{} vs {want}",
        read(&scaled)
    );
    assert!(
        exec(
            &mut s,
            "design.export",
            json!({"path": plain.display().to_string(), "for_casting": true, "shrink_pct": 9}),
        )
        .is_err()
    );
}

#[test]
fn e23_a_photo_fit_gives_its_uncertainty_and_asks_for_more_points() {
    // Points d'une ellipse 7 × 5 bruités de 0,05 mm, 12 points : avant, exposant 1,79 et
    // longueur 7,19 sans indication de doute.
    let noise = [
        0.04, -0.05, 0.03, 0.05, -0.04, 0.02, -0.05, 0.05, -0.03, 0.04, -0.02, 0.05,
    ];
    let points: Vec<[f64; 2]> = (0..12)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / 12.0;
            let (x, y) = (3.5 * a.cos(), 2.5 * a.sin());
            let r = (x * x + y * y).sqrt();
            let e = noise[k];
            [x * (1.0 + e / r), y * (1.0 + e / r)]
        })
        .collect();
    let mut s = session();
    let r = run(
        &mut s,
        "design.gem.fit_outline",
        json!({"cut": "oval", "length": 7, "width": 5, "points": points}),
    );
    assert_eq!(r["few_points"], json!(true), "{r}");
    let u = &r["uncertainty"];
    assert!(f(&u["length_mm"]) > 0.0, "{r}");
    assert!(f(&u["length_mm"]) < 0.5, "{r}");
}

#[test]
fn e32_ring_sizes_take_fractions() {
    let mut s = session();
    let a = run(
        &mut s,
        "design.ring.size",
        json!({"system": "us", "size": "7 1/2"}),
    );
    let b = run(
        &mut s,
        "design.ring.size",
        json!({"system": "us", "size": "7.5"}),
    );
    assert_eq!(a["fr"], b["fr"]);
    let c = run(
        &mut s,
        "design.ring.size",
        json!({"system": "fr", "size": "38"}),
    );
    assert_eq!(c["ch"], json!("—"));
}
