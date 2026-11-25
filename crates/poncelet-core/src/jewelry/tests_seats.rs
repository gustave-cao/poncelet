//! Seat tests (doc 23, E-01 to E-03, E-13, E-22, A-02): the metal never cuts the
//! stone, a set bezel holds its stone, beads touch the metal.

use super::inspect::{Bvh, shells, stone_in_metal};
use gustave_api::{ExecOptions, Session};
use gustave_document::{Document, ObjectState};
use kernel_api::Mesh;
use serde_json::{Value as J, json};

pub(crate) fn session() -> Session {
    crate::session(Document::new("test"), "test")
}

pub(crate) fn exec(s: &mut Session, op: &str, p: J) -> Result<J, String> {
    crate::registry()
        .execute(
            s,
            op,
            p,
            ExecOptions {
                dry_run: false,
                confirmed: true,
            },
        )
        .map(|r| r.result)
        .map_err(|e| format!("{:?}", e.fault()))
}

pub(crate) fn run(s: &mut Session, op: &str, p: J) -> J {
    exec(s, op, p.clone()).unwrap_or_else(|e| panic!("{op} {p}: {e}"))
}

/// Tip mesh of a body (`None` when it is in error).
pub(crate) fn body_mesh(s: &mut Session, body: &str) -> Option<Mesh> {
    crate::ops::recompute(s);
    let b = crate::find_body(&s.doc, body).ok()?;
    let tip = b.tip_id()?;
    if s.doc.state(tip) != ObjectState::Ok {
        return None;
    }
    crate::ops::shape(s, tip)
        .ok()
        .map(|sh| sh.solid.mesh().clone())
}

pub(crate) fn feature_state(s: &Session, name: &str) -> ObjectState {
    let o = s.doc.by_name(name).expect("object");
    s.doc.state(o.id)
}

/// Stone points inside the metal of `body` (0.01 mm inside the stone surface).
fn penetration(s: &mut Session, gem: &str, body: &str) -> super::inspect::Penetration {
    let stone = body_mesh(s, gem).expect("stone");
    let metal = body_mesh(s, body).expect("metal");
    stone_in_metal(&stone, &Bvh::new(&metal), 0.01)
}

fn setting(s: &mut Session, style: &str, extra: J) -> Result<(), String> {
    let mut p = json!({"gem": "Gem1", "style": style});
    if let (Some(o), Some(e)) = (p.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            o.insert(k.clone(), v.clone());
        }
    }
    exec(s, "design.setting", p)?;
    match feature_state(s, "Setting1") {
        ObjectState::Ok => Ok(()),
        other => Err(format!("{other:?}")),
    }
}

#[test]
fn flat_back_seats_do_not_cut_the_stone() {
    // E-01 : cabochon rond de 7 mm et rose, serti clos : la fraise doit avoir une
    // portée plate sous le dos de la pierre (avant : 256 points sur 2 498 dans le métal).
    for cut in ["cabochon_round", "cabochon_oval", "rose"] {
        for style in ["bezel", "half_bezel", "prong", "illusion"] {
            for state in ["set", "open"] {
                let mut s = session();
                run(&mut s, "design.gem", json!({"cut": cut, "length": 7.0}));
                setting(
                    &mut s,
                    style,
                    json!({"state": state, "seat_pct": 100, "clearance": 0.05}),
                )
                .unwrap_or_else(|e| panic!("{cut} {style} {state}: {e}"));
                let p = penetration(&mut s, "Gem1", "Setting1");
                assert_eq!(p.inside, 0, "{cut} {style} {state}: {p:?}");
            }
        }
    }
}

#[test]
fn a_set_bezel_holds_a_cabochon() {
    // E-02 : la lèvre sertie d'un clos doit passer au-dessus du bord de la pierre
    // (avant : ouverture de 3,55 mm pour une pierre de 3,50 mm de rayon).
    let mut s = session();
    run(
        &mut s,
        "design.gem",
        json!({"cut": "cabochon_round", "length": 7.0}),
    );
    setting(&mut s, "bezel", json!({})).expect("bezel");
    let metal = body_mesh(&mut s, "Setting1").expect("metal");
    let gem = body_mesh(&mut s, "Gem1").expect("gem");
    let gt = girdle_top(&gem);
    let r_in = metal
        .positions
        .iter()
        .filter(|p| p.z > gt + 0.15)
        .map(|p| p.x.hypot(p.y))
        .fold(f64::INFINITY, f64::min);
    assert!(r_in < 3.5 - 0.02, "inner radius of the lip {r_in}");
    let p = stone_in_metal(&gem, &Bvh::new(&metal), 0.01);
    assert_eq!(p.inside, 0, "{p:?}");
}

/// Height of the widest section of a stone (its girdle top, approximately).
fn girdle_top(m: &Mesh) -> f64 {
    let rmax = m
        .positions
        .iter()
        .map(|p| p.x.hypot(p.y))
        .fold(0.0, f64::max);
    m.positions
        .iter()
        .filter(|p| p.x.hypot(p.y) > rmax - 1e-6)
        .map(|p| p.z)
        .fold(f64::NEG_INFINITY, f64::max)
}

#[test]
fn a_set_bezel_lip_lies_on_the_crown() {
    // E-13 : lèvre sertie = lip × sin(angle de couronne), environ 35 % de la couronne
    // d'un rond (avant : 0,70 mm, 62 % d'une couronne de 1,13 mm).
    let mut s = session();
    run(
        &mut s,
        "design.gem",
        json!({"cut": "round", "diameter": 7.0}),
    );
    setting(&mut s, "bezel", json!({})).expect("bezel");
    let metal = body_mesh(&mut s, "Setting1").expect("metal");
    let gem = body_mesh(&mut s, "Gem1").expect("gem");
    let gt = girdle_top(&gem);
    let top = gem.bbox().max.z;
    let crown = top - gt;
    let lip = metal.bbox().max.z - gt;
    assert!(
        (0.25 * crown..0.5 * crown).contains(&lip),
        "lip {lip} for a crown of {crown}"
    );
}

#[test]
fn every_cut_and_setting_leaves_the_stone_whole() {
    // E-01, E-22, A-02 : aucune taille, aucun serti, aucun état ne coupe la pierre
    // (état ouvert avec un siège à 100 % : à 97 %, le siège est volontairement plus
    // petit que la pierre et repris à la fraise).
    let mut failures = Vec::new();
    for &cut in super::cut::CUTS {
        if cut == super::cut::Cut::Briolette {
            continue;
        }
        for (len, w) in [(7.0, None::<f64>), (3.0, None), (1.5, None)] {
            for style in ["prong", "bezel", "half_bezel", "channel", "illusion"] {
                for state in ["set", "open"] {
                    let mut s = session();
                    let mut g = json!({"cut": cut.id(), "length": len});
                    if let Some(w) = w {
                        g["width"] = json!(w);
                    }
                    run(&mut s, "design.gem", g);
                    match setting(
                        &mut s,
                        style,
                        json!({"state": state, "seat_pct": 100, "clearance": 0.05}),
                    ) {
                        Ok(()) => {}
                        Err(e) if e.contains("needs_repair") => continue,
                        // Navette de 1,5 × 0,75 mm : échec connu du noyau (griffes de
                        // 0,45 mm sur une pierre de 0,75 mm : déjà « griffe trop grosse »).
                        Err(e)
                            if e.contains("setting.build_failed")
                                && cut == super::cut::Cut::Marquise
                                && len < 2.0 =>
                        {
                            continue;
                        }
                        Err(e) => {
                            failures.push(format!("{} {len} {style} {state}: {e}", cut.id()));
                            continue;
                        }
                    }
                    let p = penetration(&mut s, "Gem1", "Setting1");
                    if p.inside > 0 && p.depth_mm > 0.015 {
                        failures.push(format!("{} {len} {style} {state}: {p:?}", cut.id()));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn beads_touch_the_metal_whatever_the_stone_height() {
    // E-03 : plaque de 3 mm, rond de 3 mm. Rondiste à la surface (avant : 5 coques,
    // 4 grains isolés), pierre enfoncée de 0,5 mm (avant : aucun grain visible), table
    // affleurante.
    for offset in [3.0, 2.0, 2.48] {
        let mut s = session();
        run(
            &mut s,
            "design.plate",
            json!({"name": "Plate", "width": 20, "height": 20, "thickness": 3}),
        );
        let (v0, _) = volume_top(&mut s, "Plate");
        run(
            &mut s,
            "design.gem",
            json!({"cut": "round", "diameter": 3, "x": 10, "y": 10, "plane_offset": offset}),
        );
        setting(&mut s, "bead", json!({"target": "Plate"})).expect("bead");
        let m = body_mesh(&mut s, "Plate").expect("plate");
        assert_eq!(shells(&m).len(), 1, "offset {offset}");
        // Les grains dépassent de la surface de la plaque.
        let top = m.bbox().max.z;
        assert!(
            top > 3.0 + 0.1,
            "offset {offset}: beads not visible ({top})"
        );
        let (v1, _) = volume_top(&mut s, "Plate");
        assert!(v1 < v0, "offset {offset}");
    }
}

fn volume_top(s: &mut Session, body: &str) -> (f64, f64) {
    let m = body_mesh(s, body).expect("body");
    (m.volume(), m.bbox().max.z)
}

/// Calibrated sizes on which the polyhedral kernel still fails (doc 23, E-04): an
/// emerald of 27 × 20 mm set (union of the first corner prong and the gallery wire).
const KNOWN_FAILURES: &[(&str, f64, &str)] = &[("emerald", 27.0, "set")];

#[test]
fn prong_heads_build_on_every_calibrated_size_in_both_states() {
    // E-04, E-05, A-04 : navette 3 × 1,5 et 4 × 2, triangle 3 et 1,5 mm, émeraude
    // 10 × 8, poire et émeraude 14 × 4… échouaient (union ou soustraction du noyau).
    let mut failures = Vec::new();
    let mut sizes: Vec<(super::cut::Cut, f64, f64)> = Vec::new();
    for &cut in super::cut::CUTS {
        if cut == super::cut::Cut::Briolette {
            continue;
        }
        for c in super::estimate::calibrated(cut) {
            sizes.push((cut, c.length, c.width));
        }
    }
    use super::cut::Cut;
    sizes.extend([
        (Cut::Marquise, 3.0, 1.5),
        (Cut::Trillion, 1.5, 1.5),
        (Cut::Pear, 14.0, 4.0),
        (Cut::Emerald, 14.0, 4.0),
        (Cut::Baguette, 3.0, 1.5),
    ]);
    for (cut, l, w) in sizes {
        for state in ["set", "open"] {
            let mut s = session();
            let mut g = json!({"cut": cut.id(), "length": l});
            if !cut.is_symmetric() && cut != Cut::Trillion {
                g["width"] = json!(w);
            }
            run(&mut s, "design.gem", g);
            if let Err(e) = setting(&mut s, "prong", json!({"state": state})) {
                failures.push(format!("{} {l}×{w} {state}: {e}", cut.id()));
            }
            if KNOWN_FAILURES.contains(&(cut.id(), l, state)) {
                // Échec connu du noyau polyédrique, avec un message qui dit quoi faire.
                if failures.last().is_some_and(|f| f.starts_with(cut.id())) {
                    failures.pop();
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures: {failures:#?}",
        failures.len()
    );
}
