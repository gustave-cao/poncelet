//! Sessions du lot 4 de la revue doc 19 (textes et erreurs) : les erreurs courantes, les
//! libellés d'annulation, les propriétés et la boîte de suppression se lisent en français,
//! sans identifiant interne ni mot anglais (R-402 à R-405).

use super::{App, key};
use crate::model::tests_support::{plate_host, plate_with_fillet};
use egui::Modifiers;
use gustave_api::ExecOptions;
use gustave_shell::ShellRequest;
use gustave_shell::doc_view::{op_error_text, record_label};
use gustave_widgets::i18n::operation_title;
use serde_json::json;

/// Typical English words and internal names that must not reach a French interface.
const FORBIDDEN: &[&str] = &[
    " must ",
    "invalid",
    "not found",
    "needs repair",
    " the ",
    " is ",
    "missing",
    "failed",
    "cannot",
    "expected",
    "error",
    "`",
    "dim_",
    "Plate/",
    "design.",
    "core.",
    "sketch.",
    "ConstraintId",
    "{",
];

fn assert_french(what: &str, text: &str) {
    let padded = format!(" {text} ");
    for w in FORBIDDEN {
        assert!(
            !padded.contains(w),
            "{what}: « {w} » in the text shown: {text}"
        );
    }
}

/// Executes `op` through the shell (failures reported in a toast); returns the toasts
/// it added (the queue keeps only the last few).
fn exec(app: &mut App, op: &str, params: serde_json::Value) -> Vec<String> {
    let before = toast_texts(app);
    app.shell.request(ShellRequest::Execute {
        op: op.into(),
        params,
    });
    app.frame(Vec::new());
    app.frame(Vec::new());
    let after = toast_texts(app);
    // Plus long suffixe de `before` qui commence `after` : le reste est nouveau.
    let common = (0..=before.len().min(after.len()))
        .rev()
        .find(|&n| before[before.len() - n..] == after[..n])
        .unwrap_or(0);
    after[common..].to_vec()
}

fn toast_texts(app: &App) -> Vec<String> {
    app.shell
        .toasts()
        .items()
        .iter()
        .map(|t| t.text.clone())
        .collect()
}

#[test]
fn every_operation_has_a_french_title() {
    // R-402 / R-403 : les titres d'opérations des toasts, de l'historique et de la
    // palette ne retombent jamais sur l'identifiant ni sur le titre anglais du registre.
    let h = plate_host();
    let missing: Vec<&str> = h
        .registry()
        .specs()
        .iter()
        .map(|s| s.id.as_str())
        .filter(|id| operation_title(id).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "operations without a French title: {missing:?}"
    );
}

#[test]
fn common_errors_read_in_french() {
    // R-402 : toasts des erreurs courantes rédigés à partir des codes.
    let mut app = App::new(plate_with_fillet());
    let mut toasts = Vec::new();
    // Nom déjà pris.
    let other = app
        .shell
        .host()
        .doc()
        .objects()
        .map(|o| o.name.clone())
        .find(|n| n != "Fillet1")
        .expect("another object");
    toasts.extend(exec(
        &mut app,
        "core.object.rename",
        json!({"object": "Fillet1", "name": other}),
    ));
    // Objet inconnu.
    toasts.extend(exec(
        &mut app,
        "core.object.rename",
        json!({"object": "Inconnu", "name": "b"}),
    ));
    // Profil ouvert : une ligne seule extrudée.
    toasts.extend(exec(
        &mut app,
        "design.sketch.create",
        json!({"name": "Ouvert", "plane": "XY"}),
    ));
    toasts.extend(exec(
        &mut app,
        "sketch.draw",
        json!({"sketch": "Ouvert", "shape": {"line": {"start": [0, 0], "end": [10, 0]}}}),
    ));
    toasts.extend(exec(
        &mut app,
        "design.extrude",
        json!({"profile": "Ouvert", "distance": "5 mm"}),
    ));
    // Entité inconnue dans une esquisse.
    toasts.extend(exec(
        &mut app,
        "sketch.dimension",
        json!({"sketch": "Ouvert", "entities": [999], "value": "5 mm"}),
    ));
    // Cote nulle.
    toasts.extend(exec(
        &mut app,
        "sketch.dimension",
        json!({"sketch": "Ouvert", "entities": [1], "value": "0 mm"}),
    ));
    // Paramètre qui utilise un nom inconnu.
    toasts.extend(exec(
        &mut app,
        "core.parameter.set",
        json!({"name": "largeur", "value": "inconnu * 2"}),
    ));
    assert!(toasts.len() >= 5, "{toasts:?}");
    // États des fonctions en erreur (infobulles de l'arbre).
    for row in crate::model::feature_rows(app.shell.host().doc()) {
        if let crate::model::RowState::Error(m) | crate::model::RowState::Blocked(m) = &row.state {
            assert_french(&row.name, m);
        }
    }
    for t in &toasts {
        assert_french("toast", t);
    }
    assert!(
        toasts.iter().any(|t| t.contains("déjà utilisé")),
        "{toasts:?}"
    );
    assert!(
        toasts.iter().any(|t| t.contains("Renommer un objet")),
        "the title of the operation, not its id: {toasts:?}"
    );
}

#[test]
fn feature_errors_in_the_tree_read_in_french() {
    // R-402 : état d'une fonction en erreur (infobulle de l'arbre, Propriétés).
    let mut h = plate_with_fillet();
    h.execute(
        "core.property.set",
        json!({"object": "Fillet1", "key": "radius", "value": "-2 mm"}),
        ExecOptions::default(),
    )
    .expect("set");
    let rows = crate::model::feature_rows(h.doc());
    let fillet = rows.iter().find(|r| r.name == "Fillet1").expect("fillet");
    let crate::model::RowState::Error(m) = &fillet.state else {
        panic!("{:?}", fillet.state);
    };
    assert_french("tree state", m);
    assert!(m.contains("rayon") && m.contains("positif"), "{m}");
    // Même texte dans le panneau générique (état d'un nœud).
    let o = h.doc().by_name("Fillet1").expect("fillet");
    let st = gustave_shell::doc_view::node_state(h.doc(), o);
    assert_french("node state", st.message().unwrap_or_default());
}

#[test]
fn op_errors_are_worded_from_their_code() {
    // R-402 : texte rédigé à partir du code, pour chaque famille d'erreur courante.
    let mut h = plate_with_fillet();
    let mut texts = Vec::new();
    let other = h
        .doc()
        .objects()
        .map(|o| o.name.clone())
        .find(|n| n != "Fillet1")
        .expect("another object");
    let mut run = |op: &str, p: serde_json::Value| {
        let e = h.execute(op, p, ExecOptions::default()).expect_err(op);
        texts.push((op.to_string(), op_error_text(&e)));
    };
    run(
        "core.object.rename",
        json!({"object": "Fillet1", "name": other}),
    );
    run("core.object.get", json!({"object": "Inconnu"}));
    run("core.history.redo", json!({}));
    run("design.fillet", json!({"edges": [], "radius": "2 mm"}));
    run("core.parameter.set", json!({"name": "mm", "value": "2"}));
    for (op, t) in &texts {
        assert_french(op, t);
    }
}

#[test]
fn undo_labels_and_history_are_french() {
    // R-403 : libellé d'annulation construit par l'interface à partir de l'opération et
    // de ses paramètres, pas du libellé anglais du cœur.
    let mut app = App::new(plate_host());
    exec(
        &mut app,
        "design.sketch.create",
        json!({"name": "Esquisse1", "plane": "XY"}),
    );
    exec(
        &mut app,
        "sketch.draw",
        json!({"sketch": "Esquisse1", "shape": {"line": {"start": [0, 0], "end": [10, 0]}}}),
    );
    exec(
        &mut app,
        "core.parameter.set",
        json!({"name": "largeur", "value": "20 mm"}),
    );
    exec(
        &mut app,
        "core.rollback.set",
        json!({"position": "Esquisse1"}),
    );
    exec(&mut app, "core.rollback.set", json!({"position": "end"}));
    let labels: Vec<String> = app
        .shell
        .host()
        .doc()
        .undo_records()
        .map(record_label)
        .collect();
    for l in &labels {
        assert_french("history", l);
    }
    assert!(
        labels.contains(&"Tracer une ligne (Esquisse1)".to_string()),
        "{labels:?}"
    );
    assert!(
        labels.contains(&"Modifier le paramètre largeur".to_string()),
        "{labels:?}"
    );
    assert!(
        labels.contains(&"Barre de reprise avant Esquisse1".to_string()),
        "{labels:?}"
    );
    // Ctrl+Z : le toast « Annulé : … » reprend le libellé français.
    app.frame(vec![key(egui::Key::Z, Modifiers::COMMAND)]);
    app.frame(Vec::new());
    let toasts = toast_texts(&app);
    assert!(
        toasts
            .iter()
            .any(|t| t == "Annulé : Barre de reprise à la fin"),
        "{toasts:?}"
    );
}

#[test]
fn deletion_reasons_read_in_french() {
    // R-402 : raisons courtes de la boîte de suppression rédigées à partir des notes
    // codées de `design.remove.impact` (jamais le texte anglais du cœur).
    let mut h = plate_with_fillet();
    h.execute(
        "core.parameter.set",
        json!({"name": "r", "value": "3 mm"}),
        ExecOptions::default(),
    )
    .expect("param");
    h.execute(
        "core.property.set",
        json!({"object": "Fillet1", "key": "radius", "value": "= r"}),
        ExecOptions::default(),
    )
    .expect("radius");
    let r = h
        .execute(
            "design.remove.impact",
            json!({"feature": "r"}),
            ExecOptions::default(),
        )
        .expect("impact")
        .result;
    let impacts = r["rebuild"]["impacts"].as_array().expect("impacts");
    let fillet = impacts
        .iter()
        .find(|i| i["name"] == "Fillet1")
        .unwrap_or_else(|| panic!("fillet impacted: {r}"));
    let reasons = crate::remove_dialog::impact_reasons(fillet);
    assert!(!reasons.is_empty(), "{fillet}");
    for t in &reasons {
        assert_french("remove reason", t);
    }
    assert!(
        reasons[0].starts_with("Rayon prend la valeur"),
        "{reasons:?}"
    );
}

/// A plate with one feature of each common kind (failures are ignored: only the
/// objects that exist are inspected).
fn many_features() -> gustave_shell::DocumentHost {
    let mut h = plate_with_fillet();
    for (op, p) in [
        (
            "design.chamfer",
            json!({"target": "Fillet1", "faces": ["Plate/end"], "distance": "1 mm"}),
        ),
        (
            "design.plane",
            json!({"name": "Haut", "base": "XY", "distance": "20 mm"}),
        ),
        ("design.axis", json!({"points": [[0, 0, 0], [0, 0, 1]]})),
        (
            "design.point",
            json!({"name": "P1", "x": 30, "y": 20, "z": 8}),
        ),
        (
            "design.hole",
            json!({"face": "Plate/end", "positions": [[10.0, 10.0]], "size": "M4", "depth": 5}),
        ),
        (
            "design.shell",
            json!({"faces": ["Plate/start"], "thickness": "1 mm"}),
        ),
        (
            "design.pattern",
            json!({"seeds": ["Fillet1"], "direction": "X", "count": 2, "spacing": "70 mm"}),
        ),
        ("design.mirror", json!({"plane": "YZ"})),
    ] {
        if let Err(e) = h.execute(op, p, ExecOptions::default()) {
            eprintln!("{op}: {e}");
        }
    }
    h
}

#[test]
fn properties_show_no_internal_key_nor_json() {
    // R-404 : Propriétés en mots métier — type, libellés, sélections résumées, listes
    // fermées traduites, corps nommé — sans clé interne, JSON ni type `design.*`.
    use gustave_widgets::property_grid::PropValue;
    let h = many_features();
    let mut seen = 0;
    for o in h.doc().objects() {
        let sel = gustave_shell::doc_view::Selection {
            object: Some(o.id.to_string()),
            entity: None,
        };
        let sections = gustave_shell::doc_view::property_sections_with(
            h.doc(),
            &sel,
            &crate::present::PonceletPresenter,
        );
        for r in sections.into_iter().flat_map(|s| s.rows) {
            seen += 1;
            let what = format!("{} / {}", o.name, r.label);
            assert!(
                !r.label.contains('_') && r.label.chars().next().is_some_and(char::is_uppercase),
                "{what}: internal key as label"
            );
            let shown = match &r.value {
                PropValue::Json(j) => panic!("{what}: JSON shown: {j}"),
                PropValue::Text(t) | PropValue::Mono(t) => t.clone(),
                _ => String::new(),
            };
            if r.key != "name" {
                assert_french(&what, &shown);
                for raw in [
                    "new",
                    "join",
                    "two_points",
                    "offset",
                    "coordinates",
                    "blind",
                ] {
                    assert_ne!(shown, raw, "{what}: internal value");
                }
            }
        }
    }
    assert!(seen > 40, "{seen} rows");
    // Le corps est nommé par son nom, pas par la fonction qui porte sa version.
    let chamfer = h.doc().by_name("Chamfer1").expect("chamfer");
    let sel = gustave_shell::doc_view::Selection {
        object: Some(chamfer.id.to_string()),
        entity: None,
    };
    let rows: Vec<_> = gustave_shell::doc_view::property_sections_with(
        h.doc(),
        &sel,
        &crate::present::PonceletPresenter,
    )
    .into_iter()
    .flat_map(|s| s.rows)
    .collect();
    let body = rows.iter().find(|r| r.key == "target").expect("body row");
    assert_eq!(body.value, PropValue::Text("Plate".into()));
    let kind = rows.iter().find(|r| r.key == "kind").expect("kind row");
    assert_eq!(kind.value, PropValue::Text("Chanfrein".into()));
}

#[test]
fn angles_read_with_the_degree_sign() {
    // R-406 : « 30° » et non « 30 deg » dans Propriétés et l'éditeur de cote ; une
    // expression reste telle quelle.
    use gustave_shell::doc_view::degree_sign;
    assert_eq!(degree_sign("30 deg"), "30°");
    assert_eq!(degree_sign("25.016893 deg"), "25.016893°");
    assert_eq!(degree_sign("angle / 2"), "angle / 2");
    assert_eq!(degree_sign("12 mm"), "12 mm");
    // Le texte affiché est relu par l'analyseur.
    assert!("30°".parse::<gustave_units::Quantity>().is_ok());
}

#[test]
fn a_too_large_fillet_says_what_to_do() {
    // R-402 : l'échec du noyau sur un congé porte le code `kernel.feature_failed` ; la
    // phrase française nomme le corps et dit quoi faire (vu à l'écran : rayon de 30 mm
    // sur une plaque de 8 mm).
    let mut h = plate_with_fillet();
    h.execute(
        "core.property.set",
        json!({"object": "Fillet1", "key": "radius", "value": "30 mm"}),
        ExecOptions::default(),
    )
    .expect("set");
    let rows = crate::model::feature_rows(h.doc());
    let fillet = rows.iter().find(|r| r.name == "Fillet1").expect("fillet");
    let crate::model::RowState::Error(m) = &fillet.state else {
        panic!("{:?}", fillet.state);
    };
    assert_french("tree state", m);
    assert!(
        m.contains("Impossible de construire le congé") && m.contains("Réduisez le rayon"),
        "{m}"
    );
}
