//! Lot L2 du doc 19 (ADR-0033) : vissage en assemblage — liaison hélicoïdale, « visser
//! dans ce trou » depuis les perçages, visserie normalisée de Cuvier, répétition sur tous
//! les trous d'un perçage, empilement vis + rondelles + écrou, interférence vis /
//! taraudage ignorée, nomenclature.

use gustave_api::{ExecOptions, ExecResult, OpError, Session};
use gustave_document::{Document, Fault, Value};
use poncelet_core::codes;
use serde_json::{Value as J, json};
use std::path::Path;

fn session(title: &str) -> Session {
    poncelet_core::session(Document::new(title), "test")
}

fn exec(s: &mut Session, op: &str, p: J) -> Result<ExecResult, OpError> {
    poncelet_core::registry().execute(
        s,
        op,
        p,
        ExecOptions {
            confirmed: true,
            ..ExecOptions::default()
        },
    )
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p.clone()).unwrap_or_else(|e| panic!("{op} {p}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn refused(s: &mut Session, op: &str, p: J) -> Fault {
    match exec(s, op, p.clone()) {
        Ok(r) => panic!("{op} {p} should be refused, got {}", r.result),
        Err(OpError::Failed(f)) => f,
        Err(e) => panic!("{op} {p}: unexpected {e:?}"),
    }
}

/// Block 40 × 40 × `t` from the origin (top face `Extrude1/end`) with one hole feature
/// `hole` (extra properties) at x = 10 and x = 30, y = 20.
fn plate(dir: &Path, name: &str, t: f64, hole: J) -> String {
    let mut s = session(name);
    run(&mut s, "sketch.create", json!({"name": "B"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "B", "corner": [0, 0], "width": "40 mm", "height": "40 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "B", "distance": format!("{t} mm")}),
    );
    let mut p = json!({"face": "Extrude1/end", "positions": [[10, 20], [30, 20]]});
    for (k, v) in hole.as_object().expect("hole props") {
        p[k] = v.clone();
    }
    run(&mut s, "design.hole", p);
    let path = dir.join(format!("{name}.gustave"));
    gustave_storage::save(&s.doc, &path).expect("save part");
    path.to_string_lossy().to_string()
}

/// Base 20 mm thick with two blind M6 tapped holes (15 mm), cover 12 mm thick on top
/// with two counterbored M6 clearance holes, both fixed.
fn base_and_cover(dir: &Path) -> Session {
    let base = plate(
        dir,
        "base",
        20.0,
        json!({"hole_type": "tapped", "size": "M6", "depth": "15 mm"}),
    );
    let cover = plate(
        dir,
        "cover",
        12.0,
        json!({"hole_type": "clearance", "size": "M6", "entry": "counterbore",
               "extent": "through_all"}),
    );
    let mut s = session("assembly");
    run(&mut s, "design.occurrence.insert", json!({"path": base}));
    run(
        &mut s,
        "design.occurrence.insert",
        json!({"path": cover, "fixed": true, "placement": {"origin": [0, 0, 20], "x": [1, 0, 0], "y": [0, 1, 0]}}),
    );
    s
}

fn count(s: &Session, kind: &str) -> usize {
    s.doc.objects().filter(|o| o.kind == kind).count()
}

fn placements(s: &Session) -> Vec<(String, J)> {
    s.doc
        .objects()
        .filter(|o| o.kind == "design.occurrence")
        .map(|o| match o.props.get("placement") {
            Some(Value::Json(j)) => (o.name.clone(), j.clone()),
            _ => (o.name.clone(), J::Null),
        })
        .collect()
}

#[test]
fn hole_publishes_what_screwing_needs() {
    let mut s = session("part");
    run(&mut s, "sketch.create", json!({"name": "B"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "B", "corner": [0, 0], "width": "40 mm", "height": "40 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "B", "distance": "12 mm"}),
    );
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[10, 20]], "hole_type": "clearance",
               "size": "M6", "entry": "counterbore", "extent": "through_all"}),
    );
    let o = s.doc.by_name("Hole1").expect("hole");
    let Some(Value::Json(info)) = s.doc.outputs(o.id).and_then(|out| out.get("hole_info")) else {
        panic!("no hole_info");
    };
    assert_eq!(info["entry"], "counterbore");
    assert_eq!(info["nature"], "clearance");
    assert_eq!(info["size"], "M6");
    assert_eq!(info["open"], true);
    assert!(
        info["entry_depth"].as_f64().expect("entry depth") > 5.0,
        "{info}"
    );
    let exit = info["exits"][0].as_f64().expect("exit");
    assert!((exit - 12.0).abs() < 1e-6, "{info}");
}

#[test]
fn screw_into_every_tapped_hole_through_the_cover() {
    let dir = tempfile::tempdir().expect("dir");
    let mut s = base_and_cover(dir.path());
    let objects_before = s.doc.objects().count();
    // Proposition seule : rien n'est créé.
    let plan = run(
        &mut s,
        "design.fasten.plan",
        json!({"occurrence": "cover1", "hole": "Hole1"}),
    );
    assert_eq!(plan["proposed_size"], "M6", "{plan}");
    assert_eq!(s.doc.objects().count(), objects_before);
    let screws = plan["screws"].as_array().expect("screws");
    assert_eq!(screws.len(), 2, "{plan}");
    assert_eq!(screws[0]["into"], "base1 · Hole1 n°1", "{plan}");
    assert_eq!(screws[0]["seat"], "cover1 · Hole1 n°1", "{plan}");
    let length = plan["proposed_length_mm"].as_f64().expect("length");
    // Prise d'au moins 1 × d, sans toucher le fond du trou borgne.
    let grip = screws[0]["grip_mm"].as_f64().expect("grip");
    let room = screws[0]["room_mm"].as_f64().expect("room");
    assert!(length >= grip + 6.0 && length <= room, "{plan}");
    assert!(
        plan["warnings"].as_array().expect("warnings").is_empty(),
        "{plan}"
    );

    // Visser : tous les trous du perçage, une seule opération.
    let r = run(
        &mut s,
        "design.fasten",
        json!({"occurrence": "cover1", "hole": "Hole1"}),
    );
    let names: Vec<String> = r["screws"]
        .as_array()
        .expect("screws")
        .iter()
        .map(|v| v.as_str().expect("name").to_string())
        .collect();
    assert_eq!(names.len(), 2, "{r}");
    // Un seul composant de vis (partagé), deux occurrences, deux liaisons chacune.
    assert_eq!(count(&s, "design.component"), 3);
    assert_eq!(count(&s, "design.mate"), 4);
    let st = run(&mut s, "design.assembly.status", json!({}));
    assert_eq!(st["status_code"], "fully_constrained", "{st}");
    let helical: Vec<&J> = st["mates"]
        .as_array()
        .expect("mates")
        .iter()
        .filter(|m| m["mate"] == "screw")
        .collect();
    assert_eq!(helical.len(), 2, "{st}");
    for m in &helical {
        assert_eq!(m["state"], "ok", "{m}");
        assert_eq!(m["thread_pairing"]["verdict"], "ok", "{m}");
    }
    let mate = s
        .doc
        .objects()
        .find(|o| {
            o.kind == "design.mate"
                && matches!(o.props.get("mate"), Some(Value::Text(t)) if t == "screw")
        })
        .expect("screw mate");
    assert_eq!(
        s.doc.outputs(mate.id).and_then(|o| o.get("pitch_mm")),
        Some(&Value::Real(1.0)),
        "pitch read from the threads"
    );
    // La vis est sous la tête dans le lamage : axe sur le trou, appui au fond du lamage.
    let screw = s.doc.by_name(&names[0]).expect("screw");
    let pose = poncelet_core::assembly::occurrence_pose(screw).expect("pose");
    assert!((pose.origin.x - 10.0).abs() < 1e-9 && (pose.origin.y - 20.0).abs() < 1e-9);
    assert!(pose.origin.z > 20.0 && pose.origin.z < 32.0, "{pose:?}");
    assert!((pose.z().z - 1.0).abs() < 1e-12, "head up: {pose:?}");

    // Interférence : la vis dans son taraudage ne compte pas.
    let inter = run(&mut s, "design.interference", json!({}));
    for i in inter["interferences"].as_array().expect("list") {
        assert_eq!(i["threaded"], true, "{i}");
        assert!(i["a"] == "base1" || i["b"] == "base1", "{i}");
    }

    // Nomenclature : désignation normalisée et quantité.
    let bom = run(&mut s, "design.assembly.bom", json!({}));
    let lines = bom["lines"].as_array().expect("lines");
    assert_eq!(lines.len(), 3, "{bom}");
    let screw_line = &lines[2];
    assert_eq!(screw_line["kind"], "standard");
    assert_eq!(screw_line["quantity"], 2);
    assert_eq!(screw_line["family"], "iso4762");
    let designation = screw_line["designation"].as_str().expect("designation");
    assert!(
        designation.contains("M6x") && designation.contains("ISO 4762"),
        "{designation}"
    );
    assert_eq!(bom["total"], 4);

    // Une seule étape d'annulation.
    s.doc.undo().expect("undo");
    assert_eq!(s.doc.objects().count(), objects_before);
}

#[test]
fn fastening_is_deterministic_bit_for_bit() {
    let dir = tempfile::tempdir().expect("dir");
    let mut a = base_and_cover(dir.path());
    let mut b = base_and_cover(dir.path());
    for s in [&mut a, &mut b] {
        run(
            s,
            "design.fasten",
            json!({"occurrence": "base1", "hole": "Hole1", "index": 2, "washer": true}),
        );
    }
    assert_eq!(placements(&a), placements(&b));
    // Le solveur n'a rien à faire : les poses calculées satisfont déjà les liaisons.
    let r = run(&mut a, "design.assembly.solve", json!({}));
    assert!(r["moved"].as_array().expect("moved").is_empty(), "{r}");
}

#[test]
fn length_checks_are_coded_warnings() {
    let dir = tempfile::tempdir().expect("dir");
    let mut s = base_and_cover(dir.path());
    let long = run(
        &mut s,
        "design.fasten.plan",
        json!({"occurrence": "cover1", "hole": "Hole1", "index": 1, "length": "30 mm"}),
    );
    let codes_of = |p: &J| -> Vec<String> {
        p["warnings"]
            .as_array()
            .expect("warnings")
            .iter()
            .map(|w| w["code"].as_str().expect("code").to_string())
            .collect()
    };
    assert_eq!(codes_of(&long), [codes::SCREW_TOO_LONG], "{long}");
    let short = run(
        &mut s,
        "design.fasten.plan",
        json!({"occurrence": "cover1", "hole": "Hole1", "index": 1, "length": 8}),
    );
    assert_eq!(codes_of(&short), [codes::SCREW_TOO_SHORT], "{short}");
    let w = &short["warnings"][0];
    assert_eq!(w["params"]["min_mm"], 6.0);
    // Un écrou sur un trou taraudé : refusé en avertissement, la vis est posée quand même.
    let nut = run(
        &mut s,
        "design.fasten",
        json!({"occurrence": "cover1", "hole": "Hole1", "index": 1, "nut": true}),
    );
    assert_eq!(codes_of(&nut["plan"]), [codes::NUT_NEEDS_THROUGH], "{nut}");
    assert_eq!(count(&s, "design.component"), 3, "no nut component");
    // Trou inconnu : code stable, perçages disponibles.
    let f = refused(
        &mut s,
        "design.fasten",
        json!({"occurrence": "cover1", "hole": "Hole9"}),
    );
    assert_eq!(f.code, codes::FASTEN_NO_HOLE, "{f:?}");
    assert_eq!(f.params["available"][0]["hole"], "Hole1");
    assert_eq!(f.params["available"][0]["count"], 2);
    // Taille inconnue de la table.
    let f = refused(
        &mut s,
        "design.fasten",
        json!({"occurrence": "cover1", "hole": "Hole1", "size": "M7"}),
    );
    assert_eq!(f.code, codes::FASTENER_UNKNOWN, "{f:?}");
}

#[test]
fn bolt_with_washers_and_nut_through_two_plates() {
    let dir = tempfile::tempdir().expect("dir");
    let through = json!({"hole_type": "clearance", "size": "M6", "extent": "through_all"});
    let top = plate(dir.path(), "top", 10.0, through.clone());
    let bottom = plate(dir.path(), "bottom", 10.0, through);
    let mut s = session("bolted");
    run(&mut s, "design.occurrence.insert", json!({"path": bottom}));
    run(
        &mut s,
        "design.occurrence.insert",
        json!({"path": top, "fixed": true, "placement": {"origin": [0, 0, 10], "x": [1, 0, 0], "y": [0, 1, 0]}}),
    );
    let r = run(
        &mut s,
        "design.fasten",
        json!({"occurrence": "top1", "hole": "Hole1", "index": 1, "screw": "iso4017",
               "washer": true, "nut": true}),
    );
    let plan = &r["plan"];
    assert!(plan["warnings"].as_array().expect("w").is_empty(), "{plan}");
    assert_eq!(plan["screws"][0]["nut"], true, "{plan}");
    // Plaques 20 mm + deux rondelles 1,6 + écrou 5,2 + un pas : 30 mm.
    assert_eq!(plan["length_mm"], 30.0, "{plan}");
    let st = run(&mut s, "design.assembly.status", json!({}));
    assert!(
        st["problems"].as_array().expect("problems").is_empty(),
        "{st}"
    );
    let nut_mates = st["mates"]
        .as_array()
        .expect("mates")
        .iter()
        .filter(|m| m["mate"] == "screw")
        .count();
    assert_eq!(nut_mates, 1, "the nut is screwed on the screw: {st}");
    let bom = run(&mut s, "design.assembly.bom", json!({}));
    let families: Vec<(String, u64)> = bom["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .filter(|l| l["kind"] == "standard")
        .map(|l| {
            (
                l["family"].as_str().expect("family").to_string(),
                l["quantity"].as_u64().expect("qty"),
            )
        })
        .collect();
    assert_eq!(
        families,
        [
            ("iso4017".to_string(), 1),
            ("iso4032".to_string(), 1),
            ("iso7089".to_string(), 2)
        ]
    );
    // L'écrou est de l'autre côté, contre la rondelle sous la plaque du bas.
    let nut = s
        .doc
        .objects()
        .find(|o| o.kind == "design.occurrence" && o.name.starts_with("ISO4032"))
        .expect("nut");
    let pose = poncelet_core::assembly::occurrence_pose(nut).expect("pose");
    assert!((pose.origin.z + 1.6).abs() < 1e-9, "{pose:?}");
    let inter = run(&mut s, "design.interference", json!({}));
    let real: Vec<&J> = inter["interferences"]
        .as_array()
        .expect("list")
        .iter()
        .filter(|i| i["threaded"] != true)
        .collect();
    assert!(real.is_empty(), "{inter}");
}

#[test]
fn screw_mate_reads_its_pitch_and_standard_parts_insert_alone() {
    let dir = tempfile::tempdir().expect("dir");
    let base = plate(
        dir.path(),
        "base",
        20.0,
        json!({"hole_type": "tapped", "size": "M8", "depth": "16 mm"}),
    );
    let mut s = session("asm");
    run(&mut s, "design.occurrence.insert", json!({"path": base}));
    let r = run(
        &mut s,
        "design.fastener.insert",
        json!({"family": "iso4762", "size": "M8", "length": 25}),
    );
    assert_eq!(r["component"], "ISO4762_M8x25");
    let screw = r["occurrence"].as_str().expect("occurrence").to_string();
    // Le même article réutilise son composant.
    let again = run(
        &mut s,
        "design.fastener.insert",
        json!({"family": "iso4762", "size": "M8", "length": "25 mm"}),
    );
    assert_eq!(again["component"], "ISO4762_M8x25");
    assert_eq!(count(&s, "design.component"), 2);
    let m = run(
        &mut s,
        "design.mate",
        json!({"mate": "helicoidale", "first": {"occurrence": "base1", "datum": "Hole1.hole_axes[0]"},
               "second": {"occurrence": screw, "datum": "Fastener.axis"}}),
    );
    assert_eq!(m["mate"], "screw");
    assert_eq!(m["thread_pairing"]["verdict"], "ok", "{m}");
    let o = s
        .doc
        .by_name(m["name"].as_str().expect("name"))
        .expect("mate");
    assert_eq!(
        s.doc.outputs(o.id).and_then(|out| out.get("pitch_mm")),
        Some(&Value::Real(1.25))
    );
    let st = run(&mut s, "design.assembly.status", json!({}));
    let occ = st["occurrences"]
        .as_array()
        .expect("occ")
        .iter()
        .find(|x| x["name"] == screw)
        .expect("screw");
    assert_eq!(occ["dof"], 1, "screwing in is left: {st}");
    // Liaison hélicoïdale sans filetage ni pas : code stable.
    let r2 = run(
        &mut s,
        "design.fastener.insert",
        json!({"family": "iso7089", "size": "M8"}),
    );
    let washer = r2["occurrence"].as_str().expect("washer").to_string();
    let r3 = run(
        &mut s,
        "design.fastener.insert",
        json!({"family": "iso7089", "size": "M8"}),
    );
    let washer2 = r3["occurrence"].as_str().expect("washer").to_string();
    let res = exec(
        &mut s,
        "design.mate",
        json!({"mate": "screw", "first": {"occurrence": washer2, "datum": "Fastener.axis"},
               "second": {"occurrence": washer, "datum": "Fastener.axis"}}),
    );
    match res {
        Err(OpError::Failed(f)) => assert_eq!(f.code, codes::SCREW_PITCH_MISSING, "{f:?}"),
        other => panic!("expected a refusal, got {other:?}"),
    }
    // Relire les pièces ne touche pas la visserie (pas de fichier).
    let rl = run(&mut s, "design.component.reload", json!({}));
    assert!(rl["errors"].as_array().expect("errors").is_empty(), "{rl}");
}
