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

/// R-1151 : le bandeau d'état de l'assemblage s'empile au-dessus de l'encadré de tâche.
#[test]
fn the_assembly_banner_stays_above_the_task_box() {
    use egui::{Rect, pos2};
    let view = Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 700.0));
    let task = Rect::from_min_max(pos2(200.0, 650.0), pos2(800.0, 690.0));
    let bottom = crate::workbench::assembly_banner_bottom(view, Some(task));
    // Fond du bandeau (5 px de marge) au-dessus de l'encadré.
    assert!(bottom + 5.0 < task.top(), "{bottom}");
    assert_eq!(crate::workbench::assembly_banner_bottom(view, None), 670.0);
}

/// R-1144 : l'onglet Paramètres garde la largeur du panneau (la vue 3D ne recule pas) ;
/// définition circulaire et mot réservé sont expliqués à la ligne.
#[test]
fn the_parameter_tab_keeps_the_panel_width_and_explains_refusals() {
    let mut app = App::new(crate::demo::demo_host());
    let left = |app: &App| app.wb().view().last_rect().expect("view").left();
    let before = left(&app);
    app.shell.workbench_mut().show_parameters(true);
    for _ in 0..4 {
        app.frame(Vec::new());
    }
    assert!(
        (left(&app) - before).abs() < 1.0,
        "panel grew from {before} to {}",
        left(&app)
    );
    let doc = app.shell.host().doc();
    let e = crate::params_panel::check_parameter_value(doc, "largeur", "largeur + 1 mm", "mm")
        .expect_err("circular");
    assert_eq!(e, "Définition circulaire : largeur dépend de lui-même");
    let e = crate::params_panel::rename_error(doc, "largeur", "pi").expect("reserved");
    assert!(e.contains("réservé"), "{e}");
    assert!(crate::params_panel::rename_error(doc, "largeur", "L").is_none());
}

/// Texts painted in one frame of `width` × 800.
fn painted_at(app: &mut App, width: f32) -> Vec<String> {
    fn walk(shape: &egui::Shape, texts: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => texts.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, texts)),
            _ => {}
        }
    }
    let mut texts = Vec::new();
    // Quelques images : les largeurs du ruban se mesurent d'image en image.
    for _ in 0..6 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(width, 800.0),
            )),
            ..egui::RawInput::default()
        };
        app.shell.wait_idle();
        let shell = &mut app.shell;
        let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
        out.textures_delta.clear();
        app.shell.wait_idle();
        texts.clear();
        for c in &out.shapes {
            walk(&c.shape, &mut texts);
        }
    }
    texts
}

/// R-1143 : le ruban ne coupe jamais un libellé. Ruban à onglets (ADR-0041) et boutons à
/// menu (ADR-0042) : à 1280 px, l'onglet Solide montre tous ses boutons avec leurs
/// libellés, rien n'est replié ; dans une fenêtre plus étroite, ses derniers groupes se
/// replient en boutons à menu titrés, les premiers gardent leurs libellés.
#[test]
fn the_ribbon_never_cuts_a_label() {
    let mut app = App::new(crate::demo::demo_host());
    let wide = painted_at(&mut app, 1280.0);
    for t in [
        "Nouvelle esquisse",
        "Extrusion",
        "Révolution",
        "Perçage",
        "Élément",
        "Congé",
        "Coque",
        "Supprimer",
        "Répétition",
        "Plan",
    ] {
        assert!(wide.iter().any(|s| s == t), "{t} in {wide:?}");
    }
    assert!(!wide.iter().any(|s| s.ends_with('▾')), "{wide:?}");
    let mut width = 1000.0;
    let narrow = loop {
        let texts = painted_at(&mut app, width);
        if texts
            .iter()
            .any(|s| s.starts_with("Construire") && s.ends_with('▾'))
            || width < 400.0
        {
            break texts;
        }
        width -= 50.0;
    };
    assert!(
        narrow
            .iter()
            .any(|s| s.starts_with("Construire") && s.ends_with('▾')),
        "{narrow:?}"
    );
    for t in ["Extrusion", "Perçage"] {
        assert!(narrow.iter().any(|s| s == t), "{t} in {narrow:?}");
    }
    for texts in [&wide, &narrow] {
        let cut: Vec<&String> = texts
            .iter()
            .filter(|s| s.ends_with('…') && s.chars().count() <= 8)
            .collect();
        assert!(cut.is_empty(), "{cut:?}");
    }
}

/// Pilote P-18 : ruban replié en icônes seules (fenêtre étroite) : chaque bouton garde
/// son libellé entier comme nom accessible.
#[test]
fn icon_only_ribbon_buttons_keep_their_accessible_names() {
    let mut app = App::new(crate::demo::demo_host());
    app.ctx.enable_accesskit();
    let mut names = Vec::new();
    let mut painted = Vec::new();
    for _ in 0..16 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(300.0, 800.0),
            )),
            ..egui::RawInput::default()
        };
        app.shell.wait_idle();
        let shell = &mut app.shell;
        let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
        out.textures_delta.clear();
        app.shell.wait_idle();
        names = out
            .platform_output
            .accesskit_update
            .map(|u| {
                u.nodes
                    .iter()
                    .filter(|(_, n)| n.role() == egui::accesskit::Role::Button)
                    .filter_map(|(_, n)| n.label().map(str::to_string))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        painted = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            .collect();
    }
    // Icônes seules : le libellé n'est pas peint, mais il est le nom du bouton.
    assert!(!painted.iter().any(|s| s == "Extrusion"), "{painted:?}");
    assert!(names.iter().any(|n| n == "Extrusion"), "{names:?}");
    // Les outils d'un menu (ADR-0042) sont nommés par la flèche de leur bouton.
    for t in ["Enlèvement", "Filetage"] {
        assert!(
            names
                .iter()
                .any(|n| n.starts_with("Choisir l'outil : ") && n.contains(t)),
            "{t} in {names:?}"
        );
    }
}

/// R-1149 : dans une liste de sélection étroite, un nom long est coupé à sa place et la
/// croix de retrait ne le chevauche pas.
#[test]
fn selection_list_names_never_run_under_the_remove_cross() {
    fn walk(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.visual_bounding_rect())),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let long = "Arête entre la face de fin et le côté 2 de Extrusion1 (pièce 1)".to_string();
    let ctx = egui::Context::default();
    let mut texts = Vec::new();
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(240.0, 300.0),
            )),
            ..egui::RawInput::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            gustave_widgets::form_layout::selection_box_with_tips(
                ui,
                "edges",
                "Arêtes",
                std::slice::from_ref(&long),
                &[],
                false,
                "",
            );
        });
        out.textures_delta.clear();
        texts.clear();
        for c in &out.shapes {
            walk(&c.shape, &mut texts);
        }
    }
    let cross = texts.iter().find(|(t, _)| t == "×").expect("cross").1;
    let name = texts
        .iter()
        .find(|(t, _)| t.starts_with("Arête entre"))
        .expect("name")
        .1;
    assert!(name.right() <= cross.left() + 0.5, "{name:?} / {cross:?}");
    assert!(cross.right() <= 240.0, "{cross:?}");
}

/// R-1146 : cliquer le bouton « désigner dans la vue » d'un champ déjà actif le laisse
/// actif (il le désactivait, et le clic suivant dans la vue n'était pas pris).
#[test]
fn clicking_an_active_pick_field_keeps_it_active() {
    let ctx = egui::Context::default();
    let mut active = Some("axis".to_string());
    let mut rect = egui::Rect::NOTHING;
    let frame = |events: Vec<egui::Event>, active: &mut Option<String>, rect: &mut egui::Rect| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(400.0, 200.0),
            )),
            events,
            ..egui::RawInput::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            *rect = ui
                .scope(|ui| crate::dialogs::picker_toggle(ui, "axis", active))
                .response
                .rect;
        });
        out.textures_delta.clear();
    };
    frame(Vec::new(), &mut active, &mut rect);
    let at = rect.center();
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(vec![egui::Event::PointerMoved(at)], &mut active, &mut rect);
    frame(vec![button(true)], &mut active, &mut rect);
    frame(vec![button(false)], &mut active, &mut rect);
    assert_eq!(active.as_deref(), Some("axis"));
    // Un champ inactif devient actif au clic.
    active = Some("profile".into());
    frame(vec![button(true)], &mut active, &mut rect);
    frame(vec![button(false)], &mut active, &mut rect);
    assert_eq!(active.as_deref(), Some("axis"));
}

/// R-1147 : le balayage reprend l'esquisse sélectionnée — au profil si elle est fermée, à
/// la trajectoire si elle est ouverte — et complète l'autre champ.
#[test]
fn the_sweep_takes_profile_and_path_from_the_selection() {
    let steps = [
        (
            "design.sketch.create",
            json!({"name": "Sec", "plane": "XZ"}),
        ),
        (
            "sketch.add_circle",
            json!({"sketch": "Sec", "center": [0, 0], "radius": 2}),
        ),
        ("sketch.create", json!({"name": "Path"})),
        (
            "sketch.add_line",
            json!({"sketch": "Path", "start": [0, 0], "end": [0, 30]}),
        ),
        (
            "sketch.add_arc",
            json!({"sketch": "Path", "center": [-20, 30], "start": [0, 30], "end": [-20, 50]}),
        ),
    ];
    for selected in ["Sec", "Path"] {
        let mut host = crate::demo::new_host(Document::new("t"));
        for (op, p) in &steps {
            host.execute(op, p.clone(), ExecOptions::default())
                .unwrap_or_else(|e| panic!("{op}: {e}"));
        }
        let mut app = App::new(host);
        app.shell.select_by_name(selected);
        app.frame(Vec::new());
        app.shell.run_entry(&app.ctx.clone(), "design.sweep");
        app.frame(Vec::new());
        let d = draft(&app);
        assert_eq!(d["profile"], json!("Sec"), "{selected}: {d}");
        assert_eq!(d["path"], json!("Path"), "{selected}: {d}");
    }
}

/// R-1140 : les faces d'une liaison sont rédigées lisiblement, et le message d'un côté
/// manquant nomme le champ comme il est affiché, pas par sa clé « second ».
#[test]
fn mate_sides_read_as_text_and_name_the_missing_field() {
    use gustave_widgets::Msg;
    let side = crate::dialogs::mate_side_text("plaque1", "Plaque/end");
    assert!(side.starts_with("plaque1 · "), "{side}");
    assert!(!side.contains("Plaque/end"), "{side}");
    let dir = TmpDir::new("mate");
    let mut app = App::new(crate::demo::assembly_host(&dir.0).expect("demo assembly"));
    app.shell.run_entry(&app.ctx.clone(), "design.mate");
    app.frame(Vec::new());
    app.shell.update_dialog(
        &json!({"mate": "planar", "first": {"occurrence": "Support2", "face": "Plaque/start"}}),
        true,
    );
    for _ in 0..3 {
        app.frame(Vec::new());
        app.shell.wait_idle();
    }
    // Lot H1 (ENV3-9) : côté manquant dit en neutre (« À compléter : Seconde entité »),
    // plus en erreur rouge.
    assert!(app.shell.dialog().expect("dialog").preview_error().is_none());
    let shown = super::vague_c::shown_texts(&mut app).join("\n");
    assert!(
        shown.contains(&Msg::FormIncomplete.fmt(&[&Msg::FieldSecondEntity.text()])),
        "{shown}"
    );
}

/// R-1150 : modifier seulement la distance d'une extrusion n'écrit pas les valeurs par
/// défaut que le dialogue complète (`extent = blind`, `operation = new`).
#[test]
fn editing_the_distance_writes_no_phantom_default() {
    let mut host = crate::demo::new_host(Document::new("t"));
    for (op, p) in [
        ("sketch.create", json!({"name": "S"})),
        (
            "sketch.rectangle",
            json!({"sketch": "S", "width": "40 mm", "height": "20 mm"}),
        ),
        (
            "design.extrude",
            // « Nouveau corps » explicite : une fonction « Fusion automatique » refait sa
            // décision quand on la modifie (lot K1), ce n'est pas l'objet de ce test.
            json!({"profile": "S", "distance": "10 mm", "name": "E", "operation": "new"}),
        ),
    ] {
        host.execute(op, p, ExecOptions::default()).expect(op);
    }
    assert!(!host.doc().by_name("E").expect("E").props.contains_key("extent"));
    let d = crate::edit::edit_dialog(host.doc(), "E").expect("editable");
    let mut edited = d.params.clone();
    edited["distance"] = json!("25 mm");
    edited["extent"] = json!("blind");
    edited["operation"] = json!("new");
    let (_, p) = (d.translate)(&edited, host.doc()).expect("translate");
    let steps = p["steps"].as_array().expect("steps");
    assert_eq!(steps.len(), 1, "{p}");
    assert_eq!(steps[0]["params"]["key"], "distance");
    // Un vrai changement d'étendue reste écrit.
    edited["extent"] = json!("through_all");
    let (_, p) = (d.translate)(&edited, host.doc()).expect("translate");
    assert_eq!(p["steps"].as_array().map(Vec::len), Some(2), "{p}");
}

/// R-1145 : un congé ou un chanfrein refusé par le noyau désigne l'arête en cause, en
/// clair, dans l'état de la fonction (paramètre `edge` de l'erreur).
#[test]
fn a_refused_blend_names_the_failing_edge() {
    let mut h = crate::model::tests_support::plate_with_fillet();
    h.execute(
        "core.property.set",
        json!({"object": "Fillet1", "key": "radius", "value": "30 mm"}),
        ExecOptions::default(),
    )
    .expect("set");
    let gustave_document::ObjectState::Error(f) =
        h.doc().state(h.doc().by_name("Fillet1").expect("fillet").id)
    else {
        panic!("the fillet should fail");
    };
    let edge = f.params.get("edge").and_then(|e| e.as_str()).expect("edge param");
    let rows = crate::model::feature_rows(h.doc());
    let fillet = rows.iter().find(|r| r.name == "Fillet1").expect("fillet");
    let crate::model::RowState::Error(m) = &fillet.state else {
        panic!("{:?}", fillet.state);
    };
    let readable = crate::model::readable_element(edge);
    assert!(m.contains(&readable), "{m} / {readable}");
    assert!(!m.contains(edge), "no internal name: {m}");
}
