//! Doc 23, phase 2 (P2) : dialogues des ajouts « utiles » de la revue de la bijouterie —
//! rang de pierres (`design.gem.row` : alliance, rail, pavé, halo).
//!
//! Conception (français) : le dialogue reprend les champs de la pierre (taille,
//! dimensions, matière) puis la disposition. Autour d'une bague, le nombre de pierres
//! et l'écart réel se calculent en direct, par la même fonction que le cœur
//! (`poncelet_core::jewelry::row`) ; les remarques qui comptent avant de valider
//! (alliance complète non remettable à taille, anneau bombé, serti à confier) sont dites
//! sous les champs.

use super::{FormCx, checkbox, combo, combo_with, expr, text_of};
use egui::Ui;
use gustave_document::Value;
use gustave_widgets::Msg;
use gustave_widgets::controls;
use gustave_widgets::form_layout::group_title;
use gustave_widgets::numfmt::number;
use poncelet_core::jewelry::row::{GAP_DEFAULT, around_ring, half_extent};
use poncelet_core::jewelry::setting::Style;
use poncelet_core::jewelry::{GEM_KIND, RING_KIND};
use serde_json::Value as Json;

fn num(params: &Json, key: &str) -> Option<f64> {
    match params.get(key)? {
        Json::Number(n) => n.as_f64(),
        Json::String(t) => poncelet_core::jewelry::parse_number(t),
        _ => None,
    }
}

/// Layouts of a row, in the words of the interface.
fn layouts() -> [(&'static str, &'static str); 4] {
    [
        ("ring", Msg::RowLayoutRing.text()),
        ("line", Msg::RowLayoutLine.text()),
        ("grid", Msg::RowLayoutGrid.text()),
        ("halo", Msg::RowLayoutHalo.text()),
    ]
}

/// Live layout of a row around a ring: (stones, gap, centre spacing).
pub(crate) fn live_ring(
    params: &Json,
    doc: &gustave_document::Document,
) -> Option<(usize, f64, f64)> {
    let (spec, _) = super::lot_bj::spec_of(params)?;
    let gem = spec.build().ok()?;
    let rings: Vec<&gustave_document::Object> =
        doc.objects().filter(|o| o.kind == RING_KIND).collect();
    let ring = match text_of(params, "ring").as_str() {
        "" => *rings.first()?,
        name => doc.by_name(name)?,
    };
    let top = match doc.outputs(ring.id)?.get("top_z")? {
        Value::Real(z) => *z,
        _ => return None,
    };
    let depth = num(params, "depth").unwrap_or(0.0);
    let h = top - depth - gem.top;
    let angle = num(params, "angle").unwrap_or(0.0);
    let half = half_extent(&gem.outline, -angle.to_radians());
    let l = around_ring(
        half,
        h + gem.girdle_bottom,
        num(params, "gap").unwrap_or(GAP_DEFAULT),
        num(params, "arc").unwrap_or(360.0),
        num(params, "count").map(|n| n.round().max(0.0) as usize),
        angle,
    )
    .ok()?;
    Some((l.places.len(), l.gap_mm, l.pitch_mm))
}

/// Stones too deep or too wide for the band, worded (doc 24, F-18): the same rule as
/// the notes of `design.gem.row`.
fn ring_fit(params: &Json, doc: &gustave_document::Document) -> Vec<String> {
    let mut out = Vec::new();
    let Some((spec, _)) = super::lot_bj::spec_of(params) else {
        return out;
    };
    let Ok(gem) = spec.build() else { return out };
    let ring = match text_of(params, "ring").as_str() {
        "" => doc.objects().find(|o| o.kind == RING_KIND),
        name => doc.by_name(name),
    };
    let Some(outs) = ring.and_then(|r| doc.outputs(r.id)) else {
        return out;
    };
    let real = |k: &str| match outs.get(k) {
        Some(Value::Real(x)) => Some(*x),
        _ => None,
    };
    let depth = num(params, "depth").unwrap_or(0.0);
    let finger =
        poncelet_core::jewelry::casting::preset("standard").map_or(0.5, |t| t.finger_gap_min);
    if let Some(th) = real("thickness") {
        let gap = th - depth - (gem.top - gem.bottom);
        if gap < finger {
            out.push(Msg::RowStoneTooDeep.fmt(&[&number(gap, 2), &number(finger, 2)]));
        }
    }
    if let Some(w) = real("width") {
        let angle = num(params, "angle").unwrap_or(0.0);
        let across = 2.0 * half_extent(&gem.outline, (90.0 - angle).to_radians());
        let side = 0.5 * (w - across);
        let min = poncelet_core::jewelry::setting::CAST_DETAIL_MIN;
        if side < min {
            out.push(Msg::RowStoneTooWide.fmt(&[&number(side, 2), &number(min, 2)]));
        }
    }
    out
}

/// « Rang de pierres » (`design.gem.row`).
pub(crate) fn row_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let op = "design.gem.row";
    let doc = cx.doc;
    // La pierre d'abord (comme le dialogue « Pierre »), puis la disposition.
    let mut changed = super::lot_bj::stone_fields(ui, op, params, cx);
    group_title(ui, Msg::GroupRowLayout.text());
    let rings: Vec<String> = doc
        .objects()
        .filter(|o| o.kind == RING_KIND)
        .map(|o| o.name.clone())
        .collect();
    let default_layout = if rings.is_empty() { "line" } else { "ring" };
    let lay = layouts();
    changed |= combo(
        ui,
        "row-layout",
        Msg::FieldRowLayout,
        params,
        "layout",
        &lay,
        default_layout,
    );
    let layout = match text_of(params, "layout").as_str() {
        "" => default_layout.to_string(),
        t => t.to_string(),
    };
    let gems: Vec<String> = doc
        .objects()
        .filter(|o| o.kind == GEM_KIND)
        .map(|o| o.name.clone())
        .collect();
    let bodies: Vec<String> = super::body_names(doc)
        .into_iter()
        .filter(|b| !gems.contains(b))
        .collect();
    let body_opts: Vec<(&str, &str)> = bodies.iter().map(|b| (b.as_str(), b.as_str())).collect();
    match layout.as_str() {
        "ring" => {
            let opts: Vec<(&str, &str)> = rings.iter().map(|r| (r.as_str(), r.as_str())).collect();
            let first = rings.first().cloned().unwrap_or_default();
            changed |= combo(
                ui,
                "row-ring",
                Msg::FieldRowRing,
                params,
                "ring",
                &opts,
                &first,
            );
            changed |= expr(ui, doc, op, "arc", Msg::FieldRowArc, params);
            controls::muted(ui, Msg::RowArcHint.text());
            // Doc 24, F-28 : quart de tour d'une baguette en travers de l'anneau.
            changed |= expr(ui, doc, op, "angle", Msg::FieldRotation, params);
        }
        "halo" => {
            let opts: Vec<(&str, &str)> = gems.iter().map(|g| (g.as_str(), g.as_str())).collect();
            let last = gems.last().cloned().unwrap_or_default();
            changed |= combo(
                ui,
                "row-around",
                Msg::FieldRowAround,
                params,
                "around",
                &opts,
                &last,
            );
            changed |= combo_with(
                ui,
                "row-frame",
                Msg::FieldRowFrame,
                params,
                "target",
                &body_opts,
                "",
                Msg::RowFrameAuto,
            );
        }
        _ => {
            let last = bodies.last().cloned().unwrap_or_default();
            changed |= combo(
                ui,
                "row-target",
                Msg::FieldRowFrame,
                params,
                "target",
                &body_opts,
                &last,
            );
            changed |= expr(ui, doc, op, "x", Msg::FieldRowX, params);
            changed |= expr(ui, doc, op, "y", Msg::FieldRowY, params);
            changed |= expr(ui, doc, op, "direction", Msg::FieldRowDirection, params);
            if layout == "grid" {
                changed |= expr(ui, doc, op, "rows", Msg::FieldRowRows, params);
                changed |= checkbox(ui, Msg::FieldRowStagger, params, "stagger", false);
            }
        }
    }
    changed |= expr(ui, doc, op, "count", Msg::FieldRowCount, params);
    changed |= expr(ui, doc, op, "gap", Msg::FieldRowGap, params);
    group_title(ui, Msg::FieldRowStyle.text());
    let styles: Vec<(&str, &str)> = [
        Style::Bead,
        Style::Seat,
        Style::Flush,
        Style::Channel,
        Style::Prong,
    ]
    .iter()
    .map(|s| (s.id(), super::lot_bj::style_name(*s)))
    .chain(std::iter::once(("none", Msg::RowStyleNone.text())))
    .collect();
    changed |= combo(
        ui,
        "row-style",
        Msg::FieldRowStyle,
        params,
        "style",
        &styles,
        "bead",
    );
    let style = text_of(params, "style");
    if let Some(st) = Style::parse(if style.is_empty() { "bead" } else { &style }) {
        super::lot_bj_cast::setting_picture(ui, st);
        // Doc 24, F-28 : forme des ajours et état des sertis du rang.
        if matches!(st, Style::Bead | Style::Seat | Style::Flush) {
            let shapes = [
                ("outline", Msg::HoleOutline.text()),
                ("round", Msg::HoleRound.text()),
                ("square", Msg::HoleSquare.text()),
                ("cone", Msg::HoleCone.text()),
            ];
            changed |= combo(
                ui,
                "row-hole-shape",
                Msg::FieldHoleShape,
                params,
                "hole_shape",
                &shapes,
                "outline",
            );
        }
        if st != Style::Seat {
            changed |= super::lot_bj::state_field(ui, params).0;
        }
    }
    // Ce qui compte avant de valider.
    let warn = gustave_widgets::style::theme(ui.ctx()).palette.warning;
    if layout == "ring" {
        if let Some((n, gap, pitch)) = live_ring(params, doc) {
            controls::label(
                ui,
                Msg::RowLive.fmt(&[&n, &number(gap, 2), &number(pitch, 2)]),
            );
        }
        if num(params, "arc").unwrap_or(360.0) > 359.999 {
            controls::colored(ui, Msg::RowNotResizable.text(), warn);
        }
        let ring = match text_of(params, "ring").as_str() {
            "" => rings.first().cloned().unwrap_or_default(),
            r => r.to_string(),
        };
        let flat = doc
            .by_name(&ring)
            .and_then(|o| o.props.get("profile"))
            .is_some_and(|v| matches!(v, Value::Text(t) if t == "flat"));
        if !flat && !rings.is_empty() && style != "none" {
            controls::colored(ui, Msg::RowDomed.text(), warn);
        }
    }
    if layout == "ring" && style != "none" && style != "prong" {
        for t in ring_fit(params, doc) {
            controls::colored(ui, t, warn);
        }
    }
    if layout == "halo" && !rings.is_empty() && text_of(params, "target").is_empty() {
        controls::colored(ui, Msg::RowHaloUnsupported.text(), warn);
    }
    if matches!(style.as_str(), "" | "bead" | "channel") {
        controls::muted(ui, Msg::RowSubcontract.text());
    }
    controls::muted(ui, Msg::RowHint.text());
    changed
}

/// Readable result of `design.gem.row`.
pub(crate) fn row_text(r: &Json) -> Option<String> {
    let n = r.get("count")?.as_u64()?;
    let mut lines = vec![Msg::RowResult.fmt(&[
        &n,
        &number(r["carats_total"].as_f64().unwrap_or(0.0), 2),
        &number(r["gap_mm"].as_f64().unwrap_or(0.0), 2),
    ])];
    if let Some(f) = r["frame"].as_str() {
        lines.push(Msg::RowFrame.fmt(&[&f]));
    }
    for n in r["notes"].as_array().into_iter().flatten() {
        let t = match n["kind"].as_str() {
            Some("not_resizable") => Msg::RowNotResizable.text().to_string(),
            Some("gap_wider") => {
                Msg::RowGapWider.fmt(&[&number(n["values"]["gap_mm"].as_f64().unwrap_or(0.0), 2)])
            }
            Some("subcontract") => Msg::RowSubcontract.text().to_string(),
            Some("domed_band") => Msg::RowDomed.text().to_string(),
            Some("stone_too_deep") => Msg::RowStoneTooDeep.fmt(&[
                &number(n["values"]["gap_mm"].as_f64().unwrap_or(0.0), 2),
                &number(n["values"]["min_mm"].as_f64().unwrap_or(0.0), 2),
            ]),
            Some("stone_too_wide") => Msg::RowStoneTooWide.fmt(&[
                &number(n["values"]["side_mm"].as_f64().unwrap_or(0.0), 2),
                &number(n["values"]["min_mm"].as_f64().unwrap_or(0.0), 2),
            ]),
            Some("halo_unsupported") => Msg::RowHaloUnsupported.text().to_string(),
            _ => continue,
        };
        lines.push(t);
    }
    Some(lines.join("\n"))
}

/// « Bélière ou tige » (`design.finding`, doc 23, A-15).
pub(crate) fn finding_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    use poncelet_core::jewelry::finding::{FindingType, alerts, dims};
    let op = "design.finding";
    let doc = cx.doc;
    let mut changed = false;
    group_title(ui, Msg::FieldFindingType.text());
    let types = [
        ("bail", Msg::FindingBail.text()),
        ("post", Msg::FindingPost.text()),
        ("sprue", Msg::FindingSprue.text()),
    ];
    changed |= combo(
        ui,
        "finding-type",
        Msg::FieldFindingType,
        params,
        "type",
        &types,
        "bail",
    );
    let kind = FindingType::parse(&text_of(params, "type")).unwrap_or(FindingType::Bail);
    let gems: Vec<String> = doc
        .objects()
        .filter(|o| o.kind == GEM_KIND)
        .map(|o| o.name.clone())
        .collect();
    let bodies: Vec<String> = super::body_names(doc)
        .into_iter()
        .filter(|b| !gems.contains(b))
        .collect();
    let body_opts: Vec<(&str, &str)> = bodies.iter().map(|b| (b.as_str(), b.as_str())).collect();
    changed |= combo_with(
        ui,
        "finding-target",
        Msg::FieldJoinBody,
        params,
        "target",
        &body_opts,
        "",
        Msg::JoinNone,
    );
    match kind {
        FindingType::Bail => {
            changed |= expr(ui, doc, op, "chain", Msg::FieldFindingChain, params);
            changed |= expr(ui, doc, op, "inside", Msg::FieldFindingInside, params);
            changed |= expr(ui, doc, op, "wire", Msg::FieldFindingWire, params);
        }
        FindingType::Post => {
            changed |= expr(ui, doc, op, "inside", Msg::FieldFindingPost, params);
        }
        // Doc 23, A-19 : tige de coulée (créée par « Tige de coulée », modifiable ici).
        FindingType::Sprue => {
            changed |= expr(ui, doc, op, "inside", Msg::FieldSprueDiameter, params);
            changed |= expr(ui, doc, op, "length", Msg::FieldSprueLength, params);
            for (key, label) in [
                ("dx", Msg::FieldSprueDx),
                ("dy", Msg::FieldSprueDy),
                ("dz", Msg::FieldSprueDz),
            ] {
                changed |= expr(ui, doc, op, key, label, params);
            }
        }
    }
    for (key, label) in [
        ("x", Msg::FieldFindingX),
        ("y", Msg::FieldFindingY),
        ("z", Msg::FieldFindingZ),
    ] {
        changed |= expr(ui, doc, op, key, label, params);
    }
    let chain = num(params, "chain");
    let fourth = if kind == FindingType::Sprue {
        num(params, "length")
    } else {
        num(params, "wire")
    };
    if let Ok(d) = dims(kind, chain, num(params, "inside"), fourth) {
        let line = match kind {
            FindingType::Bail => {
                Msg::FindingBailLive.fmt(&[&number(d.inside, 2), &number(d.wire, 2)])
            }
            FindingType::Sprue => Msg::SprueLive.fmt(&[
                &number(d.inside, 2),
                &number(d.wire, 2),
                &number(d.height, 1),
            ]),
            FindingType::Post => Msg::FindingPostLive.fmt(&[
                &number(d.wire, 2),
                &number(d.inside, 2),
                &number(d.height, 2),
            ]),
        };
        controls::label(ui, line);
        let warn = gustave_widgets::style::theme(ui.ctx()).palette.warning;
        for a in alerts(&d, chain) {
            controls::colored(ui, super::lot_bj::alert_text(&a), warn);
        }
    }
    controls::muted(
        ui,
        match kind {
            FindingType::Bail => Msg::FindingBailHint.text(),
            FindingType::Post => Msg::FindingPostHint.text(),
            FindingType::Sprue => Msg::SprueHint.text(),
        },
    );
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_bail_is_sized_from_the_chain_in_the_dialog_words() {
        use poncelet_core::jewelry::finding::{FindingType, dims};
        let d = dims(
            FindingType::Bail,
            num(&json!({"chain": "2,5"}), "chain"),
            None,
            None,
        )
        .expect("bail");
        assert!((d.inside - 4.25).abs() < 1e-9);
        let t = Msg::FindingBailLive.fmt(&[&number(d.inside, 2), &number(d.wire, 2)]);
        assert!(t.contains("4,25") || t.contains("4.25"), "{t}");
    }

    #[test]
    fn the_row_result_reads_in_words() {
        let r = json!({"count": 22, "carats_total": 0.66, "gap_mm": 0.21, "frame": null,
                       "notes": [{"kind": "not_resizable", "values": {}},
                                 {"kind": "gap_wider", "values": {"gap_mm": 0.21}}]});
        let t = row_text(&r).expect("text");
        assert!(t.contains("22"), "{t}");
        assert!(t.contains(Msg::RowNotResizable.text()), "{t}");
        assert!(!t.contains("not_resizable"), "{t}");
    }
}
