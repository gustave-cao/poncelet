//! Lot L2 du doc 19 (ADR-0033) : dialogue « Visser » (`design.fasten`) et
//! nomenclature de l'assemblage (`design.assembly.bom`).
//!
//! Conception (français) :
//! - le trou se choisit d'un clic sur sa paroi dans la vue 3D (face `Perçage1/rev[k:…]`
//!   d'une occurrence) ou par trois listes : pièce percée, perçage, trou (« Tous les trous
//!   du perçage » pose une vis dans chacun, en une seule étape d'annulation) ;
//! - la taille et la longueur sont des champs **libres** : vides, le cœur prend sa
//!   proposition (taille d'après le trou, longueur d'après l'épaisseur serrée et la
//!   profondeur du taraudage), affichée en indication grisée dans le champ — rien n'est
//!   prérempli (préférence de l'utilisateur, doc 17) ;
//! - la proposition vient de `poncelet_core::assembly::fasten::plan`, la fonction même de
//!   `design.fasten.plan` : ce que le dialogue annonce est ce que l'opération fera. Les
//!   avertissements (vis trop longue pour un trou borgne, trop courte, écrou impossible,
//!   fraisure) sont des défauts codés rédigés par `fault_text` (ADR-0021) ;
//! - le calcul est mémorisé par paramètres et par état du document (nombre d'objets,
//!   profondeurs d'annulation et de rétablissement) : rien n'est recalculé à chaque image.

use super::{PickEvent, checkbox, combo, expr_hinted, field_label, remove, set, text_of};
use crate::workbench::PickedKind;
use egui::Ui;
use gustave_document::{Document, Fault};
use gustave_widgets::form_layout::{group_title, selection_box_with_tips};
use gustave_widgets::{Msg, controls, numfmt};
use poncelet_core::assembly::fasten::{self, FastenPlan, FastenRequest};
use poncelet_core::assembly::{component::component_of, is_standard_component};
use serde_json::{Value as Json, json};

/// Field of the 3D pick of the hole.
pub(crate) const HOLE_FIELD: &str = "hole_face";

/// Screw families offered, with their label.
fn screw_options() -> [(&'static str, &'static str); 2] {
    [
        ("iso4762", Msg::ScrewIso4762.text()),
        ("iso4017", Msg::ScrewIso4017.text()),
    ]
}

/// Occurrences of drilled parts (not fasteners), in the order of the document.
pub(crate) fn drilled_occurrences(doc: &Document) -> Vec<String> {
    poncelet_core::assembly::occurrences(doc)
        .into_iter()
        .filter(|o| !is_fastener_occurrence(doc, &o.name))
        .filter(|o| !holes_of(doc, &o.name).is_empty())
        .map(|o| o.name.clone())
        .collect()
}

/// `true` when the occurrence `name` places a standard fastener.
fn is_fastener_occurrence(doc: &Document, name: &str) -> bool {
    use gustave_document::Value;
    match doc.by_name(name).and_then(|o| o.props.get("component")) {
        Some(Value::Ref(c)) => doc.get(*c).is_some_and(is_standard_component),
        _ => false,
    }
}

/// Hole features of the part of an occurrence, with their number of holes.
pub(crate) fn holes_of(doc: &Document, occurrence: &str) -> Vec<(String, usize)> {
    let Some(o) = doc.by_name(occurrence) else {
        return Vec::new();
    };
    let Ok(data) = component_of(doc, o.id) else {
        return Vec::new();
    };
    let mut out: Vec<(String, usize)> = Vec::new();
    for h in &data.holes {
        match out.iter_mut().find(|(f, _)| *f == h.feature) {
            Some((_, n)) => *n += 1,
            None => out.push((h.feature.clone(), 1)),
        }
    }
    out
}

/// Plan of the request in `params` (`None` until an occurrence is chosen), memoised by
/// parameters and document state.
pub(crate) fn plan_of(
    ctx: &egui::Context,
    doc: &Document,
    params: &Json,
) -> Option<Result<FastenPlan, Fault>> {
    let mut clean = params.clone();
    if let Some(m) = clean.as_object_mut() {
        m.retain(|k, v| !v.is_null() && k != HOLE_FIELD);
    }
    let req: FastenRequest = serde_json::from_value(clean.clone()).ok()?;
    if req.occurrence.trim().is_empty() {
        return None;
    }
    let key = format!(
        "{clean}|{}|{}|{}",
        doc.len(),
        doc.undo_depth(),
        doc.redo_records().count()
    );
    type Memo = (String, Result<FastenPlan, Fault>);
    let id = egui::Id::unique("poncelet.lot_l2.fasten_plan");
    if let Some((k, r)) = ctx.data(|d| d.get_temp::<Memo>(id))
        && k == key
    {
        return Some(r);
    }
    let r = fasten::plan(doc, &req);
    ctx.data_mut(|d| d.insert_temp::<Memo>(id, (key, r.clone())));
    Some(r)
}

/// Readable text of the chosen hole (« socle1 · Hole1, trou 2 »), empty when none.
fn hole_text(doc: &Document, params: &Json) -> String {
    let occ = text_of(params, "occurrence");
    if occ.is_empty() {
        return String::new();
    }
    let holes = holes_of(doc, &occ);
    let feature = match text_of(params, "hole") {
        h if h.is_empty() => holes.first().map(|h| h.0.clone()).unwrap_or_default(),
        h => h,
    };
    match params.get("index").and_then(Json::as_u64) {
        Some(k) => Msg::FastenHoleOne.fmt(&[&occ, &feature, &k]),
        None => Msg::FastenHoleAll.fmt(&[&occ, &feature]),
    }
}

/// Form of `design.fasten`.
pub(crate) fn fasten_form(ui: &mut Ui, params: &mut Json, cx: &mut super::FormCx<'_>) -> bool {
    let doc = cx.doc;
    let mut changed = false;
    // Préfixe des liaisons créées : nom français de l'interface (`Liaison1`…).
    if params.get("mate_name").is_none_or(Json::is_null)
        && let Some(prefix) = crate::default_names::default_name_prefix("design.mate")
    {
        set(params, "mate_name", json!(prefix));
        changed = true;
    }
    group_title(ui, Msg::GroupSelections.text());
    let shown = hole_text(doc, params);
    let items: Vec<String> = if shown.is_empty() {
        Vec::new()
    } else {
        vec![shown]
    };
    let active = cx.active.as_deref() == Some(HOLE_FIELD);
    let r = selection_box_with_tips(
        ui,
        ("pick", HOLE_FIELD),
        Msg::FieldFastenHole.text(),
        &items,
        &items,
        active,
        Msg::FastenPickHint.text(),
    );
    if r.activated {
        *cx.active = Some(HOLE_FIELD.to_string());
    }
    if r.removed.is_some() || r.cleared {
        for k in ["occurrence", "hole", "index", "face"] {
            remove(params, k);
        }
        changed = true;
    }
    // Les mêmes choix par listes (sans souris dans la vue 3D).
    let occs = drilled_occurrences(doc);
    let opts: Vec<(&str, &str)> = occs.iter().map(|n| (n.as_str(), n.as_str())).collect();
    let before = text_of(params, "occurrence");
    changed |= combo(
        ui,
        "fasten-occurrence",
        Msg::FieldDrilledPart,
        params,
        "occurrence",
        &opts,
        "",
    );
    let occ = text_of(params, "occurrence");
    if occ != before {
        for k in ["hole", "index", "face"] {
            remove(params, k);
        }
    }
    if !occ.is_empty() {
        let holes = holes_of(doc, &occ);
        let names: Vec<(&str, &str)> = holes
            .iter()
            .map(|(f, _)| (f.as_str(), f.as_str()))
            .collect();
        let first = holes.first().map_or("", |h| h.0.as_str());
        let before = text_of(params, "hole");
        changed |= combo(
            ui,
            "fasten-hole",
            Msg::FieldHoleFeature,
            params,
            "hole",
            &names,
            first,
        );
        let feature = text_of(params, "hole");
        if feature != before && !before.is_empty() {
            remove(params, "index");
        }
        let count = holes.iter().find(|(f, _)| *f == feature).map_or(0, |h| h.1);
        changed |= index_combo(ui, params, count);
    }
    group_title(ui, Msg::GroupParameters.text());
    changed |= combo(
        ui,
        "fasten-screw",
        Msg::FieldScrewKind,
        params,
        "screw",
        &screw_options(),
        "iso4762",
    );
    let plan = plan_of(ui.ctx(), doc, params);
    let ok = plan.as_ref().and_then(|r| r.as_ref().ok());
    // Taille : champ libre, la proposition en indication.
    field_label(ui, Msg::FieldFastenSize.text());
    let mut size = text_of(params, "size");
    let size_hint = ok
        .map(|p| Msg::ScrewSizeHint.fmt(&[&p.proposed_size]))
        .unwrap_or_default();
    if controls::text_input(ui, &mut size, &size_hint, f32::INFINITY).changed() {
        if size.trim().is_empty() {
            remove(params, "size");
        } else {
            set(params, "size", json!(size.trim()));
        }
        changed = true;
    }
    let length_hint = ok.map(|p| Msg::ScrewLengthHint.fmt(&[&numfmt::mm(p.proposed_length_mm, 1)]));
    changed |= expr_hinted(
        ui,
        doc,
        "design.fasten",
        "length",
        Msg::FieldScrewLength,
        params,
        length_hint.as_deref(),
    );
    if let Some(p) = ok
        && !p.lengths_mm.is_empty()
    {
        let list: Vec<String> = p.lengths_mm.iter().map(|l| numfmt::number(*l, 1)).collect();
        controls::muted(ui, Msg::ScrewLengths.fmt(&[&list.join(" · ")]));
    }
    changed |= checkbox(ui, Msg::FieldWasher, params, "washer", false);
    changed |= checkbox(ui, Msg::FieldNut, params, "nut", false);
    controls::muted(ui, Msg::NutHint.text());
    summary(ui, plan.as_ref());
    changed
}

/// « Trous à visser »: every hole of the feature (no `index`) or one of them.
fn index_combo(ui: &mut Ui, params: &mut Json, count: usize) -> bool {
    field_label(ui, Msg::FieldHoleNumber.text());
    let current = params
        .get("index")
        .and_then(Json::as_u64)
        .map(|k| k as usize);
    let all = Msg::FastenAllHoles.fmt(&[&count]);
    let shown = match current {
        Some(k) => Msg::FastenHoleN.fmt(&[&k]),
        None => all.clone(),
    };
    let mut changed = false;
    controls::dropdown(ui, "fasten-index", &shown, |ui| {
        if controls::choice_item(ui, current.is_none(), &all) {
            remove(params, "index");
            changed = true;
        }
        for k in 1..=count {
            if controls::choice_item(ui, current == Some(k), &Msg::FastenHoleN.fmt(&[&k])) {
                set(params, "index", json!(k));
                changed = true;
            }
        }
    });
    changed
}

/// « Ce qui sera posé »: designation and count, one line per screw, coded warnings.
fn summary(ui: &mut Ui, plan: Option<&Result<FastenPlan, Fault>>) {
    let p = gustave_widgets::style::theme(ui.ctx()).palette;
    ui.add_space(4.0);
    controls::section_header(ui, Msg::FastenSummary.text());
    let Some(plan) = plan else {
        controls::muted(ui, Msg::FastenChooseHole.text());
        return;
    };
    let plan = match plan {
        Ok(plan) => plan,
        Err(f) => {
            controls::colored(ui, gustave_shell::doc_view::fault_text(f), p.warning);
            return;
        }
    };
    for line in summary_lines(plan) {
        controls::label(ui, line);
    }
    for w in &plan.warnings {
        controls::colored(ui, gustave_shell::doc_view::fault_text(w), p.warning);
    }
}

/// Lines of the summary of a plan: « 2 × ISO 4762 M6x10 », then one line per screw.
pub(crate) fn summary_lines(plan: &FastenPlan) -> Vec<String> {
    let mut lines = vec![Msg::FastenCount.fmt(&[&plan.screws.len(), &plan.designation])];
    for s in &plan.screws {
        let grip = numfmt::mm(s.grip_mm, 1);
        lines.push(match (&s.into, s.nut) {
            (Some(into), _) => Msg::FastenInto.fmt(&[
                &s.hole,
                into,
                &numfmt::mm(s.engagement_mm.unwrap_or(0.0), 1),
            ]),
            (None, true) => Msg::FastenWithNut.fmt(&[&s.hole, &grip]),
            (None, false) => Msg::FastenLoose.fmt(&[&s.hole, &grip]),
        });
    }
    lines
}

/// Why a 3D click cannot choose the hole of `design.fasten`: not a face of an
/// occurrence, a face of a fastener, or a face that is not the wall of a hole of the
/// part. `None`: the click is accepted.
pub fn fasten_pick_refusal(doc: &Document, field: &str, ev: &PickEvent) -> Option<String> {
    if field != HOLE_FIELD {
        return None;
    }
    let p = &ev.picked;
    if p.kind != PickedKind::Face {
        return Some(Msg::FastenPickNotHole.text().to_string());
    }
    let Some((occ, _)) = p.body.split_once('/') else {
        return Some(Msg::MatePickNotOccurrence.text().to_string());
    };
    if is_fastener_occurrence(doc, occ) {
        return Some(Msg::FastenPickFastener.text().to_string());
    }
    match fasten::hole_of_face(&p.name) {
        Some((feature, _)) if holes_of(doc, occ).iter().any(|(f, _)| *f == feature) => None,
        _ => Some(Msg::FastenPickNotHole.text().to_string()),
    }
}

/// A click on the wall of a hole: occurrence, hole feature and hole number.
pub(crate) fn apply_hole_pick(ev: &PickEvent, params: &mut Json) -> bool {
    let p = &ev.picked;
    let Some((occ, _)) = p.body.split_once('/') else {
        return false;
    };
    let Some((feature, index)) = fasten::hole_of_face(&p.name) else {
        return false;
    };
    set(params, "occurrence", json!(occ));
    set(params, "hole", json!(feature));
    match index {
        Some(k) => set(params, "index", json!(k)),
        None => remove(params, "index"),
    }
    remove(params, "face");
    true
}

// ------------------------------------------------------------------ nomenclature

/// Form of `design.assembly.bom`: the bill of materials of the assembly, live.
pub(crate) fn bom_form(ui: &mut Ui, cx: &mut super::FormCx<'_>) -> bool {
    let bom = fasten::bill_of_materials(cx.doc);
    let text = serde_json::to_value(&bom)
        .map(|v| bom_text(&v))
        .unwrap_or_default();
    for line in text.lines() {
        controls::label(ui, line);
    }
    if !bom.lines.is_empty() {
        controls::muted(ui, Msg::BomHint.text());
    }
    false
}

/// Readable result of `design.assembly.bom` (card « Résultat » of its dialog).
pub(crate) fn bom_text(result: &Json) -> String {
    match serde_json::from_value::<BomJson>(result.clone()) {
        Ok(b) if !b.lines.is_empty() => {
            let mut out: Vec<String> = b
                .lines
                .iter()
                .map(|l| {
                    let name = if l.designation.is_empty() {
                        &l.component
                    } else {
                        &l.designation
                    };
                    Msg::BomLine.fmt(&[&l.quantity, name])
                })
                .collect();
            out.push(Msg::BomTotal.fmt(&[&b.total]));
            out.join("\n")
        }
        _ => Msg::BomEmpty.text().to_string(),
    }
}

#[derive(serde::Deserialize)]
struct BomJson {
    #[serde(default)]
    lines: Vec<BomLineJson>,
    #[serde(default)]
    total: usize,
}

#[derive(serde::Deserialize)]
struct BomLineJson {
    #[serde(default)]
    component: String,
    #[serde(default)]
    designation: String,
    #[serde(default)]
    quantity: usize,
}
