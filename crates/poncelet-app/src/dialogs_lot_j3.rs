//! Drilling and threading fixes of wave 4, doc 19 lot J3 (FIL4-x, ENV4-1): the
//! representation of a tapped hole (modelled or drawn, as in the Thread dialog), the
//! support of a stud on a planar face, and the automatic male type on a planar face.
//!
//! Conception (français) : ADR-0025 (révisé au lot J3). Un perçage taraudé modélisé est
//! une seule fonction `design.hole` (`representation = "modeled"`, profil, jeu) : un
//! objet, une étape d'annulation, « Modifier… » rouvre le Perçage avec ses points. La
//! représentation suit la préférence de l'utilisateur (Préférences › Filetages) pour un
//! nouveau perçage, jamais à l'édition (absente : dessinée, comme avant). Les filetages
//! coniques restent dessinés dans le perçage (filets coniques modélisés : outil
//! Filetage).

use super::*;

/// Keys of a modelled tapped hole, removed when the hole is no longer one.
const HOLE_MODEL_KEYS: [&str; 3] = ["representation", "profile", "clearance"];

/// « Representation » of a tapped hole (`design.hole`, ENV4-1): modelled or drawn,
/// default from the preference for a new hole, profile and clearance when modelled.
/// Removes these keys for other hole types and for taper threads.
pub(super) fn hole_representation(
    ui: &mut Ui,
    doc: &Document,
    params: &mut Json,
    editing: Option<&str>,
    tapped: bool,
) -> bool {
    let tapered = family_of_designation(&text_of(params, "size")).is_some_and(Family::tapered);
    let mut changed = false;
    if !tapped || tapered {
        for k in HOLE_MODEL_KEYS {
            if params.get(k).is_some_and(|v| !v.is_null()) {
                remove(params, k);
                changed = true;
            }
        }
        if tapped {
            controls::muted(ui, Msg::HoleReprTaper.text());
        }
        return changed;
    }
    let by_default = lot_i4::modeled_by_default();
    let edit = editing.is_some() || edited_name(doc, params, "design.hole").is_some();
    // Valeur montrée = valeur écrite (R-006), comme dans le dialogue Filetage.
    if params.get("representation").is_none_or(Json::is_null) {
        let default = if !edit && by_default {
            "modeled"
        } else {
            "cosmetic"
        };
        set(params, "representation", json!(default));
        changed = true;
    }
    field_label(ui, Msg::GroupThreadRepresentation.text());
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
    if !edit {
        let shown = if by_default {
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
        let profiles = [
            ("basic", Msg::ProfileBasic.text()),
            ("mean", Msg::ProfileMean.text()),
            ("print", Msg::ProfilePrint.text()),
        ];
        changed |= combo(
            ui,
            "hole-profile",
            Msg::FieldThreadProfile,
            params,
            "profile",
            &profiles,
            "basic",
        );
        if text_of(params, "profile") == "print" {
            changed |= expr(
                ui,
                doc,
                "design.hole",
                "clearance",
                Msg::FieldClearance,
                params,
            );
            controls::muted(ui, Msg::PrintClearanceHelp.text());
        } else if params.get("clearance").is_some_and(|v| !v.is_null()) {
            remove(params, "clearance");
            changed = true;
        }
    } else {
        for k in ["profile", "clearance"] {
            if params.get(k).is_some_and(|v| !v.is_null()) {
                remove(params, k);
                changed = true;
            }
        }
    }
    changed
}

/// Name of the object a dialog edits, read from its prefill (`name` of an existing
/// object of `kind`): the first frame of « Modify » can run before the dialog knows it
/// edits, and a preference must not be written into an existing object then.
pub(super) fn edited_name<'a>(doc: &Document, params: &'a Json, kind: &str) -> Option<&'a str> {
    params
        .get("name")
        .and_then(Json::as_str)
        .filter(|n| doc.by_name(n).is_some_and(|o| o.kind == kind))
}

/// A planar face newly chosen in the Thread dialog makes a stud (FIL4 minor): the type
/// switches to male once per face; the user can still pick female afterwards.
pub(super) fn male_on_new_planar_face(
    ui: &Ui,
    params: &mut Json,
    editing: Option<&str>,
    planar: bool,
) -> bool {
    let id = egui::Id::unique(("poncelet.j3-planar-face", editing.unwrap_or("")));
    let face = text_of(params, "face");
    let seen: Option<String> = ui.ctx().data(|d| d.get_temp(id));
    if !planar {
        if seen.is_some() {
            ui.ctx().data_mut(|d| d.remove::<String>(id));
        }
        return false;
    }
    if seen.as_deref() == Some(face.as_str()) {
        return false;
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, face));
    // À l'édition, le type enregistré reste.
    if editing.is_some() || params.get("kind").and_then(Json::as_str) == Some("external") {
        return false;
    }
    set(params, "kind", json!("external"));
    true
}

/// Support of a stud at the centre of a planar face (FIL4-1): warned when its foot
/// overhangs the face (a foot over a hole or beyond an edge is refused by the core, whose
/// message the dialog already shows).
pub(super) fn stud_support_note(
    ui: &mut Ui,
    doc: &Document,
    params: &Json,
    spec: Option<&poncelet_core::threads::ThreadSpec>,
) {
    let Some(s) = spec else {
        return;
    };
    let Some((_, support)) = poncelet_core::thread_stud::centre_support(
        doc,
        &text_of(params, "face"),
        &text_of(params, "target"),
        0.5 * s.major_mm,
    ) else {
        return;
    };
    use poncelet_core::thread_stud::StudSupport;
    let msg = match support {
        // Hors de la face : le refus du cœur le dit déjà, au pied du dialogue.
        StudSupport::Full | StudSupport::Off => return,
        StudSupport::Partial => Msg::ThreadStudPartial,
    };
    controls::colored(
        ui,
        msg.fmt(&[&gustave_widgets::numfmt::mm(s.major_mm, 2)]),
        gustave_widgets::style::theme(ui.ctx()).palette.warning,
    );
}

/// Holes of a thread at points that break through the part (FIL4-10): said with the
/// field of this dialog (« Drill depth »), which has no « Through all » extent.
pub(super) fn thread_through_note(ui: &mut Ui, holes: usize) {
    let text = match holes {
        0 => return,
        1 => Msg::ThreadBreaksThroughOne.text().to_string(),
        n => Msg::ThreadBreaksThroughMany.fmt(&[&n]),
    };
    let warn = gustave_widgets::style::theme(ui.ctx()).palette.warning;
    controls::colored(ui, text, warn);
}

/// Usual metric sizes, offered first in the size list (ENV4-5).
const COMMON_SIZES: [&str; 9] = [
    "M3x0.5", "M4x0.7", "M5x0.8", "M6x1", "M8x1.25", "M10x1.5", "M12x1.75", "M16x2", "M20x2.5",
];

/// Groups of the size list with the usual sizes first (ENV4-5): when the list is long
/// and holds some of them, « Usual sizes » with those rows, then « All sizes » with every
/// row; otherwise one untitled group.
pub(super) fn common_first<'a>(
    rows: &[&'a poncelet_core::SizeRow],
) -> Vec<(Option<Msg>, Vec<&'a poncelet_core::SizeRow>)> {
    let common: Vec<&poncelet_core::SizeRow> = COMMON_SIZES
        .iter()
        .filter_map(|c| rows.iter().find(|r| r.row == *c).copied())
        .collect();
    if rows.len() <= 12 || common.is_empty() {
        return vec![(None, rows.to_vec())];
    }
    vec![
        (Some(Msg::SizesCommon), common),
        (Some(Msg::SizesAll), rows.to_vec()),
    ]
}
