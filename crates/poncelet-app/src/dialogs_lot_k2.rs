//! Thread dialog, doc 19 lot K2 (R-2056 to R-2058): the « Ends » section (entry chamfer,
//! DIN 76 relief groove or runout) offered to every thread — standard, saved or custom,
//! face or stud — and the « Profile and 3D printing » section with the largest radial
//! clearance of the size.
//!
//! Conception (français) : ADR-0027. Un seul champ par grandeur : le chanfrein vaut pour
//! la face comme pour la tige ; la gorge (`relief`) remplace la largeur de gorge des
//! tiges (`stud_relief`, gardée telle quelle dans les documents anciens) ; « Filet
//! incomplet » (`runout`) n'est proposé que sans gorge, puisque le filet sort alors dans
//! la gorge. Les cotes de la gorge sont des champs libres : vides, le cœur prend la
//! table par pas, dont la valeur est montrée sous chaque champ.

use super::*;
use poncelet_core::threads::ThreadSpec;
use poncelet_core::threads::relief::{max_print_clearance, standard_relief};

/// Keys written by the relief groove (removed together when it is unticked).
const RELIEF_KEYS: [&str; 5] = [
    "relief",
    "relief_width",
    "relief_diameter",
    "relief_radius",
    "stud_relief",
];

/// Share of the dialog width given to the labels beside their fields.
const LABEL_SHARE: f32 = 0.47;

/// Share of the labels of the lists of the size (short words: « Famille »), whose
/// choices are long (« Métrique ISO, pas gros »).
pub(super) const SHORT_LABEL_SHARE: f32 = 0.3;

/// A row: `label` on the left (wrapped in its column, `tip` on hover), the control on the
/// right (with what it paints under itself: a computed value, an error). Half the height
/// of a label above its field: the thread dialog fits in 1000 px (R-2058).
pub(super) fn row<R>(
    ui: &mut Ui,
    label: &str,
    tip: Option<&str>,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    row_with(ui, LABEL_SHARE, label, tip, add)
}

/// [`row`] with the label column at `share` of the width.
pub(super) fn row_with<R>(
    ui: &mut Ui,
    share: f32,
    label: &str,
    tip: Option<&str>,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    ui.horizontal_top(|ui| {
        let w = (ui.available_width() * share).floor();
        let r = ui.allocate_ui_with_layout(
            egui::vec2(w, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(w);
                ui.add_space(5.0);
                controls::muted(ui, label)
            },
        );
        if let Some(t) = tip {
            r.inner.on_hover_text(t);
        }
        ui.vertical(|ui| {
            // Listes aussi larges que la colonne, texte long abrégé plutôt que sur deux
            // lignes.
            ui.spacing_mut().combo_width = ui.available_width() - 4.0;
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            add(ui)
        })
        .inner
    })
    .inner
}

/// Value field in a [`row`]; `hint`: what an empty field stands for (placeholder).
pub(super) fn value_row(
    ui: &mut Ui,
    doc: &Document,
    key: &str,
    label: Msg,
    tip: Msg,
    params: &mut Json,
    hint: Option<&str>,
) -> bool {
    row(ui, label.text(), Some(tip.text()), |ui| {
        let r = ui.scope(|ui| expr_bare(ui, doc, "design.thread", key, label, params, hint));
        r.response.on_hover_text(tip.text());
        r.inner
    })
}

/// « vide : value » placeholder.
pub(super) fn empty_is(value: &str) -> String {
    Msg::ThreadEmptyDefault.fmt(&[&value])
}

/// `true` when the thread has a relief groove (`relief`, or the former `stud_relief`).
pub(crate) fn has_relief(params: &Json) -> bool {
    params.get("relief").and_then(Json::as_bool) == Some(true)
        || params.get("stud_relief").is_some_and(|v| !v.is_null())
}

/// « Ends » section: entry chamfer, relief groove (with its table values) or runout.
/// `internal`: the thread is female (groove above the major diameter); `faces`: faces
/// are threaded (the runout applies to them); `points_female`: tappings at points
/// only, which take neither (said in one line).
pub(super) fn ends_section(
    ui: &mut Ui,
    doc: &Document,
    params: &mut Json,
    spec: Option<&ThreadSpec>,
    internal: bool,
    points_female: bool,
) -> bool {
    group_title(ui, Msg::GroupThreadEnds.text());
    if points_female {
        controls::muted(ui, Msg::ThreadEndsAtPoints.text());
        return false;
    }
    let mm = |v: f64| gustave_widgets::numfmt::mm(v, 2);
    let none = empty_is(Msg::ThreadNoneMasc.text());
    let mut changed = value_row(
        ui,
        doc,
        "chamfer",
        Msg::FieldChamfer,
        Msg::TipEndsChamfer,
        params,
        Some(&none),
    );
    let tapered = spec.is_some_and(|s| s.taper.is_some());
    if tapered {
        if has_relief(params) {
            for k in RELIEF_KEYS {
                remove(params, k);
            }
            changed = true;
        }
        controls::muted(ui, Msg::ReliefTaper.text());
    } else {
        let mut on = has_relief(params);
        if controls::checkbox(ui, &mut on, Msg::FieldRelief.text())
            .on_hover_text(Msg::TipRelief.text())
            .changed()
        {
            if on {
                set(params, "relief", json!(true));
                remove(params, "runout");
            } else {
                for k in RELIEF_KEYS {
                    remove(params, k);
                }
            }
            changed = true;
        }
        if on {
            let table = spec.map(|s| standard_relief(s, internal));
            // Largeur : l'ancienne clé des tiges tant qu'elle est là (pas de modification
            // fantôme à l'édition d'un document ancien).
            let width_key = if params.get("stud_relief").is_some_and(|v| !v.is_null()) {
                "stud_relief"
            } else {
                "relief_width"
            };
            let rows = [
                (
                    width_key,
                    Msg::FieldReliefWidth,
                    Msg::TipReliefWidth,
                    table.map(|t| t.width),
                ),
                (
                    "relief_diameter",
                    Msg::FieldReliefDiameter,
                    Msg::TipReliefDiameter,
                    table.map(|t| t.diameter),
                ),
                (
                    "relief_radius",
                    Msg::FieldReliefRadius,
                    Msg::TipReliefRadius,
                    table.map(|t| t.radius),
                ),
            ];
            // Cotes repliées tant qu'aucune n'est saisie : la table suffit (lot K2, R-2058).
            let typed = rows
                .iter()
                .any(|(key, ..)| !text_of(params, key).trim().is_empty());
            let title = match spec {
                Some(s) => Msg::ReliefDimensions.fmt(&[&mm(s.pitch_mm)]),
                None => Msg::ReliefDimensions.fmt(&[&"—"]),
            };
            changed |= form_layout::fold(ui, ("thread-relief", "dims"), &title, typed, |ui| {
                let mut c = false;
                for (key, label, tip, value) in rows {
                    let hint = value.map(|v| empty_is(&mm(v)));
                    c |= value_row(ui, doc, key, label, tip, params, hint.as_deref());
                }
                controls::muted(ui, Msg::ReliefTableNote.text());
                c
            })
            .unwrap_or(false);
        }
    }
    if !has_relief(params) {
        let none = empty_is(Msg::ThreadNoneFem.text());
        changed |= value_row(
            ui,
            doc,
            "runout",
            Msg::FieldRunoutK2,
            Msg::TipRunoutK2,
            params,
            Some(&none),
        );
    }
    changed
}

/// Radial clearance of the 3D printing profile, with the largest one of the size (and a
/// warning above it: the core refuses it, `thread.clearance_too_large`), and on the same
/// line the button of the calibration part (`calibrate`, `true` when clicked).
pub(super) fn clearance_field(
    ui: &mut Ui,
    doc: &Document,
    params: &mut Json,
    spec: Option<&ThreadSpec>,
    calibrate: &mut bool,
) -> bool {
    let changed = value_row(
        ui,
        doc,
        "clearance",
        Msg::FieldClearance,
        Msg::PrintClearanceHelp,
        params,
        None,
    );
    let button = |ui: &mut Ui| {
        Button::new(Msg::PrintCalibrateShort.text())
            .ghost()
            .height(22.0)
            .show(ui)
            .on_hover_text(Msg::TipPrintCalibrate.text())
            .clicked()
    };
    let Some(s) = spec.filter(|s| s.taper.is_none()) else {
        *calibrate = button(ui);
        return changed;
    };
    let max = max_print_clearance(s);
    let shown = gustave_widgets::numfmt::mm(max, 2);
    // La taille telle que l'utilisateur l'a choisie (« M12 »), sinon celle de la table.
    let size = Some(text_of(params, "designation"))
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| s.row_name());
    let size = gustave_widgets::numfmt::localize(&size);
    let typed = base_value(doc, params, "clearance").map(|v| v.0);
    if typed.is_some_and(|c| c > max + 1e-9) {
        controls::colored(
            ui,
            Msg::ClearanceTooLarge.fmt(&[&shown, &size]),
            gustave_widgets::style::theme(ui.ctx()).palette.warning,
        );
        *calibrate = button(ui);
    } else {
        ui.horizontal(|ui| {
            controls::muted(ui, Msg::ClearanceMax.fmt(&[&shown]))
                .on_hover_text(Msg::ClearanceMaxTip.text());
            *calibrate = button(ui);
        });
    }
    changed
}

/// One line under the designation: what the chosen size asks of the face (deviation,
/// bringing to size, redrilling), from the proposals of the face (lot K2: the list of
/// proposals no longer sits beside the list of sizes).
pub(super) fn fit_note(ui: &mut Ui, params: &Json, face: Option<&ThreadFace>) {
    let Some(f) = face else {
        return;
    };
    if is_custom_thread(params) {
        return;
    }
    let designation = text_of(params, "designation");
    let list = poncelet_core::threads::suggest::suggest_repr(
        f.diameter_mm,
        f.internal,
        f.taper,
        family_of_designation(&designation),
        poncelet_core::face_tolerance(f.diameter_mm),
        text_of(params, "representation") == "modeled",
    );
    let current = row_of_designation(&designation);
    let line = match list
        .iter()
        .find(|c| current.as_deref() == Some(c.designation.as_str()))
    {
        // Arbre qui convient tel quel : rien à dire. Un trou garde sa ligne, qui nomme la
        // convention comparée (avant-trou ou nominal, R-1556).
        Some(c) if c.fits && !f.internal => return,
        Some(c) => suggestion_label(c),
        None if list.is_empty() => Msg::ThreadSuggestNone.text().to_string(),
        None => return,
    };
    controls::muted(ui, line);
}

/// « Thread ends » choice of a face: at a length (empty: the whole face), up to a face,
/// the useful part of a cone. One control for the extent, in the place of the label of
/// what follows (`add`: the length field, or the face picker).
pub(super) fn extent_choice(
    ui: &mut Ui,
    params: &mut Json,
    tapered: bool,
    add: impl FnOnce(&mut Ui, &mut Json) -> bool,
) -> bool {
    let current = match text_of(params, "extent").as_str() {
        "up_to" => "up_to",
        "taper_useful" => "taper_useful",
        _ => "length",
    };
    let mut options = vec![
        ("length", Msg::ThreadEndLength.text()),
        ("up_to", Msg::ThreadExtentUpTo.text()),
    ];
    if tapered {
        options.push(("taper_useful", Msg::ThreadExtentTaperUseful.text()));
    }
    let mut pick = None;
    let shown = options
        .iter()
        .find(|(k, _)| *k == current)
        .map_or("", |(_, l)| l);
    let mut changed = ui
        .horizontal_top(|ui| {
            let w = (ui.available_width() * LABEL_SHARE).floor();
            ui.allocate_ui_with_layout(
                egui::vec2(w, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(w);
                    ui.spacing_mut().combo_width = w - 4.0;
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    controls::dropdown(ui, "thread-extent", shown, |ui| {
                        for (key, label) in &options {
                            if controls::choice_item(ui, current == *key, label) && current != *key
                            {
                                pick = Some(*key);
                            }
                        }
                    })
                    .on_hover_text(Msg::ThreadEndAt.text());
                },
            );
            ui.vertical(|ui| add(ui, params)).inner
        })
        .inner;
    let Some(key) = pick else {
        return changed;
    };
    changed = true;
    match key {
        "length" => {
            remove(params, "up_to_face");
            let typed = !text_of(params, "length").trim().is_empty();
            set(
                params,
                "extent",
                json!(if typed { "length" } else { "full" }),
            );
        }
        other => {
            remove(params, "length");
            if other != "up_to" {
                remove(params, "up_to_face");
            }
            set(params, "extent", json!(other));
        }
    }
    changed
}

/// Representation and, modelled, the profile of the threads, in one list (lot K2,
/// R-2058): « Drawn », « Modelled », « Modelled, mean of the tolerance », « Modelled,
/// 3D printing ». Writes `representation` and `profile`; the preference gives the
/// representation of a new thread (`default`).
pub(super) fn representation_row(ui: &mut Ui, params: &mut Json, default: &str, tip: &str) -> bool {
    let mut changed = false;
    // Valeur montrée = valeur écrite (R-006) : la préférence s'écrit dès l'ouverture, et
    // le profil de base d'un filetage modélisé aussi.
    if params.get("representation").is_none_or(Json::is_null) {
        set(params, "representation", json!(default));
        changed = true;
    }
    let modeled = text_of(params, "representation") == "modeled";
    if modeled && params.get("profile").is_none_or(Json::is_null) {
        set(params, "profile", json!("basic"));
        changed = true;
    }
    let current = if modeled {
        match text_of(params, "profile").as_str() {
            "mean" => "mean",
            "print" => "print",
            _ => "basic",
        }
    } else {
        "cosmetic"
    };
    let options = [
        ("cosmetic", Msg::ReprDrawnShort.text()),
        ("basic", Msg::ReprModeledShort.text()),
        ("mean", Msg::ReprModeledMean.text()),
        ("print", Msg::ReprModeledPrint.text()),
    ];
    let shown = options
        .iter()
        .find(|(k, _)| *k == current)
        .map_or("", |(_, l)| l);
    let mut pick = None;
    row_with(
        ui,
        SHORT_LABEL_SHARE + 0.08,
        Msg::FieldRepresentation.text(),
        Some(tip),
        |ui| {
            controls::dropdown(ui, "thread-repr", shown, |ui| {
                for (key, label) in &options {
                    if controls::choice_item(ui, current == *key, label) {
                        pick = Some(*key);
                    }
                }
            })
            .on_hover_text(tip);
        },
    );
    match pick {
        Some(k) if k == current => {}
        Some("cosmetic") => {
            set(params, "representation", json!("cosmetic"));
            changed = true;
        }
        Some(profile) => {
            set(params, "representation", json!("modeled"));
            set(params, "profile", json!(profile));
            changed = true;
        }
        None => {}
    }
    changed
}

/// Tolerance class and hand on one line (the class only for standard sizes).
pub(super) fn class_and_hand(
    ui: &mut Ui,
    params: &mut Json,
    classes: Option<(&[(&str, &str)], &str)>,
) -> bool {
    let hands = [
        ("right", Msg::HandRight.text()),
        ("left", Msg::HandLeft.text()),
    ];
    // Une seule ligne, même étroite (barre de défilement) : les listes se tronquent.
    ui.horizontal(|ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        let mut changed = false;
        if let Some((opts, default)) = classes {
            ui.spacing_mut().combo_width = 40.0;
            controls::muted(ui, Msg::FieldClass.text());
            changed |= combo_bare(
                ui,
                "thread-class",
                params,
                "tolerance_class",
                opts,
                default,
                Msg::ComboChoose,
            );
            ui.add_space(4.0);
        }
        ui.spacing_mut().combo_width = 64.0;
        controls::muted(ui, Msg::FieldHand.text());
        changed |= combo_bare(
            ui,
            "thread-hand",
            params,
            "hand",
            &hands,
            "right",
            Msg::ComboChoose,
        );
        changed
    })
    .inner
}

#[cfg(test)]
thread_local! {
    /// Top and bottom (screen pixels) of the last thread form painted, for the test that
    /// the tallest dialog fits in 1000 px (R-2058).
    pub(crate) static FORM_EXTENT: std::cell::Cell<(f32, f32)> =
        const { std::cell::Cell::new((0.0, 0.0)) };
}

#[cfg(test)]
thread_local! {
    /// Height reached at each section of the last thread form painted (tests only).
    pub(crate) static FORM_MARKS: std::cell::RefCell<Vec<(&'static str, f32)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Records where the thread form starts and ends (tests only).
pub(super) fn record_extent(_ui: &Ui) {
    #[cfg(test)]
    {
        let r = _ui.min_rect();
        FORM_EXTENT.with(|c| c.set((r.top(), r.bottom())));
        mark(_ui, "end");
    }
}

/// Records the height reached at a section of the thread form (tests only).
pub(super) fn mark(_ui: &Ui, _name: &'static str) {
    #[cfg(test)]
    FORM_MARKS.with(|m| {
        let mut m = m.borrow_mut();
        if _name == "start" {
            m.clear();
        }
        m.push((_name, _ui.min_rect().bottom()));
    });
}
