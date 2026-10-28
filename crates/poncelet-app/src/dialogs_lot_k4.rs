//! Lot K, K4 du doc 19 (R-2151 et suivantes) : choix à icônes dans les dialogues de
//! fonction.
//!
//! Conception (français) :
//! - un choix fermé de deux à cinq valeurs qui se dessinent (opération, étendue d'une
//!   extrusion, méthode d'un plan, d'un axe, d'un point ou d'un chanfrein, type de
//!   répétition) n'est plus une liste déroulante mais une rangée de tuiles à icône
//!   ([`gustave_widgets::icon_choice`]) : tout se voit d'un coup d'œil, l'infobulle de
//!   chaque tuile dit en une phrase ce qu'elle fait, le clavier passe d'une tuile à
//!   l'autre avec les flèches ;
//! - même règle que les listes (revue doc 19, R-006) : la valeur affichée est celle
//!   écrite ; une clé absente prend la valeur par défaut dès que la rangée est dessinée ;
//! - l'opération « Automatique » (lot K, K1 : le cœur fusionne une forme qui touche un
//!   corps) n'est proposée que si le cœur la connaît (`Operation` l'accepte) : la tuile
//!   apparaît d'elle-même après la fusion du lot K1, sans autre changement ici ; elle
//!   devient alors la valeur par défaut.

use super::{body_combo, field_label, set, shown_push, text_of};
use egui::Ui;
use gustave_document::Document;
use gustave_widgets::controls;
use gustave_widgets::icon_choice::{IconOption, icon_choice};
use gustave_widgets::{Icon, Msg};
use serde_json::{Value as Json, json};

/// One tile of a choice row: stored value, icon, short label, tooltip.
pub(crate) type Tile = (&'static str, Icon, Msg, Msg);

/// Row of icon tiles writing `key` (default written as soon as the row is drawn, R-006).
pub(crate) fn choice_row(
    ui: &mut Ui,
    id: &str,
    label: Msg,
    params: &mut Json,
    key: &str,
    tiles: &[Tile],
    default: &str,
) -> bool {
    field_label(ui, label.text());
    let mut changed = false;
    if !default.is_empty() && params.get(key).is_none_or(Json::is_null) {
        set(params, key, json!(default));
        changed = true;
    }
    let current = text_of(params, key);
    if !current.is_empty() {
        shown_push(key, &current);
    }
    let options: Vec<IconOption<'_, &str>> = tiles
        .iter()
        .map(|(v, icon, l, tip)| IconOption::new(*v, *icon, l.text()).tip(tip.text()))
        .collect();
    let shown = tiles.iter().map(|t| t.0).find(|v| *v == current.as_str());
    if let Some(v) = icon_choice(ui, id, shown, &options) {
        set(params, key, json!(v));
        changed = true;
    }
    changed
}

/// `true` when the core knows the « automatic » operation (lot K, K1).
pub(crate) fn auto_operation_available() -> bool {
    "auto".parse::<poncelet_core::Operation>().is_ok()
}

/// Tiles of the operation of a feature (new body, join, cut, intersect; automatic when
/// the core has it).
pub(crate) fn operation_tiles() -> Vec<Tile> {
    let mut v: Vec<Tile> = Vec::with_capacity(5);
    if auto_operation_available() {
        v.push(("auto", Icon::OpAuto, Msg::OpAuto, Msg::TipOpAuto));
    }
    v.extend([
        ("new", Icon::OpNewBody, Msg::OpNew, Msg::TipOpNew),
        ("join", Icon::OpJoin, Msg::OpJoin, Msg::TipOpJoin),
        ("cut", Icon::OpCut, Msg::OpCut, Msg::TipOpCut),
        (
            "intersect",
            Icon::OpIntersect,
            Msg::OpIntersect,
            Msg::TipOpIntersect,
        ),
    ]);
    v
}

/// Operation of an extrusion, a revolution, a sweep or a loft, and the body it acts on
/// (join, cut, intersect).
pub(crate) fn operation_row(ui: &mut Ui, id: &str, params: &mut Json, doc: &Document) -> bool {
    let default = if auto_operation_available() {
        "auto"
    } else {
        "new"
    };
    let tiles = operation_tiles();
    let mut changed = choice_row(
        ui,
        &format!("{id}-op"),
        Msg::FieldOperation,
        params,
        "operation",
        &tiles,
        default,
    );
    let operation = text_of(params, "operation");
    // « Fusion automatique » choisit ses corps lui-même (au contact) : pas de corps
    // cible à choisir (lot K1).
    if operation == "auto" {
        controls::muted(ui, Msg::OpAutoHint.text());
    } else if matches!(operation.as_str(), "join" | "cut" | "intersect") {
        changed |= body_combo(ui, &format!("{id}-target"), doc, params);
    }
    changed
}

/// Extent of an extrusion: distance, through all, up to a face, up to the next face.
pub(crate) fn extent_row(ui: &mut Ui, params: &mut Json) -> bool {
    let tiles: [Tile; 4] = [
        (
            "blind",
            Icon::ExtentDistance,
            Msg::ExtentDistance,
            Msg::TipExtentDistance,
        ),
        (
            "through_all",
            Icon::ExtentThroughAll,
            Msg::ExtentThroughAll,
            Msg::TipExtentThroughAll,
        ),
        (
            "up_to",
            Icon::ExtentToFace,
            Msg::ExtentToFace,
            Msg::TipExtentToFace,
        ),
        (
            "up_to_next",
            Icon::ExtentToNext,
            Msg::ExtentUpToNext,
            Msg::TipExtentToNext,
        ),
    ];
    choice_row(
        ui,
        "ex-extent",
        Msg::FieldExtent,
        params,
        "extent",
        &tiles,
        "blind",
    )
}

/// Method of a construction plane.
pub(crate) fn plane_method_row(ui: &mut Ui, params: &mut Json) -> bool {
    let tiles: [Tile; 3] = [
        (
            "offset",
            Icon::PlaneOffset,
            Msg::MethodOffset,
            Msg::TipPlaneOffset,
        ),
        (
            "three_points",
            Icon::PlaneThreePoints,
            Msg::MethodThreePoints,
            Msg::TipPlaneThreePoints,
        ),
        (
            "angle",
            Icon::PlaneAngle,
            Msg::MethodAngle,
            Msg::TipPlaneAngle,
        ),
    ];
    choice_row(
        ui,
        "plane-method",
        Msg::FieldMethod,
        params,
        "method",
        &tiles,
        "offset",
    )
}

/// Method of a construction axis.
pub(crate) fn axis_method_row(ui: &mut Ui, params: &mut Json) -> bool {
    let tiles: [Tile; 4] = [
        (
            "two_points",
            Icon::AxisTwoPoints,
            Msg::MethodTwoPoints,
            Msg::TipAxisTwoPoints,
        ),
        ("edge", Icon::AxisEdge, Msg::MethodEdge, Msg::TipAxisEdge),
        (
            "planes",
            Icon::AxisPlanes,
            Msg::MethodPlanes,
            Msg::TipAxisPlanes,
        ),
        (
            "cylinder",
            Icon::AxisCylinder,
            Msg::MethodCylinder,
            Msg::TipAxisCylinder,
        ),
    ];
    choice_row(
        ui,
        "axis-method",
        Msg::FieldMethod,
        params,
        "method",
        &tiles,
        "two_points",
    )
}

/// Method of a construction point, on the local key `m` of `mode`.
pub(crate) fn point_method_row(ui: &mut Ui, mode: &mut Json) -> bool {
    let tiles: [Tile; 2] = [
        (
            "coordinates",
            Icon::PointCoordinates,
            Msg::MethodCoordinates,
            Msg::TipPointCoordinates,
        ),
        (
            "vertex",
            Icon::PointVertex,
            Msg::MethodVertex,
            Msg::TipPointVertex,
        ),
    ];
    choice_row(
        ui,
        "pt-method",
        Msg::FieldMethod,
        mode,
        "m",
        &tiles,
        "coordinates",
    )
}

/// Method of a chamfer, on the local key `k` of `kind`.
pub(crate) fn chamfer_method_row(ui: &mut Ui, kind: &mut Json) -> bool {
    let tiles: [Tile; 2] = [
        (
            "equal",
            Icon::ChamferEqual,
            Msg::ChamferEqual,
            Msg::TipChamferEqual,
        ),
        (
            "angle",
            Icon::ChamferAngle,
            Msg::ChamferAngle,
            Msg::TipChamferAngle,
        ),
    ];
    choice_row(
        ui,
        "chamfer-kind",
        Msg::FieldMethod,
        kind,
        "k",
        &tiles,
        "equal",
    )
}

/// Kind of a pattern: linear or circular.
pub(crate) fn pattern_kind_row(ui: &mut Ui, params: &mut Json) -> bool {
    let tiles: [Tile; 2] = [
        (
            "linear",
            Icon::Pattern,
            Msg::PatternLinear,
            Msg::TipPatternLinear,
        ),
        (
            "circular",
            Icon::PatternCircular,
            Msg::PatternCircularKind,
            Msg::TipPatternCircular,
        ),
    ];
    choice_row(
        ui,
        "pat-kind",
        Msg::FieldPattern,
        params,
        "pattern",
        &tiles,
        "linear",
    )
}
