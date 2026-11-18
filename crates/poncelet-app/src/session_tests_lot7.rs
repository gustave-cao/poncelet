//! Headless sessions of the assembly (revue doc 19, lot 7): opening the part of an
//! occurrence, mates refusing a second face of the same occurrence, the assembly tree,
//! the insertion placed beside the others, drags executing only a successful preview,
//! the assembly check and the status bar.

use super::{App, row_center, toast_texts};
use egui::Event;
use serde_json::json;

/// Demo assembly in a temporary folder (removed by the guard).
struct DemoDir(std::path::PathBuf);

impl DemoDir {
    fn new(tag: &str) -> DemoDir {
        DemoDir(std::env::temp_dir().join(format!("poncelet-lot7-{tag}-{}", std::process::id())))
    }
}

impl Drop for DemoDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn demo_app(tag: &str) -> (App, DemoDir) {
    let dir = DemoDir::new(tag);
    let app = App::new(crate::demo::assembly_host(&dir.0).expect("demo assembly"));
    (app, dir)
}

/// Screen position of the first candidate whose pick (interfering bodies translucent, as in
/// the view) is `element` of the body `item`.
fn spot_on(
    app: &App,
    item: usize,
    candidates: &[gustave_viewport::Vec3],
    element: gustave_viewport::Element,
) -> Option<egui::Pos2> {
    let view = app.wb().view();
    let rect = view.last_rect()?;
    let frame = view.last_frame()?;
    let faded: Vec<String> = crate::model::part_views(app.shell.host().views())
        .and_then(|v| v.assembly.clone())
        .map(|a| {
            a.real_interferences()
                .flat_map(|i| {
                    [
                        format!("{}/{}", i.a, i.body_a),
                        format!("{}/{}", i.b, i.body_b),
                    ]
                })
                .collect()
        })
        .unwrap_or_default();
    let scene = gustave_viewport::Scene {
        items: app
            .wb()
            .bodies()
            .iter()
            .map(|b| {
                let mut it = gustave_viewport::SceneItem::solid(b.name.clone(), b.mesh.clone());
                if faded.contains(&b.name) {
                    it.style = gustave_viewport::ItemStyle::Translucent;
                }
                it
            })
            .collect(),
        lines: Vec::new(),
    };
    candidates.iter().find_map(|p| {
        let s = frame.project(*p)?;
        let hit = gustave_viewport::pick(
            &scene,
            frame,
            s.x,
            s.y,
            gustave_viewport::pick::EDGE_TOLERANCE_PX,
            gustave_viewport::PickFilter::default(),
        )?;
        (hit.pick.item == item && hit.pick.element == element)
            .then(|| egui::pos2(rect.left() + s.x as f32, rect.top() + s.y as f32))
    })
}

fn double_click(app: &mut App, at: egui::Pos2) {
    app.frame(vec![Event::PointerMoved(at)]);
    for _ in 0..2 {
        app.button(at, true);
        app.button(at, false);
    }
    app.frame(Vec::new());
    app.frame(Vec::new());
}

/// Pilote P-19: a scenario follows the part opened from an assembly in the same window
/// (`follow_parts`), as « Open » does: the « save changes? » question first when the
/// assembly is modified.
#[test]
fn an_opened_part_can_be_followed_in_the_same_window() {
    let (mut app, dir) = demo_app("follow");
    let at = row_center(&app, "Support2");
    double_click(&mut app, at);
    let path = dir.0.join("support.gustave");
    assert_eq!(app.wb().opened_parts(), std::slice::from_ref(&path));
    let ctx = app.ctx.clone();
    let modified = app.shell.host().is_modified();
    app.shell
        .guard_unsaved(&ctx, gustave_shell::GuardedAction::Open(path));
    if modified {
        assert!(app.shell.unsaved_prompt().is_some(), "question asked");
        app.shell
            .resolve_unsaved(&ctx, gustave_shell::UnsavedChoice::Discard);
    }
    for _ in 0..4 {
        app.frame(Vec::new());
        app.shell.wait_idle();
    }
    assert!(
        app.shell.host().display_name("").contains("support"),
        "{}",
        app.shell.host().display_name("")
    );
    assert!(app.shell.host().doc().by_name("Support2").is_none());
}

/// R-701: a double click on an occurrence opens its part (no empty edit dialog in
/// error); the context menu and the properties do the same through `OPEN_PART`.
#[test]
fn double_click_on_an_occurrence_opens_its_part() {
    let (mut app, dir) = demo_app("open");
    let at = row_center(&app, "Support2");
    double_click(&mut app, at);
    assert!(
        app.shell.dialog().is_none(),
        "no edit dialog: {:?}",
        app.shell.dialog().map(|d| d.op_id().to_string())
    );
    assert_eq!(app.wb().opened_parts(), [dir.0.join("support.gustave")]);
    // Commande « Ouvrir la pièce » (menu contextuel, propriétés) sur la sélection.
    let axe = app.shell.host().doc().by_name("Axe1").expect("axe").id;
    app.shell.request(gustave_shell::ShellRequest::Select(
        gustave_shell::Selection {
            object: Some(axe.to_string()),
            entity: None,
        },
    ));
    app.shell.request(gustave_shell::ShellRequest::Command(
        crate::workbench::OPEN_PART,
    ));
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(app.wb().opened_parts().len(), 2);
    assert_eq!(app.wb().opened_parts()[1], dir.0.join("axe.gustave"));
    // Fichier disparu : « Fichier introuvable », rien n'est ouvert.
    std::fs::remove_file(dir.0.join("axe.gustave")).expect("remove");
    app.shell.request(gustave_shell::ShellRequest::Command(
        crate::workbench::OPEN_PART,
    ));
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(app.wb().opened_parts().len(), 2);
    assert!(
        toast_texts(&app)
            .iter()
            .any(|t| t.starts_with("Fichier introuvable")),
        "{:?}",
        toast_texts(&app)
    );
    // L'occurrence ne s'édite plus par le dialogue d'insertion.
    assert!(crate::edit::edit_dialog(app.shell.host().doc(), "Support2").is_none());
}

/// R-702: the second side of a mate refuses a face of the occurrence already chosen
/// for the first side, at the click, and an edge click does not go to the 3D picks.
#[test]
fn a_mate_refuses_two_faces_of_the_same_occurrence() {
    use crate::dialogs::{PickEvent, mate_pick_refusal};
    use crate::workbench::{Picked, PickedKind};
    use poncelet_core::kernel_api::gustave_math::Point3;
    let ev = |body: &str, kind: PickedKind, name: &str| PickEvent {
        picked: Picked {
            body: body.into(),
            kind,
            name: name.into(),
        },
        point: None,
        face_uv: None,
        support: None,
    };
    let params = json!({"first": {"occurrence": "Support2", "face": "Plaque/end"}});
    let why = mate_pick_refusal(
        "second",
        &ev("Support2/Plaque", PickedKind::Face, "Plaque/start"),
        &params,
    )
    .expect("refused");
    assert!(why.contains("Support2"), "{why}");
    assert!(
        mate_pick_refusal(
            "second",
            &ev("Support1/Plaque", PickedKind::Face, "Plaque/end"),
            &params,
        )
        .is_none()
    );
    assert!(
        mate_pick_refusal(
            "second",
            &ev(
                "Support1/Plaque",
                PickedKind::Edge,
                "Plaque/end & Plaque/side"
            ),
            &params,
        )
        .is_some()
    );

    // Dans l'application : le clic refusé ne remplit pas le champ et ne part pas dans
    // la sélection 3D.
    let (mut app, _dir) = demo_app("mate");
    app.shell.request(gustave_shell::ShellRequest::Invoke {
        op: "design.mate".into(),
        params: params.clone(),
        preview: false,
    });
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(
        app.shell.dialog().expect("mate dialog").op_id(),
        "design.mate"
    );
    // Un point de la face du dessus de Support2 hors de Support1 (Support2 est
    // dessiné en arêtes : il interfère avec l'axe).
    let doc = app.shell.host().doc();
    let pose = poncelet_core::assembly::occurrence_pose(doc.by_name("Support2").expect("s2"))
        .expect("pose");
    let spots: Vec<gustave_viewport::Vec3> = (0..24)
        .map(|i| {
            let p = pose.apply_point(Point3::new(
                62.0 + f64::from(i % 6) * 3.0,
                31.0 + f64::from(i / 6) * 2.0,
                10.0,
            ));
            gustave_viewport::Vec3::new(p.x, p.y, p.z)
        })
        .collect();
    let s2 = app
        .wb()
        .bodies()
        .iter()
        .position(|b| b.name == "Support2/Plaque")
        .expect("support2 body");
    let top = app.wb().bodies()[s2]
        .mesh
        .face_index("Plaque/end")
        .expect("top face");
    let at = Some(&app)
        .and_then(|a| spot_on(a, s2, &spots, gustave_viewport::Element::Face(top)))
        .expect("visible top face of Support2");
    app.click(at);
    app.frame(Vec::new());
    assert!(app.wb().picks().is_empty());
    let d = app.shell.dialog().expect("mate dialog");
    assert!(d.draft_params()["second"].is_null(), "{}", d.draft_params());
    assert!(
        toast_texts(&app).iter().any(|t| t.contains("Support2")),
        "{:?}",
        toast_texts(&app)
    );
}

/// R-706: components, their occurrences and the mates have their own groups in the
/// tree (not under « Fonctions »), occurrences indented under their component.
#[test]
fn the_assembly_tree_groups_components_and_mates() {
    let (app, _dir) = demo_app("tree");
    let rect = |name: &str| {
        let id = app.shell.host().doc().by_name(name).expect(name).id;
        app.wb()
            .tree()
            .row_rects
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, r)| *r)
            .expect("row shown")
    };
    let support = rect("support");
    let s1 = rect("Support1");
    let s2 = rect("Support2");
    let axe = rect("axe");
    let axe1 = rect("Axe1");
    let mate = rect("Coaxiale1");
    // Composant, puis ses occurrences dessous ; puis l'autre composant ; puis les liaisons.
    assert!(support.top() < s1.top() && s1.top() < s2.top() && s2.top() < axe.top());
    assert!(axe.top() < axe1.top() && axe1.top() < mate.top());
    // Les rangées sont jointives dans un groupe (Support2 suit Support1 alors qu'il a
    // été inséré après l'axe).
    assert_eq!(s2.top(), s1.bottom());
    // Pas de groupe « Fonctions » vide dans un assemblage sans fonction.
    assert!(app.wb().tree().rows_top.is_none());
}

/// R-706: the bar position is translated between the shown feature rows and the
/// document rows.
#[test]
fn the_bar_position_skips_the_assembly_rows() {
    use crate::model::{FeatureRow, RowState};
    use crate::tree::{full_bar_of, shown_bar_of};
    let row = |name: &str, kind: &str| FeatureRow {
        id: gustave_document::ObjectId::new(),
        name: name.into(),
        kind: kind.into(),
        state: RowState::Ok,
        rolled_back: false,
        detail: None,
        parent: None,
        variant: None,
    };
    let all = vec![
        row("Import1", "design.import"),
        row("support", "design.component"),
        row("Support1", "design.occurrence"),
        row("Plan1", "design.plane"),
        row("Mate1", "design.mate"),
    ];
    let shown: Vec<FeatureRow> = vec![all[0].clone(), all[3].clone()];
    assert_eq!(shown_bar_of(&all, 5), 2);
    assert_eq!(shown_bar_of(&all, 3), 1);
    assert_eq!(full_bar_of(&all, &shown, 1), 3);
    assert_eq!(full_bar_of(&all, &shown, 2), 5);
}

/// R-708: a part inserted in an assembly is placed beside the existing occurrences
/// (no overlap) and the new occurrence (not its component) is selected.
#[test]
fn an_inserted_part_lands_beside_the_others_and_is_selected() {
    use poncelet_core::assembly::{component_of, occurrence_pose, world_bbox};
    let (mut app, dir) = demo_app("insert");
    let plate = dir.0.join("plaque.gustave");
    gustave_shell::host::save(crate::demo::demo_host().doc(), &plate).expect("save");
    // Par le dialogue d'insertion, comme depuis la barre d'outils.
    app.shell.request(gustave_shell::ShellRequest::Invoke {
        op: "design.occurrence.insert".into(),
        params: json!({"path": plate.display().to_string()}),
        preview: false,
    });
    app.frame(Vec::new());
    app.frame(Vec::new());
    app.shell.apply_dialog();
    app.frame(Vec::new());
    app.frame(Vec::new());
    let doc = app.shell.host().doc();
    let new = doc.by_name("plaque1").expect("occurrence plaque1");
    // Sélection sur l'occurrence créée.
    assert_eq!(
        app.shell.selection().object.as_deref(),
        Some(new.id.to_string().as_str()),
        "{:?}",
        toast_texts(&app)
    );
    let bbox = |name: &str| {
        let o = doc.by_name(name).expect(name);
        let data = component_of(doc, o.id).expect("component");
        world_bbox(&data, &occurrence_pose(o).expect("pose"))
    };
    let mine = bbox("plaque1");
    for other in ["Support1", "Support2", "Axe1"] {
        let b = bbox(other);
        let overlap = mine.min.x < b.max.x
            && b.min.x < mine.max.x
            && mine.min.y < b.max.y
            && b.min.y < mine.max.y
            && mine.min.z < b.max.z
            && b.min.z < mine.max.z;
        assert!(!overlap, "plaque1 {mine:?} overlaps {other} {b:?}");
    }
    // Chemin inexistant : code stable, chemin cité une seule fois.
    let mut s = poncelet_core::session(doc.clone(), "test");
    let e = poncelet_core::registry()
        .execute(
            &mut s,
            "design.occurrence.insert",
            json!({"path": "/nulle/part.gustave"}),
            gustave_api::ExecOptions::default(),
        )
        .expect_err("missing file");
    assert!(e.is(poncelet_core::codes::PART_NOT_FOUND), "{e}");
    assert_eq!(
        e.to_string().matches("/nulle/part.gustave").count(),
        1,
        "{e}"
    );
}

/// R-705: the assembly state and the status bar agree — an interference is a problem
/// counted by the workbench (clickable in the status bar), degrees of freedom alone
/// are the normal (orange) state; plurals are agreed.
#[test]
fn assembly_problems_reach_the_status_bar() {
    use crate::model::AssemblySeverity;
    use gustave_shell::Workbench;
    let (app, _dir) = demo_app("status");
    let a = crate::model::part_views(app.shell.host().views())
        .and_then(|v| v.assembly.clone())
        .expect("assembly view");
    assert_eq!(a.severity(), AssemblySeverity::Problem);
    let summary = a.summary();
    assert!(summary.contains("3 degrés de liberté"), "{summary}");
    assert!(summary.contains("1 interférence :"), "{summary}");
    assert!(!summary.contains("(s)"), "{summary}");
    let problems = app.wb().problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    let axe = app.shell.host().doc().by_name("Axe1").expect("axe").id;
    assert_eq!(problems[0].0, axe.to_string());
    assert!(problems[0].1.contains("Axe1 ∩ Support2"), "{problems:?}");
    // Sans interférence : orange (degrés de liberté), plus de problème.
    let mut quiet = (*a).clone();
    quiet.interferences.clear();
    assert_eq!(quiet.severity(), AssemblySeverity::Free);
    assert_eq!(crate::model::dof_text(1), "1 degré de liberté");
}

/// R-707: « Vérifier » checks the assembly — interferences and missing part files make
/// `ok` false.
#[test]
fn checking_an_assembly_finds_interferences_and_missing_parts() {
    let (app, dir) = demo_app("check");
    let check = |doc: &gustave_document::Document| {
        let mut s = poncelet_core::session(doc.clone(), "test");
        poncelet_core::registry()
            .execute(
                &mut s,
                "design.check",
                json!({}),
                gustave_api::ExecOptions::default(),
            )
            .expect("check")
            .result
    };
    let r = check(app.shell.host().doc());
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!(r["occurrences"], 3, "{r}");
    assert_eq!(r["interferences"].as_array().map(Vec::len), Some(1), "{r}");
    assert_eq!(r["interferences"][0]["a"], "Axe1");
    assert!(r.get("missing_parts").is_none(), "{r}");
    std::fs::remove_file(dir.0.join("axe.gustave")).expect("remove");
    let r = check(app.shell.host().doc());
    assert_eq!(r["missing_parts"][0]["component"], "axe", "{r}");
}

/// R-704: the interference, import and export dialogs are dedicated and in French —
/// no generic form, the default tolerance written as shown (0,01 mm, not 0).
#[test]
fn assembly_import_and_export_dialogs_are_dedicated() {
    let (mut app, _dir) = demo_app("dialogs");
    // Lot H1 (R-1506) : en assemblage, « Importer » ouvre l'insertion (composant).
    for (op, opened, title) in [
        (
            "design.interference",
            "design.interference",
            "Interférences entre pièces",
        ),
        (
            "design.import",
            "design.occurrence.insert",
            "Insérer une pièce",
        ),
        (
            "design.export",
            "design.export",
            "Exporter (STEP, STL, 3MF, OBJ, glTF)",
        ),
        ("design.mate", "design.mate", "Liaison entre deux pièces"),
        (
            "design.occurrence.insert",
            "design.occurrence.insert",
            "Insérer une pièce",
        ),
        (
            "design.occurrence.move",
            "design.occurrence.move",
            "Déplacer une occurrence",
        ),
    ] {
        assert!(crate::dialogs::DEDICATED.contains(&op), "{op}");
        app.shell.request(gustave_shell::ShellRequest::Invoke {
            op: op.into(),
            params: json!({}),
            preview: false,
        });
        app.frame(Vec::new());
        app.frame(Vec::new());
        let d = app.shell.dialog().expect("dialog");
        assert_eq!(d.op_id(), opened);
        assert_eq!(d.title(), title, "{op}");
        app.frame(vec![super::key(egui::Key::Escape, egui::Modifiers::NONE)]);
        app.frame(Vec::new());
    }
    // Tolérance par défaut écrite telle qu'affichée.
    app.shell.request(gustave_shell::ShellRequest::Invoke {
        op: "design.interference".into(),
        params: json!({}),
        preview: false,
    });
    app.frame(Vec::new());
    app.frame(Vec::new());
    let d = app.shell.dialog().expect("dialog");
    assert_eq!(d.draft_params()["tolerance"], 0.01, "{}", d.draft_params());
}
