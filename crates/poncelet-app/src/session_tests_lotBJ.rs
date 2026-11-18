//! Sessions du lot BJ (bijouterie, doc 22, ADR-0040) : le dialogue « Pierre » montre
//! l'estimation en direct et crée la pierre ; le dialogue « Serti » propose les pierres
//! de la pièce, dit les cotes automatiques et crée le chaton ; l'estimation seule ne crée
//! rien. Fichier propre au lot (inclus depuis session_tests.rs).

use super::App;
use super::vague_c::shown_texts;
use gustave_shell::DocumentHost;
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
