//! Lot J2 du doc 19 (vague 4 des testeurs) : une fonction qui ne change rien n'est jamais
//! annoncée comme réussie (PIE4-2). Coque plus épaisse que la pièce : refusée avec le
//! code `shell.too_thick` et l'épaisseur maximale estimée ; congés et chanfreins trop
//! grands : refusés aussi, jamais un corps inchangé.

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Fault, Value};
use poncelet_core::codes;
use serde_json::{Value as J, json};

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J, dry_run: bool) -> Result<ExecResult, Fault> {
    poncelet_core::registry()
        .execute(
            s,
            op,
            p,
            ExecOptions {
                dry_run,
                confirmed: true,
            },
        )
        .map_err(|e| e.fault())
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p, false).unwrap_or_else(|e| panic!("{op}: {e:?}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn fails(s: &mut Session, op: &str, p: J) -> Fault {
    let n = s.doc.len();
    // The preview (dry run) refuses it too: the dialog never shows « appliqué ».
    let preview = exec(s, op, p.clone(), true).expect_err("the preview should fail");
    let e = exec(s, op, p, false).expect_err("should fail");
    assert_eq!(preview.code, e.code);
    assert_eq!(s.doc.len(), n, "nothing created");
    e
}

fn volume(s: &Session, name: &str) -> f64 {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc
        .outputs(o.id)
        .and_then(|out| out.get("volume"))
        .and_then(Value::as_quantity)
        .map(|q| q.base_value())
        .unwrap_or_else(|| panic!("{name}.volume ({:?})", s.doc.state(o.id)))
}

/// Plate 80 × 50 × 12 named `Extrude1` (the testers' part).
fn plate(s: &mut Session) {
    run(s, "sketch.create", json!({"name": "Sketch1"}));
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": "Sketch1", "corner": [0, 0], "width": "80 mm", "height": "50 mm"}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "12 mm"}),
    );
}

fn num(f: &Fault, key: &str) -> f64 {
    f.params
        .get(key)
        .and_then(J::as_f64)
        .unwrap_or_else(|| panic!("{key} missing: {f:?}"))
}

#[test]
fn pie4_2_a_shell_thicker_than_the_plate_is_refused_with_its_maximum() {
    let mut s = session();
    plate(&mut s);
    let v0 = volume(&s, "Extrude1");
    // 21 mm on a 12 mm plate, top face open: the inner solid lies wholly above the
    // plate; the kernel's boolean leaves the plate unchanged.
    let e = fails(
        &mut s,
        "design.shell",
        json!({"faces": ["Extrude1/end"], "thickness": "21 mm"}),
    );
    assert_eq!(e.code, codes::SHELL_TOO_THICK, "{e:?}");
    assert_eq!(num(&e, "thickness_mm"), 21.0);
    let max = num(&e, "max_mm");
    assert!((11.0..12.0).contains(&max), "{max}");
    // Thicker than half the width (25 mm): refused by the kernel, explained the same way.
    let e30 = fails(
        &mut s,
        "design.shell",
        json!({"faces": ["Extrude1/end"], "thickness": "30 mm"}),
    );
    assert_eq!(e30.code, codes::SHELL_TOO_THICK, "{e30:?}");
    // Deterministic.
    let mut t = session();
    plate(&mut t);
    let again = fails(
        &mut t,
        "design.shell",
        json!({"faces": ["Extrude1/end"], "thickness": "21 mm"}),
    );
    assert_eq!(again.params, e.params);
    // The suggested maximum works and removes material.
    run(
        &mut s,
        "design.shell",
        json!({"faces": ["Extrude1/end"], "thickness": format!("{max} mm")}),
    );
    assert!(volume(&s, "Shell1") < v0 - 1.0);
}

#[test]
fn pie4_2_oversized_fillets_and_chamfers_never_succeed_unchanged() {
    let mut s = session();
    plate(&mut s);
    let v0 = volume(&s, "Extrude1");
    for (op, p) in [
        (
            "design.fillet",
            json!({"faces": ["Extrude1/end"], "radius": "30 mm"}),
        ),
        (
            "design.fillet",
            json!({"faces": ["Extrude1/end"], "radius": "13 mm"}),
        ),
        (
            "design.chamfer",
            json!({"faces": ["Extrude1/end"], "distance": "30 mm"}),
        ),
        (
            "design.chamfer",
            json!({"faces": ["Extrude1/end"], "distance": "13 mm"}),
        ),
    ] {
        match exec(&mut s, op, p.clone(), true) {
            Err(e) => assert_ne!(e.code, "generic", "{op} {p}: {e:?}"),
            Ok(r) => panic!("{op} {p} accepted: {}", r.result),
        }
    }
    // A fillet that fits changes the volume.
    run(
        &mut s,
        "design.fillet",
        json!({"faces": ["Extrude1/end"], "radius": "3 mm"}),
    );
    assert!(volume(&s, "Fillet1") < v0 - 1.0);
}
