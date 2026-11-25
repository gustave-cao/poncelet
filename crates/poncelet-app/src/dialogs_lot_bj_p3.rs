//! Doc 23, phase 3 (P3) : dialogues des ajouts « plus tard » de la revue de la
//! bijouterie — changer la taille d'une bague (`design.ring.resize`).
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
    if let Some((_, d)) = rings.iter().find(|r| r.0 == chosen) {
        let c = d * std::f64::consts::PI;
        controls::label(
            ui,
            Msg::ResizeFrom.fmt(&[
                &super::lot_bj::size_in(poncelet_core::jewelry::ring::System::Fr, c),
                &number(*d, 2),
            ]),
        );
    }
    changed |= super::lot_bj::size_fields(ui, params, None);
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
        assert!(!t.contains("fixed_position") && !t.contains("row_gap"), "{t}");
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
        assert!(!t.contains("required") || t.contains("required from"), "{t}");
    }
}
