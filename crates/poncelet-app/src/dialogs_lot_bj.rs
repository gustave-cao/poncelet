//! Lot BJ (bijouterie, doc 22, ADR-0040) : dialogues « Pierre » (`design.gem`),
//! « Estimer une pierre » (`design.gem.estimate`) et « Serti » (`design.setting`).
//!
//! Conception (français) :
//! - le dialogue de la pierre et celui de l'estimation partagent leurs champs : taille,
//!   dimensions (ou poids), matière, proportions repliées. Sous les champs, l'estimation
//!   se recalcule à chaque frappe, sans le worker ni le document : dimensions complètes,
//!   poids au commerce et du modèle, tailles calibrées proches. La pierre ajoute sa
//!   position (face cliquée ou plan, X, Y, décalage, rotation, retournement) ;
//! - le dialogue du serti choisit la pierre (liste des pierres de la pièce), le type de
//!   serti, le corps à creuser (grain, affleurant, logement) ou le corps auquel fusionner,
//!   le métal et les cotes. Chaque cote vide affiche la valeur que le cœur prendra
//!   (« auto : 0,85 »), calculée par la même fonction que lui
//!   (`poncelet_core::jewelry::setting::resolve`) ; une pierre qui ne convient pas au
//!   type de serti est dite avant la validation.

use super::{
    FormCx, checkbox, combo, combo_with, element_picker, expr, expr_hinted, plane_options,
    ref_combo, remove, text_of,
};
use crate::workbench::PickedKind;
use egui::Ui;
use gustave_document::{Document, Value};
use gustave_widgets::Msg;
use gustave_widgets::controls;
use gustave_widgets::form_layout::{self, group_title};
use gustave_widgets::i18n::{Lang, lang};
use gustave_widgets::numfmt::number;
use poncelet_core::jewelry::cut::{Cut, Family, catalogue};
use poncelet_core::jewelry::estimate::{Estimate, estimate, size_for_carats};
use poncelet_core::jewelry::gem::GemSpec;
use poncelet_core::jewelry::setting::{
    GemInfo, STYLES, SettingParams, Style, incompatibility, resolve,
};
use poncelet_core::jewelry::stones::{DEFAULT_STONE, stone};
use poncelet_core::jewelry::{GEM_KIND, parse_number};
use serde_json::Value as Json;
#[cfg(test)]
use serde_json::json;

/// Number of a field (number or text such as « 6,5 »).
fn num(params: &Json, key: &str) -> Option<f64> {
    match params.get(key) {
        Some(Json::Number(n)) => n.as_f64(),
        Some(Json::String(s)) => parse_number(s),
        _ => None,
    }
}

fn cut_name(c: Cut) -> &'static str {
    if lang() == Lang::En {
        c.info().name_en
    } else {
        c.info().name_fr
    }
}

fn style_name(s: Style) -> &'static str {
    if lang() == Lang::En {
        s.name_en()
    } else {
        s.name_fr()
    }
}

/// Material choice among the gems (`gem`) or the metals (`metal`).
fn material_choice(
    ui: &mut Ui,
    id: &str,
    label: Msg,
    params: &mut Json,
    category: &str,
    default: &str,
) -> bool {
    let labels: Vec<(String, String)> = poncelet_core::MATERIALS
        .iter()
        .filter(|m| m.category == category)
        .map(|m| {
            (
                m.id.to_string(),
                crate::properties::material_label(m.id, m.name).to_string(),
            )
        })
        .collect();
    let opts: Vec<(&str, &str)> = labels
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    combo(ui, id, label, params, "material", &opts, default)
}

/// The stone described by the fields, as the operation will read it (`None` when the
/// fields do not describe a stone yet).
fn spec_of(params: &Json) -> Option<(GemSpec, bool)> {
    let cut = Cut::parse(&text_of(params, "cut"))?;
    let length = num(params, "length").or_else(|| num(params, "diameter"));
    let mut spec = GemSpec::new(cut, length.unwrap_or(1.0), num(params, "width"));
    if let Some(w2) = num(params, "width2") {
        spec.width2 = w2;
    }
    let p = &mut spec.proportions;
    for (key, dst) in [
        ("table_pct", &mut p.table_pct),
        ("crown_angle", &mut p.crown_angle_deg),
        ("pavilion_angle", &mut p.pavilion_angle_deg),
        ("girdle_pct", &mut p.girdle_pct),
        ("crown_height_pct", &mut p.crown_height_pct),
        ("pavilion_depth_pct", &mut p.pavilion_depth_pct),
        ("corner_pct", &mut p.corner_pct),
    ] {
        if let Some(v) = num(params, key) {
            *dst = v;
        }
    }
    match (length, num(params, "carats")) {
        (Some(_), _) => Some((spec, false)),
        (None, Some(ct)) => {
            let st = stone(&material_of(params))?;
            size_for_carats(&spec, &st, ct).ok().map(|s| (s, true))
        }
        _ => None,
    }
}

fn material_of(params: &Json) -> String {
    let m = text_of(params, "material");
    if m.is_empty() {
        DEFAULT_STONE.into()
    } else {
        m
    }
}

/// The live estimate of the stone of the fields.
fn live_estimate(params: &Json) -> Option<(Estimate, GemSpec, bool)> {
    let (spec, from_weight) = spec_of(params)?;
    let st = stone(&material_of(params))?;
    estimate(&spec, &st, None)
        .ok()
        .map(|e| (e, spec, from_weight))
}

/// Lines of the estimate (also the result text of `design.gem.estimate`).
pub(crate) fn estimate_lines(e: &Estimate, spec: Option<(&GemSpec, bool)>) -> Vec<String> {
    let d = &e.dimensions;
    let mut out = Vec::new();
    if let Some((s, true)) = spec {
        out.push(Msg::EstimateFromWeight.fmt(&[
            &number(e.carats_trade.unwrap_or(e.carats_model), 2),
            &format!("{} × {} mm", number(s.length, 2), number(s.width, 2)),
        ]));
    }
    out.push(Msg::EstimateDims.fmt(&[
        &number(d.length_mm, 2),
        &number(d.width_mm, 2),
        &number(d.depth_mm, 2),
        &number(d.depth_pct, 1),
    ]));
    out.push(Msg::EstimateParts.fmt(&[
        &number(d.crown_height_mm, 2),
        &number(d.girdle_mm, 2),
        &number(d.pavilion_depth_mm, 2),
        &number(d.table_mm, 2),
    ]));
    if let Some(t) = e.carats_trade {
        out.push(Msg::EstimateTrade.fmt(&[&number(t, 2)]));
    }
    out.push(Msg::EstimateModel.fmt(&[&number(e.carats_model, 2)]));
    if e.calibrated.is_empty() {
        out.push(Msg::EstimateNoCalibrated.text().to_string());
    } else {
        let names: Vec<String> = e.calibrated.iter().map(|c| c.label.clone()).collect();
        out.push(Msg::EstimateCalibrated.fmt(&[&names.join(", ")]));
    }
    out
}

/// Readable result of `design.gem.estimate` (card « Résultat » of its dialog).
pub(crate) fn estimate_text(result: &Json) -> Option<String> {
    let e: Estimate = serde_json::from_value(result.clone()).ok()?;
    Some(estimate_lines(&e, None).join("\n"))
}

/// Fields shared by the stone and estimate dialogs.
fn stone_fields(ui: &mut Ui, op: &str, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let mut changed = false;
    group_title(ui, Msg::GroupStone.text());
    let names: Vec<(&str, &str)> = catalogue()
        .iter()
        .map(|i| (i.id, cut_name(i.cut)))
        .collect();
    changed |= combo(ui, "gem-cut", Msg::FieldCut, params, "cut", &names, "round");
    let cut = Cut::parse(&text_of(params, "cut")).unwrap_or(Cut::Round);
    let editing = cx.editing.is_some();
    changed |= expr(ui, doc, op, "length", Msg::FieldGemLength, params);
    if !cut.is_symmetric() || cut == Cut::Trillion {
        changed |= expr(ui, doc, op, "width", Msg::FieldGemWidth, params);
    }
    if cut == Cut::TaperedBaguette {
        changed |= expr(ui, doc, op, "width2", Msg::FieldGemWidth2, params);
    }
    if !editing {
        changed |= expr(ui, doc, op, "carats", Msg::FieldCarats, params);
        controls::muted(ui, Msg::GemCaratsHint.text());
    }
    changed |= material_choice(
        ui,
        "gem-material",
        Msg::FieldStone,
        params,
        "gem",
        DEFAULT_STONE,
    );
    let defaults = cut.info().defaults;
    let hint = |x: f64| Msg::AutoValue.fmt(&[&number(x, 2)]);
    let c = form_layout::fold(
        ui,
        ("gem-proportions", op),
        Msg::GroupProportions.text(),
        false,
        |ui| {
            let mut c = false;
            controls::muted(ui, Msg::ProportionsHint.text());
            let fields: Vec<(&str, Msg, f64)> = match cut.family() {
                Family::Brilliant => {
                    let mut v = vec![
                        ("table_pct", Msg::FieldTablePct, defaults.table_pct),
                        (
                            "crown_angle",
                            Msg::FieldCrownAngle,
                            defaults.crown_angle_deg,
                        ),
                        (
                            "pavilion_angle",
                            Msg::FieldPavilionAngle,
                            defaults.pavilion_angle_deg,
                        ),
                        ("girdle_pct", Msg::FieldGirdlePct, defaults.girdle_pct),
                    ];
                    if cut == Cut::Radiant {
                        v.push(("corner_pct", Msg::FieldCornerPct, defaults.corner_pct));
                    }
                    v
                }
                Family::Step => vec![
                    ("table_pct", Msg::FieldTablePct, defaults.table_pct),
                    (
                        "crown_height_pct",
                        Msg::FieldCrownHeightPct,
                        defaults.crown_height_pct,
                    ),
                    (
                        "pavilion_depth_pct",
                        Msg::FieldPavilionDepthPct,
                        defaults.pavilion_depth_pct,
                    ),
                    ("girdle_pct", Msg::FieldGirdlePct, defaults.girdle_pct),
                    ("corner_pct", Msg::FieldCornerPct, defaults.corner_pct),
                ],
                Family::Cabochon | Family::Rose | Family::Briolette => vec![(
                    "crown_height_pct",
                    Msg::FieldCrownHeightPct,
                    defaults.crown_height_pct,
                )],
            };
            for (key, label, d) in fields {
                let h = hint(d);
                c |= expr_hinted(ui, doc, op, key, label, params, Some(&h));
            }
            c
        },
    );
    changed |= c.unwrap_or(false);
    group_title(ui, Msg::GroupEstimate.text());
    match live_estimate(params) {
        Some((e, spec, from_weight)) => {
            for line in estimate_lines(&e, Some((&spec, from_weight))) {
                controls::label(ui, &line);
            }
            controls::muted(ui, Msg::EstimateHint.text());
        }
        None => {
            controls::muted(ui, Msg::EstimateInvalid.text());
        }
    }
    changed
}

/// « Estimer une pierre » (`design.gem.estimate`).
pub(crate) fn estimate_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    stone_fields(ui, "design.gem.estimate", params, cx)
}

/// « Pierre » (`design.gem`).
pub(crate) fn gem_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let op = "design.gem";
    let mut changed = stone_fields(ui, op, params, cx);
    let doc = cx.doc;
    group_title(ui, Msg::GroupPlacement.text());
    changed |= element_picker(ui, cx, Msg::FieldPoseOn, params, "face", PickedKind::Face);
    let on_face = !text_of(params, "face").is_empty();
    if on_face && !params.get("plane").is_none_or(Json::is_null) {
        remove(params, "plane");
        changed = true;
    }
    if !on_face {
        let opts = plane_options(cx);
        changed |= ref_combo(
            ui,
            cx,
            "gem-plane",
            Msg::FieldPosePlane,
            params,
            "plane",
            &opts,
            "XY",
        );
    }
    let centre = on_face.then(|| Msg::PoseCentreHint.text());
    changed |= expr_hinted(ui, doc, op, "x", Msg::FieldPoseX, params, centre);
    changed |= expr_hinted(ui, doc, op, "y", Msg::FieldPoseY, params, centre);
    changed |= expr(ui, doc, op, "plane_offset", Msg::FieldNormalOffset, params);
    changed |= expr(ui, doc, op, "angle", Msg::FieldRotation, params);
    changed |= checkbox(ui, Msg::FieldFlipGem, params, "flip", false);
    changed
}

/// Names of the stones of the part.
fn gem_names(doc: &Document) -> Vec<String> {
    doc.objects()
        .filter(|o| o.kind == GEM_KIND)
        .map(|o| o.name.clone())
        .collect()
}

/// What the setting needs to know about a stone of the part (its `gem` output).
fn gem_info(doc: &Document, name: &str) -> Option<GemInfo> {
    let o = doc.by_name(name)?;
    match doc.outputs(o.id)?.get("gem")? {
        Value::Json(j) => serde_json::from_value(j.clone()).ok(),
        _ => None,
    }
}

/// « Serti » (`design.setting`).
pub(crate) fn setting_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let op = "design.setting";
    let doc = cx.doc;
    let mut changed = false;
    group_title(ui, Msg::GroupGemToSet.text());
    let gems = gem_names(doc);
    if gems.is_empty() {
        controls::muted(ui, Msg::NoGemYet.text());
        return false;
    }
    let opts: Vec<(&str, &str)> = gems.iter().map(|g| (g.as_str(), g.as_str())).collect();
    let last = gems.last().cloned().unwrap_or_default();
    changed |= combo(
        ui,
        "setting-gem",
        Msg::FieldGemRef,
        params,
        "gem",
        &opts,
        &last,
    );
    let styles: Vec<(&str, &str)> = STYLES.iter().map(|s| (s.id(), style_name(*s))).collect();
    changed |= combo(
        ui,
        "setting-style",
        Msg::FieldSettingStyle,
        params,
        "style",
        &styles,
        "prong",
    );
    let style = Style::parse(&text_of(params, "style")).unwrap_or(Style::Prong);
    let info = gem_info(doc, &text_of(params, "gem"));
    if let Some(i) = &info
        && incompatibility(style, i).is_some()
    {
        controls::muted(ui, Msg::SettingIncompatible.text());
    }
    let bodies: Vec<String> = super::body_names(doc)
        .into_iter()
        .filter(|b| !gems.contains(b))
        .collect();
    let body_opts: Vec<(&str, &str)> = bodies.iter().map(|b| (b.as_str(), b.as_str())).collect();
    if style.on_target() {
        let last = bodies.last().cloned().unwrap_or_default();
        changed |= combo(
            ui,
            "setting-target",
            Msg::FieldBodyToCut,
            params,
            "target",
            &body_opts,
            &last,
        );
        if !params.get("material").is_none_or(Json::is_null) {
            remove(params, "material");
            changed = true;
        }
    } else {
        changed |= combo_with(
            ui,
            "setting-join",
            Msg::FieldJoinBody,
            params,
            "target",
            &body_opts,
            "",
            Msg::JoinNone,
        );
        changed |= material_choice(
            ui,
            "setting-metal",
            Msg::FieldMetal,
            params,
            "metal",
            poncelet_core::jewelry::feature::DEFAULT_METAL,
        );
    }
    group_title(ui, Msg::GroupSettingDims.text());
    let auto = info
        .as_ref()
        .and_then(|i| resolve(style, i, &SettingParams::default()).ok());
    let h = |x: Option<f64>, d: usize| x.map(|v| Msg::AutoValue.fmt(&[&number(v, d)]));
    let mut field = |ui: &mut Ui, key: &str, label: Msg, hint: Option<String>| {
        expr_hinted(ui, doc, op, key, label, params, hint.as_deref())
    };
    if style == Style::Prong {
        changed |= field(
            ui,
            "prongs",
            Msg::FieldProngs,
            h(auto.map(|a| f64::from(a.prongs)), 0),
        );
        changed |= field(
            ui,
            "prong_diameter",
            Msg::FieldProngDiameter,
            h(auto.map(|a| a.prong_diameter), 2),
        );
    } else if !style.on_target() {
        changed |= field(ui, "wall", Msg::FieldWall, h(auto.map(|a| a.wall), 2));
        if matches!(style, Style::Bezel | Style::HalfBezel | Style::Channel) {
            changed |= field(ui, "lip", Msg::FieldLip, h(auto.map(|a| a.lip), 2));
        }
    }
    changed |= field(
        ui,
        "clearance",
        Msg::FieldGemClearance,
        h(auto.map(|a| a.clearance), 2),
    );
    if !matches!(style, Style::Prong | Style::Tension) {
        changed |= field(
            ui,
            "hole_pct",
            Msg::FieldHolePct,
            h(auto.map(|a| a.hole_pct), 0),
        );
    }
    if matches!(style, Style::Bezel | Style::HalfBezel) {
        changed |= field(ui, "openings", Msg::FieldOpenings, h(Some(0.0), 0));
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_live_estimate_matches_the_operation() {
        let p = json!({"cut": "round", "length": "6,5", "material": "diamond"});
        let (e, _, from_weight) = live_estimate(&p).expect("estimate");
        assert!(!from_weight);
        assert!((e.carats_trade.expect("ct") - 1.0).abs() < 0.06);
        let w = json!({"cut": "round", "carats": 1});
        let (_, s, from_weight) = live_estimate(&w).expect("from weight");
        assert!(from_weight && (s.length - 6.45).abs() < 0.15);
        let lines = estimate_lines(&e, None);
        assert!(lines.iter().any(|l| l.contains("6,5") || l.contains("6.5")));
        assert!(live_estimate(&json!({"cut": "potato", "length": 5})).is_none());
    }
}
