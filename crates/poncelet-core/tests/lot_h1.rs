//! Revue doc 19, lot H1 (avant la 0.1 alpha : esquisse et environnement) : impact réel
//! d'une suppression dans une esquisse en cours d'édition, nom d'un import, erreurs
//! codées des imports et des insertions.

use gustave_api::{ExecOptions, OpError, Session};
use gustave_document::{Document, ObjectState};
use serde_json::{Value as J, json};

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J) -> Result<J, OpError> {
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
        .map(|r| r.result)
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    exec(s, op, p.clone()).unwrap_or_else(|e| panic!("{op} {p}: {e}"))
}

/// Sketch `Profil` (60 × 40 rectangle) extruded into `Plaque`; returns the id of the
/// first line of the rectangle.
fn plate(s: &mut Session) -> u64 {
    run(s, "sketch.create", json!({"name": "Profil"}));
    let r = run(
        s,
        "sketch.draw",
        json!({"sketch": "Profil", "shape": {"rectangle": {"corner": [0, 0], "opposite": [60, 40]}}}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "Profil", "distance": "10 mm", "name": "Plaque"}),
    );
    r["entities"][0].as_u64().expect("line")
}

/// R-1503 : pendant l'édition de l'esquisse, l'aval est différé (R-115) ; supprimer une
/// ligne du contour doit quand même annoncer ce qui arrive à « Plaque » (pas
/// « 0 à réparer »), et la suppression réelle doit laisser une pièce sans erreur.
#[test]
fn r1503_impact_of_a_deletion_in_a_sketch_being_edited_is_real() {
    let mut s = session();
    let line = plate(&mut s);
    let profil = s.doc.by_name("Profil").expect("sketch").id;
    s.doc.defer_dependants(Some(profil));
    let impact = run(
        &mut s,
        "design.remove.impact",
        json!({"sketch": "Profil", "entities": [line]}),
    );
    let plaque = impact["rebuild"]["impacts"]
        .as_array()
        .expect("impacts")
        .iter()
        .find(|i| i["name"] == "Plaque")
        .unwrap_or_else(|| panic!("Plaque not in the impact: {impact}"));
    assert_ne!(plaque["outcome"], "rebuilt", "{impact}");
    // Rien n'a changé, le report tient toujours.
    assert_eq!(s.doc.deferred_root(), Some(profil));
    let r = run(
        &mut s,
        "design.remove",
        json!({"sketch": "Profil", "entities": [line]}),
    );
    assert_eq!(s.doc.deferred_root(), Some(profil));
    let same: Vec<_> = r["impacts"]
        .as_array()
        .expect("impacts")
        .iter()
        .map(|i| (i["name"].clone(), i["outcome"].clone()))
        .collect();
    assert!(
        same.iter()
            .any(|(n, o)| n == "Plaque" && *o == plaque["outcome"]),
        "{r}"
    );
    // « Terminer l'esquisse » : plus rien en erreur.
    s.doc.defer_dependants(None);
    s.doc.recompute(&s.features);
    let errors: Vec<String> = s
        .doc
        .objects()
        .filter(|o| !o.suppressed && matches!(s.doc.state(o.id), ObjectState::Error(_)))
        .map(|o| o.name.clone())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

/// R-1501 : un import d'un seul solide sans nom donné prend le nom du fichier, quel que
/// soit le format (un STEP prenait le nom de son produit, suffixé : « Extrusion12 »).
#[test]
fn r1501_single_solid_import_is_named_after_the_file() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut s = session();
    plate(&mut s);
    let path = dir.path().join("plaque.step");
    run(&mut s, "design.export", json!({"path": path}));
    // Le document a déjà un objet du nom du produit exporté (« Plaque »).
    let r = run(&mut s, "design.import", json!({"path": path}));
    assert_eq!(r["bodies"][0]["name"], "plaque", "{r}");
    assert_eq!(r["bodies"][0]["product"], "Plaque", "{r}");
    let r = run(&mut s, "design.import", json!({"path": path}));
    assert_eq!(r["bodies"][0]["name"], "plaque2", "{r}");
    // Un nom donné l'emporte.
    let r = run(
        &mut s,
        "design.import",
        json!({"path": path, "name": "Support"}),
    );
    assert_eq!(r["bodies"][0]["name"], "Support", "{r}");
}

fn code_of(e: &OpError) -> (String, std::collections::BTreeMap<String, J>) {
    match e {
        OpError::Failed(f) => (f.code.clone(), f.params.clone()),
        other => panic!("coded failure expected: {other:?}"),
    }
}

/// R-1505 : fichiers illisibles ou non pris en charge : un code par cause (ADR-0021),
/// au lieu d'un échec générique.
#[test]
fn r1505_unreadable_files_get_their_own_codes() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut s = session();
    let write = |name: &str, bytes: &[u8]| {
        let p = dir.path().join(name);
        std::fs::write(&p, bytes).expect("write");
        p
    };
    // STL et STEP corrompus.
    let stl = write(
        "casse.stl",
        b"solid x\nfacet normal 0 0 1\nouter loop\nvertex 0 0",
    );
    let (code, p) =
        code_of(&exec(&mut s, "design.import", json!({"path": stl})).expect_err("refused"));
    assert_eq!(code, "import.unreadable", "{p:?}");
    assert_eq!(p["format"], "stl");
    assert_eq!(p["reason"], "invalid", "{p:?}");
    let step = write("casse.step", b"ISO-10303-21;HEADER;garbage");
    let (code, p) =
        code_of(&exec(&mut s, "design.import", json!({"path": step})).expect_err("refused"));
    assert_eq!(code, "import.unreadable", "{p:?}");
    assert_eq!(p["format"], "step");
    // Absent, format inconnu.
    let absent = dir.path().join("absent.stl");
    let (code, p) =
        code_of(&exec(&mut s, "design.import", json!({"path": absent})).expect_err("refused"));
    assert_eq!(code, "import.unreadable");
    assert_eq!(p["reason"], "missing");
    let igs = write("x.igs", b"x");
    let (code, p) =
        code_of(&exec(&mut s, "design.import", json!({"path": igs})).expect_err("refused"));
    assert_eq!(code, "import.unknown_format");
    assert_eq!(p["format"], "igs");

    // Insertion : faux document, assemblage.
    let faux = write("faux.gustave", b"pas un document");
    let mut a = session();
    let insert = |s: &mut Session, path: &std::path::Path| {
        exec(s, "design.occurrence.insert", json!({"path": path}))
    };
    let (code, _) = code_of(&insert(&mut a, &faux).expect_err("refused"));
    assert_eq!(code, "assembly.part_unreadable");
    let mut part = session();
    plate(&mut part);
    let part_path = dir.path().join("plaque.gustave");
    gustave_storage::save(&part.doc, &part_path).expect("save part");
    insert(&mut a, &part_path).expect("insert a part");
    let asm_path = dir.path().join("asm.gustave");
    gustave_storage::save(&a.doc, &asm_path).expect("save assembly");
    let mut b = session();
    let (code, p) = code_of(&insert(&mut b, &asm_path).expect_err("refused"));
    assert_eq!(code, "assembly.subassembly");
    assert!(
        p["path"]
            .as_str()
            .is_some_and(|t| t.ends_with("asm.gustave"))
    );
}

/// R-1506 : dans un assemblage, un fichier STL (ou STEP) s'insère comme composant et
/// compte dans les interférences ; `design.import` y est refusé avec un code qui renvoie
/// vers l'insertion.
#[test]
fn r1506_exchange_files_are_inserted_as_components() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut part = session();
    plate(&mut part);
    let part_path = dir.path().join("plaque.gustave");
    gustave_storage::save(&part.doc, &part_path).expect("save part");
    let stl = dir.path().join("cale.stl");
    run(&mut part, "design.export", json!({"path": stl}));

    let mut a = session();
    run(
        &mut a,
        "design.occurrence.insert",
        json!({"path": part_path}),
    );
    // Import refusé : code propre, pas de fonction hors composants.
    let e = exec(&mut a, "design.import", json!({"path": stl})).expect_err("refused");
    assert_eq!(code_of(&e).0, "import.in_assembly");
    // Insertion du STL, posé à cheval sur la plaque : un composant, une interférence.
    let r = run(
        &mut a,
        "design.occurrence.insert",
        json!({"path": stl, "placement": {"origin": [30, 0, 0], "x": [1, 0, 0], "y": [0, 1, 0]}}),
    );
    assert!(r.is_object(), "{r}");
    let comps: Vec<String> = a
        .doc
        .objects()
        .filter(|o| o.kind == poncelet_core::assembly::COMPONENT_KIND)
        .map(|o| o.name.clone())
        .collect();
    assert_eq!(comps, ["plaque", "cale"], "{comps:?}");
    assert!(
        !a.doc.objects().any(|o| o.kind == "design.import"),
        "no feature outside the components"
    );
    let itf = run(&mut a, "design.interference", json!({}));
    let list = itf["interferences"].as_array().expect("list");
    assert_eq!(list.len(), 1, "{itf}");
    // Un STL illisible garde son code d'import.
    let bad = dir.path().join("casse.stl");
    std::fs::write(&bad, b"solid x\nfacet normal 0 0 1\nouter loop\nvertex 0 0").expect("write");
    let e = exec(&mut a, "design.occurrence.insert", json!({"path": bad})).expect_err("refused");
    assert_eq!(code_of(&e).0, "import.unreadable");
}
