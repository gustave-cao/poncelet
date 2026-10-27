// Sessions sans fenêtre du lot H de la revue doc 19 (avant la 0.1 alpha), sous-partie H2 :
// perçage et filetage (R-1551 et suivantes, rapport FIL du testeur). Fichier propre au
// lot (inclus depuis session_tests.rs).

use super::{App, toast_texts};
use crate::model::tests_support::plate_host;
use gustave_api::ExecOptions;
use gustave_document::{Document, ObjectState, Value};
use gustave_shell::DocumentHost;
use gustave_widgets::Msg;
use serde_json::json;

fn open(app: &mut App, op: &str) {
    app.shell.run_entry(&app.ctx.clone(), op);
    app.frame(Vec::new());
    app.frame(Vec::new());
}

fn draft(app: &App) -> serde_json::Value {
    app.shell.dialog().expect("dialog").draft_params()
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.frame(Vec::new());
    }
}

fn exec(h: &mut DocumentHost, op: &str, p: serde_json::Value) -> serde_json::Value {
    h.execute(op, p, ExecOptions::default())
        .unwrap_or_else(|e| panic!("{op}: {e}"))
        .result
}

/// Name of the side face of the feature `feature` (output `topo_ids`).
fn side_of(doc: &Document, feature: &str) -> String {
    let o = doc.by_name(feature).expect("feature");
    match doc.outputs(o.id).and_then(|out| out.get("topo_ids")) {
        Some(Value::List(l)) => l
            .iter()
            .find_map(|v| match v {
                Value::Text(t) if t.contains("side") => Some(t.clone()),
                _ => None,
            })
            .expect("side"),
        other => panic!("{other:?}"),
    }
}

/// Shaft Ø12 × 25 (`Shaft`) along Z.
fn shaft() -> DocumentHost {
    let mut h = crate::demo::new_host(Document::new("t"));
    exec(&mut h, "sketch.create", json!({"name": "S"}));
    exec(
        &mut h,
        "sketch.add_circle",
        json!({"sketch": "S", "center": [0, 0], "radius": 6}),
    );
    exec(
        &mut h,
        "design.extrude",
        json!({"name": "Shaft", "profile": "S", "distance": "25 mm"}),
    );
    h
}

/// Plate 60 × 40 × 8 with the sketch `Trous` of two points on its top face.
fn plate_with_points() -> DocumentHost {
    let mut h = plate_host();
    exec(
        &mut h,
        "design.sketch.create",
        json!({"name": "Trous", "face": "Plate/end", "body": "Plate"}),
    );
    for at in [[20.0, 20.0], [40.0, 20.0]] {
        exec(
            &mut h,
            "sketch.draw",
            json!({"sketch": "Trous", "shape": {"point": {"at": at}}}),
        );
    }
    h
}

// R-1555 (FIL-5) — Propriétés du perçage et du filetage : un libellé français pour
// chaque propriété, aucune valeur interne (« custom », « basic »).

/// Rows of the properties panel of `name`.
fn property_rows(doc: &Document, name: &str) -> Vec<gustave_widgets::property_grid::PropRow> {
    use gustave_shell::doc_view::{Selection, property_sections_with};
    let o = doc.by_name(name).expect("object");
    let sel = Selection {
        object: Some(o.id.to_string()),
        entity: None,
    };
    property_sections_with(doc, &sel, &crate::present::PonceletPresenter)
        .into_iter()
        .flat_map(|s| s.rows)
        .collect()
}

#[test]
fn every_hole_and_thread_property_has_a_french_label() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut h = plate_with_points();
    // Perçages lamé et fraisé à cotes libres.
    exec(
        &mut h,
        "design.hole",
        json!({"face": "Plate/end", "positions": [[10, 10]], "hole_type": "counterbore",
               "diameter": "6.6 mm", "cbore_diameter": "11 mm", "cbore_depth": "3 mm",
               "extent": "through_all"}),
    );
    exec(
        &mut h,
        "design.hole",
        json!({"face": "Plate/end", "positions": [[50, 10]], "hole_type": "countersink",
               "diameter": "5.5 mm", "csink_diameter": "10.4 mm", "csink_angle": "90 deg",
               "depth": "6 mm", "drill_point": "118 deg"}),
    );
    // Perçage taraudé personnalisé aux points (limites, nom, entrées, sens).
    exec(
        &mut h,
        "design.thread",
        json!({"points": ["Trous/P0", "Trous/P1"], "target": "Plate", "standard": "custom",
               "major_diameter": "10 mm", "pitch": "1.1 mm", "flank_angle": "55 deg",
               "depth": "0.6 mm", "pitch_min": "9.2 mm", "pitch_max": "9.4 mm",
               "custom_name": "Spécial 10", "starts": 2, "hand": "left",
               "base": "M10x1.5", "hole_prefix": "Perçage"}),
    );
    // Filetages d'arbre : personnalisé modélisé (profil), normalisé avec toutes les
    // options.
    exec(&mut h, "sketch.create", json!({"name": "S"}));
    exec(
        &mut h,
        "sketch.add_circle",
        json!({"sketch": "S", "center": [100, 0], "radius": 6}),
    );
    exec(
        &mut h,
        "design.extrude",
        json!({"name": "Shaft", "profile": "S", "distance": "25 mm", "operation": "new"}),
    );
    let side = side_of(h.doc(), "Shaft");
    exec(
        &mut h,
        "design.thread",
        json!({"face": side, "standard": "custom", "major_diameter": "12 mm",
               "pitch": "1.1 mm", "flank_angle": "55 deg", "taper": "none",
               "custom_name": "Spécial 12", "major_min": "11.8 mm", "major_max": "12 mm",
               "minor_min": "10.4 mm", "minor_max": "10.6 mm", "pitch_min": "11 mm",
               "pitch_max": "11.2 mm", "representation": "modeled", "profile": "basic",
               "chamfer": "0.5 mm", "length": "10 mm", "extent": "length",
               "start_offset": "1 mm", "runout": "1 mm", "reverse": true}),
    );
    exec(&mut h, "sketch.create", json!({"name": "S2"}));
    exec(
        &mut h,
        "sketch.add_circle",
        json!({"sketch": "S2", "center": [140, 0], "radius": 5.5}),
    );
    exec(
        &mut h,
        "design.extrude",
        json!({"name": "Shaft2", "profile": "S2", "distance": "25 mm", "operation": "new"}),
    );
    let side = side_of(h.doc(), "Shaft2");
    exec(
        &mut h,
        "design.thread",
        json!({"face": side, "designation": "M10x1.5", "sizing": true,
               "tolerance_class": "6g", "starts": 2, "representation": "modeled",
               "profile": "print", "clearance": "0.05 mm"}),
    );
    let doc = h.doc().clone();
    let features: Vec<String> = doc
        .objects()
        .filter(|o| o.kind == "design.hole" || o.kind == "design.thread")
        .map(|o| o.name.clone())
        .collect();
    assert_eq!(features.len(), 5, "{features:?}");
    let other = Msg::PropInternalKey.text();
    for f in &features {
        assert!(
            matches!(doc.state(doc.by_name(f).expect("f").id), ObjectState::Ok),
            "{f}: {:?}",
            doc.state(doc.by_name(f).expect("f").id)
        );
        for r in property_rows(&doc, f) {
            assert_ne!(r.label, other, "{f}: key {} has no label", r.key);
            assert_ne!(r.label, Msg::FieldProfile.text(), "{f}: {}", r.key);
            let shown = format!("{:?}", r.value);
            for raw in ["\"custom\"", "\"basic\"", "\"print\"", "\"left\""] {
                assert!(!shown.contains(raw), "{f}: {} = {shown}", r.key);
            }
        }
    }
}

/// Texts painted during one frame, with their centre on screen.
fn painted(app: &mut App) -> Vec<(String, egui::Pos2)> {
    fn walk(shape: &egui::Shape, texts: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::Shape::Text(t) => texts.push((
                t.galley.text().to_string(),
                t.pos + t.galley.rect.center().to_vec2(),
            )),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, texts)),
            _ => {}
        }
    }
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1280.0, 800.0),
        )),
        ..egui::RawInput::default()
    };
    let shell = &mut app.shell;
    let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
    out.textures_delta.clear();
    app.shell.wait_idle();
    let mut texts = Vec::new();
    for c in &out.shapes {
        walk(&c.shape, &mut texts);
    }
    texts
}

/// Scrolls the dialog form (over the right panel) by `dy` points, as the wheel does.
fn scroll_form(app: &mut App, dy: f32) {
    let at = egui::pos2(1100.0, 500.0);
    app.frame(vec![egui::Event::PointerMoved(at)]);
    app.frame(vec![egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -dy),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    }]);
    for _ in 0..30 {
        app.frame(Vec::new());
    }
}

/// `true` when a painted text contains `part` and lies inside the window.
fn shows(texts: &[(String, egui::Pos2)], part: &str) -> bool {
    texts
        .iter()
        .any(|t| t.0.contains(part) && t.1.y >= 0.0 && t.1.y <= 800.0)
}

/// Block 40 × 40 × 20 (`Block`) with a through hole Ø12 at its centre (`Hole1`), its
/// wall threaded with a custom female thread Ø12 × 1,1 at 55° (`Thread1`), and the
/// shaft Ø12 × 25 (`Shaft`) beside it.
fn female_and_shaft() -> DocumentHost {
    let mut h = crate::demo::new_host(Document::new("t"));
    exec(&mut h, "sketch.create", json!({"name": "B"}));
    exec(
        &mut h,
        "sketch.rectangle",
        json!({"sketch": "B", "corner": [0, 0], "width": "40 mm", "height": "40 mm"}),
    );
    exec(
        &mut h,
        "design.extrude",
        json!({"name": "Block", "profile": "B", "distance": "20 mm"}),
    );
    exec(
        &mut h,
        "design.hole",
        json!({"face": "Block/end", "positions": [[20, 20]], "diameter": "12 mm",
               "extent": "through_all"}),
    );
    exec(
        &mut h,
        "design.thread",
        json!({"face": "Hole1/rev[1:4]", "standard": "custom", "major_diameter": "12 mm",
               "pitch": "1.1 mm", "flank_angle": "55 deg"}),
    );
    exec(&mut h, "sketch.create", json!({"name": "S"}));
    exec(
        &mut h,
        "sketch.add_circle",
        json!({"sketch": "S", "center": [80, 20], "radius": 6}),
    );
    exec(
        &mut h,
        "design.extrude",
        json!({"name": "Shaft", "profile": "S", "distance": "25 mm", "operation": "new"}),
    );
    h
}

// R-1553 (FIL-3) / R-1561 (FIL-13) — « Reprendre ses cotes » avec le jeu par défaut donne
// un appariement valide, ne coche pas la mise aux cotes toute seule, et le verdict reste
// en vue.

#[test]
fn taking_the_dimensions_with_the_default_clearance_gives_a_valid_pair() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let h = female_and_shaft();
    let side = side_of(h.doc(), "Shaft");
    let mut app = App::new(h);
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell
        .update_dialog(&json!({"face": side, "target": "Shaft"}), true);
    settle(&mut app);
    // Femelle choisie dans « Apparier avec… » (état du dialogue), jeu laissé vide.
    app.ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::unique(("poncelet.thread-pair", "")),
            ("Thread1".to_string(), String::new()),
        )
    });
    settle(&mut app);
    scroll_form(&mut app, 2000.0);
    let texts = painted(&mut app);
    assert!(shows(&texts, "(par défaut)"), "{texts:?}");
    let at = texts
        .iter()
        .find(|t| t.0 == Msg::ThreadPairApply.text())
        .expect("take its dimensions")
        .1;
    app.click(at);
    settle(&mut app);
    let p = draft(&app);
    assert_eq!(p["standard"], "custom", "{p}");
    // Mâle à 0,05 mm sous la femelle ; la case n'est pas cochée d'office.
    assert_eq!(p["major_diameter"], "11.95 mm", "{p}");
    assert_ne!(p["sizing"], true, "{p}");
    let texts = painted(&mut app);
    // Verdict valide, en vue ; le besoin de mise aux cotes dit à côté du bouton.
    assert!(shows(&texts, "Cotes compatibles"), "{texts:?}");
    assert!(
        !texts.iter().any(|t| t.0.contains("Interférence")),
        "{texts:?}"
    );
    assert!(shows(&texts, "ne porte pas ces cotes"), "{texts:?}");
    let at = texts
        .iter()
        .find(|t| t.0 == Msg::PairApplySizing.text())
        .expect("bring to size")
        .1;
    app.click(at);
    settle(&mut app);
    assert_eq!(draft(&app)["sizing"], true);
    let d = app.shell.dialog().expect("dialog");
    assert!(d.blocked().is_none(), "{:?}", d.blocked());
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let v = poncelet_core::thread_pairing(app.shell.host().doc(), "Thread2", "Thread1")
        .expect("pairing");
    assert_eq!(v.code, "dimensions_ok", "{v:?}");
}

// R-1552 (FIL-2) — Vérifier juge l'appariement choisi : jamais « Aucun problème détecté »
// sous un verdict d'interférence.

#[test]
fn the_check_includes_the_pairing_chosen() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut h = female_and_shaft();
    let side = side_of(h.doc(), "Shaft");
    // Mâle personnalisé trop gros pour la femelle : interférence.
    exec(
        &mut h,
        "design.thread",
        json!({"face": side, "standard": "custom", "major_diameter": "12.05 mm",
               "pitch": "1.1 mm", "flank_angle": "55 deg", "sizing": true}),
    );
    let mut app = App::new(h);
    settle(&mut app);
    open(&mut app, "design.check");
    app.shell
        .update_dialog(&json!({"pair": ["Thread2", "Thread1"]}), false);
    settle(&mut app);
    let p = draft(&app);
    assert_eq!(p["pair"], json!(["Thread2", "Thread1"]), "{p}");
    // Plus de bouton qui ouvre un second dialogue.
    let texts = painted(&mut app);
    assert!(
        !texts.iter().any(|t| t.0 == Msg::PairCheck.text()),
        "{texts:?}"
    );
    app.shell.apply_dialog();
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog stays with its result");
    let r = d.result().expect("result").clone();
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!(r["pairing"]["code"], "clearance", "{r}");
    let text = crate::result_text::result_text("design.check", &r).expect("text");
    assert!(!text.starts_with(Msg::ChecksClean.text()), "{text}");
    assert!(text.contains("Interférence sur le diamètre"), "{text}");
    // Sans appariement choisi : la vérification ne le juge pas.
    let mut h = female_and_shaft();
    let r = exec(&mut h, "design.check", json!({}));
    assert!(r.get("pairing").is_none(), "{r}");
}

/// Block 40 × 40 × 20 (`Block`) with a through hole Ø`d` at its centre (`Hole1`).
fn block_with_hole(d: f64) -> DocumentHost {
    let mut h = crate::demo::new_host(Document::new("t"));
    exec(&mut h, "sketch.create", json!({"name": "B"}));
    exec(
        &mut h,
        "sketch.rectangle",
        json!({"sketch": "B", "corner": [0, 0], "width": "40 mm", "height": "40 mm"}),
    );
    exec(
        &mut h,
        "design.extrude",
        json!({"name": "Block", "profile": "B", "distance": "20 mm"}),
    );
    exec(
        &mut h,
        "design.hole",
        json!({"face": "Block/end", "positions": [[20, 20]], "diameter": format!("{d} mm"),
               "extent": "through_all"}),
    );
    h
}

// R-1556 (FIL-6) — Trou Ø12 : deux conventions nommées, une meilleure proposition par
// convention ; l'avant-trou d'abord (M14).

#[test]
fn a_hole_offers_the_tap_drill_size_first_and_names_the_conventions() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut app = App::new(block_with_hole(12.0));
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell
        .update_dialog(&json!({"face": "Hole1/rev[1:4]", "target": "Block"}), true);
    settle(&mut app);
    let p = draft(&app);
    assert_eq!(p["designation"], "M14x2", "{p}");
    assert_ne!(p["sizing"], true, "{p}");
    let list = poncelet_core::threads::suggest::suggest(12.0, true, 0.0, None, 0.01);
    let labels: Vec<String> = list.iter().map(crate::dialogs::suggestion_label).collect();
    assert!(
        labels[0].starts_with("M14x2 — avant-trou Ø 12"),
        "{labels:?}"
    );
    assert!(
        labels[1].starts_with("M12x1.75 — trou au nominal Ø 12"),
        "{labels:?}"
    );
    assert_eq!(
        labels.iter().filter(|l| l.contains("au nominal")).count(),
        1,
        "{labels:?}"
    );
    // Le libellé affiché dans la liste est celui de la proposition retenue.
    let texts = painted(&mut app);
    assert!(
        texts.iter().any(|t| t.0.starts_with("M14x2 — avant-trou")),
        "{texts:?}"
    );
}

// R-1551 (FIL-1) — Modifier un filetage posé sur des points : le perçage taraudé se
// rouvre tel quel (normalisé ou personnalisé, sur ses points), sans erreur, Valider
// possible, et une modification s'applique en une étape.

fn open_edit(app: &mut App, object: &str) {
    app.shell
        .request(gustave_shell::ShellRequest::Edit(object.into()));
    for _ in 0..4 {
        app.frame(Vec::new());
    }
    let d = app.shell.dialog().expect("edit dialog");
    assert_eq!(d.edited(), Some(object));
}

/// Names of the holes of the document.
fn holes(doc: &Document) -> Vec<String> {
    doc.objects()
        .filter(|o| o.kind == "design.hole")
        .map(|o| o.name.clone())
        .collect()
}

/// Opens « Modify » on the tapped hole made by a thread at points and checks that
/// nothing is changed nor refused.
fn reopens_unchanged(h: DocumentHost) -> App {
    let hole = holes(h.doc()).into_iter().next().expect("hole");
    let mut app = App::new(h);
    settle(&mut app);
    open_edit(&mut app, &hole);
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog");
    let p = d.draft_params();
    assert_eq!(p["hole_type"], "tapped", "{p}");
    // Les points choisis, pas « tous les points de l'esquisse ».
    let points = p["points"].as_array().expect("points");
    assert_eq!(points.len(), 2, "{p}");
    assert!(
        points
            .iter()
            .all(|x| x.as_str().is_some_and(|t| t.starts_with("Trous/P")))
    );
    assert!(p.get("sketch").is_none_or(|v| v.is_null()), "{p}");
    assert!(d.is_noop_edit(app.shell.host().doc()), "{p}");
    assert_eq!(d.blocked(), None, "{p}");
    assert!(d.preview_error().is_none(), "{:?} {p}", d.preview_error());
    app
}

#[test]
fn editing_a_custom_thread_at_points_keeps_it() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut h = plate_with_points();
    exec(
        &mut h,
        "design.thread",
        json!({"points": ["Trous/P0", "Trous/P1"], "target": "Plate", "standard": "custom",
               "major_diameter": "10 mm", "pitch": "1.1 mm", "flank_angle": "55 deg",
               "custom_name": "Spécial 10", "base": "M10x1.5"}),
    );
    let mut app = reopens_unchanged(h);
    let p = draft(&app);
    assert_eq!(p["standard"], "custom", "{p}");
    assert!(p.get("size").is_none_or(|v| v.is_null()), "{p}");
    // Le pas modifié s'applique aux deux trous, en une étape.
    let hole = app
        .shell
        .dialog()
        .and_then(|d| d.edited())
        .expect("edited")
        .to_string();
    let mut q = p.clone();
    q["pitch"] = json!("1.25 mm");
    app.shell.update_dialog(&q, true);
    settle(&mut app);
    let undo = app.shell.host().doc().undo_labels().len();
    app.shell.apply_dialog();
    settle(&mut app);
    assert!(app.shell.dialog().is_none(), "{:?}", toast_texts(&app));
    let doc = app.shell.host().doc();
    let o = doc.by_name(&hole).expect("hole");
    assert!(
        matches!(doc.state(o.id), ObjectState::Ok),
        "{:?}",
        doc.state(o.id)
    );
    assert_eq!(o.props.get("standard"), Some(&Value::Text("custom".into())));
    let pitch = format!("{:?}", o.props.get("pitch"));
    assert!(pitch.contains("1.25"), "{pitch}");
    assert!(matches!(o.props.get("sketch_points"), Some(Value::List(l)) if l.len() == 2));
    assert_eq!(app.shell.host().doc().undo_labels().len(), undo + 1);
}

#[test]
fn editing_a_standard_thread_at_points_keeps_it() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut h = plate_with_points();
    exec(
        &mut h,
        "design.thread",
        json!({"points": ["Trous/P0", "Trous/P1"], "target": "Plate",
               "designation": "M8x1.25"}),
    );
    let app = reopens_unchanged(h);
    let p = draft(&app);
    assert_eq!(p["size"], "M8x1.25", "{p}");
    assert!(p.get("standard").is_none_or(|v| v.is_null()), "{p}");
}

// R-1558 (FIL-10) — Les points choisis portent le numéro de l'arbre (« Point 1 de
// Trous »), pas l'identifiant interne ; le refus d'un point ne renvoie à aucun champ
// absent.

#[test]
fn picked_points_are_numbered_as_in_the_tree() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut h = plate_host();
    exec(
        &mut h,
        "design.sketch.create",
        json!({"name": "Trous", "face": "Plate/end", "body": "Plate"}),
    );
    // Une ligne tracée puis effacée : ses identifiants ne reviennent pas, les points
    // suivants sont pourtant « Point 1 » et « Point 2 » dans l'arbre.
    exec(
        &mut h,
        "sketch.draw",
        json!({"sketch": "Trous", "shape": {"line": {"start": [5, 5], "end": [15, 5]}}}),
    );
    exec(
        &mut h,
        "sketch.delete",
        json!({"sketch": "Trous", "entities": [0, 1, 2], "constraints": []}),
    );
    for at in [[20.0, 20.0], [40.0, 20.0]] {
        exec(
            &mut h,
            "sketch.draw",
            json!({"sketch": "Trous", "shape": {"point": {"at": at}}}),
        );
    }
    let sk = gustave_sketch_tools::sketch_of(h.doc(), "Trous").expect("sketch");
    let points: Vec<(u32, usize)> = sk
        .entities()
        .filter(|(_, e)| !e.is_external())
        .filter(|(_, e)| matches!(e.kind, gustave_sketch::EntityKind::Point { .. }))
        .filter_map(|(id, _)| gustave_shell::doc_view::entity_number(&sk, id.0).map(|n| (id.0, n)))
        .collect();
    let last: Vec<(u32, usize)> = points[points.len() - 2..].to_vec();
    // Le numéro de l'arbre n'est pas l'identifiant + 1 (sinon le test ne prouve rien).
    assert!(
        last.iter().any(|(id, n)| *id as usize + 1 != *n),
        "{points:?}"
    );
    let mut app = App::new(h);
    settle(&mut app);
    open(&mut app, "design.thread");
    let names: Vec<String> = last.iter().map(|(i, _)| format!("Trous/P{i}")).collect();
    app.shell
        .update_dialog(&json!({"points": names, "target": "Plate"}), true);
    settle(&mut app);
    let texts = painted(&mut app);
    for (_, n) in &last {
        let want = Msg::SketchPointName.fmt(&[n, &"Trous"]);
        assert!(texts.iter().any(|t| t.0 == want), "{want}: {texts:?}");
    }
    // Message du refus : ni identifiant interne, ni « face de départ ».
    let f = gustave_document::Fault::new("thread.point_refused", "x")
        .with("point", "Trous/P7")
        .with("reason", "no_face");
    let text = gustave_widgets::messages::fault_text(&f.code, &f.params, &f.message);
    assert!(
        !text.contains("P7") && !text.contains("face de départ"),
        "{text}"
    );
}

// R-1554 (FIL-4) — Perçage : la raison précise d'un Valider grisé (lamage, fraisure,
// taraudage sans désignation), dans le dialogue et dans l'erreur du pied, jamais
// l'erreur générique.

/// Opens the hole dialog on the plate with `params` and returns the painted texts.
fn hole_dialog(params: serde_json::Value) -> (App, Vec<(String, egui::Pos2)>) {
    let mut app = App::new(plate_host());
    settle(&mut app);
    open(&mut app, "design.hole");
    app.shell.update_dialog(&params, true);
    settle(&mut app);
    scroll_form(&mut app, 2000.0);
    let texts = painted(&mut app);
    (app, texts)
}

/// Code of the fault of the dialog preview.
fn preview_code(app: &App) -> Option<String> {
    app.shell
        .dialog()
        .and_then(|d| d.preview_fault())
        .map(|f| f.code.clone())
}

#[test]
fn a_greyed_hole_says_why() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let base = json!({"face": "Plate/end", "positions": [[15, 15]], "diameter": "6.6 mm",
                      "depth": "6 mm"});
    let with = |extra: serde_json::Value| {
        let mut p = base.clone();
        for (k, v) in extra.as_object().expect("object") {
            p[k] = v.clone();
        }
        p
    };
    // Lamé sans Ø de lamage.
    let (app, texts) = hole_dialog(with(json!({"hole_type": "counterbore"})));
    let want = Msg::HoleNeedsValue.fmt(&[&Msg::FieldCboreDiameter.text()]);
    assert!(shows(&texts, &want), "{want}: {texts:?}");
    assert_eq!(
        preview_code(&app).as_deref(),
        Some("object.missing_property")
    );
    // Lamage Ø 5 sur un trou de 6,6.
    let (app, texts) = hole_dialog(with(
        json!({"hole_type": "counterbore", "cbore_diameter": "5 mm", "cbore_depth": "3 mm"}),
    ));
    assert!(
        texts.iter().any(|t| t.0.starts_with("Le lamage (Ø 5")),
        "{texts:?}"
    );
    assert_eq!(preview_code(&app).as_deref(), Some("hole.recess_too_small"));
    // Le pied du dialogue dit la raison rédigée depuis le code, pas l'erreur générique.
    let d = app.shell.dialog().expect("dialog");
    let f = d.preview_fault().expect("fault");
    let worded = gustave_widgets::messages::fault_text(&f.code, &f.params, &f.message);
    assert!(worded.starts_with("Le lamage (Ø\u{a0}5"), "{worded}");
    assert_eq!(d.preview_error(), Some(worded.as_str()));
    // Fraisé sans Ø de fraisure.
    let (_, texts) = hole_dialog(with(json!({"hole_type": "countersink"})));
    let want = Msg::HoleNeedsValue.fmt(&[&Msg::FieldCsinkDiameter.text()]);
    assert!(shows(&texts, &want), "{want}: {texts:?}");
    // Taraudé sans désignation.
    let (_, texts) = hole_dialog(json!({"face": "Plate/end", "positions": [[15, 15]],
                                        "hole_type": "tapped", "depth": "6 mm"}));
    assert!(shows(&texts, Msg::HoleNeedsDesignation.text()), "{texts:?}");
}

// R-1557 (FIL-7) — Taraudé : le Ø de perçage resté à l'avant-trou de l'ancienne
// désignation suit la nouvelle ; un Ø saisi différent est signalé, avec « Utiliser ».

#[test]
fn the_drill_diameter_follows_the_thread_size() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let base = json!({"face": "Plate/end", "positions": [[15, 15]], "hole_type": "tapped",
                      "depth": "6 mm", "representation": "cosmetic"});
    let mut p = base.clone();
    p["size"] = json!("M6x1");
    p["diameter"] = json!("5 mm");
    let (mut app, _) = hole_dialog(p.clone());
    p["size"] = json!("M8x1.25");
    app.shell.update_dialog(&p, true);
    settle(&mut app);
    let d = draft(&app);
    assert!(d.get("diameter").is_none_or(|v| v.is_null()), "{d}");
    // Ø 6,6 saisi : gardé, signalé, « Utiliser Ø 6,8 » le remplace.
    let mut p = base;
    p["size"] = json!("M8x1.25");
    p["diameter"] = json!("6.6 mm");
    let (mut app, _) = hole_dialog(p);
    // Section Représentation du taraudé (lot J3) : la note est au-dessus du bas.
    scroll_form(&mut app, -250.0);
    let texts = painted(&mut app);
    assert_eq!(draft(&app)["diameter"], "6.6 mm");
    assert!(
        texts.iter().any(|t| t.0.starts_with("Ø de perçage 6,6")),
        "{texts:?}"
    );
    let use_it = Msg::HoleUseTapDrill.fmt(&[&gustave_widgets::numfmt::mm(6.8, 2)]);
    let at = texts.iter().find(|t| t.0 == use_it).expect("use").1;
    app.click(at);
    settle(&mut app);
    let d = draft(&app);
    assert!(d.get("diameter").is_none_or(|v| v.is_null()), "{d}");
}

// R-1554 (FIL-4) — Filetage : une face de congé (quart de cylindre) est dite non
// filetable, nommée en clair, avec la raison ; jamais son nom brut.

#[test]
fn a_fillet_face_is_refused_with_its_reason() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut h = shaft();
    let side = side_of(h.doc(), "Shaft");
    // Bloc à côté, une arête verticale arrondie.
    exec(&mut h, "sketch.create", json!({"name": "B"}));
    exec(
        &mut h,
        "sketch.rectangle",
        json!({"sketch": "B", "corner": [20, 0], "width": "30 mm", "height": "20 mm"}),
    );
    exec(
        &mut h,
        "design.extrude",
        json!({"name": "Bloc", "profile": "B", "distance": "10 mm", "operation": "new"}),
    );
    let edges = exec(&mut h, "design.edge.list", json!({"body": "Bloc"}));
    let edge = edges["edges"]
        .as_array()
        .and_then(|l| {
            l.iter().find(|e| {
                e["direction"]
                    .as_array()
                    .is_some_and(|d| d[2].as_f64().is_some_and(|z| z.abs() > 0.99))
            })
        })
        .and_then(|e| e["id"].as_str())
        .expect("vertical edge")
        .to_string();
    exec(
        &mut h,
        "design.fillet",
        json!({"edges": [edge], "radius": "4 mm"}),
    );
    let fillet = h
        .doc()
        .objects()
        .find(|o| o.kind == "design.fillet")
        .map(|o| o.name.clone())
        .expect("fillet");
    let face = match h
        .doc()
        .outputs(h.doc().by_name(&fillet).expect("f").id)
        .and_then(|o| o.get("topo_ids"))
    {
        Some(Value::List(l)) => l
            .iter()
            .find_map(|v| match v {
                Value::Text(t) if t.contains("fillet") => Some(t.clone()),
                _ => None,
            })
            .expect("fillet face"),
        other => panic!("{other:?}"),
    };
    let mut app = App::new(h);
    settle(&mut app);
    open(&mut app, "design.thread");
    // Première face : l'arbre ; seconde : le congé.
    app.shell.update_dialog(
        &json!({"face": side, "faces": [{"face": face}], "designation": "M12x1.75"}),
        true,
    );
    settle(&mut app);
    let texts = painted(&mut app);
    let readable = crate::model::readable_element(&face);
    assert!(!readable.contains('['), "{readable}");
    let want = Msg::ThreadFaceRefused.fmt(&[&readable, &Msg::ThreadFacePartial.text()]);
    assert!(texts.iter().any(|t| t.0 == want), "{want}: {texts:?}");
    assert!(!texts.iter().any(|t| t.0.contains("fillet[")), "{texts:?}");
    // Seule, la face de congé : même raison, dans le formulaire.
    app.shell
        .update_dialog(&json!({"face": face, "designation": "M12x1.75"}), true);
    settle(&mut app);
    let texts = painted(&mut app);
    assert!(texts.iter().any(|t| t.0 == want), "{want}: {texts:?}");
}

// R-1560 (FIL-12) — Filetage personnalisé : « 20 tpi » accepté dans le pas, conicité en
// français, un seul champ de nom, pas de tailles proposées, état oublié après Annuler.

#[test]
fn a_custom_thread_takes_threads_per_inch_and_one_name() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let h = shaft();
    let side = side_of(h.doc(), "Shaft");
    let mut app = App::new(h);
    settle(&mut app);
    open(&mut app, "design.thread");
    app.shell.update_dialog(
        &json!({"face": side, "target": "Shaft", "standard": "custom",
                "major_diameter": "12 mm", "pitch": "1.5 mm", "flank_angle": "60 deg"}),
        true,
    );
    settle(&mut app);
    let texts = painted(&mut app);
    // Textes français, un seul nom, pas de « Filetages proposés ».
    assert!(shows(&texts, Msg::FieldPitchOrTpi.text()), "{texts:?}");
    assert!(
        !texts.iter().any(|t| t.0.contains("none / 1:16")),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.0 == Msg::ThreadSaveName.text()),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.0 == Msg::FieldThreadSuggest.text()),
        "{texts:?}"
    );
    // « 20 tpi » dans le pas. Le titre de la liste de faces passe à la ligne (lot J2,
    // PIE4-9 : le panneau ne s'élargit plus) : le champ est amené dans la vue.
    scroll_form(&mut app, 120.0);
    let texts = painted(&mut app);
    let at = texts
        .iter()
        .find(|t| t.0 == "1.5 mm" || t.0 == "1,5 mm" || t.0 == "1,5\u{a0}mm")
        .unwrap_or_else(|| panic!("pitch field: {texts:?}"))
        .1;
    app.click(at);
    app.frame(vec![super::key(egui::Key::A, egui::Modifiers::COMMAND)]);
    app.frame(vec![egui::Event::Text("20 tpi".into())]);
    app.frame(vec![super::key(egui::Key::Tab, egui::Modifiers::NONE)]);
    settle(&mut app);
    let p = draft(&app);
    assert_eq!(p["tpi"].as_f64(), Some(20.0), "{p}");
    assert!(p.get("pitch").is_none_or(|v| v.is_null()), "{p}");
    // Enregistrer sans nom : la note ; après Annuler et réouverture, plus de note.
    scroll_form(&mut app, -120.0);
    scroll_form(&mut app, 500.0);
    scroll_form(&mut app, 500.0);
    let texts = painted(&mut app);
    let save = texts
        .iter()
        .find(|t| t.0 == Msg::ThreadSave.text() && t.1.y > 0.0 && t.1.y < 800.0)
        .unwrap_or_else(|| panic!("save: {texts:?}"))
        .1;
    app.click(save);
    settle(&mut app);
    let texts = painted(&mut app);
    assert!(shows(&texts, Msg::ThreadSaveNeedsName.text()), "{texts:?}");
    // Dialogue modifié : Échap pose la question « Abandonner ? » (R-1601), on y répond.
    for _ in 0..3 {
        if app.shell.pending_close() {
            let texts = painted(&mut app);
            let at = texts
                .iter()
                .find(|t| t.0 == "Abandonner")
                .unwrap_or_else(|| panic!("abandon: {texts:?}"))
                .1;
            app.click(at);
        } else if app.shell.dialog().is_some() {
            app.frame(vec![super::key(egui::Key::Escape, egui::Modifiers::NONE)]);
        }
    }
    settle(&mut app);
    assert!(app.shell.dialog().is_none());
    open(&mut app, "design.thread");
    app.shell.update_dialog(
        &json!({"face": side, "target": "Shaft", "standard": "custom",
                "major_diameter": "12 mm", "pitch": "1.5 mm"}),
        true,
    );
    settle(&mut app);
    scroll_form(&mut app, 500.0);
    let texts = painted(&mut app);
    assert!(
        texts.iter().any(|t| t.0 == Msg::ThreadSave.text()),
        "{texts:?}"
    );
    assert!(!shows(&texts, Msg::ThreadSaveNeedsName.text()), "{texts:?}");
}

#[test]
fn threads_per_inch_are_read_from_the_pitch_text() {
    use crate::dialogs::lot_h2::tpi_of;
    assert_eq!(tpi_of("20 tpi"), Some(20.0));
    assert_eq!(tpi_of("11,5 filets/pouce"), Some(11.5));
    assert_eq!(tpi_of("1.5 mm"), None);
    assert_eq!(tpi_of("0 tpi"), None);
}

// R-1559 (FIL-11) — Filetage sur points : une profondeur de perçage qui dépasse
// l'épaisseur de la pièce est dite « débouchant ».

#[test]
fn a_hole_deeper_than_the_plate_is_said_to_break_through() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut app = App::new(plate_with_points());
    settle(&mut app);
    open(&mut app, "design.thread");
    let base = json!({"points": ["Trous/P0", "Trous/P1"], "target": "Plate",
                      "designation": "M6x1"});
    app.shell.update_dialog(&base, true);
    settle(&mut app);
    scroll_form(&mut app, 600.0);
    let texts = painted(&mut app);
    // M6 : perçage de 12 mm environ sur une plaque de 8 mm.
    // Lot J3 (FIL4-10) : texte propre au Filetage, sans « À travers tout ».
    let want = Msg::ThreadBreaksThroughMany.fmt(&[&2]);
    assert!(texts.iter().any(|t| t.0 == want), "{want}: {texts:?}");
    let mut p = base;
    p["hole_depth"] = json!("5 mm");
    p["length"] = json!("4 mm");
    app.shell.update_dialog(&p, true);
    settle(&mut app);
    let texts = painted(&mut app);
    assert!(
        !texts.iter().any(|t| t.0.starts_with("Débouchant")),
        "{texts:?}"
    );
}

// R-1563 (FIL-17) — Export : un filetage cosmétique absent du fichier est annoncé, dans
// le dialogue et dans le toast du résultat.

#[test]
fn the_export_warns_that_cosmetic_threads_are_left_out() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut h = shaft();
    let side = side_of(h.doc(), "Shaft");
    exec(
        &mut h,
        "design.thread",
        json!({"face": side, "designation": "M12x1.75"}),
    );
    let dir = std::env::temp_dir().join(format!("poncelet-lot-h2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("arbre.step");
    let r = exec(
        &mut h,
        "design.export",
        json!({"path": path.display().to_string()}),
    );
    assert_eq!(r["cosmetic_threads"], 1, "{r}");
    let toasts = crate::export_dialog::export_toasts(&r);
    let want = Msg::ExportCosmeticThreads.fmt(&[&1]);
    assert!(toasts.iter().any(|t| t.1 == want), "{toasts:?}");
    let _ = std::fs::remove_dir_all(&dir);
    // Dialogue d'export : la même ligne.
    let mut app = App::new(h);
    settle(&mut app);
    open(&mut app, "design.export");
    let texts = painted(&mut app);
    assert!(texts.iter().any(|t| t.0 == want), "{want}: {texts:?}");
}

// R-1562 (FIL-16) — Aperçu d'un filetage mis aux cotes : les anneaux cosmétiques se
// tracent sur le fantôme (la face mise aux cotes n'existe que dans l'aperçu).

#[test]
fn the_preview_of_a_sized_thread_shows_its_rings() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let h = shaft();
    let side = side_of(h.doc(), "Shaft");
    let mut app = App::new(h);
    settle(&mut app);
    open(&mut app, "design.thread");
    // Arbre Ø 12 fileté M10 : la face est mise aux cotes (enlèvement).
    app.shell.update_dialog(
        &json!({"face": side, "target": "Shaft", "designation": "M10x1.5", "sizing": true,
                "representation": "cosmetic"}),
        true,
    );
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog");
    assert!(d.preview_error().is_none(), "{:?}", d.preview_error());
    let preview = d.preview_document().expect("preview").clone();
    let wb = app.wb();
    assert!(!wb.ghosts().is_empty(), "no ghost");
    let mut items: Vec<gustave_viewport::SceneItem> = wb
        .bodies()
        .iter()
        .map(|b| gustave_viewport::SceneItem::solid(b.name.clone(), b.mesh.clone()))
        .collect();
    items.extend(
        wb.ghosts().iter().map(|b| {
            gustave_viewport::SceneItem::ghost(format!("ghost:{}", b.name), b.mesh.clone())
        }),
    );
    let replaced: Vec<String> = wb.ghosts().iter().map(|b| b.name.clone()).collect();
    let meshes = crate::model::thread_ring_meshes(&items, &replaced);
    let rings = crate::model::cosmetic_thread_lines(&preview, &meshes, [0, 0, 0, 255]);
    assert!(!rings.is_empty(), "no ring in the preview");
}

// R-1554 (FIL-4) — Modifier un perçage taraudé en lamé : la raison reste précise
// (valeur manquante), jamais l'erreur générique, aussi en modification.

#[test]
fn an_edited_hole_says_why_too() {
    gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
    let mut h = plate_with_points();
    exec(
        &mut h,
        "design.thread",
        json!({"points": ["Trous/P0", "Trous/P1"], "target": "Plate",
               "standard": "custom", "major_diameter": "10 mm", "pitch": "1.1 mm"}),
    );
    let hole = holes(h.doc()).into_iter().next().expect("hole");
    let mut app = App::new(h);
    settle(&mut app);
    open_edit(&mut app, &hole);
    settle(&mut app);
    let mut p = draft(&app);
    p["hole_type"] = json!("counterbore");
    app.shell.update_dialog(&p, true);
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog");
    let mut key = std::collections::BTreeMap::new();
    key.insert("key".to_string(), json!("diameter"));
    let worded = gustave_widgets::messages::fault_text("object.missing_property", &key, "");
    let shown = d.blocked().unwrap_or_default();
    assert!(
        shown.ends_with(&worded),
        "{shown} | {worded} | {}",
        d.draft_params()
    );
}
