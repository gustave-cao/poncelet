//! Lot L3 du doc 19 : éléments enregistrés, suite (doc 21, ADR-0032 révisé) —
//! gabarits paramétriques (fonctions rejouées avec les paramètres de l'insertion),
//! repères d'accroche sur une arête ou un point, gestion de la bibliothèque (renommer,
//! supprimer, catégories, recherche), partage par Cuvier (paquets `.cuvpkg` signés).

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

fn fails(s: &mut Session, op: &str, p: J) -> Fault {
    match exec(s, op, p, false) {
        Err(f) => f,
        Ok(r) => match r.errors.first() {
            Some(e) => e.1.clone(),
            None => panic!("{op} should fail: {:?}", r.result),
        },
    }
}

/// Sets a property; the feature may go into error (reported, not a failure here).
fn set_prop(s: &mut Session, object: &str, key: &str, value: &str) {
    exec(
        s,
        "core.property.set",
        json!({"object": object, "key": key, "value": value}),
        false,
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
}

fn out(s: &Session, name: &str, key: &str) -> Value {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc
        .outputs(o.id)
        .and_then(|out| out.get(key))
        .cloned()
        .unwrap_or_else(|| panic!("{name}.{key} ({:?})", s.doc.state(o.id)))
}

fn state_fault(s: &Session, name: &str) -> Fault {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc
        .state(o.id)
        .fault()
        .cloned()
        .unwrap_or_else(|| panic!("{name} is not in error"))
}

fn volume(s: &Session, name: &str) -> f64 {
    out(s, name, "volume")
        .as_quantity()
        .map(|q| q.base_value())
        .expect("volume")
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

fn param(s: &mut Session, name: &str, value: &str) {
    run(
        s,
        "core.parameter.set",
        json!({"name": name, "value": value}),
    );
}

/// Box `w × d × h` (expressions) named `name`, corner at `corner`, base at `z0`.
fn boxed(s: &mut Session, name: &str, corner: [f64; 2], w: &str, d: &str, z0: &str, h: &str) {
    let sk = format!("{name}_sk");
    run(
        s,
        "design.sketch.create",
        json!({"name": sk, "plane": "XY"}),
    );
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": sk, "corner": corner, "width": w, "height": d}),
    );
    run(
        s,
        "design.extrude",
        json!({"name": name, "profile": sk, "distance": h, "plane_offset": z0, "operation": "new"}),
    );
}

/// Host part: a plate 60 × 40 × 20 on XY (top face `Plate/end`).
fn plate() -> Session {
    let mut s = session();
    boxed(
        &mut s,
        "Plate",
        [0.0, 0.0],
        "60 mm",
        "40 mm",
        "0 mm",
        "20 mm",
    );
    s
}

/// Source of a template: a square peg `w × w × h` and a slot `(w + 2 gap)²`, 3 mm deep,
/// below it; the parameters `w`, `h`, `gap`, and `unused` (no body depends on it).
fn peg_part() -> Session {
    let mut s = session();
    param(&mut s, "w", "10 mm");
    param(&mut s, "h", "8 mm");
    param(&mut s, "gap", "2 mm");
    param(&mut s, "unused", "1 mm");
    boxed(&mut s, "Peg", [0.0, 0.0], "w", "w", "0 mm", "h");
    boxed(
        &mut s,
        "Slot",
        [-2.0, -2.0],
        "w + 2 * gap",
        "w + 2 * gap",
        "-3 mm",
        "3 mm",
    );
    s
}

fn save_peg_template(dir: &Path) -> J {
    let mut src = peg_part();
    run(
        &mut src,
        "design.element.save",
        json!({"body": "Peg", "remove_body": "Slot", "name": "Plot réglable", "dir": dir,
               "nature": "template", "category": "Attaches",
               "parameters": ["w", {"name": "h", "description": "Hauteur du plot",
                                    "min": "2 mm", "max": 30}, "gap"]}),
    )
}

const PLATE: f64 = 60.0 * 40.0 * 20.0;

#[test]
fn l3_a_template_keeps_its_features_and_exposes_parameters() {
    let dir = tempfile::tempdir().expect("tmp");
    let r = save_peg_template(dir.path());
    assert_eq!(r["nature"], "template");
    let names: Vec<&str> = r["parameters"]
        .as_array()
        .expect("params")
        .iter()
        .filter_map(|p| p["name"].as_str())
        .collect();
    assert_eq!(names, ["w", "h", "gap"]);
    assert_eq!(r["parameters"][1]["default"], "8 mm");
    assert_eq!(r["parameters"][1]["min"], "2 mm");
    assert_eq!(r["parameters"][1]["max"], "30 mm");
    assert_eq!(r["parameters"][1]["unit"], "mm");
    let def =
        poncelet_core::element::library::read_package(Path::new(r["path"].as_str().expect("path")))
            .expect("read");
    let t = def.template.as_ref().expect("template");
    // Fermeture des dépendances : les esquisses, les fonctions et les paramètres utilisés,
    // pas `unused`.
    let kinds: Vec<String> = t
        .objects
        .iter()
        .map(|o| o["name"].as_str().unwrap_or_default().to_string())
        .collect();
    for n in ["w", "h", "gap", "Peg_sk", "Peg", "Slot_sk", "Slot"] {
        assert!(kinds.iter().any(|k| k == n), "{n} missing from {kinds:?}");
    }
    assert!(!kinds.iter().any(|k| k == "unused"));
    assert_eq!(def.category, "Attaches");
    assert_eq!(def.format, 2);
    // Manifeste : paramètres bornés au format Cuvier, catégorie en classification.
    let pkg = Path::new(r["path"].as_str().expect("path"));
    let manifest: toml::Value =
        toml::from_str(&std::fs::read_to_string(pkg.join("cuvpkg.toml")).expect("read"))
            .expect("toml");
    assert_eq!(manifest["parameters"]["h"]["type"].as_str(), Some("length"));
    assert_eq!(
        manifest["parameters"]["h"]["range"]
            .as_array()
            .map(|a| a.len()),
        Some(2)
    );
    assert!(manifest["parameters"].get("w").is_none(), "w has no bounds");
    assert_eq!(
        manifest["package"]["classification"][0].as_str(),
        Some("elements/attaches")
    );
    // La liste dit la nature, la catégorie et les paramètres.
    let mut s = session();
    let l = run(
        &mut s,
        "design.element.list",
        json!({"dirs": [dir.path()], "query": "attaches"}),
    );
    let e = &l["elements"][0];
    assert_eq!(e["nature"], "template");
    assert_eq!(e["category"], "Attaches");
    assert_eq!(e["parameters"][0]["name"], "w");

    // Un paramètre dont les corps ne dépendent pas est refusé, avec la liste.
    let mut src = peg_part();
    let e = fails(
        &mut src,
        "design.element.save",
        json!({"body": "Peg", "name": "X", "dir": dir.path(), "nature": "template",
               "parameters": ["unused"]}),
    );
    assert_eq!(e.code, "element.param_unknown");
    assert_eq!(e.params["parameter"], "unused");
    // Une forme figée n'expose pas de paramètres.
    let e = fails(
        &mut src,
        "design.element.save",
        json!({"body": "Peg", "name": "Y", "dir": dir.path(), "parameters": ["w"]}),
    );
    assert!(e.message.contains("template"), "{e:?}");
}

#[test]
fn l3_a_template_is_rebuilt_with_the_values_given_at_insertion() {
    let dir = tempfile::tempdir().expect("tmp");
    let pkg = save_peg_template(dir.path())["path"]
        .as_str()
        .expect("path")
        .to_string();
    let mut s = plate();
    param(&mut s, "t", "6 mm");
    // Valeurs : un nombre (unité du paramètre), une expression de la pièce hôte.
    run(
        &mut s,
        "design.element",
        json!({"element": pkg, "face": "Plate/end", "x": 30, "y": 20,
               "parameters": {"w": 20, "h": "t * 2"}}),
    );
    let name = "Plot_réglable";
    assert_eq!(out(&s, name, "removal"), Value::Text("applied".into()));
    // (plaque − fente (20 + 4)² × 3) ∪ plot 20 × 20 × 12, posé par son dessous.
    let slot = 24.0 * 24.0 * 3.0;
    let peg = 20.0 * 20.0 * 12.0;
    assert!(
        near(volume(&s, name), PLATE - slot + peg),
        "{}",
        volume(&s, name)
    );
    let (min, max) = bbox(&s, name);
    assert!(near(max[2], 32.0), "{max:?}");
    assert!(near(min[2], 0.0));
    let Value::Json(p) = out(&s, name, "parameters") else {
        panic!("parameters")
    };
    assert_eq!(p["w"], "20 mm");
    assert_eq!(p["h"], "12 mm");
    assert_eq!(p["gap"], "2 mm");

    // Le paramètre de la pièce hôte change : l'élément suit au recalcul.
    param(&mut s, "t", "5 mm");
    let peg = 20.0 * 20.0 * 10.0;
    assert!(near(volume(&s, name), PLATE - slot + peg));
    let (_, max) = bbox(&s, name);
    assert!(near(max[2], 30.0), "{max:?}");

    // Modifié comme une fonction : la propriété `param_w`.
    run(
        &mut s,
        "core.property.set",
        json!({"object": name, "key": "param_w", "value": "=12 mm"}),
    );
    let slot = 16.0 * 16.0 * 3.0;
    let peg = 12.0 * 12.0 * 10.0;
    assert!(
        near(volume(&s, name), PLATE - slot + peg),
        "{}",
        volume(&s, name)
    );

    // Hors bornes, mauvaise unité : la fonction passe en erreur, avec un code.
    set_prop(&mut s, name, "param_h", "=40 mm");
    let f = state_fault(&s, name);
    assert_eq!(f.code, "element.param_invalid");
    assert_eq!(f.params["reason"], "range");
    assert_eq!(f.params["max"], "30 mm");
    set_prop(&mut s, name, "param_h", "=30 deg");
    assert_eq!(state_fault(&s, name).params["reason"], "unit");
}

#[test]
fn l3_template_errors_have_codes_and_the_part_rebuilds_without_the_library() {
    let dir = tempfile::tempdir().expect("tmp");
    let pkg = save_peg_template(dir.path())["path"]
        .as_str()
        .expect("path")
        .to_string();
    let mut s = plate();
    let e = fails(
        &mut s,
        "design.element",
        json!({"element": pkg, "face": "Plate/end", "parameters": {"largeur": 3}}),
    );
    assert_eq!(e.code, "element.param_unknown");
    assert_eq!(e.params["parameters"], json!(["w", "h", "gap"]));
    // Une valeur qui casse une fonction du gabarit : `element.template_failed`.
    exec(
        &mut s,
        "design.element",
        json!({"element": pkg, "face": "Plate/end", "operation": "new",
               "parameters": {"w": "0 mm"}}),
        false,
    )
    .expect("inserted, in error");
    let f = state_fault(&s, "Plot_réglable");
    assert_eq!(f.code, "element.template_failed", "{f:?}");
    run(
        &mut s,
        "core.property.set",
        json!({"object": "Plot_réglable", "key": "param_w", "value": "=6 mm"}),
    );
    assert!(near(volume(&s, "Plot_réglable"), 6.0 * 6.0 * 8.0));

    // Sans la bibliothèque : même forme au recalcul (déterminisme).
    let before = volume(&s, "Plot_réglable");
    std::fs::remove_dir_all(dir.path()).expect("rm");
    s.doc.mark_all_dirty();
    s.doc.recompute(&s.features);
    assert!(near(volume(&s, "Plot_réglable"), before));
}

#[test]
fn l3_updating_a_template_keeps_known_values_and_drops_the_others() {
    let dir = tempfile::tempdir().expect("tmp");
    let pkg = save_peg_template(dir.path())["path"]
        .as_str()
        .expect("path")
        .to_string();
    let mut s = plate();
    run(
        &mut s,
        "design.element",
        json!({"element": pkg, "face": "Plate/end", "operation": "new",
               "parameters": {"w": 4, "gap": 1}}),
    );
    // Nouvelle version : `gap` n'est plus exposé.
    let mut src = peg_part();
    let r = run(
        &mut src,
        "design.element.save",
        json!({"body": "Peg", "name": "Plot réglable", "dir": dir.path(),
               "nature": "template", "parameters": ["w", "h"], "overwrite": true}),
    );
    assert_eq!(r["version"], "1.1.0");
    let u = run(
        &mut s,
        "design.element.update",
        json!({"feature": "Plot_réglable"}),
    );
    assert_eq!(u["changed"], true);
    let o = s.doc.by_name("Plot_réglable").expect("feature");
    assert!(o.props.contains_key("param_w"));
    assert!(!o.props.contains_key("param_gap"));
    assert!(near(volume(&s, "Plot_réglable"), 4.0 * 4.0 * 8.0));
}

/// Tip shape of the feature `name`.
fn topology(s: &mut Session, name: &str) -> std::sync::Arc<poncelet_core::BuiltShape> {
    let id = s.doc.by_name(name).expect("feature").id;
    poncelet_core::feature_shape(&mut s.doc, &s.features, id).expect("shape")
}

/// Persistent name of the edge chosen by `pick`.
fn edge_where(
    shape: &poncelet_core::BuiltShape,
    pick: impl Fn(&poncelet_core::kernel_api::EdgeDescriptor) -> bool,
) -> String {
    shape
        .solid
        .topology()
        .edge_descriptors()
        .into_iter()
        .find(|e| pick(e))
        .map(|e| e.id.to_string())
        .expect("edge")
}

fn anchor_values(def: &poncelet_core::element::ElementDef, name: &str) -> ([f64; 3], [f64; 3]) {
    let a = def
        .anchors
        .iter()
        .find(|a| a.name == name)
        .unwrap_or_else(|| panic!("no anchor {name}"));
    (a.origin, a.normal)
}

fn near3(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6)
}

#[test]
fn l3_anchors_on_an_edge_or_a_point_several_named_anchors() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut src = session();
    boxed(
        &mut src,
        "Clip",
        [0.0, 0.0],
        "10 mm",
        "10 mm",
        "0 mm",
        "8 mm",
    );
    let shape = topology(&mut src, "Clip");
    // Arête du dessus, devant (y = 0, z = 8), le long de X.
    let front_top = edge_where(&shape, |e| {
        !e.closed
            && e.points
                .iter()
                .all(|p| p.y.abs() < 1e-9 && (p.z - 8.0).abs() < 1e-9)
    });
    let corner = shape
        .solid
        .topology()
        .vertices
        .iter()
        .find(|v| {
            let p = v.descriptor.position;
            (p.x - 10.0).abs() < 1e-9 && (p.y - 10.0).abs() < 1e-9 && (p.z - 8.0).abs() < 1e-9
        })
        .map(|v| v.descriptor.id.to_string())
        .expect("corner");
    let r = run(
        &mut src,
        "design.element.save",
        json!({"body": "Clip", "name": "Équerre", "dir": dir.path(),
        "anchors": [
            {"kind": "edge", "edge": front_top, "name": "Arête"},
            {"kind": "point", "point": corner, "normal": "-Z", "name": "Coin"},
            {"kind": "point", "point": [5, 5, 0]},
            {"kind": "face", "face": "Clip/start"}
        ]}),
    );
    assert_eq!(
        r["anchors"],
        json!(["Arête", "Coin", "Point", "Face", "Origin"])
    );
    let pkg = r["path"].as_str().expect("path").to_string();
    let def = poncelet_core::element::library::read_package(Path::new(&pkg)).expect("read");
    let h = std::f64::consts::FRAC_1_SQRT_2;
    let (o, n) = anchor_values(&def, "Arête");
    assert!(near3(o, [5.0, 0.0, 8.0]), "{o:?}");
    assert!(near3(n, [0.0, h, -h]), "bisector into the body: {n:?}");
    let (o, n) = anchor_values(&def, "Coin");
    assert!(near3(o, [10.0, 10.0, 8.0]) && near3(n, [0.0, 0.0, -1.0]));
    let (o, _) = anchor_values(&def, "Point");
    assert!(near3(o, [5.0, 5.0, 0.0]));
    assert_eq!(def.anchors[0].rule.as_ref().map(|r| r.kind()), Some("edge"));

    // Posé par l'arête sur le dessus d'une plaque : l'arête sur la face, le corps sur la
    // bissectrice (tourné de 45°).
    let mut s = plate();
    run(
        &mut s,
        "design.element",
        json!({"element": pkg, "face": "Plate/end", "anchor": "Arête", "operation": "new"}),
    );
    let (min, max) = bbox(&s, "Équerre");
    assert!(near(min[2], 20.0), "{min:?}");
    assert!(near(max[2], 20.0 + 18.0 * h), "{max:?}");
    assert!(near(volume(&s, "Équerre"), 800.0));

    // Erreurs codées : nom répété, arête absente.
    let e = fails(
        &mut src,
        "design.element.save",
        json!({"body": "Clip", "name": "Bis", "dir": dir.path(),
               "anchors": [{"kind": "base", "name": "A"}, {"kind": "origin", "name": "A"}]}),
    );
    assert_eq!(e.code, "element.anchor_duplicate");
    let e = fails(
        &mut src,
        "design.element.save",
        json!({"body": "Clip", "name": "Ter", "dir": dir.path(),
               "anchor": "edge", "anchor_edge": "Clip/end & Nope/start"}),
    );
    assert_eq!(e.code, "element.anchor_lost");
}

#[test]
fn l3_a_hole_rim_anchor_is_at_its_centre_and_a_template_moves_it() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut src = session();
    param(&mut src, "hz", "6 mm");
    run(&mut src, "sketch.create", json!({"name": "C"}));
    run(
        &mut src,
        "sketch.add_circle",
        json!({"sketch": "C", "center": [20, 10], "radius": 5}),
    );
    run(
        &mut src,
        "design.extrude",
        json!({"name": "Cyl", "profile": "C", "distance": "hz", "operation": "new"}),
    );
    let shape = topology(&mut src, "Cyl");
    let rim = edge_where(&shape, |e| {
        e.closed && e.points.iter().all(|p| (p.z - 6.0).abs() < 1e-9)
    });
    let r = run(
        &mut src,
        "design.element.save",
        json!({"body": "Cyl", "name": "Plot rond", "dir": dir.path(),
               "anchor": "edge", "anchor_edge": rim, "anchor_name": "Centre",
               "nature": "template", "parameters": ["hz"]}),
    );
    let def =
        poncelet_core::element::library::read_package(Path::new(r["path"].as_str().expect("path")))
            .expect("read");
    let (o, n) = anchor_values(&def, "Centre");
    assert!(near3(o, [20.0, 10.0, 6.0]), "{o:?}");
    assert!(near3(n, [0.0, 0.0, -1.0]), "{n:?}");
    // Le gabarit recalcule ses repères sur la forme produite.
    let g = poncelet_core::element::template::generate(&def, &[("hz".into(), "10 mm".into())])
        .expect("generate");
    let c = g
        .anchors
        .iter()
        .find(|a| a.name == "Centre")
        .expect("centre");
    assert!(near3(c.origin, [20.0, 10.0, 10.0]), "{:?}", c.origin);
    let b = g.add.bbox();
    assert!(near(b.max.z - b.min.z, 10.0), "{b:?}");
}

fn save_box(dir: &Path, name: &str, category: &str) -> String {
    let mut src = session();
    boxed(&mut src, "B", [0.0, 0.0], "10 mm", "10 mm", "0 mm", "5 mm");
    run(
        &mut src,
        "design.element.save",
        json!({"body": "B", "name": name, "dir": dir, "category": category,
               "keywords": ["pied"]}),
    )["path"]
        .as_str()
        .expect("path")
        .to_string()
}

#[test]
fn l3_the_library_is_managed_rename_describe_categories_copy_delete() {
    let lib = tempfile::tempdir().expect("tmp");
    let proj = tempfile::tempdir().expect("tmp");
    let pied = save_box(lib.path(), "Pied rond", "Pieds");
    save_box(lib.path(), "Clip", "Attaches");
    save_box(lib.path(), "Patin", "pieds");
    let mut s = plate();
    let l = run(
        &mut s,
        "design.element.list",
        json!({"dirs": [lib.path()], "category": "PIEDS"}),
    );
    // « Pieds » et « pieds » ne font qu'une catégorie.
    assert_eq!(l["categories"].as_array().map(Vec::len), Some(2));
    assert_eq!(l["categories"][0], "Attaches");
    let names: Vec<&str> = l["elements"]
        .as_array()
        .expect("list")
        .iter()
        .filter_map(|e| e["name"].as_str())
        .collect();
    assert_eq!(names, ["Patin", "Pied rond"]);

    // Inséré, puis renommé dans la bibliothèque : la pièce garde l'élément, et la mise à
    // jour le retrouve par son id.
    run(
        &mut s,
        "design.element",
        json!({"element": pied, "face": "Plate/end", "name": "Pied1", "operation": "new"}),
    );
    // Essai à blanc : rien ne change.
    let r = exec(
        &mut s,
        "design.element.describe",
        json!({"element": pied, "name": "Pied carré"}),
        true,
    )
    .expect("dry run");
    assert_eq!(r.result["renamed"], true);
    assert!(Path::new(&pied).is_dir());
    let r = run(
        &mut s,
        "design.element.describe",
        json!({"element": pied, "name": "Pied carré", "description": "Pied de boîtier",
               "category": "Pieds", "keywords": ["pied", "boîtier"]}),
    );
    assert_eq!(r["version"], "1.0.1");
    let renamed = r["path"].as_str().expect("path").to_string();
    assert!(renamed.ends_with("pied-carre.cuvpkg"));
    assert!(!Path::new(&pied).exists());
    let def = poncelet_core::element::library::read_package(Path::new(&renamed)).expect("read");
    assert_eq!(def.id, "local/elements/pied-rond", "the id does not change");
    assert_eq!(def.description, "Pied de boîtier");
    // Un nom déjà pris est refusé.
    let e = fails(
        &mut s,
        "design.element.describe",
        json!({"element": renamed, "name": "Clip"}),
    );
    assert_eq!(e.code, "element.exists");
    let u = run(
        &mut s,
        "design.element.update",
        json!({"feature": "Pied1", "dirs": [lib.path()]}),
    );
    assert_eq!(u["source"], renamed.as_str());
    assert_eq!(u["changed"], false);

    // Copier dans la bibliothèque du projet, puis déplacer.
    let c = run(
        &mut s,
        "design.element.copy",
        json!({"element": renamed, "dir": proj.path()}),
    );
    let copy = c["path"].as_str().expect("path").to_string();
    assert_eq!(
        std::fs::read(Path::new(&copy).join("cuvpkg.toml")).expect("copy"),
        std::fs::read(Path::new(&renamed).join("cuvpkg.toml")).expect("orig"),
        "copied byte for byte"
    );
    let e = fails(
        &mut s,
        "design.element.copy",
        json!({"element": renamed, "dir": proj.path()}),
    );
    assert_eq!(e.code, "element.exists");
    let m = run(
        &mut s,
        "design.element.copy",
        json!({"element": renamed, "dir": proj.path(), "move": true, "overwrite": true}),
    );
    assert_eq!(m["moved"], true);
    assert!(!Path::new(&renamed).exists());

    // Supprimer : essai à blanc sans effet, puis le paquet disparaît ; la pièce garde
    // l'élément.
    exec(
        &mut s,
        "design.element.delete",
        json!({"element": copy}),
        true,
    )
    .expect("dry");
    assert!(Path::new(&copy).is_dir());
    run(&mut s, "design.element.delete", json!({"element": copy}));
    assert!(!Path::new(&copy).exists());
    let e = fails(&mut s, "design.element.delete", json!({"element": copy}));
    assert_eq!(e.code, "element.unreadable");
    assert!(near(volume(&s, "Pied1"), 500.0));
}

/// Signing key and public key files of a test author (fixed seed).
fn keys(dir: &Path, seed: u8, name: &str) -> (String, String) {
    let k = cuvpkg::SigningKey::from_seed(&[seed; 32]);
    let key = dir.join(format!("{name}.key"));
    let public = dir.join(format!("{name}.pub"));
    std::fs::write(&key, k.to_text()).expect("key");
    std::fs::write(&public, k.public_key().to_text()).expect("pub");
    (key.display().to_string(), public.display().to_string())
}

#[test]
fn l3_an_element_is_shared_as_a_signed_cuvpkg_and_installed_elsewhere() {
    let lib = tempfile::tempdir().expect("tmp");
    let out = tempfile::tempdir().expect("tmp");
    let other = tempfile::tempdir().expect("tmp");
    let (key, public) = keys(out.path(), 7, "camille");
    let (_, stranger) = keys(out.path(), 9, "inconnu");
    let pied = save_box(lib.path(), "Pied rond", "Pieds");
    let mut s = session();

    // Licences refusées : privée, inconnue, mal écrite.
    for (license, code) in [
        ("LicenseRef-proprietary", "library.not_redistributable"),
        ("LicenseRef-maison", "library.not_redistributable"),
        ("pas une licence (", "element.license_invalid"),
    ] {
        let e = fails(
            &mut s,
            "design.element.share",
            json!({"element": pied, "license": license}),
        );
        assert_eq!(e.code, code, "{license}: {e:?}");
    }
    let e = fails(&mut s, "design.element.share", json!({"element": pied}));
    assert_eq!(e.params["key"], "license", "{e:?}");

    // Essai à blanc : rien n'est écrit.
    let archive = out.path().join("pied.cuvpkg");
    let p = json!({"element": pied, "license": "CC-BY-4.0", "authors": ["Camille"],
                   "namespace": "library.example.org/camille", "key": key,
                   "output": archive});
    let r = exec(&mut s, "design.element.share", p.clone(), true).expect("dry");
    assert_eq!(r.result["dry_run"], true);
    assert!(!archive.exists());
    let r = run(&mut s, "design.element.share", p.clone());
    assert_eq!(r["id"], "library.example.org/camille/pied-rond");
    assert!(r["signed_by"].is_string());
    let bytes = std::fs::read(&archive).expect("archive");
    run(&mut s, "design.element.share", p);
    assert_eq!(
        std::fs::read(&archive).expect("again"),
        bytes,
        "same element, same archive"
    );
    let pkg = cuvpkg::Package::read_zip(&archive).expect("zip");
    let m = pkg.manifest();
    assert_eq!(m.license.spdx, "CC-BY-4.0");
    assert!(m.license.redistributable);
    assert_eq!(m.provenance.authors, ["Camille"]);
    assert!(
        m.validate()
            .iter()
            .all(|p| p.severity != cuvpkg::manifest::Severity::Error),
        "{:?}",
        m.validate()
    );
    assert!(pkg.verify_integrity().is_ok());
    // La bibliothèque d'origine reste privée (sans `update_library`).
    let local = std::fs::read_to_string(Path::new(&pied).join("cuvpkg.toml")).expect("read");
    assert!(local.contains("LicenseRef-proprietary"));

    // Installer : clé inconnue, non signé, puis la bonne clé.
    let e = fails(
        &mut s,
        "design.element.install",
        json!({"archive": archive, "dir": other.path(), "trust": [stranger]}),
    );
    assert_eq!(e.code, "element.package_rejected");
    assert_eq!(e.params["reason"], "signature");
    let unsigned = out.path().join("brut.cuvpkg");
    run(
        &mut s,
        "design.element.share",
        json!({"element": pied, "license": "CC0-1.0", "output": unsigned}),
    );
    let e = fails(
        &mut s,
        "design.element.install",
        json!({"archive": unsigned, "dir": other.path()}),
    );
    assert_eq!(e.params["reason"], "unsigned");
    let i = run(
        &mut s,
        "design.element.install",
        json!({"archive": archive, "dir": other.path(), "trust": [public]}),
    );
    assert_eq!(i["signed_by"], "camille");
    assert_eq!(i["license"], "CC-BY-4.0");
    let installed = i["path"].as_str().expect("path").to_string();
    let l = run(
        &mut s,
        "design.element.list",
        json!({"dirs": [other.path()]}),
    );
    assert_eq!(
        l["elements"][0]["id"],
        "library.example.org/camille/pied-rond"
    );
    // Déjà là : refusé sans `overwrite`.
    let e = fails(
        &mut s,
        "design.element.install",
        json!({"archive": archive, "dir": other.path(), "trust": [public]}),
    );
    assert_eq!(e.code, "element.exists");
    // Décrire l'élément installé garde sa licence.
    run(
        &mut s,
        "design.element.describe",
        json!({"element": installed, "description": "Pied partagé"}),
    );
    let t = std::fs::read_to_string(Path::new(&installed).join("cuvpkg.toml")).expect("read");
    assert!(t.contains("CC-BY-4.0") && t.contains("Camille"), "{t}");

    // Un fichier modifié après coup : refusé (empreintes).
    let damaged = out.path().join("abime.cuvpkg");
    poncelet_core::element::library::copy_package(Path::new(&installed), &damaged).expect("copy");
    std::fs::write(damaged.join("thumbnails/iso.png"), b"not a png").expect("write");
    let e = fails(
        &mut s,
        "design.element.install",
        json!({"archive": damaged, "dir": other.path(), "allow_unsigned": true,
               "overwrite": true}),
    );
    assert_eq!(e.params["reason"], "integrity", "{e:?}");

    // Inséré depuis la bibliothèque où il a été installé.
    let mut host = plate();
    run(
        &mut host,
        "design.element",
        json!({"element": installed, "face": "Plate/end", "operation": "new"}),
    );
    assert!(near(volume(&host, "Pied_rond"), 500.0));
}
