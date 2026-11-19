// Sessions complètes de la revue doc 19, vague de contrôle, lot A (régressions et
// bloquants, R-1101 à R-1107). Fichier propre au lot, inclus depuis `session_tests.rs`.

use super::*;
use gustave_shell::ShellRequest;

/// Temporary folder removed by the guard.
struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let p = std::env::temp_dir().join(format!("poncelet-vagueA-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&p).expect("temp dir");
        TempDir(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn invoke(app: &mut App, op: &str, params: serde_json::Value) {
    app.shell.request(ShellRequest::Invoke {
        op: op.into(),
        params,
        preview: false,
    });
    app.frame(Vec::new());
    app.frame(Vec::new());
}

/// Number fields of a parameters schema (`"type": "number"` or `"integer"`).
fn number_fields(schema: &serde_json::Value) -> Vec<String> {
    let form = gustave_widgets::form::FormModel::from_schema(schema);
    form.fields
        .iter()
        .filter(|f| {
            matches!(
                f.kind,
                gustave_widgets::form::FieldKind::Number | gustave_widgets::form::FieldKind::Integer
            )
        })
        .map(|f| f.name.clone())
        .collect()
}

// R-1102 : aucun défaut de schéma n'arrive en chaîne dans les paramètres d'un dialogue
// (le défaut décimal s'affichait « 0,01 » et devenait la chaîne "0,01").
#[test]
fn no_schema_default_reaches_the_parameters_as_a_string() {
    let app = App::new(plate_host());
    let registry = app.shell.host().registry().clone();
    let mut checked = 0;
    for spec in registry.specs() {
        let numbers = number_fields(&spec.params_schema);
        if numbers.is_empty() {
            continue;
        }
        let d = gustave_shell::OpDialog::new(spec, &json!({}));
        let draft = d.draft_params();
        for n in &numbers {
            if let Some(v) = draft.get(n) {
                assert!(v.is_number(), "{} : {n} = {v}", spec.id);
                checked += 1;
            }
        }
    }
    assert!(checked > 0, "at least one number default");
}

const TETRA_STL: &str = "solid t
facet normal 0 0 -1
outer loop
vertex 0 0 0
vertex 0 10 0
vertex 10 0 0
endloop
endfacet
facet normal 0 -1 0
outer loop
vertex 0 0 0
vertex 10 0 0
vertex 0 0 10
endloop
endfacet
facet normal -1 0 0
outer loop
vertex 0 0 0
vertex 0 0 10
vertex 0 10 0
endloop
endfacet
facet normal 1 1 1
outer loop
vertex 10 0 0
vertex 0 10 0
vertex 0 0 10
endloop
endfacet
endsolid t
";

// R-1102 : l'import STL depuis le dialogue n'est plus bloqué par la tolérance masquée.
#[test]
fn stl_import_from_the_dialog_is_not_blocked() {
    let dir = TempDir::new("stl");
    let path = dir.0.join("t.stl");
    std::fs::write(&path, TETRA_STL).expect("stl");
    let mut app = App::new(plate_host());
    // Parcours du testeur : dialogue ouvert sans fichier (la tolérance des STEP s'y
    // écrit, affichée « 0,01 »), puis choix d'un STL, qui masque ce champ.
    invoke(&mut app, "design.import", json!({}));
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    app.shell
        .update_dialog(&json!({"path": path.to_string_lossy()}), true);
    for _ in 0..4 {
        app.frame(Vec::new());
    }
    let d = app.shell.dialog().expect("dialog");
    assert_eq!(d.op_id(), "design.import");
    let draft = d.draft_params();
    assert!(
        draft.get("tolerance").is_none_or(serde_json::Value::is_number),
        "{draft}"
    );
    assert_eq!(d.blocked(), None, "{draft}");
    app.frame(vec![key(egui::Key::Enter, Modifiers::NONE)]);
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    assert!(app.shell.dialog().is_none(), "applied");
    assert!(
        app.shell
            .host()
            .doc()
            .objects()
            .any(|o| o.kind == "design.import"),
        "an imported object"
    );
}

// R-1105 : Échap sur « Abandonner … en cours ? » vaut « Continuer » : la question se
// ferme, le dialogue modifié reste ouvert avec sa saisie. Entrée n'applique pas non plus
// le dialogue de dessous.
#[test]
fn escape_on_the_abandon_question_continues() {
    let mut app = App::new(plate_host());
    app.shell.run_entry(&app.ctx.clone(), "design.fillet");
    app.frame(Vec::new());
    app.frame(Vec::new());
    app.shell.update_dialog(&json!({"radius": "3 mm"}), false);
    app.frame(Vec::new());
    for k in [egui::Key::Escape, egui::Key::Enter] {
        app.shell.run_entry(&app.ctx.clone(), "design.chamfer");
        app.frame(Vec::new());
        app.frame(Vec::new());
        assert_eq!(app.shell.pending_replacement(), Some("design.chamfer"));
        let undo = app.shell.host().doc().undo_labels().len();
        app.frame(vec![key(k, Modifiers::NONE)]);
        app.frame(Vec::new());
        assert!(
            app.shell.pending_replacement().is_none() || k == egui::Key::Enter,
            "{k:?}: the question is answered"
        );
        let d = app.shell.dialog().expect("the fillet dialog stays");
        assert_eq!(d.op_id(), "design.fillet", "{k:?}");
        assert_eq!(d.draft_params()["radius"], "3 mm", "{k:?}");
        assert_eq!(app.shell.host().doc().undo_labels().len(), undo, "{k:?}");
        app.shell.resolve_replacement(false);
        app.frame(Vec::new());
    }
}

// R-1104 : une esquisse libre sur YZ ou sur une face est dessinée sur son support, pas à
// plat sur XY (repère tiré du support de l'esquisse elle-même).
#[test]
fn free_sketches_off_xy_are_drawn_on_their_support() {
    let mut h = plate_host();
    for (op, p) in [
        ("design.sketch.create", json!({"name": "Side", "plane": "YZ"})),
        (
            "sketch.add_circle",
            json!({"sketch": "Side", "center": [10, 5], "radius": 4}),
        ),
        (
            "design.sketch.create",
            json!({"name": "Top", "face": "Plate/end"}),
        ),
        (
            "sketch.add_circle",
            json!({"sketch": "Top", "center": [3, 2], "radius": 2}),
        ),
        (
            "sketch.draw",
            json!({"sketch": "Top", "shape": {"point": {"at": [5, 5]}}}),
        ),
    ] {
        h.execute(op, p, ExecOptions::default()).expect(op);
    }
    let doc = h.doc();
    let hidden = std::collections::HashSet::new();
    let lines = crate::model::sketch_lines(doc, None, [0; 4], [255; 4], &hidden);
    let side = doc.by_name("Side").expect("Side").id;
    let top = doc.by_name("Top").expect("Top").id;
    assert!(!crate::model::sketch_placement(doc, side).1, "free");
    // Side : plan YZ (x = 0) ; Top : face supérieure de la plaque (z = 8).
    let (fs, _) = crate::model::sketch_placement(doc, side);
    assert!(
        fs.normal.x.abs() > 0.99,
        "{fs:?} {:?} {:?}",
        doc.by_name("Side").map(|o| &o.props),
        doc.outputs(side).map(|o| o.keys().collect::<Vec<_>>())
    );
    let (ft, _) = crate::model::sketch_placement(doc, top);
    assert!((ft.origin.z - 8.0).abs() < 1e-9, "{ft:?}");
    let on_yz = lines
        .iter()
        .filter(|l| l.points.iter().all(|p| p.x.abs() < 1e-9))
        .count();
    let on_top = lines
        .iter()
        .filter(|l| l.points.iter().all(|p| (p.z - 8.0).abs() < 1e-9))
        .count();
    assert_eq!(on_yz + on_top, lines.len(), "every line on its support");
    assert!(on_yz >= 1 && on_top >= 3, "{on_yz} {on_top}");
    // Points de l'esquisse sur la face : à z = 8.
    let pts = crate::model::sketch_points_3d(doc, &hidden);
    let p = pts.iter().find(|p| p.sketch == "Top").expect("point of Top");
    assert!((p.position.z - 8.0).abs() < 1e-9, "{:?}", p.position);
}

// R-1103 (régression de R-203) : dans la vue en perspective de l'application, un clic sur
// une arête verticale du bord de la plaque (y compris celle bordée de deux faces visibles)
// la prend, en filtre Tout et en filtre Arêtes ; les arêtes retenues par un dialogue
// restent surlignées.
#[test]
fn outer_edges_are_picked_and_retained_edges_highlighted() {
    use crate::workbench::SelFilter;
    for filter in [SelFilter::All, SelFilter::Edges] {
        let mut app = App::new(plate_host());
        app.shell.workbench_mut().set_filter(filter);
        app.frame(Vec::new());
        let mesh = app.wb().bodies()[0].mesh.clone();
        let b = mesh.bounds();
        // Arêtes verticales des quatre coins extérieurs.
        let corners: Vec<(String, Vec3)> = mesh
            .edges
            .iter()
            .filter_map(|e| {
                let p: Vec<Vec3> = e.points.iter().map(|q| Vec3::from_f32(*q)).collect();
                let (a, z) = (*p.first()?, *p.last()?);
                let vertical = (a.x - z.x).abs() < 1e-6 && (a.y - z.y).abs() < 1e-6;
                let corner = [b.min.x, b.max.x].iter().any(|x| (a.x - x).abs() < 1e-3)
                    && [b.min.y, b.max.y].iter().any(|y| (a.y - y).abs() < 1e-3);
                (vertical && corner && !e.name.is_empty()).then(|| (e.name.clone(), a.lerp(z, 0.5)))
            })
            .collect();
        assert_eq!(corners.len(), 4, "{corners:?}");
        let mut picked = 0;
        for (name, mid) in &corners {
            let at = app.screen_of(*mid);
            app.click(at);
            if app
                .wb()
                .picks()
                .first()
                .is_some_and(|p| p.kind == PickedKind::Edge && p.name == *name)
            {
                picked += 1;
            }
        }
        // Vue iso : trois arêtes de coin visibles (deux de silhouette, une intérieure).
        assert!(picked >= 3, "{filter:?}: {picked} corner edges picked");
    }
    // Arêtes retenues par le chanfrein : surlignées dans la vue.
    let mut host = plate_host();
    let edges = vertical_edges(&mut host);
    let mut app = App::new(host);
    invoke(&mut app, "design.chamfer", json!({}));
    app.shell
        .update_dialog(&json!({"target": "Plate", "edges": edges}), false);
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    let mesh = app.wb().bodies()[0].mesh.clone();
    let hl = app.wb().last_highlight();
    for e in &edges {
        let Some(i) = mesh.edge_index(e) else { continue };
        assert!(
            hl.selected
                .iter()
                .any(|p| p.element == Element::Edge(i)),
            "{e} highlighted: {hl:?}"
        );
    }
}

// Pilote P-16 : le vidage du pilote liste les arêtes surlignées et l'élément survolé, avec
// son point 3D.
#[test]
fn script_state_lists_highlighted_and_hovered_elements() {
    let mut host = plate_host();
    let edges = vertical_edges(&mut host);
    let mut app = App::new(host);
    invoke(&mut app, "design.chamfer", json!({}));
    app.shell
        .update_dialog(&json!({"target": "Plate", "edges": edges}), false);
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    let state = app.wb().script_state();
    let line = state
        .iter()
        .find(|l| l.starts_with("viewport.highlighted: "))
        .expect("highlighted line");
    for e in &edges {
        assert!(line.contains(&format!("Plate · {e}")), "{e}: {line}");
    }
    // Survol du milieu d'une arête retenue : son nom et un point proche.
    let mesh = app.wb().bodies()[0].mesh.clone();
    let mid = edges.iter().find_map(|e| {
        let i = mesh.edge_index(e)?;
        let p: Vec<Vec3> = mesh.edges[i as usize]
            .points
            .iter()
            .map(|q| Vec3::from_f32(*q))
            .collect();
        Some(p.first()?.lerp(*p.last()?, 0.5))
    });
    let mid = mid.expect("an edge");
    let at = app.screen_of(mid);
    app.frame(vec![Event::PointerMoved(at)]);
    app.frame(Vec::new());
    let state = app.wb().script_state();
    let hover = state
        .iter()
        .find(|l| l.starts_with("viewport.hover_point: "))
        .expect("hover line");
    assert!(hover.contains(" at ["), "{hover}");
    assert!(hover.contains("Plate"), "{hover}");
}

/// Shaft Ø11 threaded M10 brought to size (`Thread1`) through the dialog.
fn sized_thread_app() -> App {
    let mut app = thread_dialog_on_side(shaft_host_r(5.5), 5.5);
    let params = dialog_params(&app);
    assert_eq!(params["designation"], "M10x1.5", "{params}");
    assert_eq!(params["sizing"], true, "{params}");
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    app
}

fn open_edit(app: &mut App, object: &str) {
    app.shell.request(ShellRequest::Edit(object.into()));
    for _ in 0..4 {
        app.frame(Vec::new());
    }
    let d = app.shell.dialog().expect("edit dialog");
    assert_eq!(d.edited(), Some(object));
}

// R-1101 : « Modifier… » un filetage mis aux cotes : la face se lit (pas la liste
// sérialisée), la mesure et les propositions reviennent, Valider est possible.
#[test]
fn editing_a_sized_thread_reads_its_face_and_measures_it() {
    let mut app = sized_thread_app();
    open_edit(&mut app, "Thread1");
    let d = app.shell.dialog().expect("dialog");
    let draft = d.draft_params();
    assert!(draft["face"].is_string(), "{draft}");
    assert!(
        !draft["face"].as_str().unwrap_or("").starts_with('['),
        "{draft}"
    );
    // Mesure de la face d'entrée (Ø11, extérieure) malgré la mise aux cotes.
    match app.wb().thread_face_measure() {
        Some(Ok(f)) => {
            assert!((f.diameter_mm - 11.0).abs() < 1e-6, "{}", f.diameter_mm);
            assert!(!f.internal);
        }
        other => panic!("measure: {other:?}"),
    }
    // Rien de changé : pas de blocage.
    assert_eq!(d.blocked(), None, "{draft}");
    // M12 : nouvelle désignation, une étape d'annulation, le filetage suit.
    let undo = app.shell.host().doc().undo_labels().len();
    app.shell
        .update_dialog(&json!({"designation": "M12x1.75"}), true);
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    let d = app.shell.dialog().expect("dialog");
    assert_eq!(d.blocked(), None, "{}", d.draft_params());
    app.shell.apply_dialog();
    app.frame(Vec::new());
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let doc = app.shell.host().doc();
    assert_eq!(doc.undo_labels().len(), undo + 1);
    let t = doc.by_name("Thread1").expect("Thread1");
    assert!(
        app.shell.host().errors().is_empty(),
        "{:?}",
        app.shell.host().errors()
    );
    match doc.outputs(t.id).and_then(|o| o.get("threads")) {
        Some(gustave_document::Value::Json(j)) => assert!(
            j[0]["designation"]
                .as_str()
                .is_some_and(|d| d.starts_with("M12x1.75")),
            "{j}"
        ),
        other => panic!("threads: {other:?}"),
    }
}
