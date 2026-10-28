//! Lot K2 du doc 19 (filetages et taraudages) : vraies gorges de dégagement (forme
//! DIN 76), longueurs filetées, chanfreins d'entrée appliqués dans tous les cas, jeu
//! d'impression qui ne casse plus la géométrie (refus clair au-delà de la limite).
//! Chaque test échouait avant la correction. Les balayages complets (toutes les
//! tailles M3 à M20, jeux de 0 à 0,5 mm) sont marqués `#[ignore]` (environ 4 min) :
//! `cargo test --test lot_k2 -- --ignored`.

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Fault, Value};
use poncelet_core::codes;
use poncelet_core::threads::Thread;
use serde_json::{Value as J, json};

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
        .map_err(|e| format!("{} [{:?}]", e, e.fault().code))
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p).unwrap_or_else(|e| panic!("{op}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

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

fn out(s: &Session, name: &str, key: &str) -> Value {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc
        .outputs(o.id)
        .and_then(|out| out.get(key))
        .cloned()
        .unwrap_or_else(|| panic!("{name}.{key} ({:?})", s.doc.state(o.id)))
}

fn topo_ids(s: &Session, name: &str) -> Vec<String> {
    match out(s, name, "topo_ids") {
        Value::List(l) => l
            .iter()
            .map(|v| match v {
                Value::Text(t) => t.clone(),
                other => other.to_string(),
            })
            .collect(),
        other => panic!("topo_ids {other:?}"),
    }
}

/// Cylinder of radius `r`, height `h` (`Extrude1`); returns its side face.
fn shaft(s: &mut Session, r: f64, h: f64) -> String {
    run(s, "sketch.create", json!({"name": "S"}));
    run(
        s,
        "sketch.add_circle",
        json!({"sketch": "S", "center": [0, 0], "radius": r}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "S", "distance": format!("{h} mm")}),
    );
    topo_ids(s, "Extrude1")
        .into_iter()
        .find(|t| t.contains("side"))
        .expect("side face")
}

fn threads_of(s: &Session, name: &str) -> Vec<Thread> {
    match out(s, name, "threads") {
        Value::Json(j) => serde_json::from_value(j).expect("threads"),
        other => panic!("{other:?}"),
    }
}

fn json_out(s: &Session, name: &str, key: &str) -> J {
    match out(s, name, key) {
        Value::Json(j) => j,
        other => panic!("{name}.{key}: {other:?}"),
    }
}

fn volume(s: &Session, name: &str) -> f64 {
    out(s, name, "volume")
        .as_quantity()
        .map(|q| q.base_value())
        .expect("volume")
}

/// Mesh of a feature's solid (from the global shape cache).
fn mesh(s: &Session, name: &str) -> kernel_api::Mesh {
    let o = s.doc.by_name(name).expect("feature");
    let key = match out(s, name, "shape_key") {
        Value::Text(t) => poncelet_core::key_from_text(&t).expect("key"),
        other => panic!("{other:?}"),
    };
    poncelet_core::ShapeCache::global()
        .get(o.id, key)
        .expect("cached shape")
        .solid
        .mesh()
        .clone()
}

/// Radii of the mesh vertices around the vertical axis through `(x, y)`, within `r_max`
/// of it and between heights `z0` and `z1`.
fn radii_at(m: &kernel_api::Mesh, x: f64, y: f64, r_max: f64, z0: f64, z1: f64) -> Vec<f64> {
    m.positions
        .iter()
        .filter(|p| p.z >= z0 && p.z <= z1)
        .map(|p| ((p.x - x).powi(2) + (p.y - y).powi(2)).sqrt())
        .filter(|r| *r <= r_max)
        .collect()
}

fn lo_hi(v: &[f64]) -> (f64, f64) {
    assert!(!v.is_empty(), "no vertex");
    v.iter()
        .fold((f64::INFINITY, 0.0_f64), |(a, b), r| (a.min(*r), b.max(*r)))
}

/// Block 40 × 40 × 20 with a blind hole of diameter `d`, 15 mm deep, at its centre
/// (`Hole1`, wall `Hole1/rev[1:4]`, from z = 20 down to z = 5).
fn blind_hole(s: &mut Session, d: f64) {
    block(s);
    run(
        s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[20, 20]], "diameter": format!("{d} mm"),
               "depth": "15 mm"}),
    );
}

// ------------------------------------------------------------ gorges de dégagement

#[test]
fn a_relief_groove_on_a_shouldered_shaft_has_the_din_76_shape() {
    let mut s = session();
    let side = shouldered(&mut s, 10.0);
    let before = volume(&s, "Extrude2");
    run(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "M10", "representation": "cosmetic",
               "relief": true}),
    );
    // Table DIN 76-1 (forme A) pour P = 1,5 : g2 = 5,2, dg = d − 2,3, r = 0,8.
    let rel = json_out(&s, "Thread1", "thread_relief");
    assert_eq!(rel["width_mm"], 5.2, "{rel}");
    assert_eq!(rel["diameter_mm"], 7.7, "{rel}");
    assert_eq!(rel["radius_mm"], 0.8, "{rel}");
    assert_eq!(rel["standard"], true);
    // Le filet s'arrête où commence la gorge : 20 − 5,2 mm.
    let t = threads_of(&s, "Thread1");
    assert!(
        (t[0].length_mm.expect("length") - 14.8).abs() < 1e-9,
        "{t:?}"
    );
    // Vraie gorge : fond à Ø 7,7 près de l'épaulement (z de 10 à 15,2), flanc à 30° et
    // raccord (des sommets entre le fond et le diamètre extérieur), le reste au nominal.
    let m = mesh(&s, "Thread1");
    let (lo, _) = lo_hi(&radii_at(&m, 0.0, 0.0, 5.5, 9.99, 15.21));
    assert!((lo - 3.85).abs() < 0.02, "groove bottom radius {lo}");
    let between = radii_at(&m, 0.0, 0.0, 5.5, 10.01, 15.19)
        .into_iter()
        .filter(|r| *r > 3.9 && *r < 4.95)
        .count();
    assert!(between >= 8, "flank and fillet vertices: {between}");
    let (lo_thread, _) = lo_hi(&radii_at(&m, 0.0, 0.0, 5.5, 15.3, 30.01));
    assert!(
        lo_thread > 4.99,
        "threaded part untouched (cosmetic): {lo_thread}"
    );
    let removed = before - volume(&s, "Thread1");
    let ring = std::f64::consts::PI * (25.0 - 3.85 * 3.85) * 5.2;
    assert!(
        removed > 0.6 * ring && removed < ring,
        "{removed} vs {ring}"
    );
}

#[test]
fn a_relief_groove_at_the_bottom_of_a_blind_tapping() {
    for repr in ["cosmetic", "modeled"] {
        let mut s = session();
        blind_hole(&mut s, 8.5);
        run(
            &mut s,
            "design.thread",
            json!({"face": "Hole1/rev[1:4]", "designation": "M10", "representation": repr,
                   "relief": true}),
        );
        // Forme C, P = 1,5 : g2 = 7,8 ; dg = d + 0,3.
        let rel = json_out(&s, "Thread1", "thread_relief");
        assert_eq!(rel["width_mm"], 7.8, "{rel}");
        assert_eq!(rel["diameter_mm"], 10.3, "{rel}");
        let t = threads_of(&s, "Thread1");
        assert!(
            (t[0].length_mm.expect("length") - 7.2).abs() < 1e-9,
            "{t:?}"
        );
        let m = mesh(&s, "Thread1");
        // Fond de gorge au-dessus du diamètre extérieur du taraudage, au fond du trou.
        let (_, hi) = lo_hi(&radii_at(&m, 20.0, 20.0, 6.0, 4.99, 12.81));
        assert!(
            (hi - 5.15).abs() < 0.02,
            "{repr}: groove bottom radius {hi}"
        );
        // Au-dessus de la gorge : le trou (cosmétique) ou le taraudage (fond Ø 10).
        let (_, hi) = lo_hi(&radii_at(&m, 20.0, 20.0, 6.0, 13.0, 20.01));
        let expected = if repr == "modeled" { 5.0 } else { 4.25 };
        assert!((hi - expected).abs() < 0.03, "{repr}: {hi}");
    }
}

#[test]
fn a_stud_relief_is_a_din_groove_and_the_threaded_length_counts_from_the_tip() {
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.thread",
        json!({"face": "Extrude1/end", "kind": "external", "designation": "M8",
               "stud_length": "16 mm", "chamfer": "1 mm", "representation": "modeled"}),
    );
    // Sans gorge : filetée sur toute la tige, chanfrein compris.
    let t = threads_of(&s, "Thread1");
    assert!(
        (t[0].length_mm.expect("length") - 16.0).abs() < 1e-9,
        "{t:?}"
    );
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.thread",
        json!({"face": "Extrude1/end", "kind": "external", "designation": "M8",
               "stud_length": "16 mm", "chamfer": "1 mm", "relief": true,
               "representation": "modeled"}),
    );
    let t = threads_of(&s, "Thread1");
    assert!(
        (t[0].length_mm.expect("length") - 11.6).abs() < 1e-9,
        "{t:?}"
    );
    let m = mesh(&s, "Thread1");
    // Gorge au pied (z de 20 à 24,4) : fond Ø 6, flanc et raccord (pas une gorge carrée).
    let groove = radii_at(&m, 20.0, 20.0, 4.5, 20.02, 24.38);
    let (lo, _) = lo_hi(&groove);
    assert!((lo - 3.0).abs() < 0.02, "{lo}");
    let slanted = groove.iter().filter(|r| **r > 3.05 && **r < 3.95).count();
    assert!(slanted >= 8, "flank and fillet: {slanted}");
}

#[test]
fn an_old_stud_relief_width_still_rebuilds() {
    // Document d'avant le lot K2 : `stud_relief` = 2 mm (plus étroit que la gorge DIN de
    // M8) ; la gorge s'adapte à sa largeur au lieu d'un refus.
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.thread",
        json!({"face": "Extrude1/end", "kind": "external", "designation": "M8",
               "stud_relief": "2 mm"}),
    );
    let rel = json_out(&s, "Thread1", "thread_relief");
    assert_eq!(rel["width_mm"], 2.0, "{rel}");
}

#[test]
fn a_groove_that_cannot_be_cut_is_refused_with_a_code() {
    let mut s = session();
    let side = shouldered(&mut s, 10.0);
    let f = fails(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "M10", "relief": true, "relief_width": "1 mm"}),
    );
    assert!(f.is(codes::THREAD_RELIEF_INVALID), "{f:?}");
    assert_eq!(f.param_str("issue"), Some("too_narrow"));
    let f = fails(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "M10", "relief": true,
               "relief_diameter": "11 mm"}),
    );
    assert_eq!(f.param_str("issue"), Some("diameter"), "{f:?}");
}

// ------------------------------------------------------------ longueurs

#[test]
fn a_thread_longer_than_its_face_says_so_with_a_code() {
    let mut s = session();
    let side = shouldered(&mut s, 10.0);
    let f = fails(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "M10", "extent": "length", "length": "25 mm"}),
    );
    assert!(f.is(codes::THREAD_TOO_LONG), "{f:?}");
    assert_eq!(f.params["room_mm"], 20.0);
    // 16 mm de filet + 5,2 mm de gorge > 20 mm.
    let f = fails(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "M10", "extent": "length", "length": "16 mm",
               "relief": true}),
    );
    assert!(f.is(codes::THREAD_TOO_LONG), "{f:?}");
    assert_eq!(f.params["relief_mm"], 5.2);
    // Tige : longueur filetée plus longue que la tige.
    let mut s = session();
    block(&mut s);
    let f = fails(
        &mut s,
        "design.thread",
        json!({"face": "Extrude1/end", "kind": "external", "designation": "M8",
               "stud_length": "10 mm", "length": "12 mm"}),
    );
    assert!(f.is(codes::THREAD_TOO_LONG), "{f:?}");
    assert_eq!(f.param_str("kind"), Some("stud"));
}

// ------------------------------------------------------------ chanfreins

#[test]
fn the_entry_chamfer_applies_to_drawn_threads_and_after_a_start_offset() {
    // Filetage dessiné : le chanfrein est une vraie géométrie (avant : ignoré).
    let mut s = session();
    blind_hole(&mut s, 8.5);
    let v0 = volume(&s, "Hole1");
    run(
        &mut s,
        "design.thread",
        json!({"face": "Hole1/rev[1:4]", "designation": "M10", "representation": "cosmetic",
               "chamfer": "1 mm"}),
    );
    assert!(v0 - volume(&s, "Thread1") > 10.0, "chamfer cut");
    let m = mesh(&s, "Thread1");
    let (_, hi) = lo_hi(&radii_at(&m, 20.0, 20.0, 6.0, 19.9, 20.0));
    assert!((hi - 5.25).abs() < 0.02, "chamfer at the entry: {hi}");
    // Modélisé avec un décalage du départ : chanfrein toujours là (avant : ignoré).
    let with = |chamfer: bool| {
        let mut s = session();
        blind_hole(&mut s, 8.5);
        let mut p = json!({"face": "Hole1/rev[1:4]", "designation": "M10",
                           "representation": "modeled", "start_offset": "2 mm"});
        if chamfer {
            p["chamfer"] = json!("1 mm");
        }
        run(&mut s, "design.thread", p);
        volume(&s, "Thread1")
    };
    assert!(with(false) - with(true) > 10.0);
}

#[test]
fn a_chamfer_at_a_blocked_end_is_refused_with_a_code() {
    // Départ inversé : au fond du trou borgne, pas d'extrémité libre (avant : ignoré).
    let mut s = session();
    blind_hole(&mut s, 8.5);
    let f = fails(
        &mut s,
        "design.thread",
        json!({"face": "Hole1/rev[1:4]", "designation": "M10", "chamfer": "1 mm",
               "reverse": true}),
    );
    assert!(f.is(codes::THREAD_CHAMFER_INVALID), "{f:?}");
    assert_eq!(f.param_str("issue"), Some("not_free"));
}

// ------------------------------------------------------------ jeu d'impression

/// One case of the clearance sweep: the session, or the fault.
fn print_case(case: &str, size: &str, d: f64, tap: f64, c: f64) -> Result<Session, Fault> {
    let cl = format!("{c:.3} mm");
    let mut s = session();
    let p = match case {
        "face-F" => {
            blind_hole(&mut s, tap);
            json!({"face": "Hole1/rev[1:4]", "designation": size, "representation": "modeled",
                   "profile": "print", "clearance": cl})
        }
        "face-M" => {
            let side = shaft(&mut s, 0.5 * d, 20.0);
            json!({"face": side, "designation": size, "representation": "modeled",
                   "profile": "print", "clearance": cl})
        }
        "stud" => {
            block(&mut s);
            json!({"face": "Extrude1/end", "kind": "external", "designation": size,
                   "representation": "modeled", "profile": "print", "clearance": cl,
                   "chamfer": format!("{} mm", 0.1 * d)})
        }
        _ => {
            block(&mut s);
            json!({"points": [[20, 20, 20]], "designation": size, "representation": "modeled",
                   "profile": "print", "clearance": cl})
        }
    };
    match poncelet_core::registry().execute(
        &mut s,
        "design.thread",
        p,
        ExecOptions {
            dry_run: false,
            confirmed: true,
        },
    ) {
        Ok(_) => Ok(s),
        Err(e) => Err(e.fault()),
    }
}

#[test]
fn the_print_clearance_never_breaks_the_geometry_up_to_its_limit() {
    for &(size, d, tap) in &[("M3", 3.0, 2.5), ("M6", 6.0, 5.0), ("M12", 12.0, 10.2)] {
        let spec = poncelet_core::threads::lookup(
            poncelet_core::threads::Family::MetricCoarse,
            size,
            None,
            None,
        )
        .expect("row")
        .clone();
        let max = poncelet_core::threads::relief::max_print_clearance(&spec);
        for case in ["face-F", "face-M", "stud", "point-F"] {
            for c in [0.0, 0.05, 0.1_f64.min(max), max] {
                if let Err(f) = print_case(case, size, d, tap, c) {
                    panic!("{case} {size} c={c}: {f:?}");
                }
            }
            let Err(f) = print_case(case, size, d, tap, max + 0.01) else {
                panic!("{case} {size}: too large accepted");
            };
            assert!(
                f.is(codes::THREAD_CLEARANCE_TOO_LARGE),
                "{case} {size}: {f:?}"
            );
            assert_eq!(f.params["max_mm"], max);
        }
    }
}

#[test]
fn an_existing_face_is_brought_to_the_print_crests() {
    // Arbre au nominal Ø 6, jeu 0,1 : crête abaissée de c / sin 30° = 0,2 mm au rayon
    // (avant : « gorge aussi large que le pas »).
    let s = print_case("face-M", "M6", 6.0, 5.0, 0.1).expect("thread");
    let m = mesh(&s, "Thread1");
    let (_, hi) = lo_hi(&radii_at(&m, 0.0, 0.0, 3.5, 2.0, 18.0));
    assert!((hi - 2.8).abs() < 0.01, "crest radius {hi}");
    // Trou existant au Ø de taraudage (5) : alésé au sommet relevé de l'écrou,
    // D1 / 2 + 0,2 = 2,6585 mm au rayon.
    let s = print_case("face-F", "M6", 6.0, 5.0, 0.1).expect("tapping");
    let m = mesh(&s, "Thread1");
    let (lo, _) = lo_hi(&radii_at(&m, 20.0, 20.0, 3.5, 8.0, 18.0));
    assert!((lo - 2.6585).abs() < 0.01, "nut crest {lo}");
}

#[test]
fn the_calibration_part_keeps_the_clearances_its_size_allows() {
    use poncelet_core::thread_calibration::{Calibration, calibration_steps};
    let steps = calibration_steps(&Calibration {
        designation: "M6".into(),
        ..Calibration::default()
    })
    .expect("steps");
    let threads = steps.iter().filter(|s| s["op"] == "design.thread").count();
    // M6 : 0,10, 0,15 et 0,20 mm (0,25 et 0,30 dépassent 0,24 mm) ; écrou + tige.
    assert_eq!(threads, 6);
}

fn wants(case: &str) -> bool {
    std::env::var("K2_CASES").map_or(true, |v| v.split(',').any(|c| c == case))
}

const SIZES: &[(&str, f64, f64)] = &[
    ("M3", 3.0, 2.5),
    ("M4", 4.0, 3.3),
    ("M5", 5.0, 4.2),
    ("M6", 6.0, 5.0),
    ("M8", 8.0, 6.8),
    ("M10", 10.0, 8.5),
    ("M12", 12.0, 10.2),
    ("M16", 16.0, 14.0),
    ("M20", 20.0, 17.5),
];

#[test]
#[ignore]
fn explore_clearance_sweep() {
    let mut report = Vec::new();
    for &(size, d, tap) in SIZES {
        for k in 0..=10 {
            let c = 0.05 * f64::from(k);
            let cl = format!("{c:.2} mm");
            // Femelle sur une face (trou au Ø de taraudage).
            if wants("face-F") {
                let mut s = session();
                block(&mut s);
                run(
                    &mut s,
                    "design.hole",
                    json!({"face": "Extrude1/end", "positions": [[20, 20]], "diameter": format!("{tap} mm"), "depth": "15 mm"}),
                );
                let r = exec(
                    &mut s,
                    "design.thread",
                    json!({"face": "Hole1/rev[1:4]", "designation": size, "representation": "modeled", "profile": "print", "clearance": cl}),
                );
                if let Err(e) = r {
                    report.push(format!("face-F {size} c={c:.2}: {e}"));
                }
            }
            // Mâle sur un arbre.
            if wants("face-M") {
                let mut s = session();
                let side = shaft(&mut s, 0.5 * d, 20.0);
                let r = exec(
                    &mut s,
                    "design.thread",
                    json!({"face": side, "designation": size, "representation": "modeled", "profile": "print", "clearance": cl}),
                );
                if let Err(e) = r {
                    report.push(format!("face-M {size} c={c:.2}: {e}"));
                }
            }
            // Tige au centre d'une face plane.
            if wants("stud") {
                let mut s = session();
                block(&mut s);
                let r = exec(
                    &mut s,
                    "design.thread",
                    json!({"face": "Extrude1/end", "kind": "external", "designation": size, "representation": "modeled", "profile": "print", "clearance": cl, "chamfer": format!("{} mm", 0.1 * d)}),
                );
                if let Err(e) = r {
                    report.push(format!("stud {size} c={c:.2}: {e}"));
                }
            }
            // Taraudage sur un point.
            if wants("point-F") {
                let mut s = session();
                block(&mut s);
                let r = exec(
                    &mut s,
                    "design.thread",
                    json!({"points": [[20, 20, 20]], "designation": size, "representation": "modeled", "profile": "print", "clearance": cl}),
                );
                if let Err(e) = r {
                    report.push(format!("point-F {size} c={c:.2}: {e}"));
                }
            }
        }
    }
    // Au-delà de la limite de la taille (`max_print_clearance`) : refus codé attendu,
    // jamais une géométrie cassée.
    report.retain(|l| !l.contains("[\"thread.clearance_too_large\"]"));
    for l in &report {
        eprintln!("{l}");
    }
    assert!(report.is_empty(), "{} failures", report.len());
}

/// Shaft of diameter `d` standing 20 mm on a disc of radius 15 (shoulder): returns the
/// threaded side face.
fn shouldered(s: &mut Session, d: f64) -> String {
    run(s, "sketch.create", json!({"name": "D"}));
    run(
        s,
        "sketch.add_circle",
        json!({"sketch": "D", "center": [0, 0], "radius": 15}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "D", "distance": "10 mm"}),
    );
    run(s, "sketch.create", json!({"name": "S"}));
    run(
        s,
        "sketch.add_circle",
        json!({"sketch": "S", "center": [0, 0], "radius": 0.5 * d}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "S", "distance": "30 mm", "operation": "join"}),
    );
    let ids = topo_ids(s, "Extrude2");
    ids.iter()
        .find(|t| t.contains("(Extrude2/side"))
        .cloned()
        .unwrap_or_else(|| panic!("side face: {ids:?}"))
}

#[test]
#[ignore]
fn explore_ends() {
    let mut report = Vec::new();
    for &(size, d, tap) in &[("M6", 6.0, 5.0), ("M10", 10.0, 8.5), ("M20", 20.0, 17.5)] {
        for repr in ["cosmetic", "modeled"] {
            for extra in [
                json!({}),
                json!({"chamfer": "1 mm"}),
                json!({"relief": true}),
                json!({"relief": true, "chamfer": "1 mm"}),
                json!({"relief": true, "chamfer": "1 mm", "profile": "print", "clearance": "0.1 mm"}),
                json!({"relief": true, "extent": "length", "length": "8 mm"}),
                json!({"chamfer": "1 mm", "start_offset": "2 mm"}),
            ] {
                let tag = format!("{size} {repr} {extra}");
                let mut p = json!({"designation": size, "representation": repr});
                for (k, v) in extra.as_object().expect("obj") {
                    p[k] = v.clone();
                }
                if wants("shoulder") {
                    let mut s = session();
                    let side = shouldered(&mut s, d);
                    let mut q = p.clone();
                    q["face"] = json!(side);
                    if let Err(e) = exec(&mut s, "design.thread", q) {
                        report.push(format!("shoulder {tag}: {e}"));
                    }
                }
                if wants("blind") {
                    let mut s = session();
                    block(&mut s);
                    run(
                        &mut s,
                        "design.hole",
                        json!({"face": "Extrude1/end", "positions": [[20, 20]], "diameter": format!("{tap} mm"), "depth": "15 mm"}),
                    );
                    let mut q = p.clone();
                    q["face"] = json!("Hole1/rev[1:4]");
                    if let Err(e) = exec(&mut s, "design.thread", q) {
                        report.push(format!("blind {tag}: {e}"));
                    }
                }
                if wants("stud") {
                    let mut s = session();
                    block(&mut s);
                    let mut q = p.clone();
                    q["face"] = json!("Extrude1/end");
                    q["kind"] = json!("external");
                    if let Err(e) = exec(&mut s, "design.thread", q) {
                        report.push(format!("stud {tag}: {e}"));
                    }
                }
            }
        }
    }
    // Trou borgne de 15 mm : 8 mm de filet plus la gorge femelle DIN 76 (7,8 mm en M10,
    // 13 mm en M20) ne tiennent pas ; refus codé attendu.
    report.retain(|l| {
        !(l.starts_with("blind")
            && l.contains("\"length\":\"8 mm\"")
            && l.contains("[\"thread.too_long\"]"))
    });
    for l in &report {
        eprintln!("{l}");
    }
    assert!(report.is_empty(), "{} failures", report.len());
}

/// Taper threads (cones made by `create_taper`) with the 3D printing profile, clearance
/// 0 to 0.5 mm: male R 1/2 on a shaft, female Rc 1/2 in a hole.
#[test]
#[ignore]
fn explore_cones() {
    let mut report = Vec::new();
    for k in 0..=10 {
        let c = 0.05 * f64::from(k);
        let cl = format!("{c:.2} mm");
        let mut s = session();
        let side = shaft(&mut s, 10.75, 25.0);
        let r = exec(
            &mut s,
            "design.thread",
            json!({"face": side, "designation": "R 1/2", "create_taper": true,
                   "extent": "taper_useful", "representation": "modeled",
                   "profile": "print", "clearance": cl}),
        );
        if let Err(e) = r {
            report.push(format!("cone-M R 1/2 c={c:.2}: {e}"));
        }
        let mut s = session();
        block(&mut s);
        run(
            &mut s,
            "design.hole",
            json!({"face": "Extrude1/end", "positions": [[20, 20]], "diameter": "18.6 mm",
                   "depth": "18 mm"}),
        );
        let r = exec(
            &mut s,
            "design.thread",
            json!({"face": "Hole1/rev[1:4]", "designation": "Rc 1/2", "create_taper": true,
                   "extent": "taper_useful", "representation": "modeled",
                   "profile": "print", "clearance": cl}),
        );
        if let Err(e) = r {
            report.push(format!("cone-F Rc 1/2 c={c:.2}: {e}"));
        }
        // Whitworth cylindrique (G 1/2), mâle et femelle.
        let mut s = session();
        let side = shaft(&mut s, 0.5 * 20.955, 20.0);
        if let Err(e) = exec(
            &mut s,
            "design.thread",
            json!({"face": side, "designation": "G 1/2", "representation": "modeled",
                   "profile": "print", "clearance": cl}),
        ) {
            report.push(format!("G-M c={c:.2}: {e}"));
        }
        let mut s = session();
        block(&mut s);
        run(
            &mut s,
            "design.hole",
            json!({"face": "Extrude1/end", "positions": [[20, 20]], "diameter": "18.8 mm",
                   "depth": "15 mm"}),
        );
        if let Err(e) = exec(
            &mut s,
            "design.thread",
            json!({"face": "Hole1/rev[1:4]", "designation": "G 1/2",
                   "representation": "modeled", "profile": "print", "clearance": cl}),
        ) {
            report.push(format!("G-F c={c:.2}: {e}"));
        }
    }
    // Au-delà de la limite de la taille (0,41 mm pour un pas de 1,814 mm) : refus codé
    // attendu, pas une géométrie cassée.
    report.retain(|l| !l.contains("[\"thread.clearance_too_large\"]"));
    for l in &report {
        eprintln!("{l}");
    }
    assert!(report.is_empty(), "{} failures", report.len());
}

/// Taper threads (cone cut by `create_taper`) and Whitworth threads take the 3D printing
/// clearance up to the limit of their size; beyond it, the coded refusal.
#[test]
fn taper_and_whitworth_threads_take_the_print_clearance_up_to_their_limit() {
    let spec = poncelet_core::threads::parse_designation("R 1/2")
        .expect("designation")
        .spec;
    let max = poncelet_core::threads::relief::max_print_clearance(spec);
    assert!((max - 0.41).abs() < 1e-9, "{max}");
    for c in ["0.1 mm", "0.4 mm"] {
        let mut s = session();
        let side = shaft(&mut s, 10.75, 25.0);
        run(
            &mut s,
            "design.thread",
            json!({"face": side, "designation": "R 1/2", "create_taper": true,
                   "extent": "taper_useful", "representation": "modeled",
                   "profile": "print", "clearance": c}),
        );
    }
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[20, 20]], "diameter": "18.6 mm",
               "depth": "18 mm"}),
    );
    run(
        &mut s,
        "design.thread",
        json!({"face": "Hole1/rev[1:4]", "designation": "Rc 1/2", "create_taper": true,
               "extent": "taper_useful", "representation": "modeled",
               "profile": "print", "clearance": "0.3 mm"}),
    );
    let mut s = session();
    let side = shaft(&mut s, 10.75, 25.0);
    let f = fails(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "R 1/2", "create_taper": true,
               "extent": "taper_useful", "representation": "modeled",
               "profile": "print", "clearance": "0.42 mm"}),
    );
    assert_eq!(f.code, codes::THREAD_CLEARANCE_TOO_LARGE, "{f}");
}
