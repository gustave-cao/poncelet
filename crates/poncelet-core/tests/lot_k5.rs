//! Lot K5 (ADR-0030) : instantanés d'état et leur analyse. Écriture puis relecture d'un
//! instantané, rejeu déterministe, défauts injectés détectés par l'analyse (historique
//! incohérent, rejeu qui diffère de la capture, échec non reproduit), échec reproduit,
//! absence du dossier personnel, du nom d'utilisateur et des adresses dans le fichier.

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Change, Document, Fault};
use poncelet_core::snapshot::analyse::{Severity, analyse, codes};
use poncelet_core::snapshot::privacy::Privacy;
use poncelet_core::snapshot::{
    AppInfo, CaptureInput, Failure, Snapshot, SnapshotContext, TraceEvent,
};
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

fn run(s: &mut Session, op: &str, p: J) {
    let res = exec(s, op, p).unwrap_or_else(|e| panic!("{op}: {e:?}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
}

/// Plate 80 × 50 × 12 (`Extrude1`), three undo steps.
fn plate() -> Session {
    let mut s = session();
    run(&mut s, "sketch.create", json!({"name": "Sketch1"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Sketch1", "corner": [0, 0], "width": "80 mm", "height": "50 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "12 mm"}),
    );
    s
}

fn app() -> AppInfo {
    AppInfo::current("poncelet", env!("CARGO_PKG_VERSION"))
}

fn alice() -> Privacy {
    Privacy {
        home: Some("/home/alice".into()),
        user: Some("alice".into()),
    }
}

/// Snapshot of `s` with a failed shell (21 mm on a 12 mm plate).
fn failed_shell_snapshot(s: &mut Session) -> Snapshot {
    let params = json!({"faces": ["Extrude1/end"], "thickness": "21 mm"});
    let fault = exec(s, "design.shell", params.clone()).expect_err("too thick");
    let features = poncelet_core::features();
    Snapshot::capture(
        app(),
        &s.doc,
        &features,
        CaptureInput {
            reason: "auto".into(),
            context: SnapshotContext {
                document: Some("/home/alice/Projets/plaque.gustave".into()),
                mode: Some("part".into()),
                dialog: Some("design.shell".into()),
                ..SnapshotContext::default()
            },
            failure: Some(Failure {
                op: "design.shell".into(),
                params,
                phase: "apply".into(),
                fault: Some(fault.clone()),
            }),
            trace: vec![
                TraceEvent::now("op").with_op("design.extrude", Some(json!({"distance": "12 mm"}))),
                TraceEvent::now("op_failed")
                    .with_op("design.shell", None)
                    .with_fault(&fault),
            ],
            ..CaptureInput::default()
        },
    )
}

#[test]
fn a_snapshot_is_written_and_read_back_identically() {
    let mut s = plate();
    let snap = failed_shell_snapshot(&mut s);
    assert_eq!(snap.history.undo.len(), 3, "three undo steps");
    assert_eq!(snap.expected.bodies.len(), 1);
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("instantane.json");
    snap.write(&path, &Privacy::default()).expect("write");
    let back = Snapshot::read(&path).expect("read");
    assert_eq!(
        back, snap,
        "lossless round trip (no personal data to clean)"
    );
    // Le document relu est identique, objet pour objet (flottants exacts).
    assert_eq!(
        back.document.document().expect("doc"),
        snap.document.document().expect("doc")
    );
    // Autre format : refusé avec une raison.
    assert!(Snapshot::from_json(r#"{"format": "autre", "version": 1}"#).is_err());
    assert!(
        Snapshot::from_json(
            &snap
                .to_json(&Privacy::default())
                .expect("json")
                .replace("\"version\": 1,", "\"version\": 99,")
        )
        .is_err()
    );
}

#[test]
fn the_replay_is_deterministic_and_reproduces_the_failure() {
    let mut s = plate();
    let snap = failed_shell_snapshot(&mut s);
    let text = snap.to_json(&Privacy::default()).expect("json");
    let snap = Snapshot::from_json(&text).expect("read");
    let report = analyse(&snap);
    assert_eq!(report.count(Severity::Anomaly), 0, "{}", report.text());
    assert!(report.has(codes::FAILURE_REPRODUCED), "{}", report.text());
    let t = report.text();
    assert!(t.contains("reconstruction déterministe"), "{t}");
    assert!(t.contains("historique cohérent"), "{t}");
    assert!(t.contains("shell.too_thick"), "{t}");
    assert_eq!(report.exit_code(), 0);
    // Deux analyses : même empreinte.
    assert_eq!(analyse(&snap).replay, report.replay);
    assert_eq!(
        report.replay, snap.expected,
        "replay = what the app computed"
    );
}

#[test]
fn injected_defects_are_detected() {
    let mut s = plate();
    let snap = failed_shell_snapshot(&mut s);

    // Historique incohérent : l'objet créé par la dernière étape n'est pas celui du
    // document (sa distance a changé depuis, sans étape d'annulation).
    let mut broken = snap.clone();
    let rec = broken.history.undo.last_mut().expect("a step");
    let inserted = rec
        .changes
        .iter_mut()
        .find_map(|c| match c {
            Change::InsertObject { object, .. } => Some(object),
            _ => None,
        })
        .expect("the extrusion inserts its feature");
    inserted.props.insert(
        "distance".into(),
        gustave_document::Value::Expr("13 mm".into()),
    );
    let r = analyse(&broken);
    assert!(r.has(codes::HISTORY_INCONSISTENT), "{}", r.text());
    assert_eq!(r.exit_code(), 1);

    // Rejeu qui diffère de ce que l'application avait calculé (même version).
    let mut tampered = snap.clone();
    let body = tampered
        .expected
        .bodies
        .values_mut()
        .next()
        .expect("a body");
    body.mesh = "0000000000000000".into();
    let r = analyse(&tampered);
    assert!(r.has(codes::REBUILD_DIFFERS), "{}", r.text());
    assert_eq!(r.exit_code(), 1);

    // Échec qui ne se reproduit pas (l'épaisseur enregistrée passe).
    let mut gone = snap.clone();
    if let Some(f) = gone.failure.as_mut() {
        f.params = json!({"faces": ["Extrude1/end"], "thickness": "2 mm"});
    }
    let r = analyse(&gone);
    assert!(r.has(codes::FAILURE_NOT_REPRODUCED), "{}", r.text());

    // Erreur d'objet notée à la capture et absente au rejeu.
    let mut vanished = snap.clone();
    vanished.errors.push(poncelet_core::snapshot::ObjectFault {
        name: "Extrude1".into(),
        kind: "design.extrude".into(),
        state: "error".into(),
        fault: Fault::new("feature.example", "injected"),
    });
    let r = analyse(&vanished);
    assert!(r.has(codes::ERROR_VANISHED), "{}", r.text());

    // Document invalide : deux objets de même nom.
    let mut dup = snap.clone();
    let first = dup.document.objects[0].clone();
    let mut copy = first.clone();
    copy.id = gustave_document::ObjectId::new();
    dup.document.objects.push(copy);
    let r = analyse(&dup);
    assert!(r.has(codes::DOCUMENT_INVALID), "{}", r.text());
}

#[test]
fn the_snapshot_holds_no_home_folder_user_name_nor_address() {
    let mut s = plate();
    // Un chemin personnel et une adresse glissés dans le document lui-même.
    run(
        &mut s,
        "core.parameter.set",
        json!({"name": "note", "value": "1 mm"}),
    );
    let mut snap = failed_shell_snapshot(&mut s);
    snap.audit.push(json!({
        "op": "design.export",
        "params": {"path": "/home/alice/Bureau/piece.stl"},
        "outcome": "écrit par alice (alice@exemple.org)"
    }));
    snap.preferences
        .insert("last_dir".into(), "/home/alice/Documents".into());
    let text = snap.to_json(&alice()).expect("json");
    assert!(!text.contains("/home/alice"), "{text}");
    assert!(!text.to_lowercase().contains("alice"), "{text}");
    assert!(!text.contains("exemple.org"), "{text}");
    assert!(text.contains("~/Projets/plaque.gustave"), "{text}");
    assert!(text.contains("~/Bureau/piece.stl"));
    let back = Snapshot::from_json(&text).expect("read");
    assert!(back.privacy.replacements >= 4, "{:?}", back.privacy);
    // L'analyse le signale et ne compte pas un nom nettoyé comme une anomalie.
    let r = analyse(&back);
    assert!(r.text().contains("Confidentialité"), "{}", r.text());
}
