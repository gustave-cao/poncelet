//! Sessions du lot J2 du doc 19 (vague 4 des testeurs) : coque sans effet annoncée comme
//! appliquée (PIE4-2), face préselectionnée qui cache le profil (PIE4-3), message rouge
//! sur un formulaire seulement incomplet (ENV4-3, ENV3-9, PIE3-6). Fichier propre au lot
//! (inclus depuis session_tests.rs).

use super::vague_c::shown_texts;
use super::{App, key, plate_with_pocket_sketch};
use crate::model::tests_support::plate_host;
use egui::{Event, Modifiers, Pos2};
use gustave_viewport::{Element, Vec3};
use gustave_widgets::Msg;
use gustave_widgets::messages::GENERIC_FR;
use serde_json::json;

fn open(app: &mut App, entry: &str) {
    app.shell.run_entry(&app.ctx.clone(), entry);
    app.frame(Vec::new());
    app.frame(Vec::new());
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.frame(Vec::new());
        app.shell.wait_idle();
    }
}

fn press(app: &mut App, k: egui::Key) {
    app.frame(vec![key(k, Modifiers::NONE)]);
    settle(app);
}

/// Types `text` outside any field, as a keyboard does.
fn type_keys(app: &mut App, text: &str) {
    for c in text.chars() {
        let mut events = Vec::new();
        if let Some(k) = egui::Key::from_name(&c.to_string()) {
            events.push(key(k, Modifiers::NONE));
        }
        events.push(Event::Text(c.to_string()));
        app.frame(events);
    }
    settle(app);
}

/// Closes the open dialog, answering « abandon » if asked.
fn close(app: &mut App) {
    app.frame(vec![key(egui::Key::Escape, Modifiers::NONE)]);
    app.frame(vec![key(egui::Key::Escape, Modifiers::NONE)]);
    app.frame(Vec::new());
    if app.shell.pending_close() {
        app.shell.resolve_close(true);
        app.frame(Vec::new());
    }
}

/// Pixels of `color` in the CPU image of the view, around `at`.
fn color_pixels_near(app: &App, at: Pos2, color: gustave_design_tokens::Rgba) -> usize {
    let view = app.wb().view();
    let img = view.last_cpu_image().expect("CPU image");
    let rect = view.last_rect().expect("rect");
    let (cx, cy) = ((at.x - rect.left()) as i64, (at.y - rect.top()) as i64);
    let mut n = 0;
    for y in (cy - 14).max(0)..(cy + 14).min(img.height as i64) {
        for x in (cx - 14).max(0)..(cx + 14).min(img.width as i64) {
            let p = img.pixel(x as usize, y as usize);
            let d = (i32::from(p[0]) - i32::from(color.r)).abs()
                + (i32::from(p[1]) - i32::from(color.g)).abs()
                + (i32::from(p[2]) - i32::from(color.b)).abs();
            if d < 120 {
                n += 1;
            }
        }
    }
    n
}

/// Pixels of the colour of the chosen profile (cross-hatching, PIE4-3) around `at`.
pub(super) fn profile_pixels_near(app: &App, at: Pos2) -> usize {
    let c = gustave_widgets::style::theme(&app.ctx).palette.success;
    color_pixels_near(app, at, c)
}

/// A visible spot of the top face `Plate/end`, away from the pocket sketch (5..15) and
/// from the hole.
fn face_spot(app: &App) -> Pos2 {
    let mesh = app.wb().bodies()[0].mesh.clone();
    let top = mesh.face_index("Plate/end").expect("top");
    let spots: Vec<Vec3> = (0..24)
        .map(|i| {
            Vec3::new(
                42.0 + (i % 6) as f64 * 2.5,
                26.0 + (i / 6) as f64 * 2.5,
                8.0,
            )
        })
        .collect();
    app.find_spot(&spots, Element::Face(top)).expect("top face")
}

// ------------------------------------------------------------------ PIE4-2

/// PIE4-2 : une coque plus épaisse que la pièce (21 mm sur une plaque de 8 mm) n'est
/// jamais « appliquée » : l'aperçu dit pourquoi, avec le maximum, « Valider » reste
/// refusé et Entrée ne crée rien.
#[test]
fn pie4_2_a_shell_thicker_than_the_part_is_refused_in_the_dialog() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.shell");
    app.shell.update_dialog(
        &json!({"faces": ["Plate/end"], "thickness": "21 mm"}),
        false,
    );
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog");
    let fault = d.preview_fault().expect("the preview fails");
    assert_eq!(
        fault.code,
        poncelet_core::codes::SHELL_TOO_THICK,
        "{fault:?}"
    );
    let shown = d.shown_error().expect("shown in red").to_string();
    assert!(
        shown.contains("trop grande") && shown.contains("Maximum"),
        "{shown}"
    );
    assert!(d.blocked().is_some(), "Validate is refused");
    let n = app.shell.host().doc().len();
    press(&mut app, egui::Key::Enter);
    assert!(app.shell.dialog().is_some(), "not applied");
    assert_eq!(app.shell.host().doc().len(), n, "nothing created");
    assert!(
        app.shell.host().doc().by_name("Shell1").is_none(),
        "no shell feature"
    );
}

// ------------------------------------------------------------------ PIE4-3

/// PIE4-3 : la face cliquée avant d'ouvrir l'Extrusion (l'esquisse est posée dessus) ne
/// reste pas peinte : seul le profil repris par le dialogue est en évidence, quadrillé
/// dans sa propre couleur.
#[test]
fn pie4_3_a_preselected_face_gives_way_to_the_profile() {
    let mut app = App::new(plate_with_pocket_sketch());
    settle(&mut app);
    let face_at = face_spot(&app);
    app.click(face_at);
    settle(&mut app);
    assert!(
        app.wb().picks().iter().any(|p| p.name == "Plate/end"),
        "{:?}",
        app.wb().picks()
    );
    open(&mut app, "design.extrude");
    settle(&mut app);
    let p = app.shell.dialog().expect("dialog").draft_params();
    assert_eq!(p["profile"], "Poche", "{p}");
    let end = app.wb().bodies()[0]
        .mesh
        .face_index("Plate/end")
        .expect("top face");
    let hl = app.wb().last_highlight().clone();
    assert!(
        !hl.selected.iter().any(|q| q.element == Element::Face(end)),
        "the face is no longer painted: {hl:?}"
    );
    let region = app.screen_of(Vec3::new(10.0, 10.0, 8.0));
    assert!(
        profile_pixels_near(&app, region) > 20,
        "the profile is cross-hatched in its own colour"
    );
    // Le dialogue fermé, la sélection de l'utilisateur revient.
    close(&mut app);
    settle(&mut app);
    assert!(app.shell.dialog().is_none());
}

/// PIE4-3 : ce que le dialogue reprend de la présélection reste en évidence, rendu selon
/// son rôle : face de référence d'un plan unie, face ouverte d'une coque rayée.
#[test]
fn pie4_3_what_the_dialog_takes_is_shown_by_its_role() {
    for (entry, hatched) in [("design.plane", false), ("design.shell", true)] {
        let mut app = App::new(plate_host());
        settle(&mut app);
        let at = face_spot(&app);
        app.click(at);
        settle(&mut app);
        open(&mut app, entry);
        settle(&mut app);
        let p = app.shell.dialog().expect("dialog").draft_params();
        let params = serde_json::to_string(&p).unwrap_or_default();
        assert!(params.contains("Plate/end"), "{entry}: {p}");
        let end = app.wb().bodies()[0]
            .mesh
            .face_index("Plate/end")
            .expect("top face");
        let hl = app.wb().last_highlight();
        let face = |l: &[gustave_viewport::Pick]| l.iter().any(|q| q.element == Element::Face(end));
        assert!(face(&hl.selected), "{entry}: still highlighted {hl:?}");
        assert_eq!(face(&hl.hatched), hatched, "{entry}: {hl:?}");
    }
}

// ------------------------------------------------------------------ ENV4-3

/// ENV4-3 (et ENV3-9, PIE3-6) : un formulaire seulement incomplet dit ce qui manque, sans
/// rouge, même après une saisie (rayon tapé avant les arêtes, face du perçage choisie
/// avant les positions, filetage sans face, répétition sans pas) ; « Valider » reste
/// refusé avec cette raison.
#[test]
fn env4_3_an_incomplete_form_says_what_is_missing_without_red() {
    // Congé : le rayon tapé avant de choisir les arêtes.
    let mut app = App::new(plate_host());
    open(&mut app, "design.fillet");
    type_keys(&mut app, "3");
    let d = app.shell.dialog().expect("dialog");
    assert!(d.is_modified(), "the dialog was touched");
    assert_eq!(d.shown_error(), None, "no red");
    assert_eq!(d.missing_hint(), Some(Msg::MissingFilletEdges.text()));
    let t = shown_texts(&mut app);
    assert!(
        t.iter().any(|s| s == Msg::MissingFilletEdges.text()),
        "{t:?}"
    );
    assert!(!t.iter().any(|s| s.contains(GENERIC_FR)), "{t:?}");
    press(&mut app, egui::Key::Enter);
    assert!(app.shell.dialog().is_some(), "nothing to apply yet");
    // Perçage : face choisie, cotes saisies, aucune position.
    let mut app = App::new(plate_host());
    open(&mut app, "design.hole");
    for params in [
        json!({"face": "Plate/end"}),
        json!({"face": "Plate/end", "diameter": "6 mm", "depth": "5 mm"}),
        json!({"face": "Plate/end", "hole_type": "tapped"}),
    ] {
        app.shell.update_dialog(&params, false);
        settle(&mut app);
        let d = app.shell.dialog().expect("dialog");
        assert_eq!(d.shown_error(), None, "{params}");
        assert_eq!(
            d.missing_hint(),
            Some(Msg::MissingHolePositions.text()),
            "{params}"
        );
        let t = shown_texts(&mut app);
        assert!(!t.iter().any(|s| s.contains(GENERIC_FR)), "{params}: {t:?}");
    }
    // Filetage : rien de choisi (profil Impression 3D compris), ou face plane en femelle.
    for (params, hint) in [
        (json!({"profile": "printed"}), Msg::MissingThreadWhere),
        (json!({"faces": ["Plate/end"]}), Msg::MissingThreadMale),
    ] {
        let mut app = App::new(plate_host());
        open(&mut app, "design.thread");
        app.shell.update_dialog(&params, false);
        settle(&mut app);
        let d = app.shell.dialog().expect("dialog");
        assert_eq!(d.shown_error(), None, "{params}");
        assert_eq!(d.missing_hint(), Some(hint.text()), "{params}");
        let t = shown_texts(&mut app);
        assert!(!t.iter().any(|s| s.contains(GENERIC_FR)), "{params}: {t:?}");
    }
    // Répétition : le nombre tapé, le pas pas encore.
    let mut app = App::new(plate_host());
    open(&mut app, "design.pattern");
    type_keys(&mut app, "4");
    let d = app.shell.dialog().expect("dialog");
    assert_eq!(d.shown_error(), None);
    assert_eq!(d.missing_hint(), Some(Msg::MissingPatternSpacing.text()));
}

// ------------------------------------------------------------------ PIE4-6

/// PIE4-6 : Lissage ouvert, un clic sur le rectangle puis un clic sur le cercle (dans un
/// plan décalé) les ajoutent aux sections, dans l'ordre ; rien n'est sélectionné à la
/// place (ni plan, ni face).
#[test]
fn pie4_6_a_click_on_a_sketch_adds_a_loft_section() {
    let mut h = crate::demo::new_host(gustave_document::Document::new("t"));
    for (op, p) in [
        ("sketch.create", json!({"name": "Bas"})),
        (
            "sketch.rectangle",
            json!({"sketch": "Bas", "corner": [-20, -10], "width": "40 mm", "height": "20 mm"}),
        ),
        (
            "design.sketch.create",
            json!({"name": "Haut", "plane": "XY", "plane_offset": "30 mm"}),
        ),
        (
            "sketch.add_circle",
            json!({"sketch": "Haut", "center": [0, 0], "radius": 8}),
        ),
    ] {
        h.execute(op, p, gustave_api::ExecOptions::default())
            .expect(op);
    }
    let mut app = App::new(h);
    settle(&mut app);
    open(&mut app, "design.loft");
    app.shell.update_dialog(&json!({"sections": []}), false);
    settle(&mut app);
    let rect_at = app.screen_of(Vec3::new(15.0, -6.0, 0.0));
    app.click(rect_at);
    settle(&mut app);
    let circle_at = app.screen_of(Vec3::new(2.0, 2.0, 30.0));
    app.click(circle_at);
    settle(&mut app);
    let p = app.shell.dialog().expect("dialog").draft_params();
    assert_eq!(p["sections"], json!(["Bas", "Haut"]), "{p}");
    assert!(app.wb().picks().is_empty(), "{:?}", app.wb().picks());
}

// ------------------------------------------------------------------ ENV4-14

/// ENV4-14 : le bandeau d'état de l'assemblage commence à droite du trièdre (son « X »
/// et ses libellés), au lieu de le recouvrir.
#[test]
fn env4_14_the_assembly_banner_leaves_the_triad_visible() {
    use gustave_viewport::widget::{TRIAD_CENTER, TRIAD_LEN};
    let rect = egui::Rect::from_min_size(egui::pos2(300.0, 40.0), egui::vec2(1000.0, 700.0));
    // Bout des branches + libellé (9 px plus loin, ~8 px de large) + marge du fond.
    let triad_right = rect.left() + TRIAD_CENTER + TRIAD_LEN + 9.0 + 4.0;
    let left = crate::workbench::assembly_banner_left(rect);
    assert!(left - 5.0 > triad_right, "{left} vs {triad_right}");
}

// ------------------------------------------------------------------ Export STL

/// Aperçu d'export « en calcul » sans fin (testeurs filetage et env, vague 4) : en STL, le
/// formulaire retirait à chaque image la case « facettes » que le formulaire commun
/// remettait, et chaque image relançait l'aperçu. Une fois calculé, l'aperçu reste.
#[test]
fn the_stl_export_preview_settles() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.export");
    let dir = std::env::temp_dir();
    for fmt in ["step", "stl", "obj", "3mf"] {
        let path = dir.join(format!("lot-j2-export.{fmt}"));
        app.shell
            .update_dialog(&json!({"format": fmt, "path": path}), false);
        settle(&mut app);
        // Rien n'a changé : les images suivantes gardent l'aperçu calculé (le formulaire
        // retirait « faceted » en STL à chaque image, l'aperçu était jeté et relancé).
        for _ in 0..3 {
            app.frame(Vec::new());
            let d = app.shell.dialog().expect("dialog");
            assert!(!d.is_computing(), "{fmt}: the preview keeps restarting");
            assert!(d.preview_changes().is_some(), "{fmt}: no preview kept");
            assert_eq!(d.preview_error(), None, "{fmt}");
        }
    }
}

/// ENV4-3 : le rouge reste réservé aux vrais échecs — un congé complet mais trop grand
/// est dit en rouge.
#[test]
fn env4_3_a_real_failure_stays_red() {
    let mut app = App::new(plate_host());
    open(&mut app, "design.fillet");
    app.shell
        .update_dialog(&json!({"faces": ["Plate/end"], "radius": "30 mm"}), false);
    settle(&mut app);
    let d = app.shell.dialog().expect("dialog");
    assert_eq!(d.missing_hint(), None);
    assert!(d.shown_error().is_some(), "a real failure is red");
}

/// Accessible nodes of the current frame: `(role, label, rect)` (as in lot H3).
fn nodes(app: &mut App) -> Vec<(egui::accesskit::Role, String, egui::Rect)> {
    app.ctx.enable_accesskit();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1280.0, 800.0),
        )),
        ..egui::RawInput::default()
    };
    let shell = &mut app.shell;
    let mut out = app.ctx.run_ui(input, |ui| shell.frame_ui(ui));
    out.textures_delta.clear();
    app.shell.wait_idle();
    let mut all = Vec::new();
    if let Some(update) = &out.platform_output.accesskit_update {
        for (_, n) in &update.nodes {
            if let Some(b) = n.bounds() {
                all.push((
                    n.role(),
                    n.label().unwrap_or_default().to_string(),
                    egui::Rect::from_min_max(
                        egui::pos2(b.x0 as f32, b.y0 as f32),
                        egui::pos2(b.x1 as f32, b.y1 as f32),
                    ),
                ));
            }
        }
    }
    all
}

/// PIE4-9, ENV4-10 : le dialogue du panneau de droite garde la largeur de sa colonne —
/// Perçage (deux listes côte à côte) et Coque (liste de faces avec sa croix) ne
/// repoussent plus Annuler / Valider hors de la fenêtre.
#[test]
fn pie4_9_the_docked_dialog_stays_inside_the_window() {
    for (entry, params) in [
        (
            "design.hole",
            json!({"face": "Plate/end", "diameter": "6 mm"}),
        ),
        (
            "design.shell",
            json!({"faces": ["Plate/end"], "thickness": "2 mm"}),
        ),
        // Titre long de la liste de choix (« Faces : trou, arbre, cône ou face plane »).
        ("design.thread", json!({})),
    ] {
        let mut app = App::new(plate_host());
        open(&mut app, entry);
        app.shell.update_dialog(&params, false);
        settle(&mut app);
        let all = nodes(&mut app);
        let valider = Msg::Validate.text();
        let apply = all
            .iter()
            .find(|(r, l, _)| *r == egui::accesskit::Role::Button && l == valider)
            .unwrap_or_else(|| panic!("{entry}: no apply button in {all:?}"));
        assert!(apply.2.right() <= 1280.0 - 4.0, "{entry}: {:?}", apply.2);
        let column = apply.2.left() - 150.0;
        for (role, label, r) in &all {
            if r.left() > column && r.top() > 110.0 && r.bottom() < 790.0 {
                assert!(r.right() <= 1281.0, "{entry}: {role:?} {label} {r:?}");
            }
        }
    }
}
