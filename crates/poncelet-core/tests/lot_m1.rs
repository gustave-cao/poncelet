//! Lot M1 du doc 19 : constructeur de plans complet (ADR-0034). Plans tangents à une
//! face cylindrique ou conique et à un arc ou un cercle d'esquisse, par trois points
//! (points d'esquisse, sommets), par une arête et un point, médian entre deux faces,
//! perpendiculaire à une courbe, à un angle d'une face autour d'une arête ; chacun suit
//! ses références, passe « à réparer » quand elles disparaissent, s'enregistre, s'annule
//! et se redéfinit en place.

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

fn fails(s: &mut Session, op: &str, p: J) -> Fault {
    let n = s.doc.len();
    let e = exec(s, op, p).expect_err("should fail");
    assert_eq!(s.doc.len(), n, "nothing created");
    e
}

fn json_out(s: &Session, name: &str, key: &str) -> J {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    match s.doc.outputs(o.id).and_then(|out| out.get(key)) {
        Some(Value::Json(j)) => j.clone(),
        other => panic!("{name}.{key}: {other:?} ({:?})", s.doc.state(o.id)),
    }
}

fn v3(j: &J) -> [f64; 3] {
    [0, 1, 2].map(|i| j[i].as_f64().expect("number"))
}

/// Origin and normal of a plane.
fn plane(s: &Session, name: &str) -> ([f64; 3], [f64; 3]) {
    (
        v3(&json_out(s, name, "origin")),
        v3(&json_out(s, name, "normal")),
    )
}

fn near3(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
}

/// Signed distance of `p` to the plane `name`.
fn dist(s: &Session, name: &str, p: [f64; 3]) -> f64 {
    let (o, n) = plane(s, name);
    (0..3).map(|i| (p[i] - o[i]) * n[i]).sum()
}

fn param(s: &mut Session, name: &str, value: &str) {
    run(
        s,
        "core.parameter.set",
        json!({"name": name, "value": value, "unit": "mm"}),
    );
}

fn state(s: &Session, name: &str) -> ObjectState {
    s.doc.state(s.doc.by_name(name).expect("object").id)
}

/// Faces of the latest body.
fn faces(s: &mut Session) -> Vec<String> {
    let r = run(s, "design.face.list", json!({}));
    r["faces"]
        .as_array()
        .expect("faces")
        .iter()
        .map(|f| f["id"].as_str().expect("id").to_string())
        .collect()
}

fn side_face(s: &mut Session) -> String {
    faces(s)
        .into_iter()
        .find(|f| f.contains("side"))
        .expect("side face")
}

/// Block 60 × 40 × `h` (`h` = 20 mm) named `Extrude1`.
fn block(s: &mut Session) {
    param(s, "h", "20 mm");
    run(s, "sketch.create", json!({"name": "Sketch1"}));
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": "Sketch1", "corner": [0, 0], "width": "60 mm", "height": "40 mm"}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "h"}),
    );
}

/// Cylinder of radius `r` (parameter) about Z, 20 mm high, with an optional draft.
fn cylinder(s: &mut Session, draft: Option<&str>) {
    param(s, "r", "10 mm");
    run(s, "sketch.create", json!({"name": "Disc"}));
    let c = run(
        s,
        "sketch.add_circle",
        json!({"sketch": "Disc", "center": [0, 0], "radius": 10}),
    );
    run(
        s,
        "sketch.dimension",
        json!({"sketch": "Disc", "kind": "radius", "entities": [c["entity"]], "value": "r"}),
    );
    let mut p = json!({"profile": "Disc", "distance": 20});
    if let Some(d) = draft {
        p["draft"] = json!(d);
    }
    run(s, "design.extrude", p);
}

#[test]
fn tangent_to_a_cylinder_by_angle_or_point_follows_the_radius() {
    let mut s = session();
    cylinder(&mut s, None);
    let side = side_face(&mut s);
    // Angle 0 : le long de l'axe x du repère canonique transverse (ici X).
    run(
        &mut s,
        "design.plane",
        json!({"method": "tangent", "face": side, "angle": "0 deg"}),
    );
    let (o, n) = plane(&s, "Plane1");
    assert!(near3(n, [1.0, 0.0, 0.0], 1e-6), "{n:?}");
    assert!((o[0] - 10.0).abs() < 1e-6, "{o:?}");
    run(
        &mut s,
        "design.plane",
        json!({"method": "tangent", "face": side, "angle": 90}),
    );
    let (o, n) = plane(&s, "Plane2");
    assert!(near3(n, [0.0, 1.0, 0.0], 1e-6), "{n:?}");
    assert!((o[1] - 10.0).abs() < 1e-6, "{o:?}");
    // Par un point de référence (point de construction) : la génératrice qui le regarde.
    run(&mut s, "design.point", json!({"x": 0, "y": -50, "z": 5}));
    run(
        &mut s,
        "design.plane",
        json!({"method": "tangent", "face": side, "point": "Point1"}),
    );
    let (_, n) = plane(&s, "Plane3");
    assert!(near3(n, [0.0, -1.0, 0.0], 1e-6), "{n:?}");
    assert!(dist(&s, "Plane3", [0.0, -10.0, 3.0]).abs() < 1e-6);
    // Le plan suit le rayon.
    param(&mut s, "r", "15 mm");
    assert!(dist(&s, "Plane3", [0.0, -15.0, 3.0]).abs() < 1e-6);
    assert!(dist(&s, "Plane1", [15.0, 0.0, 0.0]).abs() < 1e-6);
    // Face plane : code stable.
    let e = fails(
        &mut s,
        "design.plane",
        json!({"method": "tangent", "face": "Extrude1/end"}),
    );
    assert_eq!(e.code, "plane.invalid_reference", "{e:?}");
    assert_eq!(e.params["reason"], "not_round_face");
    // Point sur l'axe : pas de direction.
    run(&mut s, "design.point", json!({"x": 0, "y": 0, "z": 50}));
    let e = fails(
        &mut s,
        "design.plane",
        json!({"method": "tangent", "face": side, "point": "Point2"}),
    );
    assert_eq!(e.params["reason"], "on_axis", "{e:?}");
}

#[test]
fn tangent_to_a_cone_lies_along_a_generator() {
    let mut s = session();
    cylinder(&mut s, Some("10 deg"));
    let side = side_face(&mut s);
    run(
        &mut s,
        "design.plane",
        json!({"method": "tangent", "face": side, "angle": 0}),
    );
    let (_, n) = plane(&s, "Plane1");
    let t = 10f64.to_radians();
    // Normale inclinée de la dépouille, la génératrice entière dans le plan.
    assert!(near3(n, [t.cos(), 0.0, t.sin()], 2e-3), "{n:?}");
    assert!(dist(&s, "Plane1", [10.0, 0.0, 0.0]).abs() < 1e-3);
    // Le cône facetté de la dépouille décale les côtés du polygone, pas ses sommets :
    // quelques millièmes de millimètre d'écart en haut.
    let top = 10.0 - 20.0 * t.tan();
    assert!(dist(&s, "Plane1", [top, 0.0, 20.0]).abs() < 1e-2);
}

#[test]
fn tangent_to_a_sketch_arc_or_circle() {
    let mut s = session();
    run(&mut s, "sketch.create", json!({"name": "S"}));
    let c = run(
        &mut s,
        "sketch.add_circle",
        json!({"sketch": "S", "center": [20, 0], "radius": 5}),
    );
    let circle = c["entity"].as_u64().expect("entity");
    let a = run(
        &mut s,
        "sketch.add_arc",
        json!({"sketch": "S", "center": [0, 30], "start": [10, 30], "end": [0, 40]}),
    );
    let arc = a["entity"].as_u64().expect("entity");
    let p = run(
        &mut s,
        "sketch.add_point",
        json!({"sketch": "S", "x": 20, "y": -30}),
    );
    let pt = p["entity"].as_u64().expect("entity");
    run(
        &mut s,
        "design.plane",
        json!({"method": "tangent", "sketch": "S", "curve": format!("E{circle}"), "angle": "90 deg"}),
    );
    let (o, n) = plane(&s, "Plane1");
    assert!(
        near3(n, [0.0, 1.0, 0.0], 1e-9) && (o[1] - 5.0).abs() < 1e-9,
        "{o:?} {n:?}"
    );
    // Point d'esquisse de référence : la tangente qui le regarde, et qui le suit.
    run(
        &mut s,
        "design.plane",
        json!({"method": "tangent", "curve": format!("S/E{circle}"), "point": format!("S/P{pt}")}),
    );
    let (_, n) = plane(&s, "Plane2");
    assert!(near3(n, [0.0, -1.0, 0.0], 1e-9), "{n:?}");
    // Arc sans référence : au milieu de l'arc (45°).
    run(
        &mut s,
        "design.plane",
        json!({"method": "tangent", "sketch": "S", "curve": arc}),
    );
    let (_, n) = plane(&s, "Plane3");
    let h = std::f64::consts::FRAC_1_SQRT_2;
    assert!(near3(n, [h, h, 0.0], 1e-9), "{n:?}");
    assert!(dist(&s, "Plane3", [10.0 * h, 30.0 + 10.0 * h, 7.0]).abs() < 1e-9);
    // Une ligne n'a pas de tangente « ronde ».
    let l = run(
        &mut s,
        "sketch.add_line",
        json!({"sketch": "S", "start": [0, 0], "end": [5, 0]}),
    );
    let e = fails(
        &mut s,
        "design.plane",
        json!({"method": "tangent", "sketch": "S", "curve": l["entity"]}),
    );
    assert_eq!(e.params["reason"], "not_round_curve", "{e:?}");
    // La courbe supprimée : « à réparer ».
    // Le plan passe en erreur : l'opération le signale sans échouer.
    let res = exec(
        &mut s,
        "sketch.delete",
        json!({"sketch": "S", "entities": [arc]}),
    )
    .expect("delete");
    assert_eq!(res.errors.len(), 1, "{:?}", res.errors);
    let ObjectState::Error(f) = state(&s, "Plane3") else {
        panic!("{:?}", state(&s, "Plane3"))
    };
    assert_eq!(f.code, "feature.needs_repair", "{f:?}");
    assert_eq!(f.params["key"], "curve");
}

#[test]
fn three_points_take_sketch_points_and_vertices_and_follow_them() {
    let mut s = session();
    block(&mut s);
    run(&mut s, "sketch.create", json!({"name": "Pts"}));
    let p = run(
        &mut s,
        "sketch.add_point",
        json!({"sketch": "Pts", "x": 0, "y": 40}),
    );
    let pt = p["entity"].as_u64().expect("entity");
    run(
        &mut s,
        "design.plane",
        json!({"method": "three_points", "points": [
            {"vertex": "Extrude1/end & Extrude1/side[2:2] & Extrude1/side[2:11]"},
            "Extrude1/end & Extrude1/side[2:2] & Extrude1/side[2:5]",
            format!("Pts/P{pt}"),
        ]}),
    );
    // Sommets (0,0,20) et (60,0,20), point d'esquisse (0,40,0) : plan incliné.
    assert!(dist(&s, "Plane1", [0.0, 40.0, 0.0]).abs() < 1e-9);
    assert!(dist(&s, "Plane1", [60.0, 0.0, 20.0]).abs() < 1e-9);
    param(&mut s, "h", "30 mm");
    assert!(dist(&s, "Plane1", [60.0, 0.0, 30.0]).abs() < 1e-9);
    assert!(dist(&s, "Plane1", [0.0, 40.0, 0.0]).abs() < 1e-9);
    // La redéfinition rend les mêmes paramètres.
    let params = poncelet_core::plane_params(&s.doc, "Plane1").expect("params");
    assert_eq!(params["points"][2], json!(format!("Pts/P{pt}")));
    assert_eq!(
        params["points"][0]["vertex"],
        "Extrude1/end & Extrude1/side[2:2] & Extrude1/side[2:11]"
    );
    let e = fails(
        &mut s,
        "design.plane",
        json!({"method": "three_points", "points": [[0, 0, 0], [1, 0, 0], [2, 0, 0]]}),
    );
    assert_eq!(e.params["reason"], "aligned", "{e:?}");
}

#[test]
fn edge_and_point_and_angle_about_an_edge() {
    let mut s = session();
    block(&mut s);
    let edge = "Extrude1/end & Extrude1/side[2:2]";
    run(
        &mut s,
        "design.plane",
        json!({"method": "edge_point", "edge": edge, "point": [0, 40, 0]}),
    );
    // Arête du haut, à y = 0 : plan par (·, 0, 20) et (0, 40, 0).
    assert!(dist(&s, "Plane1", [30.0, 0.0, 20.0]).abs() < 1e-9);
    assert!(dist(&s, "Plane1", [0.0, 40.0, 0.0]).abs() < 1e-9);
    param(&mut s, "h", "10 mm");
    assert!(dist(&s, "Plane1", [30.0, 0.0, 10.0]).abs() < 1e-9);
    let e = fails(
        &mut s,
        "design.plane",
        json!({"method": "edge_point", "edge": edge, "point": [5, 0, 10]}),
    );
    assert_eq!(e.params["reason"], "on_line", "{e:?}");
    // Axe de base et point.
    run(
        &mut s,
        "design.plane",
        json!({"method": "edge_point", "axis": "Z", "point": [10, 10, 0]}),
    );
    let (_, n) = plane(&s, "Plane2");
    let h = std::f64::consts::FRAC_1_SQRT_2;
    assert!(near3(n.map(f64::abs), [h, h, 0.0], 1e-9), "{n:?}");
    // À 90° de la face du dessus autour de son arête : le plan de la face avant.
    run(
        &mut s,
        "design.plane",
        json!({"method": "angle", "face": "Extrude1/end", "edge": edge, "angle": "90 deg"}),
    );
    let (_, n) = plane(&s, "Plane3");
    assert!(near3(n.map(f64::abs), [0.0, 1.0, 0.0], 1e-9), "{n:?}");
    assert!(dist(&s, "Plane3", [10.0, 0.0, 3.0]).abs() < 1e-9);
    run(
        &mut s,
        "design.plane",
        json!({"method": "angle", "face": "Extrude1/end", "edge": edge, "angle": "30 deg"}),
    );
    let (_, n) = plane(&s, "Plane4");
    assert!(
        (n[2].abs() - 30f64.to_radians().cos()).abs() < 1e-9,
        "{n:?}"
    );
    assert!(dist(&s, "Plane4", [10.0, 0.0, 10.0]).abs() < 1e-9);
}

#[test]
fn midplane_between_faces_and_planes() {
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.plane",
        json!({"method": "midplane", "face": "Extrude1/start", "face2": "Extrude1/end"}),
    );
    let (o, n) = plane(&s, "Plane1");
    assert!(near3(n.map(f64::abs), [0.0, 0.0, 1.0], 1e-12) && (o[2] - 10.0).abs() < 1e-9);
    param(&mut s, "h", "30 mm");
    assert!((plane(&s, "Plane1").0[2] - 15.0).abs() < 1e-9);
    // La seconde face se répare comme la première (`design.repair`, clé `face2`).
    let list = run(&mut s, "design.repair.list", json!({"feature": "Plane1"}));
    assert!(list.to_string().contains("face2"), "{list}");
    run(
        &mut s,
        "design.repair",
        json!({"feature": "Plane1", "key": "face2", "reference": 0, "face": "Extrude1/side[2:2]"}),
    );
    let (o, n) = plane(&s, "Plane1");
    let h = std::f64::consts::FRAC_1_SQRT_2;
    assert!(
        near3(n.map(f64::abs), [0.0, h, h], 1e-12) && o[1].abs() < 1e-9,
        "{o:?} {n:?}"
    );
    run(&mut s, "core.history.undo", json!({}));
    // Deux faces de même sens (dessus et plan à 50) : à mi-hauteur aussi.
    run(
        &mut s,
        "design.plane",
        json!({"base": "XY", "distance": 50}),
    );
    run(
        &mut s,
        "design.plane",
        json!({"method": "midplane", "face": "Extrude1/end", "base2": "Plane2"}),
    );
    assert!((plane(&s, "Plane3").0[2] - 40.0).abs() < 1e-9);
    // Plans sécants : le bissecteur.
    run(
        &mut s,
        "design.plane",
        json!({"method": "midplane", "base": "XY", "base2": "XZ"}),
    );
    let (_, n) = plane(&s, "Plane4");
    let h = std::f64::consts::FRAC_1_SQRT_2;
    assert!(near3(n.map(f64::abs), [0.0, h, h], 1e-12), "{n:?}");
    let e = fails(
        &mut s,
        "design.plane",
        json!({"method": "midplane", "face": "Extrude1/end"}),
    );
    assert_eq!(e.code, "object.missing_property", "{e:?}");
}

#[test]
fn normal_to_a_curve_at_a_point_or_ratio() {
    let mut s = session();
    block(&mut s);
    run(&mut s, "sketch.create", json!({"name": "Path"}));
    let l = run(
        &mut s,
        "sketch.add_line",
        json!({"sketch": "Path", "start": [0, 0], "end": [10, 10]}),
    );
    run(
        &mut s,
        "design.plane",
        json!({"method": "normal_to_curve", "sketch": "Path", "curve": l["entity"], "ratio": 0.5}),
    );
    let (o, n) = plane(&s, "Plane1");
    let h = std::f64::consts::FRAC_1_SQRT_2;
    assert!(near3(n, [h, h, 0.0], 1e-12), "{n:?}");
    assert!(dist(&s, "Plane1", [5.0, 5.0, 0.0]).abs() < 1e-9, "{o:?}");
    // Arête du bloc, au point le plus proche d'un point donné.
    run(
        &mut s,
        "design.plane",
        json!({"method": "normal_to_curve", "edge": "Extrude1/end & Extrude1/side[2:2]", "point": [42, -3, 7]}),
    );
    let (o, n) = plane(&s, "Plane2");
    assert!(near3(n.map(f64::abs), [1.0, 0.0, 0.0], 1e-12), "{n:?}");
    assert!((o[0].abs() - 42.0).abs() < 1e-9 || dist(&s, "Plane2", [42.0, 0.0, 20.0]).abs() < 1e-9);
    let e = fails(
        &mut s,
        "design.plane",
        json!({"method": "normal_to_curve", "sketch": "Path", "curve": l["entity"], "ratio": 2}),
    );
    assert_eq!(e.params["reason"], "ratio", "{e:?}");
}

#[test]
fn a_plane_is_redefined_in_place_saved_and_undone() {
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "design.plane",
        json!({"base": "XY", "distance": 50}),
    );
    run(&mut s, "sketch.create", json!({"name": "Boss"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Boss", "corner": [100, 0], "width": "5 mm", "height": "5 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Boss", "plane": "Plane1", "distance": 5}),
    );
    let id = s.doc.by_name("Plane1").expect("plane").id;
    let depth = s.doc.undo_depth();
    // Redéfini en plan médian du bloc : même objet, l'esquisse et l'extrusion suivent.
    run(
        &mut s,
        "design.plane",
        json!({"replace": "Plane1", "method": "midplane", "face": "Extrude1/start", "face2": "Extrude1/end"}),
    );
    assert_eq!(s.doc.by_name("Plane1").expect("plane").id, id);
    assert_eq!(s.doc.undo_depth(), depth + 1, "one undo step");
    assert!((plane(&s, "Plane1").0[2] - 10.0).abs() < 1e-9);
    assert!(
        s.doc
            .by_name("Plane1")
            .expect("p")
            .props
            .get("distance")
            .is_none()
    );
    let bbox = json_out(&s, "Extrude2", "bbox");
    assert!(
        (bbox["min"][2].as_f64().expect("z") - 10.0).abs() < 1e-9,
        "{bbox}"
    );
    assert!(
        (bbox["max"][2].as_f64().expect("z") - 15.0).abs() < 1e-9,
        "{bbox}"
    );
    // Pré-remplissage puis redéfinition à l'identique : rien ne change.
    let mut params = poncelet_core::plane_params(&s.doc, "Plane1").expect("params");
    assert_eq!(params["face2"], "Extrude1/end");
    params["replace"] = json!("Plane1");
    let before = s.doc.by_name("Plane1").expect("p").props.clone();
    run(&mut s, "design.plane", params);
    assert_eq!(s.doc.by_name("Plane1").expect("p").props, before);
    assert_eq!(s.doc.undo_depth(), depth + 1, "no empty undo step");
    // Enregistré puis relu : même géométrie.
    let dir = std::env::temp_dir().join(format!("poncelet-lot-m1-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("plans.gustave");
    gustave_storage::save(&s.doc, &path).expect("save");
    let doc = gustave_storage::load(&path).expect("load");
    let mut t = poncelet_core::session(doc, "test");
    t.doc.recompute(&t.features);
    assert_eq!(plane(&t, "Plane1"), plane(&s, "Plane1"));
    let _ = std::fs::remove_dir_all(&dir);
    // Annuler : de nouveau à 50 mm au-dessus de XY.
    run(&mut s, "core.history.undo", json!({}));
    assert!((plane(&s, "Plane1").0[2] - 50.0).abs() < 1e-9);
    // Le corps construit sur le plan ne peut pas le définir.
    let e = fails(
        &mut s,
        "design.plane",
        json!({"replace": "Plane1", "face": "Extrude2/end", "body": "Extrude2"}),
    );
    assert!(e.message.contains("built on this plane"), "{e:?}");
}
