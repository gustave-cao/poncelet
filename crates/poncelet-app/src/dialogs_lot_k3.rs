//! Hole dialog, doc 19 lot K3 (feedback before the release): three independent choices
//! that combine freely — the entry, the hole and its bottom (ADR-0028).
//!
//! Conception (français) : le dialogue suit l'ordre du perçage réel : **Position** (face,
//! puis où percer), **Entrée** (simple, lamage, fraisure, lamage + fraisure, chanfrein),
//! **Trou** (simple, passage de vis, taraudé) et **Fond** (débouchant, borgne, jusqu'à une
//! face ; pointe de foret ou fond plat). Chaque choix est une rangée d'options séparée
//! ([`choice_row`]) : le lot K4 crée en parallèle des icônes et un widget de choix à
//! icônes ; la passe d'intégration remplacera cette seule fonction.
//!
//! Un seul champ par grandeur : les valeurs normalisées proposées d'après la taille de vis
//! (lamage ISO 4762, fraisure d'après la famille de tête choisie — ISO 10642 par défaut,
//! ou ISO 7721 —, passage ISO 273 — tables non relues contre la norme) s'affichent
//! **dans** le champ vide (texte d'attente) ; le cœur les prend tant que le champ reste
//! vide, une valeur saisie les remplace.
//!
//! Lecture des anciens perçages (même règle que le cœur) : `hole_type = counterbore` se
//! montre « Lamage » + « Passage de vis » (ou « Simple » sans taille de vis) ; un trou
//! simple avec une taille de vis et sans diamètre est un passage de vis. Rien n'est écrit
//! à l'ouverture : un ancien perçage rouvert sans modification ne change pas ; le premier
//! choix cliqué écrit le nouveau modèle (`hole_type`, `entry`).

use super::*;
use gustave_widgets::Icon;
use gustave_widgets::icon_choice::{IconOption, icon_choice};
use poncelet_core::hole_model::{Entry, Extent, HoleModel, Nature, Tip};
use poncelet_core::hole_std::{CsinkHead, Fit, ScrewHoles, screw_holes};

const OP: &str = "design.hole";

/// Properties of each entry form (removed when another entry is chosen).
const ENTRY_KEYS: &[&str] = &[
    "cbore_diameter",
    "cbore_depth",
    "csink_diameter",
    "csink_angle",
    "csink_head",
    "chamfer",
];

/// Keys an entry uses.
fn entry_keys(e: Entry) -> &'static [&'static str] {
    match e {
        Entry::Simple => &[],
        Entry::Counterbore => &["cbore_diameter", "cbore_depth"],
        Entry::Countersink => &["csink_diameter", "csink_angle", "csink_head"],
        Entry::CounterboreCountersink => &[
            "cbore_diameter",
            "cbore_depth",
            "csink_diameter",
            "csink_angle",
        ],
        Entry::Chamfer => &["chamfer"],
    }
}

/// `true` for an old `hole_type` that held the entry (`counterbore`, `countersink`).
fn legacy_entry_type(params: &Json) -> bool {
    matches!(
        text_of(params, "hole_type")
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "counterbore" | "counterbored" | "cbore" | "countersink" | "countersunk" | "csink"
    )
}

/// Screw of the hole size (`M6`, also the base of a thread designation `M6x1`).
fn screw(params: &Json) -> Option<&'static ScrewHoles> {
    screw_holes(&text_of(params, "size"))
}

/// Entry and nature shown by the dialog (old documents read as by the core).
pub(crate) fn shown_model(params: &Json) -> HoleModel {
    let ht = text_of(params, "hole_type");
    let entry = text_of(params, "entry");
    let mut m = HoleModel::read(Some(&ht), Some(&entry)).unwrap_or(HoleModel {
        entry: Entry::Simple,
        nature: Nature::Simple,
    });
    let no_diameter = text_of(params, "diameter").trim().is_empty();
    match m.nature {
        // Ancien lamé sans taille de vis : le diamètre se saisit (trou simple).
        Nature::Clearance if legacy_entry_type(params) && screw(params).is_none() => {
            m.nature = Nature::Simple;
        }
        // Trou simple avec une taille de vis et sans diamètre (avant R-1201) : passage.
        Nature::Simple if no_diameter && screw(params).is_some() => m.nature = Nature::Clearance,
        _ => {}
    }
    m
}

/// Extent shown by the dialog (empty: blind).
pub(crate) fn shown_extent(params: &Json) -> Extent {
    Extent::parse(&text_of(params, "extent")).unwrap_or(Extent::Blind)
}

/// Bottom shown by the dialog: `bottom`, or an old flat drill point (0 or 180°).
pub(crate) fn shown_tip(doc: &Document, params: &Json) -> Tip {
    if let Ok(Tip::Flat) = Tip::parse(&text_of(params, "bottom")) {
        return Tip::Flat;
    }
    match angle_of(doc, params, "drill_point") {
        Some(a) if a <= 1e-9 || a >= std::f64::consts::PI - 1e-9 => Tip::Flat,
        _ => Tip::Point,
    }
}

/// Angle of a field, in radians (a plain number is in degrees).
fn angle_of(doc: &Document, params: &Json, key: &str) -> Option<f64> {
    base_value(doc, params, key).map(|(x, is_angle)| if is_angle { x } else { x.to_radians() })
}

/// Length of a field, in mm.
fn len_of(doc: &Document, params: &Json, key: &str) -> Option<f64> {
    base_value(doc, params, key)
        .map(|v| v.0)
        .filter(|v| *v > 0.0)
}

/// Drill diameter the core will use: the typed one, the tap drill, or the clearance of
/// the screw size.
pub(crate) fn drill_diameter(doc: &Document, params: &Json, m: HoleModel) -> Option<f64> {
    if let Some(d) = len_of(doc, params, "diameter") {
        return Some(d);
    }
    match m.nature {
        Nature::Tapped => lot_h2::hole_thread_spec(doc, params).map(|s| s.tap_drill_mm),
        _ => screw(params).map(|t| t.clearance(fit_of(params))),
    }
}

fn fit_of(params: &Json) -> Fit {
    text_of(params, "fit").parse().unwrap_or(Fit::Normal)
}

/// Counterbore diameter and depth (typed, else proposed by the screw size).
fn cbore_of(doc: &Document, params: &Json) -> (Option<f64>, Option<f64>) {
    let t = screw(params);
    (
        len_of(doc, params, "cbore_diameter").or(t.map(|t| t.cbore_diameter)),
        len_of(doc, params, "cbore_depth").or(t.map(|t| t.cbore_depth())),
    )
}

/// Countersink diameter (typed, else proposed for a countersink entry).
fn csink_of(doc: &Document, params: &Json, m: HoleModel) -> Option<f64> {
    len_of(doc, params, "csink_diameter").or(match m.entry {
        Entry::Countersink => screw(params).and_then(|t| t.csink_diameter(head_of(params))),
        _ => None,
    })
}

/// Countersunk head family (`csink_head`; absent: [`CsinkHead::DEFAULT`], ISO 10642).
fn head_of(params: &Json) -> CsinkHead {
    text_of(params, "csink_head")
        .parse()
        .unwrap_or(CsinkHead::DEFAULT)
}

fn csink_angle_of(doc: &Document, params: &Json) -> f64 {
    angle_of(doc, params, "csink_angle").unwrap_or(std::f64::consts::FRAC_PI_2)
}

/// Depth of the entry below the face, as the core computes it.
pub(crate) fn entry_depth(doc: &Document, params: &Json, m: HoleModel) -> Option<f64> {
    match m.entry {
        Entry::Simple => Some(0.0),
        Entry::Counterbore | Entry::CounterboreCountersink => cbore_of(doc, params).1,
        Entry::Countersink => {
            let (cd, d) = (csink_of(doc, params, m)?, drill_diameter(doc, params, m)?);
            Some(((0.5 * (cd - d)) / (0.5 * csink_angle_of(doc, params)).tan()).max(0.0))
        }
        Entry::Chamfer => len_of(doc, params, "chamfer"),
    }
}

/// « 11 mm d'après M6 » for a value proposed by the screw size.
fn proposed(v: f64, params: &Json) -> String {
    let size = screw(params).map_or_else(String::new, |t| t.name.to_string());
    Msg::HoleProposed.fmt(&[&gustave_widgets::numfmt::mm(v, 2), &size])
}

/// One row of mutually exclusive options with their tooltips; returns the clicked one.
///
/// Conception : point unique de rendu des choix du perçage (entrée, trou, fond, pointe) ;
/// le widget de choix à icônes du lot K4 le remplacera lors de la passe d'intégration.
fn choice_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: Option<Msg>,
    options: &[(T, Msg, Msg)],
    current: T,
) -> Option<T> {
    if let Some(l) = label {
        field_label(ui, l.text());
    }
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for (value, text, tip) in options {
            if controls::choice(ui, *value == current, text.text())
                .on_hover_text(tip.text())
                .clicked()
                && *value != current
            {
                picked = Some(*value);
            }
        }
    });
    picked
}

/// A row of icon tiles (lot K4 widget): the section of the hole shows the choice at a
/// glance, the tooltip says it in words.
fn icon_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: &'static str,
    options: &[(T, Msg, Msg)],
    icon: fn(T) -> Icon,
    current: T,
) -> Option<T> {
    let tiles: Vec<IconOption<'_, T>> = options
        .iter()
        .map(|(v, text, tip)| IconOption::new(*v, icon(*v), text.text()).tip(tip.text()))
        .collect();
    icon_choice(ui, id, Some(current), &tiles).filter(|v| *v != current)
}

fn entry_icon(e: Entry) -> Icon {
    match e {
        Entry::Simple => Icon::HoleEntrySimple,
        Entry::Counterbore => Icon::HoleCounterbore,
        Entry::Countersink => Icon::HoleCountersink,
        Entry::CounterboreCountersink => Icon::HoleCounterboreCountersink,
        Entry::Chamfer => Icon::HoleEntryChamfer,
    }
}

fn nature_icon(n: Nature) -> Icon {
    match n {
        Nature::Simple => Icon::HoleSimple,
        Nature::Clearance => Icon::HoleClearance,
        Nature::Tapped => Icon::HoleTapped,
    }
}

fn extent_icon(x: Extent) -> Icon {
    match x {
        Extent::ThroughAll => Icon::HoleThrough,
        Extent::Blind => Icon::HoleBlindDrill,
        Extent::UpToFace => Icon::HoleToFace,
    }
}

fn tip_icon(t: Tip) -> Icon {
    match t {
        Tip::Point => Icon::HoleBlindDrill,
        Tip::Flat => Icon::HoleBlindFlat,
    }
}

/// Writes the entry and the nature (new model) after a choice of the dialog.
fn write_model(params: &mut Json, m: HoleModel) {
    set(params, "hole_type", json!(m.nature.as_str()));
    set(params, "entry", json!(m.entry.as_str()));
}

/// The hole dialog.
pub(crate) fn hole_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    lot_h2::reset_on_open(ui, cx.editing);
    let doc = cx.doc;
    let mut changed = false;
    // 1. Position : la face, puis où percer.
    group_title(ui, Msg::GroupHolePosition.text());
    changed |= element_picker(ui, cx, Msg::FieldFace, params, "face", PickedKind::Face);
    changed |= hole_positions(ui, params, cx);
    changed |= follow_nature(params);
    let mut m = shown_model(params);
    // 2. Entrée.
    group_title(ui, Msg::GroupHoleEntry.text());
    let entries = [
        (Entry::Simple, Msg::EntrySimple, Msg::TipEntrySimple),
        (
            Entry::Counterbore,
            Msg::EntryCounterbore,
            Msg::TipEntryCounterbore,
        ),
        (
            Entry::Countersink,
            Msg::EntryCountersink,
            Msg::TipEntryCountersink,
        ),
        (
            Entry::CounterboreCountersink,
            Msg::EntryCboreCsink,
            Msg::TipEntryCboreCsink,
        ),
        (Entry::Chamfer, Msg::EntryChamfer, Msg::TipEntryChamfer),
    ];
    if let Some(e) = icon_row(ui, "hole_entry", &entries, entry_icon, m.entry) {
        for k in ENTRY_KEYS {
            if !entry_keys(e).contains(k) {
                remove(params, k);
            }
        }
        m.entry = e;
        write_model(params, m);
        changed = true;
    }
    changed |= entry_fields(ui, doc, params, m);
    // 3. Trou.
    group_title(ui, Msg::GroupHoleKind.text());
    let natures = [
        (Nature::Simple, Msg::NatureSimple, Msg::TipNatureSimple),
        (
            Nature::Clearance,
            Msg::NatureClearance,
            Msg::TipNatureClearance,
        ),
        (Nature::Tapped, Msg::NatureTapped, Msg::TipNatureTapped),
    ];
    if let Some(n) = icon_row(ui, "hole_nature", &natures, nature_icon, m.nature) {
        switch_nature(params, m.nature, n);
        m.nature = n;
        write_model(params, m);
        changed = true;
    }
    changed |= match m.nature {
        Nature::Simple => expr(ui, doc, OP, "diameter", Msg::FieldDiameter, params),
        Nature::Clearance => clearance_fields(ui, doc, params),
        Nature::Tapped => tapped_fields(ui, doc, params, m),
    };
    changed |= lot_j3::hole_representation(ui, doc, params, cx.editing, m.nature == Nature::Tapped);
    // 4. Fond.
    changed |= bottom_fields(ui, params, cx, m);
    // Ce qui empêche de valider, dit à côté des champs.
    if !text_of(params, "face").is_empty() || !text_of(params, "sketch").is_empty() {
        let warn = gustave_widgets::style::theme(ui.ctx()).palette.warning;
        for r in reasons(doc, params, m) {
            controls::colored(ui, r, warn);
        }
    }
    changed
}

/// Fields of the entry, empty by default, showing the proposed standard values.
fn entry_fields(ui: &mut Ui, doc: &Document, params: &mut Json, m: HoleModel) -> bool {
    let t = screw(params);
    let mut c = false;
    if m.entry.has_counterbore() {
        let hd = t.map(|t| proposed(t.cbore_diameter, params));
        let hh = t.map(|t| proposed(t.cbore_depth(), params));
        c |= expr_hinted(
            ui,
            doc,
            OP,
            "cbore_diameter",
            Msg::FieldCboreDiameter,
            params,
            hd.as_deref(),
        );
        c |= expr_hinted(
            ui,
            doc,
            OP,
            "cbore_depth",
            Msg::FieldCboreDepth,
            params,
            hh.as_deref(),
        );
    }
    if m.entry.has_countersink() {
        // Fraisure seule : proposée d'après la famille de tête fraisée (ISO 10642 par
        // défaut, ou ISO 7721) ; fraisure de l'arête d'un lamage : pas de valeur
        // normalisée, donc pas de choix de tête.
        if m.entry == Entry::Countersink {
            let heads = [
                (
                    CsinkHead::Iso10642,
                    Msg::CsinkHeadIso10642,
                    Msg::TipCsinkHeadIso10642,
                ),
                (
                    CsinkHead::Iso7721,
                    Msg::CsinkHeadIso7721,
                    Msg::TipCsinkHeadIso7721,
                ),
            ];
            if let Some(h) = choice_row(ui, Some(Msg::FieldCsinkHead), &heads, head_of(params)) {
                set(params, "csink_head", json!(h.as_str()));
                c = true;
            }
        }
        let hd = match m.entry {
            Entry::Countersink => t
                .and_then(|t| t.csink_diameter(head_of(params)))
                .map(|v| proposed(v, params)),
            _ => None,
        };
        c |= expr_hinted(
            ui,
            doc,
            OP,
            "csink_diameter",
            Msg::FieldCsinkDiameter,
            params,
            hd.as_deref(),
        );
        c |= expr_hinted(
            ui,
            doc,
            OP,
            "csink_angle",
            Msg::FieldCsinkAngle,
            params,
            Some("90°"),
        );
    }
    if m.entry == Entry::Chamfer {
        c |= expr(ui, doc, OP, "chamfer", Msg::FieldEntryChamfer, params);
    }
    if m.entry != Entry::Simple && t.is_some() {
        controls::muted(ui, Msg::HoleTablesNote.text());
    }
    c
}

/// Size written for the other nature (R-006, as before lot K3): a screw size on a tapped
/// hole becomes its designation (`M6` → `M6x1`); a designation on another hole becomes
/// the screw of the same nominal diameter (`M6x1` → `M6`), else no size; a custom
/// thread and a drilling practice only belong to a tapped hole.
fn follow_nature(params: &mut Json) -> bool {
    let size = text_of(params, "size");
    if text_of(params, "hole_type") == "tapped" {
        if HOLE_SIZES.contains(&size.as_str())
            && let Some(row) = row_of_designation(&size)
        {
            set(params, "size", json!(row));
            return true;
        }
        return false;
    }
    let mut changed = false;
    if is_custom_thread(params) {
        for k in lot_h2::HOLE_CUSTOM_KEYS {
            remove(params, k);
        }
        changed = true;
    }
    if !size.is_empty() && !HOLE_SIZES.contains(&size.as_str()) {
        let nominal = size
            .split(['x', 'X', '-'])
            .next()
            .unwrap_or_default()
            .trim();
        if HOLE_SIZES.contains(&nominal) {
            set(params, "size", json!(nominal));
        } else {
            remove(params, "size");
        }
        remove(params, "drill_practice");
        changed = true;
    }
    changed
}

/// Keys and values that follow a change of the nature of the hole.
pub(crate) fn switch_nature(params: &mut Json, from: Nature, to: Nature) {
    let size = text_of(params, "size");
    if from == Nature::Tapped {
        // Sortie de Taraudé : plus de taraudage personnalisé (R-1551), ni de longueur
        // filetée ; la vis de même diamètre nominal (M6x1 → M6), sinon plus de taille.
        for k in lot_h2::HOLE_CUSTOM_KEYS {
            remove(params, k);
        }
        for k in [
            "drill_practice",
            "thread_depth",
            "tolerance_class",
            "hand",
            "starts",
        ] {
            remove(params, k);
        }
        let nominal = size
            .split(['x', 'X', '-'])
            .next()
            .unwrap_or_default()
            .trim();
        if HOLE_SIZES.contains(&nominal) {
            set(params, "size", json!(nominal));
        } else {
            remove(params, "size");
        }
        // Le Ø de perçage d'un taraudage n'est pas celui d'un passage.
        remove(params, "diameter");
    }
    match to {
        Nature::Tapped => {
            // Passage en Taraudé (R-006) : une taille de vis choisie avant devient la
            // désignation correspondante ; sans taille, aucune désignation préremplie
            // (R-1201).
            let current = text_of(params, "size");
            if HOLE_SIZES.contains(&current.as_str())
                && let Some(row) = row_of_designation(&current)
            {
                set(params, "size", json!(row));
            }
            remove(params, "fit");
            remove(params, "diameter");
        }
        // Simple : le diamètre se saisit ; plus de taille de vis (elle en ferait un
        // passage de vis).
        Nature::Simple => {
            remove(params, "size");
            remove(params, "fit");
        }
        Nature::Clearance => {}
    }
}

/// Screw size, fit and diameter of a clearance hole (the diameter proposed by ISO 273).
fn clearance_fields(ui: &mut Ui, doc: &Document, params: &mut Json) -> bool {
    let mut c = false;
    let opts: Vec<(&str, &str)> = HOLE_SIZES.iter().map(|s| (*s, *s)).collect();
    c |= combo(
        ui,
        "hole-screw-size",
        Msg::FieldScrewSize,
        params,
        "size",
        &opts,
        "",
    );
    let fits = [
        (Fit::Close, Msg::FitClose, Msg::FitClose),
        (Fit::Normal, Msg::FitNormal, Msg::FitNormal),
        (Fit::Loose, Msg::FitLoose, Msg::FitLoose),
    ];
    if let Some(f) = choice_row(ui, Some(Msg::FieldFit), &fits, fit_of(params)) {
        let id = match f {
            Fit::Close => "close",
            Fit::Normal => "normal",
            Fit::Loose => "loose",
        };
        set(params, "fit", json!(id));
        c = true;
    }
    let hint = screw(params).map(|t| proposed(t.clearance(fit_of(params)), params));
    c |= expr_hinted(
        ui,
        doc,
        OP,
        "diameter",
        Msg::FieldDiameter,
        params,
        hint.as_deref(),
    );
    c
}

/// Thread of a tapped hole: standard or custom, drilling, threaded length.
fn tapped_fields(ui: &mut Ui, doc: &Document, params: &mut Json, m: HoleModel) -> bool {
    let mut c = lot_h2::tapped_mode_switch(ui, params);
    if is_custom_thread(params) {
        c |= lot_h2::hole_custom_fields(ui, doc, params);
    } else {
        c |= family_and_size(ui, params, "hole", "size", Some(true), None);
    }
    c |= lot_h2::follow_tap_drill(ui, doc, params);
    let family = family_of_designation(&text_of(params, "size"));
    if family.is_some_and(Family::tapered) {
        let practices = [
            ("straight", Msg::DrillStraight.text()),
            ("taper_ream", Msg::DrillTaperReam.text()),
        ];
        c |= combo(
            ui,
            "hole-practice",
            Msg::FieldDrillPractice,
            params,
            "drill_practice",
            &practices,
            "straight",
        );
    } else if params.get("drill_practice").is_some_and(|v| !v.is_null()) {
        remove(params, "drill_practice");
        c = true;
    }
    // Ø de perçage libre (R-1201) ; vide : celui de la désignation, montré dans le champ.
    let hint = lot_h2::hole_thread_spec(doc, params).map(|s| {
        Msg::HoleFromTapDrill.fmt(&[
            &gustave_widgets::numfmt::mm(s.tap_drill_mm, 2),
            &s.row_name(),
        ])
    });
    c |= expr_hinted(
        ui,
        doc,
        OP,
        "diameter",
        Msg::FieldDrillDiameter,
        params,
        hint.as_deref(),
    );
    c |= lot_h2::tap_drill_note(ui, doc, params);
    c |= expr(ui, doc, OP, "thread_depth", Msg::FieldThreadDepth, params);
    // Longueur filetée : depuis le bas de l'entrée, au plus la profondeur sous l'entrée.
    if shown_extent(params) == Extent::Blind
        && let (Some(depth), Some(e)) = (len_of(doc, params, "depth"), entry_depth(doc, params, m))
        && depth > e
    {
        controls::muted(
            ui,
            Msg::HoleThreadFromEntry.fmt(&[&gustave_widgets::numfmt::mm(depth - e, 2)]),
        );
    }
    c
}

/// Bottom of the hole: through, blind, up to a face; drill point or flat.
fn bottom_fields(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>, _m: HoleModel) -> bool {
    let doc = cx.doc;
    let mut c = false;
    group_title(ui, Msg::GroupHoleBottom.text());
    let extents = [
        (
            Extent::ThroughAll,
            Msg::BottomThrough,
            Msg::TipBottomThrough,
        ),
        (Extent::Blind, Msg::BottomBlind, Msg::TipBottomBlind),
        (
            Extent::UpToFace,
            Msg::BottomUpToFace,
            Msg::TipBottomUpToFace,
        ),
    ];
    let extent = shown_extent(params);
    if let Some(x) = icon_row(ui, "hole_extent", &extents, extent_icon, extent) {
        set(params, "extent", json!(x.as_str()));
        if x == Extent::UpToFace {
            *cx.active = Some("up_to_face".into());
        } else {
            remove(params, "up_to_face");
            if cx.active.as_deref() == Some("up_to_face") {
                *cx.active = None;
            }
        }
        c = true;
    }
    let extent = shown_extent(params);
    match extent {
        Extent::Blind => {
            // Profondeur libre, vide par défaut (R-1201) : Valider reste grisé tant qu'elle
            // manque, avec la raison sous les champs.
            c |= expr(ui, doc, OP, "depth", Msg::FieldHoleDepth, params);
        }
        Extent::UpToFace => {
            c |= element_picker(
                ui,
                cx,
                Msg::FieldUpToFace,
                params,
                "up_to_face",
                PickedKind::Face,
            );
        }
        Extent::ThroughAll => {}
    }
    if extent != Extent::ThroughAll {
        let tips = [
            (Tip::Point, Msg::BottomPoint, Msg::BottomPoint),
            (Tip::Flat, Msg::BottomFlat, Msg::BottomFlat),
        ];
        let tip = shown_tip(doc, params);
        if let Some(t) = icon_row(ui, "hole_tip", &tips, tip_icon, tip) {
            set(params, "bottom", json!(t.as_str()));
            // Ancien fond plat écrit par l'angle (180°) : l'angle n'a plus de sens.
            remove(params, "drill_point");
            c = true;
        }
        if shown_tip(doc, params) == Tip::Point {
            c |= expr_hinted(
                ui,
                doc,
                OP,
                "drill_point",
                Msg::FieldPointAngle,
                params,
                Some("118°"),
            );
        }
    }
    if extent == Extent::Blind {
        lot_h2::through_note(ui, cx.through_holes);
    }
    c
}

/// Reasons why « Validate » stays greyed, worded from the dialog's own values (missing
/// or contradictory values of each choice, R-1554 and lot K3).
pub(crate) fn reasons(doc: &Document, params: &Json, m: HoleModel) -> Vec<String> {
    let empty = |k: &str| text_of(params, k).trim().is_empty();
    let mm = |v: f64| gustave_widgets::numfmt::mm(v, 2);
    let t = screw(params);
    let drill = drill_diameter(doc, params, m);
    let mut out = Vec::new();
    // Entrée.
    if m.entry.has_counterbore() {
        if empty("cbore_diameter") && t.is_none() {
            out.push(Msg::HoleNeedsValue.fmt(&[&Msg::FieldCboreDiameter.text()]));
        }
        if empty("cbore_depth") && t.is_none() {
            out.push(Msg::HoleNeedsValue.fmt(&[&Msg::FieldCboreDepth.text()]));
        }
        if let (Some(c), Some(d)) = (cbore_of(doc, params).0, drill)
            && c <= d
        {
            out.push(Msg::HoleCboreTooSmall.fmt(&[&mm(c), &mm(d)]));
        }
    }
    match m.entry {
        Entry::Countersink => {
            if csink_of(doc, params, m).is_none() {
                out.push(Msg::HoleNeedsValue.fmt(&[&Msg::FieldCsinkDiameter.text()]));
            }
            if let (Some(c), Some(d)) = (csink_of(doc, params, m), drill)
                && c <= d
            {
                out.push(Msg::HoleCsinkTooSmall.fmt(&[&mm(c), &mm(d)]));
            }
        }
        Entry::CounterboreCountersink => {
            if empty("csink_diameter") {
                out.push(Msg::HoleNeedsValue.fmt(&[&Msg::FieldCsinkDiameter.text()]));
            }
            if let (Some(s), Some(c)) = (
                len_of(doc, params, "csink_diameter"),
                cbore_of(doc, params).0,
            ) && s <= c
            {
                out.push(Msg::HoleCsinkEdgeTooSmall.fmt(&[&mm(s), &mm(c)]));
            }
        }
        Entry::Chamfer if empty("chamfer") => {
            out.push(Msg::HoleNeedsValue.fmt(&[&Msg::FieldEntryChamfer.text()]));
        }
        _ => {}
    }
    // Trou.
    match m.nature {
        Nature::Simple => {
            if hole_missing_diameter(params) {
                out.push(Msg::HoleNeedsDiameter.text().to_string());
            }
        }
        Nature::Clearance => {
            if empty("diameter") && t.is_none() {
                out.push(Msg::HoleNeedsValue.fmt(&[&Msg::FieldScrewSize.text()]));
            }
        }
        Nature::Tapped if is_custom_thread(params) => {
            if empty("major_diameter") {
                out.push(Msg::HoleNeedsValue.fmt(&[&Msg::FieldMajorDiameter.text()]));
            }
            if empty("pitch") && empty("tpi") {
                out.push(Msg::HoleNeedsValue.fmt(&[&Msg::FieldPitch.text()]));
            }
        }
        Nature::Tapped if empty("size") => out.push(Msg::HoleNeedsDesignation.text().to_string()),
        Nature::Tapped => {}
    }
    // Fond.
    match shown_extent(params) {
        Extent::Blind => {
            if empty("depth") {
                out.push(Msg::HoleNeedsDepth.text().to_string());
            } else if let (Some(depth), Some(e)) =
                (len_of(doc, params, "depth"), entry_depth(doc, params, m))
            {
                if m.entry != Entry::Simple && e >= depth {
                    out.push(Msg::HoleEntryTooDeep.fmt(&[&mm(e), &mm(depth)]));
                } else if m.nature == Nature::Tapped
                    && let Some(td) = len_of(doc, params, "thread_depth")
                    && td > depth - e + 1e-9
                {
                    out.push(Msg::HoleThreadTooLong.fmt(&[&mm(td), &mm(depth - e)]));
                }
            }
        }
        Extent::UpToFace if empty("up_to_face") => {
            out.push(Msg::HoleNeedsValue.fmt(&[&Msg::FieldUpToFace.text()]));
        }
        _ => {}
    }
    out
}
