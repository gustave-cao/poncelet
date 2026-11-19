//! Lot M1 du doc 19 : dialogue du plan de construction complet (ADR-0034).
//!
//! Conception (français) :
//! - sept méthodes en tuiles à icône (décalé, trois points, incliné, tangent, arête et
//!   point, médian, normal à une courbe) ; changer de méthode rend le clic de la vue au
//!   premier champ de la méthode ;
//! - chaque référence se prend d'un clic dans la vue, comme ailleurs : une face plane ou
//!   un plan de construction pour un « côté », un axe ou une arête droite pour une
//!   charnière, une face ronde pour un plan tangent, une arête pour un plan normal ;
//! - les courbes d'esquisse (arc, cercle, ligne) ne se cliquent pas encore dans la vue :
//!   elles se choisissent dans deux listes (esquisse, puis courbe, nommée comme dans
//!   l'éditeur d'esquisse : « Cercle 3 ») ;
//! - un point se prend d'un clic : point d'esquisse ou sommet (référence qui suit la
//!   pièce), point de construction, ou endroit d'une face (coordonnées figées) ;
//! - l'angle (plan tangent) et la position sur la courbe (plan normal) ne servent
//!   qu'en l'absence de point : leur champ n'est montré que dans ce cas.

use super::lot_k4::{Tile, choice_row};
use super::{
    FormCx, PickEvent, axis_options, checkbox, combo_with, element_picker, expr, field_label,
    plane_options, ref_combo, ref_combo_with, remove, round3, set, sketch_names, text_of,
};
use crate::model::readable_element;
use crate::workbench::PickedKind;
use egui::Ui;
use gustave_document::{Document, Value};
use gustave_widgets::form_layout::selection_box_with_tips;
use gustave_widgets::{Icon, Msg};
use serde_json::{Value as Json, json};

const OP: &str = "design.plane";

/// Field receiving the 3D clicks when the method `method` is chosen.
pub(crate) fn default_active(method: &str) -> &'static str {
    match method {
        "three_points" => "points",
        "tangent" => "face",
        "edge_point" => "axis",
        "normal_to_curve" => "edge",
        _ => "base",
    }
}

fn method_row(ui: &mut Ui, params: &mut Json) -> bool {
    let tiles: [Tile; 7] = [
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
        (
            "tangent",
            Icon::PlaneTangent,
            Msg::MethodTangent,
            Msg::TipPlaneTangent,
        ),
        (
            "edge_point",
            Icon::PlaneEdgePoint,
            Msg::MethodEdgePoint,
            Msg::TipPlaneEdgePoint,
        ),
        (
            "midplane",
            Icon::PlaneMidplane,
            Msg::MethodMidplane,
            Msg::TipPlaneMidplane,
        ),
        (
            "normal_to_curve",
            Icon::PlaneNormalToCurve,
            Msg::MethodNormalToCurve,
            Msg::TipPlaneNormalToCurve,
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

/// Readable text of a point value (sketch point, vertex, construction point, xyz).
pub(crate) fn point_label(doc: &Document, v: &Json) -> String {
    match v {
        Json::Object(m) => match m.get("vertex").and_then(Json::as_str) {
            Some(name) => {
                let body = m.get("body").and_then(Json::as_str).unwrap_or_default();
                if body.is_empty() {
                    readable_element(name)
                } else {
                    Msg::VertexName.fmt(&[&body])
                }
            }
            None => v.to_string(),
        },
        other => super::lot_h2::point_text(doc, other),
    }
}

fn tip_of(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        Json::Object(m) => m
            .get("vertex")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_string(),
        other => super::item_text(other),
    }
}

/// Box of points (`points`: three at most) or of one point (`point`).
fn points_box(ui: &mut Ui, cx: &mut FormCx<'_>, params: &mut Json, key: &str, label: Msg) -> bool {
    let items: Vec<Json> = match params.get(key) {
        Some(Json::Array(a)) if key == "points" => a.clone(),
        Some(Json::Null) | None => Vec::new(),
        Some(v) => vec![v.clone()],
    };
    let texts: Vec<String> = items.iter().map(|v| point_label(cx.doc, v)).collect();
    let tips: Vec<String> = items.iter().map(tip_of).collect();
    let active = cx.active.as_deref() == Some(key);
    let r = selection_box_with_tips(
        ui,
        ("plane-points", key),
        label.text(),
        &texts,
        &tips,
        active,
        Msg::PlanePointHint.text(),
    );
    if r.activated {
        *cx.active = Some(key.to_string());
    }
    if key == "point" && (r.cleared || r.removed.is_some()) {
        remove(params, key);
        return true;
    }
    if r.cleared {
        set(params, key, json!([]));
        return true;
    }
    if let Some(i) = r.removed {
        let mut items = items;
        items.remove(i);
        set(params, key, Json::Array(items));
        return true;
    }
    false
}

/// One side: a planar face (`face_key`) or a plane (`base_key`).
fn side(
    ui: &mut Ui,
    cx: &mut FormCx<'_>,
    params: &mut Json,
    (base_key, face_key): (&str, &str),
    label: Msg,
    default: &str,
) -> bool {
    if text_of(params, face_key).is_empty() {
        let planes = plane_options(cx);
        let id = format!("plane-{base_key}");
        if default.is_empty() {
            ref_combo_with(
                ui,
                cx,
                &id,
                label,
                params,
                base_key,
                &planes,
                "",
                Msg::ComboChoose,
            )
        } else {
            ref_combo(ui, cx, &id, label, params, base_key, &planes, default)
        }
    } else {
        element_picker(ui, cx, label, params, face_key, PickedKind::Face)
    }
}

/// Hinge: an axis (`axis`) or a straight edge (`edge`).
fn hinge(ui: &mut Ui, cx: &mut FormCx<'_>, params: &mut Json) -> bool {
    if text_of(params, "edge").is_empty() {
        let axes = axis_options(cx, false);
        ref_combo_with(
            ui,
            cx,
            "plane-axis",
            Msg::FieldHinge,
            params,
            "axis",
            &axes,
            "",
            Msg::ComboChoose,
        )
    } else {
        element_picker(ui, cx, Msg::FieldHinge, params, "edge", PickedKind::Edge)
    }
}

/// Curves of a sketch (`E<id>`, readable name), arcs and circles only when `round`.
pub(crate) fn sketch_curves(doc: &Document, sketch: &str, round: bool) -> Vec<(String, String)> {
    use gustave_sketch::EntityKind;
    let Some(o) = doc.by_name(sketch) else {
        return Vec::new();
    };
    let Some(Value::Json(j)) = doc.outputs(o.id).and_then(|out| out.get("solved")) else {
        return Vec::new();
    };
    let Ok(sk) = serde_json::from_value::<gustave_sketch::Sketch>(j.clone()) else {
        return Vec::new();
    };
    sk.entities()
        .filter(|(_, e)| !e.is_external())
        .filter_map(|(id, e)| {
            let n = gustave_shell::doc_view::entity_number(&sk, id.0)?;
            let msg = match e.kind {
                EntityKind::Line { .. } if !round => Msg::CurveLine,
                EntityKind::Circle { .. } => Msg::CurveCircle,
                EntityKind::Arc { .. } => Msg::CurveArc,
                _ => return None,
            };
            Some((format!("E{}", id.0), msg.fmt(&[&n])))
        })
        .collect()
}

/// A sketch curve: the sketch, then its curve. Choosing a sketch drops `drop`.
fn sketch_curve(
    ui: &mut Ui,
    cx: &mut FormCx<'_>,
    params: &mut Json,
    round: bool,
    drop: &[&str],
) -> bool {
    let names = sketch_names(cx.doc);
    let opts: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), n.as_str())).collect();
    let before = text_of(params, "sketch");
    let mut changed = combo_with(
        ui,
        "plane-sketch",
        Msg::FieldCurveSketch,
        params,
        "sketch",
        &opts,
        "",
        Msg::ComboChoose,
    );
    let sketch = text_of(params, "sketch");
    if changed && sketch != before {
        remove(params, "curve");
        for k in drop {
            remove(params, k);
        }
    }
    if !sketch.is_empty() {
        let curves = sketch_curves(cx.doc, &sketch, round);
        let opts: Vec<(&str, &str)> = curves
            .iter()
            .map(|(v, l)| (v.as_str(), l.as_str()))
            .collect();
        changed |= combo_with(
            ui,
            "plane-curve",
            Msg::FieldSketchCurve,
            params,
            "curve",
            &opts,
            "",
            Msg::ComboChoose,
        );
    }
    changed
}

/// Form of `design.plane`.
pub(crate) fn plane_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let mut changed = method_row(ui, params);
    let method = text_of(params, "method");
    if changed {
        *cx.active = Some(default_active(&method).to_string());
    }
    match method.as_str() {
        "three_points" => changed |= points_box(ui, cx, params, "points", Msg::FieldPoints),
        "angle" => {
            changed |= side(ui, cx, params, ("base", "face"), Msg::FieldStartPlane, "XY");
            changed |= hinge(ui, cx, params);
            changed |= expr(ui, doc, OP, "angle", Msg::FieldAngle, params);
        }
        "tangent" => {
            if text_of(params, "sketch").is_empty() {
                changed |= element_picker(
                    ui,
                    cx,
                    Msg::FieldRoundFace,
                    params,
                    "face",
                    PickedKind::Face,
                );
            }
            if text_of(params, "face").is_empty() {
                changed |= sketch_curve(ui, cx, params, true, &["face", "body"]);
            }
            changed |= points_box(ui, cx, params, "point", Msg::FieldReferencePoint);
            if params.get("point").is_none_or(Json::is_null) {
                changed |= expr(ui, doc, OP, "angle", Msg::FieldReferenceAngle, params);
            }
            field_label(ui, Msg::PlaneTangentHint.text());
        }
        "edge_point" => {
            changed |= hinge(ui, cx, params);
            changed |= points_box(ui, cx, params, "point", Msg::FieldPlanePoint);
        }
        "midplane" => {
            changed |= side(ui, cx, params, ("base", "face"), Msg::FieldFirstSide, "");
            changed |= side(ui, cx, params, ("base2", "face2"), Msg::FieldSecondSide, "");
        }
        "normal_to_curve" => {
            if text_of(params, "sketch").is_empty() {
                changed |= element_picker(
                    ui,
                    cx,
                    Msg::FieldCurveEdge,
                    params,
                    "edge",
                    PickedKind::Edge,
                );
            }
            if text_of(params, "edge").is_empty() {
                changed |= sketch_curve(ui, cx, params, false, &["edge", "edge_body"]);
            }
            changed |= points_box(ui, cx, params, "point", Msg::FieldPlanePoint);
            if params.get("point").is_none_or(Json::is_null) {
                changed |= expr(ui, doc, OP, "ratio", Msg::FieldRatio, params);
            }
        }
        _ => {
            changed |= side(ui, cx, params, ("base", "face"), Msg::FieldBase, "XY");
            changed |= expr(ui, doc, OP, "distance", Msg::FieldDistance, params);
        }
    }
    changed |= checkbox(ui, Msg::FieldFlip, params, "flip", false);
    changed
}

/// Point value of a 3D pick (`None`: the pick gives no point).
fn point_of(ev: &PickEvent) -> Option<Json> {
    let p = &ev.picked;
    match p.kind {
        PickedKind::SketchPoint | PickedKind::Point => Some(json!(p.name)),
        PickedKind::Vertex => Some(json!({"vertex": p.name, "body": p.body})),
        PickedKind::Face | PickedKind::Edge => ev
            .point
            .map(|q| json!([round3(q[0]), round3(q[1]), round3(q[2])])),
        _ => None,
    }
}

/// Applies a 3D pick to the field `field` of the plane dialog (`None`: not this
/// dialog).
pub(crate) fn apply_pick(op: &str, field: &str, ev: &PickEvent, params: &mut Json) -> Option<bool> {
    if op != OP {
        return None;
    }
    let p = &ev.picked;
    let face = |params: &mut Json, face: &str, body: &str, base: &str| {
        set(params, face, json!(p.name));
        set(params, body, json!(p.body));
        remove(params, base);
    };
    Some(match (field, p.kind) {
        ("base", PickedKind::Plane) | ("base2", PickedKind::Plane) => {
            set(params, field, json!(p.name));
            let (f, b) = if field == "base" {
                ("face", "body")
            } else {
                ("face2", "body2")
            };
            remove(params, f);
            remove(params, b);
            true
        }
        ("base" | "face", PickedKind::Face) => {
            face(params, "face", "body", "base");
            remove(params, "sketch");
            remove(params, "curve");
            true
        }
        ("base2" | "face2", PickedKind::Face) => {
            face(params, "face2", "body2", "base2");
            true
        }
        ("axis", PickedKind::Axis) => {
            set(params, "axis", json!(p.name));
            remove(params, "edge");
            remove(params, "edge_body");
            true
        }
        ("axis" | "edge", PickedKind::Edge) => {
            face(params, "edge", "edge_body", "axis");
            remove(params, "sketch");
            remove(params, "curve");
            true
        }
        ("point", _) => match point_of(ev) {
            Some(v) => {
                set(params, "point", v);
                true
            }
            None => false,
        },
        ("points", _) => match point_of(ev) {
            Some(v) => {
                let mut l = params
                    .get("points")
                    .and_then(Json::as_array)
                    .cloned()
                    .unwrap_or_default();
                if l.contains(&v) {
                    l.retain(|x| x != &v);
                } else {
                    l.push(v);
                }
                while l.len() > 3 {
                    l.remove(0);
                }
                set(params, "points", Json::Array(l));
                true
            }
            None => false,
        },
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::Picked;

    fn ev(kind: PickedKind, name: &str, body: &str) -> PickEvent {
        PickEvent {
            picked: Picked {
                body: body.into(),
                kind,
                name: name.into(),
            },
            point: Some([1.0, 2.0, 3.0]),
            face_uv: None,
            support: None,
        }
    }

    #[test]
    fn picks_fill_the_plane_references() {
        let mut p = json!({"method": "tangent"});
        assert_eq!(
            apply_pick(
                OP,
                "face",
                &ev(PickedKind::Face, "Disc/side", "Disc"),
                &mut p
            ),
            Some(true)
        );
        assert_eq!(
            (p["face"].clone(), p["body"].clone()),
            (json!("Disc/side"), json!("Disc"))
        );
        // Point d'esquisse : une référence qui suit l'esquisse, pas des coordonnées.
        apply_pick(
            OP,
            "point",
            &ev(PickedKind::SketchPoint, "S/P2", "S"),
            &mut p,
        );
        assert_eq!(p["point"], "S/P2");
        apply_pick(
            OP,
            "point",
            &ev(PickedKind::Vertex, "A & B & C", "Bloc"),
            &mut p,
        );
        assert_eq!(p["point"], json!({"vertex": "A & B & C", "body": "Bloc"}));
        // Charnière : une arête remplace l'axe, un axe remplace l'arête.
        let mut p = json!({"method": "angle", "axis": "X"});
        apply_pick(OP, "axis", &ev(PickedKind::Edge, "E & F", "Bloc"), &mut p);
        assert_eq!(p["edge"], "E & F");
        assert_eq!(p["edge_body"], "Bloc");
        assert!(p["axis"].is_null());
        apply_pick(OP, "axis", &ev(PickedKind::Axis, "Axis1", ""), &mut p);
        assert_eq!(p["axis"], "Axis1");
        assert!(p["edge"].is_null());
        // Plan médian : la seconde face a son propre corps.
        let mut p = json!({"method": "midplane"});
        apply_pick(
            OP,
            "base2",
            &ev(PickedKind::Face, "Bloc/end", "Bloc"),
            &mut p,
        );
        assert_eq!(
            (p["face2"].clone(), p["body2"].clone()),
            (json!("Bloc/end"), json!("Bloc"))
        );
        // Trois points au plus, un second clic retire.
        let mut p = json!({"method": "three_points"});
        for n in ["S/P1", "S/P2", "S/P3", "S/P4"] {
            apply_pick(OP, "points", &ev(PickedKind::SketchPoint, n, "S"), &mut p);
        }
        assert_eq!(p["points"], json!(["S/P2", "S/P3", "S/P4"]));
        apply_pick(
            OP,
            "points",
            &ev(PickedKind::SketchPoint, "S/P3", "S"),
            &mut p,
        );
        assert_eq!(p["points"], json!(["S/P2", "S/P4"]));
        assert_eq!(
            apply_pick(
                "design.axis",
                "points",
                &ev(PickedKind::Point, "P", ""),
                &mut p
            ),
            None
        );
    }

    #[test]
    fn each_method_starts_on_its_first_reference() {
        assert_eq!(default_active("tangent"), "face");
        assert_eq!(default_active("edge_point"), "axis");
        assert_eq!(default_active("normal_to_curve"), "edge");
        assert_eq!(default_active("midplane"), "base");
        assert_eq!(default_active("three_points"), "points");
    }
}
