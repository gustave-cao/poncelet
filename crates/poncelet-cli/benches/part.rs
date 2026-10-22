//! Bancs d'essai du recalcul d'une pièce Poncelet (divan) : `cargo bench -p poncelet-cli`.
//!
//! La pièce (environ 50 objets) est construite par les opérations du registre, comme le
//! ferait l'interface : 5 paramètres, une plaque extrudée depuis un rectangle paramétré, puis
//! 22 perçages (une esquisse + un enlèvement de matière chacun), soit une chaîne de 23
//! fonctions de corps. Scénarios :
//! - recalcul complet à froid (cache de formes vidé) ;
//! - modification d'un paramètre utilisé par tous les perçages (opération + recalcul) ;
//! - aperçu à blanc d'un glisser de point de l'esquisse de base (tout l'aval est refait).

use gustave_api::{ExecOptions, Registry, Session};
use gustave_document::Document;
use serde_json::{Value, json};

fn main() {
    divan::main();
}

fn run(reg: &Registry, s: &mut Session, op: &str, params: Value) -> Value {
    reg.execute(s, op, params, ExecOptions::default())
        .unwrap_or_else(|e| panic!("{op}: {e}"))
        .result
}

const HOLES: usize = 22;

/// Builds the part; returns the free point (hole centre) of the base sketch.
fn part() -> (Registry, Session, u64) {
    let reg = poncelet_core::registry();
    let mut s = poncelet_core::session(Document::new("bench"), "bench");
    for (name, value) in [
        ("largeur", "240 mm"),
        ("hauteur", "120 mm"),
        ("ep", "10 mm"),
        ("r", "3 mm"),
        ("pas", "20 mm"),
    ] {
        run(
            &reg,
            &mut s,
            "core.parameter.set",
            json!({"name": name, "value": value, "unit": "mm"}),
        );
    }
    run(&reg, &mut s, "sketch.create", json!({"name": "Base"}));
    let rect = run(
        &reg,
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Base", "width": "largeur", "height": "hauteur"}),
    );
    // Trou central libre (sous-contraint) : c'est son centre que l'on fait glisser.
    let free = run(
        &reg,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": "Base", "center": [120.0, 60.0], "radius": "5 mm"}),
    );
    run(
        &reg,
        &mut s,
        "design.extrude",
        json!({"name": "Plaque", "profile": "Base", "distance": "ep"}),
    );
    for i in 0..HOLES {
        let name = format!("H{i}");
        run(&reg, &mut s, "sketch.create", json!({"name": name}));
        let (x, y) = (15.0 + 20.0 * (i % 11) as f64, 30.0 + 60.0 * (i / 11) as f64);
        let circle = run(
            &reg,
            &mut s,
            "sketch.add_circle",
            json!({"sketch": name, "center": [x, y], "radius": "3 mm"}),
        );
        run(
            &reg,
            &mut s,
            "sketch.add_constraint",
            json!({"sketch": name,
                   "constraint": {"Diameter": {"circle": {"Circle": circle["entity"]}, "value": 1.0}},
                   "value": "2 * r"}),
        );
        run(
            &reg,
            &mut s,
            "design.extrude",
            json!({"name": format!("Percage{i}"), "profile": name, "distance": "ep + 4 mm",
                   "plane_offset": "-2 mm", "operation": "cut"}),
        );
    }
    let _ = rect;
    let center = free["points"][0].as_u64().expect("centre id");
    (reg, s, center)
}

#[divan::bench(sample_count = 10)]
fn full_recompute_cold(bencher: divan::Bencher) {
    let (_reg, s, _) = part();
    bencher
        .with_inputs(|| {
            poncelet_core::ShapeCache::global().clear();
            let mut d = s.doc.clone();
            d.mark_all_dirty();
            d
        })
        .bench_local_refs(|d| d.recompute(&s.features));
}

#[divan::bench(sample_count = 10)]
fn parameter_change(bencher: divan::Bencher) {
    let (reg, mut s, _) = part();
    let mut i = 0u64;
    bencher.bench_local(|| {
        i += 1;
        // Rayon des perçages : toutes les fonctions de corps sauf la plaque sont refaites.
        // Valeur toujours nouvelle : pas de succès du cache de formes.
        let v = format!("{} mm", 2.0 + i as f64 * 1e-3);
        run(
            &reg,
            &mut s,
            "core.parameter.set",
            json!({"name": "r", "value": v}),
        )
    });
}

#[divan::bench(sample_count = 10)]
fn sketch_drag_dry_run(bencher: divan::Bencher) {
    let (reg, mut s, point) = part();
    let mut i = 0u64;
    bencher.bench_local(|| {
        i += 1;
        let to = [120.0 + (i % 50) as f64 * 0.1 + 1e-4 * i as f64, 60.0];
        let r = reg
            .preview_interactive(
                &mut s,
                "sketch.drag_point",
                json!({"sketch": "Base", "point": point, "to": to}),
            )
            .expect("preview");
        assert!(!r.0.changes.is_empty(), "the drag must move the point");
        r
    });
}
