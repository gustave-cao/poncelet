//! Lot L1 du doc 19 : éléments enregistrés (bibliothèque de corps réutilisables,
//! ADR-0032, doc 21). Un corps s'enregistre comme élément (paquet `.cuvpkg` dans un
//! dossier de bibliothèque), avec en option une partie à enlever et des repères
//! d'accroche ; il se réinsère sur une face ou un plan d'une autre pièce, se fusionne
//! (« Fusion automatique » par défaut) en une seule étape d'annulation, se reconstruit à
//! l'identique sans la bibliothèque, et se met à jour depuis elle sur demande.

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Fault, Value};
use serde_json::{Value as J, json};
use std::path::Path;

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

fn text(s: &Session, name: &str, key: &str) -> String {
    match out(s, name, key) {
        Value::Text(t) => t,
        other => panic!("{name}.{key}: {other:?}"),
    }
}

fn bbox(s: &Session, name: &str) -> ([f64; 3], [f64; 3]) {
    let Value::Json(j) = out(s, name, "bbox") else {
        panic!("bbox")
    };
    let v = |k: &str| -> [f64; 3] {
        let a = j[k].as_array().expect("array");
        [0, 1, 2].map(|i| a[i].as_f64().expect("number"))
    };
    (v("min"), v("max"))
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0)
}

fn body_names(s: &Session) -> Vec<String> {
    poncelet_core::bodies(&s.doc)
        .into_iter()
        .map(|b| b.name)
        .collect()
}

/// Box `w × d × h` named `name`, on XY at `corner`, moved by `z0` along Z (new body).
fn boxed(s: &mut Session, name: &str, corner: [f64; 2], w: f64, d: f64, z0: f64, h: f64) {
    let sk = format!("{name}_sk");
    run(
        s,
        "design.sketch.create",
        json!({"name": sk, "plane": "XY"}),
    );
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": sk, "corner": corner, "width": format!("{w} mm"), "height": format!("{d} mm")}),
    );
    run(
        s,
        "design.extrude",
        json!({"name": name, "profile": sk, "distance": h, "plane_offset": z0, "operation": "new"}),
    );
}

/// Source part: a clip 10 × 10 × 8 on XY and its clearance slot 14 × 14 × 3 just below.
fn clip_part() -> Session {
    let mut s = session();
    boxed(&mut s, "Clip", [0.0, 0.0], 10.0, 10.0, 0.0, 8.0);
    boxed(&mut s, "Slot", [-2.0, -2.0], 14.0, 14.0, -3.0, 3.0);
    assert_eq!(body_names(&s), ["Clip", "Slot"]);
    s
}

/// Host part: a plate 60 × 40 × 20 on XY (`Plate`, top face `Plate/end`).
fn plate() -> Session {
    let mut s = session();
    boxed(&mut s, "Plate", [0.0, 0.0], 60.0, 40.0, 0.0, 20.0);
    s
}

fn save_clip(dir: &Path, removal: bool) -> String {
    let mut src = clip_part();
    let mut p = json!({"body": "Clip", "name": "Clip élastique 12", "dir": dir,
                       "description": "Clip de façade", "keywords": ["attache", "clip"]});
    if removal {
        p["remove_body"] = json!("Slot");
    }
    let r = run(&mut src, "design.element.save", p);
    r["path"].as_str().expect("path").to_string()
}

const PLATE: f64 = 60.0 * 40.0 * 20.0;
const CLIP: f64 = 10.0 * 10.0 * 8.0;
const SLOT: f64 = 14.0 * 14.0 * 3.0;

#[test]
fn l1_save_writes_a_cuvpkg_package_and_the_library_lists_it() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = save_clip(dir.path(), true);
    let pkg = Path::new(&path);
    assert_eq!(
        pkg.file_name().and_then(|n| n.to_str()),
        Some("clip-elastique-12.cuvpkg")
    );
    for f in [
        "cuvpkg.toml",
        "geometry/model.gustave",
        "thumbnails/iso.png",
    ] {
        assert!(pkg.join(f).is_file(), "{f} missing");
    }
    // Manifeste au modèle de `cuvpkg` : id local, sorte « part », licence privée,
    // hashes BLAKE3 des fichiers.
    let manifest: toml::Value =
        toml::from_str(&std::fs::read_to_string(pkg.join("cuvpkg.toml")).expect("read"))
            .expect("toml");
    assert_eq!(
        manifest["package"]["id"].as_str(),
        Some("local/elements/clip-elastique-12")
    );
    assert_eq!(manifest["package"]["kind"].as_str(), Some("part"));
    assert_eq!(manifest["package"]["version"].as_str(), Some("1.0.0"));
    assert_eq!(
        manifest["license"]["redistributable"].as_bool(),
        Some(false)
    );
    let model_hash = manifest["files"]["geometry/model.gustave"]
        .as_str()
        .expect("hash");
    assert!(model_hash.starts_with("b3:"));
    let png = std::fs::read(pkg.join("thumbnails/iso.png")).expect("png");
    assert_eq!(&png[1..4], b"PNG");

    let mut s = session();
    let listed = run(
        &mut s,
        "design.element.list",
        json!({"dirs": [dir.path(), dir.path().join("absent")]}),
    );
    let el = &listed["elements"][0];
    assert_eq!(el["name"], "Clip élastique 12");
    assert_eq!(el["anchors"], json!(["Base", "Origin"]));
    assert_eq!(el["removal"], true);
    assert_eq!(el["keywords"], json!(["attache", "clip"]));
    // Recherche : mots-clés, description, sans casse ni accents.
    for (q, n) in [
        ("FACADE", 1),
        ("attache clip", 1),
        ("élastique", 1),
        ("vis", 0),
    ] {
        let r = run(
            &mut s,
            "design.element.list",
            json!({"dirs": [dir.path()], "query": q}),
        );
        assert_eq!(r["elements"].as_array().map(Vec::len), Some(n), "{q}");
    }
}

#[test]
fn l1_insert_on_a_face_removes_the_slot_then_merges_the_clip_in_one_step() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = save_clip(dir.path(), true);
    let mut s = plate();
    let n = s.doc.len();
    // Aperçu à blanc : rien ne change.
    let preview = exec(
        &mut s,
        "design.element",
        json!({"element": path, "face": "Plate/end"}),
        true,
    )
    .expect("preview");
    assert_eq!(preview.result["auto"]["result"], "merged");
    assert_eq!(s.doc.len(), n);
    let r = run(
        &mut s,
        "design.element",
        json!({"element": path, "face": "Plate/end"}),
    );
    assert_eq!(r["name"], "Clip_élastique_12");
    assert_eq!(r["operation"], "join");
    assert_eq!(r["auto"]["bodies"], json!(["Plate"]));
    assert_eq!(body_names(&s), ["Plate"]);
    let f = "Clip_élastique_12";
    assert_eq!(text(&s, f, "removal"), "applied");
    assert_eq!(text(&s, f, "anchor"), "Base");
    assert!(
        near(volume(&s, f), PLATE - SLOT + CLIP),
        "{}",
        volume(&s, f)
    );
    // Posé au centre de la face (pas de x, y) : clip centré, debout sur la face.
    let (lo, hi) = bbox(&s, f);
    assert!(near(hi[2], 28.0), "{hi:?}");
    assert!(near(lo[0], 0.0) && near(hi[0], 60.0));
    // Une seule étape d'annulation.
    s.doc.undo().expect("undo");
    s.doc.recompute(&s.features);
    assert_eq!(s.doc.len(), n);
    assert!(near(volume(&s, "Plate"), PLATE));
}

#[test]
fn l1_position_rotation_offset_and_flip() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = save_clip(dir.path(), false);
    // Position (x, y du repère de la face), décalage le long de la normale.
    let mut s = plate();
    run(
        &mut s,
        "design.element",
        json!({"element": path, "face": "Plate/end", "x": 10, "y": "15 mm",
               "plane_offset": "-2 mm", "operation": "new", "name": "C"}),
    );
    let (lo, hi) = bbox(&s, "C");
    for (a, b) in [
        (lo[0], 5.0),
        (hi[0], 15.0),
        (lo[1], 10.0),
        (hi[1], 20.0),
        (lo[2], 18.0),
        (hi[2], 26.0),
    ] {
        assert!(near(a, b), "{lo:?} {hi:?}");
    }
    assert_eq!(body_names(&s), ["Plate", "C"]);
    assert_eq!(text(&s, "C", "removal"), "none");
    // Rotation de 45° autour de la normale : l'emprise grandit, le volume ne change pas.
    let mut s = plate();
    run(
        &mut s,
        "design.element",
        json!({"element": path, "plane": "XY", "angle": 45, "operation": "new", "name": "R"}),
    );
    let (lo, hi) = bbox(&s, "R");
    let half = 5.0 * 2f64.sqrt();
    assert!(near(lo[0], -half) && near(hi[0], half), "{lo:?} {hi:?}");
    assert!(near(volume(&s, "R"), CLIP));
    // Retourné et en enlèvement : une poche de la forme du clip sous la face.
    let mut s = plate();
    run(
        &mut s,
        "design.element",
        json!({"element": path, "face": "Plate/end", "flip": true, "operation": "cut",
               "target": "Plate", "name": "Poche"}),
    );
    assert!(near(volume(&s, "Poche"), PLATE - CLIP));
    let (lo, _) = bbox(&s, "Poche");
    assert!(near(lo[2], 0.0));
}

#[test]
fn l1_a_new_body_ignores_the_part_to_remove() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = save_clip(dir.path(), true);
    let mut s = plate();
    // Sur XY, à l'écart de la plaque : aucun contact, nouveau corps.
    let r = run(
        &mut s,
        "design.element",
        json!({"element": path, "plane": "XY", "x": 200, "name": "Seul"}),
    );
    assert_eq!(r["auto"]["result"], "new");
    assert_eq!(text(&s, "Seul", "removal"), "ignored");
    assert!(near(volume(&s, "Seul"), CLIP));
    assert!(near(volume(&s, "Plate"), PLATE));
}

#[test]
fn l1_the_document_rebuilds_identically_without_the_library() {
    let dir = tempfile::tempdir().expect("tmp");
    let lib = dir.path().join("lib");
    let path = save_clip(&lib, true);
    let mut s = plate();
    run(
        &mut s,
        "design.element",
        json!({"element": path, "face": "Plate/end", "x": 20, "angle": "30 deg"}),
    );
    let f = "Clip_élastique_12";
    let key = text(&s, f, "shape_key");
    let vol = volume(&s, f);
    let file = dir.path().join("part.gustave");
    gustave_storage::save(&s.doc, &file).expect("save");
    std::fs::remove_dir_all(&lib).expect("remove library");
    poncelet_core::ShapeCache::global().clear();
    let mut s2 = poncelet_core::session(gustave_storage::load(&file).expect("load"), "test");
    let report = s2.doc.recompute(&s2.features);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(text(&s2, f, "shape_key"), key);
    assert_eq!(volume(&s2, f).to_bits(), vol.to_bits());
    // La mise à jour depuis une bibliothèque absente échoue sans rien perdre.
    let e = exec(
        &mut s2,
        "design.element.update",
        json!({"feature": f}),
        false,
    )
    .expect_err("missing library");
    assert_eq!(e.code, "element.unreadable");
    assert_eq!(e.params["reason"], "missing");
    assert_eq!(text(&s2, f, "shape_key"), key);
}

#[test]
fn l1_update_takes_the_new_version_of_the_library() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = save_clip(dir.path(), false);
    let mut s = plate();
    run(
        &mut s,
        "design.element",
        json!({"element": path, "face": "Plate/end", "name": "C"}),
    );
    assert!(near(volume(&s, "C"), PLATE + CLIP));
    // Même nom : refusé sans `overwrite`, puis remplacé (version 1.1.0) par un clip plus
    // haut.
    let mut src = session();
    boxed(&mut src, "Clip", [0.0, 0.0], 10.0, 10.0, 0.0, 12.0);
    let p = json!({"body": "Clip", "name": "Clip élastique 12", "dir": dir.path()});
    let e = exec(&mut src, "design.element.save", p.clone(), false).expect_err("exists");
    assert_eq!(e.code, "element.exists");
    let mut p2 = p.clone();
    p2["overwrite"] = json!(true);
    let r = run(&mut src, "design.element.save", p2);
    assert_eq!(r["version"], "1.1.0");
    // Rien ne bouge tant que l'utilisateur ne met pas à jour.
    s.doc.mark_all_dirty();
    s.doc.recompute(&s.features);
    assert!(near(volume(&s, "C"), PLATE + CLIP));
    let r = run(&mut s, "design.element.update", json!({"feature": "C"}));
    assert_eq!(r["changed"], true);
    assert_eq!(r["version"], "1.1.0");
    assert!(near(volume(&s, "C"), PLATE + 10.0 * 10.0 * 12.0));
    s.doc.undo().expect("undo");
    s.doc.recompute(&s.features);
    assert!(near(volume(&s, "C"), PLATE + CLIP));
}

#[test]
fn l1_anchors_on_a_face_and_errors_have_codes() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut src = clip_part();
    // Repère sur la face du dessus du clip, normale vers la matière : posé, cette face
    // s'appuie sur le plan et l'élément se tient dessus, retourné.
    let r = run(
        &mut src,
        "design.element.save",
        json!({"body": "Clip", "name": "Tête", "dir": dir.path(),
               "anchor_face": "Clip/end", "anchor_name": "Dessus"}),
    );
    assert_eq!(r["anchors"], json!(["Dessus", "Origin"]));
    let path = r["path"].as_str().expect("path").to_string();
    let mut s = plate();
    run(
        &mut s,
        "design.element",
        json!({"element": path, "plane": "XY", "operation": "new", "name": "T"}),
    );
    let (lo, hi) = bbox(&s, "T");
    assert!(near(lo[2], 0.0) && near(hi[2], 8.0), "{lo:?} {hi:?}");
    assert!(near(lo[0], -5.0) && near(hi[1], 5.0), "{lo:?} {hi:?}");
    // Repère « Origin » : la position d'origine dans la pièce source.
    run(
        &mut s,
        "design.element",
        json!({"element": path, "plane": "XY", "anchor": "Origin", "operation": "new", "name": "O"}),
    );
    let (lo, _) = bbox(&s, "O");
    assert!(near(lo[0], 0.0) && near(lo[2], 0.0), "{lo:?}");
    // Erreurs codées.
    let e = exec(
        &mut s,
        "design.element",
        json!({"element": path, "anchor": "Côté"}),
        false,
    )
    .expect_err("unknown anchor");
    assert_eq!(e.code, "element.anchor_unknown");
    assert_eq!(e.params["anchors"], json!(["Dessus", "Origin"]));
    let e = exec(
        &mut s,
        "design.element",
        json!({"element": dir.path().join("rien.cuvpkg")}),
        false,
    )
    .expect_err("missing");
    assert_eq!(e.code, "element.unreadable");
    let e = exec(
        &mut src,
        "design.element.save",
        json!({"body": "Clip", "remove_body": "Clip", "name": "X", "dir": dir.path()}),
        false,
    )
    .expect_err("same body");
    assert_eq!(e.code, "element.same_body");
    let e = exec(
        &mut src,
        "design.element.save",
        json!({"body": "Clip", "dir": dir.path()}),
        false,
    )
    .expect_err("no name");
    assert_eq!(e.code, "object.missing_property");
    assert_eq!(e.params["key"], "name");
    let e = exec(
        &mut src,
        "design.element.save",
        json!({"body": "Nothing", "name": "X", "dir": dir.path()}),
        false,
    )
    .expect_err("no body");
    assert_eq!(e.code, "element.no_body");
}

#[test]
fn l1_a_dry_run_save_writes_nothing_and_packages_are_deterministic() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut src = clip_part();
    let p = json!({"body": "Clip", "name": "Clip", "dir": dir.path()});
    let r = exec(&mut src, "design.element.save", p.clone(), true).expect("dry run");
    assert_eq!(r.result["dry_run"], true);
    assert!(!dir.path().join("clip.cuvpkg").exists());
    // Même corps, même géométrie : même hash, même vignette.
    let a = run(&mut src, "design.element.save", p.clone());
    let pkg = Path::new(a["path"].as_str().expect("path")).to_path_buf();
    let png1 = std::fs::read(pkg.join("thumbnails/iso.png")).expect("png");
    let def1 = poncelet_core::element::library::read_package(&pkg).expect("read");
    let mut p2 = p.clone();
    p2["overwrite"] = json!(true);
    run(&mut src, "design.element.save", p2);
    let png2 = std::fs::read(pkg.join("thumbnails/iso.png")).expect("png");
    let def2 = poncelet_core::element::library::read_package(&pkg).expect("read");
    assert_eq!(png1, png2);
    assert_eq!(def1.hash, def2.hash);
    assert_eq!(def1.add, def2.add);
}

#[test]
fn l1_an_element_is_edited_like_a_feature() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = save_clip(dir.path(), false);
    let mut s = plate();
    run(
        &mut s,
        "design.element",
        json!({"element": path, "face": "Plate/end", "x": 10, "y": 10, "name": "C"}),
    );
    // Modifier la position par les propriétés (ce que fait le dialogue), puis redemander
    // la fusion automatique.
    run(
        &mut s,
        "core.batch",
        json!({"label": "Modifier C", "steps": [
            {"op": "core.property.set", "params": {"object": "C", "key": "x", "value": "=40 mm"}},
            {"op": "design.set_operation", "params": {"feature": "C", "operation": "auto"}}
        ]}),
    );
    let (lo, hi) = bbox(&s, "C");
    assert!(near(lo[0], 0.0) && near(hi[0], 60.0));
    assert!(near(volume(&s, "C"), PLATE + CLIP));
    let r = run(&mut s, "design.element.list", json!({"dirs": [dir.path()]}));
    assert_eq!(r["elements"].as_array().map(Vec::len), Some(1));
}
