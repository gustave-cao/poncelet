//! Lot K3 du doc 19 (retours avant publication) : perçage aux modificateurs cumulables.
//! Un perçage = une entrée (simple, lamage, fraisure, lamage + fraisure, chanfrein), une
//! nature (simple, passage de vis, taraudé) et un fond (débouchant, borgne à pointe ou
//! plat, jusqu'à une face), choisis indépendamment (ADR-0028). Chaque combinaison est
//! vérifiée par le volume enlevé (calculé à la main) et les rayons mesurés sur le
//! maillage ; les anciens documents (`hole_type = counterbore`…) se lisent à l'identique.

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Fault, Value};
use poncelet_core::codes;
use poncelet_core::threads::{Representation, Thread};
use serde_json::{Value as J, json};
use std::f64::consts::PI;

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J) -> Result<ExecResult, gustave_api::OpError> {
    poncelet_core::registry().execute(
        s,
        op,
        p,
        ExecOptions {
            dry_run: false,
            confirmed: true,
        },
    )
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p).unwrap_or_else(|e| panic!("{op}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn fails(s: &mut Session, op: &str, p: J) -> Fault {
    let n = s.doc.len();
    let e = exec(s, op, p).expect_err("should fail");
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

fn volume(s: &Session, name: &str) -> f64 {
    out(s, name, "volume")
        .as_quantity()
        .map(|q| q.base_value())
        .expect("volume")
}

fn threads_of(s: &Session, name: &str) -> Vec<Thread> {
    match out(s, name, "threads") {
        Value::Json(j) => serde_json::from_value(j).expect("threads"),
        other => panic!("{other:?}"),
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
    assert!(hi > 0.0, "no vertex around ({x}, {y}) in z {z0}..{z1}");
    (lo, hi)
}

/// Lowest height of the mesh vertices within `r_max` of the vertical axis through
/// `(x, y)` (bottom of the hole).
fn lowest(m: &kernel_api::Mesh, x: f64, y: f64, r_max: f64) -> f64 {
    m.positions
        .iter()
        .filter(|p| ((p.x - x).powi(2) + (p.y - y).powi(2)).sqrt() <= r_max)
        .map(|p| p.z)
        .fold(f64::INFINITY, f64::min)
}

/// Block 40 × 40 × 20 from the origin (`Extrude1`, top face `Extrude1/end` at z = 20).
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

/// One hole at the centre of the block with `extra` properties; returns the removed
/// volume.
fn drill(s: &mut Session, extra: J) -> f64 {
    let v0 = volume(s, "Extrude1");
    let mut p = json!({"face": "Extrude1/end", "positions": [[20, 20]]});
    for (k, v) in extra.as_object().expect("object") {
        p[k] = v.clone();
    }
    run(s, "design.hole", p);
    v0 - volume(s, "Hole1")
}

/// Relative closeness of a faceted volume to its exact value.
fn close(measured: f64, exact: f64, what: &str) {
    assert!(
        (measured - exact).abs() <= 0.02 * exact,
        "{what}: removed {measured} mm³, expected ≈ {exact} mm³"
    );
}

/// Volume of a frustum of cone (radii `a`, `b`, height `h`).
fn frustum(a: f64, b: f64, h: f64) -> f64 {
    PI * h / 3.0 * (a * a + a * b + b * b)
}

fn cyl(r: f64, h: f64) -> f64 {
    PI * r * r * h
}

// Lamage + taraudage : la demande d'origine (« genre lamage + taraudage »).

#[test]
fn a_counterbored_tapped_hole_is_one_feature() {
    let mut s = session();
    block(&mut s);
    let n0 = s.doc.len();
    // M6 : avant-trou Ø 5, lamage ISO 4762 Ø 11 × 6,5 (k + 0,5) proposé par la taille ;
    // fond plat.
    let removed = drill(
        &mut s,
        json!({"hole_type": "tapped", "entry": "counterbore", "size": "M6",
               "depth": "15 mm", "bottom": "flat"}),
    );
    assert_eq!(s.doc.len(), n0 + 1, "one feature");
    close(
        removed,
        cyl(5.5, 6.5) + cyl(2.5, 8.5),
        "counterbore + tapped",
    );
    let m = mesh(&s, "Hole1");
    let (_, cb) = radii(&m, 20.0, 20.0, 6.0, 13.49, 20.01);
    assert!((cb - 5.5).abs() < 0.02, "counterbore r = {cb}");
    let (_, bore) = radii(&m, 20.0, 20.0, 4.0, 4.99, 13.51);
    assert!((bore - 2.5).abs() < 0.02, "bore r = {bore}");
    assert!(
        (lowest(&m, 20.0, 20.0, 2.6) - 5.0).abs() < 1e-6,
        "flat at z = 5"
    );
    // Le filetage commence sous le lamage : longueur par défaut = 8,5 − 3 pas.
    let th = &threads_of(&s, "Hole1")[0];
    assert_eq!(th.designation.split('-').next(), Some("M6x1"), "{th:?}");
    assert_eq!(th.length_mm, Some(5.5));
    assert_eq!(th.faces, ["Hole1/rev[1:4]"]);
}

#[test]
fn a_thread_longer_than_the_bore_below_the_entry_is_refused() {
    let mut s = session();
    block(&mut s);
    let f = fails(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[20, 20]], "hole_type": "tapped",
               "entry": "counterbore", "size": "M6", "depth": "15 mm",
               "thread_depth": "10 mm"}),
    );
    assert_eq!(f.code, codes::HOLE_THREAD_TOO_LONG, "{f:?}");
    assert_eq!(f.params["thread_mm"], 10.0);
    assert_eq!(f.params["max_mm"], 8.5);
    assert_eq!(f.params["entry_mm"], 6.5);
    // Sans entrée, 10 mm tiennent dans 15 mm.
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[20, 20]], "hole_type": "tapped",
               "size": "M6", "depth": "15 mm", "thread_depth": "10 mm"}),
    );
}

#[test]
fn a_modelled_tapping_under_a_counterbore_starts_at_its_floor() {
    let mut s = session();
    block(&mut s);
    drill(
        &mut s,
        json!({"hole_type": "tapped", "entry": "counterbore", "size": "M6",
               "depth": "16 mm", "thread_depth": "7 mm", "representation": "modeled"}),
    );
    let th = &threads_of(&s, "Hole1")[0];
    assert_eq!(th.representation, Representation::Modeled);
    let m = mesh(&s, "Hole1");
    // Lamage intact (z 14 à 20) ; filets dans la paroi sous le lamage (z 7 à 14).
    let (cb_lo, cb) = radii(&m, 20.0, 20.0, 6.0, 19.99, 20.01);
    assert!(
        (cb - 5.5).abs() < 0.02 && cb_lo > 5.4,
        "counterbore {cb_lo}..{cb}"
    );
    let (crest, root) = radii(&m, 20.0, 20.0, 3.4, 8.5, 13.0);
    assert!(root > 2.9, "thread root at r = {root}");
    assert!(crest < 2.6, "thread crest at r = {crest}");
    // Sous la longueur filetée, paroi lisse au Ø de perçage.
    let (lo, hi) = radii(&m, 20.0, 20.0, 3.4, 3.999, 4.001);
    assert!(
        (lo - 2.5).abs() < 0.02 && (hi - 2.5).abs() < 0.02,
        "{lo}..{hi}"
    );
}

// Fraisure + passage de vis.

#[test]
fn a_countersunk_clearance_hole_through_the_part() {
    let mut s = session();
    block(&mut s);
    // M6, ajustement moyen Ø 6,6 ; fraisure 90° Ø 13,71 proposée par la taille (ISO 10642, DIN 74 F).
    let removed = drill(
        &mut s,
        json!({"hole_type": "clearance", "entry": "countersink", "size": "M6",
               "extent": "through_all"}),
    );
    let h = 6.855 - 3.3;
    close(
        removed,
        cyl(3.3, 20.0) + frustum(6.855, 3.3, h) - cyl(3.3, h),
        "countersink + clearance",
    );
    let m = mesh(&s, "Hole1");
    let (_, top) = radii(&m, 20.0, 20.0, 7.5, 19.99, 20.01);
    assert!((top - 6.855).abs() < 0.02, "countersink r = {top}");
    let (lo, hi) = radii(&m, 20.0, 20.0, 4.0, 0.0, 16.5);
    assert!(lo > 3.28 && hi < 3.32, "clearance {lo}..{hi}");
    // Ajustement serré : Ø 6,4.
    run(&mut s, "core.history.undo", json!({}));
    let removed = drill(
        &mut s,
        json!({"hole_type": "clearance", "entry": "countersink", "size": "M6",
               "fit": "close", "extent": "through_all"}),
    );
    let h = 6.855 - 3.2;
    close(
        removed,
        cyl(3.2, 20.0) + frustum(6.855, 3.2, h) - cyl(3.2, h),
        "close fit",
    );
}

#[test]
fn every_entry_combines_with_every_hole() {
    // (entrée, nature, propriétés, volume exact enlevé, rayon d'entrée en surface).
    let cb = cyl(5.5, 6.5);
    let tap_bore = |depth: f64, entry: f64| cyl(2.5, depth - entry) + cyl(2.5, 0.0);
    let point = |r: f64| PI * r * r * (r / 59f64.to_radians().tan()) / 3.0;
    let cases: Vec<(&str, J, f64, f64)> = vec![
        (
            "counterbore + clearance, through",
            json!({"hole_type": "clearance", "entry": "counterbore", "size": "M6",
                   "extent": "through_all"}),
            cb + cyl(3.3, 13.5),
            5.5,
        ),
        (
            "counterbore + simple Ø 4, blind with a point",
            json!({"entry": "counterbore", "diameter": "4 mm", "cbore_diameter": "8 mm",
                   "cbore_depth": "3 mm", "depth": "12 mm"}),
            cyl(4.0, 3.0) + cyl(2.0, 9.0) + point(2.0),
            4.0,
        ),
        (
            "countersink + tapped M6, blind with a point",
            json!({"hole_type": "tapped", "entry": "countersink", "size": "M6",
                   "depth": "12 mm"}),
            cyl(2.5, 12.0) + frustum(6.855, 2.5, 4.355) - cyl(2.5, 4.355) + point(2.5),
            6.855,
        ),
        (
            "chamfer + simple Ø 8, flat",
            json!({"entry": "chamfer", "chamfer": "1 mm", "diameter": "8 mm",
                   "depth": "10 mm", "bottom": "flat"}),
            cyl(4.0, 10.0) + frustum(5.0, 4.0, 1.0) - cyl(4.0, 1.0),
            5.0,
        ),
        (
            "chamfer + tapped M6, through",
            json!({"hole_type": "tapped", "entry": "chamfer", "chamfer": "0.5 mm",
                   "size": "M6", "extent": "through_all"}),
            cyl(2.5, 20.0) + frustum(3.0, 2.5, 0.5) - cyl(2.5, 0.5),
            3.0,
        ),
        (
            "counterbore with a countersunk edge + clearance, through",
            json!({"hole_type": "clearance", "entry": "counterbore_countersink",
                   "size": "M6", "csink_diameter": "14 mm", "extent": "through_all"}),
            cb + frustum(7.0, 5.5, 1.5) - cyl(5.5, 1.5) + cyl(3.3, 13.5),
            7.0,
        ),
        (
            "counterbore + tapped M6, blind",
            json!({"hole_type": "tapped", "entry": "counterbore", "size": "M6",
                   "depth": "15 mm"}),
            cb + tap_bore(15.0, 6.5) + point(2.5),
            5.5,
        ),
    ];
    for (what, props, exact, r_top) in cases {
        let mut s = session();
        block(&mut s);
        let removed = drill(&mut s, props);
        close(removed, exact, what);
        let m = mesh(&s, "Hole1");
        let (_, top) = radii(&m, 20.0, 20.0, r_top + 0.5, 19.99, 20.01);
        assert!((top - r_top).abs() < 0.02, "{what}: entry r = {top}");
    }
}

// Fond : jusqu'à une face.

#[test]
fn a_hole_goes_up_to_a_face() {
    let mut s = session();
    block(&mut s);
    // Bossage 10 × 10 × 10 posé sur le bloc (z 20 à 30).
    run(&mut s, "sketch.create", json!({"name": "T"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "T", "corner": [25, 25], "width": "10 mm", "height": "10 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "T", "plane_offset": "20 mm", "distance": "10 mm",
               "operation": "join", "target": "Extrude1"}),
    );
    let v0 = volume(&s, "Extrude2");
    // Depuis le haut du bossage jusqu'au plan du dessus du bloc (face tournée vers le
    // haut, dans la matière) : borgne de 10 mm, fond plat.
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude2/end", "positions": [[30, 30]], "diameter": "4 mm",
               "extent": "up_to_face", "up_to_face": "Extrude1/end", "bottom": "flat"}),
    );
    close(
        v0 - volume(&s, "Hole1"),
        cyl(2.0, 10.0),
        "up to an inner face",
    );
    let m = mesh(&s, "Hole1");
    assert!((lowest(&m, 30.0, 30.0, 2.1) - 20.0).abs() < 1e-6);
    run(&mut s, "core.history.undo", json!({}));
    // Jusqu'au dessous du bloc (face tournée dans le sens du perçage) : il débouche.
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude2/end", "positions": [[30, 30]], "diameter": "4 mm",
               "extent": "up_to_face", "up_to_face": "Extrude1/start"}),
    );
    close(
        v0 - volume(&s, "Hole1"),
        cyl(2.0, 30.0),
        "up to the bottom face",
    );
    run(&mut s, "core.history.undo", json!({}));
    // Face au-dessus du départ, face parallèle à l'axe : refus codés.
    let f = fails(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[10, 10]], "diameter": "4 mm",
               "extent": "up_to_face", "up_to_face": "Extrude2/end"}),
    );
    assert_eq!(
        (f.code.as_str(), &f.params["issue"]),
        (codes::HOLE_UP_TO_FACE, &json!("behind")),
        "{f:?}"
    );
    let faces = run(&mut s, "design.face.list", json!({"body": "Extrude2"}));
    let side = faces["faces"]
        .as_array()
        .expect("faces")
        .iter()
        .filter_map(|f| f["id"].as_str())
        .find(|n| n.contains("Extrude1/side"))
        .unwrap_or_else(|| panic!("side face in {faces}"))
        .to_string();
    let f = fails(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[10, 10]], "diameter": "4 mm",
               "extent": "up_to_face", "up_to_face": side}),
    );
    assert_eq!(f.params["issue"], "parallel_axis", "{f:?}");
}

// Combinaisons impossibles : codes et paramètres pour le dialogue.

#[test]
fn impossible_combinations_say_why() {
    let mut s = session();
    block(&mut s);
    let hole = |extra: J| {
        let mut p = json!({"face": "Extrude1/end", "positions": [[20, 20]], "depth": "10 mm"});
        for (k, v) in extra.as_object().expect("object") {
            p[k] = v.clone();
        }
        p
    };
    // Lamage plus petit que l'avant-trou d'un taraudé M10 (Ø 8,5).
    let f = fails(
        &mut s,
        "design.hole",
        hole(
            json!({"hole_type": "tapped", "size": "M10", "entry": "counterbore",
                    "cbore_diameter": "8 mm", "cbore_depth": "3 mm"}),
        ),
    );
    assert_eq!(f.code, codes::HOLE_RECESS_TOO_SMALL, "{f:?}");
    assert_eq!(f.params["hole_mm"], 8.5);
    // Fraisure de l'arête plus petite que le lamage.
    let f = fails(
        &mut s,
        "design.hole",
        hole(
            json!({"diameter": "5 mm", "entry": "counterbore_countersink",
                    "cbore_diameter": "10 mm", "cbore_depth": "4 mm",
                    "csink_diameter": "9 mm"}),
        ),
    );
    assert_eq!(
        (f.code.as_str(), &f.params["recess"]),
        (codes::HOLE_RECESS_TOO_SMALL, &json!("cbore_countersink")),
        "{f:?}"
    );
    // Fraisure de l'arête plus profonde que le lamage.
    let f = fails(
        &mut s,
        "design.hole",
        hole(
            json!({"diameter": "5 mm", "entry": "counterbore_countersink",
                    "cbore_diameter": "10 mm", "cbore_depth": "1 mm",
                    "csink_diameter": "14 mm"}),
        ),
    );
    assert_eq!(
        (f.code.as_str(), &f.params["recess"]),
        (codes::HOLE_RECESS_TOO_DEEP, &json!("cbore_countersink")),
        "{f:?}"
    );
    // Chanfrein sans longueur, chanfrein aussi profond que le trou.
    let f = fails(
        &mut s,
        "design.hole",
        hole(json!({"diameter": "5 mm", "entry": "chamfer"})),
    );
    assert_eq!(f.params["key"], "chamfer", "{f:?}");
    let f = fails(
        &mut s,
        "design.hole",
        hole(json!({"diameter": "5 mm", "entry": "chamfer", "chamfer": "10 mm"})),
    );
    assert_eq!(
        (f.code.as_str(), &f.params["recess"]),
        (codes::HOLE_RECESS_TOO_DEEP, &json!("chamfer")),
        "{f:?}"
    );
    // Passage de vis sans taille ni diamètre : la taille manque.
    let f = fails(
        &mut s,
        "design.hole",
        hole(json!({"hole_type": "clearance"})),
    );
    assert_eq!(f.params["key"], "size", "{f:?}");
}

// Compatibilité : les anciens perçages se lisent à l'identique.

#[test]
fn old_hole_types_build_the_same_solid_as_the_new_model() {
    let build = |props: J| {
        let mut s = session();
        block(&mut s);
        drill(&mut s, props);
        (
            volume(&s, "Hole1").to_bits(),
            mesh(&s, "Hole1").positions.len(),
        )
    };
    for (old, new) in [
        (
            json!({"hole_type": "counterbore", "size": "M8", "extent": "through_all"}),
            json!({"hole_type": "clearance", "entry": "counterbore", "size": "M8",
                   "extent": "through_all"}),
        ),
        (
            json!({"hole_type": "countersink", "size": "M5", "depth": "12 mm"}),
            json!({"hole_type": "clearance", "entry": "countersink", "size": "M5",
                   "depth": "12 mm"}),
        ),
        (
            json!({"hole_type": "simple", "diameter": "5 mm", "depth": "12 mm",
                   "drill_point": "180 deg"}),
            json!({"diameter": "5 mm", "depth": "12 mm", "bottom": "flat"}),
        ),
    ] {
        assert_eq!(build(old.clone()), build(new), "{old}");
    }
    // Ancien lamage : volume attendu (Ø 9 et lamage Ø 15 × 8,5 de l'M8, débouchant).
    let mut s = session();
    block(&mut s);
    let removed = drill(
        &mut s,
        json!({"hole_type": "counterbore", "size": "M8", "extent": "through_all"}),
    );
    close(removed, cyl(7.5, 8.5) + cyl(4.5, 11.5), "old counterbore");
}

#[test]
fn combined_holes_are_deterministic() {
    let build = || {
        let mut s = session();
        block(&mut s);
        drill(
            &mut s,
            json!({"hole_type": "tapped", "entry": "countersink", "size": "M8",
                   "extent": "through_all", "representation": "modeled"}),
        );
        (
            format!("{:?}", out(&s, "Hole1", "bbox")),
            volume(&s, "Hole1").to_bits(),
        )
    };
    assert_eq!(build(), build());
}
