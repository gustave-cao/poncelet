//! Thread dialog, doc 19 lot E (R-1202 to R-1206): several faces and points, standard /
//! custom switch, custom limits and name, user library, « Pair with… ».
//!
//! Conception (français) : ADR-0023. Le dialogue garde un seul jeu de paramètres pour
//! l'opération `design.thread` : `face` (la première face), `faces` (les suivantes, un
//! nom ou `{face, designation, sizing}` quand le diamètre diffère), `points` (perçages
//! taraudés). L'état propre au dialogue (filetage choisi pour l'appariement, jeu, nom en
//! cours d'enregistrement) vit dans la mémoire temporaire d'egui, jamais dans les
//! paramètres envoyés au cœur.

use super::*;
use crate::thread_library::{self, SavedThread};
use poncelet_core::threads::{Hand, MatingThread, Thread, ThreadKind, ThreadSpec};

/// Names of the faces of `faces` (after the first face `face`), in order.
pub(crate) fn thread_extra_faces(params: &Json) -> Vec<String> {
    params
        .get("faces")
        .and_then(Json::as_array)
        .map(|l| l.iter().filter_map(item_face).collect())
        .unwrap_or_default()
}

fn item_face(v: &Json) -> Option<String> {
    match v {
        Json::String(s) => Some(s.clone()),
        Json::Object(m) => m.get("face").and_then(Json::as_str).map(String::from),
        _ => None,
    }
}

/// Point of `points` given by a picked element (sketch point, construction point,
/// vertex), `None` for another kind.
pub(crate) fn thread_point_of_pick(p: &Picked) -> Option<Json> {
    matches!(
        p.kind,
        PickedKind::SketchPoint | PickedKind::Point | PickedKind::Vertex
    )
    .then(|| json!(p.name))
}

/// `true` when the dialog has points and no face: a tapped hole only (internal).
pub(crate) fn points_only(params: &Json) -> bool {
    text_of(params, "face").is_empty()
        && thread_extra_faces(params).is_empty()
        && params
            .get("points")
            .and_then(Json::as_array)
            .is_some_and(|l| !l.is_empty())
}

/// All the faces of the dialog: `face` then `faces`.
fn all_faces(params: &Json) -> Vec<String> {
    let mut v = Vec::new();
    let f = text_of(params, "face");
    if !f.is_empty() {
        v.push(f);
    }
    v.extend(thread_extra_faces(params));
    v
}

/// Removes a face from the dialog: the first face is replaced by the next one.
fn remove_face(params: &mut Json, name: &str) {
    let mut rest: Vec<Json> = params
        .get("faces")
        .and_then(Json::as_array)
        .cloned()
        .unwrap_or_default();
    if text_of(params, "face") == name {
        if rest.is_empty() {
            remove(params, "face");
        } else {
            let next = rest.remove(0);
            set(params, "face", json!(item_face(&next).unwrap_or_default()));
        }
    } else {
        rest.retain(|v| item_face(v).as_deref() != Some(name));
    }
    set(params, "faces", Json::Array(rest));
}

/// A click on a face in the face list: adds it, or removes it when already listed
/// (R-1203). Faces of several bodies leave the target empty (each face finds its body).
pub(crate) fn toggle_face(params: &mut Json, name: &str, body: &str) {
    if all_faces(params).iter().any(|f| f == name) {
        remove_face(params, name);
        return;
    }
    if text_of(params, "face").is_empty() {
        set(params, "face", json!(name));
        if text_of(params, "target").is_empty() && thread_extra_faces(params).is_empty() {
            set(params, "target", json!(body));
        }
        return;
    }
    let mut l: Vec<Json> = params
        .get("faces")
        .and_then(Json::as_array)
        .cloned()
        .unwrap_or_default();
    l.push(json!(name));
    set(params, "faces", Json::Array(l));
    let target = text_of(params, "target");
    if !target.is_empty() && !body.is_empty() && target != body {
        remove(params, "target");
    }
}

/// A click giving a point (sketch point, construction point, vertex, or a spot of a
/// face as coordinates): added to `points`, or removed when already listed (R-1202).
pub(crate) fn toggle_point(params: &mut Json, ev: &PickEvent) -> bool {
    let p = &ev.picked;
    let v = match thread_point_of_pick(p) {
        Some(v) => v,
        None => match (p.kind, ev.point) {
            (PickedKind::Face, Some(q)) => json!([round3(q[0]), round3(q[1]), round3(q[2])]),
            _ => return false,
        },
    };
    let mut l: Vec<Json> = params
        .get("points")
        .and_then(Json::as_array)
        .cloned()
        .unwrap_or_default();
    if l.contains(&v) {
        l.retain(|x| x != &v);
    } else {
        l.push(v);
    }
    set(params, "points", Json::Array(l));
    // Corps des perçages : celui de l'esquisse ou de l'élément cliqué.
    if text_of(params, "target").is_empty() && text_of(params, "face").is_empty() {
        let body = match (&ev.support, p.kind) {
            (Some((_, b)), _) => b.clone(),
            (None, PickedKind::Face | PickedKind::Vertex) => p.body.clone(),
            _ => String::new(),
        };
        if !body.is_empty() {
            set(params, "target", json!(body));
        }
    }
    true
}

/// Selections of the thread dialog: the list of faces and the list of points; an edit
/// dialog keeps its single face (the feature threads one face).
pub(crate) fn selection(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    if cx.editing.is_some() {
        return element_picker(ui, cx, Msg::FieldFace, params, "face", PickedKind::Face);
    }
    let mut changed = false;
    // Une face stockée en liste d'un élément se lit comme ce nom (R-1101).
    if let Some(one) = single_listed_name(params, "face") {
        set(params, "face", json!(one));
        changed = true;
    }
    let faces = all_faces(params);
    let general = if is_custom_thread(params) {
        family_label(Family::Custom).to_string()
    } else {
        text_of(params, "designation")
    };
    let own: Vec<Option<String>> = std::iter::once(None)
        .take(usize::from(!text_of(params, "face").is_empty()))
        .chain(
            params
                .get("faces")
                .and_then(Json::as_array)
                .map(|l| {
                    l.iter()
                        .map(|v| {
                            v.get("designation")
                                .and_then(Json::as_str)
                                .map(String::from)
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
        )
        .collect();
    let measure = |name: &str| -> Option<ThreadFace> {
        if text_of(params, "face") == name {
            return cx
                .thread_face
                .as_ref()
                .and_then(|r| r.as_ref().ok())
                .copied();
        }
        cx.thread_faces
            .iter()
            .find(|(f, _)| f == name)
            .and_then(|(_, r)| r.as_ref().ok())
            .copied()
    };
    let texts: Vec<String> = faces
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let designation = own.get(i).cloned().flatten().unwrap_or(general.clone());
            match measure(f) {
                Some(m) if faces.len() > 1 => Msg::ThreadFaceRow.fmt(&[
                    &readable_element(f),
                    &gustave_widgets::numfmt::mm(m.diameter_mm, 2),
                    &designation,
                ]),
                _ => readable_element(f),
            }
        })
        .collect();
    let active = matches!(cx.active.as_deref(), Some("face" | "faces"));
    let r = selection_box_with_tips(
        ui,
        ("list", "thread-faces"),
        Msg::FieldThreadFaces.text(),
        &texts,
        &faces,
        active,
        Msg::ThreadFacesHint.text(),
    );
    if r.activated {
        *cx.active = Some(if faces.is_empty() { "face" } else { "faces" }.to_string());
    }
    if let Some(i) = r.removed {
        remove_face(params, &faces[i]);
        changed = true;
    }
    if r.cleared {
        remove(params, "face");
        set(params, "faces", json!([]));
        changed = true;
    }
    // Faces de la sélection 3D pas encore listées : un bouton les ajoute toutes.
    let new: Vec<&Picked> = cx
        .picks
        .iter()
        .filter(|p| p.kind == PickedKind::Face && !faces.contains(&p.name))
        .collect();
    if !new.is_empty()
        && Button::new(Msg::PickFromSelection.text())
            .ghost()
            .height(22.0)
            .show(ui)
            .clicked()
    {
        for p in new {
            toggle_face(params, &p.name, &p.body);
        }
        changed = true;
    }
    let active = cx.active.as_deref() == Some("points");
    let points: Vec<Json> = params
        .get("points")
        .and_then(Json::as_array)
        .cloned()
        .unwrap_or_default();
    let texts: Vec<String> = points.iter().map(item_text).collect();
    let tips: Vec<String> = points
        .iter()
        .map(|it| it.as_str().map_or_else(|| item_text(it), String::from))
        .collect();
    let r = selection_box_with_tips(
        ui,
        ("list", "thread-points"),
        Msg::FieldThreadPoints.text(),
        &texts,
        &tips,
        active,
        Msg::ThreadPointsHint.text(),
    );
    if r.activated {
        *cx.active = Some("points".into());
    }
    if let Some(i) = r.removed {
        let mut l = points;
        l.remove(i);
        set(params, "points", Json::Array(l));
        changed = true;
    }
    if r.cleared {
        set(params, "points", json!([]));
        changed = true;
    }
    let new: Vec<Json> = cx
        .picks
        .iter()
        .filter_map(thread_point_of_pick)
        .filter(|v| !params["points"].as_array().is_some_and(|l| l.contains(v)))
        .collect();
    if !new.is_empty()
        && Button::new(Msg::PickFromSelection.text())
            .ghost()
            .height(22.0)
            .show(ui)
            .clicked()
    {
        let mut l: Vec<Json> = params
            .get("points")
            .and_then(Json::as_array)
            .cloned()
            .unwrap_or_default();
        l.extend(new);
        set(params, "points", Json::Array(l));
        changed = true;
    }
    changed
}

/// « Standard / Custom » switch at the top of the thread parameters (R-1204).
pub(crate) fn mode_switch(
    ui: &mut Ui,
    params: &mut Json,
    internal: Option<bool>,
    face: Option<&ThreadFace>,
) -> bool {
    let custom = is_custom_thread(params);
    field_label(ui, Msg::FieldThreadMode.text());
    let mut pick = None;
    ui.horizontal_wrapped(|ui| {
        if controls::choice(ui, !custom, Msg::ThreadModeStandard.text())
            .on_hover_text(Msg::ThreadModeStandardTip.text())
            .clicked()
            && custom
        {
            pick = Some(false);
        }
        if controls::choice(ui, custom, family_label(Family::Custom))
            .on_hover_text(Msg::ThreadModeCustomTip.text())
            .clicked()
            && !custom
        {
            pick = Some(true);
        }
    });
    match pick {
        Some(true) => {
            switch_to_custom(params, "designation", internal, face);
            true
        }
        Some(false) => {
            // Retour au normalisé : la taille de base si elle existe, sinon la proposition
            // automatique (désignation vide).
            let base = text_of(params, "base");
            for k in CUSTOM_KEYS {
                remove(params, k);
            }
            if !base.is_empty() {
                set(params, "designation", json!(base));
            }
            true
        }
        None => false,
    }
}

/// Custom thread fields besides the dimensions (R-1204, R-1205): starts, limits of the
/// diameters, name, saved threads and « Save this thread… ».
pub(crate) fn custom_extras(ui: &mut Ui, doc: &Document, params: &mut Json) -> bool {
    if !is_custom_thread(params) {
        return false;
    }
    let op = "design.thread";
    let mut changed = starts_field(ui, params);
    let any_limit = poncelet_core::threads::custom::LIMIT_KEYS
        .iter()
        .any(|k| !text_of(params, k).trim().is_empty());
    changed |= form_layout::fold(
        ui,
        ("thread-limits", op),
        Msg::SectionThreadLimits.text(),
        any_limit,
        |ui| {
            controls::muted(ui, Msg::ThreadLimitsHint.text());
            let mut c = false;
            for (k, label) in [
                ("major_min", Msg::FieldMajorMin),
                ("major_max", Msg::FieldMajorMax),
                ("pitch_min", Msg::FieldPitchDiaMin),
                ("pitch_max", Msg::FieldPitchDiaMax),
                ("minor_min", Msg::FieldMinorMin),
                ("minor_max", Msg::FieldMinorMax),
            ] {
                c |= expr(ui, doc, op, k, label, params);
            }
            c
        },
    )
    .unwrap_or(false);
    field_label(ui, Msg::FieldCustomName.text());
    let mut name = text_of(params, "custom_name");
    if controls::text_input(ui, &mut name, Msg::FieldCustomName.text(), f32::INFINITY).changed() {
        if name.trim().is_empty() {
            remove(params, "custom_name");
        } else {
            set(params, "custom_name", json!(name));
        }
        changed = true;
    }
    changed |= saved_threads(ui, doc, params);
    changed
}

/// List of the saved threads (fills the dialog) and « Save this thread… » (R-1205).
fn saved_threads(ui: &mut Ui, doc: &Document, params: &mut Json) -> bool {
    let saved = thread_library::saved();
    let mut changed = false;
    field_label(ui, Msg::FieldSavedThreads.text());
    let current = text_of(params, "custom_name");
    let shown = saved
        .iter()
        .find(|t| t.name == current)
        .map_or(Msg::ThreadSavedNone.text().to_string(), |t| t.name.clone());
    let mut picked = None;
    controls::dropdown(ui, "thread-saved", &shown, |ui| {
        for t in &saved {
            let label = format!("{} · Ø{}", t.name, shown_mm(t.major_diameter));
            if controls::choice_item(ui, t.name == current, &label) {
                picked = Some(t.clone());
            }
        }
    });
    if let Some(t) = picked {
        t.apply(params);
        changed = true;
    }
    // Enregistrement : un nom (celui du filetage par défaut), puis « Enregistrer ».
    // Invite propre au dialogue : une autre face (un autre dialogue) repart sans elle.
    let id = egui::Id::unique(("poncelet.thread-save", text_of(params, "face")));
    let mut state: Option<(String, String)> = ui.ctx().data(|d| d.get_temp(id));
    match &mut state {
        None => {
            if Button::new(Msg::ThreadSave.text())
                .ghost()
                .height(22.0)
                .show(ui)
                .clicked()
            {
                state = Some((current.clone(), String::new()));
            }
        }
        Some((name, note)) => {
            field_label(ui, Msg::ThreadSaveName.text());
            controls::text_input(ui, name, Msg::ThreadSaveName.text(), f32::INFINITY);
            if Button::new(Msg::ThreadSaveConfirm.text())
                .height(22.0)
                .show(ui)
                .clicked()
            {
                *note = match saved_of(doc, params, name.trim()) {
                    None if name.trim().is_empty() => Msg::ThreadSaveNeedsName.text().to_string(),
                    None => Msg::ThreadSaveFailed.fmt(&[&Msg::FieldMajorDiameter.text()]),
                    Some(t) => match thread_library::save(t) {
                        Ok(()) => {
                            set(params, "custom_name", json!(name.trim()));
                            changed = true;
                            Msg::ThreadSaved.fmt(&[&name.trim()])
                        }
                        Err(e) => Msg::ThreadSaveFailed.fmt(&[&e]),
                    },
                };
            }
            if !note.is_empty() {
                controls::muted(ui, note.as_str());
            }
        }
    }
    ui.ctx().data_mut(|d| match state {
        Some(s) => {
            d.insert_temp(id, s);
        }
        None => d.remove::<(String, String)>(id),
    });
    changed
}

/// Saved form of the custom thread of the dialog (values evaluated in the document).
pub(crate) fn saved_of(doc: &Document, params: &Json, name: &str) -> Option<SavedThread> {
    if name.is_empty() {
        return None;
    }
    let len = |k: &str| base_value(doc, params, k).map(|v| v.0);
    let tpi = params
        .get("tpi")
        .is_some_and(|v| !v.is_null())
        .then(|| len("tpi"))
        .flatten();
    let limits = poncelet_core::threads::custom::LIMIT_KEYS
        .iter()
        .filter_map(|k| len(k).map(|v| (k.to_string(), v)))
        .collect();
    let taper = text_of(params, "taper");
    let starts = params
        .get("starts")
        .and_then(Json::as_u64)
        .and_then(|n| u32::try_from(n).ok());
    Some(SavedThread {
        name: name.to_string(),
        major_diameter: len("major_diameter")?,
        pitch: if tpi.is_some() { None } else { len("pitch") },
        tpi,
        flank_angle: base_value(doc, params, "flank_angle")
            .map(|(x, is_angle)| if is_angle { x.to_degrees() } else { x }),
        taper: (!taper.trim().is_empty()).then(|| taper.trim().to_string()),
        depth: len("depth"),
        starts,
        hand: Some(text_of(params, "hand")).filter(|h| !h.is_empty()),
        limits,
    })
}

/// Faces of different diameters (R-1203): each other face gets the size the automatic
/// proposal gives it (`{face, designation, sizing}`); a face of the same diameter as the
/// first one, or a custom thread, takes the operation's size.
pub(crate) fn per_face_sizes(
    ui: &mut Ui,
    params: &mut Json,
    cx: &FormCx<'_>,
    first: Option<&ThreadFace>,
) -> bool {
    let Some(items) = params.get("faces").and_then(Json::as_array).cloned() else {
        return false;
    };
    if items.is_empty() {
        return false;
    }
    let custom = is_custom_thread(params);
    let mut out = Vec::with_capacity(items.len());
    for it in &items {
        let Some(name) = item_face(it) else {
            out.push(it.clone());
            continue;
        };
        let m = cx
            .thread_faces
            .iter()
            .find(|(f, _)| *f == name)
            .and_then(|(_, r)| r.as_ref().ok());
        let differs = match (first, m) {
            (Some(a), Some(b)) => {
                (a.diameter_mm - b.diameter_mm).abs()
                    > poncelet_core::face_tolerance(a.diameter_mm.max(b.diameter_mm))
                    || a.internal != b.internal
                    || (a.taper - b.taper).abs() > 1e-3
            }
            _ => false,
        };
        let new = match m {
            Some(m) if differs && !custom => {
                // Une désignation déjà choisie qui convient reste ; sinon la meilleure.
                let kept = it
                    .get("designation")
                    .and_then(Json::as_str)
                    .filter(|d| row_of_designation(d).is_some_and(|r| row_fits(&r, m)))
                    .map(String::from);
                let best = kept
                    .map(|d| (d, it.get("sizing").and_then(Json::as_bool)))
                    .or_else(|| {
                        poncelet_core::threads::suggest::suggest(
                            m.diameter_mm,
                            m.internal,
                            m.taper,
                            None,
                            poncelet_core::face_tolerance(m.diameter_mm),
                        )
                        .first()
                        .map(|c| (c.designation.clone(), Some(c.sizing.is_some())))
                    });
                match best {
                    Some((d, sizing)) => {
                        json!({"face": name, "designation": d, "sizing": sizing.unwrap_or(false)})
                    }
                    None => json!(name),
                }
            }
            _ => json!(name),
        };
        out.push(new);
    }
    let own = out.iter().any(Json::is_object);
    if own {
        controls::muted(ui, Msg::ThreadPerFace.text());
    }
    if out != items {
        set(params, "faces", Json::Array(out));
        return true;
    }
    false
}

/// Settings of the tapped holes made at the points (R-1202) and what they will be.
pub(crate) fn points_section(
    ui: &mut Ui,
    doc: &Document,
    params: &mut Json,
    spec: Option<&ThreadSpec>,
) -> bool {
    let has_points = params
        .get("points")
        .and_then(Json::as_array)
        .is_some_and(|l| !l.is_empty());
    // Nom des perçages créés aux points dans la langue de l'interface (`Perçage1`).
    let prefix = has_points
        .then(|| crate::default_names::default_name_prefix("design.hole"))
        .flatten();
    let mut changed = false;
    match prefix {
        Some(p) if text_of(params, "hole_prefix") != p => {
            set(params, "hole_prefix", json!(p));
            changed = true;
        }
        None if params.get("hole_prefix").is_some_and(|v| !v.is_null()) => {
            remove(params, "hole_prefix");
            changed = true;
        }
        _ => {}
    }
    if !has_points {
        return changed;
    }
    let op = "design.thread";
    // Longueur commune avec l'étendue « Longueur » des faces : un seul champ.
    if text_of(params, "extent") != "length" {
        changed |= expr(ui, doc, op, "length", Msg::FieldPointsThreadLength, params);
    }
    changed |= expr(ui, doc, op, "hole_depth", Msg::FieldPointsHoleDepth, params);
    changed |= expr(
        ui,
        doc,
        op,
        "hole_diameter",
        Msg::FieldPointsHoleDiameter,
        params,
    );
    if let Some(s) = spec {
        let len = |k: &str| base_value(doc, params, k).map(|v| v.0);
        let (thread, drill) =
            poncelet_core::thread_multi::point_depths(s.major_mm, s.pitch_mm, len("length"));
        let drill = len("hole_depth").unwrap_or(drill);
        let dia = len("hole_diameter").unwrap_or(s.tap_drill_mm);
        let mm = |v: f64| gustave_widgets::numfmt::mm(v, 2);
        controls::muted(
            ui,
            Msg::ThreadPointsSummary.fmt(&[&mm(dia), &mm(drill), &mm(thread)]),
        );
    }
    if text_of(params, "representation") == "modeled" {
        controls::colored(
            ui,
            Msg::ThreadPointsModeled.text(),
            gustave_widgets::style::theme(ui.ctx()).palette.warning,
        );
    }
    changed
}

/// Dialog state of « Pair with… »: the other thread and the clearance typed.
#[derive(Clone, Default)]
struct PairState {
    other: String,
    clearance: String,
}

/// Default diametral clearance of « Pair with… » (mm), ADR-0023 §6 (revue doc 19, lot
/// H2, R-1553): a few hundredths of a millimetre, the order of magnitude of the
/// fundamental deviation that separates a standard bolt from its nut, so that taking the
/// dimensions of the other thread gives a pair that screws together.
pub(crate) const DEFAULT_PAIR_CLEARANCE_MM: f64 = 0.05;

/// « Pair with… » (R-1206): a thread of the part of the opposite kind, a clearance on
/// the diameter, a button that takes its dimensions (same profile, pitch, starts, hand,
/// diameters moved by the clearance), and the verdict of the pairing, live.
pub(crate) fn pairing_section(
    ui: &mut Ui,
    doc: &Document,
    params: &mut Json,
    editing: Option<&str>,
    internal: Option<bool>,
    spec: Option<&ThreadSpec>,
    face: Option<&ThreadFace>,
) -> bool {
    let Some(internal) = internal else {
        return false;
    };
    let want = if internal { "external" } else { "internal" };
    let mut others: Vec<String> = Vec::new();
    for e in poncelet_core::thread_checks(doc, &[]).unwrap_or_default() {
        if e.kind == want && Some(e.feature.as_str()) != editing && !others.contains(&e.feature) {
            others.push(e.feature);
        }
    }
    let id = egui::Id::unique(("poncelet.thread-pair", editing.unwrap_or("")));
    let mut st: PairState = ui
        .ctx()
        .data(|d| d.get_temp::<(String, String)>(id))
        .map(|(other, clearance)| PairState { other, clearance })
        .unwrap_or_default();
    if !others.contains(&st.other) {
        st.other.clear();
    }
    let mut changed = false;
    let open = !st.other.is_empty();
    form_layout::fold(
        ui,
        ("thread-pair", editing.unwrap_or("")),
        Msg::FieldPairWith.text(),
        open,
        |ui| {
            if others.is_empty() {
                controls::muted(ui, Msg::ThreadPairNone.text());
                return;
            }
            let shown = if st.other.is_empty() {
                Msg::PickNone.text().to_string()
            } else {
                st.other.clone()
            };
            controls::dropdown(ui, "thread-pair-with", &shown, |ui| {
                for o in &others {
                    if controls::choice_item(ui, *o == st.other, o) {
                        st.other = o.clone();
                    }
                }
            });
            field_label(ui, Msg::FieldPairClearance.text());
            let hint = Msg::PairClearanceDefault
                .fmt(&[&gustave_widgets::numfmt::mm(DEFAULT_PAIR_CLEARANCE_MM, 2)]);
            controls::text_input(ui, &mut st.clearance, &hint, f32::INFINITY);
            if st.other.is_empty() {
                return;
            }
            let clearance = clearance_mm(doc, &st.clearance);
            let kind = if internal {
                Msg::ThreadKindFemale.text()
            } else {
                Msg::ThreadKindMale.text()
            };
            if let Some(c) = clearance
                && Button::new(Msg::ThreadPairApply.text())
                    .ghost()
                    .height(22.0)
                    .show(ui)
                    .on_hover_text(Msg::ThreadPairApplyTip.fmt(&[&kind]))
                    .clicked()
                && let Ok(m) = poncelet_core::thread_mating(doc, &st.other, c)
            {
                apply_mating(params, &m);
                // La case « Mettre la face aux cotes » ne se coche pas toute seule
                // (revue doc 19, lot H2, R-1553) : le besoin est dit ci-dessous, à côté
                // du bouton, et l'utilisateur choisit.
                ui.ctx()
                    .data_mut(|d| d.insert_temp(egui::Id::unique(PAIR_SCROLL_ID), 3u8));
                changed = true;
            }
            changed |= pair_sizing_note(ui, doc, params, internal, face);
            if let Some(s) = dialog_spec(doc, params, internal).as_ref().or(spec) {
                let r = pair_verdict(ui, doc, params, s, internal, &st.other);
                // Le verdict attendu reste en vue après « Reprendre ses cotes » : les
                // sections dépliées au-dessus le poussaient hors du panneau (R-1561).
                // Quelques images de suite : les sections se déplient à l'image suivante.
                let id = egui::Id::unique(PAIR_SCROLL_ID);
                let left = ui.ctx().data_mut(|d| d.remove_temp::<u8>(id)).unwrap_or(0);
                if let (Some(r), true) = (r, left > 0) {
                    r.scroll_to_me_animation(
                        Some(egui::Align::Center),
                        egui::style::ScrollAnimation::none(),
                    );
                    ui.ctx().data_mut(|d| d.insert_temp(id, left - 1));
                    ui.ctx().request_repaint();
                }
            }
        },
    );
    ui.ctx()
        .data_mut(|d| d.insert_temp(id, (st.other, st.clearance)));
    changed
}

/// Temporary flag: scroll the pairing verdict into view at the next frame (R-1561).
const PAIR_SCROLL_ID: &str = "poncelet.thread-pair-scroll";

/// Face that does not carry the dimensions taken from the other thread: says so next to
/// « Take its dimensions », with a button that ticks « Bring the face to size »
/// (R-1553); nothing is ticked without the user.
fn pair_sizing_note(
    ui: &mut Ui,
    doc: &Document,
    params: &mut Json,
    internal: bool,
    face: Option<&ThreadFace>,
) -> bool {
    let (Some(f), Some(s)) = (face, dialog_spec(doc, params, internal)) else {
        return false;
    };
    if params.get("sizing").and_then(Json::as_bool) == Some(true) {
        return false;
    }
    let Some(z) = poncelet_core::threads::suggest::sizing_for(
        &s,
        f.internal,
        f.diameter_mm,
        poncelet_core::face_tolerance(f.diameter_mm),
    ) else {
        return false;
    };
    let warn = gustave_widgets::style::theme(ui.ctx()).palette.warning;
    controls::colored(
        ui,
        Msg::PairNeedsSizing.fmt(&[&shown_mm(z.from_diameter_mm), &shown_mm(z.to_diameter_mm)]),
        warn,
    );
    if Button::new(Msg::PairApplySizing.text())
        .ghost()
        .height(22.0)
        .show(ui)
        .clicked()
    {
        set(params, "sizing", json!(true));
        return true;
    }
    false
}

/// Clearance typed (empty: the default clearance), in mm; `None` when it is not a
/// length ≥ 0.
pub(crate) fn clearance_mm(doc: &Document, text: &str) -> Option<f64> {
    if text.trim().is_empty() {
        return Some(DEFAULT_PAIR_CLEARANCE_MM);
    }
    field_quantity(doc, text, Some(gustave_units::Dimension::LENGTH))
        .ok()
        .map(|q| q.base_value())
        .filter(|c| c.is_finite() && *c >= 0.0)
}

/// Writes the dimensions of a mating thread in the dialog: the standard designation of
/// the same row (zero clearance with a standard thread), else the custom properties.
pub(crate) fn apply_mating(params: &mut Json, m: &MatingThread) {
    let sizing = params
        .get("sizing")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    match &m.designation {
        Some(d) => set_designation(params, d, sizing),
        None => {
            for k in CUSTOM_KEYS {
                remove(params, k);
            }
            remove(params, "designation");
            remove(params, "tolerance_class");
            // Quatre décimales : les cotes du cœur (arrondies au dix-millième) passent
            // telles quelles, le jeu reste exact.
            let mm = |v: f64| {
                let t = format!("{v:.4}");
                json!(format!(
                    "{} mm",
                    t.trim_end_matches('0').trim_end_matches('.')
                ))
            };
            set(params, "standard", json!("custom"));
            set(params, "major_diameter", mm(m.major_mm));
            match (m.tpi, m.pitch_mm) {
                (Some(n), _) => set(params, "tpi", json!(n)),
                (None, Some(p)) => set(params, "pitch", mm(p)),
                _ => {}
            }
            set(
                params,
                "flank_angle",
                json!(format!("{} deg", fmt_mm(m.flank_angle_deg))),
            );
            if let Some(t) = &m.taper {
                set(params, "taper", json!(t));
            }
            if let Some(d) = m.depth_mm {
                set(params, "depth", mm(d));
            }
            let l = m.limits.values();
            for (k, v) in poncelet_core::threads::custom::LIMIT_KEYS.iter().zip(l) {
                if let Some(v) = v {
                    set(params, k, mm(v));
                }
            }
        }
    }
    set(
        params,
        "hand",
        json!(if m.left_hand { "left" } else { "right" }),
    );
    if m.starts > 1 {
        set(params, "starts", json!(m.starts));
    } else {
        remove(params, "starts");
    }
}

/// Verdict of the thread of the dialog with `other`, in the interface language (the
/// label, to keep it in view).
fn pair_verdict(
    ui: &mut Ui,
    doc: &Document,
    params: &Json,
    spec: &ThreadSpec,
    internal: bool,
    other: &str,
) -> Option<egui::Response> {
    let Ok(theirs) = poncelet_core::thread_of(doc, other, !internal) else {
        return None;
    };
    let class = text_of(params, "tolerance_class");
    let class = if class.is_empty() && spec.custom.is_none() {
        spec.family.default_class(internal).to_string()
    } else {
        class
    };
    let hand = Hand::parse(&text_of(params, "hand")).unwrap_or_default();
    let starts = params
        .get("starts")
        .and_then(Json::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(1);
    let kind = if internal {
        ThreadKind::Internal
    } else {
        ThreadKind::External
    };
    let Ok(ours) = Thread::from_spec(spec, kind, &class, hand, starts) else {
        return None;
    };
    let v = if internal {
        poncelet_core::threads::pairing(&theirs, &ours)
    } else {
        poncelet_core::threads::pairing(&ours, &theirs)
    };
    let p = gustave_widgets::style::theme(ui.ctx()).palette;
    let color = match v.verdict {
        PairingVerdict::Ok => p.success,
        PairingVerdict::Warning => p.warning,
        PairingVerdict::Error => p.danger,
    };
    Some(controls::colored(
        ui,
        Msg::ThreadPairVerdict.fmt(&[&other, &crate::thread_texts::pairing_text(&v)]),
        color,
    ))
}
