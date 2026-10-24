// Sessions sans fenêtre de la vague de contrôle, lot D (revue doc 19) : fichiers,
// assemblage, filetage cosmétique, mise en page. Fichier propre au lot (inclus depuis
// session_tests.rs).

use super::{App, toast_texts};
use gustave_api::ExecOptions;
use gustave_document::Document;
use serde_json::json;

/// Temporary folder removed by the guard.
struct TmpDir(std::path::PathBuf);

impl TmpDir {
    fn new(tag: &str) -> TmpDir {
        let d = std::env::temp_dir().join(format!("poncelet-vagueD-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("tmp dir");
        TmpDir(d)
    }
}

impl Drop for TmpDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Plate saved as `plaque.gustave` in `dir`.
fn saved_plate(dir: &std::path::Path) -> std::path::PathBuf {
    let plate = dir.join("plaque.gustave");
    gustave_shell::host::save(crate::demo::demo_host().doc(), &plate).expect("save");
    plate
}

fn draft(app: &App) -> serde_json::Value {
    app.shell.dialog().expect("dialog").draft_params().clone()
}

/// R-1136 : la première pièce insérée est fixée (case cochée, écrite dans les
/// paramètres), les suivantes sont libres ; le dossier listé suit le fichier tapé.
#[test]
fn the_first_inserted_part_is_fixed_and_the_next_ones_are_free() {
    use poncelet_core::assembly::is_fixed;
    let dir = TmpDir::new("insert");
    let plate = saved_plate(&dir.0);
    let mut app = App::new(crate::demo::new_host(Document::new("")));
    for (round, fixed) in [(1, true), (2, false)] {
        app.shell.request(gustave_shell::ShellRequest::Invoke {
            op: "design.occurrence.insert".into(),
            params: json!({"path": plate.display().to_string()}),
            preview: false,
        });
        app.frame(Vec::new());
        app.frame(Vec::new());
        assert_eq!(draft(&app)["fixed"], json!(fixed), "round {round}");
        app.shell.apply_dialog();
        app.frame(Vec::new());
        app.frame(Vec::new());
        let doc = app.shell.host().doc();
        let o = doc
            .by_name(&format!("plaque{round}"))
            .unwrap_or_else(|| panic!("plaque{round}: {:?}", toast_texts(&app)));
        assert_eq!(is_fixed(o), fixed, "plaque{round}");
    }
    // Dossier proposé : celui du fichier tapé, sinon le dernier parcouru, sinon le
    // dossier du document.
    let other = std::path::Path::new("/nulle/part");
    assert_eq!(
        crate::dialogs::insert_folder(&plate.display().to_string(), None, Some(other)),
        Some(dir.0.clone())
    );
    assert_eq!(
        crate::dialogs::insert_folder("", Some(&dir.0), Some(other)),
        Some(dir.0.clone())
    );
    assert_eq!(
        crate::dialogs::insert_folder("absent/x.gustave", None, Some(other)),
        Some(other.to_path_buf())
    );
}

/// `path` written relative to the current folder (`../..` up to the root).
fn relative_to_cwd(path: &std::path::Path) -> std::path::PathBuf {
    let cwd = std::env::current_dir().expect("cwd");
    let mut rel = std::path::PathBuf::new();
    for _ in cwd.components().skip(1) {
        rel.push("..");
    }
    rel.join(path.strip_prefix("/").expect("absolute temp dir"))
}

/// R-1138 : un document ouvert par un chemin relatif propose des chemins absolus
/// (export dans son dossier).
#[test]
fn a_document_opened_by_a_relative_path_proposes_absolute_paths() {
    let dir = TmpDir::new("relative");
    let abs = std::fs::canonicalize(&dir.0).expect("canonical");
    let mut host = crate::demo::new_host(Document::new(""));
    host.execute(
        "design.plate",
        json!({"width": 60, "height": 40, "thickness": "8 mm", "hole_diameter": "6 mm"}),
        ExecOptions::default(),
    )
    .expect("plate");
    let rel = relative_to_cwd(&abs.join("plaque.gustave"));
    assert!(rel.is_relative());
    host.save(Some(&rel)).expect("save");
    let mut app = App::new(host);
    app.shell.run_entry(&app.ctx, "design.export");
    app.frame(Vec::new());
    let path = draft(&app)["path"].as_str().unwrap_or_default().to_string();
    assert_eq!(path, abs.join("plaque.step").display().to_string());
}

/// Centres (x, y) of the cosmetic rings drawn for the current bodies, rounded to 0.1 mm.
fn ring_centres(app: &App) -> std::collections::BTreeSet<(i64, i64)> {
    let bodies: Vec<_> = app
        .wb()
        .bodies()
        .iter()
        .map(|b| (b.name.clone(), b.mesh.clone()))
        .collect();
    crate::model::cosmetic_thread_lines(app.shell.host().doc(), &bodies, [0, 0, 0, 255])
        .iter()
        .map(|l| {
            let n = l.points.len() as f64 - 1.0;
            let (x, y) = l.points[..l.points.len() - 1]
                .iter()
                .fold((0.0, 0.0), |a, p| (a.0 + p.x / n, a.1 + p.y / n));
            ((x * 10.0).round() as i64, (y * 10.0).round() as i64)
        })
        .collect()
}

/// Block with a tapped hole at two positions, then, when `downstream` is set, a fillet
/// of the block's vertical edges (in the history after the hole).
fn tapped_block(downstream: bool) -> gustave_shell::DocumentHost {
    let mut host = crate::demo::new_host(Document::new(""));
    let run = |h: &mut gustave_shell::DocumentHost, op: &str, p: serde_json::Value| {
        h.execute(op, p, ExecOptions::default())
            .unwrap_or_else(|e| panic!("{op}: {e}"));
    };
    run(&mut host, "sketch.create", json!({"name": "Sketch1"}));
    run(
        &mut host,
        "sketch.rectangle",
        json!({"sketch": "Sketch1", "corner": [0, 0], "width": "60 mm", "height": "40 mm"}),
    );
    run(
        &mut host,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "20 mm"}),
    );
    let edges = crate::model::tests_support::vertical_edges(&mut host);
    run(
        &mut host,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[15, 20], [45, 20]],
               "hole_type": "tapped", "size": "M6", "depth": "12 mm"}),
    );
    if downstream {
        run(
            &mut host,
            "design.fillet",
            json!({"edges": edges, "radius": "2 mm"}),
        );
        run(
            &mut host,
            "design.chamfer",
            json!({"faces": ["Extrude1/end"], "distance": "0.5 mm"}),
        );
        run(
            &mut host,
            "design.hole",
            json!({"face": "Extrude1/end", "positions": [[30, 10]], "diameter": "4 mm",
                   "extent": "through_all"}),
        );
        // Poche en aval : le booléen renomme les faces du corps (`in0(Hole1/…)`).
        run(&mut host, "sketch.create", json!({"name": "Pocket"}));
        run(
            &mut host,
            "sketch.rectangle",
            json!({"sketch": "Pocket", "corner": [25, 25], "width": "10 mm", "height": "10 mm"}),
        );
        run(
            &mut host,
            "design.extrude",
            json!({"profile": "Pocket", "distance": "3 mm", "plane_offset": "20 mm",
                   "direction": "reverse", "operation": "cut", "target": "Extrude1"}),
        );
    }
    host
}

/// R-1142 : un perçage taraudé à deux positions a ses anneaux sur les deux trous, et
/// les garde après un congé en aval.
#[test]
fn cosmetic_rings_on_every_tapped_hole_and_after_a_fillet() {
    let app = App::new(tapped_block(false));
    let centres = ring_centres(&app);
    assert!(
        centres.contains(&(150, 200)) && centres.contains(&(450, 200)),
        "{centres:?}"
    );
    let app = App::new(tapped_block(true));
    let names = &app.wb().bodies()[0].mesh.face_names;
    assert!(
        names.iter().any(|n| n.contains("in0(Hole1/rev[1:4])")),
        "{names:?}"
    );
    assert_eq!(ring_centres(&app), centres);
}


/// R-1141 : le clic droit sur une ligne de l'arbre la sélectionne ; « Placer la barre
/// de reprise ici » n'est proposé que pour les fonctions.
#[test]
fn right_click_in_the_tree_selects_the_row() {
    use egui::{Event, Modifiers, PointerButton};
    let dir = TmpDir::new("rightclick");
    let mut app = App::new(crate::demo::assembly_host(&dir.0).expect("demo assembly"));
    let doc = app.shell.host().doc();
    let mate = doc
        .objects()
        .find(|o| o.kind == poncelet_core::assembly::MATE_KIND)
        .expect("mate")
        .name
        .clone();
    let axe = doc.by_name("Axe1").expect("Axe1").id;
    app.click(super::row_center(&app, &mate));
    assert_ne!(
        app.shell.selection().object.as_deref(),
        Some(axe.to_string().as_str())
    );
    let at = super::row_center(&app, "Axe1");
    app.frame(vec![Event::PointerMoved(at)]);
    for pressed in [true, false] {
        app.frame(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    app.frame(Vec::new());
    assert_eq!(
        app.shell.selection().object.as_deref(),
        Some(axe.to_string().as_str())
    );
    assert!(!crate::tree::offers_roll_here(
        poncelet_core::assembly::OCCURRENCE_KIND
    ));
    assert!(!crate::tree::offers_roll_here(
        poncelet_core::assembly::MATE_KIND
    ));
    assert!(crate::tree::offers_roll_here("design.extrude"));
}
