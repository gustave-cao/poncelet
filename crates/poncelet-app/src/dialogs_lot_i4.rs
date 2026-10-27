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

/// Value field with a tooltip over its label and input; `true` when the value changed.
fn field(ui: &mut Ui, doc: &Document, key: &str, label: Msg, tip: Msg, params: &mut Json) -> bool {
    let r = ui.scope(|ui| expr(ui, doc, "design.thread", key, label, params));
    r.response.on_hover_text(tip.text());
    r.inner
}

/// Muted « empty: value » line under an empty field.
fn empty_default(ui: &mut Ui, params: &Json, key: &str, value: &str) {
    if text_of(params, key).trim().is_empty() {
        controls::muted(ui, Msg::ThreadEmptyDefault.fmt(&[&value]));
    }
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
        changed |= field(
            ui,
            doc,
            "length",
            Msg::FieldTapLength,
            Msg::TipTapLength,
            params,
        );
        if let Some((t, _)) = depths {
            empty_default(ui, params, "length", &mm(t));
        }
    }
    changed |= field(
        ui,
        doc,
        "hole_depth",
        Msg::FieldDrillDepth,
        Msg::TipDrillDepth,
        params,
    );
    if let Some((_, d)) = depths {
        empty_default(ui, params, "hole_depth", &mm(d));
    }
    changed |= field(
        ui,
        doc,
        "hole_diameter",
        Msg::FieldTapDrillDiameter,
        Msg::TipDrillDiameter,
        params,
    );
    let Some(s) = spec else {
        return changed;
    };
    let auto = {
        let mut p = params.clone();
        remove(&mut p, "hole_diameter");
        drill_of(doc, &p, s)
    };
    empty_default(ui, params, "hole_diameter", &mm(auto));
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

/// Male dimensions (studs at points or on a planar face): stud length, threaded length,
/// entry chamfer, relief groove.
fn stud_dimensions(
    ui: &mut Ui,
    doc: &Document,
    params: &mut Json,
    spec: Option<&poncelet_core::threads::ThreadSpec>,
) -> bool {
    let mm = |v: f64| gustave_widgets::numfmt::mm(v, 2);
    let stud = spec.map(|s| poncelet_core::thread_multi::default_stud_length(s.major_mm));
    let mut changed = field(
        ui,
        doc,
        "stud_length",
        Msg::FieldStudLength,
        Msg::TipStudLength,
        params,
    );
    if let Some(l) = stud {
        empty_default(ui, params, "stud_length", &mm(l));
    }
    changed |= field(
        ui,
        doc,
        "length",
        Msg::FieldThreadedLength,
        Msg::TipThreadedLength,
        params,
    );
    changed |= field(
        ui,
        doc,
        "chamfer",
        Msg::FieldStudChamfer,
        Msg::TipStudChamfer,
        params,
    );
    changed |= field(
        ui,
        doc,
        "stud_relief",
        Msg::FieldStudRelief,
        Msg::TipStudRelief,
        params,
    );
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

/// Face dimensions: extent, start offset, runout, bring the face to size.
fn face_dimensions(
    ui: &mut Ui,
    params: &mut Json,
    cx: &mut FormCx<'_>,
    tapered: bool,
    face: Option<&ThreadFace>,
    spec: Option<&poncelet_core::threads::ThreadSpec>,
) -> bool {
    let doc = cx.doc;
    let mut extents = vec![
        ("full", Msg::ThreadExtentFull.text()),
        ("length", Msg::ThreadExtentLength.text()),
        ("up_to", Msg::ThreadExtentUpTo.text()),
    ];
    if tapered {
        extents.push(("taper_useful", Msg::ThreadExtentTaperUseful.text()));
    }
    let mut changed = ui
        .scope(|ui| {
            combo(
                ui,
                "thread-extent",
                Msg::FieldExtent,
                params,
                "extent",
                &extents,
                "full",
            )
        })
        .inner;
    let extent = text_of(params, "extent");
    // Lot J, J1 (R-1904) : la longueur filetée est le champ principal d'une face, aussi
    // en « Toute la face » (vide, la face entière) ; une valeur tapée passe l'étendue en
    // « Longueur », revenir à « Toute la face » l'efface.
    if changed && matches!(extent.as_str(), "" | "full") {
        remove(params, "length");
    }
    match params
        .get("extent")
        .and_then(Json::as_str)
        .unwrap_or("full")
    {
        "length" => {
            changed |= field(
                ui,
                doc,
                "length",
                Msg::FieldLength,
                Msg::TipThreadExtent,
                params,
            )
        }
        "full" => {
            changed |= field(
                ui,
                doc,
                "length",
                Msg::FieldLength,
                Msg::TipThreadExtent,
                params,
            );
            if text_of(params, "length").trim().is_empty() {
                empty_default(ui, params, "length", Msg::ThreadExtentFull.text());
            } else {
                set(params, "extent", json!("length"));
                changed = true;
            }
        }
        "up_to" => {
            changed |= element_picker(
                ui,
                cx,
                Msg::FieldUpTo,
                params,
                "up_to_face",
                PickedKind::Face,
            )
        }
        _ => {}
    }
    changed |= field(
        ui,
        doc,
        "start_offset",
        Msg::FieldStartOffset,
        Msg::TipStartOffset,
        params,
    );
    changed |= field(ui, doc, "runout", Msg::FieldRunout, Msg::TipRunout, params);
    changed |= sizing_option(ui, params, spec, face);
    changed
}

/// The thread dialog (`design.thread`), lot I4 layout.
pub(super) fn thread_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let op = "design.thread";
    lot_h2::reset_on_open(ui, cx.editing);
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
    group_title(ui, Msg::GroupThreadWhere.text());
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
            controls::muted(
                ui,
                Msg::ThreadFaceMeasure.fmt(&[&shown_mm(f.diameter_mm), &what]),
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
        let mut pick = None;
        ui.horizontal_wrapped(|ui| {
            if controls::choice(ui, !male, Msg::ThreadKindFemaleChoice.text())
                .on_hover_text(Msg::ThreadKindFemaleTip.text())
                .clicked()
            {
                pick = Some(false);
            }
            if controls::choice(ui, male, Msg::ThreadKindMaleChoice.text())
                .on_hover_text(Msg::ThreadKindMaleTip.text())
                .clicked()
            {
                pick = Some(true);
            }
        });
        match pick {
            Some(true) if !male => {
                set(params, "kind", json!("external"));
                changed = true;
            }
            Some(false) if male => {
                for k in ["kind", "stud_length", "stud_relief"] {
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
    } else if let Some(f) = face {
        let what = if f.internal {
            Msg::ThreadKindFemaleChoice
        } else {
            Msg::ThreadKindMaleChoice
        };
        controls::muted(ui, Msg::ThreadKindOfFace.fmt(&[&what.text()]));
    }
    let male = choose && is_male(params);
    let kind = face.map(|f| f.internal).or_else(|| choose.then_some(!male));
    // ---------------------------------------------------------------- Filetage
    group_title(ui, Msg::GroupThreadWhat.text());
    changed |= lot_e::mode_switch(ui, params, kind, face.as_ref());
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
    let internal = kind.unwrap_or(false);
    let spec = dialog_spec(doc, params, internal);
    changed |= thread_dimensions(ui, doc, params, spec.as_ref(), internal);
    changed |= lot_e::custom_extras(ui, doc, params);
    let spec = dialog_spec(doc, params, internal);
    let family = family_of_designation(&text_of(params, "designation"));
    if let Some(f) = family {
        let classes: Vec<&str> = f
            .classes(internal)
            .iter()
            .copied()
            .filter(|c| !c.is_empty())
            .collect();
        if !classes.is_empty() {
            let opts: Vec<(&str, &str)> = classes.iter().map(|c| (*c, *c)).collect();
            changed |= combo(
                ui,
                "thread-class",
                Msg::FieldClass,
                params,
                "tolerance_class",
                &opts,
                f.default_class(internal),
            );
        }
    }
    let hands = [
        ("right", Msg::HandRight.text()),
        ("left", Msg::HandLeft.text()),
    ];
    changed |= combo(
        ui,
        "thread-hand",
        Msg::FieldHand,
        params,
        "hand",
        &hands,
        "right",
    );
    // ---------------------------------------------------------------- Dimensions
    group_title(ui, Msg::GroupThreadDimensions.text());
    changed |= hole_prefix(params);
    let faces_threaded = face.is_some() || !lot_e::thread_extra_faces(params).is_empty();
    if faces_threaded {
        let tapered = family.is_some_and(Family::tapered);
        changed |= face_dimensions(ui, params, cx, tapered, face.as_ref(), spec.as_ref());
        changed |= lot_e::per_face_sizes(ui, params, cx, face.as_ref());
    }
    if male && (planar || has_points(params)) {
        changed |= stud_dimensions(ui, doc, params, spec.as_ref());
        if !has_points(params) {
            lot_j3::stud_support_note(ui, doc, params, spec.as_ref());
        }
    } else if has_points(params) {
        changed |= tap_dimensions(ui, doc, params, spec.as_ref());
    }
    lot_j3::thread_through_note(ui, cx.through_holes);
    // ---------------------------------------------------------------- Représentation
    group_title(ui, Msg::GroupThreadRepresentation.text());
    let default = if cx.editing.is_some() {
        "cosmetic"
    } else if modeled_by_default() {
        "modeled"
    } else {
        "cosmetic"
    };
    // Valeur montrée = valeur écrite (R-006) : la préférence s'écrit dès l'ouverture.
    if params.get("representation").is_none_or(Json::is_null) {
        set(params, "representation", json!(default));
        changed = true;
    }
    let modeled = text_of(params, "representation") == "modeled";
    let mut pick = None;
    ui.horizontal_wrapped(|ui| {
        if controls::choice(ui, modeled, Msg::ReprModeledLong.text())
            .on_hover_text(Msg::TipReprModeled.text())
            .clicked()
        {
            pick = Some("modeled");
        }
        if controls::choice(ui, !modeled, Msg::ReprCosmeticLong.text())
            .on_hover_text(Msg::TipReprCosmetic.text())
            .clicked()
        {
            pick = Some("cosmetic");
        }
    });
    if let Some(r) = pick
        && text_of(params, "representation") != r
    {
        set(params, "representation", json!(r));
        changed = true;
    }
    if cx.editing.is_none() {
        let shown = if modeled_by_default() {
            Msg::PrefThreadModeled
        } else {
            Msg::PrefThreadCosmetic
        };
        controls::muted(
            ui,
            Msg::ThreadReprDefault.fmt(&[&shown.text().to_lowercase()]),
        );
    }
    if text_of(params, "representation") == "modeled" {
        if faces_threaded {
            changed |= field(
                ui,
                doc,
                "chamfer",
                Msg::FieldChamfer,
                Msg::TipFaceChamfer,
                params,
            );
        }
        let profiles = [
            ("basic", Msg::ProfileBasic.text()),
            ("mean", Msg::ProfileMean.text()),
            ("print", Msg::ProfilePrint.text()),
        ];
        changed |= combo(
            ui,
            "thread-profile",
            Msg::FieldThreadProfile,
            params,
            "profile",
            &profiles,
            "basic",
        );
        if text_of(params, "profile") == "print" {
            changed |= expr(ui, doc, op, "clearance", Msg::FieldClearance, params);
            // Bouton d'étalonnage juste sous le jeu, l'aide ensuite (lot J3, ENV4-4).
            if Button::new(Msg::PrintCalibrate.text())
                .ghost()
                .height(22.0)
                .show(ui)
                .on_hover_text(Msg::TipPrintCalibrate.text())
                .clicked()
            {
                let size = spec
                    .as_ref()
                    .filter(|s| s.taper.is_none() && s.family != Family::Custom)
                    .map(|s| s.row_name());
                CALIBRATION_SIZE.with(|c| *c.borrow_mut() = size);
                cx.requests
                    .push(ShellRequest::NewDocument(Some(NEW_THREAD_CALIBRATION)));
            }
            controls::muted(ui, Msg::PrintClearanceHelp.text());
        }
    }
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
    if faces_threaded {
        changed |= checkbox(ui, Msg::FieldReverse, params, "reverse", false);
    }
    changed |= lot_e::pairing_section(
        ui,
        doc,
        params,
        cx.editing,
        kind,
        spec.as_ref(),
        face.as_ref(),
    );
    changed
}
