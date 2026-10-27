//! Lot I4 du doc 19 (demandes avant publication, outil Filetage) : taraudage modélisé
//! depuis un point (R-1852), filetage mâle depuis un point ou une face plane (R-1853),
//! trou trop petit ou trop grand (R-1854), cône aux mauvaises dimensions (R-1855), pièce
//! d'étalonnage du jeu d'impression (R-1857). Une opération = une étape d'annulation ;
//! résultat identique au bit près d'une session à l'autre.

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Fault, Value};
use poncelet_core::codes;
use poncelet_core::threads::Thread;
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

/// Mesh summary of a feature: triangle count, centroid and bounding box (bits).
fn mesh_bits(s: &Session, name: &str) -> String {
    let tri = match out(s, name, "triangles") {
        Value::Int(n) => n,
        other => panic!("{other:?}"),
    };
    format!(
        "{tri} {:?} {:?}",
        out(s, name, "centroid"),
        out(s, name, "bbox")
    )
}

/// Block 40 × 40 × 20 (`Extrude1`), top face `Extrude1/end` at z = 20.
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

/// Shaft of radius `r` and height `h` (`Extrude1`); returns its side face.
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
    match out(s, "Extrude1", "topo_ids") {
        Value::List(l) => l
            .iter()
            .find_map(|v| match v {
                Value::Text(t) if t.contains("side") => Some(t.clone()),
                _ => None,
            })
            .expect("side"),
        other => panic!("{other:?}"),
    }
}

fn thread_check_codes(s: &Session, name: &str) -> Vec<String> {
    match out(s, name, "thread_check") {
        Value::Json(J::Array(l)) => l
            .iter()
            .filter_map(|i| i["code"].as_str().map(String::from))
            .collect(),
        other => panic!("{other:?}"),
    }
}

// R-1852 — Taraudage modélisé directement depuis un point.

#[test]
fn a_modelled_tapping_is_made_at_a_point_in_one_step() {
    let mut s = session();
    block(&mut s);
    let v0 = volume(&s, "Extrude1");
    let n0 = s.doc.len();
    let r = run(
        &mut s,
        "design.thread",
        json!({"points": [[12, 12, 20], [28, 28, 20]], "designation": "M6",
               "representation": "modeled", "hole_prefix": "Perçage"}),
    );
    // Lot J3 (FIL4-4) : un seul perçage taraudé modélisé, qui taille les filets de
    // chaque trou.
    assert_eq!(r["name"], "Perçage1", "{r}");
    assert_eq!(s.doc.len(), n0 + 1);
    let hole = s.doc.by_name("Perçage1").expect("hole");
    assert_eq!(
        hole.props.get("hole_type"),
        Some(&Value::Text("tapped".into()))
    );
    let th = &threads_of(&s, "Perçage1")[0];
    assert!(th.is_internal());
    assert_eq!(th.designation, "M6x1-6H");
    assert_eq!(th.length_mm, Some(9.0), "1,5 × d");
    assert_eq!(
        th.representation,
        poncelet_core::threads::Representation::Modeled
    );
    // Les filets sont dans le solide : plus de matière enlevée que les seuls perçages
    // Ø 5 × 12 (et leur pointe).
    let tip = 2.5 / 59f64.to_radians().tan();
    let drilled = 2.0 * std::f64::consts::PI * 2.5 * 2.5 * (12.0 + tip / 3.0);
    let threaded = v0 - volume(&s, "Perçage1");
    assert!(threaded > drilled * 1.05, "{threaded} vs {drilled}");
    // Une seule étape d'annulation.
    run(&mut s, "core.history.undo", json!({}));
    assert_eq!(s.doc.len(), n0);
}

#[test]
fn a_modelled_tapping_follows_its_sketch_points() {
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "P", "face": "Extrude1/end"}),
    );
    let id = run(
        &mut s,
        "sketch.add_point",
        json!({"sketch": "P", "x": 20, "y": 20}),
    )["entity"]
        .as_u64()
        .expect("id");
    run(
        &mut s,
        "design.thread",
        json!({"points": [format!("P/P{id}")], "designation": "M8", "representation": "modeled",
               "length": "10 mm"}),
    );
    let hole = s.doc.by_name("Hole1").expect("hole");
    assert!(matches!(hole.props.get("sketch"), Some(Value::Ref(_))));
    let th = &threads_of(&s, "Hole1")[0];
    assert_eq!(th.length_mm, Some(10.0));
    assert_eq!(th.faces.len(), 4, "faces of the modelled thread");
}

// R-1853 — Filetage mâle depuis un point ou une face plane : une tige filetée.

#[test]
fn a_male_thread_at_a_point_makes_a_threaded_stud() {
    let mut s = session();
    block(&mut s);
    let v0 = volume(&s, "Extrude1");
    let n0 = s.doc.len();
    // Cosmétique : la tige seule (cylindre Ø6 × 12, dans le corps).
    run(
        &mut s,
        "design.thread",
        json!({"points": [[20, 20, 20]], "designation": "M6", "kind": "external",
               "stud_length": "12 mm", "representation": "cosmetic"}),
    );
    assert_eq!(s.doc.len(), n0 + 1);
    let added = volume(&s, "Thread1") - v0;
    let cyl = std::f64::consts::PI * 9.0 * 12.0;
    assert!((added - cyl).abs() < 0.02 * cyl, "{added} vs {cyl}");
    let th = &threads_of(&s, "Thread1")[0];
    assert!(!th.is_internal());
    assert_eq!(th.designation, "M6x1-6g");
    assert_eq!(th.length_mm, Some(12.0), "whole stud");
    run(&mut s, "core.history.undo", json!({}));
    assert_eq!(s.doc.len(), n0);
    // Modélisé, chanfrein d'entrée et gorge de dégagement : filet du bout vers le pied.
    run(
        &mut s,
        "design.thread",
        json!({"points": [[20, 20, 20]], "designation": "M6", "kind": "external",
               "stud_length": "15 mm", "chamfer": "0.8 mm", "stud_relief": "2 mm",
               "representation": "modeled"}),
    );
    let th = &threads_of(&s, "Thread1")[0];
    // Lot K2 : la longueur filetée se compte depuis le bout, chanfrein compris ; la
    // gorge (2 mm) la suit.
    assert_eq!(th.length_mm, Some(15.0 - 2.0));
    let added = volume(&s, "Thread1") - v0;
    let full = std::f64::consts::PI * 9.0 * 15.0;
    assert!(added > 0.5 * full && added < full, "{added} vs {full}");
    // La tige est haute de 15 mm au-dessus de la face.
    let bb = match out(&s, "Thread1", "bbox") {
        Value::Json(j) => j,
        other => panic!("{other:?}"),
    };
    let top = bb["max"][2].as_f64().expect("zmax");
    assert!((top - 35.0).abs() < 1e-3, "{bb}");
}

#[test]
fn a_male_thread_on_a_planar_face_grows_from_its_centre() {
    let mut s = session();
    shaft(&mut s, 4.0, 10.0);
    let v0 = volume(&s, "Extrude1");
    run(
        &mut s,
        "design.thread",
        json!({"face": "Extrude1/end", "designation": "M8", "kind": "external",
               "stud_length": "16 mm", "representation": "cosmetic"}),
    );
    let added = volume(&s, "Thread1") - v0;
    let cyl = std::f64::consts::PI * 16.0 * 16.0;
    assert!((added - cyl).abs() < 0.02 * cyl, "{added} vs {cyl}");
    // L'axe de la tige est celui de l'arbre (centre de la face).
    let axis = match out(&s, "Thread1", "thread_axis") {
        Value::Json(j) => j,
        other => panic!("{other:?}"),
    };
    assert!(axis["start"][0].as_f64().expect("x").abs() < 1e-6, "{axis}");
    assert!(axis["start"][1].as_f64().expect("y").abs() < 1e-6, "{axis}");
}

// R-1854 — Trou trop petit ou trop grand pour la désignation.

#[test]
fn a_drill_too_small_or_too_large_is_explained() {
    let mut s = session();
    block(&mut s);
    let e = fails(
        &mut s,
        "design.thread",
        json!({"points": [[20, 20, 20]], "designation": "M6", "hole_diameter": "4 mm"}),
    );
    assert!(e.is(codes::THREAD_SIZE_MISMATCH), "{e}");
    assert_eq!(e.param_str("issue"), Some("too_small"));
    assert_eq!(e.param_str("kind"), Some("drill"));
    assert_eq!(e.param_str("fix"), Some("drill"));
    let e = fails(
        &mut s,
        "design.thread",
        json!({"points": [[20, 20, 20]], "designation": "M6", "hole_diameter": "5.6 mm",
               "representation": "modeled"}),
    );
    assert!(e.is(codes::THREAD_SIZE_MISMATCH), "{e}");
    assert_eq!(e.param_str("issue"), Some("too_large"));
    // Au Ø de taraudage (vide), le perçage passe.
    run(
        &mut s,
        "design.thread",
        json!({"points": [[20, 20, 20]], "designation": "M6", "representation": "modeled"}),
    );
}

#[test]
fn a_hole_too_small_is_bored_and_one_too_wide_is_refused_with_a_code() {
    let mut s = session();
    block(&mut s);
    // Trou Ø4 pour un M6 : refusé sans mise aux cotes (candidats), alésé avec.
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[20, 20]], "diameter": "4 mm",
               "depth": "15 mm"}),
    );
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": "Hole1/rev[1:4]", "designation": "M6", "representation": "modeled",
               "extent": "length", "length": "8 mm"}),
    );
    assert!(e.is(codes::THREAD_SIZE_MISMATCH), "{e}");
    assert_eq!(e.param_str("kind"), Some("face"));
    run(
        &mut s,
        "design.thread",
        json!({"face": "Hole1/rev[1:4]", "designation": "M6", "representation": "modeled",
               "extent": "length", "length": "8 mm", "sizing": true}),
    );
    match out(&s, "Thread1", "face_sizing") {
        Value::Json(j) => {
            assert_eq!(j["action"], "bore", "{j}");
            assert_eq!(j["to_diameter_mm"], json!(5.0), "{j}");
        }
        other => panic!("{other:?}"),
    }
    run(&mut s, "core.history.undo", json!({}));
    run(&mut s, "core.history.undo", json!({}));
    // Trou Ø5,9 : accepté en cosmétique (près du nominal), trop large modélisé.
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[20, 20]], "diameter": "5.9 mm",
               "depth": "15 mm"}),
    );
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": "Hole1/rev[1:4]", "designation": "M6", "representation": "modeled",
               "extent": "length", "length": "8 mm"}),
    );
    assert!(
        e.is(codes::THREAD_SIZE_MISMATCH) || e.is(codes::NEEDS_REPAIR),
        "{e}"
    );
}

// R-1855 — Cône aux mauvaises dimensions : refus codé, ou cône conservé.

/// Shaft Ø22 with a 1:10 cone cut by a cosmetic custom thread; returns the cone face.
fn cone_1_10(s: &mut Session) -> String {
    let side = shaft(s, 11.0, 30.0);
    run(
        s,
        "design.thread",
        json!({"face": side, "standard": "custom", "major_diameter": "21 mm",
               "pitch": "1.8 mm", "taper": "1:10", "create_taper": true, "extent": "length",
               "length": "18 mm", "representation": "cosmetic"}),
    );
    "Thread1/rev[1:4]".to_string()
}

#[test]
fn a_cone_of_the_wrong_taper_is_refused_or_kept() {
    let mut s = session();
    let cone = cone_1_10(&mut s);
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": cone, "designation": "1/2-14 NPT", "representation": "cosmetic"}),
    );
    assert!(e.is(codes::THREAD_CONE_MISMATCH), "{e}");
    assert_eq!(e.param_str("issue"), Some("taper"));
    // Cône conservé : le filetage suit le cône modélisé, avec un avertissement.
    run(
        &mut s,
        "design.thread",
        json!({"face": cone, "designation": "1/2-14 NPT", "representation": "cosmetic",
               "keep_cone": true}),
    );
    assert!(
        thread_check_codes(&s, "Thread2").contains(&"cone_kept".to_string()),
        "{:?}",
        thread_check_codes(&s, "Thread2")
    );
    let th = &threads_of(&s, "Thread2")[0];
    let ratio = th.taper.as_ref().map(|t| t.ratio).expect("taper");
    assert!((ratio - 0.1).abs() < 0.004, "follows the cone: {ratio}");
    run(&mut s, "core.history.undo", json!({}));
    // Modélisé aussi.
    run(
        &mut s,
        "design.thread",
        json!({"face": cone, "designation": "1/2-14 NPT", "representation": "modeled",
               "keep_cone": true, "extent": "length", "length": "10 mm"}),
    );
    assert!(thread_check_codes(&s, "Thread2").contains(&"cone_kept".to_string()));
}

// Déterminisme bit à bit : même document, même solide (la clé de forme contient
// l'identifiant de l'objet, propre à chaque session : on compare le maillage).

#[test]
fn studs_and_modelled_tappings_are_deterministic() {
    let build = || {
        let mut s = session();
        block(&mut s);
        run(
            &mut s,
            "design.thread",
            json!({"points": [[10, 10, 20]], "designation": "M5", "representation": "modeled"}),
        );
        run(
            &mut s,
            "design.thread",
            json!({"points": [[30, 30, 20]], "designation": "M5", "kind": "external",
                   "stud_length": "8 mm", "representation": "modeled"}),
        );
        (mesh_bits(&s, "Thread1"), volume(&s, "Thread1").to_bits())
    };
    assert_eq!(build(), build());
}

// R-1857 — Pièce d'étalonnage du jeu radial d'impression : un lot, une étape.

#[test]
fn the_printer_calibration_part_is_built_in_one_step() {
    use poncelet_core::thread_calibration::{Calibration, calibration_steps, digit_rectangles};
    // Chiffres à sept segments : rectangles disjoints (chacun son contour).
    let r = digit_rectangles("80", [0.0, 0.0], 6.0);
    assert_eq!(r.len(), 7 + 6);
    for (i, a) in r.iter().enumerate() {
        for b in &r[i + 1..] {
            let apart = a[0] + a[2] < b[0]
                || b[0] + b[2] < a[0]
                || a[1] + a[3] < b[1]
                || b[1] + b[3] < a[1];
            assert!(apart, "{a:?} touches {b:?}");
        }
    }
    let mut s = session();
    // Deux colonnes suffisent ici (le calcul des filets modélisés est long en mode
    // débogage) ; l'interface en fait cinq.
    let cal = Calibration {
        clearances: vec![0.1, 0.3],
        ..Calibration::default()
    };
    let steps = calibration_steps(&cal).expect("steps");
    let n0 = s.doc.len();
    run(
        &mut s,
        "core.batch",
        json!({"steps": steps, "label": "Calibration"}),
    );
    // Taraudages et tiges au profil d'impression, même jeu par colonne (lot J3),
    // tous modélisés.
    let mut seen = Vec::new();
    for k in 1..=4 {
        let name = format!("Thread{k}");
        let th = &threads_of(&s, &name)[0];
        assert_eq!(
            th.representation,
            poncelet_core::threads::Representation::Modeled,
            "{name}"
        );
        assert_eq!(th.is_internal(), k % 2 == 1, "{name}");
        let o = s.doc.by_name(&name).expect("thread");
        seen.push(format!("{:?}", o.props.get("clearance")));
    }
    assert!(seen[0].contains("0.1 mm"), "{seen:?}");
    assert!(seen[2].contains("0.3 mm"), "{seen:?}");
    // Lot J3 (FIL4-3) : la tige de la colonne porte le jeu de son écrou.
    assert!(seen[1].contains("0.1 mm"), "{seen:?}");
    assert!(seen[3].contains("0.3 mm"), "{seen:?}");
    // La gravure enlève de la matière aux deux corps.
    assert!(volume(&s, "Engraving1") < volume(&s, "Nuts"));
    assert!(volume(&s, "Engraving2") < volume(&s, "Studs"));
    // Une étape d'annulation.
    run(&mut s, "core.history.undo", json!({}));
    assert_eq!(s.doc.len(), n0);
}
