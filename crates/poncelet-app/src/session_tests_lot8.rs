// Sessions complètes de la revue doc 19, lot 8 : cœur et reconstruction (R-115, R-801,
// R-807). Fichier propre au lot, inclus depuis `session_tests.rs`.

use super::*;
use crate::model::tests_support::plate_with_fillet;
use gustave_shell::ShellRequest;

/// Enters the sketch mode on the profile sketch of the plate; returns its name.
fn enter_plate_sketch(app: &mut App) -> String {
    let sketch = app
        .shell
        .host()
        .doc()
        .objects()
        .find(|o| o.kind == "sketch.sketch")
        .map(|o| o.name.clone())
        .expect("sketch");
    app.shell.select_by_name(&sketch);
    app.frame(Vec::new());
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.line");
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(app.wb().mode(), crate::workbench::Mode::Sketch);
    sketch
}

fn row(app: &App, name: &str) -> RowState {
    feature_rows(app.shell.host().doc())
        .into_iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("row {name}"))
        .state
}

// R-115 : tracer dans l'esquisse d'une pièce existante ne met pas la pièce en erreur au
// milieu du tracé ; l'aval garde son état et sa forme, « Terminer l'esquisse » rattrape.
#[test]
fn drawing_in_a_used_sketch_does_not_break_the_part_until_finished() {
    let mut app = App::new(plate_with_fillet());
    let sketch = enter_plate_sketch(&mut app);
    let bodies_before = crate::model::body_views(
        app.shell.host().doc(),
        &mut crate::model::MeshCache::default(),
    )
    .len();
    // Un segment isolé au milieu de la plaque : le contour n'est plus seulement fermé.
    app.shell.request(ShellRequest::Execute {
        op: "sketch.draw".into(),
        params: json!({"sketch": sketch, "shape": {"line": {"start": [-100, -100], "end": [-80, -60]}}}),
    });
    app.frame(Vec::new());
    app.frame(Vec::new());
    let doc = app.shell.host().doc();
    assert!(
        app.shell.host().errors().is_empty(),
        "{:?}",
        app.shell.host().errors()
    );
    assert_eq!(row(&app, "Fillet1"), RowState::Dirty);
    // La pièce reste affichée (forme d'avant).
    assert_eq!(
        crate::model::body_views(doc, &mut crate::model::MeshCache::default()).len(),
        bodies_before
    );
    // Terminer l'esquisse : l'aval est recalculé.
    app.shell.request(ShellRequest::Command(crate::workbench::FINISH_SKETCH));
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    assert_eq!(app.wb().mode(), crate::workbench::Mode::Model);
    assert!(app.shell.host().doc().deferred_root().is_none());
    assert_ne!(row(&app, "Fillet1"), RowState::Dirty);
}

// R-801 : une fonction calculée sans une fonction en erreur le dit dans l'arbre.
#[test]
fn a_feature_computed_without_a_failed_one_says_so_in_the_tree() {
    let mut host = plate_with_fillet();
    // Arête du bord d'un trou, présente avec ou sans le congé.
    let edges = host
        .execute("design.edge.list", json!({}), ExecOptions::default())
        .expect("edges")
        .result;
    let edge = edges["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .filter_map(|e| e["id"].as_str())
        .find(|e| e.starts_with("Plate/end & Plate/side[13"))
        .expect("hole edge")
        .to_string();
    host.execute(
        "design.chamfer",
        json!({"edges": [edge], "distance": "0.5 mm"}),
        ExecOptions::default(),
    )
    .expect("chamfer");
    host.execute(
        "core.property.set",
        json!({"object": "Fillet1", "key": "radius", "value": "-2 mm"}),
        ExecOptions::default(),
    )
    .expect("radius");
    let app = App::new(host);
    assert!(matches!(row(&app, "Fillet1"), RowState::Error(_)));
    let RowState::Bypassed(names) = row(&app, "Chamfer1") else {
        panic!("{:?}", row(&app, "Chamfer1"));
    };
    assert_eq!(names, "Fillet1");
}

// R-807 : en modification d'un congé, une arête de plus s'ajoute (une étape).
#[test]
fn editing_a_fillet_can_add_an_edge() {
    let mut app = App::new(plate_with_fillet());
    let at = row_center(&app, "Fillet1");
    app.frame(vec![Event::PointerMoved(at)]);
    for _ in 0..2 {
        app.button(at, true);
        app.button(at, false);
    }
    app.frame(Vec::new());
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("edit dialog");
    assert_eq!(d.edited(), Some("Fillet1"));
    let mut edges = d.draft_params()["edges"]
        .as_array()
        .cloned()
        .expect("edges");
    assert_eq!(edges.len(), 4);
    edges.push(json!("Plate/end & Plate/side[13:13]"));
    app.shell.update_dialog(&json!({ "edges": edges }), false);
    app.frame(Vec::new());
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("edit dialog");
    assert!(d.preview_document().is_some(), "{:?}", d.preview_error());
    let undo = app.shell.host().doc().undo_labels().len();
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo + 1);
    let doc = app.shell.host().doc();
    let f = doc.by_name("Fillet1").expect("fillet");
    match f.props.get("edges") {
        Some(gustave_document::Value::Json(serde_json::Value::Array(l))) => {
            assert_eq!(l.len(), 5)
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(row(&app, "Fillet1"), RowState::Ok);
}

/// Time (ms, median of 5) of one `sketch.draw` committed in sketch `name` — a small
/// circle at `at(k)`, inside the profile so that it stays valid and every downstream
/// feature really rebuilds — with or without the downstream deferred (R-115, R-808);
/// each draw is undone.
fn draw_ms(
    host: &mut gustave_shell::DocumentHost,
    name: &str,
    at: impl Fn(usize) -> [f64; 2],
    deferred: bool,
) -> f64 {
    let id = host.doc().by_name(name).expect("sketch").id;
    host.defer_dependants(deferred.then_some(id));
    host.wait_idle();
    let mut t: Vec<f64> = (0..5)
        .map(|k| {
            let t0 = std::time::Instant::now();
            host.execute(
                "sketch.draw",
                json!({"sketch": name, "shape": {"circle": {"center": at(k), "radius": 1}}}),
                ExecOptions::default(),
            )
            .expect("draw");
            assert!(host.errors().is_empty(), "{:?}", host.errors());
            let ms = t0.elapsed().as_secs_f64() * 1e3;
            host.undo().expect("undo");
            ms
        })
        .collect();
    host.defer_dependants(None);
    host.wait_idle();
    t.sort_by(f64::total_cmp);
    t[2]
}

// Mesure (release) : coût d'un trait validé dans une esquisse utilisée, sur la démo et
// sur une pièce de 22 fonctions, avec et sans report de l'aval.
// `cargo test --release -p poncelet-app lot8::measure -- --ignored --nocapture`
#[test]
#[ignore = "mesure de performance (release)"]
fn measure_sketch_draw_cost_with_deferred_downstream() {
    let mut demo = crate::demo::demo_host();
    let (a, b) = (
        draw_ms(&mut demo, "Profil", |k| [15.0 + 3.0 * k as f64, 10.0], false),
        draw_ms(&mut demo, "Profil", |k| [15.0 + 3.0 * k as f64, 10.0], true),
    );
    println!("perf demo: sketch.draw in « Profil » {a:.1} ms, deferred {b:.1} ms");
    let mut h = crate::demo::new_host(gustave_document::Document::new("perf"));
    let run = |h: &mut gustave_shell::DocumentHost, op: &str, p: serde_json::Value| {
        h.execute(op, p, ExecOptions::default()).expect(op);
    };
    run(&mut h, "sketch.create", json!({"name": "Base"}));
    run(
        &mut h,
        "sketch.rectangle",
        json!({"sketch": "Base", "corner": [0, 0], "width": "320 mm", "height": "200 mm"}),
    );
    run(
        &mut h,
        "design.extrude",
        json!({"profile": "Base", "distance": "20 mm"}),
    );
    for k in 0..20 {
        let name = format!("P{k}");
        run(
            &mut h,
            "design.sketch.create",
            json!({"name": name, "face": "Extrude1/end"}),
        );
        run(
            &mut h,
            "sketch.add_circle",
            json!({"sketch": name, "center": [15.0 + (k % 10) as f64 * 28.0, 30.0 + (k / 10) as f64 * 60.0], "radius": 6}),
        );
        run(
            &mut h,
            "design.extrude",
            json!({"profile": name, "distance": "5 mm", "direction": "reverse", "operation": "cut"}),
        );
    }
    let (a, b) = (
        draw_ms(&mut h, "Base", |k| [20.0 + 10.0 * k as f64, 170.0], false),
        draw_ms(&mut h, "Base", |k| [20.0 + 10.0 * k as f64, 170.0], true),
    );
    println!("perf 22 features: sketch.draw in « Base » {a:.1} ms, deferred {b:.1} ms");
}
