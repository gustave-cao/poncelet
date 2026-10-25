//! STEP export and import through the `design.*` operations.

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Value};
use kernel_step::StepFile;
use serde_json::{Value as J, json};
use std::f64::consts::PI;

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J, dry_run: bool) -> ExecResult {
    poncelet_core::registry()
        .execute(
            s,
            op,
            p,
            ExecOptions {
                dry_run,
                ..ExecOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{op}: {e}"))
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p, false);
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn num(s: &Session, name: &str, key: &str) -> f64 {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc
        .outputs(o.id)
        .and_then(|out| out.get(key))
        .and_then(Value::as_quantity)
        .map(|q| q.base_value())
        .unwrap_or_else(|| panic!("{name}.{key} ({:?})", s.doc.state(o.id)))
}

fn plate(s: &mut Session) {
    run(
        s,
        "design.plate",
        json!({"width": 100, "height": 50, "thickness": 10, "hole_diameter": 8}),
    );
}

/// Hand-written cylinder r = 10, h = 20 (two planes, one cylindrical face with a seam).
const CYLINDER: &str = "ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('test cylinder'),'2;1');
FILE_NAME('c.stp','2026-10-17T00:00:00',(''),(''),'','','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));
ENDSEC;
DATA;
#10=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));
#14=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#10))REPRESENTATION_CONTEXT('',''));
#20=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#30),#14);
#21=AXIS2_PLACEMENT_3D('',#22,#23,#24);
#22=CARTESIAN_POINT('',(0.,0.,0.));
#23=DIRECTION('',(0.,0.,1.));
#24=DIRECTION('',(1.,0.,0.));
#30=MANIFOLD_SOLID_BREP('roller',#31);
#31=CLOSED_SHELL('',(#40,#50,#60));
#100=CARTESIAN_POINT('',(10.,0.,0.));
#101=VERTEX_POINT('',#100);
#102=CARTESIAN_POINT('',(10.,0.,20.));
#103=VERTEX_POINT('',#102);
#111=CIRCLE('',#21,10.);
#112=EDGE_CURVE('',#101,#101,#111,.T.);
#113=CARTESIAN_POINT('',(0.,0.,20.));
#114=AXIS2_PLACEMENT_3D('',#113,#23,#24);
#115=CIRCLE('',#114,10.);
#116=EDGE_CURVE('',#103,#103,#115,.T.);
#118=VECTOR('',#23,20.);
#119=LINE('',#100,#118);
#120=EDGE_CURVE('',#101,#103,#119,.T.);
#40=ADVANCED_FACE('',(#41),#43,.F.);
#41=FACE_OUTER_BOUND('',#42,.T.);
#42=EDGE_LOOP('',(#44));
#44=ORIENTED_EDGE('',*,*,#112,.F.);
#43=PLANE('',#21);
#50=ADVANCED_FACE('',(#51),#53,.T.);
#51=FACE_OUTER_BOUND('',#52,.T.);
#52=EDGE_LOOP('',(#54));
#54=ORIENTED_EDGE('',*,*,#116,.T.);
#53=PLANE('',#114);
#60=ADVANCED_FACE('',(#61),#63,.T.);
#61=FACE_OUTER_BOUND('',#62,.T.);
#62=EDGE_LOOP('',(#64,#65,#66,#67));
#64=ORIENTED_EDGE('',*,*,#112,.T.);
#65=ORIENTED_EDGE('',*,*,#120,.T.);
#66=ORIENTED_EDGE('',*,*,#116,.F.);
#67=ORIENTED_EDGE('',*,*,#120,.F.);
#63=CYLINDRICAL_SURFACE('',#21,10.);
ENDSEC;
END-ISO-10303-21;
";

#[test]
fn export_step_then_import_it_back() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut s = session();
    plate(&mut s);
    let volume = num(&s, "Plate", "volume");
    for (file, format, schema, faceted) in [
        ("Plate.step", None, "AUTOMOTIVE_DESIGN", false),
        ("Plate.stp", Some("step-ap242"), "AP242_MANAGED", true),
    ] {
        let path = dir.path().join(file);
        let mut p = json!({"path": path, "faceted": faceted});
        if let Some(f) = format {
            p["format"] = json!(f);
        }
        let r = run(&mut s, "design.export", p);
        assert!(r["format"].as_str().expect("format").starts_with("step"));
        assert_eq!(r["bodies"], json!(["Plate"]));
        let faces = r["brep_faces"].as_u64().expect("faces") as usize;
        let tris = r["triangles"].as_u64().expect("triangles") as usize;
        assert!(
            faces > 6 && faces < tris,
            "{faces} faces for {tris} triangles"
        );
        // R-605 : les quatre perçages sont des cylindres exacts (B-rep avancé) ; en FACETED_BREP, ils
        // restent en facettes et l'export le signale.
        let (cylinders, approximated) = if faceted { (0, 4) } else { (4, 0) };
        assert_eq!(r["cylindrical_faces"], cylinders, "{r}");
        assert_eq!(r["faceted_curved"], approximated, "{r}");
        let bytes = std::fs::read(&path).expect("written");
        let f = StepFile::parse(&bytes).expect("well formed");
        assert!(f.validate().is_ok());
        assert!(f.schemas()[0].starts_with(schema));

        let mut t = session();
        let r = run(&mut t, "design.import", json!({"path": path}));
        assert_eq!(r["bodies"][0]["name"], "Plate", "{r}");
        assert_eq!(r["created"][0]["kind"], "design.import");
        assert!(r["unsupported"].as_object().expect("map").is_empty());
        let v = num(&t, "Plate", "volume");
        if faceted {
            assert!((v - volume).abs() < 1e-6 * volume, "{v} vs {volume}");
        } else {
            // Cylindre exact relu à 0,01 mm : volume de la géométrie exacte.
            let exact = 100.0 * 50.0 * 10.0 - 4.0 * PI * 16.0 * 10.0;
            assert!((v - exact).abs() < 1e-3 * exact, "{v} vs {exact}");
        }
        let faces = run(&mut t, "design.face.list", json!({"body": "Plate"}));
        assert!(
            faces["faces"]
                .as_array()
                .expect("faces")
                .iter()
                .any(|f| f["id"] == "Plate/imported[0]"),
            "{faces}"
        );
        let check = run(&mut t, "design.check", json!({}));
        assert_eq!(check["ok"], true, "{check}");
    }
}

#[test]
fn dry_runs_write_nothing_and_add_nothing() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut s = session();
    plate(&mut s);
    let path = dir.path().join("dry.step");
    let r = exec(&mut s, "design.export", json!({"path": path}), true);
    assert!(r.dry_run);
    assert!(r.result["bytes"].as_u64().expect("bytes") > 1000);
    assert!(!path.exists(), "a dry run must not write the file");

    let src = dir.path().join("roller.stp");
    std::fs::write(&src, CYLINDER).expect("write fixture");
    let mut t = session();
    let before = t.doc.objects().count();
    let r = exec(&mut t, "design.import", json!({"path": src}), true);
    assert!(r.dry_run);
    assert_eq!(r.result["bodies"][0]["name"], "roller");
    assert_eq!(
        t.doc.objects().count(),
        before,
        "a dry run must not add bodies"
    );
}

#[test]
fn imported_cylinder_is_a_body_that_features_can_cut() {
    let dir = tempfile::tempdir().expect("tmp");
    let src = dir.path().join("roller.stp");
    std::fs::write(&src, CYLINDER).expect("write fixture");
    let mut s = session();
    let r = run(
        &mut s,
        "design.import",
        json!({"path": src, "name": "Roller", "tolerance": 0.005, "material": "aluminium-6061"}),
    );
    assert_eq!(r["bodies"][0]["product"], "roller");
    assert_eq!(r["bodies"][0]["faces"], 3);
    let v = num(&s, "Roller", "volume");
    let exact = PI * 100.0 * 20.0;
    assert!(
        (v - exact).abs() < 2.0 * num(&s, "Roller", "area") * 0.005,
        "{v}"
    );
    assert!((num(&s, "Roller", "mass") - v * 2.7e-6).abs() < 1e-12);
    let bodies = run(&mut s, "design.body.list", json!({}));
    assert_eq!(bodies[0]["name"], "Roller");

    // A pocket cut into the imported body by an ordinary extrusion.
    run(&mut s, "sketch.create", json!({"name": "Pocket"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Pocket", "corner": [-3, -3], "width": "6 mm", "height": "6 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Pocket", "distance": "5 mm", "plane_offset": "16 mm",
               "operation": "cut", "target": "Roller"}),
    );
    let cut = num(&s, "Extrude1", "volume");
    assert!((v - cut - 6.0 * 6.0 * 4.0).abs() < 1e-6, "{v} - {cut}");

    // Imported geometry is stored in the document: re-export the result to STEP.
    let out = dir.path().join("roller_cut.step");
    let r = run(&mut s, "design.export", json!({"path": out}));
    assert_eq!(r["bodies"], json!(["Roller"]));
    assert!(out.exists());
}

#[test]
fn import_errors_are_explicit() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut s = session();
    let missing = poncelet_core::registry().execute(
        &mut s,
        "design.import",
        json!({"path": dir.path().join("missing.step")}),
        ExecOptions::default(),
    );
    assert!(missing.is_err());
    let wrong = dir.path().join("x.igs");
    std::fs::write(&wrong, "x").expect("write");
    let e = poncelet_core::registry()
        .execute(
            &mut s,
            "design.import",
            json!({"path": wrong}),
            ExecOptions::default(),
        )
        .expect_err("format");
    assert!(e.to_string().contains("unknown import format"), "{e}");
    let empty = dir.path().join("empty.step");
    std::fs::write(
        &empty,
        "ISO-10303-21;HEADER;ENDSEC;DATA;#1=GEOMETRIC_CURVE_SET('',());ENDSEC;END-ISO-10303-21;",
    )
    .expect("write");
    let e = poncelet_core::registry()
        .execute(
            &mut s,
            "design.import",
            json!({"path": empty}),
            ExecOptions::default(),
        )
        .expect_err("no solid");
    assert!(e.to_string().contains("GEOMETRIC_CURVE_SET"), "{e}");
}

#[test]
fn imported_bodies_survive_save_and_load() {
    let dir = tempfile::tempdir().expect("tmp");
    let src = dir.path().join("roller.stp");
    std::fs::write(&src, CYLINDER).expect("write fixture");
    let mut s = session();
    run(&mut s, "design.import", json!({"path": src}));
    let v = num(&s, "roller", "volume");
    std::fs::remove_file(&src).expect("remove source");
    let file = dir.path().join("part.gustave");
    gustave_storage::save(&s.doc, &file).expect("save");
    let doc = gustave_storage::load(&file).expect("load");
    poncelet_core::ShapeCache::global().clear();
    let mut t = poncelet_core::session(doc, "test");
    let report = t.doc.recompute(&t.features);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(num(&t, "roller", "volume"), v);
}

#[test]
fn export_meshes_then_import_them_back() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut s = session();
    plate(&mut s);
    let volume = num(&s, "Plate", "volume");
    for file in ["p.stl", "p.obj", "p.3mf", "p.glb"] {
        let path = dir.path().join(file);
        run(&mut s, "design.export", json!({"path": path}));
        let mut t = session();
        let r = run(
            &mut t,
            "design.import",
            json!({"path": path, "material": "pla"}),
        );
        let bodies = r["bodies"].as_array().expect("bodies");
        assert_eq!(bodies.len(), 1, "{file}: {r}");
        let name = bodies[0]["name"].as_str().expect("name").to_string();
        let v = num(&t, &name, "volume");
        assert!(
            (v - volume).abs() < 1e-5 * volume,
            "{file}: {v} vs {volume}"
        );
        // Faces planes regroupées : la grande face de la plaque est une seule face.
        let faces = run(&mut t, "design.face.list", json!({"body": name}));
        let list = faces["faces"].as_array().expect("faces");
        let biggest = list
            .iter()
            .filter_map(|f| f["area"].as_f64())
            .fold(0.0, f64::max);
        assert!(biggest > 4500.0, "{file}: biggest face {biggest} mm²");
        assert!(
            (list.len() as u64) < r["bodies"][0]["triangles"].as_u64().expect("tris"),
            "{file}"
        );
        let check = run(&mut t, "design.check", json!({}));
        assert_eq!(check["ok"], true, "{file}: {check}");
        let mass = run(&mut t, "design.mass_properties", json!({}));
        assert_eq!(mass["bodies"][0]["material"], "pla", "{mass}");
    }
    // STL sans unité : lu en centimètres sur demande.
    let stl = dir.path().join("p.stl");
    let mut t = session();
    let r = run(&mut t, "design.import", json!({"path": stl, "unit": "cm"}));
    let v = r["bodies"][0]["volume_mm3"].as_f64().expect("volume");
    assert!((v - 1000.0 * volume).abs() < 1e-3 * volume, "{v}");
    // Maillage ouvert : refusé avec la raison.
    let open = dir.path().join("open.obj");
    std::fs::write(&open, "o Tri\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").expect("write");
    let e = poncelet_core::registry()
        .execute(
            &mut t,
            "design.import",
            json!({"path": open}),
            ExecOptions::default(),
        )
        .expect_err("open");
    assert!(e.to_string().contains("not a closed solid"), "{e}");
    let e = poncelet_core::registry()
        .execute(
            &mut t,
            "design.import",
            json!({"path": dir.path().join("p.3mf"), "unit": "cm"}),
            ExecOptions::default(),
        )
        .expect_err("unit");
    assert!(e.to_string().contains("carries its unit"), "{e}");
}
