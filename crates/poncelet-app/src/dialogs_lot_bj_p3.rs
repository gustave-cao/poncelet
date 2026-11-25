//! Doc 23, phase 3 (P3) : dialogues des ajouts « plus tard » de la revue de la
//! bijouterie — changer la taille d'une bague (`design.ring.resize`), conseils pour
//! imprimer soi-même (`design.print.advice`), tige de coulée (`design.casting.sprue`),
//! voir briller une pierre (`design.gem.render`, aperçu calculé dans le dialogue).
//!
//! Conception (français) : le dialogue rappelle la taille actuelle de la bague, reprend
//! les champs de taille de « Bague » (système, taille, équivalents en direct) et dit
//! avant de valider ce qui suit l'anneau. Le résultat liste ce qui a suivi, ce qui ne
//! peut pas suivre et les problèmes du contrôle avant la fonte à la nouvelle taille.

use super::{FormCx, combo};
use egui::Ui;
use gustave_document::Value;
use gustave_widgets::Msg;
use gustave_widgets::controls;
use gustave_widgets::form_layout::group_title;
use gustave_widgets::numfmt::number;
use poncelet_core::jewelry::RING_KIND;
use serde_json::Value as Json;

/// « Changer la taille » (`design.ring.resize`, doc 23, A-24).
pub(crate) fn resize_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let mut changed = false;
    let rings: Vec<(String, f64)> = doc
        .objects()
        .filter(|o| o.kind == RING_KIND)
        .filter_map(|o| match doc.outputs(o.id)?.get("inside_diameter")? {
            Value::Real(d) => Some((o.name.clone(), *d)),
            _ => None,
        })
        .collect();
    group_title(ui, Msg::FieldResizeRing.text());
    let opts: Vec<(&str, &str)> = rings
        .iter()
        .map(|(n, _)| (n.as_str(), n.as_str()))
        .collect();
    let first = rings.first().map(|r| r.0.clone()).unwrap_or_default();
    if rings.len() > 1 {
        changed |= combo(
            ui,
            "resize-ring",
            Msg::FieldResizeRing,
            params,
            "ring",
            &opts,
            &first,
        );
    }
    let chosen = params["ring"].as_str().unwrap_or(&first).to_string();
    // Taille actuelle, proposée d'office : l'aperçu ne change rien tant qu'on n'en tape
    // pas une autre.
    let mut current = None;
    if let Some((_, d)) = rings.iter().find(|r| r.0 == chosen) {
        let c = d * std::f64::consts::PI;
        let fr = super::lot_bj::size_in(poncelet_core::jewelry::ring::System::Fr, c);
        controls::label(ui, Msg::ResizeFrom.fmt(&[&fr, &number(*d, 2)]));
        current = Some(fr);
    }
    changed |= super::lot_bj::size_fields(ui, params, current.as_deref());
    controls::muted(ui, Msg::ResizeHint.text());
    changed
}

/// Readable result of `design.ring.resize`.
pub(crate) fn resize_text(r: &Json) -> Option<String> {
    let ring = r.get("ring")?.as_str()?;
    let fr = |k: &str| super::lot_bj::local(r[k]["fr"].as_str().unwrap_or("?"));
    let mut lines = vec![Msg::ResizeResult.fmt(&[
        &ring,
        &fr("before"),
        &fr("after"),
        &number(r["after"]["diameter_mm"].as_f64().unwrap_or(0.0), 2),
        &number(r["radial_mm"].as_f64().unwrap_or(0.0), 2),
    ])];
    if let (Some(a), Some(b)) = (r["mass_before_g"].as_f64(), r["mass_after_g"].as_f64()) {
        lines.push(Msg::ResizeMass.fmt(&[&number(a, 2), &number(b, 2)]));
    }
    let list = |kind: &str| -> Vec<String> {
        r["notes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|n| n["kind"] == kind)
            .filter_map(|n| n["feature"].as_str().map(str::to_string))
            .collect()
    };
    let moved = list("moved");
    if !moved.is_empty() {
        lines.push(Msg::ResizeMoved.fmt(&[&moved.join(", ")]));
    }
    let rebuilt = list("rebuilt");
    if !rebuilt.is_empty() {
        lines.push(Msg::ResizeRebuilt.fmt(&[&rebuilt.join(", ")]));
    }
    for n in r["notes"].as_array().into_iter().flatten() {
        let f = n["feature"].as_str().unwrap_or("?");
        match n["kind"].as_str() {
            Some("fixed_position") => lines.push(Msg::ResizeFixed.fmt(&[&f])),
            Some("expression_replaced") => lines.push(Msg::ResizeExpression.fmt(&[&f])),
            Some("row_gap") => {
                let g = n["values"]["gap_change_mm"].as_f64().unwrap_or(0.0);
                let sign = if g > 0.0 { "+" } else { "" };
                lines.push(Msg::ResizeRowGap.fmt(&[&format!("{sign}{}", number(g, 2))]));
            }
            Some("not_resizable") => lines.push(Msg::ResizeNotResizable.text().to_string()),
            _ => {}
        }
    }
    let issues = r["issues"].as_array().map_or(&[][..], Vec::as_slice);
    if issues.is_empty() {
        lines.push(Msg::ResizeNoIssue.text().to_string());
    }
    for i in issues {
        lines.push(super::lot_bj_cast::issue_text(i));
    }
    Some(lines.join("\n"))
}

/// « Conseils d'impression » (`design.print.advice`, doc 23, A-20).
pub(crate) fn print_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let mut changed = false;
    group_title(ui, Msg::GroupPrintAdvice.text());
    let gems: Vec<String> = doc
        .objects()
        .filter(|o| o.kind == poncelet_core::jewelry::GEM_KIND)
        .map(|o| o.name.clone())
        .collect();
    let bodies: Vec<String> = super::body_names(doc)
        .into_iter()
        .filter(|b| !gems.contains(b))
        .collect();
    if bodies.len() > 1 {
        let opts: Vec<(&str, &str)> = bodies.iter().map(|b| (b.as_str(), b.as_str())).collect();
        changed |= combo(
            ui,
            "print-body",
            Msg::FieldPrintBody,
            params,
            "body",
            &opts,
            &bodies[0],
        );
    }
    changed |= super::path_field(
        ui,
        params,
        Msg::FieldPrintAdviceFile,
        "modele-oriente.stl",
        None,
        &["stl"],
        false,
    );
    if super::text_of(params, "path").is_empty()
        && let Some(o) = params.as_object_mut()
    {
        o.remove("path");
    }
    controls::muted(ui, Msg::PrintHint.text());
    changed
}

fn up_words(up: &Json) -> String {
    let v: Vec<f64> = (0..3).map(|i| up[i].as_f64().unwrap_or(0.0)).collect();
    // Doc 24, F-27 : un axe se dit par son nom (« +Z »), une direction quelconque par
    // ses composantes.
    for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
        let others = (0..3).filter(|&j| j != i).all(|j| v[j].abs() < 1e-3);
        if others && v[i].abs() > 0.999 {
            let sign = if v[i] > 0.0 { "+" } else { "−" };
            return Msg::PrintUpAxis.fmt(&[&format!("{sign}{axis}")]);
        }
    }
    Msg::PrintUpVector.fmt(&[&number(v[0], 2), &number(v[1], 2), &number(v[2], 2)])
}

/// Readable result of `design.print.advice`; marks the islands and the overhangs in the
/// view.
pub(crate) fn print_text(r: &Json) -> Option<String> {
    let best = r.get("best")?;
    let count = |o: &Json, k: &str| o[k].as_array().map_or(0, Vec::len);
    let mut markers: Vec<([f64; 3], bool)> = Vec::new();
    for p in best["minima"].as_array().into_iter().flatten() {
        if let (Some(x), Some(y), Some(z)) = (p[0].as_f64(), p[1].as_f64(), p[2].as_f64()) {
            markers.push(([x, y, z], false));
        }
    }
    super::lot_bj_cast::set_markers(markers);
    let mut lines = vec![
        Msg::PrintBest.fmt(&[
            &r["body"].as_str().unwrap_or("?"),
            &up_words(&best["up"]),
            &number(best["tilt_deg"].as_f64().unwrap_or(0.0), 0),
        ]),
        Msg::PrintSupports.fmt(&[
            &count(best, "minima"),
            &number(best["overhang_mm2"].as_f64().unwrap_or(0.0), 1),
            &count(best, "regions"),
        ]),
        Msg::PrintAsIs.fmt(&[
            &count(&r["as_is"], "minima"),
            &number(r["as_is"]["overhang_mm2"].as_f64().unwrap_or(0.0), 1),
        ]),
    ];
    for n in r["notes"].as_array().into_iter().flatten() {
        let v = n["value"].as_f64().unwrap_or(0.0);
        match n["kind"].as_str() {
            Some("prong_draft") => lines.push(Msg::PrintProngDraft.fmt(&[&number(v, 0)])),
            Some("support_tip") => lines.push(Msg::PrintSupportTip.fmt(&[&number(v, 1)])),
            Some("no_island") => lines.push(Msg::PrintNoIsland.text().to_string()),
            _ => {}
        }
    }
    if let Some(p) = r["path"].as_str() {
        lines.push(Msg::SummaryWritten.fmt(&[&p]));
    }
    Some(lines.join("\n"))
}

/// « Tige de coulée » (`design.casting.sprue`, doc 23, A-19).
pub(crate) fn sprue_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let op = "design.casting.sprue";
    let mut changed = false;
    group_title(ui, Msg::GroupSprue.text());
    let gems: Vec<String> = doc
        .objects()
        .filter(|o| o.kind == poncelet_core::jewelry::GEM_KIND)
        .map(|o| o.name.clone())
        .collect();
    let bodies: Vec<String> = super::body_names(doc)
        .into_iter()
        .filter(|b| !gems.contains(b))
        .collect();
    if bodies.len() > 1 {
        let opts: Vec<(&str, &str)> = bodies.iter().map(|b| (b.as_str(), b.as_str())).collect();
        changed |= combo(
            ui,
            "sprue-body",
            Msg::FieldSprueBody,
            params,
            "body",
            &opts,
            &bodies[0],
        );
    }
    changed |= super::expr(ui, doc, op, "section_pct", Msg::FieldSprueSection, params);
    changed |= super::expr(ui, doc, op, "length", Msg::FieldSprueLength, params);
    controls::muted(ui, Msg::SprueOpHint.text());
    changed
}

/// Readable result of `design.casting.sprue`.
pub(crate) fn sprue_text(r: &Json) -> Option<String> {
    let name = r.get("name")?.as_str()?;
    let f = |k: &str, d: usize| number(r[k].as_f64().unwrap_or(0.0), d);
    let mut lines = vec![Msg::SprueResult.fmt(&[
        &name,
        &r["body"].as_str().unwrap_or("?"),
        &f("diameter_mm", 2),
        &f("end_diameter_mm", 2),
        &f("length_mm", 1),
        &f("thickness_mm", 2),
        &f("section_mm2", 1),
    ])];
    for n in r["notes"].as_array().into_iter().flatten() {
        match n.as_str() {
            Some("service_refuses") => lines.push(Msg::SprueServiceRefuses.text().to_string()),
            Some("section_low") | Some("section_high") => {
                lines.push(Msg::SprueSectionOut.text().to_string())
            }
            _ => {}
        }
    }
    Some(lines.join("\n"))
}

/// Preview of « Voir la pierre briller »: key of what was traced, picture, measures.
struct RenderPreview {
    key: String,
    texture: egui::TextureHandle,
    size: [usize; 2],
    light_return: f64,
    leakage: f64,
    dispersion: Option<f64>,
}

thread_local! {
    static PREVIEW: std::cell::RefCell<Option<RenderPreview>> = const { std::cell::RefCell::new(None) };
}

/// Width of the preview (pixels).
const PREVIEW_PX: u32 = 220;

/// « Voir la pierre briller » (`design.gem.render`, doc 23, A-18).
pub(crate) fn render_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let mut changed = false;
    group_title(ui, Msg::GroupGemRender.text());
    let gems: Vec<String> = doc
        .objects()
        .filter(|o| o.kind == poncelet_core::jewelry::GEM_KIND)
        .map(|o| o.name.clone())
        .collect();
    if gems.is_empty() {
        controls::muted(ui, Msg::RenderNoStone.text());
        return false;
    }
    let first = gems[0].clone();
    if gems.len() > 1 {
        let opts: Vec<(&str, &str)> = gems.iter().map(|g| (g.as_str(), g.as_str())).collect();
        changed |= combo(
            ui,
            "render-gem",
            Msg::FieldRenderGem,
            params,
            "gem",
            &opts,
            &first,
        );
    }
    let gem = params["gem"].as_str().unwrap_or(&first).to_string();
    changed |= super::path_field(
        ui,
        params,
        Msg::FieldRenderFile,
        "pierre.png",
        None,
        &["png"],
        false,
    );
    if super::text_of(params, "path").is_empty()
        && let Some(o) = params.as_object_mut()
    {
        o.remove("path");
    }
    // Aperçu : retracé quand la pierre ou sa matière changent.
    let spec_of = || -> Option<(poncelet_core::jewelry::gem::GemSpec, String, String)> {
        let o = doc.by_name(&gem)?;
        let j = match doc.outputs(o.id)?.get("spec")? {
            Value::Json(j) => j.clone(),
            _ => return None,
        };
        let material = match o.props.get("material") {
            Some(Value::Text(t)) => t.clone(),
            _ => "diamond".into(),
        };
        let key = format!("{gem}|{material}|{j}");
        Some((serde_json::from_value(j).ok()?, material, key))
    };
    if let Some((spec, material, key)) = spec_of() {
        let stale = PREVIEW.with(|p| p.borrow().as_ref().is_none_or(|p| p.key != key));
        if stale
            && let Ok(r) = poncelet_core::jewelry::render::render_spec(&spec, &material, PREVIEW_PX)
        {
            let size = [r.size[0] as usize, r.size[1] as usize];
            let image = egui::ColorImage::from_rgb(size, &r.rgb);
            let texture =
                ui.ctx()
                    .load_texture("poncelet-gem-render", image, egui::TextureOptions::LINEAR);
            PREVIEW.with(|p| {
                *p.borrow_mut() = Some(RenderPreview {
                    key: key.clone(),
                    texture,
                    size,
                    light_return: r.light_return,
                    leakage: r.leakage,
                    dispersion: r.dispersion,
                })
            });
        }
        PREVIEW.with(|p| {
            if let Some(p) = p.borrow().as_ref() {
                let s = egui::Vec2::new(p.size[0] as f32, p.size[1] as f32);
                let (rect, _) = ui.allocate_exact_size(s, egui::Sense::hover());
                ui.painter_at(rect).image(
                    p.texture.id(),
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
                controls::label(
                    ui,
                    Msg::RenderMeasures.fmt(&[
                        &number(100.0 * p.light_return, 0),
                        &number(100.0 * p.leakage, 0),
                    ]),
                );
                if p.dispersion.is_none() {
                    controls::muted(ui, Msg::RenderNoDispersion.text());
                }
            }
        });
    }
    controls::muted(ui, Msg::RenderHint.text());
    changed
}

/// Readable result of `design.gem.render`.
pub(crate) fn render_text(r: &Json) -> Option<String> {
    let gem = r.get("gem")?.as_str()?;
    let mut lines = vec![Msg::RenderResult.fmt(&[
        &gem,
        &number(100.0 * r["light_return"].as_f64().unwrap_or(0.0), 0),
        &number(100.0 * r["leakage"].as_f64().unwrap_or(0.0), 0),
        &number(100.0 * r["surface_reflection"].as_f64().unwrap_or(0.0), 0),
    ])];
    if r["dispersion"].is_null() {
        lines.push(Msg::RenderNoDispersion.text().to_string());
    }
    if let Some(p) = r["path"].as_str() {
        lines.push(Msg::SummaryWritten.fmt(&[&p]));
    }
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_resize_result_reads_in_words() {
        let r = json!({
            "ring": "Ring1",
            "before": {"fr": "54", "diameter_mm": 17.19},
            "after": {"fr": "58", "diameter_mm": 18.46},
            "radial_mm": 0.637,
            "mass_before_g": 3.1, "mass_after_g": 3.3,
            "moved": ["Gem1"],
            "notes": [
                {"kind": "moved", "feature": "Gem1", "values": {"moved_mm": 0.637}, "message": ""},
                {"kind": "rebuilt", "feature": "Setting1", "values": {}, "message": ""},
                {"kind": "row_gap", "feature": null, "values": {"gap_change_mm": 0.06}, "message": ""},
                {"kind": "fixed_position", "feature": "Finding1", "values": {}, "message": ""}
            ],
            "issues": []
        });
        let t = resize_text(&r).expect("text");
        for part in ["Ring1", "54", "58", "Gem1", "Setting1", "Finding1"] {
            assert!(t.contains(part), "{part}: {t}");
        }
        assert!(
            !t.contains("fixed_position") && !t.contains("row_gap"),
            "{t}"
        );
    }

    #[test]
    fn the_summary_recalls_the_hallmark_in_words() {
        let r = json!({
            "metals": [{"material": "gold-18k-yellow", "mass_cast_g": 3.4,
                        "mass_finished_g": 3.3, "wax_g": 0.2, "resin_g": 0.25}],
            "stones": [], "settings": [], "stone_count": 0, "carats": 0.0, "notes": [],
            "legal": [{"material": "gold-18k-yellow", "metal": "gold", "fineness": 750,
                       "legal_title": true, "mass_g": 3.3, "threshold_g": 3.0,
                       "hallmark": "required"}]
        });
        let t = super::super::lot_bj_cast::summary_text(&r).expect("text");
        assert!(t.contains("750"), "{t}");
        assert!(
            !t.contains("required") || t.contains("required from"),
            "{t}"
        );
    }

    #[test]
    fn the_print_advice_reads_in_words() {
        let r = json!({
            "body": "Ring1",
            "best": {"up": [0.0, -0.71, 0.71], "tilt_deg": 45.0, "overhang_mm2": 1.5,
                     "minima": [[0.0, 1.0, 2.0]], "regions": [], "prongs_without_draft": 0},
            "as_is": {"minima": [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]], "overhang_mm2": 20.0},
            "notes": [{"kind": "support_tip", "value": 0.3, "message": ""}]
        });
        let t = print_text(&r).expect("text");
        assert!(t.contains("Ring1") && t.contains("45"), "{t}");
        assert!(!t.contains("support_tip"), "{t}");
    }

    #[test]
    fn the_sprue_result_reads_in_words() {
        let r = json!({"name": "Sprue1", "body": "Ring1", "diameter_mm": 2.4,
                       "end_diameter_mm": 2.64, "length_mm": 6.0, "thickness_mm": 1.8,
                       "section_mm2": 4.5, "notes": ["service_refuses"]});
        let t = sprue_text(&r).expect("text");
        assert!(t.contains("Sprue1") && t.contains("Ring1"), "{t}");
        assert!(!t.contains("service_refuses"), "{t}");
    }

    #[test]
    fn the_render_result_reads_in_words() {
        let r = json!({"gem": "Gem1", "light_return": 0.73, "leakage": 0.07,
                       "surface_reflection": 0.17, "dispersion": null});
        let t = render_text(&r).expect("text");
        assert!(t.contains("Gem1") && t.contains("73"), "{t}");
    }
}
