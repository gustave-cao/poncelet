//! Revue de la bijouterie (doc 23) : dialogues « Vérifier avant la fonte »
//! (`design.casting.check`, A-01), « Poser dans le métal » (`design.gem.place`, A-03) et
//! « Récapitulatif » (`design.jewel.summary`, A-05), avec leurs résultats rédigés.
//!
//! Conception (français) : les trois dialogues sont dans l'onglet Bijouterie
//! (Sertis › Poser dans le métal ; Fabrication › Vérifier avant la fonte, Récapitulatif).
//! Chaque problème du contrôle est rédigé depuis son `kind` (code `casting.issue`), dans
//! la langue de l'interface ; les endroits fautifs sont marqués dans la vue par le banc
//! de travail (`casting_markers`).

use super::{FormCx, combo, combo_with, expr, path_field, text_of};
use egui::Ui;
use gustave_widgets::Msg;
use gustave_widgets::controls;
use gustave_widgets::form_layout::group_title;
use gustave_widgets::numfmt::number;
use serde_json::Value as Json;

/// « Vérifier avant la fonte ».
pub(crate) fn casting_check_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let mut changed = false;
    group_title(ui, Msg::GroupCastingCheck.text());
    controls::muted(ui, Msg::CastingCheckHint.text());
    let presets = [
        ("standard", Msg::CastingPresetStandard.text()),
        ("fine", Msg::CastingPresetFine.text()),
        ("robust", Msg::CastingPresetRobust.text()),
    ];
    changed |= combo(
        ui,
        "casting-preset",
        Msg::FieldCastingPreset,
        params,
        "preset",
        &presets,
        "standard",
    );
    controls::muted(ui, Msg::TipCastingPreset.text());
    let op = "design.casting.check";
    for (key, label) in [
        ("wall_min", Msg::FieldWallMin),
        ("detail_min", Msg::FieldDetailMin),
        ("opening_min", Msg::FieldOpeningMin),
        ("finger_gap_min", Msg::FieldFingerGap),
        ("stone_gap_min", Msg::FieldStoneGap),
    ] {
        changed |= expr(ui, doc, op, key, label, params);
    }
    controls::muted(ui, Msg::CastingMarkersHint.text());
    changed
}

thread_local! {
    /// Places shown in the view for the last casting check result (set when the result
    /// is written, read by the workbench while the dialog is open). Per thread: the
    /// interface runs on one thread, and tests in parallel do not see each other's.
    static MARKERS: std::cell::RefCell<Vec<([f64; 3], bool)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Shows `markers` in the view (casting check, print advice: doc 23, A-20).
pub(crate) fn set_markers(markers: Vec<([f64; 3], bool)>) {
    MARKERS.with(|m| *m.borrow_mut() = markers);
}

/// Forgets the markers (the dialog that showed them is closed: doc 24, F-29).
pub(crate) fn clear_markers() {
    MARKERS.with(|m| {
        if !m.borrow().is_empty() {
            m.borrow_mut().clear();
        }
    });
}

/// Markers of the last casting check shown.
pub(crate) fn shown_markers() -> Vec<([f64; 3], bool)> {
    MARKERS.with(|m| m.borrow().clone())
}

/// Readable result of `design.casting.check`: verdict, counts, one line per issue.
pub(crate) fn casting_check_text(r: &Json) -> Option<String> {
    let ok = r.get("ok")?.as_bool()?;
    set_markers(casting_markers(r));
    let mut lines = Vec::new();
    lines.push(if ok {
        Msg::CastingOk.text().to_string()
    } else {
        Msg::CastingCounts.fmt(&[
            &r["errors"].as_u64().unwrap_or(0),
            &r["warnings"].as_u64().unwrap_or(0),
        ])
    });
    if ok && r["warnings"].as_u64().unwrap_or(0) > 0 {
        lines.push(Msg::CastingCounts.fmt(&[&0, &r["warnings"].as_u64().unwrap_or(0)]));
    }
    for b in r["bodies"].as_array().into_iter().flatten() {
        lines.push(Msg::CastingBodyLine.fmt(&[
            &b["body"].as_str().unwrap_or_default(),
            &number(b["volume_mm3"].as_f64().unwrap_or(0.0), 1),
            &b["shells"].as_u64().unwrap_or(0),
        ]));
    }
    for i in r["issues"].as_array().into_iter().flatten() {
        let mark = if i["severity"] == "error" {
            Msg::CastingErrorMark.text()
        } else {
            Msg::CastingWarningMark.text()
        };
        lines.push(format!("{mark} — {}", issue_text(i)));
    }
    Some(lines.join("\n"))
}

/// Words of one issue of the casting check (code `casting.issue`).
pub(crate) fn issue_text(i: &Json) -> String {
    let mut f = gustave_document::Fault::new(
        "casting.issue",
        i["message"].as_str().unwrap_or_default().to_string(),
    )
    .with("kind", i["kind"].as_str().unwrap_or_default());
    for key in ["body", "feature", "detail"] {
        if let Some(v) = i[key].as_str() {
            f = f.with(key, v);
        }
    }
    if let Some(values) = i["values"].as_object() {
        for (k, v) in values {
            if let Some(x) = v.as_f64() {
                f = f.with(k, x);
            }
        }
    }
    gustave_shell::doc_view::fault_text(&f)
}

/// Places of the issues of a casting check result: `(position, error)`.
pub(crate) fn casting_markers(r: &Json) -> Vec<([f64; 3], bool)> {
    r["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let a = i["at"].as_array()?;
            let p = [
                a.first()?.as_f64()?,
                a.get(1)?.as_f64()?,
                a.get(2)?.as_f64()?,
            ];
            Some((p, i["severity"] == "error"))
        })
        .collect()
}

/// « Poser dans le métal ».
pub(crate) fn place_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let mut changed = false;
    group_title(ui, Msg::GroupGemPlace.text());
    let gems: Vec<String> = doc
        .objects()
        .filter(|o| o.kind == poncelet_core::jewelry::GEM_KIND)
        .map(|o| o.name.clone())
        .collect();
    if gems.is_empty() {
        controls::muted(ui, Msg::NoGemYet.text());
        return false;
    }
    let opts: Vec<(&str, &str)> = gems.iter().map(|g| (g.as_str(), g.as_str())).collect();
    let last = gems.last().cloned().unwrap_or_default();
    changed |= combo(
        ui,
        "place-gem",
        Msg::FieldGemRef,
        params,
        "gem",
        &opts,
        &last,
    );
    let bodies: Vec<String> = super::body_names(doc)
        .into_iter()
        .filter(|b| !gems.contains(b))
        .collect();
    let body_opts: Vec<(&str, &str)> = bodies.iter().map(|b| (b.as_str(), b.as_str())).collect();
    changed |= combo_with(
        ui,
        "place-target",
        Msg::FieldPlaceTarget,
        params,
        "target",
        &body_opts,
        "",
        Msg::PlaceAuto,
    );
    let hows = [
        ("auto", Msg::PlaceAuto.text()),
        ("flush", Msg::PlaceFlush.text()),
        ("head", Msg::PlaceHead.text()),
    ];
    changed |= combo(
        ui,
        "place-how",
        Msg::FieldPlaceHow,
        params,
        "how",
        &hows,
        "auto",
    );
    changed |= expr(
        ui,
        doc,
        "design.gem.place",
        "depth",
        Msg::FieldPlaceDepth,
        params,
    );
    controls::muted(ui, Msg::PlaceHint.text());
    changed
}

/// Readable result of `design.gem.place`.
pub(crate) fn place_text(r: &Json) -> Option<String> {
    let gem = r.get("gem")?.as_str()?;
    let how = match r["how"].as_str() {
        Some("head") => Msg::PlaceHead.text(),
        _ => Msg::PlaceFlush.text(),
    };
    let mut lines = vec![Msg::PlaceResult.fmt(&[
        &gem,
        &number(r["moved_mm"].as_f64().unwrap_or(0.0), 2),
        &how,
    ])];
    if let Some(g) = r["culet_to_finger_mm"].as_f64() {
        lines.push(Msg::PlaceFinger.fmt(&[&number(g, 2)]));
    }
    Some(lines.join("\n"))
}

/// « Récapitulatif ».
pub(crate) fn summary_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let mut changed = false;
    group_title(ui, Msg::GroupJewelSummary.text());
    changed |= expr(
        ui,
        doc,
        "design.jewel.summary",
        "price_per_gram",
        Msg::FieldPricePerGram,
        params,
    );
    changed |= path_field(
        ui,
        params,
        Msg::FieldSummaryFile,
        "bijou-recapitulatif.pdf",
        None,
        &["pdf", "svg"],
        false,
    );
    if text_of(params, "path").is_empty()
        && let Some(o) = params.as_object_mut()
    {
        o.remove("path");
    }
    controls::muted(ui, Msg::SummaryHint.text());
    changed
}

fn metal_name(id: &str) -> String {
    poncelet_core::material(id).map_or_else(
        || id.to_string(),
        |m| crate::properties::material_label(m.id, m.name).to_string(),
    )
}

/// Readable result of `design.jewel.summary`.
pub(crate) fn summary_text(r: &Json) -> Option<String> {
    let metals = r.get("metals")?.as_array()?;
    let mut lines = Vec::new();
    for m in metals {
        let g = |k: &str| number(m[k].as_f64().unwrap_or(0.0), 2);
        lines.push(Msg::SummaryMetal.fmt(&[
            &metal_name(m["material"].as_str().unwrap_or_default()),
            &g("mass_cast_g"),
            &g("mass_finished_g"),
            &g("wax_g"),
            &g("resin_g"),
        ]));
    }
    if metals.is_empty() {
        lines.push(Msg::SummaryNoMetal.text().to_string());
    }
    if let Some(p) = r["price"].as_f64() {
        lines.push(Msg::SummaryPrice.fmt(&[&number(p, 2)]));
    }
    // Doc 23, A-15 : boucle d'oreille lourde.
    for n in r["notes"].as_array().into_iter().flatten() {
        let g = number(n["mass_g"].as_f64().unwrap_or(0.0), 1);
        let body = n["body"].as_str().unwrap_or_default();
        match n["kind"].as_str() {
            Some("earring_heavy") => lines.push(Msg::SummaryEarringHeavy.fmt(&[&body, &g])),
            Some("earring_very_heavy") => {
                lines.push(Msg::SummaryEarringVeryHeavy.fmt(&[&body, &g]))
            }
            _ => {}
        }
    }
    // Doc 23, A-23 : titre légal et poinçons (France), simple rappel.
    let legal = r["legal"].as_array().map_or(&[][..], Vec::as_slice);
    for l in legal {
        let name = metal_name(l["material"].as_str().unwrap_or_default());
        let fineness = l["fineness"].as_u64().unwrap_or(0);
        let threshold = number(l["threshold_g"].as_f64().unwrap_or(0.0), 0);
        lines.push(match l["hallmark"].as_str() {
            Some("required") => Msg::LegalRequired.fmt(&[&name, &fineness, &threshold]),
            Some("exempt") => Msg::LegalExempt.fmt(&[&name, &fineness, &threshold]),
            Some("not_legal") => Msg::LegalNotLegal.fmt(&[&name, &fineness]),
            _ => Msg::LegalNotCovered.fmt(&[&name]),
        });
    }
    if !legal.is_empty() {
        lines.push(Msg::LegalMakerMark.text().to_string());
    }
    lines.push(Msg::SummaryStones.fmt(&[
        &r["stone_count"].as_u64().unwrap_or(0),
        &number(r["carats"].as_f64().unwrap_or(0.0), 3),
    ]));
    let en = gustave_widgets::i18n::lang() == gustave_widgets::i18n::Lang::En;
    for s in r["stones"].as_array().into_iter().flatten() {
        let (l, w) = (
            s["length_mm"].as_f64().unwrap_or(0.0),
            s["width_mm"].as_f64().unwrap_or(0.0),
        );
        let size = if (l - w).abs() < 1e-9 {
            format!("{} mm", number(l, 2))
        } else {
            format!("{} × {} mm", number(l, 2), number(w, 2))
        };
        let material = s["material"].as_str().unwrap_or_default();
        lines.push(
            Msg::SummaryStone.fmt(&[
                &s["quantity"].as_u64().unwrap_or(0),
                &s[if en { "cut_name_en" } else { "cut_name_fr" }]
                    .as_str()
                    .unwrap_or_default(),
                &size,
                &number(s["depth_mm"].as_f64().unwrap_or(0.0), 2),
                &metal_name(material),
                &number(s["carats_each"].as_f64().unwrap_or(0.0), 3),
            ]),
        );
    }
    for se in r["settings"].as_array().into_iter().flatten() {
        let style =
            poncelet_core::jewelry::setting::Style::parse(se["style"].as_str().unwrap_or_default())
                .map_or("?", |s| if en { s.name_en() } else { s.name_fr() });
        let pct = se["seat_pct"].as_f64().unwrap_or(100.0);
        let (name, gem) = (
            se["name"].as_str().unwrap_or_default(),
            se["gem"].as_str().unwrap_or_default(),
        );
        // Doc 24, F-26 : à 100 %, rien à ouvrir à la fraise.
        lines.push(if pct >= 99.95 {
            Msg::SummarySettingFull.fmt(&[&name, &style, &gem])
        } else {
            Msg::SummarySetting.fmt(&[&name, &style, &gem, &number(pct, 0)])
        });
    }
    if let Some(p) = r["path"].as_str() {
        lines.push(Msg::SummaryWritten.fmt(&[&p]));
    }
    Some(lines.join("\n"))
}

/// A small section drawing of a setting type with one line on what it is for (doc 23,
/// E-39 and §3.2: choose a setting by its picture and its use).
pub(crate) fn setting_picture(ui: &mut Ui, style: poncelet_core::jewelry::setting::Style) {
    use poncelet_core::jewelry::setting::Style;
    let stone: Vec<[f64; 2]> = vec![
        [-3.5, 0.1],
        [-1.8, 1.1],
        [1.8, 1.1],
        [3.5, 0.1],
        [3.5, -0.1],
        [0.0, -3.0],
        [-3.5, -0.1],
    ];
    let frame = [[-6.0, -4.0], [6.0, 2.0]];
    let mirror = |v: &[[f64; 2]]| -> Vec<[f64; 2]> { v.iter().map(|p| [-p[0], p[1]]).collect() };
    let (metal, desc): (Vec<Vec<[f64; 2]>>, Msg) = match style {
        Style::Prong => {
            let left = vec![
                [-2.0, -3.6],
                [-3.9, -0.4],
                [-3.7, 0.6],
                [-3.3, 0.6],
                [-3.4, -0.2],
                [-1.6, -3.6],
            ];
            (vec![mirror(&left), left], Msg::SettingDescProng)
        }
        Style::Bezel | Style::HalfBezel => {
            let left = vec![
                [-4.3, -1.6],
                [-2.4, -1.6],
                [-3.5, -0.2],
                [-3.6, 0.4],
                [-3.1, 0.7],
                [-4.3, 0.5],
            ];
            (
                vec![mirror(&left), left],
                if style == Style::Bezel {
                    Msg::SettingDescBezel
                } else {
                    Msg::SettingDescHalfBezel
                },
            )
        }
        Style::Channel => {
            let left = vec![
                [-4.6, -3.6],
                [-3.6, -3.6],
                [-3.6, -0.2],
                [-3.3, 0.0],
                [-3.6, 0.3],
                [-3.6, 0.6],
                [-4.6, 0.6],
            ];
            (vec![mirror(&left), left], Msg::SettingDescChannel)
        }
        Style::Tension => {
            let left = vec![
                [-5.8, -3.8],
                [-1.0, -3.8],
                [-1.0, -3.3],
                [-3.6, -3.3],
                [-3.6, -0.2],
                [-3.3, 0.0],
                [-3.6, 0.3],
                [-3.6, 0.5],
                [-5.8, 0.5],
            ];
            (vec![mirror(&left), left], Msg::SettingDescTension)
        }
        Style::Illusion => {
            let left = vec![[-5.8, -0.3], [-3.6, -0.3], [-3.4, 0.5], [-5.8, 0.5]];
            (vec![mirror(&left), left], Msg::SettingDescIllusion)
        }
        Style::Bead | Style::Flush | Style::Seat => {
            // Plaque dont la surface affleure la table, trou sous la pierre.
            let plate = vec![
                [-5.8, 1.1],
                [-3.6, 1.1],
                [-3.6, 0.0],
                [-1.4, -3.0],
                [-1.4, -3.8],
                [1.4, -3.8],
                [1.4, -3.0],
                [3.6, 0.0],
                [3.6, 1.1],
                [5.8, 1.1],
                [5.8, -3.8],
                [-5.8, -3.8],
            ];
            let mut v = vec![plate];
            if style == Style::Bead {
                for cx in [-3.6, 3.6] {
                    let circle: Vec<[f64; 2]> = (0..12)
                        .map(|k| {
                            let a = std::f64::consts::TAU * k as f64 / 12.0;
                            [cx + 0.35 * a.cos(), 1.2 + 0.35 * a.sin()]
                        })
                        .collect();
                    v.push(circle);
                }
            }
            (
                v,
                match style {
                    Style::Bead => Msg::SettingDescBead,
                    Style::Flush => Msg::SettingDescFlush,
                    _ => Msg::SettingDescSeat,
                },
            )
        }
    };
    let (rect, _) = ui.allocate_exact_size(egui::vec2(170.0, 72.0), egui::Sense::hover());
    let accent = egui::Color32::from(gustave_widgets::style::theme(ui.ctx()).palette.accent);
    let thin = super::lot_bj_match::stroke(ui, 1.0);
    super::lot_bj_match::draw_scaled(ui, rect, &stone, &frame, thin);
    for m in &metal {
        super::lot_bj_match::draw_scaled(ui, rect, m, &frame, egui::Stroke::new(1.8, accent));
    }
    controls::muted(ui, desc.text());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_casting_result_reads_in_french() {
        gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
        let r = json!({"ok": false, "errors": 1, "warnings": 0, "bodies": [],
            "issues": [{"severity": "error", "kind": "thin", "body": "Ring1",
                        "at": [0.0, 1.0, 2.0], "values": {"thickness_mm": 0.3, "min_mm": 0.5},
                        "message": "thin"}]});
        let t = casting_check_text(&r).expect("text");
        assert!(t.contains("0,3") && t.contains("Ring1"), "{t}");
        assert!(!t.contains("thin"), "{t}");
        assert_eq!(casting_markers(&r), vec![([0.0, 1.0, 2.0], true)]);
    }
}
