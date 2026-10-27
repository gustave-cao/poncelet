//! Lot K1 du doc 19 : les fonctions additives fusionnent avec les corps qu'elles
//! touchent (opération « Automatique », ADR-0026). Une extrusion posée sur la face d'un
//! bloc, ou dessinée sur un plan d'origine et qui chevauche ou touche un bloc, ne crée
//! plus de corps séparé ; une extrusion qui ne touche rien crée un nouveau corps et le
//! résultat le dit ; les choix explicites et les documents enregistrés sont respectés ;
//! la décision est figée à la reconstruction.

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Fault, Value};
use serde_json::{Value as J, json};

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J, dry_run: bool) -> Result<ExecResult, Fault> {
    poncelet_core::registry()
        .execute(
            s,
            op,
            p,
            ExecOptions {
                dry_run,
                confirmed: true,
            },
        )
        .map_err(|e| e.fault())
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p, false).unwrap_or_else(|e| panic!("{op}: {e:?}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn body_names(s: &Session) -> Vec<String> {
    poncelet_core::bodies(&s.doc)
        .into_iter()
        .map(|b| b.name)
        .collect()
}

fn volume(s: &Session, name: &str) -> f64 {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc
        .outputs(o.id)
        .and_then(|out| out.get("volume"))
        .and_then(Value::as_quantity)
        .map(|q| q.base_value())
        .unwrap_or_else(|| panic!("{name}.volume ({:?})", s.doc.state(o.id)))
}

fn text_out(s: &Session, name: &str, key: &str) -> Option<String> {
    let o = s.doc.by_name(name)?;
    match s.doc.outputs(o.id)?.get(key)? {
        Value::Text(t) => Some(t.clone()),
        _ => None,
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0)
}

/// Rectangle sketch `name` on `support` (`{"plane": …}` or `{"face": …}`).
fn rect(s: &mut Session, name: &str, support: J, corner: [f64; 2], w: f64, h: f64) {
    let mut p = json!({"name": name});
    if let (Some(m), Some(extra)) = (p.as_object_mut(), support.as_object()) {
        for (k, v) in extra {
            m.insert(k.clone(), v.clone());
        }
    }
    run(s, "design.sketch.create", p);
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": name, "corner": corner, "width": format!("{w} mm"), "height": format!("{h} mm")}),
    );
}

/// Block 60 × 40 × `h` (`h` = 20 mm) on XY: `Extrude1`.
fn block(s: &mut Session) {
    run(
        s,
        "core.parameter.set",
        json!({"name": "h", "value": "20 mm", "unit": "mm"}),
    );
    rect(s, "Sketch1", json!({"plane": "XY"}), [0.0, 0.0], 60.0, 40.0);
    let r = run(
        s,
        "design.extrude",
        json!({"profile": "Sketch1", "distance": "h"}),
    );
    assert_eq!(r["auto"]["result"], "new", "{r}");
}

#[test]
fn k1_an_extrusion_sketched_on_a_face_joins_its_body() {
    let mut s = session();
    block(&mut s);
    rect(
        &mut s,
        "Top",
        json!({"face": "Extrude1/end"}),
        [10.0, 10.0],
        10.0,
        10.0,
    );
    // Aucune opération donnée : « Automatique ».
    let r = run(
        &mut s,
        "design.extrude",
        json!({"profile": "Top", "distance": 5}),
    );
    assert_eq!(r["operation"], "join", "{r}");
    assert_eq!(r["auto"]["result"], "merged");
    assert_eq!(r["auto"]["bodies"], json!(["Extrude1"]));
    assert_eq!(r["body"], "Extrude1");
    assert_eq!(body_names(&s), ["Extrude1"]);
    assert!(near(volume(&s, "Extrude2"), 60.0 * 40.0 * 20.0 + 500.0));
    assert_eq!(text_out(&s, "Extrude2", "auto").as_deref(), Some("merged"));
    let stored = s.doc.by_name("Extrude2").expect("feature");
    assert_eq!(
        stored.props.get("operation"),
        Some(&Value::Text("auto".into()))
    );
}

#[test]
fn k1_an_extrusion_on_an_origin_plane_overlapping_a_block_joins_it() {
    let mut s = session();
    block(&mut s);
    // Même plan XY, à cheval sur le bord du bloc.
    rect(
        &mut s,
        "Boss",
        json!({"plane": "XY"}),
        [50.0, 10.0],
        30.0,
        10.0,
    );
    let r = run(
        &mut s,
        "design.extrude",
        json!({"profile": "Boss", "distance": 10}),
    );
    assert_eq!(r["auto"]["result"], "merged", "{r}");
    assert_eq!(body_names(&s), ["Extrude1"]);
    // 60×40×20 + la partie hors du bloc (20×10×10).
    assert!(near(volume(&s, "Extrude2"), 48_000.0 + 2_000.0));
}

#[test]
fn k1_face_contact_from_an_origin_plane_counts_as_touching() {
    let mut s = session();
    block(&mut s);
    // Sous le bloc, collé à sa face inférieure (z = 0), extrudé vers −Z.
    rect(
        &mut s,
        "Under",
        json!({"plane": "XY"}),
        [0.0, 0.0],
        20.0,
        20.0,
    );
    let r = run(
        &mut s,
        "design.extrude",
        json!({"profile": "Under", "distance": 5, "direction": "reverse"}),
    );
    assert_eq!(r["auto"]["result"], "merged", "{r}");
    assert_eq!(body_names(&s), ["Extrude1"]);
}

#[test]
fn k1_an_extrusion_touching_nothing_starts_a_new_body_and_says_so() {
    let mut s = session();
    block(&mut s);
    rect(
        &mut s,
        "Far",
        json!({"plane": "XY"}),
        [100.0, 0.0],
        10.0,
        10.0,
    );
    let r = run(
        &mut s,
        "design.extrude",
        json!({"profile": "Far", "distance": 10}),
    );
    assert_eq!(r["operation"], "new", "{r}");
    assert_eq!(r["auto"]["result"], "new");
    assert_eq!(r["auto"]["bodies"], json!([]));
    assert_eq!(body_names(&s), ["Extrude1", "Extrude2"]);
    assert_eq!(text_out(&s, "Extrude2", "auto").as_deref(), Some("new"));
}

#[test]
fn k1_a_bridge_merges_every_body_it_touches_and_the_oldest_keeps_its_name() {
    let mut s = session();
    rect(&mut s, "A", json!({"plane": "XY"}), [0.0, 0.0], 10.0, 10.0);
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "A", "distance": 10, "name": "Left"}),
    );
    rect(&mut s, "B", json!({"plane": "XY"}), [30.0, 0.0], 10.0, 10.0);
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "B", "distance": 10, "name": "Right"}),
    );
    assert_eq!(body_names(&s), ["Left", "Right"]);
    // Pont de x = 5 à x = 35 : il chevauche les deux blocs.
    rect(&mut s, "C", json!({"plane": "XY"}), [5.0, 2.0], 30.0, 6.0);
    let r = run(
        &mut s,
        "design.extrude",
        json!({"profile": "C", "distance": 4, "name": "Bridge"}),
    );
    assert_eq!(r["auto"]["bodies"], json!(["Left", "Right"]), "{r}");
    let bodies = poncelet_core::bodies(&s.doc);
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0].name, "Left");
    assert_eq!(bodies[0].tip, "Bridge");
    assert_eq!(bodies[0].features, ["Left", "Right", "Bridge"]);
    // 2 × 1000 + la partie du pont entre les blocs (20 × 6 × 4).
    assert!(near(volume(&s, "Bridge"), 2000.0 + 480.0));
    assert_eq!(text_out(&s, "Bridge", "body").as_deref(), Some("Left"));
    // Déterministe : même clé de forme après un recalcul complet.
    let key = |s: &Session| text_out(s, "Bridge", "shape_key");
    let k1 = key(&s);
    s.doc.mark_all_dirty();
    s.doc.recompute(&s.features);
    assert_eq!(key(&s), k1);
    // Une fonction ajoutée ensuite vise le corps fusionné.
    rect(&mut s, "D", json!({"plane": "XY"}), [32.0, 2.0], 4.0, 4.0);
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "D", "distance": 20, "operation": "cut", "plane_offset": -5}),
    );
    assert_eq!(body_names(&s), ["Left"]);
}

#[test]
fn k1_explicit_choices_are_kept() {
    let mut s = session();
    block(&mut s);
    rect(
        &mut s,
        "Top",
        json!({"face": "Extrude1/end"}),
        [10.0, 10.0],
        10.0,
        10.0,
    );
    let r = run(
        &mut s,
        "design.extrude",
        json!({"profile": "Top", "distance": 5, "operation": "new"}),
    );
    assert!(r.get("auto").is_none(), "{r}");
    assert_eq!(body_names(&s), ["Extrude1", "Extrude2"]);
}

#[test]
fn k1_the_decision_is_frozen_on_rebuild() {
    let mut s = session();
    block(&mut s);
    run(
        &mut s,
        "core.parameter.set",
        json!({"name": "gap", "value": "0 mm", "unit": "mm"}),
    );
    // Bloc posé sur la face supérieure par un décalage de plan `h + gap`.
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "Up", "plane": "XY", "plane_offset": "h + gap"}),
    );
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Up", "corner": [0, 0], "width": "10 mm", "height": "10 mm"}),
    );
    let r = run(
        &mut s,
        "design.extrude",
        json!({"profile": "Up", "distance": 5}),
    );
    assert_eq!(r["auto"]["result"], "merged", "{r}");
    // Le contact disparaît en amont : la fonction reste une jointure (pas de bascule).
    run(
        &mut s,
        "core.parameter.set",
        json!({"name": "gap", "value": "3 mm", "unit": "mm"}),
    );
    s.doc.recompute(&s.features);
    assert_eq!(body_names(&s), ["Extrude1"]);
    assert_eq!(
        text_out(&s, "Extrude2", "operation").as_deref(),
        Some("join")
    );
    // Redemander « Automatique » décide de nouveau : plus de contact, nouveau corps.
    let r = run(
        &mut s,
        "design.set_operation",
        json!({"feature": "Extrude2", "operation": "auto"}),
    );
    assert_eq!(r["auto"]["result"], "new", "{r}");
    assert_eq!(body_names(&s), ["Extrude1", "Extrude2"]);
    // Le contact revient en amont : la fonction reste un corps séparé.
    run(
        &mut s,
        "core.parameter.set",
        json!({"name": "gap", "value": "0 mm", "unit": "mm"}),
    );
    s.doc.recompute(&s.features);
    assert_eq!(body_names(&s), ["Extrude1", "Extrude2"]);
    let r = run(
        &mut s,
        "design.set_operation",
        json!({"feature": "Extrude2", "operation": "auto"}),
    );
    assert_eq!(r["auto"]["result"], "merged", "{r}");
    assert_eq!(body_names(&s), ["Extrude1"]);
}

#[test]
fn k1_saved_documents_keep_their_behaviour() {
    let mut s = session();
    block(&mut s);
    rect(
        &mut s,
        "Top",
        json!({"face": "Extrude1/end"}),
        [10.0, 10.0],
        10.0,
        10.0,
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Top", "distance": 5, "operation": "new"}),
    );
    // Un ancien document n'enregistrait parfois pas l'opération : « nouveau corps ».
    let id = s.doc.by_name("Extrude2").expect("feature").id;
    s.doc
        .transact("old file", "test", |t| t.set(id, "operation", None))
        .expect("edit");
    s.doc.recompute(&s.features);
    assert_eq!(body_names(&s), ["Extrude1", "Extrude2"]);
    // Une reconstruction complète ne décide rien de nouveau.
    s.doc.mark_all_dirty();
    s.doc.recompute(&s.features);
    assert_eq!(body_names(&s), ["Extrude1", "Extrude2"]);
}

#[test]
fn k1_creation_and_resolution_are_one_undo_step_and_a_dry_run_changes_nothing() {
    let mut s = session();
    block(&mut s);
    rect(
        &mut s,
        "Top",
        json!({"face": "Extrude1/end"}),
        [10.0, 10.0],
        10.0,
        10.0,
    );
    let n = s.doc.len();
    let preview = exec(
        &mut s,
        "design.extrude",
        json!({"profile": "Top", "distance": 5}),
        true,
    )
    .expect("preview");
    assert_eq!(preview.result["auto"]["result"], "merged");
    assert_eq!(s.doc.len(), n);
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Top", "distance": 5}),
    );
    assert_eq!(s.doc.len(), n + 1);
    s.doc.undo().expect("undo");
    assert_eq!(s.doc.len(), n);
    assert!(s.doc.by_name("Extrude2").is_none());
}

#[test]
fn k1_revolve_sweep_and_loft_are_automatic_too() {
    let mut s = session();
    block(&mut s);
    // Révolution d'un rectangle appuyé sur l'axe Y, dans le plan XY : un cylindre qui
    // traverse le bloc.
    rect(&mut s, "Rev", json!({"plane": "XY"}), [0.0, 0.0], 5.0, 30.0);
    let r = run(
        &mut s,
        "design.revolve",
        json!({"profile": "Rev", "axis": "Y"}),
    );
    assert_eq!(r["auto"]["result"], "merged", "{r}");
    assert_eq!(body_names(&s), ["Extrude1"]);
    // Lissage entre deux carrés loin du bloc : nouveau corps.
    rect(
        &mut s,
        "L1",
        json!({"plane": "XY"}),
        [200.0, 0.0],
        10.0,
        10.0,
    );
    run(
        &mut s,
        "design.sketch.create",
        json!({"name": "L2", "plane": "XY", "plane_offset": 10}),
    );
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "L2", "corner": [202, 2], "width": "6 mm", "height": "6 mm"}),
    );
    let r = run(&mut s, "design.loft", json!({"sections": ["L1", "L2"]}));
    assert_eq!(r["auto"]["result"], "new", "{r}");
    assert_eq!(body_names(&s).len(), 2);
}

#[test]
fn k1_removing_a_merged_body_keeps_the_join() {
    let mut s = session();
    rect(&mut s, "A", json!({"plane": "XY"}), [0.0, 0.0], 10.0, 10.0);
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "A", "distance": 10, "name": "Left"}),
    );
    rect(&mut s, "B", json!({"plane": "XY"}), [30.0, 0.0], 10.0, 10.0);
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "B", "distance": 10, "name": "Right"}),
    );
    rect(&mut s, "C", json!({"plane": "XY"}), [5.0, 2.0], 30.0, 6.0);
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "C", "distance": 4, "name": "Bridge"}),
    );
    run(&mut s, "design.remove", json!({"feature": "Right"}));
    s.doc.recompute(&s.features);
    assert_eq!(body_names(&s), ["Left"]);
    let bridge = s.doc.by_name("Bridge").expect("bridge");
    assert!(!bridge.suppressed, "the bridge still joins Left");
    assert!(near(volume(&s, "Bridge"), 1000.0 + 25.0 * 6.0 * 4.0));
}

#[test]
fn k1_removing_the_target_body_keeps_automatic_and_starts_a_body() {
    let mut s = session();
    rect(&mut s, "A", json!({"plane": "XY"}), [0.0, 0.0], 10.0, 10.0);
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "A", "distance": 10, "name": "Left"}),
    );
    rect(&mut s, "B", json!({"plane": "XY"}), [30.0, 0.0], 10.0, 10.0);
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "B", "distance": 10, "name": "Right"}),
    );
    rect(&mut s, "C", json!({"plane": "XY"}), [5.0, 2.0], 30.0, 6.0);
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "C", "distance": 4, "name": "Bridge"}),
    );
    run(&mut s, "design.remove", json!({"feature": "Left"}));
    s.doc.recompute(&s.features);
    let bridge = s.doc.by_name("Bridge").expect("bridge");
    // Le choix de l'utilisateur reste « Automatique » ; sans cible, la fonction commence
    // un corps et le corps fusionné redevient séparé.
    assert_eq!(
        bridge.props.get("operation"),
        Some(&Value::Text("auto".into()))
    );
    assert!(bridge.props.get("target").is_none());
    assert!(bridge.props.get("merge").is_none());
    assert_eq!(body_names(&s), ["Right", "Bridge"]);
}
