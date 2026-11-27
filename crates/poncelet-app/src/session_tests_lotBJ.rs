//! Sessions du lot BJ (bijouterie, doc 22, ADR-0040) : le dialogue « Pierre » montre
//! l'estimation en direct et crée la pierre ; le dialogue « Serti » propose les pierres
//! de la pièce, dit les cotes automatiques et crée le chaton ; l'estimation seule ne crée
//! rien ; le dialogue « Bague » convertit la taille, montre le poids du métal, crée le
//! corps de bague et le modifie après coup ; « Tailles de bague » ne crée rien ; la pierre
//! se pose sur la bague d'un bouton. Fichier propre au lot (inclus depuis
//! session_tests.rs).

use super::App;
use super::vague_c::shown_texts;
use gustave_shell::{DocumentHost, ShellRequest};
use gustave_widgets::Msg;
use serde_json::json;

fn settle(app: &mut App) {
    for _ in 0..4 {
        app.frame(Vec::new());
        app.shell.wait_idle();
    }
}

fn open(app: &mut App, entry: &str) {
    app.shell.run_entry(&app.ctx.clone(), entry);
    settle(app);
}

fn apply(app: &mut App) {
    app.shell.apply_dialog();
    settle(app);
    if let Some(d) = app.shell.dialog() {
        panic!("{:?} {}", d.shown_error(), d.draft_params());
    }
}

fn empty_part() -> DocumentHost {
    crate::demo::new_host(gustave_document::Document::new("bague"))
}

#[test]
fn bj_the_stone_dialog_estimates_live_and_creates_the_stone() {
    let mut app = App::new(empty_part());
    open(&mut app, "design.gem");
    app.shell
        .update_dialog(&json!({"cut": "round", "length": 6.5}), true);
    settle(&mut app);
    let texts = shown_texts(&mut app);
    let prefix = Msg::EstimateTrade.text().split("{0}").next().unwrap_or("");
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with(prefix) && t.contains("ct")),
        "{texts:?}"
    );
    apply(&mut app);
    let doc = app.shell.host().doc();
    let gem = doc
        .objects()
        .find(|o| o.kind == poncelet_core::jewelry::GEM_KIND)
        .expect("stone");
    assert_eq!(gem.name, "Gem1");

    // Serti : la pierre de la pièce est proposée, le chaton est créé à part.
    open(&mut app, "design.setting");
    let texts = shown_texts(&mut app);
    assert!(texts.iter().any(|t| t == "Gem1"), "{texts:?}");
    apply(&mut app);
    let doc = app.shell.host().doc();
    let s = doc
        .objects()
        .find(|o| o.kind == poncelet_core::jewelry::SETTING_KIND)
        .expect("setting");
    assert!(matches!(doc.state(s.id), gustave_document::ObjectState::Ok));
}

#[test]
fn bj_the_estimate_dialog_creates_nothing() {
    let mut app = App::new(empty_part());
    open(&mut app, "design.gem.estimate");
    app.shell
        .update_dialog(&json!({"cut": "emerald", "carats": 1}), true);
    settle(&mut app);
    let texts = shown_texts(&mut app);
    let prefix = Msg::EstimateFromWeight
        .text()
        .split("{0}")
        .next()
        .unwrap_or("");
    assert!(texts.iter().any(|t| t.starts_with(prefix)), "{texts:?}");
    assert_eq!(app.shell.host().doc().objects().count(), 0);
}

fn prefix(m: Msg) -> String {
    m.text().split("{0}").next().unwrap_or("").to_string()
}

fn ring(app: &App) -> gustave_document::Object {
    app.shell
        .host()
        .doc()
        .objects()
        .find(|o| o.kind == poncelet_core::jewelry::RING_KIND)
        .cloned()
        .expect("ring")
}

fn inside_diameter(app: &App) -> f64 {
    let doc = app.shell.host().doc();
    let r = ring(app);
    match doc.outputs(r.id).and_then(|o| o.get("inside_diameter")) {
        Some(gustave_document::Value::Real(d)) => *d,
        other => panic!("{other:?}"),
    }
}

#[test]
fn bj_the_ring_dialog_converts_the_size_and_creates_the_ring() {
    let mut app = App::new(empty_part());
    open(&mut app, "design.ring");
    app.shell
        .update_dialog(&json!({"system": "us", "size": "7"}), true);
    settle(&mut app);
    let texts = shown_texts(&mut app);
    // Équivalences de tous les systèmes et poids du métal, en direct.
    assert!(texts.iter().any(|t| t.contains("UK N½")), "{texts:?}");
    let weight = prefix(Msg::RingMetalWeight);
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with(&weight) && t.ends_with(" g")),
        "{texts:?}"
    );
    apply(&mut app);
    let r = ring(&app);
    assert!(matches!(
        app.shell.host().doc().state(r.id),
        gustave_document::ObjectState::Ok
    ));
    assert!((inside_diameter(&app) - 17.32).abs() < 0.02);
}

#[test]
fn bj_the_ring_size_dialog_creates_nothing() {
    let mut app = App::new(empty_part());
    open(&mut app, "design.ring.size");
    app.shell
        .update_dialog(&json!({"system": "uk", "size": "N½"}), true);
    settle(&mut app);
    let texts = shown_texts(&mut app);
    assert!(texts.iter().any(|t| t.contains("US 7")), "{texts:?}");
    assert_eq!(app.shell.host().doc().objects().count(), 0);
}

#[test]
fn bj_a_ring_is_edited_by_its_size_after_creation() {
    let mut app = App::new(empty_part());
    app.shell.request(ShellRequest::Execute {
        op: "design.ring".into(),
        params: json!({"size": "54"}),
    });
    settle(&mut app);
    let name = ring(&app).name;
    // Le dialogue montre la taille française, pas le diamètre stocké.
    let dialog = crate::edit::edit_dialog(app.shell.host().doc(), &name).expect("editable");
    assert_eq!(dialog.params["size"], json!("54"), "{}", dialog.params);
    assert_eq!(dialog.params["system"], json!("fr"));
    // Sans modification : aucune étape.
    let (_, unchanged) = (dialog.translate)(&dialog.params, app.shell.host().doc()).expect("t");
    assert_eq!(unchanged["steps"], json!([]), "{unchanged}");
    app.shell.request(ShellRequest::Edit(name.clone()));
    settle(&mut app);
    app.shell
        .update_dialog(&json!({"size": "60", "profile": "comfort"}), true);
    settle(&mut app);
    apply(&mut app);
    assert!((inside_diameter(&app) - 60.0 / std::f64::consts::PI).abs() < 0.01);
    assert_eq!(
        ring(&app).props.get("profile"),
        Some(&gustave_document::Value::Text("comfort".into()))
    );
}

#[test]
fn bj_the_stone_is_posed_on_the_ring_then_set_and_joined() {
    let mut app = App::new(empty_part());
    app.shell.request(ShellRequest::Execute {
        op: "design.ring".into(),
        params: json!({"size": "54"}),
    });
    settle(&mut app);
    open(&mut app, "design.gem");
    app.shell
        .update_dialog(&json!({"cut": "round", "length": 6.5}), true);
    settle(&mut app);
    let texts = shown_texts(&mut app);
    let pose = Msg::GemOnRing.fmt(&[&"Ring1"]);
    assert!(texts.iter().any(|t| t == &pose), "{texts:?}");
    // Le bouton écrit la position que le dialogue montre ensuite.
    let top = 54.0 / std::f64::consts::PI / 2.0 + 1.8;
    let z = crate::dialogs::lot_bj::girdle_height_on_ring(
        top,
        &poncelet_core::jewelry::gem::GemSpec::new(
            poncelet_core::jewelry::cut::Cut::Round,
            6.5,
            None,
        ),
    );
    app.shell.update_dialog(
        &json!({"plane": "XY", "x": 0, "y": 0, "plane_offset": format!("{z:.2} mm")}),
        true,
    );
    settle(&mut app);
    apply(&mut app);
    open(&mut app, "design.setting");
    app.shell
        .update_dialog(&json!({"gem": "Gem1", "target": "Ring1"}), true);
    settle(&mut app);
    apply(&mut app);
    let doc = app.shell.host().doc();
    let s = doc
        .objects()
        .find(|o| o.kind == poncelet_core::jewelry::SETTING_KIND)
        .expect("setting");
    assert!(
        matches!(doc.state(s.id), gustave_document::ObjectState::Ok),
        "{:?}",
        doc.state(s.id)
    );
}

#[test]
fn bj_a_stone_edited_after_creation_carries_its_setting() {
    let mut app = App::new(empty_part());
    for (op, params) in [
        ("design.gem", json!({"cut": "round", "diameter": 6.5})),
        ("design.setting", json!({"gem": "Gem1"})),
    ] {
        app.shell.request(ShellRequest::Execute {
            op: op.into(),
            params,
        });
        settle(&mut app);
    }
    app.shell.request(ShellRequest::Edit("Gem1".into()));
    settle(&mut app);
    app.shell.update_dialog(&json!({"length": "7 mm"}), true);
    settle(&mut app);
    apply(&mut app);
    let doc = app.shell.host().doc();
    let gem = doc.by_name("Gem1").expect("gem");
    let carats = match doc.outputs(gem.id).and_then(|o| o.get("carats")) {
        Some(gustave_document::Value::Real(c)) => *c,
        other => panic!("{other:?}"),
    };
    assert!(carats > 1.1, "{carats}");
    let s = doc.by_name("Setting1").expect("setting");
    assert!(matches!(doc.state(s.id), gustave_document::ObjectState::Ok));
}

fn setting_state_prop(app: &App) -> Option<String> {
    let doc = app.shell.host().doc();
    match doc.by_name("Setting1")?.props.get("state") {
        Some(gustave_document::Value::Text(t)) => Some(t.clone()),
        _ => None,
    }
}

#[test]
fn bj_a_setting_is_created_open_then_closed_after_the_fact() {
    let mut app = App::new(empty_part());
    app.shell.request(ShellRequest::Execute {
        op: "design.gem".into(),
        params: json!({"cut": "round", "diameter": 6.5}),
    });
    settle(&mut app);
    open(&mut app, "design.setting");
    app.shell.update_dialog(&json!({"state": "open"}), true);
    settle(&mut app);
    let texts = shown_texts(&mut app);
    // Cotes de l'état ouvert, avec leurs valeurs automatiques.
    assert!(
        texts.iter().any(|t| t == Msg::FieldAllowance.text()),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|t| t == Msg::FieldSplay.text()),
        "{texts:?}"
    );
    apply(&mut app);
    assert_eq!(setting_state_prop(&app).as_deref(), Some("open"));
    // Modifier… : l'état se rebascule, les cotes de l'état ouvert partent.
    app.shell.request(ShellRequest::Edit("Setting1".into()));
    settle(&mut app);
    app.shell.update_dialog(&json!({"state": "set"}), true);
    settle(&mut app);
    apply(&mut app);
    assert_eq!(setting_state_prop(&app).as_deref(), Some("set"));
    let doc = app.shell.host().doc();
    let s = doc.by_name("Setting1").expect("setting");
    assert!(matches!(doc.state(s.id), gustave_document::ObjectState::Ok));
}

#[test]
fn bj_every_setting_is_opened_at_once_and_exported_open_for_casting() {
    let mut app = App::new(empty_part());
    for (op, params) in [
        ("design.gem", json!({"cut": "round", "diameter": 6.5})),
        ("design.setting", json!({"gem": "Gem1"})),
    ] {
        app.shell.request(ShellRequest::Execute {
            op: op.into(),
            params,
        });
        settle(&mut app);
    }
    open(&mut app, "design.setting.state");
    apply(&mut app);
    assert_eq!(setting_state_prop(&app).as_deref(), Some("open"));
    // Export pour la fonte : état ouvert imposé, pierres dehors, pas d'avertissement ;
    // l'état serti imposé avertit.
    let doc = app.shell.host().doc();
    let casting = json!({"format": "stl", "path": "x.stl", "setting_state": "open",
                         "exclude_stones": true});
    assert!(!crate::export_dialog::casting_with_set_settings(
        &casting, doc
    ));
    let closed = json!({"format": "stl", "path": "x.stl", "setting_state": "set",
                        "exclude_stones": true});
    assert!(crate::export_dialog::casting_with_set_settings(
        &closed, doc
    ));
    let step = json!({"format": "step", "path": "x.step", "setting_state": "set",
                      "exclude_stones": true});
    assert!(!crate::export_dialog::casting_with_set_settings(&step, doc));
    app.shell.request(ShellRequest::Invoke {
        op: "design.export".into(),
        params: closed,
        preview: false,
    });
    settle(&mut app);
    let texts = shown_texts(&mut app);
    assert!(
        texts.iter().any(|t| t == Msg::ExportSetForCasting.text()),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|t| t == Msg::ExportStateSet.text()),
        "{texts:?}"
    );
}

/// Doc 23 : « Vérifier avant la fonte », « Poser dans le métal » et « Récapitulatif »
/// s'ouvrent depuis l'onglet Bijouterie, agissent et rédigent leur résultat en français.
#[test]
fn bj_casting_check_place_and_summary_dialogs() {
    let mut app = App::new(empty_part());
    for (op, params) in [
        (
            "design.plate",
            json!({"name": "Plate", "width": 20, "height": 20, "thickness": 3}),
        ),
        (
            "design.gem",
            json!({"cut": "round", "diameter": 3, "x": 10, "y": 10, "plane_offset": 3}),
        ),
        (
            "design.setting",
            json!({"gem": "Gem1", "style": "bead", "target": "Plate"}),
        ),
    ] {
        app.shell.request(ShellRequest::Execute {
            op: op.into(),
            params,
        });
        settle(&mut app);
    }
    // Le dialogue du serti dit que la pierre dépasse.
    open(&mut app, "design.gem.place");
    app.shell.update_dialog(&json!({"gem": "Gem1"}), true);
    settle(&mut app);
    apply(&mut app);
    let doc = app.shell.host().doc();
    let gem = doc.by_name("Gem1").expect("gem");
    assert!(gem.props.contains_key("plane_offset"));
    // Contrôle : rien de bloquant, résultat rédigé.
    open(&mut app, "design.casting.check");
    app.shell.apply_dialog();
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog stays with its result");
    let r = d.result().expect("result").clone();
    let text = crate::result_text::result_text("design.casting.check", &r).expect("text");
    assert!(text.starts_with(Msg::CastingOk.text()), "{text}");
    // Récapitulatif : une pierre, le poids du métal.
    open(&mut app, "design.jewel.summary");
    app.shell.apply_dialog();
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog stays with its result");
    let r = d.result().expect("result").clone();
    let text = crate::result_text::result_text("design.jewel.summary", &r).expect("text");
    assert!(text.contains(&prefix(Msg::SummaryStones)), "{text}");
    assert_eq!(r["stone_count"], json!(1), "{r}");
}

#[test]
fn bj_p2_a_row_of_stones_round_the_ring_from_the_dialog() {
    // Doc 23, A-08 : alliance, le nombre de pierres dit en direct ; tout en une étape.
    let mut app = App::new(empty_part());
    app.shell.request(ShellRequest::Execute {
        op: "design.ring".into(),
        params: json!({"size": "54", "width": 3, "thickness": 2, "profile": "flat"}),
    });
    settle(&mut app);
    open(&mut app, "design.gem.row");
    app.shell.update_dialog(
        &json!({"layout": "ring", "cut": "round", "length": "1,8", "arc": "90", "style": "seat"}),
        true,
    );
    settle(&mut app);
    let texts = shown_texts(&mut app);
    let live = Msg::RowLive
        .text()
        .split("{0}")
        .next()
        .unwrap_or("")
        .to_string();
    assert!(texts.iter().any(|t| t.starts_with(&live)), "{texts:?}");
    assert!(
        !texts
            .iter()
            .any(|t| t.contains("design.") || t.contains("row_")),
        "{texts:?}"
    );
    apply(&mut app);
    let doc = app.shell.host().doc();
    let stones = doc
        .objects()
        .filter(|o| o.kind == poncelet_core::jewelry::GEM_KIND)
        .count();
    assert!(stones >= 3, "{stones}");
}

#[test]
fn bj_p2_a_bail_from_the_dialog() {
    // Doc 23, A-15 : bélière d'après la chaîne, fusionnée au pendentif.
    let mut app = App::new(empty_part());
    app.shell.request(ShellRequest::Execute {
        op: "design.plate".into(),
        params: json!({"name": "Pendant", "width": 12, "height": 16, "thickness": 1.5}),
    });
    settle(&mut app);
    open(&mut app, "design.finding");
    app.shell.update_dialog(
        &json!({"type": "bail", "chain": "2,5", "target": "Pendant", "x": 6, "y": 16, "z": "0,75"}),
        true,
    );
    settle(&mut app);
    let texts = shown_texts(&mut app);
    assert!(texts.iter().any(|t| t.contains("4,25")), "{texts:?}");
    apply(&mut app);
    let doc = app.shell.host().doc();
    assert!(doc.by_name("Finding1").is_some());
}

#[test]
fn bj_p3_a_ring_resized_from_the_dialog() {
    // Doc 23, A-24 : la taille actuelle est rappelée, la pierre suit l'anneau.
    let mut app = App::new(empty_part());
    for (op, params) in [
        ("design.ring", json!({"size": "54"})),
        ("design.gem", json!({"cut": "round", "diameter": 5.0})),
        (
            "design.setting",
            json!({"gem": "Gem1", "style": "prong", "target": "Ring1"}),
        ),
        ("design.gem.place", json!({"gem": "Gem1", "how": "head"})),
    ] {
        app.shell.request(ShellRequest::Execute {
            op: op.into(),
            params,
        });
        settle(&mut app);
    }
    open(&mut app, "design.ring.resize");
    app.shell
        .update_dialog(&json!({"system": "fr", "size": "57"}), true);
    settle(&mut app);
    let texts = shown_texts(&mut app);
    let current = Msg::ResizeFrom.text().split("{0}").next().unwrap_or("");
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with(current) && t.contains("54")),
        "{texts:?}"
    );
    apply(&mut app);
    let doc = app.shell.host().doc();
    let ring = doc.by_name("Ring1").expect("ring");
    match doc.outputs(ring.id).and_then(|o| o.get("inside_diameter")) {
        Some(gustave_document::Value::Real(d)) => {
            assert!((d - 57.0 / std::f64::consts::PI).abs() < 0.01, "{d}")
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn bj_p3_print_advice_from_the_dialog() {
    // Doc 23, A-20 : orientation et îles, rien de créé.
    let mut app = App::new(empty_part());
    app.shell.request(ShellRequest::Execute {
        op: "design.ring".into(),
        params: json!({"size": "54"}),
    });
    settle(&mut app);
    open(&mut app, "design.print.advice");
    app.shell.update_dialog(&json!({}), true);
    settle(&mut app);
    app.shell.apply_dialog();
    settle(&mut app);
    let texts = shown_texts(&mut app);
    let best = Msg::PrintBest
        .text()
        .split("{0}")
        .nth(1)
        .unwrap_or("")
        .to_string();
    let head: String = best.chars().take(10).collect();
    assert!(texts.iter().any(|t| t.contains(&head)), "{head} {texts:?}");
    assert!(!crate::dialogs::lot_bj_cast::shown_markers().is_empty());
}

#[test]
fn bj_p3_a_sprue_from_the_dialog() {
    // Doc 23, A-19 : tige posée seule sur la partie la plus épaisse.
    let mut app = App::new(empty_part());
    app.shell.request(ShellRequest::Execute {
        op: "design.ring".into(),
        params: json!({"size": "54"}),
    });
    settle(&mut app);
    open(&mut app, "design.casting.sprue");
    app.shell.update_dialog(&json!({"section_pct": "90"}), true);
    settle(&mut app);
    apply(&mut app);
    let doc = app.shell.host().doc();
    let sprue = doc.by_name("Sprue1").expect("sprue");
    assert_eq!(
        sprue.props.get("type"),
        Some(&gustave_document::Value::Text("sprue".into()))
    );
}

#[test]
fn bj_p3_the_stone_sparkles_in_the_dialog() {
    // Doc 23, A-18 : aperçu calculé dans le dialogue, mesures en clair.
    let mut app = App::new(empty_part());
    app.shell.request(ShellRequest::Execute {
        op: "design.gem".into(),
        params: json!({"cut": "round", "diameter": 5.0}),
    });
    settle(&mut app);
    open(&mut app, "design.gem.render");
    let texts = shown_texts(&mut app);
    let head: String = Msg::RenderMeasures
        .text()
        .split("{0}")
        .next()
        .unwrap_or("")
        .chars()
        .take(12)
        .collect();
    assert!(
        texts.iter().any(|t| t.starts_with(&head)),
        "{head} {texts:?}"
    );
}
