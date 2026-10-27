//! Hole and thread dialogs, doc 19 lot H (before the 0.1 alpha), part H2: custom tapped
//! holes (editing a thread made at points), pitch or threads per inch, taper and limits
//! fields shared by both dialogs, readable point names, precise reasons of a refused
//! « Validate ».
//!
//! Conception (français) : un filetage posé sur des points est un perçage taraudé
//! (`design.hole`, ADR-0023 §3). Le modifier rouvre donc le dialogue « Perçage », qui
//! doit savoir lire et garder un taraudage personnalisé (revue doc 19, lot H2, R-1551) :
//! en « Taraudé », la même bascule « Normalisé / Personnalisé » que le dialogue
//! « Filetage », et les mêmes champs libres (diamètre nominal, pas ou filets par pouce,
//! angle, conicité, profondeur de filet `profile_depth`, entrées, limites, nom). Les
//! raisons d'un « Valider » grisé sont rédigées ici, en français, depuis les paramètres
//! du dialogue : elles s'affichent à côté des champs, avant l'aperçu du cœur.

use super::*;
use poncelet_core::threads::ThreadSpec;

/// Properties of a custom tapped hole (`standard = "custom"`), removed when the hole goes
/// back to a standard size or leaves « Tapped ». `depth` is the drill depth of a hole:
/// the radial thread depth is `profile_depth`.
pub(crate) const HOLE_CUSTOM_KEYS: &[&str] = &[
    "standard",
    "base",
    "major_diameter",
    "pitch",
    "tpi",
    "flank_angle",
    "taper",
    "profile_depth",
    "custom_name",
    "major_min",
    "major_max",
    "pitch_min",
    "pitch_max",
    "minor_min",
    "minor_max",
];

/// Readable name of a picked point, numbered as in the tree (« Point 2 de Trous », revue
/// doc 19, lot H2, R-1558): the persistent name `Trous/P38` carries the entity id, not
/// its rank in the sketch.
pub(crate) fn point_text(doc: &Document, it: &Json) -> String {
    if let Some(name) = it.as_str()
        && let Some((sk, p)) = name.rsplit_once("/P")
        && let Ok(id) = p.parse::<u32>()
        && let Some(s) = gustave_sketch_tools::sketch_of(doc, sk)
        && let Some(n) = gustave_shell::doc_view::entity_number(&s, id)
    {
        return Msg::SketchPointName.fmt(&[&n, &sk]);
    }
    item_text(it)
}

/// Threads per inch typed in a pitch field (`20 tpi`, `20 filets/pouce`, `20 fpp`).
pub(crate) fn tpi_of(text: &str) -> Option<f64> {
    let t = text.trim().to_lowercase();
    let rest = [
        "threads per inch",
        "filets par pouce",
        "filets/pouce",
        "filet/pouce",
        "tpi",
        "fpp",
    ]
    .iter()
    .find_map(|s| t.strip_suffix(s))?;
    let n = gustave_units::parse_number(rest.trim())?;
    (n.is_finite() && n > 0.0).then_some(n)
}

/// Pitch field of a custom thread (R-1204, R-1560): a pitch in mm, an expression, or
/// threads per inch (`20 tpi`), which writes `tpi` instead of `pitch`.
pub(crate) fn pitch_or_tpi(ui: &mut Ui, doc: &Document, op: &str, params: &mut Json) -> bool {
    field_label(ui, Msg::FieldPitchOrTpi.text());
    let tpi = params.get("tpi").and_then(Json::as_f64);
    let src = match tpi {
        Some(n) => format!("{} tpi", gustave_widgets::numfmt::number(n, 3)),
        None => text_of(params, "pitch"),
    };
    let infos = param_infos(doc);
    let eval = |p: &gustave_widgets::expr_field::ParsedInput| -> Result<String, String> {
        use gustave_widgets::expr_field::ParsedInput;
        let text = match p {
            ParsedInput::Number(n) => format!("{n}"),
            ParsedInput::Quantity(q) => q.to_string(),
            ParsedInput::Expression(e) => e.clone(),
            _ => return Err(String::new()),
        };
        if let Some(n) = tpi_of(&text) {
            return Ok(Msg::PitchFromTpi.fmt(&[&gustave_widgets::numfmt::mm(25.4 / n, 4)]));
        }
        field_quantity(doc, &text, Some(gustave_units::Dimension::LENGTH)).map(|q| q.to_string())
    };
    let is_tpi = |t: &str| tpi_of(t).is_some();
    let r = ValueField::new((op, "pitch"), &src)
        .literal(&is_tpi)
        .params(&infos)
        .evaluator(&eval)
        .live(true)
        .strict(true)
        .keep_invalid(true)
        .show(ui);
    let Some(t) = r.changed.or(r.committed) else {
        return false;
    };
    match tpi_of(&t) {
        Some(n) => {
            if tpi == Some(n) && params.get("pitch").is_none_or(Json::is_null) {
                return false;
            }
            remove(params, "pitch");
            set(params, "tpi", json!(n));
        }
        None => {
            let v = expr_json(&t);
            if params.get("pitch") == Some(&v) && tpi.is_none() {
                return false;
            }
            remove(params, "tpi");
            set(params, "pitch", v);
        }
    }
    true
}

/// Taper of a custom thread (R-1560): `1:16`, a ratio, an angle; empty or « aucune »:
/// parallel. The hint is in the interface language.
pub(crate) fn taper_field(ui: &mut Ui, params: &mut Json) -> bool {
    field_label(ui, Msg::FieldTaper.text());
    let mut taper = text_of(params, "taper");
    if !controls::text_input(ui, &mut taper, Msg::TaperHint.text(), f32::INFINITY).changed() {
        return false;
    }
    let t = taper.trim();
    if t.is_empty() || matches!(t.to_lowercase().as_str(), "aucune" | "aucun" | "none") {
        remove(params, "taper");
    } else {
        set(params, "taper", json!(t));
    }
    true
}

/// « Diameter limits (optional) » of a custom thread (R-1204), shared by the thread and
/// hole dialogs.
pub(crate) fn limits_fold(ui: &mut Ui, doc: &Document, op: &str, params: &mut Json) -> bool {
    let any_limit = poncelet_core::threads::custom::LIMIT_KEYS
        .iter()
        .any(|k| !text_of(params, k).trim().is_empty());
    form_layout::fold(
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
    .unwrap_or(false)
}

/// The single name field of a custom thread (R-1560): the name shown next to its
/// neutral designation, and the name it is saved under in the library.
pub(crate) fn name_field_custom(ui: &mut Ui, params: &mut Json) -> bool {
    field_label(ui, Msg::FieldCustomName.text());
    let mut name = text_of(params, "custom_name");
    if !controls::text_input(ui, &mut name, Msg::FieldCustomName.text(), f32::INFINITY).changed() {
        return false;
    }
    if name.trim().is_empty() {
        remove(params, "custom_name");
    } else {
        set(params, "custom_name", json!(name));
    }
    true
}

/// Thread row of custom properties; `depth_key` holds the radial thread depth (`depth`
/// on a thread, `profile_depth` on a hole).
pub(crate) fn custom_spec_of(doc: &Document, params: &Json, depth_key: &str) -> Option<ThreadSpec> {
    use poncelet_core::threads::{CustomInput, custom::parse_taper, custom_spec};
    let len = |k: &str| base_value(doc, params, k).map(|v| v.0);
    let angle = base_value(doc, params, "flank_angle")
        .map(|(x, is_angle)| if is_angle { x.to_degrees() } else { x });
    let taper = match params.get("taper") {
        Some(Json::String(t)) => parse_taper(t).ok().flatten(),
        Some(Json::Number(n)) => n.as_f64().filter(|r| *r != 0.0),
        _ => None,
    };
    custom_spec(&CustomInput {
        major_mm: len("major_diameter")?,
        pitch_mm: if params.get("tpi").is_some_and(|v| !v.is_null()) {
            None
        } else {
            len("pitch")
        },
        tpi: len("tpi"),
        flank_angle_deg: angle,
        taper_ratio: taper,
        depth_mm: len(depth_key),
        base: None,
        limits: {
            let l = poncelet_core::threads::CustomLimits::from_values(
                poncelet_core::threads::custom::LIMIT_KEYS.map(len),
            );
            (!l.is_empty()).then_some(l)
        },
        name: Some(text_of(params, "custom_name")).filter(|n| !n.trim().is_empty()),
    })
    .ok()
}

/// Thread row of a tapped hole: its designation (`size`) or its custom properties.
pub(crate) fn hole_thread_spec(doc: &Document, params: &Json) -> Option<ThreadSpec> {
    if is_custom_thread(params) {
        return custom_spec_of(doc, params, "profile_depth");
    }
    poncelet_core::threads::internal_designation(&text_of(params, "size"))
        .ok()
        .map(|(d, _)| d.spec.clone())
}

/// « Standard / Custom » switch of a tapped hole (R-1551).
pub(crate) fn tapped_mode_switch(ui: &mut Ui, params: &mut Json) -> bool {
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
            switch_to_custom(params, "size", Some(true), None);
            true
        }
        Some(false) => {
            let base = text_of(params, "base");
            for k in HOLE_CUSTOM_KEYS {
                remove(params, k);
            }
            if !base.is_empty() {
                set(params, "size", json!(base));
            }
            true
        }
        None => false,
    }
}

/// Custom thread fields of a tapped hole (R-1551): the properties a thread made at
/// points writes on its holes.
pub(crate) fn hole_custom_fields(ui: &mut Ui, doc: &Document, params: &mut Json) -> bool {
    let op = "design.hole";
    let mut c = expr(
        ui,
        doc,
        op,
        "major_diameter",
        Msg::FieldMajorDiameter,
        params,
    );
    c |= pitch_or_tpi(ui, doc, op, params);
    c |= expr(ui, doc, op, "flank_angle", Msg::FieldFlankAngle, params);
    c |= taper_field(ui, params);
    c |= expr(ui, doc, op, "profile_depth", Msg::FieldProfileDepth, params);
    c |= starts_field(ui, params);
    c |= limits_fold(ui, doc, op, params);
    c |= name_field_custom(ui, params);
    controls::muted(ui, Msg::ThreadCustomNote.text());
    c
}

/// Dialog state: size and tap drill of the tapped hole at the previous frame.
pub(crate) const HOLE_LAST_SIZE_ID: &str = "poncelet.hole-last-size";

/// Drill diameter of a tapped hole that still holds the tap drill of the previous size:
/// it follows the new size (empty field = tap drill of the size, R-1201); another
/// typed value stays and [`tap_drill_note`] warns (revue doc 19, lot H2, R-1557).
pub(crate) fn follow_tap_drill(ui: &Ui, doc: &Document, params: &mut Json) -> bool {
    let id = egui::Id::unique(HOLE_LAST_SIZE_ID);
    let now = hole_thread_spec(doc, params).map(|s| (s.row_name(), s.tap_drill_mm));
    let before: Option<(String, f64)> = ui.ctx().data(|d| d.get_temp(id));
    ui.ctx().data_mut(|d| match &now {
        Some(n) => {
            d.insert_temp(id, n.clone());
        }
        None => d.remove::<(String, f64)>(id),
    });
    let (Some((old_row, old_tap)), Some((new_row, _))) = (before, now) else {
        return false;
    };
    if old_row == new_row {
        return false;
    }
    match base_value(doc, params, "diameter") {
        Some((d, _)) if (d - old_tap).abs() < 1e-6 => {
            remove(params, "diameter");
            true
        }
        _ => false,
    }
}

/// Typed drill diameter that is not the tap drill of the size: says so, with a button
/// that takes the tap drill (R-1557).
pub(crate) fn tap_drill_note(ui: &mut Ui, doc: &Document, params: &mut Json) -> bool {
    let (Some(spec), Some((d, _))) = (
        hole_thread_spec(doc, params),
        base_value(doc, params, "diameter"),
    ) else {
        return false;
    };
    if (d - spec.tap_drill_mm).abs() < 0.005 {
        return false;
    }
    let warn = gustave_widgets::style::theme(ui.ctx()).palette.warning;
    let tap = gustave_widgets::numfmt::mm(spec.tap_drill_mm, 2);
    controls::colored(
        ui,
        Msg::HoleDrillDiffers.fmt(&[&gustave_widgets::numfmt::mm(d, 2), &spec.row_name(), &tap]),
        warn,
    );
    if Button::new(&Msg::HoleUseTapDrill.fmt(&[&tap]))
        .ghost()
        .height(22.0)
        .show(ui)
        .clicked()
    {
        remove(params, "diameter");
        return true;
    }
    false
}

/// Reasons why « Validate » stays greyed in the hole dialog, worded from the dialog's
/// own values, next to the fields (revue doc 19, lot H2, R-1554): missing or too small
/// counterbore or countersink, tapped hole without a size.
pub(crate) fn hole_reasons(doc: &Document, params: &Json, kind: &str) -> Vec<String> {
    let empty = |k: &str| text_of(params, k).trim().is_empty();
    let len = |k: &str| base_value(doc, params, k).map(|v| v.0);
    let screw = poncelet_core::hole_std::screw_holes(&text_of(params, "size"));
    let mm = |v: f64| gustave_widgets::numfmt::mm(v, 2);
    let mut out = Vec::new();
    match kind {
        "counterbore" => {
            if empty("cbore_diameter") && screw.is_none() {
                out.push(Msg::HoleNeedsValue.fmt(&[&Msg::FieldCboreDiameter.text()]));
            }
            if empty("cbore_depth") && screw.is_none() {
                out.push(Msg::HoleNeedsValue.fmt(&[&Msg::FieldCboreDepth.text()]));
            }
            if let (Some(c), Some(d)) = (len("cbore_diameter"), len("diameter"))
                && c <= d
            {
                out.push(Msg::HoleCboreTooSmall.fmt(&[&mm(c), &mm(d)]));
            }
        }
        "countersink" => {
            if empty("csink_diameter") && screw.and_then(|s| s.csink_diameter).is_none() {
                out.push(Msg::HoleNeedsValue.fmt(&[&Msg::FieldCsinkDiameter.text()]));
            }
            if let (Some(c), Some(d)) = (len("csink_diameter"), len("diameter"))
                && c <= d
            {
                out.push(Msg::HoleCsinkTooSmall.fmt(&[&mm(c), &mm(d)]));
            }
        }
        "tapped" if is_custom_thread(params) => {
            if empty("major_diameter") {
                out.push(Msg::HoleNeedsValue.fmt(&[&Msg::FieldMajorDiameter.text()]));
            }
            if empty("pitch") && empty("tpi") {
                out.push(Msg::HoleNeedsValue.fmt(&[&Msg::FieldPitch.text()]));
            }
        }
        "tapped" if empty("size") => out.push(Msg::HoleNeedsDesignation.text().to_string()),
        _ => {}
    }
    out
}

/// Reason, in the interface language, why a face cannot be threaded, from the English
/// text of `poncelet_core::analyse_face` (revue doc 19, lot H2, R-1554): a fillet is a
/// portion of cylinder, not a whole revolution.
pub(crate) fn face_refusal(e: &str) -> String {
    if e.contains("is a wide cone") {
        // Lot J3 (FIL4-7) : chanfrein, cône trop ouvert.
        Msg::ThreadFaceWideCone.text().to_string()
    } else if e.contains("is planar") {
        Msg::ThreadFacePlanar.text().to_string()
    } else if e.contains("not a full") || e.contains("no axis") {
        Msg::ThreadFacePartial.text().to_string()
    } else {
        Msg::ThreadFaceNotRevolved.text().to_string()
    }
}

/// « Fillet face of Fillet1: a portion of cylinder… Remove it from the list. »
pub(crate) fn face_refused_line(face: &str, e: &str) -> String {
    Msg::ThreadFaceRefused.fmt(&[&readable_element(face), &face_refusal(e)])
}

/// Number of holes created or edited by the dialog that break through the part
/// (output `breaks_through` of the holes of the preview, R-1559).
pub(crate) fn through_holes(
    preview: Option<&Document>,
    editing: Option<&str>,
    doc: &Document,
) -> usize {
    let Some(p) = preview else {
        return 0;
    };
    p.objects()
        .filter(|o| o.kind == "design.hole")
        .filter(|o| doc.by_name(&o.name).is_none() || editing == Some(o.name.as_str()))
        .filter_map(|o| match p.outputs(o.id)?.get("breaks_through") {
            Some(gustave_document::Value::Int(n)) => usize::try_from(*n).ok(),
            _ => None,
        })
        .sum()
}

/// « The hole breaks through the part » under the depth (R-1559).
pub(crate) fn through_note(ui: &mut Ui, holes: usize) {
    if holes == 0 {
        return;
    }
    let warn = gustave_widgets::style::theme(ui.ctx()).palette.warning;
    controls::colored(ui, Msg::HolesBreakThrough.fmt(&[&holes]), warn);
}

/// Dialog state: frame of the last drawing of the thread or hole dialog.
const DIALOG_FRAME_ID: &str = "poncelet.thread-dialog-frame";
/// Dialog state: note of « Save this thread » (R-1205), per dialog.
pub(crate) const THREAD_SAVE_ID: &str = "poncelet.thread-save";

/// States of the thread and hole dialogs kept between frames (egui memory), forgotten
/// when the dialog is opened again (revue doc 19, lot H2, R-1560: after « Cancel », the
/// save message and the chosen pairing do not come back).
pub(crate) fn reset_on_open(ui: &Ui, editing: Option<&str>) {
    let ctx = ui.ctx();
    let now = ctx.cumulative_frame_nr();
    let id = egui::Id::unique(DIALOG_FRAME_ID);
    let last: Option<u64> = ctx.data(|d| d.get_temp(id));
    ctx.data_mut(|d| d.insert_temp(id, now));
    if last.is_some_and(|l| l + 1 >= now) {
        return;
    }
    ctx.data_mut(|d| {
        d.remove::<String>(egui::Id::unique(THREAD_SAVE_ID));
        d.remove::<(String, f64)>(egui::Id::unique(HOLE_LAST_SIZE_ID));
        d.remove::<(String, String)>(egui::Id::unique((
            "poncelet.thread-pair",
            editing.unwrap_or(""),
        )));
    });
}
