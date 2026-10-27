//! Sessions du lot K, K4 du doc 19 (R-2151 et suivantes) : choix à icônes dans les
//! dialogues, icônes de l'arbre, disposition commune des dialogues, textes clarifiés.
//! Fichier propre au lot (inclus depuis session_tests.rs).

use super::App;
use super::vague_c::shown_texts;
use egui::{RawInput, Rect, pos2, vec2};
use gustave_widgets::{Icon, Msg};
use serde_json::{Value as Json, json};

fn open(app: &mut App, entry: &str) {
    app.shell.run_entry(&app.ctx.clone(), entry);
    for _ in 0..3 {
        app.frame(Vec::new());
        app.shell.wait_idle();
    }
}

fn params(app: &App) -> Json {
    app.shell.dialog().expect("dialog").draft_params()
}

/// Screen rectangle of the widget whose accessible name is `label` (`nth` match).
fn widget_rect(app: &mut App, label: &str, nth: usize) -> Option<Rect> {
    app.ctx.enable_accesskit();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
        ..RawInput::default()
    };
    let shell = &mut app.shell;
    let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
    out.textures_delta.clear();
    app.shell.wait_idle();
    let update = out.platform_output.accesskit_update?;
    let mut found: Vec<Rect> = update
        .nodes
        .iter()
        .filter_map(|(_, n)| {
            let b = n.bounds()?;
            (n.label() == Some(label)).then(|| {
                Rect::from_min_max(
                    pos2(b.x0 as f32, b.y0 as f32),
                    pos2(b.x1 as f32, b.y1 as f32),
                )
            })
        })
        .collect();
    found.sort_by(|a, b| a.top().total_cmp(&b.top()));
    found.get(nth).copied()
}

fn click_label(app: &mut App, label: &str) {
    let r = widget_rect(app, label, 0).unwrap_or_else(|| panic!("no widget « {label} »"));
    app.click(r.center());
    app.shell.wait_idle();
    app.frame(Vec::new());
}

/// R-2153 : l'étendue d'une extrusion se choisit en tuiles à icône, sans le mot de
/// perçage « Borgne » ; un clic sur une tuile écrit sa valeur.
#[test]
fn extrude_extent_is_a_row_of_icon_tiles() {
    let mut app = App::new(crate::demo::demo_host());
    open(&mut app, "design.extrude");
    assert_eq!(params(&app)["extent"], "blind");
    let texts = shown_texts(&mut app);
    assert!(
        !texts.iter().any(|t| t == Msg::ExtentBlind.text()),
        "« Borgne » still shown"
    );
    assert!(texts.iter().any(|t| t == Msg::ExtentDistance.text()));
    click_label(&mut app, Msg::ExtentThroughAll.text());
    assert_eq!(params(&app)["extent"], "through_all", "{}", params(&app));
}

/// R-2152 : l'opération est une rangée de tuiles ; « Enlever » écrit `cut` et fait
/// paraître le corps visé. « Automatique » n'est proposée que si le cœur la connaît.
#[test]
fn operation_tiles_write_the_operation_and_show_the_body() {
    let mut app = App::new(crate::demo::demo_host());
    open(&mut app, "design.revolve");
    let auto = crate::dialogs::lot_k4::auto_operation_available();
    let expected = if auto { "auto" } else { "new" };
    assert_eq!(params(&app)["operation"], expected);
    assert_eq!(
        widget_rect(&mut app, Msg::OpAuto.text(), 0).is_some(),
        auto,
        "the « Automatique » tile follows the core"
    );
    assert!(params(&app).get("target").is_none());
    click_label(&mut app, Msg::OpCut.text());
    let p = params(&app);
    assert_eq!(p["operation"], "cut", "{p}");
    assert_eq!(p["target"], "Plaque", "{p}");
}

/// R-2154 : méthodes d'un plan, d'un axe, d'un point, d'un chanfrein et type d'une
/// répétition en tuiles à icône.
#[test]
fn methods_are_icon_tiles() {
    for (op, tile, key, value) in [
        (
            "design.plane",
            Msg::MethodThreePoints,
            "method",
            "three_points",
        ),
        ("design.axis", Msg::MethodCylinder, "method", "cylinder"),
        (
            "design.pattern",
            Msg::PatternCircularKind,
            "pattern",
            "circular",
        ),
        ("design.chamfer", Msg::ChamferAngle, "angle", "45 deg"),
    ] {
        let mut app = App::new(crate::demo::demo_host());
        open(&mut app, op);
        click_label(&mut app, tile.text());
        let p = params(&app);
        assert_eq!(p[key], value, "{op}: {p}");
    }
}

/// R-2160 : un point sur un sommet dit quoi faire, plus de « A & B & C » ; R-2163 : le
/// mode « Sommet » se choisit (il retombait sur « Coordonnées »).
#[test]
fn vertex_point_says_what_to_do() {
    let mut app = App::new(crate::demo::demo_host());
    open(&mut app, "design.point");
    click_label(&mut app, Msg::MethodVertex.text());
    let texts = shown_texts(&mut app);
    assert!(!texts.iter().any(|t| t.contains("A & B & C")), "{texts:?}");
    assert!(
        texts.iter().any(|t| t == Msg::PointPickHintVertex.text()),
        "{texts:?}"
    );
}

/// R-2158 : répétition, symétrie et coque suivent la disposition commune (E-41) :
/// sélections en tête (corps, fonctions répétées), puis les paramètres.
#[test]
fn pattern_selections_come_first() {
    let mut app = App::new(crate::demo::demo_host());
    open(&mut app, "design.pattern");
    let texts = shown_texts(&mut app);
    let pos = |t: &str| texts.iter().position(|x| x == t);
    let sel = pos(&Msg::GroupSelections.text().to_uppercase())
        .or_else(|| pos(Msg::GroupSelections.text()))
        .expect("selections title");
    let seeds = pos(Msg::FieldSeeds.text()).expect("seeds");
    let kind = pos(Msg::FieldPattern.text()).expect("type");
    assert!(sel < seeds && seeds < kind, "{texts:?}");
    let mut app = App::new(crate::demo::demo_host());
    open(&mut app, "design.shell");
    let texts = shown_texts(&mut app);
    let pos = |t: &str| texts.iter().position(|x| x == t);
    let body = pos(Msg::FieldTarget.text()).expect("body");
    let thick = pos(Msg::FieldThickness.text()).expect("thickness");
    assert!(body < thick, "the body is a selection: {texts:?}");
}

/// R-2159 : une seule aide sous l'axe d'une révolution, sans identifiant interne (E5).
#[test]
fn revolve_axis_has_one_hint_without_internal_ids() {
    let mut app = App::new(crate::demo::demo_host());
    open(&mut app, "design.revolve");
    let texts = shown_texts(&mut app);
    let both = texts.iter().any(|t| t == Msg::RevolveAxisHint.text())
        && texts.iter().any(|t| t == Msg::AxisPickHint.text());
    assert!(!both, "two hints under the axis: {texts:?}");
    assert!(!texts.iter().any(|t| t.contains("(E5)")), "{texts:?}");
}

/// R-2161 : le profil d'un balayage s'appelle « Profil », à côté du « Chemin ».
#[test]
fn sweep_names_its_profile() {
    let mut app = App::new(crate::demo::demo_host());
    open(&mut app, "design.sweep");
    let texts = shown_texts(&mut app);
    assert!(texts.iter().any(|t| t == Msg::FieldSweepProfile.text()));
    assert!(texts.iter().any(|t| t == Msg::FieldPath.text()));
}

/// R-2155 : dans l'arbre, un enlèvement montre l'icône d'enlèvement, une répétition
/// circulaire la sienne, balayage et lissage les leurs (plus le cube générique).
#[test]
fn tree_icons_follow_the_feature() {
    let mut h = crate::demo::demo_host();
    h.execute(
        "design.extrude",
        json!({"name": "Poche", "profile": "Fixation", "distance": "3 mm",
               "operation": "cut", "target": "Plaque"}),
        gustave_api::ExecOptions::default(),
    )
    .expect("cut");
    let rows = crate::model::feature_rows(h.doc());
    let icon =
        |name: &str| crate::tree::row_icon(rows.iter().find(|r| r.name == name).expect("row"));
    assert_eq!(icon("Poche"), Icon::Cut);
    assert_eq!(icon("Plaque"), Icon::Extrude);
    let mut row = rows[0].clone();
    for (kind, variant, expected) in [
        ("design.pattern", Some("circular"), Icon::PatternCircular),
        ("design.pattern", Some("linear"), Icon::Pattern),
        ("design.sweep", None, Icon::Sweep),
        ("design.loft", None, Icon::Loft),
    ] {
        row.kind = kind.into();
        row.variant = variant.map(String::from);
        assert_eq!(crate::tree::row_icon(&row), expected, "{kind}");
    }
}
