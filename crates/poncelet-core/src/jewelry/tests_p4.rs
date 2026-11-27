//! Second review of the jewellery tools (doc 24, F-01 to F-30): every finding is first
//! reproduced here, then fixed. The rule: the casting check and the casting export
//! never accept a piece that cannot be cast or set.

use super::tests_p2::{check_both_states, names};
use super::tests_seats::{body_mesh, exec, run, session};
use gustave_api::Session;
use serde_json::{Value as J, json};

/// Kinds of the errors of a casting check.
fn errors(r: &J) -> Vec<String> {
    r["issues"]
        .as_array()
        .expect("issues")
        .iter()
        .filter(|i| i["severity"] == "error")
        .map(|i| {
            let d = i["detail"].as_str().unwrap_or("");
            if d.is_empty() {
                i["kind"].as_str().unwrap_or("").to_string()
            } else {
                format!("{}:{d}", i["kind"].as_str().unwrap_or(""))
            }
        })
        .collect()
}

fn check(s: &mut Session) -> J {
    run(s, "design.casting.check", json!({}))
}

/// Number of beads of the settings of a row (the `beads` property of each setting).
fn bead_props(s: &Session) -> usize {
    s.doc
        .objects()
        .filter(|o| o.kind == super::SETTING_KIND)
        .map(|o| match o.props.get("beads") {
            Some(gustave_document::Value::Json(j)) => j.as_array().map_or(0, Vec::len),
            _ => 0,
        })
        .sum()
}

#[test]
fn f01_a_full_eternity_has_two_shared_beads_per_gap() {
    let mut s = session();
    run(
        &mut s,
        "design.ring",
        json!({"size": "54", "profile": "flat", "width": 3, "thickness": 1.8}),
    );
    let outer = 0.5 * 54.0 / std::f64::consts::PI + 1.8;
    let r = run(
        &mut s,
        "design.gem.row",
        json!({"layout": "ring", "cut": "round", "diameter": 2}),
    );
    let n = r["count"].as_u64().expect("count") as usize;
    assert_eq!(bead_props(&s), 2 * n, "beads of the settings");
    // Les grains dépassent de l'anneau.
    let m = body_mesh(&mut s, "Ring1").expect("ring");
    let rmax = m
        .positions
        .iter()
        .map(|p| p.x.hypot(p.z))
        .fold(0.0, f64::max);
    assert!(
        rmax > outer + 0.1,
        "no bead above the band: {rmax} vs {outer}"
    );
    // Aucun grain dans une pierre, une coque, contrôle sans erreur.
    let stones = names(&r["stones"]);
    check_both_states(&mut s, "Ring1", &stones);
}

#[test]
fn f01_a_line_and_a_partial_arc_have_their_shared_beads() {
    // Ligne de 5 pierres : 2 grains par intervalle (4) et 2 à chaque bout.
    let mut s = session();
    run(
        &mut s,
        "design.plate",
        json!({"name": "Plate", "width": 20, "height": 8, "thickness": 2}),
    );
    run(
        &mut s,
        "design.gem.row",
        json!({"layout": "line", "cut": "round", "diameter": 2, "count": 5, "x": 5, "y": 4,
               "target": "Plate"}),
    );
    assert_eq!(bead_props(&s), 2 * 4 + 2 * 2);
    // Arc de 120° : 10 pierres, 9 intervalles et deux bouts.
    let mut s = session();
    run(
        &mut s,
        "design.ring",
        json!({"size": "54", "profile": "flat", "width": 3, "thickness": 1.8}),
    );
    let r = run(
        &mut s,
        "design.gem.row",
        json!({"layout": "ring", "cut": "round", "diameter": 2, "arc": 120}),
    );
    let n = r["count"].as_u64().expect("count") as usize;
    assert_eq!(bead_props(&s), 2 * (n - 1) + 2 * 2);
}

/// Casting export of the whole part to a temporary file: `Err` when refused.
fn export_for_casting(s: &mut Session, tag: &str) -> Result<J, String> {
    let dir = std::env::temp_dir().join(format!("poncelet-f24-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join(format!("{tag}.stl"));
    exec(
        s,
        "design.export",
        json!({"path": path.to_string_lossy(), "for_casting": true}),
    )
}

#[test]
fn f02_a_head_apart_from_the_ring_is_an_error() {
    // Tête flottante, corps séparé (réglage par défaut du dialogue).
    let mut s = session();
    run(&mut s, "design.ring", json!({"size": "54"}));
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 6.5, "plane_offset": 25}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "prong"}),
    );
    let r = check(&mut s);
    assert!(errors(&r).contains(&"body_apart".to_string()), "{r}");
    assert_eq!(r["ok"], json!(false));
    let e = export_for_casting(&mut s, "f02a").expect_err("export refused");
    assert!(e.contains("casting"), "{e}");
    // Posée dans le métal, mais toujours un corps à part : deux pièces qui se recouvrent.
    run(
        &mut s,
        "design.gem.place",
        json!({"gem": "Gem1", "how": "head"}),
    );
    let r = check(&mut s);
    assert!(errors(&r).contains(&"bodies_unjoined".to_string()), "{r}");
    // Fusionnée à l'anneau : bonne.
    run(&mut s, "core.history.undo", json!({}));
    run(&mut s, "core.history.undo", json!({}));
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
    let r = check(&mut s);
    assert!(errors(&r).is_empty(), "{r}");
    export_for_casting(&mut s, "f02b").expect("export");
}

#[test]
fn f03_a_thin_bezel_or_thin_prongs_are_errors() {
    for extra in [
        json!({"style": "bezel", "wall": 0.2}),
        json!({"style": "prong", "prong_diameter": 0.3}),
    ] {
        let mut s = session();
        run(&mut s, "design.gem", json!({"cut": "round", "diameter": 5}));
        let mut p = json!({"gem": "Gem1"});
        p.as_object_mut()
            .expect("obj")
            .extend(extra.as_object().expect("obj").clone());
        run(&mut s, "design.setting", p);
        let r = check(&mut s);
        let e = errors(&r);
        assert!(
            e.iter().any(|k| k == "thin" || k.ends_with("_thin")),
            "{extra}: {r}"
        );
        assert!(export_for_casting(&mut s, "f03").is_err(), "{extra}");
    }
    // Le serti par défaut du même rond passe.
    for style in ["bezel", "prong"] {
        let mut s = session();
        run(&mut s, "design.gem", json!({"cut": "round", "diameter": 5}));
        run(
            &mut s,
            "design.setting",
            json!({"gem": "Gem1", "style": style}),
        );
        let r = check(&mut s);
        assert!(errors(&r).is_empty(), "{style}: {r}");
    }
}

#[test]
fn f04_a_stone_unset_in_the_metal_or_through_it_is_an_error() {
    // Sans serti, enfoncée dans une plaque.
    let mut s = session();
    run(
        &mut s,
        "design.plate",
        json!({"name": "Plate", "width": 20, "height": 20, "thickness": 3}),
    );
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 5, "x": 10, "y": 10, "plane_offset": 2}),
    );
    let e = errors(&check(&mut s));
    assert!(e.contains(&"stone_unset".to_string()), "{e:?}");
    assert!(e.contains(&"stone_in_metal".to_string()), "{e:?}");
    // Serti grain, rondiste au-dessus du métal : la pierre n'est pas tenue.
    let mut s = session();
    run(
        &mut s,
        "design.plate",
        json!({"name": "Plate", "width": 20, "height": 20, "thickness": 3}),
    );
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 3, "x": 10, "y": 10, "plane_offset": 3.6}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "bead", "target": "Plate"}),
    );
    let e = errors(&check(&mut s));
    assert!(e.contains(&"alert:stone_high".to_string()), "{e:?}");
    // Massé d'un rond de 5 mm dans une plaque de 1 mm : la culasse sort au dos.
    let mut s = session();
    run(
        &mut s,
        "design.plate",
        json!({"name": "Plate", "width": 20, "height": 20, "thickness": 1}),
    );
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 5, "x": 10, "y": 10, "plane_offset": 1}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "flush", "target": "Plate"}),
    );
    run(
        &mut s,
        "design.gem.place",
        json!({"gem": "Gem1", "target": "Plate"}),
    );
    let e = errors(&check(&mut s));
    assert!(e.contains(&"stone_through".to_string()), "{e:?}");
    // Le même massé dans une plaque de 4 mm : bon.
    let mut s = session();
    run(
        &mut s,
        "design.plate",
        json!({"name": "Plate", "width": 20, "height": 20, "thickness": 4}),
    );
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 5, "x": 10, "y": 10, "plane_offset": 4}),
    );
    run(
        &mut s,
        "design.setting",
        json!({"gem": "Gem1", "style": "flush", "target": "Plate"}),
    );
    run(
        &mut s,
        "design.gem.place",
        json!({"gem": "Gem1", "target": "Plate"}),
    );
    let r = check(&mut s);
    assert!(errors(&r).is_empty(), "{r}");
}

#[test]
fn f08_prongs_on_a_flat_back_stone_are_one_piece() {
    for cut in ["cabochon_round", "cabochon_oval", "rose"] {
        for state in ["set", "open"] {
            let mut s = session();
            run(&mut s, "design.gem", json!({"cut": cut, "length": 7}));
            run(
                &mut s,
                "design.setting",
                json!({"gem": "Gem1", "style": "prong", "state": state}),
            );
            let m = body_mesh(&mut s, "Setting1").expect("setting");
            assert_eq!(
                super::inspect::shells(&m).len(),
                1,
                "{cut} {state}: {:?}",
                super::inspect::shells(&m)
            );
        }
    }
}

#[test]
fn f05_a_halo_frame_is_a_wall_its_stones_have_beads_and_it_says_it_floats() {
    let mut s = session();
    run(&mut s, "design.ring", json!({"size": "54"}));
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 6.5}),
    );
    run(
        &mut s,
        "design.gem.place",
        json!({"gem": "Gem1", "how": "head"}),
    );
    let r = run(
        &mut s,
        "design.gem.row",
        json!({"layout": "halo", "around": "Gem1", "cut": "round", "diameter": 1.3}),
    );
    assert!(
        super::tests_p2::has_note(&r["notes"], "halo_unsupported"),
        "{r}"
    );
    let n = r["count"].as_u64().expect("count") as usize;
    assert_eq!(bead_props(&s), 2 * n, "shared beads of the halo");
    let frame = r["frame"].as_str().expect("frame").to_string();
    let m = body_mesh(&mut s, &frame).expect("frame");
    let bb = m.bbox();
    assert!(bb.max.z - bb.min.z >= 0.8 - 1e-6, "frame {:?}", bb);
    // Le contrôle dit que le cadre flotte, et rien d'autre ; l'export est refusé.
    let e = errors(&check(&mut s));
    assert_eq!(e, vec!["body_apart".to_string()], "{e:?}");
    assert!(export_for_casting(&mut s, "f05").is_err());
}

#[test]
fn f09_default_settings_pass_the_casting_check() {
    let mut bad = Vec::new();
    for (cut, len) in [
        ("round", 7.0),
        ("pear", 7.0),
        ("trillion", 7.0),
        ("cabochon_round", 7.0),
        ("round", 2.0),
        ("heart", 2.0),
    ] {
        for style in [
            "prong",
            "bezel",
            "half_bezel",
            "channel",
            "illusion",
            "bead",
            "flush",
            "seat",
        ] {
            let mut s = session();
            let on_target = matches!(style, "bead" | "flush" | "seat");
            if on_target {
                let t = f64::max(3.0, len);
                run(
                    &mut s,
                    "design.plate",
                    json!({"name": "Plate", "width": 30, "height": 30, "thickness": t}),
                );
                run(
                    &mut s,
                    "design.gem",
                    json!({"cut": cut, "length": len, "x": 15, "y": 15, "plane_offset": t}),
                );
            } else {
                run(&mut s, "design.gem", json!({"cut": cut, "length": len}));
            }
            let mut p = json!({"gem": "Gem1", "style": style});
            if on_target {
                p["target"] = json!("Plate");
            }
            match exec(&mut s, "design.setting", p) {
                Ok(_) => {}
                Err(e) if e.contains("needs_repair") => continue,
                Err(e) => {
                    bad.push(format!("{cut} {len} {style}: {e}"));
                    continue;
                }
            }
            if super::tests_seats::feature_state(&s, "Setting1")
                != gustave_document::ObjectState::Ok
            {
                continue;
            }
            if on_target {
                run(
                    &mut s,
                    "design.gem.place",
                    json!({"gem": "Gem1", "target": "Plate"}),
                );
            }
            let e = errors(&check(&mut s));
            if !e.is_empty() {
                bad.push(format!("{cut} {len} {style}: {e:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn f18_a_row_too_big_for_its_band_says_so() {
    let mut s = session();
    run(
        &mut s,
        "design.ring",
        json!({"size": "54", "profile": "flat", "width": 2.5, "thickness": 1.8}),
    );
    let r = run(
        &mut s,
        "design.gem.row",
        json!({"layout": "ring", "cut": "round", "diameter": 3, "arc": 60, "style": "seat"}),
    );
    assert!(
        super::tests_p2::has_note(&r["notes"], "stone_too_deep"),
        "{r}"
    );
    assert!(
        super::tests_p2::has_note(&r["notes"], "stone_too_wide"),
        "{r}"
    );
}

#[test]
fn f19_f24_prong_and_bead_minimums() {
    use super::setting::{SettingParams, Style, dimension_alerts, prong_min, resolve};
    assert_eq!(prong_min(1.5), 0.45);
    assert_eq!(prong_min(3.0), 0.5);
    for (d, alert) in [(1.5, false), (3.0, false)] {
        let mut s = session();
        run(&mut s, "design.gem", json!({"cut": "round", "diameter": d}));
        let g = super::casting::gem_info(&s, "Gem1").expect("gem");
        let r = resolve(Style::Prong, &g, &SettingParams::default()).expect("resolve");
        assert!(
            r.prong_diameter >= prong_min(d) - 1e-9,
            "{d}: {}",
            r.prong_diameter
        );
        let kinds: Vec<String> = dimension_alerts(&g, &r)
            .into_iter()
            .map(|a| a.kind)
            .collect();
        assert_eq!(
            kinds.contains(&"prong_thin".to_string()),
            alert,
            "{d}: {kinds:?}"
        );
        // Grains : hors de 0,4 à 0,5 mm, l'alerte (texte et seuil identiques).
        let p = SettingParams {
            bead_diameter: Some(0.6),
            ..SettingParams::default()
        };
        let r = resolve(Style::Bead, &g, &p).expect("resolve");
        let kinds: Vec<String> = dimension_alerts(&g, &r)
            .into_iter()
            .map(|a| a.kind)
            .collect();
        assert!(kinds.contains(&"bead_size".to_string()), "{kinds:?}");
    }
}

#[test]
fn f10_an_open_channel_is_cast_at_its_seat_size() {
    let inner = |pct: Option<f64>| {
        let mut s = session();
        run(&mut s, "design.gem", json!({"cut": "round", "diameter": 7}));
        let mut p = json!({"gem": "Gem1", "style": "channel", "state": "open"});
        if let Some(k) = pct {
            p["seat_pct"] = json!(k);
        }
        run(&mut s, "design.setting", p);
        let g = super::casting::gem_info(&s, "Gem1").expect("gem");
        let m = body_mesh(&mut s, "Setting1").expect("setting");
        // Face intérieure du rail, au-dessus du rondiste, au milieu de la pierre.
        let bvh = super::inspect::Bvh::new(&m);
        let o = kernel_api::gustave_math::Point3::new(0.0, 0.0, g.girdle_top + 0.1);
        bvh.first_hit(o, kernel_api::gustave_math::Vec3::new(0.0, 1.0, 0.0), 10.0)
            .expect("rail")
    };
    // Rond : 95 % par défaut ; 100 % : rails écartés du rondiste.
    let d = inner(None);
    assert!((d - 0.95 * 3.5).abs() < 0.02, "{d}");
    let full = inner(Some(100.0));
    assert!(full > 3.5, "{full}");
}

#[test]
fn f11_the_finishing_allowance_keeps_the_ring_size() {
    let mut s = session();
    run(&mut s, "design.ring", json!({"size": "54"}));
    let dir = std::env::temp_dir().join(format!("poncelet-f24-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("f11.stl");
    let plain = run(
        &mut s,
        "design.export",
        json!({"path": path.to_string_lossy(), "for_casting": true}),
    );
    let r = run(
        &mut s,
        "design.export",
        json!({"path": path.to_string_lossy(), "for_casting": true, "finish_allowance": 0.2}),
    );
    let m = kernel_api::io::read_stl(
        &std::fs::read(&path).expect("stl"),
        "f11",
        &kernel_api::io::StlLimits::default(),
    );
    let inner = m
        .ok()
        .map(|m| {
            m.positions
                .iter()
                .map(|p| p.x.hypot(p.z))
                .fold(f64::INFINITY, f64::min)
        })
        .expect("mesh");
    let d = 54.0 / std::f64::consts::PI;
    assert!(
        (2.0 * inner - d).abs() < 0.02,
        "inside {} vs {d}",
        2.0 * inner
    );
    assert!(
        r["volume_mm3"].as_f64() > plain["volume_mm3"].as_f64(),
        "{plain} {r}"
    );
}

#[test]
fn f13_a_ring_sprue_is_radial_under_the_band_and_left_out_of_the_weights() {
    let mut s = session();
    run(&mut s, "design.ring", json!({"size": "54"}));
    run(&mut s, "design.gem", json!({"cut": "round", "diameter": 6}));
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
    let before = run(&mut s, "design.jewel.summary", json!({}));
    let r = run(&mut s, "design.casting.sprue", json!({}));
    assert!(r["at"][2].as_f64().expect("z") < -8.0, "{r}");
    assert!(r["direction"][2].as_f64().expect("dz") < -0.9, "{r}");
    let after = run(&mut s, "design.jewel.summary", json!({}));
    let g = |v: &J, k: &str| v[k].as_f64().unwrap_or(f64::NAN);
    for k in ["mass_cast_g", "mass_finished_g"] {
        assert!(g(&before, k) > 0.0, "{before}");
        assert!(
            (g(&before, k) - g(&after, k)).abs() < 1e-6,
            "{k}: {before} {after}"
        );
    }
    let c = check(&mut s);
    assert!(
        c["issues"]
            .as_array()
            .expect("issues")
            .iter()
            .any(|i| i["kind"] == "sprue_present"),
        "{c}"
    );
}

#[test]
fn f06_a_thin_plate_fails_the_wall_minimum() {
    let mut s = session();
    run(
        &mut s,
        "design.plate",
        json!({"name": "Plate", "width": 20, "height": 20, "thickness": 0.55}),
    );
    let e = errors(&check(&mut s));
    assert!(e.contains(&"thin_wall".to_string()), "{e:?}");
    let mut s = session();
    run(
        &mut s,
        "design.plate",
        json!({"name": "Plate", "width": 20, "height": 20, "thickness": 1.0}),
    );
    assert!(errors(&check(&mut s)).is_empty());
    // Un anneau mince sous la tête : l'épaisseur du dessus compte aussi.
    let mut s = session();
    run(
        &mut s,
        "design.ring",
        json!({"size": "54", "thickness": 1.6, "top_thickness": 0.7, "top_width": 3}),
    );
    let e = errors(&check(&mut s));
    assert!(e.contains(&"ring_thin".to_string()), "{e:?}");
}
