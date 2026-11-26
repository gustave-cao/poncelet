//! Conformity tests of the thread tables (doc 16 §6.2): invariants over every row and
//! spot checks against published values (cited in `PROVENANCE.md`).

use super::check::{FaceMeasure, Severity, pair_families};
use super::*;

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn every_row_satisfies_the_invariants() {
    let v = super::invariants::all_violations();
    assert!(v.is_empty(), "{}", v.join("\n"));
    assert!(all_specs().len() > 200, "{}", all_specs().len());
}

#[test]
fn table_metadata_is_complete() {
    for f in FAMILIES {
        let t = f.table();
        assert!(t.ai_assisted && t.revision >= 1, "{f}");
        assert!(t.sources.len() >= 2, "{f}");
        for id in t.sources {
            assert!(source(id).is_some(), "{f}: {id}");
        }
        assert!(specs(*f).count() > 0, "{f}");
        // Statut de la table = le plus faible de ses lignes (une table peut servir
        // plusieurs familles : R / Rc / Rp, UNC / UNF, métrique gros et fin).
        let lowest = FAMILIES
            .iter()
            .filter(|g| g.table() == t)
            .flat_map(|g| specs(*g))
            .map(|s| s.status)
            .min()
            .expect("rows");
        assert_eq!(t.status, lowest, "{f}");
        assert_eq!(Family::parse(f.id()), Some(*f));
    }
    for s in SOURCES {
        assert!(s.url.starts_with("https://"), "{}", s.id);
        // Révision 1 des tables, puis vérification IA sourcée du 2026-11-18.
        assert!(
            ["2026-10-22", "2026-11-18"].contains(&s.consulted),
            "{}",
            s.id
        );
    }
}

#[test]
fn unified_numbered_sizes_follow_the_formula() {
    for f in [Family::Unc, Family::Unf, Family::Unef] {
        for s in specs(f) {
            if let Some(n) = s.size.strip_prefix('#') {
                let n: f64 = n.parse().expect("number");
                assert!(
                    close(s.major_mm, (0.060 + 0.013 * n) * 25.4, 1e-9),
                    "{}",
                    s.size
                );
            }
        }
    }
}

#[test]
fn iso_metric_limits_match_published_values() {
    let lim = |t: &str, internal: bool| {
        let d = parse_designation(t).expect(t);
        d.spec.limits(internal, &d.class).expect(t)
    };
    // M6 6g / 6H (ISO 965-2 via fasteners.eu, ASME B1.13M via Engineers Edge).
    let e = lim("M6-6g", false);
    let (ma, pi) = (e.major.expect("value"), e.pitch.expect("value"));
    assert_eq!(
        (ma.max, ma.min, pi.max, pi.min),
        (5.974, 5.794, 5.324, 5.212)
    );
    let i = lim("M6-6H", true);
    let (pi, mi) = (i.pitch.expect("value"), i.minor.expect("value"));
    assert_eq!((pi.min, pi.max, mi.min, mi.max), (5.35, 5.5, 4.917, 5.153));
    // M10x1.25 6g, M20x1.5 6g (d2 max 18.994 : coquille 18.944 chez fasteners.eu).
    let e = lim("M10x1.25-6g", false);
    assert_eq!(
        (e.major.expect("value").max, e.pitch.expect("value").max),
        (9.972, 9.16)
    );
    assert_eq!(e.pitch.expect("value").min, 9.042);
    assert_eq!(lim("M20x1.5-6g", false).pitch.expect("value").max, 18.994);
    // M1.2 : pas de 6H/6g dans ces tables.
    assert!(
        parse_designation("M1.2")
            .expect("M1.2")
            .spec
            .limits(true, "6H")
            .is_err()
    );
}

#[test]
fn unified_limits_match_published_values() {
    let get = |size: &str, tpi: f64, class: &str, k: &str| {
        // Toutes les lignes ci-dessous sont UNC.
        unified::limits_inch(Family::Unc, size, tpi, class)
            .expect("row")
            .into_iter()
            .find(|x| x.0 == k)
            .expect(k)
            .1
    };
    // 1/4-20 : American Fastener, Engineers Edge, Machining Doctor.
    assert_eq!(get("1/4", 20.0, "2A", "dmax"), 0.2489);
    assert_eq!(get("1/4", 20.0, "2A", "dmin"), 0.2408);
    assert_eq!(get("1/4", 20.0, "2A", "d2max"), 0.2164);
    assert_eq!(get("1/4", 20.0, "2A", "d2min"), 0.2127);
    assert_eq!(get("1/4", 20.0, "3A", "d2min"), 0.2147);
    assert_eq!(get("1/4", 20.0, "2B", "D1min"), 0.196);
    assert_eq!(get("1/4", 20.0, "2B", "D1max"), 0.207);
    assert_eq!(get("1/4", 20.0, "2B", "D2min"), 0.2175);
    assert_eq!(get("1/4", 20.0, "2B", "D2max"), 0.2224);
    assert_eq!(get("1/4", 20.0, "3B", "D2max"), 0.2211);
    // Valeurs publiées reprises contre la formule (deux sources).
    assert_eq!(get("5/8", 11.0, "2A", "es"), 0.0016);
    assert_eq!(get("#10", 24.0, "2B", "D1max"), 0.156);
    // Formule seule : à 0,0001 près des tables (1/2-13 2A, AF + EE).
    assert_eq!(get("1/2", 13.0, "2A", "dmax"), 0.4985);
    assert_eq!(get("1/2", 13.0, "2A", "d2min"), 0.4435);
}

/// UNEF : longueur d'engagement `LE = min(D ; 9P)` (vérification IA sourcée du
/// 2026-11-18, valeurs de Machinery's Handbook, pages 546 et 557).
#[test]
fn unef_limits_use_nine_pitches_of_engagement() {
    // (taille, filets au pouce, d min, d max, d2 min, d2 max, D2 min, D2 max) en pouce.
    let published: &[(&str, f64, [f64; 6])] = &[
        (
            "7/16",
            28.0,
            [0.4299, 0.4364, 0.4096, 0.4132, 0.4143, 0.4190],
        ),
        (
            "1/2",
            28.0,
            [0.4924, 0.4989, 0.4720, 0.4757, 0.4768, 0.4816],
        ),
        ("1", 20.0, [0.9905, 0.9986, 0.9616, 0.9661, 0.9675, 0.9734]),
        (
            "1-1/16",
            18.0,
            [1.0524, 1.0611, 1.0202, 1.0250, 1.0264, 1.0326],
        ),
        (
            "1-11/16",
            18.0,
            [1.6773, 1.6860, 1.6449, 1.6499, 1.6514, 1.6579],
        ),
    ];
    for (size, tpi, v) in published {
        let get = |class: &str, k: &str| {
            unified::limits_inch(Family::Unef, size, *tpi, class)
                .expect("row")
                .into_iter()
                .find(|x| x.0 == k)
                .expect(k)
                .1
        };
        let got = [
            get("2A", "dmin"),
            get("2A", "dmax"),
            get("2A", "d2min"),
            get("2A", "d2max"),
            get("2B", "D2min"),
            get("2B", "D2max"),
        ];
        for (g, e) in got.iter().zip(v) {
            assert!(close(*g, *e, 1e-4 + 1e-9), "{size}-{tpi}: {got:?} vs {v:?}");
        }
    }
    // Valeurs exactes des deux bouts de la série corrigée.
    let r = |size: &str, tpi: f64, class: &str, k: &str| {
        unified::limits_inch(Family::Unef, size, tpi, class)
            .expect("row")
            .into_iter()
            .find(|x| x.0 == k)
            .expect(k)
            .1
    };
    assert_eq!(r("7/16", 28.0, "2A", "d2min"), 0.4096);
    assert_eq!(r("7/16", 28.0, "2B", "D2max"), 0.419);
    assert_eq!(r("1-11/16", 18.0, "2A", "d2min"), 1.6449);
    assert_eq!(r("1-11/16", 18.0, "2B", "D2max"), 1.6579);
    // Petites tailles : 9P > D, les deux règles se confondent (#12-32, 1/4-32).
    assert_eq!(r("1/4", 32.0, "2B", "D2max"), 0.2338);
    assert_eq!(r("#12", 32.0, "2A", "d2min"), 0.1917);
    // UNC / UNF gardent LE = D (tables recoupées AF + EE) : 1-12 UNF, où 9P < D.
    let unf = |class: &str, k: &str| {
        unified::limits_inch(Family::Unf, "1", 12.0, class)
            .expect("row")
            .into_iter()
            .find(|x| x.0 == k)
            .expect(k)
            .1
    };
    let le_d = unified::formula_limits(1.0, 12.0, 1.0, "2A").expect("2A");
    assert_eq!(unf("2A", "d2min"), le_d[4].1);
    // Le diamètre intérieur ne dépend pas de LE.
    assert_eq!(r("7/16", 28.0, "2B", "D1min"), 0.399);
    assert_eq!(r("7/16", 28.0, "2B", "D1max"), 0.407);
    assert_eq!(Family::Unef.table().revision, 3);
}

/// ISO 7-1 (vérification IA sourcée du 2026-11-18, extrait public de la norme) : plan de
/// jauge du taraudage Rc à ±1¼ tour (±1½ de 2½ à 6), pas la tolérance du mâle ; aucun
/// foret proposé pour un R mâle ; 1/16 et Rp recoupés.
#[test]
fn iso7_female_gauge_plane_tolerance_and_male_without_drill() {
    let female = |size: &str| {
        let s = parse_designation(&format!("Rc {size}")).expect("Rc").spec;
        Thread::from_spec(s, ThreadKind::Internal, "", Hand::Right, 1)
            .expect("thread")
            .taper
            .expect("taper")
            .gauge_tolerance_mm
            .expect("tolerance")
    };
    assert_eq!(female("1/2"), 2.3);
    assert_eq!(female("1"), 2.9);
    assert_eq!(female("1/16"), 1.1);
    for s in specs(Family::Rc) {
        let t = s.taper.expect("taper");
        let turns = if s.major_mm > 60.0 { 1.5 } else { 1.25 };
        assert_eq!(
            t.internal_gauge_tolerance_mm,
            family::round_to(turns * s.pitch_mm, 1),
            "Rc {}",
            s.size
        );
    }
    // Le contrôle de face d'un taraudage Rc prend la tolérance du plan de jauge femelle.
    let rc = parse_designation("Rc 1/2").expect("Rc").spec;
    let t = rc.taper.expect("taper");
    let (lo, hi) = super::check::accepted_diameters(rc, true, "")[0];
    assert!(close(
        hi - t.gauge_major_mm,
        (t.gauge_length_mm + 2.3) * t.ratio,
        1e-9
    ));
    assert!(lo < t.gauge_major_mm);
    // R mâle : pas de foret dans design.thread.sizes ; Rc et Rp en gardent un.
    let sizes = crate::thread_ops::thread_sizes(None).expect("sizes");
    let fam = |id: &str| sizes.iter().find(|f| f.family == id).expect(id);
    assert!(fam("r").rows.iter().all(|r| r.tap_drill_mm.is_none()));
    assert!(fam("rc").rows.iter().all(|r| r.tap_drill_mm.is_some()));
    assert!(fam("rp").rows.iter().all(|r| r.tap_drill_mm.is_some()));
    // 1/16 et Rp : recoupés avec l'extrait d'ISO 7-1 (puis relus, 2026-11-26).
    for f in [Family::R, Family::Rc, Family::Rp] {
        for s in specs(f) {
            assert!(s.status >= Status::CrossChecked, "{f} {}", s.size);
        }
    }
    assert!(
        parse_designation("Rp 1/16")
            .expect("Rp")
            .spec
            .sources
            .contains(&"iso7-1")
    );
    assert_eq!(Family::R.table().revision, 3);
}

/// Relecture humaine du 2026-11-26 : exactement les lignes de la fiche de vérification
/// passent au statut `revu`, les autres gardent le leur.
#[test]
fn reviewed_rows_are_those_of_the_verification_sheet() {
    let names: Vec<String> = all_specs().iter().map(|s| s.row_name()).collect();
    for r in REVIEWED_ROWS {
        assert!(names.iter().any(|n| n == r), "unknown reviewed row {r}");
    }
    let mut unique = REVIEWED_ROWS.to_vec();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), REVIEWED_ROWS.len());
    for s in all_specs() {
        assert_eq!(
            s.status == Status::Reviewed,
            reviewed(&s.row_name()),
            "{}",
            s.row_name()
        );
    }
    // UNEF entièrement relue ; il ne reste aucun brouillon parmi les filetages normalisés.
    assert_eq!(Family::Unef.table().status, Status::Reviewed);
    assert!(specs(Family::Unef).all(|s| s.status == Status::Reviewed));
    assert_eq!(Family::Unc.table().status, Status::CrossChecked);
    let status = |d: &str| parse_designation(d).expect(d).spec.status;
    for d in [
        "M10",
        "#12-24 UNC",
        "Rp 1 1/4",
        "1/2-14 NPT",
        "Rc 1/2",
        "G 1/2 A",
    ] {
        assert_eq!(status(d), Status::Reviewed, "{d}");
    }
    // Hors de la fiche : statut inchangé.
    for d in ["M5", "Rc 1", "G 3/4", "3/4-14 NPT", "5/16-18 UNC"] {
        assert_eq!(status(d), Status::CrossChecked, "{d}");
    }
    assert_eq!(REVIEWED_ON, "2026-11-26");
}

#[test]
fn pipe_threads_match_published_values() {
    let g = parse_designation("G 1/2 A").expect("G");
    assert_eq!(g.class, "A");
    let a = g.spec.limits(false, "A").expect("value");
    assert_eq!(
        (a.major.expect("value").min, a.pitch.expect("value").min),
        (20.671, 19.651)
    );
    let b = g.spec.limits(false, "B").expect("value");
    assert_eq!(b.pitch.expect("value").min, 19.509);
    let i = g.spec.limits(true, "").expect("value");
    assert_eq!(
        (i.minor.expect("value").min, i.minor.expect("value").max),
        (18.632, 19.173)
    );
    assert_eq!(i.pitch.expect("value").max, 19.935);
    assert_eq!(g.spec.tap_drill_mm, 19.1);
    // ISO 7 (AMES, Machining Doctor pour 1/2).
    let r = parse_designation("R 1/2")
        .expect("R")
        .spec
        .taper
        .expect("value");
    assert_eq!(
        (
            r.gauge_length_mm,
            r.gauge_tolerance_mm,
            r.internal_gauge_tolerance_mm
        ),
        (8.2, 1.8, 2.3)
    );
    assert_eq!(
        (r.wrench_mm, r.useful_length_mm, r.useful_length_min_mm),
        (5.0, 13.2, 11.4)
    );
    let r2 = parse_designation("R 2")
        .expect("R 2")
        .spec
        .taper
        .expect("value");
    assert_eq!((r2.wrench_mm, r2.useful_length_mm), (7.5, 23.4));
    let r6 = parse_designation("R 6")
        .expect("R 6")
        .spec
        .taper
        .expect("value");
    assert_eq!(
        (r6.gauge_tolerance_mm, r6.wrench_mm, r6.useful_length_min_mm),
        (3.5, 11.5, 36.6)
    );
    let rc = parse_designation("Rc 1/2").expect("Rc").spec;
    assert_eq!(rc.tap_drill_mm, 18.7);
    assert!(
        parse_designation("Rp 1/2")
            .expect("Rp")
            .spec
            .limits(true, "")
            .is_ok()
    );
}

#[test]
fn npt_matches_published_values() {
    let inch = |mm: f64| mm / 25.4;
    let s = parse_designation("1/2-14 NPT").expect("NPT").spec;
    let t = s.taper.expect("value");
    assert!(close(
        inch(t.small_end_pitch_mm.expect("value")),
        0.75843,
        6e-6
    ));
    assert!(close(inch(t.gauge_pitch_mm), 0.77843, 6e-6));
    assert!(close(inch(t.useful_length_mm), 0.5337, 6e-5));
    assert!(close(inch(t.wrench_mm), 3.0 / 14.0, 1e-9));
    let s = parse_designation("NPT 1")
        .expect("NPT 1")
        .spec
        .taper
        .expect("value");
    assert!(close(inch(s.gauge_pitch_mm), 1.23863, 6e-6));
    assert!(close(inch(s.useful_length_mm), 0.6828, 6e-5));
    let s = parse_designation("24-8 NPT")
        .expect("NPT 24")
        .spec
        .taper
        .expect("value");
    assert!(close(inch(s.gauge_pitch_mm), 23.86094, 6e-6));
    assert!(close(inch(s.useful_length_mm), 3.25, 6e-5));
    assert!(close(inch(s.wrench_mm), 0.25, 1e-9));
    // Vérification du 2026-11-18 : `major_mm` est le Ø extérieur du tube (21,336 pour
    // 1/2), le Ø majeur au plan de jauge vaut E1 + 0,8 P (≈ 21,22), exposé à part.
    let half = parse_designation("1/2-14 NPT").expect("NPT").spec;
    assert!(close(half.major_mm, 21.336, 1e-9));
    let g = half.taper.expect("taper").gauge_major_mm;
    assert!(close(g, 21.22, 0.005), "{g}");
    let sizes = crate::thread_ops::thread_sizes(Some("npt")).expect("sizes");
    let row = sizes[0].rows.iter().find(|r| r.size == "1/2").expect("1/2");
    assert_eq!(row.gauge_major_mm, Some(g));
    assert!(close(row.major_mm, 21.336, 1e-9));
}

#[test]
fn designations_are_written_like_the_standards() {
    let d = |t: &str, internal: bool| {
        let p = parse_designation(t).expect(t);
        let class = if p.class.is_empty() {
            p.spec.family.default_class(internal).to_string()
        } else {
            p.class.clone()
        };
        p.spec.designation(internal, &class, p.hand, p.starts)
    };
    assert_eq!(d("M10x1.25-6g", false), "M10x1.25-6g");
    assert_eq!(d("m6", true), "M6x1-6H");
    assert_eq!(d("M2.5-LH", true), "M2.5x0.45-6H-LH");
    assert_eq!(d("M16xPh3P1.5", true), "M16xPh3P1.5-6H");
    assert_eq!(d("1/4-20 UNC", false), "1/4-20 UNC-2A");
    assert_eq!(d("10-32 UNF-3B", true), "#10-32 UNF-3B");
    assert_eq!(d("1-8 UNC", true), "1-8 UNC-2B");
    assert_eq!(d("1-64 UNC", true), "#1-64 UNC-2B");
    assert_eq!(d("G1/2", false), "G 1/2 A");
    assert_eq!(d("G 1/2", true), "G 1/2");
    assert_eq!(d("BSPP 3/4", false), "G 3/4 A");
    assert_eq!(d("Rc 1/2", true), "Rc 1/2");
    assert_eq!(d("Rc 1 1/2", true), "Rc 1 1/2");
    assert_eq!(d("R1 1/2", false), "R 1/2");
    assert_eq!(d("1/2-14 NPT", false), "1/2-14 NPT");
    assert_eq!(d("1-1/2-11.5 NPT", true), "1 1/2-11.5 NPT");
    assert!(parse_designation("M7x0.3").is_err());
    assert!(parse_designation("1/4-21 UNC").is_err());
    assert!(parse_designation("Q 1/2").is_err());
    assert!(parse_designation("1/2-14 NPT-2A").is_err());
}

#[test]
fn threads_carry_their_table_row() {
    let s = parse_designation("M8").expect("M8").spec;
    let t = Thread::from_spec(s, ThreadKind::Internal, "", Hand::Right, 1).expect("thread");
    assert_eq!(t.designation, "M8x1.25-6H");
    assert_eq!(t.tap_drill_mm, 6.8);
    assert_eq!(t.table_ref.as_ref().expect("value").row, "M8x1.25");
    assert_eq!(t.spec().map(|s| s.row_name()), Some("M8x1.25".into()));
    assert!(Thread::from_spec(s, ThreadKind::Internal, "4H", Hand::Right, 1).is_err());
    let r = parse_designation("R 1/2").expect("R").spec;
    assert!(Thread::from_spec(r, ThreadKind::Internal, "", Hand::Right, 1).is_err());
    let r = Thread::from_spec(r, ThreadKind::External, "", Hand::Right, 1).expect("R");
    assert_eq!(r.taper.as_ref().expect("value").gauge_plane_mm, 8.2);
}

#[test]
fn checks_report_diameter_taper_length_and_status() {
    let s = parse_designation("M10").expect("M10").spec;
    let t = Thread::from_spec(s, ThreadKind::External, "", Hand::Right, 1).expect("t");
    let face = |d: f64, taper: f64, len: f64| FaceMeasure {
        diameter_mm: d,
        taper,
        length_mm: len,
        tolerance_mm: 0.01,
    };
    let errors = |f: &FaceMeasure| {
        check::check_thread(&t, Some(f))
            .into_iter()
            .filter(|i| i.severity == Severity::Error)
            .map(|i| i.code)
            .collect::<Vec<_>>()
    };
    assert!(errors(&face(10.0, 0.0, 15.0)).is_empty());
    assert!(errors(&face(9.9, 0.0, 15.0)).is_empty());
    assert_eq!(errors(&face(9.5, 0.0, 15.0)), vec!["diameter"]);
    assert_eq!(errors(&face(10.0, 1.0 / 16.0, 15.0)), vec!["taper"]);
    let short = check::check_thread(&t, Some(&face(10.0, 0.0, 3.0)));
    assert!(
        short
            .iter()
            .any(|i| i.code == "length" && i.severity == Severity::Warning)
    );
    let msg = check::check_thread(&t, Some(&face(9.5, 0.0, 15.0)));
    assert!(msg.iter().any(|i| i.message.contains("candidates")));
    // Tap drill hole of an M10 6H accepted, nominal too.
    let ti = Thread::from_spec(s, ThreadKind::Internal, "", Hand::Right, 1).expect("ti");
    for d in [8.5, 10.0] {
        let f = face(d, 0.0, 15.0);
        assert!(
            check::check_thread(&ti, Some(&f))
                .iter()
                .all(|i| i.severity != Severity::Error),
            "{d}"
        );
    }
    // Conical R 1/2 needs 1:16.
    let r = parse_designation("R 1/2").expect("R").spec;
    let tr = Thread::from_spec(r, ThreadKind::External, "", Hand::Right, 1).expect("R");
    let issues = check::check_thread(&tr, Some(&face(20.5, 0.0, 15.0)));
    assert!(issues.iter().any(|i| i.code == "taper"));
    let ok = check::check_thread(&tr, Some(&face(20.4, 1.0 / 16.0, 15.0)));
    assert!(ok.iter().all(|i| i.severity != Severity::Error), "{ok:?}");
}

#[test]
fn pairing_rules() {
    use PairingVerdict::*;
    assert_eq!(pair_families(Family::Npt, Family::Rc).verdict, Error);
    assert_eq!(pair_families(Family::R, Family::Npt).verdict, Error);
    assert_eq!(pair_families(Family::Npt, Family::G).verdict, Error);
    let rc = pair_families(Family::R, Family::Rc);
    assert!(rc.verdict == Ok && rc.pressure_tight);
    let rp = pair_families(Family::R, Family::Rp);
    assert!(rp.verdict == Ok && rp.pressure_tight);
    let rg = pair_families(Family::R, Family::G);
    assert!(rg.verdict == Warning && !rg.pressure_tight);
    let npt = pair_families(Family::Npt, Family::Npt);
    assert!(npt.verdict == Ok && npt.message.contains("NPTF"));
    assert_eq!(
        pair_families(Family::Unc, Family::MetricCoarse).verdict,
        Error
    );
    // Full threads: same size required, one external and one internal.
    let mk = |t: &str, kind| {
        let p = parse_designation(t).expect(t);
        Thread::from_spec(p.spec, kind, &p.class, p.hand, 1).expect(t)
    };
    let r = mk("R 1/2", ThreadKind::External);
    assert_eq!(pairing(&r, &mk("Rc 1/2", ThreadKind::Internal)).verdict, Ok);
    assert_eq!(
        pairing(&r, &mk("Rc 3/4", ThreadKind::Internal)).verdict,
        Error
    );
    assert_eq!(
        pairing(&r, &mk("G 1/2", ThreadKind::Internal)).verdict,
        Warning
    );
    assert_eq!(
        pairing(&r, &mk("1/2-14 NPT", ThreadKind::Internal)).verdict,
        Error
    );
    assert_eq!(
        pairing(&r, &mk("R 1/2", ThreadKind::External)).verdict,
        Error
    );
    let lh = mk("M10-LH", ThreadKind::External);
    assert_eq!(
        pairing(&lh, &mk("M10", ThreadKind::Internal)).verdict,
        Error
    );
}

#[test]
fn threads_survive_a_json_round_trip() {
    for (text, kind) in [
        ("M10-6H", ThreadKind::Internal),
        ("1/4-20 UNC-2A", ThreadKind::External),
        ("Rc 1/2", ThreadKind::Internal),
        ("1/2-14 NPT", ThreadKind::External),
    ] {
        let d = parse_designation(text).expect(text);
        let t = Thread::from_spec(d.spec, kind, &d.class, d.hand, d.starts).expect(text);
        let j = serde_json::to_value(&t).expect("json");
        let back: Thread = serde_json::from_value(j).expect(text);
        assert_eq!(back, t, "{text}");
    }
}

#[test]
fn iso7_internal_default_is_rp_and_rc_on_request() {
    let fam = |t: &str| internal_designation(t).expect(t).0.spec.family;
    for t in ["R 1/2", "R1 1/2", "R1/2"] {
        assert_eq!(fam(t), Family::Rp, "{t}");
        assert!(internal_designation(t).expect(t).1.is_some());
    }
    for t in ["R2 1/2", "BSPT 1/2", "PT 1/2", "Rc 1/2"] {
        assert_eq!(fam(t), Family::Rc, "{t}");
    }
    assert_eq!(fam("G 1/2"), Family::G);
    assert!(internal_designation("Rp 3/4").expect("Rp").1.is_none());
    let rp = internal_designation("R 3/4 LH").expect("LH").0;
    assert_eq!((rp.spec.size.as_str(), rp.hand), ("3/4", Hand::Left));
}
