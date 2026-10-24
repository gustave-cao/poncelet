//! Simple assemblies: insertion by reference, mates, solver, interference, threads,
//! reload and repair, save / load, STEP export.

use gustave_api::{ExecOptions, ExecResult, OpError, Session};
use gustave_document::{Document, Value};
use serde_json::{Value as J, json};
use std::path::{Path, PathBuf};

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

/// Runs an operation that may leave objects in error (reported in `errors`).
fn run_lenient(s: &mut Session, op: &str, p: J) -> J {
    exec(s, op, p.clone())
        .unwrap_or_else(|e| panic!("{op} {p}: {e}"))
        .result
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p.clone()).unwrap_or_else(|e| panic!("{op} {p}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn fails(s: &mut Session, op: &str, p: J) -> OpError {
    match exec(s, op, p) {
        Ok(r) => panic!("{op} should fail, got {}", r.result),
        Err(e) => e,
    }
}

/// Block `w × h × t` from the origin (body `Extrude1`, top face `Extrude1/end`).
fn block(s: &mut Session, w: f64, h: f64, t: f64) {
    run(s, "sketch.create", json!({"name": "B"}));
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": "B", "corner": [0, 0], "width": format!("{w} mm"), "height": format!("{h} mm")}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "B", "distance": format!("{t} mm")}),
    );
}

/// Cylinder of radius `r`, height `h`, axis Z (body `Extrude1`); returns its side face.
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
    let faces = run(s, "design.face.list", json!({}));
    faces["faces"]
        .as_array()
        .expect("faces")
        .iter()
        .map(|f| f["id"].as_str().expect("id").to_string())
        .find(|t| t.contains("side"))
        .expect("side face")
}

fn save(s: &Session, dir: &Path, name: &str) -> String {
    let path = dir.join(name);
    gustave_storage::save(&s.doc, &path).expect("save part");
    path.to_string_lossy().to_string()
}

/// Base 40 × 40 × 20 with a through hole Ø`d` at (`x`, 20).
fn base_part(dir: &Path, name: &str, d: f64, x: f64) -> String {
    let mut s = session("base");
    block(&mut s, 40.0, 40.0, 20.0);
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[x, 20]], "diameter": d, "extent": "through_all"}),
    );
    save(&s, dir, name)
}

/// Pin of radius `r` and length `h`.
fn pin_part(dir: &Path, name: &str, r: f64, h: f64) -> (String, String) {
    let mut s = session("pin");
    let side = shaft(&mut s, r, h);
    (save(&s, dir, name), side)
}

fn placement(s: &Session, occ: &str) -> poncelet_core::assembly::Pose {
    let o = s.doc.by_name(occ).expect("occurrence");
    poncelet_core::assembly::occurrence_pose(o).expect("pose")
}

fn status(s: &mut Session) -> J {
    run(s, "design.assembly.status", json!({}))
}

fn occ_status<'a>(st: &'a J, name: &str) -> &'a J {
    st["occurrences"]
        .as_array()
        .expect("occurrences")
        .iter()
        .find(|o| o["name"] == name)
        .unwrap_or_else(|| panic!("{name} not in {st}"))
}

fn near(a: kernel_api_point::P, b: [f64; 3]) -> bool {
    (a.x - b[0]).abs() < 1e-6 && (a.y - b[1]).abs() < 1e-6 && (a.z - b[2]).abs() < 1e-6
}

mod kernel_api_point {
    pub type P = poncelet_core::kernel_api::gustave_math::Point3;
}

/// Base + pin, coaxial on the hole axis, pin bottom flush with the base bottom.
fn pin_in_base(dir: &Path) -> (Session, String) {
    let base = base_part(dir, "base.gustave", 10.0, 20.0);
    let (pin, side) = pin_part(dir, "pin.gustave", 4.5, 30.0);
    let mut s = session("assembly");
    let r = run(&mut s, "design.occurrence.insert", json!({"path": base}));
    assert_eq!(r["occurrence"], "base1");
    assert_eq!(r["fixed"], true, "the first occurrence is fixed");
    let r = run(&mut s, "design.occurrence.insert", json!({"path": pin}));
    assert_eq!(r["occurrence"], "pin1");
    assert_eq!(r["fixed"], false);
    // Placed beside the base (no overlap at insertion).
    assert!(placement(&s, "pin1").origin.x > 40.0);
    let m = run(
        &mut s,
        "design.mate",
        json!({"mate": "coaxial",
               "first": {"occurrence": "base1", "datum": "Hole1.hole_axes[0]"},
               "second": {"occurrence": "pin1", "face": side}}),
    );
    assert_eq!(m["name"], "Mate1");
    assert!(
        m["moved"]
            .as_array()
            .expect("moved")
            .contains(&json!("pin1"))
    );
    let st = status(&mut s);
    let pin_st = occ_status(&st, "pin1");
    assert_eq!(pin_st["dof"], 2, "{st}");
    assert_eq!(
        (pin_st["rotations"].clone(), pin_st["translations"].clone()),
        (json!(1), json!(1))
    );
    // Lift the pin along its free axis, then sideways: the coaxial mate keeps only the
    // lift.
    let r = run(
        &mut s,
        "design.occurrence.move",
        json!({"occurrence": "pin1", "translate": [3, 0, 15]}),
    );
    assert_eq!(r["moved"], json!(["pin1"]));
    let o = placement(&s, "pin1").origin;
    assert!(near(o, [20.0, 20.0, 15.0]), "{o:?}");
    let m = run(
        &mut s,
        "design.mate",
        json!({"mate": "planar", "flip": true,
               "first": {"occurrence": "base1", "face": "Extrude1/start"},
               "second": {"occurrence": "pin1", "face": "Extrude1/start"}}),
    );
    assert_eq!(m["name"], "Mate2");
    (s, side)
}

#[test]
fn mates_place_a_pin_in_a_hole_and_report_the_remaining_dof() {
    let dir = tempfile::tempdir().expect("tmp");
    let (mut s, _) = pin_in_base(dir.path());
    let st = status(&mut s);
    let pin_st = occ_status(&st, "pin1");
    assert_eq!(pin_st["dof"], 1, "{st}");
    assert_eq!(pin_st["rotations"], 1);
    let axis = &pin_st["rotation_axes"][0];
    assert!(
        (axis[2].as_f64().expect("z").abs() - 1.0).abs() < 1e-9,
        "{axis}"
    );
    assert!(
        st["status"]
            .as_str()
            .expect("status")
            .starts_with("under-constrained")
    );
    assert!(
        st["problems"].as_array().expect("problems").is_empty(),
        "{st}"
    );
    // The pin axis is the hole axis, its bottom on the base bottom.
    let p = placement(&s, "pin1");
    let bottom = p.apply_point(poncelet_core::kernel_api::gustave_math::Point3::ORIGIN);
    assert!(near(bottom, [20.0, 20.0, 0.0]), "{bottom:?}");
    // No interference (0.5 mm radial clearance); each mate is satisfied.
    let itf = run(&mut s, "design.interference", json!({}));
    assert!(
        itf["interferences"].as_array().expect("list").is_empty(),
        "{itf}"
    );
    for m in ["Mate1", "Mate2"] {
        let o = s.doc.by_name(m).expect("mate");
        assert_eq!(
            s.doc
                .outputs(o.id)
                .and_then(|x| x.get("satisfied"))
                .cloned(),
            Some(Value::Bool(true))
        );
    }
    // Solving again changes nothing and adds nothing to the history.
    let undo = s.doc.undo_labels().len();
    let r = run(&mut s, "design.assembly.solve", json!({}));
    assert!(r["moved"].as_array().expect("moved").is_empty());
    assert_eq!(s.doc.undo_labels().len(), undo);
    // One operation = one undo step: undoing the planar mate removes it and puts the
    // pin back where the coaxial mate left it.
    let before = placement(&s, "pin1");
    s.doc.undo().expect("undo");
    s.doc.recompute(&s.features);
    assert!(s.doc.by_name("Mate2").is_none());
    assert_ne!(placement(&s, "pin1"), before);
    s.doc.redo().expect("redo");
    s.doc.recompute(&s.features);
    assert_eq!(placement(&s, "pin1"), before);
}

#[test]
fn solving_is_bit_identical_and_survives_save_and_reload() {
    let dir = tempfile::tempdir().expect("tmp");
    let (a, _) = pin_in_base(dir.path());
    let (b, _) = pin_in_base(dir.path());
    assert_eq!(
        placement(&a, "pin1"),
        placement(&b, "pin1"),
        "deterministic"
    );
    let pa = placement(&a, "pin1").to_json().to_string();
    for file in ["asm.gustave", "asm.gustaveproj"] {
        let path = dir.path().join(file);
        if file.ends_with("proj") {
            gustave_vcs::write_project(&a.doc, &path).expect("write project");
        } else {
            gustave_storage::save(&a.doc, &path).expect("save");
        }
        let doc = if file.ends_with("proj") {
            gustave_vcs::read_project(&path).expect("read project")
        } else {
            gustave_storage::load(&path).expect("load")
        };
        let mut s = poncelet_core::session(doc, "test");
        s.doc.recompute(&s.features);
        assert_eq!(placement(&s, "pin1").to_json().to_string(), pa, "{file}");
        let st = status(&mut s);
        assert_eq!(occ_status(&st, "pin1")["dof"], 1, "{file}");
        // The part files are not needed to reopen the assembly.
        let r = run(&mut s, "design.assembly.solve", json!({}));
        assert!(r["moved"].as_array().expect("moved").is_empty(), "{file}");
    }
}

#[test]
fn conflicting_mates_are_refused_and_redundant_ones_reported() {
    let dir = tempfile::tempdir().expect("tmp");
    let (mut s, side) = pin_in_base(dir.path());
    let n = s.doc.len();
    let e = fails(
        &mut s,
        "design.mate",
        json!({"mate": "planar", "flip": true, "offset": "5 mm",
               "first": {"occurrence": "base1", "face": "Extrude1/start"},
               "second": {"occurrence": "pin1", "face": "Extrude1/start"}}),
    );
    assert!(e.is(poncelet_core::codes::MATES_OVER_CONSTRAINED), "{e}");
    assert_eq!(s.doc.len(), n, "nothing created");
    // A second coaxial mate on the same axis is redundant (accepted, reported).
    let m = run(
        &mut s,
        "design.mate",
        json!({"mate": "coaxial",
               "first": {"occurrence": "base1", "face": "Hole1/rev[1:4]"},
               "second": {"occurrence": "pin1", "face": side}}),
    );
    assert!(
        !m["warnings"].as_array().expect("warnings").is_empty(),
        "{m}"
    );
    let st = status(&mut s);
    assert_eq!(st["status"], "over-constrained", "{st}");
    assert_eq!(st["status_code"], "over_constrained", "{st}");
    let check = run(&mut s, "design.check", json!({}));
    assert_eq!(check["ok"], false);
    assert!(!check["assembly"].as_array().expect("assembly").is_empty());
    // Wrong reference kinds are explained.
    let e = fails(
        &mut s,
        "design.mate",
        json!({"mate": "coaxial",
               "first": {"occurrence": "base1", "face": "Extrude1/end"},
               "second": {"occurrence": "pin1", "face": side}}),
    );
    assert!(e.to_string().contains("needs an axis"), "{e}");
}

#[test]
fn several_occurrences_of_a_part_and_interference_volumes() {
    let dir = tempfile::tempdir().expect("tmp");
    let base = base_part(dir.path(), "base.gustave", 10.0, 20.0);
    let mut s = session("assembly");
    run(&mut s, "design.occurrence.insert", json!({"path": base}));
    let r = run(
        &mut s,
        "design.occurrence.insert",
        json!({"path": base, "placement": {"origin": [30, 0, 0], "x": [1, 0, 0], "y": [0, 1, 0]}}),
    );
    assert_eq!(r["reused_component"], true);
    assert_eq!(r["occurrence"], "base2");
    let comps = s
        .doc
        .objects()
        .filter(|o| o.kind == poncelet_core::assembly::COMPONENT_KIND)
        .count();
    assert_eq!(comps, 1, "one component, two occurrences");
    // Overlap: x in [30, 40] × 40 × 20 = 8000 mm³ (the holes are outside it).
    let itf = run(&mut s, "design.interference", json!({}));
    let list = itf["interferences"].as_array().expect("list");
    assert_eq!(list.len(), 1, "{itf}");
    let v = list[0]["volume_mm3"].as_f64().expect("volume");
    assert!((v - 8000.0).abs() < 1.0, "{v}");
    assert!(
        (list[0]["depth_mm"].as_f64().expect("depth")
            - 2.0 * 8000.0 / (2.0 * (400.0 + 200.0 + 800.0)))
            .abs()
            < 0.01
    );
    // Side by side, touching: contact, not interference.
    run(
        &mut s,
        "design.occurrence.move",
        json!({"occurrence": "base2", "translate": [10, 0, 0]}),
    );
    let itf = run(&mut s, "design.interference", json!({}));
    assert!(
        itf["interferences"].as_array().expect("list").is_empty(),
        "{itf}"
    );
    // Hidden occurrences can be skipped; `hidden` works on occurrences.
    run(
        &mut s,
        "design.visibility.set",
        json!({"objects": ["base2"], "hidden": true}),
    );
    assert!(poncelet_core::is_hidden(
        s.doc.by_name("base2").expect("occ")
    ));
    // Deleting an occurrence deletes its mates.
    run(
        &mut s,
        "design.mate",
        json!({"mate": "planar", "first": {"occurrence": "base1", "face": "Extrude1/end"},
               "second": {"occurrence": "base2", "face": "Extrude1/start"}}),
    );
    let r = run(&mut s, "design.delete", json!({"feature": "base2"}));
    let deleted = r["deleted"].as_array().expect("deleted");
    assert!(deleted.contains(&json!("Mate1")), "{r}");
}

#[test]
fn reload_follows_the_part_and_lost_references_need_repair() {
    let dir = tempfile::tempdir().expect("tmp");
    let (mut s, _) = pin_in_base(dir.path());
    // The hole moves in the part: after a reload the pin follows it.
    base_part(dir.path(), "base.gustave", 10.0, 12.0);
    let r = run(&mut s, "design.component.reload", json!({}));
    assert_eq!(r["reloaded"], json!(["base"]), "{r}");
    assert!(
        r["moved"]
            .as_array()
            .expect("moved")
            .contains(&json!("pin1"))
    );
    let bottom =
        placement(&s, "pin1").apply_point(poncelet_core::kernel_api::gustave_math::Point3::ORIGIN);
    assert!(near(bottom, [12.0, 20.0, 0.0]), "{bottom:?}");
    let r = run(&mut s, "design.component.reload", json!({}));
    assert_eq!(r["unchanged"], json!(["base", "pin"]), "{r}");
    // The hole disappears; an axis is added instead: Mate1 needs repair.
    let mut p = session("base");
    block(&mut p, 40.0, 40.0, 20.0);
    run(
        &mut p,
        "design.axis",
        json!({"name": "Axe1", "method": "two_points", "points": [[30, 20, 0], [30, 20, 20]]}),
    );
    save(&p, dir.path(), "base.gustave");
    let r = run_lenient(&mut s, "design.component.reload", json!({}));
    assert_eq!(r["needs_repair"], json!(["Mate1"]), "{r}");
    let list = run_lenient(&mut s, "design.repair.list", json!({}));
    let mate = list["features"]
        .as_array()
        .expect("features")
        .iter()
        .find(|f| f["feature"] == "Mate1")
        .expect("Mate1 listed");
    assert_eq!(mate["state"], "needs repair");
    assert_eq!(mate["lost"][0]["key"], "entity1");
    assert_eq!(mate["lost"][0]["candidates"][0]["id"], "Axe1");
    let st = run_lenient(&mut s, "design.assembly.status", json!({}));
    assert!(!st["problems"].as_array().expect("problems").is_empty());
    let r = run_lenient(
        &mut s,
        "design.repair",
        json!({"feature": "Mate1", "key": "entity1", "reference": 0, "datum": "Axe1"}),
    );
    assert_eq!(r["state"], "ok", "{r}");
    let bottom =
        placement(&s, "pin1").apply_point(poncelet_core::kernel_api::gustave_math::Point3::ORIGIN);
    assert!(near(bottom, [30.0, 20.0, 0.0]), "{bottom:?}");
}

#[test]
fn a_pivot_turns_when_dragged_and_fixed_occurrences_do_not_move() {
    let dir = tempfile::tempdir().expect("tmp");
    let base = base_part(dir.path(), "base.gustave", 10.0, 20.0);
    let (pin, side) = pin_part(dir.path(), "pin.gustave", 4.5, 30.0);
    let mut s = session("assembly");
    run(&mut s, "design.occurrence.insert", json!({"path": base}));
    run(&mut s, "design.occurrence.insert", json!({"path": pin}));
    run(
        &mut s,
        "design.mate",
        json!({"mate": "pivot", "offset": "-10 mm",
               "first": {"occurrence": "base1", "datum": "Hole1.hole_axes[0]"},
               "second": {"occurrence": "pin1", "face": side}}),
    );
    let st = status(&mut s);
    assert_eq!(occ_status(&st, "pin1")["dof"], 1, "{st}");
    let p = placement(&s, "pin1");
    let grab_local = poncelet_core::kernel_api::gustave_math::Point3::new(4.5, 0.0, 15.0);
    let grab = p.apply_point(grab_local);
    // Pull the grabbed point a quarter turn around the hole axis (20, 20).
    let (dx, dy) = (grab.x - 20.0, grab.y - 20.0);
    let target = [20.0 - dy, 20.0 + dx, grab.z + 3.0];
    let r = run(
        &mut s,
        "design.occurrence.drag",
        json!({"occurrence": "pin1", "grab": [grab.x, grab.y, grab.z], "target": target}),
    );
    let at = &r["grabbed_at"];
    let (ax, ay, az) = (
        at[0].as_f64().expect("x"),
        at[1].as_f64().expect("y"),
        at[2].as_f64().expect("z"),
    );
    assert!(
        (ax - target[0]).abs() < 1e-5 && (ay - target[1]).abs() < 1e-5,
        "{r}"
    );
    assert!(
        (az - grab.z).abs() < 1e-6,
        "the pivot keeps its height: {r}"
    );
    let base_before = placement(&s, "base1");
    let e = fails(
        &mut s,
        "design.occurrence.drag",
        json!({"occurrence": "base1", "grab": [0, 0, 0], "target": [5, 5, 5]}),
    );
    assert!(e.to_string().contains("fixed"), "{e}");
    assert_eq!(placement(&s, "base1"), base_before);
    // Moving the fixed base drags the pin along (the mate is solved again).
    run(
        &mut s,
        "design.occurrence.move",
        json!({"occurrence": "base1", "translate": [0, 0, 100]}),
    );
    let z = placement(&s, "pin1").origin.z;
    assert!(z > 80.0, "{z}");
}

#[test]
fn coaxial_threads_are_paired_and_marked_in_interference() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut b = session("nut");
    block(&mut b, 20.0, 20.0, 10.0);
    run(
        &mut b,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[10, 10]], "hole_type": "tapped", "size": "M6", "extent": "through_all"}),
    );
    let nut = save(&b, dir.path(), "nut.gustave");
    let bolt = |name: &str, r: f64, d: &str| {
        let mut p = session("bolt");
        let side = shaft(&mut p, r, 25.0);
        run(
            &mut p,
            "design.thread",
            json!({"face": side, "designation": d}),
        );
        (save(&p, dir.path(), name), side)
    };
    let (m6, side6) = bolt("m6.gustave", 3.0, "M6x1-6g");
    let (m8, side8) = bolt("m8.gustave", 4.0, "M8x1.25-6g");
    let mut s = session("assembly");
    run(&mut s, "design.occurrence.insert", json!({"path": nut}));
    run(&mut s, "design.occurrence.insert", json!({"path": m6}));
    let m = run(
        &mut s,
        "design.mate",
        json!({"mate": "coaxial",
               "first": {"occurrence": "nut1", "datum": "Hole1.hole_axes[0]"},
               "second": {"occurrence": "m61", "face": side6}}),
    );
    assert_eq!(m["thread_pairing"]["verdict"], "ok", "{m}");
    assert_eq!(m["thread_pairing"]["internal"], "M6x1-6H");
    // Slide the bolt into the nut: the cosmetic threads overlap, as expected.
    run(
        &mut s,
        "design.mate",
        json!({"mate": "planar", "flip": true,
               "first": {"occurrence": "nut1", "face": "Extrude1/start"},
               "second": {"occurrence": "m61", "face": "Extrude1/start"}}),
    );
    let itf = run(&mut s, "design.interference", json!({}));
    let list = itf["interferences"].as_array().expect("list");
    assert_eq!(list.len(), 1, "{itf}");
    assert_eq!(list[0]["threaded"], true);
    // An M8 bolt in the M6 tapped hole: refused pairing, reported as a problem.
    run(&mut s, "design.occurrence.insert", json!({"path": m8}));
    let m = run(
        &mut s,
        "design.mate",
        json!({"mate": "coaxial",
               "first": {"occurrence": "nut1", "face": "Hole1/rev[1:4]"},
               "second": {"occurrence": "m81", "face": side8}}),
    );
    assert_eq!(m["thread_pairing"]["verdict"], "error", "{m}");
    let st = status(&mut s);
    assert!(
        st["problems"]
            .as_array()
            .expect("problems")
            .iter()
            .any(|p| p.as_str().is_some_and(|t| t.contains("thread pairing"))),
        "{st}"
    );
}

#[test]
fn the_assembly_exports_to_step_with_every_occurrence() {
    let dir = tempfile::tempdir().expect("tmp");
    let (mut s, _) = pin_in_base(dir.path());
    let out: PathBuf = dir.path().join("asm.step");
    let r = run(
        &mut s,
        "design.export",
        json!({"path": out.to_string_lossy()}),
    );
    assert_eq!(
        r["bodies"],
        json!(["base1/Extrude1", "pin1/Extrude1"]),
        "{r}"
    );
    let text = std::fs::read_to_string(&out).expect("step written");
    assert!(text.contains("NEXT_ASSEMBLY_USAGE_OCCURRENCE"));
    assert_eq!(text.matches("MANIFOLD_SOLID_BREP").count(), 2);
    // Insert / mate / move previews write nothing and change nothing.
    let before = s.doc.clone();
    let (res, after) = poncelet_core::registry()
        .preview(
            &mut s,
            "design.occurrence.move",
            json!({"occurrence": "pin1", "rotate": {"axis": [0, 0, 1], "angle": 30}}),
        )
        .expect("preview");
    assert!(res.errors.is_empty());
    assert!(s.doc == before);
    assert!(after != before, "the preview shows the turned pin");
}
