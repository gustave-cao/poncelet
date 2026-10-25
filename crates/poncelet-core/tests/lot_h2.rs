//! Revue doc 19, lot H (avant la 0.1 alpha), sous-partie H2 : perçage et filetage
//! (rapport FIL du testeur, R-1551 et suivantes).

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Fault};
use poncelet_core::threads::{
    CustomInput, Hand, PairingVerdict, Thread, ThreadKind, custom_spec, mating_thread, pairing,
};
use serde_json::{Value as J, json};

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
    exec(s, op, p).expect_err("should fail").fault()
}

/// Block 40 × 40 × 20 (`Extrude1`).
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

fn side(spec: &poncelet_core::threads::ThreadSpec, internal: bool) -> Thread {
    let kind = if internal {
        ThreadKind::Internal
    } else {
        ThreadKind::External
    };
    Thread::from_spec(spec, kind, "", Hand::Right, 1).expect("thread")
}

fn from_mating(m: &poncelet_core::threads::MatingThread) -> Thread {
    let spec = custom_spec(&CustomInput {
        major_mm: m.major_mm,
        pitch_mm: m.pitch_mm,
        tpi: m.tpi,
        flank_angle_deg: Some(m.flank_angle_deg),
        depth_mm: m.depth_mm,
        limits: Some(m.limits),
        ..CustomInput::default()
    })
    .expect("mating spec");
    side(&spec, m.internal)
}

// R-1553 (FIL-3) — Un écart nul n'est pas une interférence ; l'arrondi des cotes reprises
// ne mange pas le jeu.

#[test]
fn zero_gap_is_a_contact_not_an_interference() {
    // Femelle personnalisée Ø12 × 1,1 à 55°, sans limites : diamètres du profil de base
    // (diamètre moyen 11,2076… non arrondi au dix-millième).
    let female = side(
        &custom_spec(&CustomInput {
            major_mm: 12.0,
            pitch_mm: Some(1.1),
            flank_angle_deg: Some(55.0),
            ..CustomInput::default()
        })
        .expect("female"),
        true,
    );
    // Mâle repris à jeu nul : contact, avertissement « sans jeu », jamais d'interférence.
    let m = mating_thread(&female, 0.0).expect("male");
    let v = pairing(&from_mating(&m), &female);
    assert_eq!(
        (v.verdict, v.code),
        (PairingVerdict::Warning, "no_clearance"),
        "{v:?}"
    );
    // Jeu demandé : trouvé exactement, malgré l'arrondi des limites.
    for c in [0.01, 0.05, 0.1] {
        let m = mating_thread(&female, c).expect("male");
        let v = pairing(&from_mating(&m), &female);
        assert_eq!(
            (v.verdict, v.code),
            (PairingVerdict::Ok, "dimensions_ok"),
            "{v:?}"
        );
        let gap: f64 = v.params["gap_mm"]
            .as_str()
            .expect("gap")
            .parse()
            .expect("num");
        assert!(gap >= c - 1e-9, "{c}: {v:?}");
    }
    // Une vraie interpénétration reste une interférence.
    let big = side(
        &custom_spec(&CustomInput {
            major_mm: 12.01,
            pitch_mm: Some(1.1),
            flank_angle_deg: Some(55.0),
            ..CustomInput::default()
        })
        .expect("big"),
        false,
    );
    assert_eq!(pairing(&big, &female).code, "clearance");
}

#[allow(dead_code)]
fn unused(s: &mut Session) -> Fault {
    block(s);
    fails(s, "design.thread", json!({}))
}
