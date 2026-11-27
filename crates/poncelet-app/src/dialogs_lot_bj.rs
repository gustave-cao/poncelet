//! Lot BJ (bijouterie, doc 22, ADR-0040) : dialogues « Pierre » (`design.gem`),
//! « Estimer une pierre » (`design.gem.estimate`), « Serti » (`design.setting`),
//! « Bague » (`design.ring`) et « Tailles de bague » (`design.ring.size`).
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
//!   type de serti est dite avant la validation ;
//! - la bague et le convertisseur partagent le groupe « Taille du doigt » : un système
//!   (France = tour de doigt en mm, Allemagne = diamètre intérieur…) et une taille en
//!   texte (« N½ » n'est pas un nombre). Changer de système **convertit** la taille tapée,
//!   les équivalences de tous les systèmes s'affichent en direct, calculées par
//!   `poncelet_core::jewelry::ring` comme le cœur. La bague ajoute l'anneau (profil,
//!   largeur, épaisseur, métal) et affiche le poids du métal (volume du maillage de
//!   l'anneau × densité de l'alliage) et la hauteur de son dessus ;
//! - le dialogue de la pierre propose « Poser sur la bague » pour chaque corps de bague de
//!   la pièce : centre au-dessus de l'anneau, pointe de la pierre à 0,1 mm au-dessus du
//!   dessus de l'anneau (doc 23, A-03 : le fil de base d'un chaton fusionné avec la bague
//!   est alors noyé dans le métal).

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
use poncelet_core::jewelry::ring::{Profile, Shoulders, System, circumference, shank_with, sizes};
use poncelet_core::jewelry::setting::{
    GemInfo, STYLES, SettingParams, State, Style, incompatibility, resolve,
};
use poncelet_core::jewelry::stones::{DEFAULT_STONE, stone};
use poncelet_core::jewelry::{GEM_KIND, RING_KIND, parse_number};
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

pub(crate) fn style_name(s: Style) -> &'static str {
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
pub(crate) fn spec_of(params: &Json) -> Option<(GemSpec, bool)> {
    let cut = Cut::parse(&text_of(params, "cut"))?;
    let length = num(params, "length").or_else(|| num(params, "diameter"));
    let mut spec = GemSpec::new(cut, length.unwrap_or(1.0), num(params, "width"));
    if let Some(w2) = num(params, "width2") {
        spec.width2 = w2;
    }
    // Largeur tapée comme grand côté : échangée, comme le fait le cœur (doc 23, E-08).
    spec.swap_if_wider();
    super::lot_bj_match::apply_advanced(&mut spec, params);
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
    super::lot_bj_match::apply_shape(&mut spec, params);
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
    if let (Some(t), Some(c)) = (e.carats_trade, e.carats_trade_corrected)
        && (c - t).abs() > 0.005
    {
        out.push(Msg::EstimateCorrected.fmt(&[&number(c, 2)]));
    }
    out.push(Msg::EstimateModel.fmt(&[&number(e.carats_model, 2)]));
    // Doc 23, E-12 et E-20 : une fourchette, et ce qui la rend incertaine.
    if e.carats_range[1] - e.carats_range[0] > 0.005 {
        out.push(
            Msg::EstimateRange.fmt(&[&number(e.carats_range[0], 2), &number(e.carats_range[1], 2)]),
        );
    }
    // Doc 23, A-11 : pierre de couleur de profondeur inconnue.
    if let Some([a, b]) = e.carats_depth_range {
        out.push(Msg::EstimateDepthRange.fmt(&[&number(a, 2), &number(b, 2)]));
    }
    if e.notes.iter().any(|n| n == "model_trade_disagree")
        && let Some(g) = e.model_vs_trade_pct
    {
        out.push(Msg::EstimateDisagree.fmt(&[&number(g.abs(), 0)]));
    }
    if e.notes.iter().any(|n| n == "ratio_out_of_range")
        && let Some([a, b]) = e.ratio_range
    {
        out.push(Msg::EstimateRatioOut.fmt(&[&number(d.ratio, 2), &number(a, 2), &number(b, 2)]));
    }
    if let Some(w) = &e.weight_check {
        let conf = match w.confidence {
            poncelet_core::jewelry::shape::Confidence::Good => Msg::ConfidenceGood,
            poncelet_core::jewelry::shape::Confidence::Fair => Msg::ConfidenceFair,
            poncelet_core::jewelry::shape::Confidence::Poor => Msg::ConfidencePoor,
        };
        out.push(Msg::WeightCheckLine.fmt(&[
            &number(w.carats_model, 3),
            &number(w.carats_measured, 3),
            &number(w.deviation_pct, 1),
            &conf.text(),
        ]));
    }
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
pub(crate) fn stone_fields(ui: &mut Ui, op: &str, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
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
    let current = spec_of(params).map(|(s, _)| s);
    changed |= super::lot_bj_match::advanced_fields(ui, op, params, cx, current.as_ref());
    group_title(ui, Msg::GroupEstimate.text());
    if let (Some(c), Some(l), Some(w)) = (
        Cut::parse(&text_of(params, "cut")),
        num(params, "length").or_else(|| num(params, "diameter")),
        num(params, "width"),
    ) && GemSpec::long_cut(c)
        && w > l
    {
        controls::muted(ui, Msg::GemSwapped.text());
    }
    match live_estimate(params) {
        Some((e, spec, from_weight)) => {
            for line in estimate_lines(&e, Some((&spec, from_weight))) {
                controls::label(ui, &line);
            }
            if let Some(l) = super::lot_bj_match::weight_line(e.carats_model, params) {
                controls::label(ui, &l);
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
    changed |= pose_on_ring(ui, doc, params);
    let on_face = !text_of(params, "face").is_empty();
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
    super::lot_bj_cast::setting_picture(ui, style);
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
        // Doc 24, F-02 : une tête se fond d'office dans l'anneau de la bague (une tête
        // en corps à part sortirait de la fonte en deux pièces). « Aucun » reste au choix
        // et s'écrit `""`, pour ne pas être remplacé au tour suivant.
        if cx.editing.is_none() && params.get("target").is_none() {
            let ring = doc
                .objects()
                .filter(|o| o.kind == poncelet_core::jewelry::RING_KIND)
                .find_map(|o| poncelet_core::find_body(doc, &o.name).ok())
                .map(|b| b.name);
            if let Some(r) = ring {
                params["target"] = serde_json::json!(r);
                changed = true;
            }
        }
        let had = !text_of(params, "target").is_empty();
        let c = combo_with(
            ui,
            "setting-join",
            Msg::FieldJoinBody,
            params,
            "target",
            &body_opts,
            "",
            Msg::JoinNone,
        );
        if c && had && params.get("target").is_none() {
            params["target"] = serde_json::json!("");
        }
        changed |= c;
        changed |= material_choice(
            ui,
            "setting-metal",
            Msg::FieldMetal,
            params,
            "metal",
            poncelet_core::jewelry::feature::DEFAULT_METAL,
        );
    }
    // État : ouvert (avant sertissage, pour la fonte) ou serti (bijou fini). Un
    // logement seul n'a qu'un état.
    let (state_changed, open) = if style == Style::Seat {
        (false, false)
    } else {
        state_field(ui, params)
    };
    if style == Style::Seat && !params.get("state").is_none_or(Json::is_null) {
        remove(params, "state");
        changed = true;
    }
    group_title(ui, Msg::GroupSettingDims.text());
    let auto = info.as_ref().and_then(|i| {
        let p = SettingParams {
            state: Some(if open { State::Open } else { State::Set }),
            ..SettingParams::default()
        };
        resolve(style, i, &p).ok()
    });
    let h = |x: Option<f64>, d: usize| x.map(|v| Msg::AutoValue.fmt(&[&number(v, d)]));
    let mut field = |ui: &mut Ui, key: &str, label: Msg, hint: Option<String>| {
        expr_hinted(ui, doc, op, key, label, params, hint.as_deref())
    };
    if style == Style::Prong {
        changed |= field(
            ui,
            "prongs",
            Msg::FieldProngs,
            h(auto.as_ref().map(|a| f64::from(a.prongs)), 0),
        );
        changed |= field(
            ui,
            "prong_diameter",
            Msg::FieldProngDiameter,
            h(auto.as_ref().map(|a| a.prong_diameter), 2),
        );
    } else if !style.on_target() {
        changed |= field(
            ui,
            "wall",
            Msg::FieldWall,
            h(auto.as_ref().map(|a| a.wall), 2),
        );
        if matches!(style, Style::Bezel | Style::HalfBezel | Style::Channel) {
            changed |= field(ui, "lip", Msg::FieldLip, h(auto.as_ref().map(|a| a.lip), 2));
        }
    }
    changed |= field(
        ui,
        "clearance",
        Msg::FieldGemClearance,
        h(auto.as_ref().map(|a| a.clearance), 2),
    );
    if !matches!(style, Style::Prong | Style::Tension) {
        changed |= field(
            ui,
            "hole_pct",
            Msg::FieldHolePct,
            h(auto.as_ref().map(|a| a.hole_pct), 0),
        );
    }
    if matches!(style, Style::Bezel | Style::HalfBezel) {
        changed |= field(ui, "openings", Msg::FieldOpenings, h(Some(0.0), 0));
    }
    // Doc 23, A-13 : forme de l'ajour sous la pierre.
    let hole_shapes = if matches!(style, Style::Prong | Style::Tension) {
        None
    } else {
        Some([
            ("outline", Msg::HoleOutline.text()),
            ("round", Msg::HoleRound.text()),
            ("square", Msg::HoleSquare.text()),
            ("cone", Msg::HoleCone.text()),
        ])
    };
    if style == Style::Bead {
        changed |= field(
            ui,
            "bead_diameter",
            Msg::FieldBeadDiameter,
            h(auto.as_ref().map(|a| a.bead_diameter), 2),
        );
    }
    // Cotes de l'état ouvert, celui qui part à la fonte : réglables quel que soit l'état
    // affiché (l'export pour la fonte ouvre une copie et les relit ; doc 24, F-16).
    if style != Style::Seat {
        group_title(ui, Msg::GroupForCasting.text());
        let cast = info.as_ref().and_then(|i| {
            let p = SettingParams {
                state: Some(State::Open),
                ..SettingParams::default()
            };
            resolve(style, i, &p).ok()
        });
        changed |= field(
            ui,
            "allowance",
            Msg::FieldAllowance,
            h(cast.as_ref().map(|a| a.allowance), 2),
        );
        if style == Style::Prong {
            changed |= field(
                ui,
                "splay",
                Msg::FieldSplay,
                h(cast.as_ref().map(|a| a.splay), 0),
            );
        }
        // Siège coulé plus petit que la pierre (doc 23, E-06) ; le rail et la tension
        // n'ont pas de siège coulé réduit (doc 24, F-10).
        if !matches!(style, Style::Tension) {
            changed |= field(
                ui,
                "seat_pct",
                Msg::FieldSeatPct,
                h(cast.as_ref().map(|a| a.seat_pct), 0),
            );
            controls::muted(ui, Msg::SeatPctHint.text());
        }
    }
    let _ = open;
    if style == Style::Prong {
        // Doc 23, A-09 : panier à deux galeries.
        let mut basket = num(params, "galleries").is_some_and(|g| g >= 1.5);
        if controls::checkbox(ui, &mut basket, Msg::GalleryBasket.text()).changed() {
            if basket {
                params["galleries"] = serde_json::json!(2);
            } else {
                remove(params, "galleries");
            }
            changed = true;
        }
    }
    if let Some(shapes) = hole_shapes {
        changed |= combo(
            ui,
            "setting-hole-shape",
            Msg::FieldHoleShape,
            params,
            "hole_shape",
            &shapes,
            "outline",
        );
        controls::muted(ui, Msg::HoleShapeHint.text());
    }
    changed |= state_changed;
    // Alertes des cotes tapées, avant la validation (doc 23, A-07).
    if let Some(i) = &info {
        group_title(ui, Msg::GroupSettingAlerts.text());
        let typed = SettingParams {
            prongs: num(params, "prongs").map(|x| x.round().max(0.0) as u32),
            prong_diameter: num(params, "prong_diameter"),
            wall: num(params, "wall"),
            lip: num(params, "lip"),
            clearance: num(params, "clearance"),
            hole_pct: num(params, "hole_pct"),
            bead_diameter: num(params, "bead_diameter"),
            seat_pct: num(params, "seat_pct"),
            galleries: num(params, "galleries").map(|x| x.round().max(0.0) as u32),
            state: Some(if open { State::Open } else { State::Set }),
            ..SettingParams::default()
        };
        match resolve(style, i, &typed) {
            Ok(r) => {
                let mut alerts = poncelet_core::jewelry::setting::dimension_alerts(i, &r);
                // Doc 24, F-15 : un serti modifié montre aussi les alertes de sa
                // construction (pierre trop haute, grain qui ne touche rien…).
                if let Some(o) = cx.editing.and_then(|n| doc.by_name(n))
                    && let Some(Value::Json(j)) = doc.outputs(o.id).and_then(|m| m.get("alerts"))
                    && let Ok(built) = serde_json::from_value::<
                        Vec<poncelet_core::jewelry::setting::Alert>,
                    >(j.clone())
                {
                    for a in built {
                        if !alerts.iter().any(|x| x.kind == a.kind) {
                            alerts.push(a);
                        }
                    }
                }
                if alerts.is_empty() {
                    controls::muted(ui, Msg::SettingNoAlert.text());
                }
                let warning = gustave_widgets::style::theme(ui.ctx()).palette.warning;
                for a in alerts {
                    controls::colored(ui, alert_text(&a), warning);
                }
            }
            Err(e) => {
                let f =
                    gustave_document::Fault::new("setting.invalid", e.message).with("key", e.key);
                let danger = gustave_widgets::style::theme(ui.ctx()).palette.danger;
                controls::colored(ui, gustave_shell::doc_view::fault_text(&f), danger);
            }
        }
        if matches!(style, Style::Bead | Style::Channel | Style::Tension) {
            controls::muted(ui, Msg::SettingOutsourced.text());
        }
    }
    changed
}

/// Words of a setting alert in the interface language (code `setting.alert`).
pub(crate) fn alert_text(a: &poncelet_core::jewelry::setting::Alert) -> String {
    let mut f = gustave_document::Fault::new("setting.alert", a.message.clone())
        .with("kind", a.kind.as_str());
    for (k, v) in &a.values {
        f = f.with(k, *v);
    }
    gustave_shell::doc_view::fault_text(&f)
}

/// Setting states offered by the dialogs (value, label).
fn state_options() -> [(&'static str, &'static str); 2] {
    [
        ("set", Msg::SettingStateSet.text()),
        ("open", Msg::SettingStateOpen.text()),
    ]
}

/// « État » of a setting (`state`, `set` by default): `(changed, open)`.
pub(crate) fn state_field(ui: &mut Ui, params: &mut Json) -> (bool, bool) {
    let opts = state_options();
    let changed = combo(
        ui,
        "setting-state",
        Msg::FieldSettingState,
        params,
        "state",
        &opts,
        "set",
    );
    controls::muted(ui, Msg::SettingStateHint.text());
    (changed, text_of(params, "state") == "open")
}

/// « Ouvrir / sertir » (`design.setting.state`): every setting of the part at once.
pub(crate) fn setting_state_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let n = cx
        .doc
        .objects()
        .filter(|o| o.kind == poncelet_core::jewelry::SETTING_KIND)
        .count();
    if n == 0 {
        controls::muted(ui, Msg::NoSettingYet.text());
        return false;
    }
    let opts = state_options();
    let changed = combo(
        ui,
        "settings-state",
        Msg::FieldSettingState,
        params,
        "state",
        &opts,
        "open",
    );
    controls::muted(ui, Msg::SettingStateAllHint.text());
    changed
}

/// Rings of the part with the height of their top (`top_z` output).
pub(crate) fn rings_of(doc: &Document) -> Vec<(String, f64)> {
    doc.objects()
        .filter(|o| o.kind == RING_KIND)
        .filter_map(|o| match doc.outputs(o.id)?.get("top_z")? {
            Value::Real(z) => Some((o.name.clone(), *z)),
            _ => None,
        })
        .collect()
}

/// Height of the girdle centre of a stone posed on a ring whose top is at `top_z`: its
/// point 0.1 mm above the band, as « Poser dans le métal » does for a head (doc 23,
/// A-03; before: 0.4 × the width above the top, the point sank 0.3 mm into the band).
pub(crate) fn girdle_height_on_ring(top_z: f64, spec: &GemSpec) -> f64 {
    match spec.build() {
        Ok(g) => top_z + 0.1 - g.bottom,
        Err(_) => top_z + 0.4 * spec.width,
    }
}

/// « Poser sur la bague » buttons of the stone dialog (one per ring of the part).
fn pose_on_ring(ui: &mut Ui, doc: &Document, params: &mut Json) -> bool {
    let rings = rings_of(doc);
    let Some((spec, _)) = spec_of(params) else {
        return false;
    };
    let mut changed = false;
    for (name, top) in rings {
        let label = Msg::GemOnRing.fmt(&[&name]);
        if controls::Button::new(&label)
            .ghost()
            .tooltip(Msg::TipGemOnRing.text())
            .show(ui)
            .clicked()
        {
            remove(params, "face");
            remove(params, "body");
            super::set(params, "plane", Json::from("XY"));
            super::set(params, "x", Json::from(0));
            super::set(params, "y", Json::from(0));
            let z = (girdle_height_on_ring(top, &spec) * 100.0).round() / 100.0;
            super::set(params, "plane_offset", Json::from(format!("{} mm", z)));
            remove(params, "flip");
            changed = true;
        }
    }
    changed
}

/// Size systems of the ring dialogs, in the order of the list.
const SYSTEMS: &[(&str, Msg)] = &[
    ("fr", Msg::RingSystemFr),
    ("us", Msg::RingSystemUs),
    ("uk", Msg::RingSystemUk),
    ("ch", Msg::RingSystemCh),
    ("de", Msg::RingSystemDe),
    ("jp", Msg::RingSystemJp),
];

/// Decimal separator of the interface language.
pub(crate) fn local(text: &str) -> String {
    if lang() == Lang::En {
        text.to_string()
    } else {
        text.replace('.', ",")
    }
}

/// Size of the inside circumference `c` (mm) written in `system`: exact (0.01 mm) for
/// the systems in millimetres, the nearest trade step for the others.
pub(crate) fn size_in(system: System, c: f64) -> String {
    let exact = |x: f64| {
        let t = format!("{:.2}", (x * 100.0).round() / 100.0);
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    let all = sizes(c);
    let text = match system {
        System::Fr => exact(c),
        System::De => exact(c / std::f64::consts::PI),
        System::Us => all.us,
        System::Uk => all.uk,
        System::Ch => all.ch,
        System::Jp => all.jp,
    };
    local(&text)
}

/// Why the size fields do not give a circumference.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SizeIssue {
    /// No size typed.
    Missing,
    /// The text is not a size of the system.
    Unknown(String),
}

fn system_of(params: &Json) -> System {
    System::parse(&text_of(params, "system")).unwrap_or(System::Fr)
}

/// Inside circumference (mm) of the size fields (`system`, `size`).
pub(crate) fn ring_circumference(params: &Json) -> Result<f64, SizeIssue> {
    let size = match params.get("size") {
        Some(Json::String(t)) => t.trim().to_string(),
        Some(Json::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    if size.is_empty() {
        return Err(SizeIssue::Missing);
    }
    circumference(system_of(params), &size).ok_or(SizeIssue::Unknown(size))
}

/// Lines of the equivalents of a circumference (also the result of `design.ring.size`).
pub(crate) fn ring_lines(c: f64) -> Vec<String> {
    let s = sizes(c);
    vec![
        Msg::RingInside.fmt(&[&number(c / std::f64::consts::PI, 2), &number(c, 1)]),
        Msg::RingEquivalents.fmt(&[
            &local(&s.fr),
            &local(&s.us),
            &s.uk,
            &local(&s.ch),
            &local(&s.de),
            &local(&s.jp),
        ]),
    ]
}

/// Readable result of `design.ring.size` (card « Résultat » of its dialog).
pub(crate) fn ring_size_text(result: &Json) -> Option<String> {
    let c = result.get("circumference_mm")?.as_f64()?;
    Some(ring_lines(c).join("\n"))
}

/// « Taille du doigt » group of the ring dialogs: system (converting the typed size
/// when it changes), size (`default` written when absent), live equivalents.
pub(crate) fn size_fields(ui: &mut Ui, params: &mut Json, default: Option<&str>) -> bool {
    let mut changed = false;
    group_title(ui, Msg::GroupFingerSize.text());
    // Absente seulement : un champ vidé (`null`) reste vide.
    if let Some(d) = default
        && params.get("size").is_none()
    {
        super::set(params, "size", Json::from(d));
        changed = true;
    }
    let before = (system_of(params), ring_circumference(params));
    let labels: Vec<(&str, &str)> = SYSTEMS.iter().map(|(v, m)| (*v, m.text())).collect();
    changed |= combo(
        ui,
        "ring-system",
        Msg::FieldRingSystem,
        params,
        "system",
        &labels,
        "fr",
    );
    let after = system_of(params);
    if after != before.0
        && let Ok(c) = before.1
    {
        super::set(params, "size", Json::from(size_in(after, c)));
        changed = true;
    }
    super::field_label(ui, Msg::FieldRingSize.text());
    let mut t = text_of(params, "size");
    let placeholder = Msg::RingSizePlaceholder.fmt(&[&size_in(after, 54.0)]);
    if controls::text_input(ui, &mut t, &placeholder, f32::INFINITY).changed() {
        if t.trim().is_empty() {
            remove(params, "size");
        } else {
            super::set(params, "size", Json::from(t.trim()));
        }
        changed = true;
    }
    controls::muted(ui, Msg::RingSizeHint.text());
    match ring_circumference(params) {
        Ok(c) => {
            for line in ring_lines(c) {
                controls::label(ui, &line);
            }
        }
        Err(SizeIssue::Missing) => {
            controls::muted(ui, Msg::RingSizeMissing.text());
        }
        Err(SizeIssue::Unknown(t)) => {
            let warning = gustave_widgets::style::theme(ui.ctx()).palette.warning;
            controls::colored(ui, Msg::RingSizeUnknown.fmt(&[&t]), warning);
        }
    }
    changed
}

/// Length field of the band: its value in mm, `default` when empty, `None` when it is an
/// expression the dialog does not evaluate.
fn band_mm(params: &Json, key: &str, default: f64) -> Option<f64> {
    match params.get(key) {
        None | Some(Json::Null) => Some(default),
        Some(Json::String(t)) if t.trim().is_empty() => Some(default),
        _ => num(params, key),
    }
}

/// Live figures of a ring: metal weight (g) and height of the top (mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RingFigures {
    /// Weight of the metal (g).
    pub grams: f64,
    /// Height of the top of the band above the finger axis (mm).
    pub top_z: f64,
}

/// Weight and top of the ring described by the fields (`None` when they do not describe
/// a possible band).
pub(crate) fn ring_figures(params: &Json, diameter: f64) -> Option<RingFigures> {
    let width = band_mm(params, "width", 2.5)?;
    let thickness = band_mm(params, "thickness", 1.8)?;
    if !(0.5..=40.0).contains(&width) || !(0.5..=15.0).contains(&thickness) {
        return None;
    }
    let profile = match text_of(params, "profile").as_str() {
        "" => Profile::HalfRound,
        t => Profile::parse(t)?,
    };
    let metal = text_of(params, "material");
    let metal = if metal.is_empty() {
        poncelet_core::jewelry::feature::DEFAULT_METAL.to_string()
    } else {
        metal
    };
    let density = poncelet_core::material(&metal)?.density_g_cm3;
    let opt = |k: &str| match params.get(k) {
        None | Some(Json::Null) => None,
        Some(Json::String(t)) if t.trim().is_empty() => None,
        _ => num(params, k),
    };
    let sh = Shoulders {
        top_width: opt("top_width"),
        top_thickness: opt("top_thickness"),
        seat: opt("seat").unwrap_or(0.0),
        cathedral: opt("cathedral").unwrap_or(0.0),
        cathedral_gap: opt("cathedral_gap")
            .unwrap_or(poncelet_core::jewelry::ring::CATHEDRAL_GAP_DEFAULT),
    };
    let volume = shank_with(diameter, width, thickness, profile, &sh)
        .volume()
        .abs();
    Some(RingFigures {
        grams: volume * density / 1000.0,
        top_z: diameter / 2.0 + sh.top_thickness.unwrap_or(thickness),
    })
}

/// « Bague » (`design.ring`).
pub(crate) fn ring_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let op = "design.ring";
    let doc = cx.doc;
    // Taille 54 (la plus courante en France) à la création : le poids s'affiche d'emblée.
    let default = cx.editing.is_none().then_some("54");
    let mut changed = size_fields(ui, params, default);
    group_title(ui, Msg::GroupRingBand.text());
    // Poids et dessus en tête du groupe : visibles sans faire défiler le panneau.
    if let Ok(c) = ring_circumference(params) {
        match ring_figures(params, c / std::f64::consts::PI) {
            Some(f) => {
                controls::label(ui, Msg::RingMetalWeight.fmt(&[&number(f.grams, 2)]));
                controls::muted(ui, Msg::RingTop.fmt(&[&number(f.top_z, 2)]));
            }
            None => {
                let warning = gustave_widgets::style::theme(ui.ctx()).palette.warning;
                controls::colored(ui, Msg::RingBandInvalid.text(), warning);
            }
        }
    }
    let profiles = [
        ("half_round", Msg::RingProfileHalfRound.text()),
        ("flat", Msg::RingProfileFlat.text()),
        ("comfort", Msg::RingProfileComfort.text()),
    ];
    changed |= combo(
        ui,
        "ring-profile",
        Msg::FieldRingProfile,
        params,
        "profile",
        &profiles,
        "half_round",
    );
    let auto = |x: f64| Msg::AutoValue.fmt(&[&number(x, 2)]);
    changed |= expr_hinted(
        ui,
        doc,
        op,
        "width",
        Msg::FieldRingWidth,
        params,
        Some(&auto(2.5)),
    );
    changed |= expr_hinted(
        ui,
        doc,
        op,
        "thickness",
        Msg::FieldRingThickness,
        params,
        Some(&auto(1.8)),
    );
    controls::muted(ui, Msg::RingBandHint.text());
    // Doc 23, A-09 : épaulements, siège de la tête, cathédrale.
    changed |= form_layout::fold(
        ui,
        ("ring-shoulders", op),
        Msg::GroupRingShoulders.text(),
        false,
        |ui| {
            let mut c = false;
            controls::muted(ui, Msg::RingShouldersHint.text());
            for (key, label) in [
                ("top_width", Msg::FieldRingTopWidth),
                ("top_thickness", Msg::FieldRingTopThickness),
                ("seat", Msg::FieldRingSeat),
                ("cathedral", Msg::FieldRingCathedral),
                ("cathedral_gap", Msg::FieldRingCathedralGap),
            ] {
                c |= expr(ui, doc, op, key, label, params);
            }
            c
        },
    )
    .unwrap_or(false);
    changed |= material_choice(
        ui,
        "ring-metal",
        Msg::FieldMetal,
        params,
        "metal",
        poncelet_core::jewelry::feature::DEFAULT_METAL,
    );
    changed
}

/// « Tailles de bague » (`design.ring.size`).
pub(crate) fn ring_size_form(ui: &mut Ui, params: &mut Json, _cx: &mut FormCx<'_>) -> bool {
    size_fields(ui, params, None)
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

    #[test]
    fn ring_sizes_convert_between_systems() {
        let c = ring_circumference(&json!({"system": "us", "size": "7"})).expect("us 7");
        assert!((c - 54.41).abs() < 0.05, "{c}");
        assert_eq!(size_in(System::Uk, c), "N½");
        assert_eq!(size_in(System::Us, c), "7");
        // Les systèmes en millimètres restent exacts (aller-retour sans dérive).
        let fr = size_in(System::Fr, 54.0);
        assert!(fr == "54", "{fr}");
        let back = ring_circumference(&json!({"system": "fr", "size": size_in(System::Fr, c)}))
            .expect("back");
        assert!((back - c).abs() < 0.01);
        assert_eq!(
            ring_circumference(&json!({"system": "uk", "size": "potato"})),
            Err(SizeIssue::Unknown("potato".into()))
        );
        assert_eq!(ring_circumference(&json!({})), Err(SizeIssue::Missing));
        let text = ring_size_text(&json!({"circumference_mm": 54.0})).expect("text");
        assert!(text.contains("17") && text.contains("UK"), "{text}");
    }

    #[test]
    fn the_ring_weight_follows_the_band_and_the_metal() {
        let d = 17.19;
        let gold = ring_figures(&json!({}), d).expect("default band");
        // Demi-jonc 2,5 × 1,8 mm en or 18 ct (15,5 g/cm³) : environ 2 à 3 g.
        assert!((1.5..3.5).contains(&gold.grams), "{}", gold.grams);
        assert!((gold.top_z - (d / 2.0 + 1.8)).abs() < 1e-9);
        let silver = ring_figures(&json!({"material": "silver-925"}), d).expect("silver");
        assert!(silver.grams < gold.grams);
        let wide = ring_figures(&json!({"width": "5 mm", "profile": "flat"}), d).expect("wide");
        assert!(wide.grams > gold.grams);
        assert!(ring_figures(&json!({"thickness": 0.1}), d).is_none());
        // Doc 23, A-09 : des épaulements alourdissent l'anneau et montent son dessus.
        let sh = ring_figures(
            &json!({"top_width": "3,5", "top_thickness": 2.4, "seat": 4}),
            d,
        )
        .expect("shoulders");
        assert!(sh.grams > gold.grams && (sh.top_z - (d / 2.0 + 2.4)).abs() < 1e-9);
        assert!(ring_figures(&json!({"width": "=w"}), d).is_none());
        let spec = GemSpec::new(Cut::Round, 6.5, None);
        let bottom = spec.build().expect("gem").bottom;
        assert!((girdle_height_on_ring(10.4, &spec) - (10.5 - bottom)).abs() < 1e-9);
    }
}
