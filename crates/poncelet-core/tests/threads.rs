//! `design.thread` end to end, and the geometric verification of doc 16 §6.3 on one
//! sample per family: axial sections (flank angle, pitch, root), three-wire
//! measurement of the pitch diameter, virtual GO / NO-GO gauges, gauge plane
//! stand-off of taper threads.

use gustave_api::{ExecOptions, ExecResult, Session};
use gustave_document::{Document, Fault, Value};
use kernel_api::gustave_math::{Point2, Point3, Vec3};
use poncelet_core::codes;
use serde_json::{Value as J, json};

fn session() -> Session {
    poncelet_core::session(Document::new("test"), "test")
}

fn exec(s: &mut Session, op: &str, p: J) -> Result<ExecResult, String> {
    poncelet_core::registry()
        .execute(
            s,
            op,
            p,
            ExecOptions {
                dry_run: false,
                confirmed: true,
            },
        )
        .map_err(|e| e.to_string())
}

fn run(s: &mut Session, op: &str, p: J) -> J {
    let res = exec(s, op, p).unwrap_or_else(|e| panic!("{op}: {e}"));
    assert!(res.errors.is_empty(), "{op}: {:?}", res.errors);
    res.result
}

fn fails(s: &mut Session, op: &str, p: J) -> Fault {
    let n = s.doc.len();
    let e = poncelet_core::registry()
        .execute(
            s,
            op,
            p,
            ExecOptions {
                dry_run: false,
                confirmed: true,
            },
        )
        .expect_err("should fail");
    assert_eq!(s.doc.len(), n, "nothing created");
    e.fault()
}

fn out(s: &Session, name: &str, key: &str) -> Value {
    let o = s.doc.by_name(name).unwrap_or_else(|| panic!("no {name}"));
    s.doc
        .outputs(o.id)
        .and_then(|out| out.get(key))
        .cloned()
        .unwrap_or_else(|| panic!("{name}.{key} ({:?})", s.doc.state(o.id)))
}

fn json_out(s: &Session, name: &str, key: &str) -> J {
    match out(s, name, key) {
        Value::Json(j) => j,
        other => panic!("{name}.{key}: {other:?}"),
    }
}

fn volume(s: &Session, name: &str) -> f64 {
    out(s, name, "volume")
        .as_quantity()
        .map(|q| q.base_value())
        .expect("volume")
}

fn topo_ids(s: &Session, name: &str) -> Vec<String> {
    match out(s, name, "topo_ids") {
        Value::List(l) => l
            .iter()
            .map(|v| match v {
                Value::Text(t) => t.clone(),
                other => other.to_string(),
            })
            .collect(),
        other => panic!("topo_ids {other:?}"),
    }
}

/// Mesh of a feature's solid (from the global shape cache).
fn mesh(s: &Session, name: &str) -> kernel_api::Mesh {
    let o = s.doc.by_name(name).expect("feature");
    let key = match out(s, name, "shape_key") {
        Value::Text(t) => poncelet_core::key_from_text(&t).expect("key"),
        other => panic!("{other:?}"),
    };
    poncelet_core::ShapeCache::global()
        .get(o.id, key)
        .expect("cached shape")
        .solid
        .mesh()
        .clone()
}

/// Cylinder of radius `r`, height `h` on XY, axis Z (named `Extrude1`); returns its
/// side face.
fn shaft(s: &mut Session, r: f64, h: f64) -> String {
    run(s, "sketch.create", json!({"name": "S"}));
    run(
        s,
        "sketch.add_circle",
        json!({"sketch": "S", "center": [0, 0], "radius": r}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "S", "distance": format!("{h} mm")}),
    );
    topo_ids(s, "Extrude1")
        .into_iter()
        .find(|t| t.contains("side"))
        .expect("side face")
}

/// Block 40 × 40 × 20 with a through hole of diameter `d` at (20, 20); returns the
/// hole wall.
fn holed_block(s: &mut Session, d: f64) -> String {
    run(s, "sketch.create", json!({"name": "B"}));
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": "B", "corner": [0, 0], "width": "40 mm", "height": "40 mm"}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "B", "distance": "20 mm"}),
    );
    run(
        s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[20, 20]], "diameter": d, "extent": "through_all"}),
    );
    topo_ids(s, "Hole1")
        .into_iter()
        .find(|t| t.starts_with("Hole1/rev"))
        .expect("hole wall")
}

// ------------------------------------------------------------ measurement tools

/// Axial section of a thread feature: segments in (distance from the thread start,
/// radius), in the half-plane at angle `phi` (rad) about the axis.
struct Section {
    segs: Vec<(Point2, Point2)>,
}

fn axis_of(s: &Session, name: &str) -> (Point3, Vec3) {
    let a = json_out(s, name, "thread_axis");
    let v = |k: &str| {
        let x = a[k].as_array().expect(k);
        [
            x[0].as_f64().expect("x"),
            x[1].as_f64().expect("y"),
            x[2].as_f64().expect("z"),
        ]
    };
    let (p, d) = (v("start"), v("direction"));
    (Point3::new(p[0], p[1], p[2]), Vec3::new(d[0], d[1], d[2]))
}

fn section(s: &Session, name: &str, phi: f64) -> Section {
    let (o, d) = axis_of(s, name);
    let u = d.any_orthogonal().normalized().expect("u");
    let v = d.cross(u);
    let dir = u * phi.cos() + v * phi.sin();
    Section {
        segs: kernel_mesh::axial_section(&mesh(s, name), o, d, dir),
    }
}

/// Largest radius of a point at distance `w` of every segment, at axial `z`, when
/// coming from outside (`from_outside`) — or smallest when coming from the axis.
fn wire_centre(sec: &Section, z: f64, w: f64, from_outside: bool) -> f64 {
    let mut best: f64 = if from_outside { 0.0 } else { f64::INFINITY };
    let mut take = |r: f64| {
        if from_outside {
            best = best.max(r);
        } else {
            best = best.min(r);
        }
    };
    for (a, b) in &sec.segs {
        if (a.x.min(b.x) - z) > w || (z - a.x.max(b.x)) > w {
            continue;
        }
        // Extrémités : cercles de rayon w.
        for q in [a, b] {
            let dz = z - q.x;
            if dz.abs() <= w {
                let h = (w * w - dz * dz).sqrt();
                take(if from_outside { q.y + h } else { q.y - h });
            }
        }
        // Intérieur du segment : droite décalée de w.
        let (tz, tr) = (b.x - a.x, b.y - a.y);
        let len = (tz * tz + tr * tr).sqrt();
        if len < 1e-12 || tz.abs() < 1e-12 {
            continue;
        }
        let (nz, nr) = (-tr / len, tz / len);
        for sgn in [1.0, -1.0] {
            let (oz, or) = (a.x + sgn * w * nz, a.y + sgn * w * nr);
            let t = (z - oz) / tz;
            if (0.0..=1.0).contains(&t) {
                take(or + t * tr);
            }
        }
    }
    best
}

/// Three-wire measurement along the section: groove centres (axial) and the pitch
/// diameter E = M − W(1 + 1/sin(α/2)) + (P/2)·cot(α/2) (external; mirrored for
/// internal threads), M = 2ρ + W over the wires (ρ: wire centre radius).
fn three_wire(
    sec: &Section,
    p: f64,
    alpha_deg: f64,
    internal: bool,
    z_range: (f64, f64),
) -> Vec<(f64, f64)> {
    let half = (alpha_deg / 2.0).to_radians();
    let w = p / (2.0 * half.cos());
    let n = ((z_range.1 - z_range.0) / (p / 400.0)) as usize;
    let rho: Vec<(f64, f64)> = (0..=n)
        .map(|i| {
            let z = z_range.0 + i as f64 * (z_range.1 - z_range.0) / n as f64;
            (z, wire_centre(sec, z, w / 2.0, !internal))
        })
        .collect();
    let mut out = Vec::new();
    let span = 120; // ± 0.3 P
    for i in span..rho.len().saturating_sub(span) {
        let r = rho[i].1;
        let extremum = (i - span..=i + span).all(|j| {
            if internal {
                rho[j].1 <= r + 1e-12
            } else {
                rho[j].1 >= r - 1e-12
            }
        });
        if extremum
            && out
                .last()
                .is_none_or(|(z, _): &(f64, f64)| rho[i].0 - z > 0.5 * p)
        {
            let m = 2.0 * r + if internal { -w } else { w };
            let e = if internal {
                m + w * (1.0 + 1.0 / half.sin()) - p / 2.0 / half.tan()
            } else {
                m - w * (1.0 + 1.0 / half.sin()) + p / 2.0 / half.tan()
            };
            out.push((rho[i].0, e));
        }
    }
    out
}

/// Share of the flank length (pieces between 10° and 80° from the radial direction)
/// lying within 1° of the half angle.
fn flank_share(sec: &Section, half_deg: f64, z_range: (f64, f64)) -> f64 {
    let (mut good, mut all) = (0.0, 0.0);
    for (a, b) in &sec.segs {
        if a.x < z_range.0 || b.x > z_range.1 || b.x < z_range.0 || a.x > z_range.1 {
            continue;
        }
        let (dz, dr) = (b.x - a.x, b.y - a.y);
        let len = (dz * dz + dr * dr).sqrt();
        if len < 1e-4 {
            continue;
        }
        let ang = dz.abs().atan2(dr.abs()).to_degrees();
        if (10.0..80.0).contains(&ang) {
            all += len;
            if (ang - half_deg).abs() < 1.0 {
                good += len;
            }
        }
    }
    good / all.max(1e-12)
}

fn radius_range(sec: &Section, z_range: (f64, f64)) -> (f64, f64) {
    sec.segs
        .iter()
        .filter(|(a, b)| a.x.min(b.x) >= z_range.0 && a.x.max(b.x) <= z_range.1)
        .fold((f64::INFINITY, 0.0), |(lo, hi), (a, b)| {
            (lo.min(a.y).min(b.y), hi.max(a.y).max(b.y))
        })
}

/// Pitches between consecutive groove centres.
fn pitches(e: &[(f64, f64)]) -> Vec<f64> {
    e.windows(2).map(|w| w[1].0 - w[0].0).collect()
}

/// Least squares line through (z, E): (E at z = 0, slope).
fn fit(e: &[(f64, f64)]) -> (f64, f64) {
    let n = e.len() as f64;
    let mz = e.iter().map(|p| p.0).sum::<f64>() / n;
    let me = e.iter().map(|p| p.1).sum::<f64>() / n;
    let sxx: f64 = e.iter().map(|p| (p.0 - mz).powi(2)).sum();
    let sxy: f64 = e.iter().map(|p| (p.0 - mz) * (p.1 - me)).sum();
    let k = sxy / sxx;
    (me - k * mz, k)
}

/// Virtual gauges of a parallel thread on the measured pitch diameters: GO accepts
/// when every E is on the maximum material side of the max-material limit, NO-GO
/// rejects when one passes the least material limit.
fn gauges(e: &[(f64, f64)], d2: (f64, f64), internal: bool, tol: f64) -> (bool, bool) {
    let go = e.iter().all(|(_, x)| {
        if internal {
            *x >= d2.0 - tol
        } else {
            *x <= d2.1 + tol
        }
    });
    let nogo_enters = e.iter().any(|(_, x)| {
        if internal {
            *x > d2.1 + tol
        } else {
            *x < d2.0 - tol
        }
    });
    (go, !nogo_enters)
}

fn limits(s: &Session, name: &str, which: &str) -> (f64, f64) {
    let t = &json_out(s, name, "threads")[0];
    let l = &t["limits"][which];
    (
        l["min"].as_f64().expect("min"),
        l["max"].as_f64().unwrap_or(f64::INFINITY),
    )
}

const TOL: f64 = 0.03;

// ----------------------------------------------------------------------- tests

#[test]
fn cosmetic_thread_records_the_attribute_and_keeps_the_solid() {
    let mut s = session();
    let side = shaft(&mut s, 5.0, 20.0);
    let v0 = volume(&s, "Extrude1");
    let r = run(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "M10x1.5-6g", "extent": "length", "length": "12 mm"}),
    );
    assert_eq!(r["operation"], "thread");
    let t = &r["details"]["threads"][0];
    assert_eq!(t["designation"], "M10x1.5-6g");
    assert_eq!(t["kind"], "external");
    assert_eq!(t["representation"], "cosmetic");
    assert_eq!(t["length_mm"], 12.0);
    assert_eq!(t["faces"], json!([side]));
    assert_eq!(r["details"]["face_measure"]["diameter_mm"], 10.0);
    assert!((volume(&s, "Thread1") - v0).abs() < 1e-9);
    let c = run(&mut s, "design.check", json!({}));
    assert_eq!(c["ok"], true, "{c}");
    assert_eq!(c["threads"][0]["designation"], "M10x1.5-6g");
    // Diamètre qui ne convient pas : refusé avec les candidats.
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "M12"}),
    );
    // Création : refus formulé pour le dialogue (lot J3, FIL4-5), candidats gardés.
    assert!(e.is(codes::THREAD_SIZE_MISMATCH), "{e}");
    assert!(
        poncelet_core::designation_candidates(&e)
            .iter()
            .any(|c| c.starts_with("M10x1.5")),
        "{e:?}"
    );
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "1/2-14 NPT"}),
    );
    assert!(e.message.contains("1:16"), "{e}");
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "M10", "kind": "internal"}),
    );
    assert!(e.message.contains("external"), "{e}");
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": "Extrude1/end", "designation": "M10"}),
    );
    assert!(e.message.contains("planar"), "{e}");
}

#[test]
fn modelled_m10_mean_profile_passes_the_virtual_gauges() {
    // Arbre au diamètre extérieur moyen de 6g (9,85) : profil moyen.
    let mut s = session();
    let side = shaft(&mut s, 4.925, 20.0);
    let r = run(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "M10x1.5-6g", "extent": "length", "length": "12 mm",
               "runout": "1.5 mm", "chamfer": "0.8 mm", "representation": "modeled", "profile": "mean"}),
    );
    assert_eq!(r["details"]["threads"][0]["representation"], "modeled");
    let ids = topo_ids(&s, "Thread1");
    for part in ["flank[+]", "flank[-]", "crest", "root", "runout"] {
        assert!(ids.contains(&format!("Thread1/{part}")), "{part}: {ids:?}");
    }
    assert_eq!(run(&mut s, "design.check", json!({}))["ok"], true);
    let p = 1.5;
    let sec = section(&s, "Thread1", 0.3);
    let zr = (1.5, 9.5);
    assert!(flank_share(&sec, 30.0, zr) > 0.8);
    let e = three_wire(&sec, p, 60.0, false, zr);
    assert!(e.len() >= 4, "{e:?}");
    for d in pitches(&e) {
        assert!((d - p).abs() < 0.01, "pitch {d}");
    }
    let d2 = limits(&s, "Thread1", "pitch");
    let mid = 0.5 * (d2.0 + d2.1);
    for (_, x) in &e {
        assert!((x - mid).abs() < TOL, "E {x} vs {mid}");
    }
    assert_eq!(gauges(&e, d2, false, 0.01), (true, true));
    let (lo, hi) = radius_range(&sec, zr);
    assert!((hi - 4.925).abs() < 0.01, "major {hi}");
    // Fond plat du profil de base au diamètre d1 = d − 1,082532·P.
    assert!(
        (2.0 * lo - (10.0 - 1.082_532 * p)).abs() < 0.03,
        "root {lo}"
    );
    // Profil de base sur un arbre Ø10 : la bague ENTRE refuse (es de 6g).
    let mut s = session();
    let side = shaft(&mut s, 5.0, 20.0);
    run(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "M10x1.5-6g", "extent": "length", "length": "12 mm",
               "representation": "modeled"}),
    );
    let sec = section(&s, "Thread1", 1.1);
    let e = three_wire(&sec, p, 60.0, false, zr);
    for (_, x) in &e {
        assert!((x - 9.026).abs() < TOL, "E {x}");
    }
    let (go, _) = gauges(&e, limits(&s, "Thread1", "pitch"), false, 0.01);
    assert!(!go);
}

#[test]
fn modelled_internal_m10_in_a_tap_drill_hole() {
    let mut s = session();
    let wall = holed_block(&mut s, 8.5);
    run(
        &mut s,
        "design.thread",
        json!({"face": wall, "designation": "M10-6H", "representation": "modeled", "profile": "mean"}),
    );
    assert_eq!(run(&mut s, "design.check", json!({}))["ok"], true);
    let p = 1.5;
    let sec = section(&s, "Thread1", 0.7);
    let zr = (2.0, 18.0);
    let (lo, _) = radius_range(&sec, zr);
    assert!((lo - 4.25).abs() < 0.01, "minor {lo}");
    assert!(flank_share(&sec, 30.0, zr) > 0.8);
    let e = three_wire(&sec, p, 60.0, true, zr);
    assert!(e.len() >= 8, "{e:?}");
    for d in pitches(&e) {
        assert!((d - p).abs() < 0.01, "pitch {d}");
    }
    let d2 = limits(&s, "Thread1", "pitch");
    let mid = 0.5 * (d2.0 + d2.1);
    for (_, x) in &e {
        assert!((x - mid).abs() < TOL, "E {x} vs {mid}");
    }
    assert_eq!(gauges(&e, d2, true, 0.01), (true, true));
    // Taraudage dans un trou trop large : refusé.
    let mut s = session();
    let wall = holed_block(&mut s, 10.0);
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": wall, "designation": "M8"}),
    );
    assert!(e.is(codes::THREAD_SIZE_MISMATCH), "{e}");
    assert_eq!(e.param_str("kind"), Some("face"));
}

#[test]
fn modelled_unc_quarter_20_basic_profile() {
    let mut s = session();
    let side = shaft(&mut s, 3.175, 15.0);
    let r = run(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "1/4-20 UNC-2A", "extent": "length", "length": "10 mm",
               "representation": "modeled"}),
    );
    assert_eq!(r["details"]["threads"][0]["designation"], "1/4-20 UNC-2A");
    let p = 25.4 / 20.0;
    let sec = section(&s, "Thread1", 2.0);
    let zr = (1.0, 8.5);
    assert!(flank_share(&sec, 30.0, zr) > 0.8);
    let e = three_wire(&sec, p, 60.0, false, zr);
    assert!(e.len() >= 4, "{e:?}");
    for d in pitches(&e) {
        assert!((d - p).abs() < 0.01, "pitch {d}");
    }
    let d2 = 6.35 - 0.649_519 * p;
    for (_, x) in &e {
        assert!((x - d2).abs() < TOL, "E {x} vs {d2}");
    }
}

#[test]
fn modelled_g_half_a_whitworth_profile() {
    let mut s = session();
    let side = shaft(&mut s, 20.955 / 2.0, 20.0);
    run(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "G 1/2 A", "extent": "length", "length": "14 mm",
               "representation": "modeled"}),
    );
    let p = 25.4 / 14.0;
    let sec = section(&s, "Thread1", 0.0);
    let zr = (2.0, 12.0);
    assert!(flank_share(&sec, 27.5, zr) > 0.5);
    let e = three_wire(&sec, p, 55.0, false, zr);
    assert!(e.len() >= 4, "{e:?}");
    for d in pitches(&e) {
        assert!((d - p).abs() < 0.01, "pitch {d}");
    }
    let d2 = 20.955 - 0.640_327 * p;
    for (_, x) in &e {
        assert!((x - d2).abs() < TOL, "E {x} vs {d2}");
    }
    // Sommets arrondis tronqués de 0,03·P sous d/2 (modélisation), dans la
    // tolérance du diamètre extérieur de la classe A.
    let (_, hi) = radius_range(&sec, zr);
    assert!((hi - (20.955 / 2.0 - 0.03 * p)).abs() < 0.01, "{hi}");
    let major = limits(&s, "Thread1", "major");
    assert!(2.0 * hi >= major.0 && 2.0 * hi <= major.1, "{hi} {major:?}");
}

#[test]
fn r_half_on_a_cylinder_has_its_gauge_plane_in_place() {
    let mut s = session();
    let side = shaft(&mut s, 10.75, 25.0);
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "R 1/2"}),
    );
    assert!(e.message.contains("create_taper"), "{e}");
    let r = run(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "R 1/2", "create_taper": true, "extent": "taper_useful",
               "representation": "modeled"}),
    );
    let g = &r["details"]["gauge_plane"];
    assert!(
        g["standoff_turns"].as_f64().expect("turns").abs() < 1e-9,
        "{g}"
    );
    assert_eq!(g["gauge_diameter_mm"], 20.955);
    let gt = g["distance_from_start_mm"].as_f64().expect("gauge");
    let p = 25.4 / 14.0;
    let sec = section(&s, "Thread1", 0.4);
    let useful = r["details"]["threads"][0]["length_mm"]
        .as_f64()
        .expect("length");
    let e = three_wire(&sec, p, 55.0, false, (1.0, useful - 1.0));
    assert!(e.len() >= 5, "{e:?}");
    let (e0, k) = fit(&e);
    assert!((k - 1.0 / 16.0).abs() < 0.004, "taper {k}");
    // Écart au plan de jauge en tours : (E mesuré − E de jauge) / (conicité · P).
    let e_gauge = 20.955 - 0.640_327 * p;
    let measured = e0 + k * gt;
    let turns = (measured - e_gauge) / (1.0 / 16.0) / p;
    assert!(
        turns.abs() < 0.25,
        "stand-off {turns} turns ({measured} vs {e_gauge})"
    );
    // Appariement : R dans Rc ou Rp, pas dans G.
    let c = run(
        &mut s,
        "design.thread.check",
        json!({"pair": ["Thread1", "G 1/2"]}),
    );
    // R dans G : se visse, mais pas d'étanchéité sur le filet (doc 16 §1).
    assert_eq!(c["pairing"]["verdict"], "warning", "{c}");
    assert_eq!(c["pairing"]["pressure_tight"], false);
    let c = run(
        &mut s,
        "design.thread.check",
        json!({"pair": ["Thread1", "1/2-14 NPT"]}),
    );
    assert_eq!(c["pairing"]["verdict"], "error", "{c}");
    assert_eq!(c["ok"], false);
    let c = run(
        &mut s,
        "design.thread.check",
        json!({"pair": ["Thread1", "Rc 1/2"]}),
    );
    assert_eq!(c["pairing"]["verdict"], "ok", "{c}");
    assert_eq!(c["pairing"]["pressure_tight"], true);
}

#[test]
fn npt_half_follows_e0_and_the_taper() {
    let mut s = session();
    let side = shaft(&mut s, 11.0, 25.0);
    let r = run(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "1/2-14 NPT", "create_taper": true, "extent": "taper_useful",
               "representation": "modeled"}),
    );
    let t = &r["details"]["threads"][0];
    assert_eq!(t["designation"], "1/2-14 NPT");
    let l2 = (0.8 * 0.840 + 6.8) / 14.0 * 25.4;
    assert!(
        (t["length_mm"].as_f64().expect("l") - l2).abs() < 1e-3,
        "{t}"
    );
    let p = 25.4 / 14.0;
    let sec = section(&s, "Thread1", 1.7);
    assert!(flank_share(&sec, 30.0, (1.0, l2 - 1.0)) > 0.8);
    let e = three_wire(&sec, p, 60.0, false, (1.0, l2 - 1.0));
    assert!(e.len() >= 5, "{e:?}");
    for d in pitches(&e) {
        assert!((d - p).abs() < 0.02, "pitch {d}");
    }
    let (e0, k) = fit(&e);
    assert!((k - 1.0 / 16.0).abs() < 0.004, "taper {k}");
    let e0_npt = (0.840 - (0.05 * 0.840 + 1.1) / 14.0) * 25.4;
    assert!((e0 - e0_npt).abs() < 0.05, "E0 {e0} vs {e0_npt}");
}

#[test]
fn hand_and_starts_shift_the_grooves() {
    let groove = |hand: &str, starts: u32, phi: f64| {
        let mut s = session();
        let side = shaft(&mut s, 5.0, 20.0);
        run(
            &mut s,
            "design.thread",
            json!({"face": side, "designation": "M10", "hand": hand, "starts": starts,
                   "extent": "length", "length": "10 mm", "representation": "modeled"}),
        );
        let sec = section(&s, "Thread1", phi);
        three_wire(&sec, 1.5, 60.0, false, (1.0, 8.0))[0].0
    };
    let m = |x: f64| x.rem_euclid(1.5);
    let r = m(groove("right", 1, 0.5 * std::f64::consts::PI) - groove("right", 1, 0.0));
    let l = m(groove("left", 1, 0.5 * std::f64::consts::PI) - groove("left", 1, 0.0));
    assert!((r - 0.375).abs() < 0.02 || (r - 1.125).abs() < 0.02, "{r}");
    assert!((r + l - 1.5).abs() < 0.02, "right {r} left {l}");
    // Deux filets : un quart de tour décale d'un demi-pas (avance 3 mm).
    let two = m(groove("right", 2, 0.5 * std::f64::consts::PI) - groove("right", 2, 0.0));
    assert!((two - 0.75).abs() < 0.02, "{two}");
}

#[test]
fn thread_report_and_sizes() {
    let mut s = session();
    let r = run(&mut s, "design.thread.report", json!({}));
    assert_eq!(r["ok"], true, "{r}");
    let fams = r["families"].as_array().expect("families");
    assert_eq!(fams.len(), 10);
    for f in fams {
        assert_eq!(f["ai_assisted"], true);
        assert!(f["sources"].as_array().expect("sources").len() >= 2, "{f}");
    }
    let z = run(&mut s, "design.thread.sizes", json!({"family": "npt"}));
    let rows = z[0]["rows"].as_array().expect("rows");
    assert!(rows.iter().any(|r| r["designation"] == "1/2-14 NPT"), "{z}");
    let z = run(&mut s, "design.thread.sizes", json!({"family": "PT"}));
    assert_eq!(z[0]["family"], "r");
    // Taraudage NPT alésé conique au perçage.
    holed_block(&mut s, 3.0);
    let h = run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[8, 8]], "hole_type": "tapped", "size": "1/2-14 NPT",
               "depth": "18 mm", "drill_practice": "taper_ream"}),
    );
    let t = &h["details"]["threads"][0];
    assert_eq!(t["designation"], "1/2-14 NPT");
    assert!(
        t["drill_practice"]
            .as_str()
            .expect("practice")
            .contains("1:16"),
        "{t}"
    );
    let c = run(&mut s, "design.thread.check", json!({}));
    assert!(
        c["threads"]
            .as_array()
            .expect("threads")
            .iter()
            .any(|t| t["feature"] == "Hole2"),
        "{c}"
    );
}

#[test]
fn modelled_internal_pipe_threads_rp_and_rc() {
    let p = 25.4 / 14.0;
    let e_basic = 20.955 - 0.640_327 * p;
    // Rp 1/2 (cylindrique) dans un trou à l'avant-trou usuel.
    let mut s = session();
    let drill = 19.1;
    let wall = holed_block(&mut s, drill);
    run(
        &mut s,
        "design.thread",
        json!({"face": wall, "designation": "Rp 1/2", "representation": "modeled"}),
    );
    let sec = section(&s, "Thread1", 0.2);
    let zr = (2.0, 18.0);
    assert!(flank_share(&sec, 27.5, zr) > 0.5);
    let e = three_wire(&sec, p, 55.0, true, zr);
    assert!(e.len() >= 6, "{e:?}");
    for (_, x) in &e {
        assert!((x - e_basic).abs() < TOL, "E {x} vs {e_basic}");
    }
    // Rc 1/2 (conique) : cône 1:16 créé dans un trou plus petit, qui se resserre
    // depuis l'entrée ; plan de jauge à l'entrée.
    let mut s = session();
    let wall = holed_block(&mut s, 17.0);
    let r = run(
        &mut s,
        "design.thread",
        json!({"face": wall, "designation": "Rc 1/2", "create_taper": true, "extent": "length",
               "length": "13 mm", "representation": "modeled"}),
    );
    let g = &r["details"]["gauge_plane"];
    assert_eq!(g["distance_from_start_mm"], 0.0, "{g}");
    let sec = section(&s, "Thread1", 0.9);
    let e = three_wire(&sec, p, 55.0, true, (1.0, 12.0));
    assert!(e.len() >= 4, "{e:?}");
    let (e0, k) = fit(&e);
    assert!((k + 1.0 / 16.0).abs() < 0.004, "taper {k}");
    let turns = (e0 - e_basic) / (1.0 / 16.0) / p;
    assert!(turns.abs() < 0.25, "stand-off {turns} turns");
    assert_eq!(run(&mut s, "design.check", json!({}))["ok"], true);
}

/// Robustness of the modelled representation over a spread of sizes of every family
/// (external on a shaft at the major diameter, internal in a hole at the tap drill).
#[test]
fn modelled_threads_over_every_family() {
    let mut fails = Vec::new();
    let mut total = 0;
    let mut s0 = session();
    let all = run(&mut s0, "design.thread.sizes", json!({}));
    for fam in all.as_array().expect("families") {
        let rows = fam["rows"].as_array().expect("rows");
        let picks: Vec<&J> = rows
            .iter()
            .filter(|r| {
                let d = r["major_mm"].as_f64().unwrap_or(0.0);
                (3.0..=40.0).contains(&d)
            })
            .collect();
        let n = picks.len();
        for k in [0, n / 3, 2 * n / 3, n.saturating_sub(1)] {
            let Some(row) = picks.get(k) else { continue };
            let major = row["major_mm"].as_f64().expect("major");
            // Pas de foret pour un filetage mâle seul (R) : `tap_drill_mm` absent.
            let drill = row["tap_drill_mm"].as_f64().unwrap_or_default();
            let size = row["size"].as_str().expect("size");
            let family = fam["family"].as_str().expect("family");
            let tapered = matches!(family, "r" | "rc" | "rp" | "npt");
            let pitch = row["pitch_mm"].as_f64().expect("pitch");
            let tpi = row["tpi"].as_f64();
            for internal in [false, true] {
                let fam_used = match (family, internal) {
                    ("r", true) => continue, // couvert par la famille rc
                    ("rc" | "rp", false) => continue,
                    (f, _) => f,
                };
                let mut s = session();
                let face = if internal {
                    holed_block_size(&mut s, drill, major)
                } else {
                    shaft(
                        &mut s,
                        if tapered {
                            0.5 * major + 0.3
                        } else {
                            0.5 * major
                        },
                        30.0,
                    )
                };
                let mut q = json!({"face": face, "standard": fam_used, "size": size,
                                   "representation": "modeled", "extent": "length", "length": "12 mm"});
                if tapered && fam_used != "rp" {
                    q["create_taper"] = json!(true);
                }
                if let Some(t) = tpi {
                    q["tpi"] = json!(t);
                } else {
                    q["pitch"] = json!(pitch);
                }
                total += 1;
                if let Err(e) = exec(&mut s, "design.thread", q.clone()) {
                    fails.push(format!("{fam_used} {size} internal={internal}: {e}"));
                }
            }
        }
    }
    eprintln!("{} / {total} failed", fails.len());
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

/// Block wide enough for a hole of diameter `d` (thread major `major`).
fn holed_block_size(s: &mut Session, d: f64, major: f64) -> String {
    let w = (major + 12.0).ceil();
    run(s, "sketch.create", json!({"name": "B"}));
    run(
        s,
        "sketch.rectangle",
        json!({"sketch": "B", "corner": [0, 0], "width": format!("{w} mm"), "height": format!("{w} mm")}),
    );
    run(
        s,
        "design.extrude",
        json!({"profile": "B", "distance": "20 mm"}),
    );
    run(
        s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[w / 2.0, w / 2.0]], "diameter": d, "extent": "through_all"}),
    );
    topo_ids(s, "Hole1")
        .into_iter()
        .find(|t| t.starts_with("Hole1/rev"))
        .expect("hole wall")
}

#[test]
fn a_hole_that_no_longer_fits_needs_repair() {
    let mut s = session();
    run(
        &mut s,
        "core.parameter.set",
        json!({"name": "dh", "value": "8.5 mm", "unit": "mm"}),
    );
    run(&mut s, "sketch.create", json!({"name": "B"}));
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "B", "corner": [0, 0], "width": "40 mm", "height": "40 mm"}),
    );
    run(
        &mut s,
        "design.extrude",
        json!({"profile": "B", "distance": "20 mm"}),
    );
    run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[20, 20]], "diameter": "dh", "extent": "through_all"}),
    );
    let wall = topo_ids(&s, "Hole1")
        .into_iter()
        .find(|t| t.starts_with("Hole1/rev"))
        .expect("wall");
    run(
        &mut s,
        "design.thread",
        json!({"face": wall, "designation": "M10"}),
    );
    let res = exec(
        &mut s,
        "core.parameter.set",
        json!({"name": "dh", "value": "10.2 mm", "unit": "mm"}),
    )
    .expect("set");
    let err = res
        .errors
        .iter()
        .find(|(o, _)| o == "Thread1")
        .map(|(_, m)| m.clone())
        .expect("thread in error");
    assert!(
        err.is(codes::NEEDS_REPAIR) && err.message.contains("M12x1.75"),
        "{err}"
    );
    let c = exec(&mut s, "design.check", json!({}))
        .expect("check")
        .result;
    assert_eq!(c["ok"], false);
    let t = c["threads"]
        .as_array()
        .expect("threads")
        .iter()
        .find(|t| t["feature"] == "Thread1")
        .expect("thread");
    assert_eq!(t["issues"][0]["code"], "needs_repair");
    // Liste de réparation (API publique) : désignations candidates, la meilleure d'abord.
    let list = poncelet_core::repair_list(&mut s, Some("Thread1")).expect("repair list");
    assert_eq!(list.needs_repair, 1);
    let cands = &list.features[0].designations;
    assert_eq!(
        cands.first().map(String::as_str),
        Some("M12x1.75"),
        "{cands:?}"
    );
    assert_eq!(
        poncelet_core::designation_candidates(&err),
        *cands,
        "same reader as the message"
    );
    let all = exec(&mut s, "design.repair.list", json!({}))
        .expect("repair list")
        .result;
    let entry = all["features"]
        .as_array()
        .and_then(|l| l.iter().find(|f| f["feature"] == "Thread1"))
        .expect("thread entry");
    assert_eq!(entry["designations"][0], "M12x1.75", "{all}");
    // Réparé en changeant la désignation (correction rapide).
    run(
        &mut s,
        "core.property.set",
        json!({"object": "Thread1", "key": "designation", "value": cands[0]}),
    );
    assert_eq!(run(&mut s, "design.check", json!({}))["ok"], true);
    assert_eq!(
        json_out(&s, "Thread1", "threads")[0]["designation"],
        "M12x1.75-6H"
    );
}

/// Doc 17, E-60: an ISO 7 gas tapping is Rp by default, Rc when asked (or when the
/// designation says taper on both sides); help sentence and default in the sizes.
#[test]
fn iso7_gas_tapping_defaults_to_rp() {
    let mut s = session();
    let z = run(&mut s, "design.thread.sizes", json!({"family": "r"}));
    assert_eq!(z[0]["internal_default"], "rp", "{z}");
    let help = z[0]["help"].as_str().expect("help");
    assert!(help.contains("Rp") && help.contains("EN 10226-1") && help.contains("NPT"));
    let z = run(
        &mut s,
        "design.thread.sizes",
        json!({"family": "metric-coarse"}),
    );
    assert!(z[0].get("help").is_none(), "{z}");

    // Tapped holes: `R 1/2` → Rp 1/2 (with a note), `R2 1/2` → Rc 1/2, `Rc 1/2` stays.
    holed_block(&mut s, 3.0);
    let h = run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[8, 8]], "hole_type": "tapped", "size": "R 1/2", "depth": "15 mm"}),
    );
    assert_eq!(h["details"]["threads"][0]["designation"], "Rp 1/2", "{h}");
    let note = h["details"]["note"].as_str().expect("note");
    assert!(note.contains("Rp 1/2") && note.contains("Rc"), "{note}");
    let h = run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[32, 8]], "hole_type": "tapped", "size": "R2 1/2", "depth": "15 mm"}),
    );
    assert_eq!(h["details"]["threads"][0]["designation"], "Rc 1/2", "{h}");
    let h = run(
        &mut s,
        "design.hole",
        json!({"face": "Extrude1/end", "positions": [[8, 32]], "hole_type": "tapped", "size": "Rc 1/2", "depth": "15 mm"}),
    );
    assert_eq!(h["details"]["threads"][0]["designation"], "Rc 1/2", "{h}");
    assert!(h["details"].get("note").is_none(), "{h}");
    // Checks and pairings agree: an R plug goes into both tappings.
    for tap in ["Hole2", "Hole3", "Hole4", "R 1/2"] {
        let c = run(
            &mut s,
            "design.thread.check",
            json!({"pair": ["R 1/2", tap]}),
        );
        assert_eq!(c["pairing"]["verdict"], "ok", "{tap}: {c}");
    }

    // Internal design.thread given as `R 1/2`: an Rp thread.
    let mut s = session();
    let wall = holed_block(&mut s, 19.1);
    let r = run(
        &mut s,
        "design.thread",
        json!({"face": wall, "designation": "R 1/2"}),
    );
    assert_eq!(r["details"]["threads"][0]["designation"], "Rp 1/2", "{r}");
    assert!(r["details"]["note"].as_str().is_some(), "{r}");
}

// ------------------------------------------------ lot 10 : choix, mise aux cotes, libre

/// `design.thread.suggest` on a face: the first candidate.
fn suggestion(s: &mut Session, face: &str) -> J {
    let r = run(s, "design.thread.suggest", json!({ "face": face }));
    r["suggestions"][0].clone()
}

#[test]
fn suggest_proposes_the_closest_size_with_its_sizing() {
    // Arbre Ø10 : M10 tel quel ; Ø9,8 : dans la tolérance 6g.
    let mut s = session();
    let side = shaft(&mut s, 5.0, 20.0);
    let c = suggestion(&mut s, &side);
    assert_eq!(c["designation"], "M10x1.5");
    assert_eq!(c["fits"], true);
    assert!(c.get("sizing").is_none(), "{c}");
    let mut s = session();
    let side = shaft(&mut s, 4.9, 20.0);
    let c = suggestion(&mut s, &side);
    assert_eq!(c["designation"], "M10x1.5");
    assert_eq!(c["fits"], true);
    assert!(
        (c["deviation_mm"].as_f64().expect("dev") + 0.2).abs() < 1e-3,
        "{c}"
    );
    // Ø11 : M10 proposé, la face sera ramenée à Ø10.
    let mut s = session();
    let side = shaft(&mut s, 5.5, 20.0);
    let n = s.doc.len();
    let r = run(&mut s, "design.thread.suggest", json!({ "face": side }));
    assert!((r["face"]["diameter_mm"].as_f64().expect("d") - 11.0).abs() < 1e-3);
    assert_eq!(r["face"]["internal"], false);
    let c = &r["suggestions"][0];
    assert_eq!(c["designation"], "M10x1.5");
    assert_eq!(c["fits"], false);
    assert_eq!(c["sizing"]["action"], "remove");
    assert_eq!(c["sizing"]["to_diameter_mm"], 10.0);
    assert_eq!(r["suggestions"][1]["designation"], "M12x1.75");
    assert_eq!(r["suggestions"][1]["sizing"]["action"], "add");
    // Lecture seule : rien n'est créé.
    assert_eq!(s.doc.len(), n);
    // Trou Ø8,5 : avant-trou du M10.
    let mut s = session();
    let wall = holed_block(&mut s, 8.5);
    let c = suggestion(&mut s, &wall);
    assert_eq!(c["designation"], "M10x1.5");
    assert_eq!(c["fits"], true);
    // Famille demandée.
    let mut s = session();
    let side = shaft(&mut s, 3.175, 20.0);
    let r = run(
        &mut s,
        "design.thread.suggest",
        json!({ "face": side, "family": "unc" }),
    );
    assert_eq!(r["suggestions"][0]["designation"], "1/4-20 UNC");
}

fn sizing_volume(s: &Session, name: &str) -> f64 {
    json_out(s, name, "face_sizing")["volume_mm3"]
        .as_f64()
        .expect("volume_mm3")
}

#[test]
fn sizing_turns_down_builds_up_bores_and_fills() {
    use std::f64::consts::PI;
    let close = |a: f64, b: f64, what: &str| {
        assert!((a - b).abs() <= 0.03 * b.abs() + 1.0, "{what}: {a} vs {b}");
    };
    // Arbre Ø11 → M10 : enlèvement sur toute la face.
    let mut s = session();
    let side = shaft(&mut s, 5.5, 20.0);
    let v0 = volume(&s, "Extrude1");
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "M10"}),
    );
    assert!(e.message.contains("`sizing`"), "{e}");
    let r = run(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "M10", "sizing": true}),
    );
    let z = &r["details"]["face_sizing"];
    assert_eq!(z["action"], "remove");
    assert!((z["from_diameter_mm"].as_f64().expect("from") - 11.0).abs() < 1e-3);
    assert_eq!(z["to_diameter_mm"], 10.0);
    let removed = PI * (5.5 * 5.5 - 25.0) * 20.0;
    close(v0 - volume(&s, "Thread1"), removed, "remove");
    close(-sizing_volume(&s, "Thread1"), removed, "remove (summary)");
    assert_eq!(r["details"]["face_measure"]["diameter_mm"], 10.0);
    let face = z["face"].as_str().expect("face").to_string();
    assert!(face.starts_with("Thread1/rev[90:"), "{face}");
    assert_eq!(r["details"]["threads"][0]["faces"], json!([face]));
    assert!(
        topo_ids(&s, "Thread1").contains(&face),
        "{:?}",
        topo_ids(&s, "Thread1")
    );
    let c = run(&mut s, "design.check", json!({}));
    assert_eq!(c["ok"], true, "{c}");

    // Arbre Ø9 → M10 sur 12 mm : ajout de matière.
    let mut s = session();
    let side = shaft(&mut s, 4.5, 20.0);
    let v0 = volume(&s, "Extrude1");
    run(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "M10", "sizing": true, "extent": "length", "length": "12 mm"}),
    );
    assert_eq!(json_out(&s, "Thread1", "face_sizing")["action"], "add");
    let added = PI * (25.0 - 4.5 * 4.5) * 12.0;
    close(volume(&s, "Thread1") - v0, added, "add");
    close(sizing_volume(&s, "Thread1"), added, "add (summary)");

    // Trou Ø8 → M10 : alésage à l'avant-trou Ø8,5.
    let mut s = session();
    let wall = holed_block(&mut s, 8.0);
    let v0 = volume(&s, "Hole1");
    run(
        &mut s,
        "design.thread",
        json!({"face": wall, "designation": "M10", "sizing": true}),
    );
    assert_eq!(json_out(&s, "Thread1", "face_sizing")["action"], "bore");
    close(
        v0 - volume(&s, "Thread1"),
        PI * (4.25 * 4.25 - 16.0) * 20.0,
        "bore",
    );

    // Trou Ø9,5 → M10 : rebouchage puis perçage à Ø8,5, modélisé.
    let mut s = session();
    let wall = holed_block(&mut s, 9.5);
    let v0 = volume(&s, "Hole1");
    run(
        &mut s,
        "design.thread",
        json!({"face": wall, "designation": "M10", "sizing": true, "representation": "modeled"}),
    );
    assert_eq!(json_out(&s, "Thread1", "face_sizing")["action"], "fill");
    let filled = PI * (4.75 * 4.75 - 4.25 * 4.25) * 20.0;
    // Le filet modélisé retire une partie de la matière ajoutée.
    let dv = volume(&s, "Thread1") - v0;
    assert!(dv > 0.2 * filled && dv < filled, "fill: {dv} vs {filled}");
    assert!(topo_ids(&s, "Thread1").iter().any(|t| t == "Thread1/crest"));

    // Paroi trop mince : refus clair.
    let mut s = session();
    let wall = holed_block(&mut s, 8.0);
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": wall, "designation": "M48", "sizing": true}),
    );
    assert!(e.message.contains("wall"), "{e}");
}

#[test]
fn modelled_thread_on_a_sized_shaft() {
    let mut s = session();
    let side = shaft(&mut s, 5.5, 20.0);
    run(
        &mut s,
        "design.thread",
        json!({"face": side, "designation": "M10", "sizing": true, "representation": "modeled",
               "extent": "length", "length": "12 mm"}),
    );
    let ids = topo_ids(&s, "Thread1");
    for part in ["flank[+]", "flank[-]", "crest", "root"] {
        assert!(ids.contains(&format!("Thread1/{part}")), "{part}: {ids:?}");
    }
    // Sommet du filet au nominal (Ø10) : section axiale.
    let sec = section(&s, "Thread1", 0.3);
    let (_, rmax) = radius_range(&sec, (2.0, 10.0));
    assert!((rmax - 5.0).abs() < 0.05, "crest radius {rmax}");
}

#[test]
fn custom_threads_from_free_properties() {
    // Ø10 × 1,1 à 60°, cosmétique, parti de M10.
    let mut s = session();
    let side = shaft(&mut s, 5.0, 20.0);
    let r = run(
        &mut s,
        "design.thread",
        json!({"face": side, "standard": "custom", "major_diameter": 10, "pitch": 1.1, "base": "M10x1.5"}),
    );
    let t = &r["details"]["threads"][0];
    assert_eq!(t["family"], "custom");
    assert_eq!(t["designation"], "Ø10x1.1");
    assert_eq!(t["pitch_mm"], 1.1);
    assert_eq!(t["form"]["angle_deg"], 60.0);
    assert!(t.get("table_ref").is_none());
    assert_eq!(t["custom"]["base"], "M10x1.5");
    let c = run(&mut s, "design.thread.check", json!({}));
    assert_eq!(c["ok"], true, "{c}");
    let issues = c["threads"][0]["issues"].as_array().expect("issues");
    assert!(issues.iter().any(|i| i["code"] == "custom"), "{issues:?}");
    // Modélisé à 60° et à 55° (expressions et paramètres acceptés).
    for (angle, pitch) in [(json!(60), json!("1.1 mm")), (json!("55 deg"), json!("=p"))] {
        let mut s = session();
        run(
            &mut s,
            "core.parameter.set",
            json!({"name": "p", "value": "1.25 mm", "unit": "mm"}),
        );
        let side = shaft(&mut s, 5.0, 20.0);
        let v0 = volume(&s, "Extrude1");
        let r = run(
            &mut s,
            "design.thread",
            json!({"face": side, "standard": "custom", "major_diameter": "10 mm", "pitch": pitch,
                   "flank_angle": angle, "representation": "modeled", "extent": "length", "length": "10 mm"}),
        );
        let t = &r["details"]["threads"][0];
        assert!(volume(&s, "Thread1") < v0 - 10.0, "{t}");
        let sec = section(&s, "Thread1", 0.0);
        let p = t["pitch_mm"].as_f64().expect("pitch");
        let a = t["form"]["angle_deg"].as_f64().expect("angle");
        let share = flank_share(&sec, 0.5 * a, (2.0, 8.0));
        assert!(share > 0.5, "angle {a}: flank share {share}");
        let (rmin, _) = radius_range(&sec, (2.0, 8.0));
        let depth = 0.625 * 0.5 * p / (0.5 * a).to_radians().tan();
        assert!(
            (5.0 - rmin - depth).abs() < 0.05,
            "depth {} vs {depth}",
            5.0 - rmin
        );
    }
    // Conique libre 1:10, cône créé sur le cylindre.
    let mut s = session();
    let side = shaft(&mut s, 6.0, 20.0);
    let v0 = volume(&s, "Extrude1");
    let r = run(
        &mut s,
        "design.thread",
        json!({"face": side, "standard": "custom", "major_diameter": 10, "pitch": 1.5,
               "taper": "1:10", "create_taper": true, "extent": "length", "length": "12 mm"}),
    );
    let t = &r["details"]["threads"][0];
    assert_eq!(t["designation"], "Ø10x1.5 1:10");
    assert!((t["taper"]["ratio"].as_f64().expect("ratio") - 0.1).abs() < 1e-12);
    assert!(volume(&s, "Thread1") < v0 - 1.0);
    // Validations.
    let mut s = session();
    let side = shaft(&mut s, 5.0, 20.0);
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": side, "standard": "custom", "major_diameter": 10}),
    );
    assert!(e.message.contains("pitch"), "{e}");
    let e = fails(
        &mut s,
        "design.thread",
        json!({"face": side, "standard": "custom", "major_diameter": 10, "pitch": 1.5, "depth": 2}),
    );
    assert!(e.message.contains("too large"), "{e}");
}

#[test]
fn custom_thread_attribute_round_trips() {
    use poncelet_core::threads::{CustomInput, Hand, Thread, ThreadKind, custom_spec};
    let spec = custom_spec(&CustomInput {
        major_mm: 10.0,
        pitch_mm: Some(1.1),
        flank_angle_deg: Some(55.0),
        ..CustomInput::default()
    })
    .expect("spec");
    let t = Thread::from_spec(&spec, ThreadKind::External, "", Hand::Right, 1).expect("thread");
    let j = serde_json::to_value(&t).expect("json");
    let back: Thread = serde_json::from_value(j).expect("read back");
    assert_eq!(back, t);
    assert_eq!(back.spec(), Some(spec));
    // Un attribut de table n'écrit pas `custom` : format inchangé.
    let old = Thread::from_spec(
        poncelet_core::threads::find_size("M10").expect("M10"),
        ThreadKind::External,
        "",
        Hand::Right,
        1,
    )
    .expect("M10");
    let j = serde_json::to_value(&old).expect("json");
    assert!(j.get("custom").is_none());
}
