//! Sessions du lot H1 de la revue doc 19 (avant la 0.1 alpha : esquisse et environnement).
//! Fichier propre au lot (inclus depuis session_tests.rs).

use super::{App, key, last_sketch, press, toast_texts, top_face_spot};
use crate::model::tests_support::plate_host;
use egui::Modifiers;

/// R-1501 : une esquisse créée depuis l'interface (outil Ligne, puis clic sur la face :
/// chemin réel de « Nouvelle esquisse », `DocumentHost::execute`) prend le nom français
/// par défaut, comme ce que créent les dialogues.
#[test]
fn r1501_new_sketch_from_the_interface_gets_the_french_default_name() {
    let host = plate_host().with_default_names(crate::default_names::default_name_prefix);
    let mut app = App::new(host);
    app.shell.select_by_name("Plate");
    app.frame(Vec::new());
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.line");
    app.frame(Vec::new());
    app.frame(Vec::new());
    let at = top_face_spot(&app);
    app.click(at);
    assert!(app.wb().in_sketch(), "{:?}", toast_texts(&app));
    let (name, _) = last_sketch(&mut app);
    assert_eq!(name, "Esquisse1");
    assert!(
        toast_texts(&app).iter().any(|t| t.contains("Esquisse1")),
        "{:?}",
        toast_texts(&app)
    );
}

/// Plate document with the sketch of the plate opened in the sketch mode (Line tool).
fn plate_in_sketch() -> App {
    let mut app = App::new(plate_host());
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
    assert!(app.wb().in_sketch());
    app
}

/// Pixels of the last CPU image of the 3D view, inside the screen box of the bodies
/// `names`, that differ from the background colour (top-left corner of the image) by a
/// readable contrast.
fn body_pixels(app: &App, names: &[String]) -> usize {
    let view = app.wb().view();
    let img = view.last_cpu_image().expect("CPU image");
    let rect = view.last_rect().expect("rect");
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for b in app.wb().bodies().iter().filter(|b| names.contains(&b.name)) {
        for p in &b.mesh.positions {
            let v = gustave_viewport::Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
            if let Some(s) = view.screen_pos(v) {
                x0 = x0.min(s.x - rect.left());
                y0 = y0.min(s.y - rect.top());
                x1 = x1.max(s.x - rect.left());
                y1 = y1.max(s.y - rect.top());
            }
        }
    }
    let px = |x: usize, y: usize| {
        let i = (y * img.width + x) * 4;
        [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]]
    };
    let bg = px(0, 0);
    let clamp = |v: f32, max: usize| (v.max(0.0) as usize).min(max.saturating_sub(1));
    let (x0, x1) = (clamp(x0, img.width), clamp(x1, img.width));
    let (y0, y1) = (clamp(y0, img.height), clamp(y1, img.height));
    let mut n = 0;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let c = px(x, y);
            let d: i32 = (0..3)
                .map(|k| (i32::from(c[k]) - i32::from(bg[k])).abs())
                .sum();
            if d > 60 {
                n += 1;
            }
        }
    }
    n
}

/// R-1504 : avec une interférence, les pièces restent ombrées (translucides) dans tous
/// les thèmes, au lieu d'arêtes fines invisibles en sombre et en contraste élevé : dans
/// le cadre des pièces en cause, la vue montre presque autant de matière qu'avec les
/// interférences masquées.
#[test]
fn r1504_interfering_parts_stay_visible_in_every_theme() {
    for theme in ["light", "dark", "high-contrast"] {
        let dir =
            std::env::temp_dir().join(format!("poncelet-lotH1-itf-{theme}-{}", std::process::id()));
        let mut app = App::new(crate::demo::assembly_host(&dir).expect("demo assembly"));
        app.shell
            .run_entry(&app.ctx.clone(), &format!("ui.theme.{theme}"));
        for _ in 0..3 {
            app.frame(Vec::new());
        }
        let clashing: Vec<String> = crate::model::part_views(app.shell.host().views())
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
        assert_eq!(clashing.len(), 2, "{theme}: {clashing:?}");
        let with = body_pixels(&app, &clashing);
        app.shell.workbench_mut().set_hide_interferences(true);
        for _ in 0..3 {
            app.frame(Vec::new());
        }
        let solid = body_pixels(&app, &clashing);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(solid > 1000, "{theme}: {solid} pixels of parts");
        assert!(
            with * 10 >= solid * 9,
            "{theme}: {with} pixels shown with the interference, {solid} without"
        );
    }
}

/// Temporary folder removed by the guard.
struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let d = std::env::temp_dir().join(format!("poncelet-lotH1-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("temp dir");
        TempDir(d)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A folder with a part (`plaque.gustave`), an assembly of it (`asm.gustave`), a fake
/// `.gustave` and a broken STL.
fn files_folder(tag: &str) -> TempDir {
    let dir = TempDir::new(tag);
    let part = dir.0.join("plaque.gustave");
    gustave_shell::host::save(plate_host().doc(), &part).expect("save part");
    let mut asm = crate::demo::new_host(gustave_document::Document::new("asm"));
    asm.execute(
        "design.occurrence.insert",
        serde_json::json!({"path": part}),
        Default::default(),
    )
    .expect("insert");
    gustave_shell::host::save(asm.doc(), &dir.0.join("asm.gustave")).expect("save assembly");
    std::fs::write(dir.0.join("faux.gustave"), b"pas un document").expect("fake");
    std::fs::write(
        dir.0.join("casse.stl"),
        b"solid x\nfacet normal 0 0 1\nouter loop",
    )
    .expect("stl");
    dir
}

/// Opens the insertion dialog on `path` and returns the texts shown once its dry run
/// is known.
fn insert_dialog_texts(app: &mut App, path: &std::path::Path) -> String {
    app.shell.request(gustave_shell::ShellRequest::Invoke {
        op: "design.occurrence.insert".into(),
        params: serde_json::json!({"path": path}),
        preview: true,
    });
    for _ in 0..4 {
        app.frame(Vec::new());
    }
    assert_eq!(app.shell.open_operation(), Some("design.occurrence.insert"));
    super::vague_c::shown_texts(app).join("\n")
}

/// R-1505 : la liste « Pièces du dossier » ne propose que des pièces insérables, et
/// chaque refus dit sa cause (faux document, assemblage, STL illisible) au lieu de
/// « Opération impossible avec ces valeurs… ».
#[test]
fn r1505_insertion_lists_parts_only_and_words_each_refusal() {
    let dir = files_folder("insert");
    let names: Vec<String> = crate::dialogs::part_files(&dir.0)
        .iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    assert_eq!(names, ["plaque.gustave"]);
    let mut app = App::new(crate::demo::new_host(gustave_document::Document::new("a")));
    for (file, expected) in [
        ("faux.gustave", "n'est pas une pièce Gustave lisible"),
        (
            "asm.gustave",
            "les sous-assemblages ne sont pas encore pris en",
        ),
        ("casse.stl", "Fichier STL illisible"),
    ] {
        let shown = insert_dialog_texts(&mut app, &dir.0.join(file));
        assert!(shown.contains(expected), "{file}: {shown}");
        assert!(
            !shown.contains("Opération impossible avec ces valeurs"),
            "{file}: {shown}"
        );
        app.frame(vec![key(egui::Key::Escape, Modifiers::NONE)]);
        app.frame(Vec::new());
    }
}

/// R-1506 : « Importer » dans un assemblage ouvre l'insertion (le fichier devient un
/// composant), avec un message ; dans une pièce, il reste l'import.
#[test]
fn r1506_import_in_an_assembly_inserts_a_component() {
    let dir = TempDir::new("import");
    let mut app = App::new(crate::demo::assembly_host(&dir.0).expect("demo assembly"));
    app.shell.trigger_action(&app.ctx.clone(), "design.import");
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    assert_eq!(app.shell.open_operation(), Some("design.occurrence.insert"));
    assert!(
        toast_texts(&app)
            .iter()
            .any(|t| t == gustave_widgets::Msg::ImportAsComponent.text()),
        "{:?}",
        toast_texts(&app)
    );
    let mut part = App::new(plate_host());
    part.shell
        .trigger_action(&part.ctx.clone(), "design.import");
    part.frame(Vec::new());
    assert_eq!(part.shell.open_operation(), Some("design.import"));
}

/// One frame of `width` × 800 with `events`: painted texts and accessible widgets
/// (name, screen box).
fn frame_at(
    app: &mut App,
    width: f32,
    events: Vec<egui::Event>,
) -> (Vec<String>, Vec<(String, egui::Rect)>) {
    fn walk(shape: &egui::Shape, texts: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => texts.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, texts)),
            _ => {}
        }
    }
    app.ctx.enable_accesskit();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(width, 800.0),
        )),
        events,
        ..egui::RawInput::default()
    };
    app.shell.wait_idle();
    let shell = &mut app.shell;
    let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
    out.textures_delta.clear();
    app.shell.wait_idle();
    let mut texts = Vec::new();
    for c in &out.shapes {
        walk(&c.shape, &mut texts);
    }
    let widgets = out
        .platform_output
        .accesskit_update
        .map(|u| {
            u.nodes
                .iter()
                .filter_map(|(_, n)| {
                    let b = n.bounds()?;
                    let rect = egui::Rect::from_min_max(
                        egui::pos2(b.x0 as f32, b.y0 as f32),
                        egui::pos2(b.x1 as f32, b.y1 as f32),
                    );
                    Some((n.label()?.to_string(), rect))
                })
                .collect()
        })
        .unwrap_or_default();
    (texts, widgets)
}

/// R-1507 (ENV3-8) : quand le groupe « Modifier » de l'onglet Solide est replié en
/// bouton à menu (fenêtre étroite, R-1143), son menu écrit le raccourci de Supprimer
/// « Suppr », comme l'infobulle et l'aide, jamais « Delete ».
#[test]
fn r1507_collapsed_ribbon_menu_names_keys_in_french() {
    let mut app = App::new(crate::demo::demo_host());
    // Fenêtre assez étroite pour replier « Modifier » : depuis les boutons à menu
    // (ADR-0042), le ruban de « Solide » tient dans moins de 880 px.
    let mut found = None;
    let mut width = 880.0;
    while found.is_none() && width > 300.0 {
        let mut widgets = Vec::new();
        // Les largeurs du ruban se mesurent d'image en image : attendre que la disposition
        // ne bouge plus.
        for _ in 0..30 {
            let next = frame_at(&mut app, width, Vec::new()).1;
            let settled = next == widgets;
            widgets = next;
            if settled {
                break;
            }
        }
        found = widgets
            .iter()
            .find(|(l, _)| l.starts_with("Modifier") && l.ends_with('▾'))
            .map(|(_, r)| *r);
        if found.is_none() {
            width -= 40.0;
        }
    }
    let r = found.expect("collapsed « Modifier ▾ » in a narrow window");
    let at = r.center();
    let press = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame_at(&mut app, width, vec![egui::Event::PointerMoved(at)]);
    frame_at(&mut app, width, vec![press(true)]);
    frame_at(&mut app, width, vec![press(false)]);
    let shown = frame_at(&mut app, width, Vec::new()).0;
    assert!(
        shown.iter().any(|t| t == "Supprimer"),
        "menu open: {shown:?}"
    );
    assert!(shown.iter().any(|t| t == "Suppr"), "{shown:?}");
    assert!(!shown.iter().any(|t| t == "Delete"), "{shown:?}");
}

/// R-1507 (ENV3-14) : le renommage en place sélectionne tout le nom ; taper le
/// remplace (« Plaque », pas « PlatePlaque »).
#[test]
fn r1507_rename_selects_the_whole_name() {
    let mut app = App::new(plate_host());
    let plate = app.shell.host().doc().by_name("Plate").expect("plate").id;
    app.shell
        .workbench_mut()
        .tree_mut()
        .start_rename(plate, "Plate");
    app.frame(Vec::new());
    app.frame(Vec::new());
    app.frame(vec![egui::Event::Text("Plaque".into())]);
    assert_eq!(app.wb().tree().renaming_text(), Some("Plaque"));
    press(&mut app, egui::Key::Enter);
    assert!(app.shell.host().doc().by_name("Plaque").is_some());
}

/// R-1507 (ENV3-9) : après la première face d'une liaison, le dialogue dit en neutre ce
/// qui reste à choisir, sans erreur rouge « Champ obligatoire manquant ».
#[test]
fn r1507_first_mate_face_shows_no_red_error() {
    let dir = TempDir::new("mate");
    let mut app = App::new(crate::demo::assembly_host(&dir.0).expect("demo assembly"));
    app.shell.run_entry(&app.ctx.clone(), "design.mate");
    app.frame(Vec::new());
    app.shell.update_dialog(
        &serde_json::json!({"mate": "planar", "first": {"occurrence": "Support2", "face": "Plaque/start"}}),
        true,
    );
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    let d = app.shell.dialog().expect("dialog");
    assert_eq!(d.shown_error(), None);
    let shown = super::vague_c::shown_texts(&mut app).join("\n");
    assert!(!shown.contains("Champ obligatoire manquant"), "{shown}");
    assert!(shown.contains("À compléter"), "{shown}");
}

/// R-1507 (ENV3-14) : volumes d'interférence avec séparateur de milliers.
#[test]
fn r1507_interference_volumes_group_thousands() {
    assert_eq!(crate::model::volume_text(17750.0), "17\u{202f}750 mm³");
    assert_eq!(crate::model::volume_text(1234.0), "1234 mm³");
    assert_eq!(crate::model::volume_text(61.2), "61 mm³");
    assert_eq!(crate::model::volume_text(0.4), "0,40 mm³");
}

/// `true` when every corner of every body's box projects inside the 3D view.
fn all_bodies_in_view(app: &App) -> bool {
    let view = app.wb().view();
    let rect = view.last_rect().expect("rect");
    app.wb().bodies().iter().all(|b| {
        let bb = b.mesh.bounds();
        (0..8).all(|i| {
            let p = gustave_viewport::Vec3::new(
                if i & 1 == 0 { bb.min.x } else { bb.max.x },
                if i & 2 == 0 { bb.min.y } else { bb.max.y },
                if i & 4 == 0 { bb.min.z } else { bb.max.z },
            );
            view.screen_pos(p).is_some_and(|s| rect.contains(s))
        })
    })
}

/// R-1507 (ENV3-10) : une pièce insérée hors du cadre recadre la vue, comme le premier
/// solide (R-1111).
#[test]
fn r1507_inserted_part_out_of_view_refits_the_view() {
    let dir = TempDir::new("refit");
    let mut app = App::new(crate::demo::assembly_host(&dir.0).expect("demo assembly"));
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    assert!(all_bodies_in_view(&app));
    let part = dir.0.join("support.gustave");
    app.shell.request(gustave_shell::ShellRequest::Invoke {
        op: "design.occurrence.insert".into(),
        params: serde_json::json!({"path": part, "translate": [400, 0, 0], "fixed": false}),
        preview: true,
    });
    for _ in 0..3 {
        app.frame(Vec::new());
    }
    app.frame(vec![key(egui::Key::Enter, Modifiers::NONE)]);
    for _ in 0..30 {
        app.frame(Vec::new());
    }
    assert_eq!(app.shell.open_operation(), None, "{:?}", toast_texts(&app));
    assert!(all_bodies_in_view(&app), "the new occurrence is framed");
}

/// R-1502 : Entrée et Échap sans rien en cours ne quittent plus l'esquisse ; seul
/// « Terminer l'esquisse » (Ctrl+Entrée) en sort.
#[test]
fn r1502_enter_and_escape_never_leave_the_sketch() {
    let mut app = plate_in_sketch();
    // Échap : l'outil Ligne est quitté, on reste dans l'esquisse.
    press(&mut app, egui::Key::Escape);
    assert!(app.wb().in_sketch());
    for k in [
        egui::Key::Enter,
        egui::Key::Escape,
        egui::Key::Enter,
        egui::Key::Escape,
    ] {
        press(&mut app, k);
        assert!(app.wb().in_sketch(), "{k:?} left the sketch");
    }
    app.frame(vec![key(egui::Key::Enter, Modifiers::COMMAND)]);
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert!(!app.wb().in_sketch(), "Ctrl+Enter finishes the sketch");
}

/// R-1507 (ENV3-13) : le bouton œil de chaque ligne de l'arbre porte le nom de l'objet
/// (« Masquer Plate »), plus seulement « Masquer ».
#[test]
fn r1507_tree_eye_buttons_name_their_object() {
    let mut app = App::new(plate_host());
    app.frame(Vec::new());
    let widgets = frame_at(&mut app, 1280.0, Vec::new()).1;
    assert!(
        widgets.iter().any(|(l, _)| l == "Masquer Plate"),
        "{widgets:?}"
    );
    assert!(!widgets.iter().any(|(l, _)| l == "Masquer"), "{widgets:?}");
}
