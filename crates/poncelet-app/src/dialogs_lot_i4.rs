//! Thread dialog, doc 19 lot I4 (R-1851 to R-1857): named sections (« Where »,
//! « Thread », « Dimensions », « Representation »), male or female thread with the same
//! tool, modelled by default (user preference), drill check, kept cone, and the help for
//! the radial clearance of 3D printing (calibration part).
//!
//! Conception (français) : ADR-0025. Le dialogue garde un seul jeu de paramètres pour
//! `design.thread`. Le type n'est demandé que lorsque la géométrie ne le dit pas
//! (points seuls, face plane) : `kind = "external"` fait des tiges filetées (longueur
//! `stud_length`, chanfrein `chamfer`, gorge `stud_relief`), son absence des taraudages.
//! Sur une face cylindrique ou conique, le type vient de la face et `kind` est retiré.
//! La représentation par défaut est une préférence de l'utilisateur (modélisée par
//! défaut), appliquée à l'ouverture d'un nouveau filetage, jamais à l'édition.

use super::*;
use gustave_widgets::Icon;
use gustave_widgets::icon_choice::{IconOption, icon_choice};
use std::cell::Cell;

/// Workspace key of the default thread representation (`modeled` / `cosmetic`).
pub(crate) const THREAD_REPR_KEY: &str = "poncelet.thread_representation";

/// Workbench command building the thread calibration part in a new document.
pub(crate) const NEW_THREAD_CALIBRATION: &str = "ui.new.thread_calibration";

thread_local! {
    /// Default representation of new threads: modelled (`true`) or drawn.
    static MODELED_DEFAULT: Cell<bool> = const { Cell::new(true) };
    /// Thread size asked for the next calibration part (the dialog's designation).
    static CALIBRATION_SIZE: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// Clearances of the calibration part built by the session tests (fewer than the
    /// default, to keep them short).
    pub(crate) static TEST_CLEARANCES: std::cell::RefCell<Option<Vec<f64>>> =
        const { std::cell::RefCell::new(None) };
}

/// `true` when new threads are modelled by default (preference, R-1852).
pub(crate) fn modeled_by_default() -> bool {
    MODELED_DEFAULT.with(Cell::get)
}

/// Sets the default representation of new threads.
pub(crate) fn set_modeled_by_default(on: bool) {
    MODELED_DEFAULT.with(|c| c.set(on));
}

/// Writes the preference in the workspace state.
pub(crate) fn save_preference(workspace: &mut std::collections::BTreeMap<String, String>) {
    let v = if modeled_by_default() {
        "modeled"
    } else {
        "cosmetic"
    };
    workspace.insert(THREAD_REPR_KEY.into(), v.into());
}

/// Reads the preference from the workspace state (absent: modelled).
pub(crate) fn load_preference(workspace: &std::collections::BTreeMap<String, String>) {
    match workspace.get(THREAD_REPR_KEY).map(String::as_str) {
        Some("cosmetic") => set_modeled_by_default(false),
        Some("modeled") => set_modeled_by_default(true),
        _ => {}
    }
}

/// « Threads » section of the preferences dialog; `true` when the choice changed.
pub(crate) fn preferences_ui(ui: &mut Ui) -> bool {
    controls::section_header(ui, Msg::PrefsThreads.text());
    field_label(ui, Msg::PrefThreadDefault.text());
    let modeled = modeled_by_default();
    let mut pick = None;
    ui.horizontal_wrapped(|ui| {
        if controls::choice(ui, modeled, Msg::PrefThreadModeled.text())
            .on_hover_text(Msg::TipReprModeled.text())
            .clicked()
        {
            pick = Some(true);
        }
        if controls::choice(ui, !modeled, Msg::PrefThreadCosmetic.text())
            .on_hover_text(Msg::TipReprCosmetic.text())
            .clicked()
        {
            pick = Some(false);
        }
    });
    controls::muted(ui, Msg::PrefThreadHelp.text());
    match pick {
        Some(v) if v != modeled => {
            set_modeled_by_default(v);
            true
        }
        _ => false,
    }
}

/// Takes the thread size asked for the calibration part (`M8` when none).
pub(crate) fn take_calibration_size() -> String {
    CALIBRATION_SIZE
        .with(|c| c.borrow_mut().take())
        .unwrap_or_else(|| "M8".into())
}

/// Steps of the calibration part (`core.batch`), names in the interface language.
pub(crate) fn calibration_batch(designation: &str) -> Option<Json> {
    use poncelet_core::thread_calibration::{
        Calibration, CalibrationNames, DEFAULT_CLEARANCES, calibration_steps,
    };
    let prefix = |op: &str, en: &str| {
        crate::default_names::default_name_prefix(op)
            .unwrap_or(en)
            .to_string()
    };
    let names = CalibrationNames {
        nuts: Msg::CalibrationNuts.text().into(),
        studs: Msg::CalibrationStuds.text().into(),
        sketch: prefix("design.sketch.create", "Sketch"),
        hole: prefix("design.hole", "Hole"),
        thread: prefix("design.thread", "Thread"),
        engraving: Msg::CalibrationEngraving.text().into(),
    };
    #[cfg(test)]
    let clearances = TEST_CLEARANCES
        .with(|c| c.borrow().clone())
        .unwrap_or_else(|| DEFAULT_CLEARANCES.to_vec());
    #[cfg(not(test))]
    let clearances = DEFAULT_CLEARANCES.to_vec();
    let make = |d: &str| {
        calibration_steps(&Calibration {
            designation: d.into(),
            clearances: clearances.clone(),
            engrave: true,
            names: names.clone(),
        })
    };
    let steps = make(designation).or_else(|_| make("M8")).ok()?;
    Some(json!({"steps": steps, "label": Msg::NewThreadCalibration.text()}))
}

/// Value field with a tooltip over its label and input, the label beside the field (lot
/// K2); `true` when the value changed.
fn field(ui: &mut Ui, doc: &Document, key: &str, label: Msg, tip: Msg, params: &mut Json) -> bool {
    lot_k2::value_row(ui, doc, key, label, tip, params, None)
}

/// [`field`] whose empty value stands for `value` (« vide : value » in the field).
fn field_or(
    ui: &mut Ui,
    doc: &Document,
    key: &str,
    label: Msg,
    tip: Msg,
    params: &mut Json,
    value: Option<&str>,
) -> bool {
    let hint = value.map(lot_k2::empty_is);
    lot_k2::value_row(ui, doc, key, label, tip, params, hint.as_deref())
}

/// `true` when the thread is male (`kind` external, or a stud length).
pub(crate) fn is_male(params: &Json) -> bool {
    matches!(text_of(params, "kind").as_str(), "external" | "male")
        || params.get("stud_length").is_some_and(|v| !v.is_null())
}

/// `true` when the dialog lists points.
fn has_points(params: &Json) -> bool {
    params
        .get("points")
        .and_then(Json::as_array)
        .is_some_and(|l| !l.is_empty())
}

/// Drill of the holes made at points (mm): typed, else the tap drill (raised by the
/// clearance on the flanks with the 3D printing profile, as the core does).
fn drill_of(doc: &Document, params: &Json, spec: &poncelet_core::threads::ThreadSpec) -> f64 {
    if let Some((d, _)) = base_value(doc, params, "hole_diameter") {
        return d;
    }
    let print =
        text_of(params, "representation") == "modeled" && text_of(params, "profile") == "print";
    if !print {
        return spec.tap_drill_mm;
    }
    let c = base_value(doc, params, "clearance")
        .map(|v| v.0)
        .unwrap_or(0.1)
        .max(0.0);
    let beta = (0.5 * spec.angle_deg()).to_radians();
    spec.tap_drill_mm
        .max(spec.minor_diameter_mm() + 2.0 * c / beta.sin().max(1e-3))
}

/// Hole name prefix of the holes made at points, in the interface language.
fn hole_prefix(params: &mut Json) -> bool {
    let prefix = has_points(params)
        .then(|| crate::default_names::default_name_prefix("design.hole"))
        .flatten();
    match prefix {
        Some(p) if text_of(params, "hole_prefix") != p => {
            set(params, "hole_prefix", json!(p));
            true
        }
        None if params.get("hole_prefix").is_some_and(|v| !v.is_null()) => {
            remove(params, "hole_prefix");
            true
        }
        _ => false,
    }
}

/// Female dimensions at points: tapped length, drill depth and diameter, drill check.
fn tap_dimensions(
    ui: &mut Ui,
    doc: &Document,
    params: &mut Json,
    spec: Option<&poncelet_core::threads::ThreadSpec>,
) -> bool {
    let mm = |v: f64| gustave_widgets::numfmt::mm(v, 2);
    let len = |p: &Json, k: &str| base_value(doc, p, k).map(|v| v.0);
    let depths = spec.map(|s| {
        poncelet_core::thread_multi::point_depths(s.major_mm, s.pitch_mm, len(params, "length"))
    });
    let mut changed = false;
    if text_of(params, "extent") != "length" {
        changed |= field_or(
            ui,
            doc,
            "length",
            Msg::FieldTapLength,
            Msg::TipTapLength,
            params,
            depths.map(|(t, _)| mm(t)).as_deref(),
        );
    }
    changed |= field_or(
        ui,
        doc,
        "hole_depth",
        Msg::FieldDrillDepth,
        Msg::TipDrillDepth,
        params,
        depths.map(|(_, d)| mm(d)).as_deref(),
    );
    let auto = spec.map(|s| {
        let mut p = params.clone();
        remove(&mut p, "hole_diameter");
        drill_of(doc, &p, s)
    });
    changed |= field_or(
        ui,
        doc,
        "hole_diameter",
        Msg::FieldTapDrillDiameter,
        Msg::TipDrillDiameter,
        params,
        auto.map(mm).as_deref(),
    );
    let (Some(s), Some(auto)) = (spec, auto) else {
        return changed;
    };
    // Diamètre saisi hors des diamètres acceptés : dit, avec le retour au taraudage
    // (R-1854) ; le cœur le refuse aussi (`thread.size_mismatch`).
    if let Some((d, _)) = base_value(doc, params, "hole_diameter") {
        let class = text_of(params, "tolerance_class");
        let class = if class.is_empty() {
            s.family.default_class(true).to_string()
        } else {
            class
        };
        let (lo, hi) = poncelet_core::threads::check::accepted_diameters(s, true, &class)
            .first()
            .copied()
            .unwrap_or((s.minor_diameter_mm(), s.tap_drill_mm));
        let modeled = text_of(params, "representation") == "modeled";
        let nominal = !modeled && (d - s.major_mm).abs() <= 1e-3;
        let off = if d < lo - 1e-3 {
            Some(Msg::ThreadDrillTooSmall)
        } else if d > hi + 1e-3 && !nominal {
            Some(Msg::ThreadDrillTooLarge)
        } else {
            None
        };
        if let Some(what) = off {
            let warn = gustave_widgets::style::theme(ui.ctx()).palette.warning;
            controls::colored(
                ui,
                Msg::ThreadDrillOff.fmt(&[
                    &what.text(),
                    &s.row_name(),
                    &shown_mm(lo),
                    &shown_mm(hi),
                ]),
                warn,
            );
            if Button::new(&Msg::ThreadDrillUseTap.fmt(&[&shown_mm(auto)]))
                .ghost()
                .height(22.0)
                .show(ui)
                .clicked()
            {
                remove(params, "hole_diameter");
                changed = true;
            }
        }
    }
    if let Some((thread, drill)) = depths {
        let drill = len(params, "hole_depth").unwrap_or(drill);
        let dia = drill_of(doc, params, s);
        controls::muted(
            ui,
            Msg::ThreadTapSummary.fmt(&[&mm(dia), &mm(drill), &mm(thread)]),
        );
    }
    changed
}

/// Male dimensions (studs at points or on a planar face): stud length and threaded
/// length (the latter only when no face is threaded too: one field for one value, lot
/// K2). The chamfer and the groove are in « Ends ».
fn stud_dimensions(
    ui: &mut Ui,
    doc: &Document,
    params: &mut Json,
    spec: Option<&poncelet_core::threads::ThreadSpec>,
    with_length: bool,
) -> bool {
    let mm = |v: f64| gustave_widgets::numfmt::mm(v, 2);
    let stud = spec.map(|s| poncelet_core::thread_multi::default_stud_length(s.major_mm));
    let mut changed = field_or(
        ui,
        doc,
        "stud_length",
        Msg::FieldStudLength,
        Msg::TipStudLength,
        params,
        stud.map(mm).as_deref(),
    );
    if with_length {
        changed |= field(
            ui,
            doc,
            "length",
            Msg::FieldThreadedLength,
            Msg::TipThreadedLengthK2,
            params,
        );
    }
    // Une tige garde la longueur saisie : l'étendue « Longueur » suit le champ.
    let wants_length = params.get("length").is_some_and(|v| !v.is_null());
    if wants_length && text_of(params, "extent") != "length" {
        set(params, "extent", json!("length"));
        changed = true;
    }
    if let Some(s) = spec {
        let l = base_value(doc, params, "stud_length")
            .map(|v| v.0)
            .or(stud)
            .unwrap_or(0.0);
        let summary = if has_points(params) {
            Msg::ThreadStudSummary
        } else {
            Msg::ThreadStudSummaryFace
        };
        controls::muted(ui, summary.fmt(&[&mm(s.major_mm), &mm(l)]));
    }
    changed
}

/// Face dimensions: where the thread ends, start offset, bring the face to size (the
/// runout is in « Ends », lot K2).
fn face_dimensions(
    ui: &mut Ui,
    params: &mut Json,
    cx: &mut FormCx<'_>,
    tapered: bool,
    face: Option<&ThreadFace>,
    spec: Option<&poncelet_core::threads::ThreadSpec>,
) -> bool {
    let doc = cx.doc;
    // Lot K2 (R-2056) : un seul choix « Fin du filet » ; « À une longueur » couvre la
    // face entière (champ vide) et la longueur tapée (lot J1, R-1904).
    let extent = params
        .get("extent")
        .and_then(Json::as_str)
        .unwrap_or("full")
        .to_string();
    let full = Msg::ThreadExtentFull.text();
    let mut changed =
        lot_k2::extent_choice(ui, params, tapered, |ui, params| match extent.as_str() {
            "length" | "full" => {
                let hint = (extent == "full").then(|| lot_k2::empty_is(full));
                let r = ui.scope(|ui| {
                    expr_bare(
                        ui,
                        doc,
                        "design.thread",
                        "length",
                        Msg::FieldLength,
                        params,
                        hint.as_deref(),
                    )
                });
                r.response.on_hover_text(Msg::TipThreadLengthK2.text());
                r.inner
            }
            "taper_useful" => {
                controls::muted(ui, Msg::ThreadExtentTaperUseful.text());
                false
            }
            _ => false,
        });
    if extent == "full" && !text_of(params, "length").trim().is_empty() {
        set(params, "extent", json!("length"));
        changed = true;
    }
    if extent == "up_to" {
        changed |= element_picker(
            ui,
            cx,
            Msg::FieldUpTo,
            params,
            "up_to_face",
            PickedKind::Face,
        );
    }
    changed |= field_or(
        ui,
        doc,
        "start_offset",
        Msg::FieldStartOffset,
        Msg::TipStartOffset,
        params,
        Some(Msg::ThreadStartAtEnd.text()),
    );
    changed |= sizing_option(ui, params, spec, face);
    changed
}

/// The thread dialog (`design.thread`), lot I4 layout.
pub(super) fn thread_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let op = "design.thread";
    lot_h2::reset_on_open(ui, cx.editing);
    // Lot K2 (R-2058) : lignes un peu plus serrées, pour tenir sur un écran de 1000 px.
    ui.spacing_mut().item_spacing.y = 4.0;
    let mut changed = false;
    // Un filetage personnalisé n'a pas de classe de tolérance normalisée : une classe
    // restée de la taille précédente (écrite par sa liste) serait refusée par le cœur.
    if params.get("standard").and_then(Json::as_str) == Some("custom")
        && params.get("tolerance_class").is_some_and(|c| !c.is_null())
    {
        remove(params, "tolerance_class");
        changed = true;
    }
    // Représentation écrite dès l'ouverture (lot J3, FIL4-2) : les propositions et la
    // mise aux cotes en dépendent.
    if params.get("representation").is_none_or(Json::is_null) {
        let edit = cx.editing.is_some() || lot_j3::edited_name(doc, params, op).is_some();
        let default = if !edit && modeled_by_default() {
            "modeled"
        } else {
            "cosmetic"
        };
        set(params, "representation", json!(default));
        changed = true;
    }
    // ---------------------------------------------------------------- Où
    lot_k2::mark(ui, "start");
    // Lot K2 (R-2058) : la sélection ouvre le dialogue sans titre de section (les
    // sections suivent : Type et taille, Longueur, Extrémités, Impression 3D).
    changed |= lot_e::selection(ui, params, cx);
    let face_name = text_of(params, "face");
    let planar = !face_name.is_empty()
        && matches!(cx.thread_face, Some(Err(_)))
        && poncelet_core::thread_stud::is_planar_face(doc, &face_name, &text_of(params, "target"));
    let face = match &cx.thread_face {
        Some(Ok(f)) => {
            let mut what = if f.internal {
                Msg::ThreadInternal.text().to_string()
            } else {
                Msg::ThreadExternal.text().to_string()
            };
            if f.tapered() {
                what = format!(
                    "{what}, {}",
                    Msg::ThreadTapered.fmt(&[&gustave_widgets::numfmt::fixed(1.0 / f.taper, 1)])
                );
            }
            // Lot K2 (R-2058) : mesure et type en une ligne.
            let kind = if f.internal {
                Msg::ThreadKindFemaleWord
            } else {
                Msg::ThreadKindMaleWord
            };
            controls::muted(
                ui,
                Msg::ThreadFaceMeasureKind.fmt(&[&shown_mm(f.diameter_mm), &what, &kind.text()]),
            );
            Some(*f)
        }
        Some(Err(e)) if !planar => {
            // Raison en clair, face nommée (revue doc 19, lot H2, R-1554).
            let name = single_listed_name(params, "face").unwrap_or_else(|| face_name.clone());
            controls::colored(
                ui,
                lot_h2::face_refused_line(&name, e),
                gustave_widgets::style::theme(ui.ctx()).palette.warning,
            );
            None
        }
        _ => None,
    };
    // Type : demandé quand la géométrie ne le dit pas (points seuls, face plane).
    let choose = planar || (face.is_none() && lot_e::points_only(params));
    changed |= lot_j3::male_on_new_planar_face(ui, params, cx.editing, planar);
    // `kind` contraire à la face seulement (lot J3, FIL4-4 : un `kind` égal à celui de
    // la face reste, sans modification fantôme à l'édition).
    if let Some(f) = face
        && let Some(k) = params.get("kind").and_then(Json::as_str)
        && (k == "internal") != f.internal
    {
        remove(params, "kind");
        changed = true;
    }
    if face.is_some()
        && params.get("stud_length").is_some_and(|k| !k.is_null())
        && !has_points(params)
    {
        remove(params, "stud_length");
        changed = true;
    }
    if choose {
        field_label(ui, Msg::FieldThreadKindI4.text());
        let male = is_male(params);
        // Tuiles à icônes (lot K4) : taraudage (femelle) ou tige filetée (mâle).
        let tiles = [
            IconOption::new(
                false,
                Icon::ThreadInternal,
                Msg::ThreadKindFemaleChoice.text(),
            )
            .tip(Msg::ThreadKindFemaleTip.text()),
            IconOption::new(true, Icon::ThreadExternal, Msg::ThreadKindMaleChoice.text())
                .tip(Msg::ThreadKindMaleTip.text()),
        ];
        let pick = icon_choice(ui, "thread_kind", Some(male), &tiles);
        match pick {
            Some(true) if !male => {
                set(params, "kind", json!("external"));
                changed = true;
            }
            Some(false) if male => {
                for k in ["kind", "stud_length", "stud_relief", "relief"] {
                    remove(params, k);
                }
                changed = true;
            }
            _ => {}
        }
        if planar {
            if is_male(params) {
                controls::muted(ui, Msg::ThreadPlanarStud.text());
            } else {
                controls::colored(
                    ui,
                    Msg::ThreadPlanarNeedsMale.text(),
                    gustave_widgets::style::theme(ui.ctx()).palette.warning,
                );
            }
        }
    }
    let male = choose && is_male(params);
    let kind = face.map(|f| f.internal).or_else(|| choose.then_some(!male));
    // ---------------------------------------------------------------- Type et taille
    // Lot K2 (R-2056) : sections dans l'ordre Type et taille → Longueur → Extrémités →
    // Profil et impression 3D ; « Normalisé / Personnalisé » n'est plus un choix à part,
    // la liste des familles le propose déjà (un seul contrôle pour une même valeur).
    lot_k2::mark(ui, "where");
    group_title(ui, Msg::GroupThreadTypeSize.text());
    // Tailles normalisées proposées : sans objet en personnalisé (R-1560).
    if !is_custom_thread(params) {
        changed |= thread_suggestions(ui, doc, params, cx.editing, face.as_ref());
    }
    changed |= family_and_size_with(
        ui,
        params,
        "thread",
        "designation",
        kind,
        face.as_ref(),
        true,
    );
    lot_k2::fit_note(ui, params, face.as_ref());
    let internal = kind.unwrap_or(false);
    let spec = dialog_spec(doc, params, internal);
    changed |= thread_dimensions(ui, doc, params, spec.as_ref(), internal);
    changed |= lot_e::custom_extras(ui, doc, params);
    let spec = dialog_spec(doc, params, internal);
    let family = family_of_designation(&text_of(params, "designation"));
    let opts: Vec<(&str, &str)> = family
        .map(|f| {
            f.classes(internal)
                .iter()
                .copied()
                .filter(|c| !c.is_empty())
                .map(|c| (c, c))
                .collect()
        })
        .unwrap_or_default();
    let classes = family
        .filter(|_| !opts.is_empty())
        .map(|f| (opts.as_slice(), f.default_class(internal)));
    changed |= lot_k2::class_and_hand(ui, params, classes);
    changed |= representation_choice(ui, params, cx.editing.is_some());
    if spec.as_ref().is_some_and(|s| s.taper.is_some()) && !face.is_some_and(|f| f.tapered()) {
        changed |= checkbox(ui, Msg::FieldCreateTaper, params, "create_taper", false);
    }
    // Cône hors norme : dit, avec « Conserver le cône modélisé » (R-1855).
    if let (Some(s), Some(f)) = (spec.as_ref(), face)
        && let Some(t) = s.taper
        && f.tapered()
    {
        let off = (f.taper - t.ratio).abs() > 0.1 * t.ratio;
        let keep = params.get("keep_cone").and_then(Json::as_bool) == Some(true);
        if off || keep {
            if off {
                let ratio = |r: f64| format!("1:{}", gustave_widgets::numfmt::fixed(1.0 / r, 1));
                controls::colored(
                    ui,
                    Msg::ThreadConeOff.fmt(&[&ratio(f.taper), &s.row_name(), &ratio(t.ratio)]),
                    gustave_widgets::style::theme(ui.ctx()).palette.warning,
                );
            }
            changed |= ui
                .scope(|ui| checkbox(ui, Msg::FieldKeepCone, params, "keep_cone", false))
                .inner;
        }
    }
    // ---------------------------------------------------------------- Longueur
    lot_k2::mark(ui, "type");
    group_title(ui, Msg::GroupThreadLength.text());
    changed |= hole_prefix(params);
    let faces_threaded = face.is_some() || !lot_e::thread_extra_faces(params).is_empty();
    if faces_threaded {
        let tapered = family.is_some_and(Family::tapered);
        changed |= face_dimensions(ui, params, cx, tapered, face.as_ref(), spec.as_ref());
        changed |= lot_e::per_face_sizes(ui, params, cx, face.as_ref());
    }
    let studs = male && (planar || has_points(params));
    if studs {
        changed |= stud_dimensions(ui, doc, params, spec.as_ref(), !faces_threaded);
        if !has_points(params) {
            lot_j3::stud_support_note(ui, doc, params, spec.as_ref());
        }
    } else if has_points(params) {
        changed |= tap_dimensions(ui, doc, params, spec.as_ref());
    }
    if faces_threaded {
        changed |= checkbox(ui, Msg::FieldReverse, params, "reverse", false);
    }
    lot_j3::thread_through_note(ui, cx.through_holes);
    // ---------------------------------------------------------------- Extrémités
    lot_k2::mark(ui, "length");
    if faces_threaded || studs || has_points(params) {
        let points_female = !faces_threaded && !studs;
        changed |= lot_k2::ends_section(ui, doc, params, spec.as_ref(), internal, points_female);
    }
    // ---------------------------------------------------------------- Profil et impression 3D
    lot_k2::mark(ui, "ends");
    if text_of(params, "representation") == "modeled" {
        // Le profil se choisit avec la représentation (« Modélisé, impression 3D ») ;
        // la section ne porte que le jeu et la pièce d'étalonnage.
        if text_of(params, "profile") == "print" {
            group_title(ui, Msg::GroupThreadPrint.text());
            // Bouton d'étalonnage juste sous le jeu (lot J3, ENV4-4), sur la ligne de la
            // limite ; l'aide du jeu est dans l'infobulle du champ (lot K2, R-2058).
            let mut calibrate = false;
            changed |= lot_k2::clearance_field(ui, doc, params, spec.as_ref(), &mut calibrate);
            if calibrate {
                let size = spec
                    .as_ref()
                    .filter(|s| s.taper.is_none() && s.family != Family::Custom)
                    .map(|s| s.row_name());
                CALIBRATION_SIZE.with(|c| *c.borrow_mut() = size);
                cx.requests
                    .push(ShellRequest::NewDocument(Some(NEW_THREAD_CALIBRATION)));
            }
        }
    }
    lot_k2::mark(ui, "print");
    changed |= lot_e::pairing_section(
        ui,
        doc,
        params,
        cx.editing,
        kind,
        spec.as_ref(),
        face.as_ref(),
    );
    lot_k2::record_extent(ui);
    changed
}

/// « Modelled / Drawn » choice (in « Type and size »); the default of new threads (a
/// preference) is said in the tooltips.
fn representation_choice(ui: &mut Ui, params: &mut Json, editing: bool) -> bool {
    let default = if !editing && modeled_by_default() {
        "modeled"
    } else {
        "cosmetic"
    };
    let mut changed = false;
    let pref = if modeled_by_default() {
        Msg::PrefThreadModeled
    } else {
        Msg::PrefThreadCosmetic
    };
    let note = Msg::ThreadReprDefault.fmt(&[&pref.text().to_lowercase()]);
    let tip = format!(
        "{} : {}\n{} : {}\n{note}",
        Msg::ReprModeledShort.text(),
        Msg::TipReprModeled.text(),
        Msg::ReprDrawnShort.text(),
        Msg::TipReprCosmetic.text()
    );
    changed |= lot_k2::representation_row(ui, params, default, &tip);
    changed
}
