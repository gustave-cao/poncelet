//! Revue doc 19, lot 8 (R-810) : coût de reconstruction d'une pièce de 22 et de 100
//! fonctions. Mesure, pas un test de régression : lancer en release avec
//! `cargo test --release -p poncelet-core --test perf_lot8 -- --ignored --nocapture`.

use gustave_api::{ExecOptions, Session};
use gustave_document::Document;
use serde_json::{Value as J, json};
use std::time::Instant;

fn run(s: &mut Session, op: &str, p: J) -> J {
    poncelet_core::registry()
        .execute(
            s,
            op,
            p.clone(),
            ExecOptions {
                dry_run: false,
                confirmed: true,
            },
        )
        .unwrap_or_else(|e| panic!("{op} {p}: {e}"))
        .result
}

fn param(s: &mut Session, name: &str, value: &str) {
    run(
        s,
        "core.parameter.set",
        json!({"name": name, "value": value, "unit": "mm"}),
    );
}

/// Plate with `n` pockets (one sketch on the top face and one cut each) and a tapped
/// hole pattern: `2 n + 3` objects of the tree.
fn part(n: usize) -> Session {
    let mut s = poncelet_core::session(Document::new("perf"), "perf");
    param(&mut s, "h", "20 mm");
    param(&mut s, "d", "5 mm");
    run(&mut s, "sketch.create", json!({"name": "Base"}));
    let cols = 10;
    let rows = n.div_ceil(cols).max(1);
    let (w, hgt) = (30.0 * cols as f64 + 20.0, 60.0 * rows as f64 + 80.0);
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "Base", "corner": [0, 0], "width": format!("{w} mm"), "height": format!("{hgt} mm")}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "Base", "distance": "h"}),
    );
    for k in 0..n {
        let name = format!("P{k}");
        run(
            &mut s,
            "design.sketch.create",
            json!({"name": name, "face": "Extrude1/end"}),
        );
        run(
            &mut s,
            "sketch.add_circle",
            json!({"sketch": name, "center": [15.0 + (k % cols) as f64 * 28.0, 30.0 + (k / cols) as f64 * 60.0], "radius": 6}),
        );
        let dist = if k == n - 1 { "d" } else { "5 mm" };
        run(
            &mut s,
            "design.extrude",
            json!({"profile": name, "distance": dist, "direction": "reverse", "operation": "cut"}),
        );
    }
    let y = hgt - 30.0;
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[150, y], [170, y], [190, y]], "hole_type": "tapped", "size": "M6", "depth": "10 mm"}),
    );
    s.doc.recompute(&s.features);
    s
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

fn measure(n: usize) {
    let t = Instant::now();
    let mut s = part(n);
    let build = ms(t);
    let t = Instant::now();
    param(&mut s, "d", "6 mm");
    let last = ms(t);
    let t = Instant::now();
    param(&mut s, "h", "25 mm");
    let base = ms(t);
    let t = Instant::now();
    s.doc.mark_all_dirty();
    s.doc.recompute(&s.features);
    let warm = ms(t);
    let t = Instant::now();
    run(&mut s, "design.remove.impact", json!({"feature": "P4"}));
    let impact_both = ms(t);
    let t = Instant::now();
    run(
        &mut s,
        "design.remove.impact",
        json!({"feature": "P3", "mode": "rebuild"}),
    );
    let impact_one = ms(t);
    let t = Instant::now();
    run(
        &mut s,
        "design.remove.impact",
        json!({"feature": "Extrude1", "mode": "rebuild"}),
    );
    let impact_base = ms(t);
    let stats = poncelet_core::ShapeCache::global().stats();
    println!(
        "perf {n} pockets ({} objects): build {build:.0} ms, last pocket {last:.1} ms, \
         base height {base:.1} ms, warm full recompute {warm:.1} ms, remove.impact P4 (both \
         modes) {impact_both:.1} ms, remove.impact P3 (rebuild) {impact_one:.1} ms, remove.impact Extrude1 {impact_base:.1} ms, cache {} shapes \
         {:.1} MB",
        s.doc.len(),
        stats.entries,
        poncelet_core::ShapeCache::global().bytes() as f64 / 1e6,
    );
}

#[test]
#[ignore = "mesure de performance (release)"]
fn rebuild_cost_of_parts_of_20_and_100_features() {
    measure(20);
    measure(50);
}
