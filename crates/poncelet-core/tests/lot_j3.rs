//! Lot J3 du doc 19 (corrections de la vague 4 des testeurs, perçage et filetage) :
//! tige au centre d'une face plane (FIL4-1), M12 dans un trou de Ø 12 modélisé
//! (FIL4-2), pièce d'étalonnage dont chaque paire applique son jeu (FIL4-3), refus de
//! création formulé pour le dialogue (FIL4-5), perçage taraudé modélisé en un seul
//! objet (ENV4-1, FIL4-4). Chaque test échouait avant la correction.

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Fault, Value};
use poncelet_core::codes;
use poncelet_core::threads::{Representation, Thread};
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

fn json_out(s: &Session, name: &str, key: &str) -> J {
    match out(s, name, key) {
        Value::Json(j) => j,
        other => panic!("{name}.{key}: {other:?}"),
    }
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

/// Radii (min, max) of the mesh vertices around the vertical axis through `(x, y)`,
/// within `r_max` of it and between heights `z0` and `z1`.
fn radii(m: &kernel_api::Mesh, x: f64, y: f64, r_max: f64, z0: f64, z1: f64) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = 0.0_f64;
    for p in &m.positions {
        if p.z < z0 || p.z > z1 {
            continue;
        }
        let r = ((p.x - x).powi(2) + (p.y - y).powi(2)).sqrt();
        if r <= r_max {
            lo = lo.min(r);
            hi = hi.max(r);
        }
    }
    assert!(hi > 0.0, "no vertex around ({x}, {y})");
    (lo, hi)
}

/// Block 40 × 40 × 20 drawn from the origin (`Extrude1`): the frame of its top face
/// (origin = projection of the world origin) is at its corner, not at its centre.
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

/// Simple hole of diameter `d` at the centre of the block, 15 mm deep (`Hole1`).
fn hole(s: &mut Session, d: f64) {
    run(
        s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[20, 20]], "diameter": format!("{d} mm"),
               "depth": "15 mm"}),
    );
}

// FIL4-1 — Tige au centre d'une face plane : au centre de gravité de la face.

#[test]
fn a_stud_on_a_planar_face_stands_at_its_centre_not_at_the_frame_origin() {
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.thread",
        json!({"face": "Extrude1/end", "designation": "M8", "kind": "external",
               "stud_length": "16 mm", "representation": "cosmetic"}),
    );
    let o = s.doc.by_name("Thread1").expect("stud");
    assert_eq!(o.props.get("at_centre"), Some(&Value::Bool(true)));
    let axis = json_out(&s, "Thread1", "thread_axis");
    let at = |i: usize| axis["start"][i].as_f64().expect("coordinate");
    assert!((at(0) - 20.0).abs() < 1e-6, "{axis}");
    assert!((at(1) - 20.0).abs() < 1e-6, "{axis}");
    // Fully supported: no warning.
    let checks = json_out(&s, "Thread1", "thread_check");
    assert!(!checks.to_string().contains("stud_overhang"), "{checks}");
}

#[test]
fn a_stud_off_its_face_is_refused_and_one_overhanging_is_warned() {
    let mut s = session();
    block(&mut s);
    // Trou central Ø 12 : le centre de la face tombe dans le trou.
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[20, 20]], "diameter": "12 mm",
               "extent": "through_all"}),
    );
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": "Extrude1/end", "designation": "M8", "kind": "external",
               "stud_length": "16 mm", "representation": "cosmetic"}),
    );
    assert!(e.is(codes::THREAD_STUD_OFF_FACE), "{e}");
    assert_eq!(e.param_str("at"), Some("centre"));
    // Tige posée sur un point au bord de la face : en partie dans le vide, avertie.
    run(
        &mut s,
        "design.thread",
        json!({"points": [[1, 20, 20]], "designation": "M6", "kind": "external",
               "stud_length": "10 mm", "representation": "cosmetic"}),
    );
    let checks = json_out(&s, "Thread1", "thread_check");
    assert!(checks.to_string().contains("stud_overhang"), "{checks}");
}

#[test]
fn studs_at_points_take_the_prefix_of_the_given_name() {
    let mut s = session();
    block(&mut s);
    let r = run(
        &mut s,
        "design.thread",
        json!({"points": [[10, 10, 20], [30, 30, 20]], "designation": "M5", "kind": "external",
               "stud_length": "8 mm", "representation": "cosmetic", "name": "Filetage1"}),
    );
    assert_eq!(
        r["details"]["features"],
        json!(["Filetage1", "Filetage2"]),
        "{r}"
    );
}

// FIL4-2 — M12 dans un trou de Ø 12 (trou modélisé au nominal), filet modélisé.

#[test]
fn m12_in_a_nominal_hole_is_filled_then_drilled_when_brought_to_size() {
    use poncelet_core::threads::suggest::{SizingAction, sizing_for_repr, suggest_repr};
    let spec = poncelet_core::threads::lookup(
        poncelet_core::threads::Family::MetricCoarse,
        "M12",
        None,
        None,
    )
    .expect("M12");
    // Cosmétique : le nominal convient ; modélisé : rempli puis percé à Ø 10,2.
    assert_eq!(sizing_for_repr(spec, true, 12.0, 0.02, false), None);
    let z = sizing_for_repr(spec, true, 12.0, 0.02, true).expect("sizing");
    assert_eq!(z.action, SizingAction::Fill);
    assert!((z.to_diameter_mm - 10.2).abs() < 1e-9);
    assert_eq!(sizing_for_repr(spec, true, 10.2, 0.02, true), None);
    // La liste des propositions dit la même chose que le contrôle.
    let m12 = |modeled| {
        suggest_repr(12.0, true, 0.0, None, 0.02, modeled)
            .into_iter()
            .find(|c| c.designation == "M12x1.75")
            .expect("M12 proposed")
    };
    assert!(m12(false).fits);
    let c = m12(true);
    assert!(!c.fits, "{c:?}");
    assert_eq!(c.sizing.map(|z| z.action), Some(SizingAction::Fill));

    // Trou au nominal : sans mise aux cotes, refus codé qui demande la case ; avec, le
    // trou est rempli puis percé et le filetage passe.
    let mut s = session();
    block(&mut s);
    hole(&mut s, 12.0);
    let base = json!({"face": "Hole1/rev[1:4]", "designation": "M12", "representation": "modeled",
                      "extent": "length", "length": "10 mm"});
    let e = fails(&mut s, "design.thread", base.clone());
    assert!(e.is(codes::THREAD_SIZE_MISMATCH), "{e}");
    assert_eq!(e.param_str("fix"), Some("sizing"));
    let mut with = base.clone();
    with["sizing"] = json!(true);
    run(&mut s, "design.thread", with);
    let z = json_out(&s, "Thread1", "face_sizing");
    assert_eq!(z["action"], "fill", "{z}");
    assert_eq!(z["to_diameter_mm"], json!(10.2), "{z}");
    run(&mut s, "core.history.undo", json!({}));
    run(&mut s, "core.history.undo", json!({}));
    // Au diamètre de taraudage : accepté tel quel, sans mise aux cotes.
    hole(&mut s, 10.2);
    run(&mut s, "design.thread", base.clone());
    assert!(s.doc.by_name("Thread1").is_some());
    run(&mut s, "core.history.undo", json!({}));
    run(&mut s, "core.history.undo", json!({}));
    // Trop petit (Ø 9) : refus de création formulé (trop petit), alésé avec la case.
    hole(&mut s, 9.0);
    let e = fails(&mut s, "design.thread", base.clone());
    assert!(e.is(codes::THREAD_SIZE_MISMATCH), "{e}");
    assert_eq!(e.param_str("kind"), Some("face"));
    assert_eq!(e.param_str("issue"), Some("too_small"));
    let mut with = base.clone();
    with["sizing"] = json!(true);
    run(&mut s, "design.thread", with);
    assert_eq!(json_out(&s, "Thread1", "face_sizing")["action"], "bore");
    run(&mut s, "core.history.undo", json!({}));
    run(&mut s, "core.history.undo", json!({}));
    // Trop grand (Ø 13) : refus, rempli puis percé avec la case.
    hole(&mut s, 13.0);
    let e = fails(&mut s, "design.thread", base.clone());
    assert!(e.is(codes::THREAD_SIZE_MISMATCH), "{e}");
    assert_eq!(e.param_str("issue"), Some("too_large"));
    let mut with = base;
    with["sizing"] = json!(true);
    run(&mut s, "design.thread", with);
    assert_eq!(json_out(&s, "Thread1", "face_sizing")["action"], "fill");
}

// FIL4-5 — À la création, une face hors cotes n'est pas « à réparer ».

#[test]
fn a_custom_thread_too_big_for_its_hole_is_refused_for_the_dialog() {
    let mut s = session();
    block(&mut s);
    hole(&mut s, 12.0);
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": "Hole1/rev[1:4]", "standard": "custom", "major_diameter": "14 mm",
               "tpi": 16, "representation": "cosmetic"}),
    );
    assert!(e.is(codes::THREAD_SIZE_MISMATCH), "{e}");
    assert_eq!(e.param_str("kind"), Some("face"));
    assert_eq!(e.param_str("issue"), Some("too_small"));
    assert_eq!(e.param_str("fix"), Some("sizing"));
    assert_eq!(e.params.get("internal"), Some(&json!(true)));
}

// FIL4-3 — Pièce d'étalonnage : chaque paire tige / écrou applique son jeu.

#[test]
fn each_pair_of_the_calibration_part_applies_its_clearance() {
    use poncelet_core::thread_calibration::{Calibration, calibration_steps};
    let mut s = session();
    let cal = Calibration {
        clearances: vec![0.1, 0.3],
        ..Calibration::default()
    };
    run(
        &mut s,
        "core.batch",
        json!({"steps": calibration_steps(&cal).expect("steps"), "label": "Calibration"}),
    );
    // M8 : colonnes de 17,6 mm, écrous à y = 18 (plaque de 8 mm), tiges à y = 56 (barre
    // de 4 mm, tige de 12 mm).
    let nuts = mesh(&s, "Thread3");
    let studs = mesh(&s, "Thread4");
    let beta = 30f64.to_radians();
    let mut crests = Vec::new();
    for (i, c) in cal.clearances.iter().enumerate() {
        let x = 17.6 * (i as f64 + 0.5);
        let (_, stud_crest) = radii(&studs, x, 56.0, 6.0, 6.0, 14.0);
        let (nut_crest, nut_root) = radii(&nuts, x, 18.0, 5.5, 1.0, 7.0);
        // Tige amincie comme au profil Impression 3D : crête à D − 2c / sin β.
        let want = 4.0 - c / beta.sin();
        assert!(
            (stud_crest - want).abs() < 0.03,
            "stud {c}: crest Ø{} (want Ø{})",
            2.0 * stud_crest,
            2.0 * want
        );
        // Écrou : crête relevée (perçage au mineur + 2c / sin β), fond au nominal.
        let minor = 0.5 * (8.0 - 1.25 * 5.0 * 3f64.sqrt() / 8.0 * 2.0);
        assert!(
            nut_crest > minor + 0.9 * c / beta.sin(),
            "nut {c}: crest {nut_crest}"
        );
        // Jeu radial à la crête de la tige : il croît avec le jeu gravé.
        let gap = nut_root - stud_crest;
        assert!(gap > 0.9 * c / beta.sin(), "pair {c}: gap {gap}");
        crests.push(stud_crest);
    }
    assert!(crests[0] > crests[1] + 0.3, "{crests:?}");
}

// ENV4-1, FIL4-4 — Perçage taraudé modélisé : un seul objet, une étape.

#[test]
fn a_modelled_tapped_hole_is_one_feature_with_threads_in_the_solid() {
    let mut s = session();
    block(&mut s);
    let v0 = volume(&s, "Extrude1");
    let n0 = s.doc.len();
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[12, 12], [28, 28]], "hole_type": "tapped",
               "size": "M6", "depth": "12 mm", "thread_depth": "9 mm",
               "representation": "modeled"}),
    );
    assert_eq!(s.doc.len(), n0 + 1);
    let th = &threads_of(&s, "Hole1")[0];
    assert_eq!(th.representation, Representation::Modeled);
    assert_eq!(th.faces.len(), 4, "{:?}", th.faces);
    // Plus de matière enlevée que les deux seuls perçages Ø 5 × 12 (+ pointes).
    let removed = v0 - volume(&s, "Hole1");
    let drills = 2.0 * std::f64::consts::PI * 2.5 * 2.5 * 12.0;
    assert!(removed > drills * 1.05, "{removed} vs {drills}");
    // Les filets sont dans la matière : un sommet du solide à mi-hauteur du filet est
    // au-delà du rayon de perçage (fond du filet, Ø 6).
    let m = mesh(&s, "Hole1");
    for (x, y) in [(12.0, 12.0), (28.0, 28.0)] {
        let (crest, root) = radii(&m, x, y, 3.4, 13.0, 18.0);
        assert!(root > 2.9, "thread root at r = {root}");
        assert!(crest < 2.6, "thread crest at r = {crest}");
    }
    run(&mut s, "core.history.undo", json!({}));
    assert_eq!(s.doc.len(), n0);
    // Cosmétique : la même opération ne creuse que les perçages (aucun sommet sur la
    // paroi lisse entre l'entrée et le fond).
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[12, 12], [28, 28]], "hole_type": "tapped",
               "size": "M6", "depth": "12 mm", "thread_depth": "9 mm"}),
    );
    let drilled = v0 - volume(&s, "Hole1");
    assert!(
        drilled < removed - 20.0,
        "drill only: {drilled} vs {removed}"
    );
    let m = mesh(&s, "Hole1");
    assert!(
        !m.positions.iter().any(|p| p.z > 13.0
            && p.z < 18.0
            && ((p.x - 12.0).powi(2) + (p.y - 12.0).powi(2)) < 9.0),
        "smooth wall"
    );
}

#[test]
fn a_modelled_tapping_at_points_is_one_hole_feature() {
    let mut s = session();
    block(&mut s);
    let n0 = s.doc.len();
    let r = run(
        &mut s,
        "design.thread",
        json!({"points": [[12, 12, 20], [28, 28, 20]], "designation": "M6",
               "representation": "modeled", "hole_prefix": "Perçage"}),
    );
    let created: Vec<&str> = r["created"]
        .as_array()
        .expect("created")
        .iter()
        .filter_map(|c| c["name"].as_str())
        .collect();
    assert_eq!(created, ["Perçage1"], "{r}");
    assert_eq!(s.doc.len(), n0 + 1);
    let hole = s.doc.by_name("Perçage1").expect("hole");
    assert_eq!(
        hole.props.get("hole_type"),
        Some(&Value::Text("tapped".into()))
    );
    assert_eq!(
        hole.props.get("representation"),
        Some(&Value::Text("modeled".into()))
    );
    let th = &threads_of(&s, "Perçage1")[0];
    assert_eq!(th.representation, Representation::Modeled);
    assert_eq!(th.length_mm, Some(9.0), "1,5 × d");
    run(&mut s, "core.history.undo", json!({}));
    assert_eq!(s.doc.len(), n0);
}

#[test]
fn modelled_tapped_holes_are_deterministic() {
    let build = || {
        let mut s = session();
        block(&mut s);
        run(
            &mut s,
            "design.hole",
            json!({"face": "Extrude1/end", "positions": [[20, 20]], "hole_type": "tapped",
                   "size": "M6", "extent": "through_all", "representation": "modeled",
                   "profile": "print", "clearance": "0.1 mm"}),
        );
        (
            format!(
                "{:?} {:?}",
                out(&s, "Hole1", "bbox"),
                out(&s, "Hole1", "centroid")
            ),
            volume(&s, "Hole1").to_bits(),
        )
    };
    assert_eq!(build(), build());
}

// FIL4-6 — Cône conservé : Vérifier donne une note neutre, pas une erreur rouge.

#[test]
fn verify_keeps_the_cone_note_neutral() {
    let mut s = session();
    run(&mut s, "sketch.create", json!({"name": "S"}));
    run(
        &mut s,
        "sketch.add_circle",
        json!({"sketch": "S", "center": [0, 0], "radius": 11.0}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "S", "distance": "30 mm"}),
    );
    let side = match out(&s, "Extrude1", "topo_ids") {
        Value::List(l) => l
            .iter()
            .find_map(|v| match v {
                Value::Text(t) if t.contains("side") => Some(t.clone()),
                _ => None,
            })
            .expect("side"),
        other => panic!("{other:?}"),
    };
    run(
        &mut s,
        "design.thread",
        json!({"face": side, "standard": "custom", "major_diameter": "21 mm",
               "pitch": "1.8 mm", "taper": "1:10", "create_taper": true, "extent": "length",
               "length": "18 mm", "representation": "cosmetic"}),
    );
    run(
        &mut s,
        "design.thread",
        json!({"face": "Thread1/rev[1:4]", "designation": "1/2-14 NPT",
               "representation": "cosmetic", "keep_cone": true}),
    );
    let checks = poncelet_core::thread_checks(&s.doc, &["Thread2".to_string()]).expect("checks");
    let issues: Vec<_> = checks.iter().flat_map(|c| c.issues.iter()).collect();
    assert!(
        issues.iter().any(|i| i.code == "cone_kept"
            && i.severity == poncelet_core::threads::check::Severity::Info),
        "{issues:?}"
    );
    assert!(
        issues
            .iter()
            .all(|i| i.severity != poncelet_core::threads::check::Severity::Error),
        "{issues:?}"
    );
}

// FIL4-7 — Face de chanfrein (cône complet à 90°) : dite cône trop ouvert.

#[test]
fn a_chamfer_face_is_refused_as_a_wide_cone() {
    let mut s = session();
    run(&mut s, "sketch.create", json!({"name": "S"}));
    run(
        &mut s,
        "sketch.add_circle",
        json!({"sketch": "S", "center": [0, 0], "radius": 6.0}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "S", "distance": "20 mm"}),
    );
    run(
        &mut s,
        "design.chamfer",
        json!({"faces": ["Extrude1/end"], "distance": 2}),
    );
    let faces: Vec<String> = match out(&s, "Chamfer1", "topo_ids") {
        Value::List(l) => l
            .iter()
            .filter_map(|v| match v {
                Value::Text(t) if t.starts_with("Chamfer1") => Some(t.clone()),
                _ => None,
            })
            .collect(),
        other => panic!("{other:?}"),
    };
    assert!(!faces.is_empty(), "no chamfer face");
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": faces[0], "designation": "M12", "representation": "cosmetic"}),
    );
    assert!(e.message.contains("wide cone"), "{e}");
    assert!(e.message.contains("90°"), "{e}");
}
