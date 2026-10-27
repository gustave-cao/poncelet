//! Dedicated parameter widgets of Poncelet's operation dialogs
//! ([`gustave_shell::Workbench::dialog_form`]): construction planes / axes / points,
//! extrusion (extents, draft, sketch plane), shell, hole wizard (every thread family for
//! tapped holes), threads (`design.thread`), part check with its thread list and pairing
//! (`design.check`, `design.thread.check`), linear / circular patterns, mirror, feature
//! deletion, and the assembly dialogs (part insertion, mates picked in the 3D view).
//!
//! Conception : le dialogue reste celui du shell (aperçu à blanc sur le worker, « le
//! dernier gagne », fantôme dans la vue 3D, liste des changements, confirmation des
//! opérations destructives) ; seuls les champs changent. Les choix fermés sont des listes
//! déroulantes, les longueurs et angles des champs d'expression (unités, paramètres,
//! valeur évaluée affichée), et les références géométriques des **sélecteurs** : un
//! sélecteur actif (bouton « Cliquer dans la vue 3D ») reçoit le prochain clic dans la
//! vue 3D (face, arête, plan / axe / point de construction ou point d'un corps). Chaque
//! modification relance l'aperçu.
//!
//! Filetage : la face cliquée est mesurée sur le solide en cache (axe, diamètre,
//! conicité, intérieure ou extérieure — `poncelet_core::analyse_face`) ; la liste des
//! désignations vient des tables de `design.thread.sizes` (`poncelet_core::thread_sizes`),
//! filtrée par famille et par le diamètre mesuré (zones de diamètre acceptées par le
//! cœur). La famille n'est pas un paramètre : elle se déduit de la désignation.
//! Doc 19, lot 10 : à l'ouverture et au changement de face, la désignation est
//! préremplie par la meilleure proposition (`poncelet_core::threads::suggest`, celle de
//! `design.thread.suggest`), liste des candidats classés avec l'écart ; l'option « Mettre
//! la face aux cotes du filetage » (`sizing`) suit le besoin quand la désignation change
//! et affiche le résumé (Ø avant → après, volume) ; la famille « Personnalisé » et la
//! section « Dimensions » décrivent un filetage hors tables (ADR-0020).
//!
//! Disposition (doc 17 E-41 / E-42) : sélections en tête, sous forme de boîtes remplies
//! par les clics dans la vue (la boîte active est surlignée ; un clic sur une boîte
//! l'active), puis les paramètres principaux, puis les sections repliables fermées par
//! défaut (« Options » : nom de la fonction, plan d'esquisse, dépouille…). Les valeurs
//! sont des [`ValueField`] (E-20) : complétion des paramètres du document, marque `fx`,
//! valeur calculée, et « Créer un paramètre depuis cette valeur » (E-21), qui exécute
//! `core.parameter.set` (une étape d'annulation) et lie le champ au nouveau paramètre.
//! Chaque frappe valide relance l'aperçu (E-40).

use crate::datums::{DatumKind, DatumView};
use crate::model::readable_element;
use crate::workbench::{Picked, PickedKind};
use egui::Ui;
use gustave_document::{Document, EvalContext};
use gustave_shell::ShellRequest;
use gustave_shell::doc_view::value_text;
use gustave_widgets::Msg;
use gustave_widgets::controls::{self, Button};
use gustave_widgets::form_layout::{self, group_title, selection_box_with_tips};
use gustave_widgets::value_field::{ParamInfo, ValueField};
use poncelet_core::threads::{FAMILIES, Family, PairingVerdict, check::Severity};
use serde_json::{Value as Json, json};
use std::sync::OnceLock;

// Revue doc 19, lot E : filetage sur plusieurs faces et à des points, filetage
// personnalisé, bibliothèque et appariement (fichier propre au lot).
#[path = "dialogs_lot_e.rs"]
mod lot_e;
#[path = "dialogs_lot_h2.rs"]
pub(crate) mod lot_h2;
// Lot I, I2 : champ principal de chaque fonction (fichier propre au lot).
#[path = "dialogs_lot_i2.rs"]
pub(crate) mod lot_i2;
#[cfg(test)]
pub(crate) use lot_e::{apply_mating as lot_e_apply_mating, saved_of as lot_e_saved_of};
pub(crate) use lot_e::{thread_extra_faces, thread_point_of_pick};

/// Operations with a dedicated form.
pub const DEDICATED: &[&str] = &[
    "design.plane",
    "design.axis",
    "design.point",
    "design.extrude",
    "design.revolve",
    "design.fillet",
    "design.chamfer",
    "design.shell",
    "design.hole",
    "design.pattern",
    "design.mirror",
    "design.delete",
    "design.thread",
    "design.check",
    "design.thread.check",
    "design.mate",
    "design.occurrence.insert",
    // Revue doc 19, lot 6 (R-604) : formats, chemin absolu, sélecteur de fichiers ;
    // lot 7 (R-704, R-701) : plus de formulaire générique en JSON.
    "design.export",
    "design.interference",
    "design.import",
    "design.occurrence.move",
    // Revue doc 19, lot 9 (R-903).
    "design.sweep",
    "design.loft",
];

/// Measured geometry of the face picked for a thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThreadFace {
    /// Diameter at the middle of the face (mm).
    pub diameter_mm: f64,
    /// The face is a hole (internal thread).
    pub internal: bool,
    /// Taper on the diameter (0 for a cylinder, 1/16 for a pipe taper).
    pub taper: f64,
    /// Axial length of the face (mm).
    pub length_mm: f64,
}

impl ThreadFace {
    /// From the face analysis of the core.
    pub fn from_geom(g: &poncelet_core::FaceGeom) -> ThreadFace {
        ThreadFace {
            diameter_mm: 2.0 * g.radius(0.5 * (g.s_min + g.s_max)),
            internal: g.internal,
            taper: 2.0 * g.k.abs(),
            length_mm: g.s_max - g.s_min,
        }
    }

    fn tapered(&self) -> bool {
        self.taper > 0.004
    }
}

/// What the forms need besides the parameters.
pub struct FormCx<'a> {
    /// The document.
    pub doc: &'a Document,
    /// Construction objects shown in the 3D view.
    pub datums: &'a [DatumView],
    /// Elements picked in the 3D view.
    pub picks: &'a [Picked],
    /// Field receiving the next 3D click (`None`: none).
    pub active: &'a mut Option<String>,
    /// Measurement of the face of the thread dialog (`Err`: why it is not a cylinder or
    /// a cone), when a face is chosen.
    pub thread_face: Option<Result<ThreadFace, String>>,
    /// Measurements of the other faces of the thread dialog (`faces`, R-1203), in order.
    pub thread_faces: Vec<(String, Result<ThreadFace, String>)>,
    /// Male / female features chosen in the pairing section of `design.check`.
    pub pair: &'a mut [String; 2],
    /// Requests to the shell (open another dialog…), sent at the next frame.
    pub requests: &'a mut Vec<ShellRequest>,
    /// Folder whose part files the insertion dialog lists (the document's folder, or
    /// the current folder).
    pub dir: Option<&'a std::path::Path>,
    /// Existing object edited by the dialog (doc 17 E-43), if any.
    pub editing: Option<&'a str>,
    /// Assembly state and interferences of the document, when it is an assembly.
    pub assembly: Option<&'a crate::model::AssemblyView>,
    /// Edge on which the kernel refused the fillet or chamfer being previewed
    /// (revue doc 19, lot F, R-1145).
    pub failing_edge: Option<&'a str>,
    /// Face of `faces` bounded by the failing edge, with all its edges (R-1145).
    pub failing_face: Option<(&'a str, &'a [String])>,
    /// Holes of the preview that break through the part (revue doc 19, lot H2, R-1559).
    pub through_holes: usize,
}

/// Field that receives the 3D clicks when the dialog of `op` opens.
pub fn default_active(op: &str, params: &Json) -> Option<&'static str> {
    let method = params.get("method").and_then(Json::as_str).unwrap_or("");
    Some(match op {
        "design.plane" => match method {
            "three_points" => "points",
            _ => "base",
        },
        "design.axis" => match method {
            "edge" => "edge",
            "cylinder" => "face",
            "planes" => "planes",
            _ => "points",
        },
        "design.shell" => "faces",
        "design.fillet" | "design.chamfer" => "edges",
        "design.thread" => "face",
        "design.hole" => {
            if params
                .get("points")
                .and_then(Json::as_array)
                .is_some_and(|l| !l.is_empty())
            {
                "points"
            } else if params.get("face").and_then(Json::as_str).is_some() {
                "positions"
            } else {
                "face"
            }
        }
        "design.mirror" => "plane",
        // Axe de révolution : un clic sur une ligne de l'esquisse ou une arête (R-903).
        "design.revolve" => "axis",
        "design.point" if params.get("vertex").is_none() => "xyz",
        "design.mate" => {
            if params["first"]["occurrence"].is_string() {
                "second"
            } else {
                "first"
            }
        }
        "design.pattern" => match params.get("pattern").and_then(Json::as_str) {
            Some("circular") => "axis",
            _ => "direction",
        },
        _ => return None,
    })
}

// ------------------------------------------------------------------ JSON helpers

fn text_of(params: &Json, key: &str) -> String {
    match params.get(key) {
        Some(Json::String(s)) => s.clone(),
        Some(Json::Null) | None => String::new(),
        Some(v) => v.to_string(),
    }
}

/// The name of a one-element list (`["Revolve1/rev[9:15]"]`), as a persistent selection
/// of one element is stored (revue doc 19, R-1101).
pub(crate) fn single_listed_name(params: &Json, key: &str) -> Option<String> {
    match params.get(key)?.as_array()?.as_slice() {
        [Json::String(s)] => Some(s.clone()),
        _ => None,
    }
}

fn str_list(params: &Json, key: &str) -> Vec<String> {
    params
        .get(key)
        .and_then(Json::as_array)
        .map(|l| {
            l.iter()
                .map(|v| match v {
                    Json::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Typed value of an expression field: plain numbers stay numbers.
fn expr_json(text: &str) -> Json {
    let t = text.trim();
    if let Ok(i) = t.parse::<i64>() {
        return json!(i);
    }
    match gustave_units::parse_number(t) {
        Some(n) => json!(n),
        None => json!(text.trim()),
    }
}

fn set(params: &mut Json, key: &str, v: Json) {
    if !params.is_object() {
        *params = json!({});
    }
    params[key] = v;
}

fn remove(params: &mut Json, key: &str) {
    if let Some(m) = params.as_object_mut() {
        m.insert(key.to_string(), Json::Null);
    }
}

fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

// ------------------------------------------------------------------ widgets

fn field_label(ui: &mut Ui, label: &str) {
    ui.add_space(2.0);
    controls::muted(ui, label);
}

fn name_field(ui: &mut Ui, params: &mut Json) -> bool {
    field_label(
        ui,
        &format!("{} {}", Msg::FieldName.text(), Msg::FieldOptional.text()),
    );
    let mut t = text_of(params, "name");
    if controls::text_input(ui, &mut t, "", f32::INFINITY).changed() {
        if t.trim().is_empty() {
            remove(params, "name");
        } else {
            set(params, "name", json!(t.trim()));
        }
        return true;
    }
    false
}

/// Parameters of the document offered by the value fields (name, displayed value).
pub fn param_infos(doc: &Document) -> Vec<ParamInfo> {
    doc.objects()
        .filter(|o| o.kind == "core.parameter")
        .map(|o| ParamInfo {
            name: o.name.clone(),
            value: doc
                .outputs(o.id)
                .and_then(|out| out.get("value"))
                .map(value_text)
                .unwrap_or_default(),
        })
        .collect()
}

/// Memory key of the parameters to create, queued by the value fields of the frame and
/// turned into requests by [`form`].
fn creations_id() -> egui::Id {
    egui::Id::unique("poncelet.dialog.create_parameter")
}

/// Queues the creation of a parameter from the field `key` (doc 17 E-21).
pub(crate) fn queue_creation(ctx: &egui::Context, key: &str, name: &str, value: &str) {
    ctx.data_mut(|d| {
        let mut v: Vec<(String, String, String)> = d.get_temp(creations_id()).unwrap_or_default();
        v.push((key.to_string(), name.to_string(), value.to_string()));
        d.insert_temp(creations_id(), v);
    });
}

/// `true` when the stored property `v` holds the value `text` typed in a field.
fn holds(v: &gustave_document::Value, text: &str) -> bool {
    use gustave_document::Value;
    let t = text.trim();
    match v {
        Value::Expr(s) | Value::Text(s) => s.trim() == t,
        Value::Quantity(q) => q.to_string() == t,
        Value::Real(r) => gustave_units::parse_number(t).is_some_and(|x| x == *r),
        Value::Int(i) => t.parse::<i64>().is_ok_and(|x| x == *i),
        _ => false,
    }
}

/// Requests creating the parameters queued during the frame. In the dialog editing
/// `editing` (E-43), a field whose value is the object's property as stored becomes
/// `core.parameter.create_from` (the parameter takes the property's expression and the
/// property is linked to it, one undo step); otherwise `core.parameter.set` with the
/// typed value (the field is then bound to the new name).
pub fn take_creations(
    ctx: &egui::Context,
    doc: &Document,
    editing: Option<&str>,
) -> Vec<ShellRequest> {
    let v: Vec<(String, String, String)> = ctx
        .data_mut(|d| d.remove_temp(creations_id()))
        .unwrap_or_default();
    v.into_iter()
        .map(|(key, name, value)| {
            let stored = editing
                .and_then(|o| doc.by_name(o))
                .filter(|o| o.props.get(&key).is_some_and(|p| holds(p, &value)));
            match stored {
                Some(o) => ShellRequest::Execute {
                    op: "core.parameter.create_from".into(),
                    params: json!({"object": o.name, "key": key, "name": name}),
                },
                None => ShellRequest::Execute {
                    op: "core.parameter.set".into(),
                    params: json!({"name": name, "value": value}),
                },
            }
        })
        .collect()
}

/// Dimension expected by a value field of the dedicated dialogs (`None`: not checked,
/// e.g. counts). A plain number is in mm (lengths) or degrees (angles).
pub(crate) fn expected_dimension(key: &str) -> Option<gustave_units::Dimension> {
    use gustave_units::Dimension;
    match key {
        "angle" | "draft" | "flank_angle" | "csink_angle" => Some(Dimension::ANGLE),
        "distance" | "radius" | "thickness" | "depth" | "plane_offset" | "x" | "y" | "z"
        | "spacing" | "spacing2" | "tolerance" | "length" | "pitch" | "chamfer" | "clearance"
        | "runout" | "start_offset" | "thread_depth" => Some(Dimension::LENGTH),
        // Revue doc 19, lot E : cotes libres du perçage et du filetage personnalisé.
        "diameter" | "cbore_diameter" | "cbore_depth" | "csink_diameter" | "hole_depth"
        | "hole_diameter" | "major_diameter" | "major_min" | "major_max" | "pitch_min"
        | "pitch_max" | "minor_min" | "minor_max" => Some(Dimension::LENGTH),
        // Revue doc 19, lot H2 (R-1551) : profondeur de filet d'un taraudage personnalisé.
        "profile_depth" => Some(Dimension::LENGTH),
        _ => None,
    }
}

/// Length beyond which a value field warns (R-314): 10 m, far beyond a usual part.
const HUGE_LENGTH_MM: f64 = 10_000.0;

/// Evaluated value of a field text in the document (a plain number is taken in the
/// unit of `expected`), checked against the expected dimension (R-314: no angle in a
/// length).
pub(crate) fn field_quantity(
    doc: &Document,
    text: &str,
    expected: Option<gustave_units::Dimension>,
) -> Result<gustave_units::Quantity, String> {
    use gustave_units::{Dimension, Quantity};
    let t = text.trim().strip_prefix('=').map_or(text.trim(), str::trim);
    let q = match gustave_units::parse_number(t) {
        Some(n) => match expected {
            Some(d) if d == Dimension::ANGLE => {
                Quantity::new(n, "deg").map_err(|e| e.to_string())?
            }
            Some(d) if d == Dimension::LENGTH => Quantity::mm(n),
            _ => Quantity::new(n, "").map_err(|e| e.to_string())?,
        },
        None => gustave_shell::doc_view::evaluate_text(doc, t)?,
    };
    match expected {
        // Sans unité : nombre pris dans l'unité du champ (cotes et propriétés, R-010).
        Some(d) if q.dimension() != d && !q.dimension().is_none() => {
            let what = if d == Dimension::ANGLE {
                Msg::FieldExpectsAngle
            } else {
                Msg::FieldExpectsLength
            };
            Err(what.text().to_string())
        }
        _ => Ok(q),
    }
}

/// Value field (doc 17 E-20): value with unit, expression or parameter name; every valid
/// keystroke updates the parameters (live preview). A text that does not evaluate, or
/// whose dimension is not the field's (an angle in a length), is refused in the field
/// (in red, with the reason) and not sent (R-304, R-314).
fn expr(ui: &mut Ui, doc: &Document, op: &str, key: &str, label: Msg, params: &mut Json) -> bool {
    field_label(ui, label.text());
    let src = text_of(params, key);
    let infos = param_infos(doc);
    let expected = expected_dimension(key);
    let eval = |p: &gustave_widgets::expr_field::ParsedInput| -> Result<String, String> {
        use gustave_widgets::expr_field::ParsedInput;
        let text = match p {
            ParsedInput::Number(n) => format!("{n}"),
            ParsedInput::Quantity(q) => q.to_string(),
            ParsedInput::Expression(e) => e.clone(),
            _ => return Err(String::new()),
        };
        field_quantity(doc, &text, expected).map(|q| q.to_string())
    };
    let r = ValueField::new((op, key), &src)
        .params(&infos)
        .evaluator(&eval)
        .live(true)
        .strict(true)
        .keep_invalid(true)
        .create_parameter(label.text())
        // Lot I, I2 : la valeur tapée hors champ arrive au champ principal ; Tab passe
        // d'un champ de valeur au suivant.
        .primary(lot_i2::primary_field(op, params) == Some(key))
        .tab_cycle(true)
        .show(ui);
    // Valeur démesurée : signalée sans être refusée (R-314).
    if expected == Some(gustave_units::Dimension::LENGTH)
        && let Ok(q) = field_quantity(doc, &r.text, expected)
        && q.base_value().abs() > HUGE_LENGTH_MM
    {
        let p = gustave_widgets::style::theme(ui.ctx()).palette;
        controls::colored(
            ui,
            Msg::FieldHugeLength.fmt(&[&gustave_widgets::numfmt::mm(q.base_value(), 0)]),
            p.warning,
        );
    }
    if let Some(c) = r.create_parameter {
        queue_creation(ui.ctx(), key, &c.name, &c.value);
        set(params, key, json!(c.name));
        return true;
    }
    // Distance négative d'une extrusion (R-314) : à la validation du champ, le signe
    // passe dans « Sens » (le champ garde la distance, « Sens » dit le côté).
    if op == "design.extrude"
        && key == "distance"
        && let Some(abs) = r.committed.as_deref().and_then(negative_literal)
    {
        set(params, key, expr_json(&abs));
        let flipped = match text_of(params, "direction").as_str() {
            "reverse" => "normal",
            _ => "reverse",
        };
        set(params, "direction", json!(flipped));
        return true;
    }
    if let Some(t) = r.changed.or(r.committed) {
        let v = expr_json(&t);
        if params.get(key) != Some(&v) {
            set(params, key, v);
            return true;
        }
    }
    false
}

/// `5 mm` for `-5 mm` (a negative number or quantity typed in a field); `None` for
/// anything else (positive values, expressions).
pub(crate) fn negative_literal(text: &str) -> Option<String> {
    let rest = text.trim().strip_prefix('-')?.trim();
    let literal = gustave_units::parse_number(rest).is_some()
        || rest.parse::<gustave_units::Quantity>().is_ok();
    literal.then(|| rest.to_string())
}

#[cfg(test)]
thread_local! {
    /// Values shown by the choice lists drawn on this thread, `(key, value)` (tests of
    /// R-006: what is shown is what is written).
    pub static SHOWN: std::cell::RefCell<Vec<(String, String)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Choice list writing `key`. Rule of the dedicated dialogs (revue doc 19, R-006): the
/// value shown is the value written — an absent `key` takes `default` in the parameters
/// as soon as the list is drawn (the dry run then sees it); without default, the list
/// shows « — choose — ».
fn combo(
    ui: &mut Ui,
    id: &str,
    label: Msg,
    params: &mut Json,
    key: &str,
    options: &[(&str, &str)],
    default: &str,
) -> bool {
    combo_with(
        ui,
        id,
        label,
        params,
        key,
        options,
        default,
        Msg::ComboChoose,
    )
}

/// [`combo`] whose empty value has a meaning shown by `empty` (« — sketch plane — »:
/// the operation keeps the placement of the sketch); `default` is then usually empty.
#[allow(clippy::too_many_arguments)]
fn combo_with(
    ui: &mut Ui,
    id: &str,
    label: Msg,
    params: &mut Json,
    key: &str,
    options: &[(&str, &str)],
    default: &str,
    empty: Msg,
) -> bool {
    field_label(ui, label.text());
    let mut changed = false;
    if !default.is_empty() && params.get(key).is_none_or(Json::is_null) {
        set(params, key, json!(default));
        changed = true;
    }
    let current = params
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string();
    #[cfg(test)]
    if !current.is_empty() {
        SHOWN.with(|s| s.borrow_mut().push((key.to_string(), current.clone())));
    }
    let shown = if current.is_empty() {
        empty.text().to_string()
    } else {
        options
            .iter()
            .find(|(v, _)| *v == current)
            .map_or(current.clone(), |(_, l)| (*l).to_string())
    };
    controls::dropdown(ui, id, &shown, |ui| {
        if default.is_empty() && !current.is_empty() {
            // Revenir à la valeur vide (placement de l'esquisse…).
            if controls::choice_item(ui, false, empty.text()) {
                remove(params, key);
                changed = true;
            }
        }
        for (v, l) in options {
            if controls::choice_item(ui, current == *v, l) {
                set(params, key, json!(v));
                changed = true;
            }
        }
    });
    changed
}

fn checkbox(ui: &mut Ui, label: Msg, params: &mut Json, key: &str, default: bool) -> bool {
    let mut v = params.get(key).and_then(Json::as_bool).unwrap_or(default);
    if controls::checkbox(ui, &mut v, label.text()).changed() {
        set(params, key, json!(v));
        return true;
    }
    false
}

/// Picker header: the « pick in 3D » switch. A click makes the field active and leaves
/// it active when it already is (R-1146); another field or closing the dialog ends it.
pub(crate) fn picker_toggle(ui: &mut Ui, key: &str, active: &mut Option<String>) {
    let on = active.as_deref() == Some(key);
    if Button::new(Msg::PickHint.text())
        .ghost()
        .selected(on)
        .height(22.0)
        .show(ui)
        .clicked()
    {
        *active = Some(key.to_string());
    }
}

fn body_names(doc: &Document) -> Vec<String> {
    poncelet_core::bodies(doc)
        .into_iter()
        .map(|b| b.name)
        .collect()
}

fn body_combo(ui: &mut Ui, id: &str, doc: &Document, params: &mut Json) -> bool {
    let names = body_names(doc);
    let latest = names.last().cloned().unwrap_or_default();
    let opts: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), n.as_str())).collect();
    combo(ui, id, Msg::FieldTarget, params, "target", &opts, &latest)
}

/// Base planes and construction planes.
fn plane_options(cx: &FormCx<'_>) -> Vec<String> {
    let mut v: Vec<String> = ["XY", "XZ", "YZ"].iter().map(|s| s.to_string()).collect();
    v.extend(
        cx.datums
            .iter()
            .filter(|d| d.shape.kind() == DatumKind::Plane)
            .map(|d| d.name.clone()),
    );
    v
}

fn axis_options(cx: &FormCx<'_>, signed: bool) -> Vec<String> {
    let mut v: Vec<String> = if signed {
        ["X", "Y", "Z", "-X", "-Y", "-Z"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    } else {
        ["X", "Y", "Z"].iter().map(|s| s.to_string()).collect()
    };
    v.extend(
        cx.datums
            .iter()
            .filter(|d| d.shape.kind() == DatumKind::Axis)
            .map(|d| d.name.clone()),
    );
    v
}

/// Combo of named references (planes, axes) with a pick toggle.
#[allow(clippy::too_many_arguments)]
fn ref_combo(
    ui: &mut Ui,
    cx: &mut FormCx<'_>,
    id: &str,
    label: Msg,
    params: &mut Json,
    key: &str,
    options: &[String],
    default: &str,
) -> bool {
    ref_combo_with(
        ui,
        cx,
        id,
        label,
        params,
        key,
        options,
        default,
        Msg::ComboChoose,
    )
}

/// [`ref_combo`] whose empty value has a meaning shown by `empty` ([`combo_with`]).
#[allow(clippy::too_many_arguments)]
fn ref_combo_with(
    ui: &mut Ui,
    cx: &mut FormCx<'_>,
    id: &str,
    label: Msg,
    params: &mut Json,
    key: &str,
    options: &[String],
    default: &str,
    empty: Msg,
) -> bool {
    let opts: Vec<(&str, &str)> = options.iter().map(|n| (n.as_str(), n.as_str())).collect();
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            changed |= combo_with(ui, id, label, params, key, &opts, default, empty);
        });
    });
    picker_toggle(ui, key, cx.active);
    changed
}

/// Single face / edge picker: a selection box (doc 17 E-41) filled by a click in the
/// view; « from the selection » takes the matching 3D pick.
fn element_picker(
    ui: &mut Ui,
    cx: &mut FormCx<'_>,
    label: Msg,
    params: &mut Json,
    key: &str,
    want: PickedKind,
) -> bool {
    // Un élément stocké en liste d'un seul nom se lit comme ce nom (revue doc 19, R-1101).
    let normalized = match single_listed_name(params, key) {
        Some(one) => {
            set(params, key, json!(one));
            true
        }
        None => false,
    };
    let cur = text_of(params, key);
    let items: Vec<String> = if cur.is_empty() {
        Vec::new()
    } else {
        vec![cur.clone()]
    };
    let active = cx.active.as_deref() == Some(key);
    let hint = match want {
        PickedKind::Edge => Msg::PickHint.text(),
        _ => Msg::PickFaceHint.text(),
    };
    let shown: Vec<String> = items.iter().map(|n| readable_element(n)).collect();
    let r = selection_box_with_tips(
        ui,
        ("pick", key),
        label.text(),
        &shown,
        &items,
        active,
        hint,
    );
    let mut changed = normalized;
    if r.activated {
        *cx.active = Some(key.to_string());
    }
    if r.removed.is_some() || r.cleared {
        remove(params, key);
        changed = true;
    }
    // En modification, une face produite par la fonction modifiée n'est pas proposée
    // (R-1101).
    let own = |p: &Picked| {
        cx.editing.is_some()
            && crate::workbench::feature_of_element(cx.doc, &p.name).as_deref() == cx.editing
    };
    if let Some(p) = cx.picks.iter().find(|p| p.kind == want && !own(p))
        && p.name != cur
        && Button::new(Msg::PickFromSelection.text())
            .ghost()
            .height(22.0)
            .show(ui)
            .clicked()
    {
        set(params, key, json!(p.name));
        if !p.body.is_empty() && matches!(want, PickedKind::Face | PickedKind::Edge) {
            support_of_pick(params, key, &p.body);
        }
        changed = true;
    }
    changed
}

/// Display text of an item of a picked list (readable name, or coordinates).
fn item_text(it: &Json) -> String {
    match it {
        Json::String(s) => readable_element(s),
        // Coordonnées selon la langue : « (38,32 ; 0,87) » en français (R-301, R-317).
        Json::Array(a) => {
            let coords: Vec<f64> = a.iter().filter_map(Json::as_f64).collect();
            if coords.len() == a.len() {
                gustave_widgets::numfmt::point(&coords, 2)
            } else {
                it.to_string()
            }
        }
        other => other.to_string(),
    }
}

/// A list of names (faces, edges, points…) filled by clicks in the view: a selection
/// box (doc 17 E-41) with remove buttons; a click on the box makes it the active one.
fn list_picker(ui: &mut Ui, cx: &mut FormCx<'_>, label: Msg, params: &mut Json, key: &str) -> bool {
    let hint = match key {
        "edges" => Msg::PickEdgesHint.text(),
        "faces" => Msg::PickFacesHint.text(),
        "positions" => Msg::PositionsHint.text(),
        _ => Msg::PickHint.text(),
    };
    list_box(ui, cx, label.text(), hint, params, key)
}

fn list_box(
    ui: &mut Ui,
    cx: &mut FormCx<'_>,
    label: &str,
    hint: &str,
    params: &mut Json,
    key: &str,
) -> bool {
    let items: Vec<Json> = params
        .get(key)
        .and_then(Json::as_array)
        .cloned()
        .unwrap_or_default();
    let texts: Vec<String> = items
        .iter()
        .map(|it| lot_h2::point_text(cx.doc, it))
        .collect();
    let tips: Vec<String> = items
        .iter()
        .map(|it| it.as_str().map_or_else(|| item_text(it), String::from))
        .collect();
    let active = cx.active.as_deref() == Some(key);
    let r = selection_box_with_tips(ui, ("list", key), label, &texts, &tips, active, hint);
    if r.activated {
        *cx.active = Some(key.to_string());
    }
    if let Some(i) = r.removed {
        let mut items = items;
        items.remove(i);
        set(params, key, Json::Array(items));
        return true;
    }
    if r.cleared {
        set(params, key, json!([]));
        return true;
    }
    false
}

/// Regions of the profile sketch (R-902): a selection box filled by clicks in the view
/// (the hovered region is hatched); shown when the sketch curves bound more than one
/// region or regions are already chosen. Becomes the active field when nothing is
/// chosen yet.
fn regions_picker(ui: &mut Ui, cx: &mut FormCx<'_>, params: &mut Json) -> bool {
    let chosen = crate::region_pick::chosen(params);
    let Some(arr) = params
        .get("profile")
        .and_then(Json::as_str)
        .and_then(|n| cx.doc.by_name(n))
        .and_then(|o| poncelet_core::regions::sketch_arrangement(cx.doc, o.id))
    else {
        return false;
    };
    let regions = arr.regions();
    if regions.len() < 2 && chosen.is_empty() {
        return false;
    }
    if chosen.is_empty() && cx.active.is_none() {
        *cx.active = Some("regions".into());
    }
    let texts: Vec<String> = chosen
        .iter()
        .map(|n| match regions.iter().position(|r| &r.name == n) {
            Some(i) => Msg::RegionItem.fmt(&[
                &(i + 1).to_string(),
                &gustave_widgets::numfmt::with_unit(
                    &gustave_widgets::numfmt::number(regions[i].area, 1),
                    "mm²",
                ),
            ]),
            None => n.clone(),
        })
        .collect();
    let active = cx.active.as_deref() == Some("regions");
    let r = selection_box_with_tips(
        ui,
        ("list", "regions"),
        Msg::FieldRegions.text(),
        &texts,
        &chosen,
        active,
        Msg::RegionsHint.text(),
    );
    if r.activated {
        *cx.active = Some("regions".into());
    }
    if let Some(i) = r.removed {
        let mut l = chosen;
        l.remove(i);
        set(params, "regions", json!(l));
        return true;
    }
    if r.cleared {
        remove(params, "regions");
        return true;
    }
    false
}

/// Records the body holding a picked face / edge (`support` of datums, `body` of
/// sketch placements, `target` of body operations).
fn support_of_pick(params: &mut Json, key: &str, body: &str) {
    let _ = key;
    if params.get("body").is_some() || params.get("support").is_some() {
        return;
    }
    set(params, "body", json!(body));
}

// ------------------------------------------------------------------ forms

/// Draws the dedicated form of `op`; `None` when `op` has none.
pub fn form(ui: &mut Ui, op: &str, params: &mut Json, cx: &mut FormCx<'_>) -> Option<bool> {
    if !DEDICATED.contains(&op) {
        return None;
    }
    let before = params.clone();
    let doc = cx.doc;
    let mut changed = false;
    match op {
        "design.revolve" => changed |= revolve_form(ui, params, cx),
        "design.fillet" => changed |= fillet_form(ui, params, cx),
        "design.chamfer" => changed |= chamfer_form(ui, params, cx),
        "design.plane" => changed |= plane_form(ui, params, cx),
        "design.axis" => changed |= axis_form(ui, params, cx),
        "design.point" => {
            let opts = [
                ("coordinates", Msg::MethodCoordinates.text()),
                ("vertex", Msg::MethodVertex.text()),
            ];
            let mut mode = if params.get("vertex").and_then(Json::as_str).is_some() {
                json!({"m": "vertex"})
            } else {
                json!({"m": "coordinates"})
            };
            if combo(
                ui,
                "pt-method",
                Msg::FieldMethod,
                &mut mode,
                "m",
                &opts,
                "coordinates",
            ) {
                if mode["m"] == "vertex" {
                    set(params, "vertex", json!(""));
                } else {
                    remove(params, "vertex");
                }
                changed = true;
            }
            if mode["m"] == "vertex" {
                field_label(ui, Msg::FieldVertex.text());
                let mut t = text_of(params, "vertex");
                if controls::text_input(ui, &mut t, "A & B & C", f32::INFINITY).changed() {
                    set(params, "vertex", json!(t));
                    changed = true;
                }
            } else {
                for (k, m) in [("x", Msg::FieldX), ("y", Msg::FieldY), ("z", Msg::FieldZ)] {
                    changed |= expr(ui, doc, op, k, m, params);
                }
                controls::muted(ui, Msg::PickHint.text());
            }
        }
        "design.extrude" => changed |= extrude_form(ui, params, cx),
        "design.shell" => {
            group_title(ui, Msg::GroupSelections.text());
            changed |= list_picker(ui, cx, Msg::FieldOpenFaces, params, "faces");
            group_title(ui, Msg::GroupParameters.text());
            changed |= expr(ui, doc, op, "thickness", Msg::FieldThickness, params);
            changed |= body_combo(ui, "shell-target", doc, params);
        }
        "design.hole" => changed |= hole_form(ui, params, cx),
        "design.pattern" => changed |= pattern_form(ui, params, cx),
        "design.mirror" => {
            changed |= body_combo(ui, "mirror-target", doc, params);
            let face = text_of(params, "face");
            if face.is_empty() {
                let opts = plane_options(cx);
                changed |= ref_combo(
                    ui,
                    cx,
                    "mirror-plane",
                    Msg::FieldMirrorPlane,
                    params,
                    "plane",
                    &opts,
                    "XY",
                );
            } else {
                changed |= element_picker(ui, cx, Msg::FieldFace, params, "face", PickedKind::Face);
            }
            changed |= seeds_form(ui, "design.mirror", params, cx);
        }
        "design.delete" => changed |= delete_form(ui, params, cx),
        "design.thread" => changed |= thread_form(ui, params, cx),
        "design.check" => changed |= check_form(ui, params, cx),
        "design.thread.check" => changed |= pair_form(ui, params, cx),
        "design.mate" => changed |= mate_form(ui, params, cx),
        "design.occurrence.insert" => changed |= insert_form(ui, params, cx),
        "design.interference" => changed |= interference_form(ui, params, cx),
        "design.import" => changed |= import_form(ui, params, cx),
        "design.export" => changed |= crate::export_dialog::export_form(ui, params, doc),
        "design.occurrence.move" => changed |= move_form(ui, params, cx),
        "design.sweep" => changed |= sweep_form(ui, params, cx),
        "design.loft" => changed |= loft_form(ui, params, cx),
        _ => {}
    }
    ui.add_space(4.0);
    changed |= options_fold(ui, op, params, cx);
    if !changed {
        changed = *params != before;
    }
    if changed {
        ui.ctx().request_repaint();
    }
    cx.requests
        .extend(take_creations(ui.ctx(), cx.doc, cx.editing));
    Some(changed)
}

/// « Options » section, closed by default (E-41): secondary settings of the operation
/// and the name of the new feature.
fn options_fold(ui: &mut Ui, op: &str, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    if matches!(
        op,
        "design.delete"
            | "design.check"
            | "design.thread.check"
            | "design.interference"
            | "design.export"
            | "design.occurrence.move"
    ) {
        return false;
    }
    let doc = cx.doc;
    form_layout::fold(ui, ("options", op), Msg::MoreOptions.text(), false, |ui| {
        let mut c = false;
        match op {
            "design.fillet" => {
                c |= body_combo(ui, "fillet-target", doc, params);
                c |= expr(ui, doc, op, "tolerance", Msg::FieldTolerance, params);
            }
            "design.chamfer" => c |= body_combo(ui, "chamfer-target", doc, params),
            "design.thread" if !is_custom_thread(params) => c |= starts_field(ui, params),
            _ => {}
        }
        c | name_field(ui, params)
    })
    .unwrap_or(false)
}

/// Number of starts of a thread (`starts`): an integer from 1 (default) to 8, never a
/// value with a unit (R-407).
fn starts_field(ui: &mut Ui, params: &mut Json) -> bool {
    field_label(ui, Msg::FieldStarts.text());
    let current = params
        .get("starts")
        .and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|t| t.trim().parse().ok()))
        })
        .unwrap_or(1)
        .clamp(1, 8) as u32;
    let mut n = current;
    ui.add(
        gustave_widgets::numfmt::drag_value(&mut n, "", 0)
            .range(1..=8)
            .speed(0.05),
    );
    if n == current {
        return false;
    }
    if n == 1 {
        remove(params, "starts");
    } else {
        params["starts"] = serde_json::json!(n);
    }
    true
}

/// `true` when the sketch `name` has its own support (a plane or a face: `frame` output),
/// so that a feature using it as profile needs no sketch plane of its own.
pub(crate) fn sketch_has_support(doc: &Document, name: &str) -> bool {
    doc.by_name(name)
        .and_then(|o| doc.outputs(o.id))
        .is_some_and(|out| out.get("frame").is_some())
}

/// Sketches of the document (profile choices).
fn sketch_names(doc: &Document) -> Vec<String> {
    doc.objects()
        .filter(|o| o.kind == "sketch.sketch")
        .map(|o| o.name.clone())
        .collect()
}

fn operation_combo(ui: &mut Ui, id: &str, params: &mut Json, doc: &Document) -> bool {
    let ops = [
        ("new", Msg::OpNew.text()),
        ("join", Msg::OpJoin.text()),
        ("cut", Msg::OpCut.text()),
        ("intersect", Msg::OpIntersect.text()),
    ];
    let mut changed = combo(
        ui,
        &format!("{id}-op"),
        Msg::FieldOperation,
        params,
        "operation",
        &ops,
        "new",
    );
    let operation = text_of(params, "operation");
    if !operation.is_empty() && operation != "new" {
        changed |= body_combo(ui, &format!("{id}-target"), doc, params);
    }
    changed
}

/// Revolution: profile, axis, angle; operation; sketch plane in « Options ».
fn revolve_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let op = "design.revolve";
    group_title(ui, Msg::GroupSelections.text());
    let sketches = sketch_names(doc);
    let sk: Vec<(&str, &str)> = sketches.iter().map(|n| (n.as_str(), n.as_str())).collect();
    let mut changed = combo(
        ui,
        "rev-profile",
        Msg::FieldProfile,
        params,
        "profile",
        &sk,
        "",
    );
    changed |= regions_picker(ui, cx, params);
    let mut axes = vec!["X".to_string(), "Y".to_string()];
    axes.extend(
        cx.datums
            .iter()
            .filter(|d| d.shape.kind() == DatumKind::Axis)
            .map(|d| d.name.clone()),
    );
    let current = text_of(params, "axis");
    if !current.is_empty() && !axes.contains(&current) {
        axes.push(current);
    }
    // Axe sur une arête (R-903) : la liste est remplacée par l'arête choisie.
    if text_of(params, "axis_edge").is_empty() {
        changed |= ref_combo(
            ui,
            cx,
            "rev-axis",
            Msg::FieldAxis,
            params,
            "axis",
            &axes,
            "X",
        );
    }
    changed |= axis_edge_box(ui, cx, params);
    controls::muted(ui, Msg::RevolveAxisHint.text());
    group_title(ui, Msg::GroupParameters.text());
    changed |= expr(ui, doc, op, "angle", Msg::FieldAngle, params);
    changed |= operation_combo(ui, "rev", params, doc);
    let opened = form_layout::fold(
        ui,
        ("rev-plane", op),
        Msg::FieldSketchPlane.text(),
        false,
        |ui| {
            let mut c = false;
            if text_of(params, "face").is_empty() {
                let planes = plane_options(cx);
                // Vide : le plan de l'esquisse (une valeur écrite le remplacerait).
                c |= ref_combo_with(
                    ui,
                    cx,
                    "rev-plane",
                    Msg::FieldSketchPlane,
                    params,
                    "plane",
                    &planes,
                    "",
                    Msg::PlaneOfSketch,
                );
            }
            c |= element_picker(ui, cx, Msg::FieldFace, params, "face", PickedKind::Face);
            c |= expr(ui, doc, op, "plane_offset", Msg::FieldPlaneOffset, params);
            c
        },
    );
    changed | opened.unwrap_or(false)
}

/// Revolution axis on a body edge (R-903): the picked straight edge, removable; a click
/// on a straight edge or a sketch line in the view (field « Axis » active) sets it.
fn axis_edge_box(ui: &mut Ui, cx: &mut FormCx<'_>, params: &mut Json) -> bool {
    let edge = text_of(params, "axis_edge");
    let active = cx.active.as_deref() == Some("axis");
    if edge.is_empty() {
        if active {
            controls::muted(ui, Msg::AxisPickHint.text());
        }
        return false;
    }
    let shown = vec![Msg::AxisOnEdge.fmt(&[&readable_element(&edge)])];
    let r = selection_box_with_tips(
        ui,
        ("pick", "axis_edge"),
        Msg::FieldAxis.text(),
        &shown,
        std::slice::from_ref(&edge),
        active,
        Msg::AxisPickHint.text(),
    );
    if r.activated {
        *cx.active = Some("axis".into());
    }
    if r.removed.is_some() || r.cleared {
        remove(params, "axis_edge");
        remove(params, "axis_body");
        return true;
    }
    false
}

/// Sweep (R-903): profile and its regions, path; operation.
fn sweep_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    group_title(ui, Msg::GroupSelections.text());
    let sketches = sketch_names(doc);
    let sk: Vec<(&str, &str)> = sketches.iter().map(|n| (n.as_str(), n.as_str())).collect();
    let mut changed = combo(
        ui,
        "sweep-profile",
        Msg::FieldProfile,
        params,
        "profile",
        &sk,
        "",
    );
    changed |= regions_picker(ui, cx, params);
    let profile = text_of(params, "profile");
    let paths: Vec<(&str, &str)> = sk
        .iter()
        .copied()
        .filter(|(n, _)| *n != profile.as_str())
        .collect();
    changed |= combo(ui, "sweep-path", Msg::FieldPath, params, "path", &paths, "");
    group_title(ui, Msg::GroupParameters.text());
    changed |= operation_combo(ui, "sweep", params, doc);
    changed
}

/// Loft (R-903): ordered section sketches (a list with a combo to add one); operation.
fn loft_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    group_title(ui, Msg::GroupSelections.text());
    let chosen = str_list(params, "sections");
    let r = selection_box_with_tips(
        ui,
        ("list", "sections"),
        Msg::FieldSections.text(),
        &chosen,
        &chosen,
        false,
        Msg::SectionsHint.text(),
    );
    let mut changed = false;
    if let Some(i) = r.removed {
        let mut l = chosen.clone();
        l.remove(i);
        set(params, "sections", json!(l));
        changed = true;
    }
    if r.cleared {
        set(params, "sections", json!([]));
        changed = true;
    }
    let free: Vec<String> = sketch_names(doc)
        .into_iter()
        .filter(|n| !chosen.contains(n))
        .collect();
    if !free.is_empty() {
        let opts: Vec<(&str, &str)> = free.iter().map(|n| (n.as_str(), n.as_str())).collect();
        let mut pick = json!({});
        if combo_with(
            ui,
            "loft-add",
            Msg::AddSection,
            &mut pick,
            "s",
            &opts,
            "",
            Msg::ComboChoose,
        ) && let Some(n) = pick.get("s").and_then(Json::as_str)
        {
            let mut l = str_list(params, "sections");
            l.push(n.to_string());
            set(params, "sections", json!(l));
            changed = true;
        }
    }
    group_title(ui, Msg::GroupParameters.text());
    changed |= operation_combo(ui, "loft", params, doc);
    changed
}

/// Fillet: edges (and faces for all their edges), radius; tolerance in « Options ».
/// Failing edge of a refused fillet or chamfer (R-1145): named in red under the list,
/// with « Remove this edge », which takes it out of `edges`. Returns `true` on removal.
fn failing_edge_row(ui: &mut Ui, cx: &FormCx<'_>, params: &mut Json) -> bool {
    let Some(edge) = cx.failing_edge else {
        return false;
    };
    let mut edges = str_list(params, "edges");
    // L'arête vient d'une face de la liste (« une face pour toutes ses arêtes ») : la
    // retirer remplace la face par ses autres arêtes.
    let from_face = cx
        .failing_face
        .filter(|(f, _)| str_list(params, "faces").iter().any(|g| g == f));
    if !edges.iter().any(|e| e == edge) && from_face.is_none() {
        return false;
    }
    let p = gustave_widgets::style::theme(ui.ctx()).palette;
    controls::colored(
        ui,
        Msg::FailingEdge.fmt(&[&readable_element(edge)]),
        p.danger,
    );
    let clicked = Button::new(Msg::RemoveFailingEdge.text())
        .show(ui)
        .on_hover_text(Msg::RemoveFailingEdgeHint.text())
        .clicked();
    if clicked {
        if let Some((face, face_edges)) = from_face {
            let mut faces = str_list(params, "faces");
            faces.retain(|f| f != face);
            set(params, "faces", json!(faces));
            for e in face_edges {
                if !edges.contains(e) {
                    edges.push(e.clone());
                }
            }
        }
        edges.retain(|e| e != edge);
        set(params, "edges", json!(edges));
    }
    clicked
}

/// « Propagate to tangent edges » of a fillet or chamfer, checked by default (revue
/// doc 19, lot H3, R-1603): the chosen edges take the edges continuing them tangentially.
fn tangent_checkbox(ui: &mut Ui, params: &mut Json) -> bool {
    let mut v = params
        .get("tangent")
        .and_then(Json::as_bool)
        .unwrap_or(true);
    let r = controls::checkbox(ui, &mut v, Msg::FieldTangentChain.text())
        .on_hover_text(Msg::TipTangentChain.text());
    if r.changed() {
        set(params, "tangent", json!(v));
        return true;
    }
    false
}

fn fillet_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let op = "design.fillet";
    group_title(ui, Msg::GroupSelections.text());
    let mut changed = list_picker(ui, cx, Msg::FieldEdges, params, "edges");
    changed |= failing_edge_row(ui, cx, params);
    if !str_list(params, "faces").is_empty() || cx.active.as_deref() == Some("faces") {
        changed |= list_picker(ui, cx, Msg::FieldFaces, params, "faces");
    }
    changed |= tangent_checkbox(ui, params);
    group_title(ui, Msg::GroupParameters.text());
    changed |= expr(ui, doc, op, "radius", Msg::FieldRadius, params);
    changed
}

/// Chamfer: edges, equal distances or distance + angle from a reference face.
fn chamfer_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let op = "design.chamfer";
    group_title(ui, Msg::GroupSelections.text());
    let mut changed = list_picker(ui, cx, Msg::FieldEdges, params, "edges");
    changed |= failing_edge_row(ui, cx, params);
    if !str_list(params, "faces").is_empty() || cx.active.as_deref() == Some("faces") {
        changed |= list_picker(ui, cx, Msg::FieldFaces, params, "faces");
    }
    changed |= tangent_checkbox(ui, params);
    group_title(ui, Msg::GroupParameters.text());
    let angled = params.get("angle").is_some_and(|v| !v.is_null());
    let kinds = [
        ("equal", Msg::ChamferEqual.text()),
        ("angle", Msg::ChamferAngle.text()),
    ];
    let mut kind = json!({"k": if angled { "angle" } else { "equal" }});
    if combo(
        ui,
        "chamfer-kind",
        Msg::FieldMethod,
        &mut kind,
        "k",
        &kinds,
        "equal",
    ) {
        if kind["k"] == "angle" {
            set(params, "angle", json!("45 deg"));
            *cx.active = Some("reference_face".into());
        } else {
            remove(params, "angle");
            remove(params, "reference_face");
        }
        changed = true;
    }
    changed |= expr(ui, doc, op, "distance", Msg::FieldDistance, params);
    if kind["k"] == "angle" {
        changed |= expr(ui, doc, op, "angle", Msg::FieldAngle, params);
        changed |= element_picker(
            ui,
            cx,
            Msg::FieldReferenceFace,
            params,
            "reference_face",
            PickedKind::Face,
        );
    }
    changed
}

fn plane_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let op = "design.plane";
    let opts = [
        ("offset", Msg::MethodOffset.text()),
        ("three_points", Msg::MethodThreePoints.text()),
        ("angle", Msg::MethodAngle.text()),
    ];
    let mut changed = combo(
        ui,
        "plane-method",
        Msg::FieldMethod,
        params,
        "method",
        &opts,
        "offset",
    );
    if changed {
        *cx.active = default_active(op, params).map(String::from);
    }
    let method = params
        .get("method")
        .and_then(Json::as_str)
        .unwrap_or("offset")
        .to_string();
    match method.as_str() {
        "three_points" => {
            changed |= list_picker(ui, cx, Msg::FieldPoints, params, "points");
        }
        "angle" => {
            let planes = plane_options(cx);
            changed |= ref_combo(
                ui,
                cx,
                "plane-base",
                Msg::FieldBase,
                params,
                "base",
                &planes,
                "XY",
            );
            let axes = axis_options(cx, false);
            changed |= ref_combo(
                ui,
                cx,
                "plane-axis",
                Msg::FieldAxis,
                params,
                "axis",
                &axes,
                "X",
            );
            changed |= expr(ui, doc, op, "angle", Msg::FieldAngle, params);
        }
        _ => {
            if text_of(params, "face").is_empty() {
                let planes = plane_options(cx);
                changed |= ref_combo(
                    ui,
                    cx,
                    "plane-base",
                    Msg::FieldBase,
                    params,
                    "base",
                    &planes,
                    "XY",
                );
            } else {
                changed |= element_picker(ui, cx, Msg::FieldFace, params, "face", PickedKind::Face);
            }
            changed |= expr(ui, doc, op, "distance", Msg::FieldDistance, params);
        }
    }
    changed |= checkbox(ui, Msg::FieldFlip, params, "flip", false);
    changed
}

fn axis_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let opts = [
        ("two_points", Msg::MethodTwoPoints.text()),
        ("edge", Msg::MethodEdge.text()),
        ("planes", Msg::MethodPlanes.text()),
        ("cylinder", Msg::MethodCylinder.text()),
    ];
    let mut changed = combo(
        ui,
        "axis-method",
        Msg::FieldMethod,
        params,
        "method",
        &opts,
        "two_points",
    );
    if changed {
        *cx.active = default_active("design.axis", params).map(String::from);
    }
    match params
        .get("method")
        .and_then(Json::as_str)
        .unwrap_or("two_points")
    {
        "edge" => {
            changed |= element_picker(ui, cx, Msg::FieldEdge, params, "edge", PickedKind::Edge)
        }
        "cylinder" => {
            changed |= element_picker(ui, cx, Msg::FieldFace, params, "face", PickedKind::Face)
        }
        "planes" => changed |= list_picker(ui, cx, Msg::FieldPlanes, params, "planes"),
        _ => changed |= list_picker(ui, cx, Msg::FieldPoints, params, "points"),
    }
    changed |= checkbox(ui, Msg::FieldFlip, params, "flip", false);
    changed
}

fn extrude_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let op = "design.extrude";
    // Sélections : l'esquisse à extruder.
    group_title(ui, Msg::GroupSelections.text());
    let sketches = sketch_names(doc);
    let sk: Vec<(&str, &str)> = sketches.iter().map(|n| (n.as_str(), n.as_str())).collect();
    let mut changed = combo(
        ui,
        "ex-profile",
        Msg::FieldProfile,
        params,
        "profile",
        &sk,
        "",
    );
    changed |= regions_picker(ui, cx, params);
    // Paramètres principaux : étendue, distance, sens, opération.
    group_title(ui, Msg::GroupParameters.text());
    let extents = [
        ("blind", Msg::ExtentBlind.text()),
        ("through_all", Msg::ExtentThroughAll.text()),
        ("up_to", Msg::ExtentUpTo.text()),
        ("up_to_next", Msg::ExtentUpToNext.text()),
    ];
    changed |= combo(
        ui,
        "ex-extent",
        Msg::FieldExtent,
        params,
        "extent",
        &extents,
        "blind",
    );
    match params
        .get("extent")
        .and_then(Json::as_str)
        .unwrap_or("blind")
    {
        "blind" => {
            changed |= expr(ui, doc, op, "distance", Msg::FieldDistance, params);
            changed |= checkbox(ui, Msg::FieldSymmetric, params, "symmetric", false);
        }
        "up_to" => {
            if text_of(params, "up_to_face").is_empty() {
                let planes = plane_options(cx);
                changed |= ref_combo(
                    ui,
                    cx,
                    "ex-upto",
                    Msg::FieldUpTo,
                    params,
                    "up_to",
                    &planes,
                    "",
                );
            }
            changed |= element_picker(
                ui,
                cx,
                Msg::FieldFace,
                params,
                "up_to_face",
                PickedKind::Face,
            );
        }
        _ => {}
    }
    let dirs = [
        ("normal", Msg::DirNormal.text()),
        ("reverse", Msg::DirReverse.text()),
    ];
    // Sens absent : celui du cœur (normale ; vers la matière pour un enlèvement, R-008),
    // affiché « Automatique » plutôt qu'un « Normal » qui ne serait pas écrit.
    changed |= combo_with(
        ui,
        "ex-dir",
        Msg::FieldDirection,
        params,
        "direction",
        &dirs,
        "",
        Msg::DirAuto,
    );
    changed |= operation_combo(ui, "ex", params, doc);
    // Sections repliables, fermées par défaut : dépouille, plan d'esquisse.
    let draft = form_layout::fold(ui, ("ex-draft", op), Msg::FieldDraft.text(), false, |ui| {
        expr(ui, doc, op, "draft", Msg::FieldDraft, params)
    });
    changed |= draft.unwrap_or(false);
    // Plan d'esquisse (R-322) : inutile quand l'esquisse a son propre support (plan ou
    // face), sauf s'il est déjà renseigné (il remplace alors ce support : on le dit).
    let profile = text_of(params, "profile");
    let supported = !profile.is_empty() && sketch_has_support(doc, &profile);
    let overridden = !text_of(params, "plane").is_empty() || !text_of(params, "face").is_empty();
    if supported && !overridden {
        return changed;
    }
    let plane = form_layout::fold(
        ui,
        ("ex-plane", op),
        Msg::FieldSketchPlane.text(),
        supported,
        |ui| {
            let mut c = false;
            if supported {
                let p = gustave_widgets::style::theme(ui.ctx()).palette;
                controls::colored(ui, Msg::SketchPlaneOverride.text(), p.warning);
            }
            if text_of(params, "face").is_empty() {
                let planes = plane_options(cx);
                c |= ref_combo_with(
                    ui,
                    cx,
                    "ex-plane",
                    Msg::FieldSketchPlane,
                    params,
                    "plane",
                    &planes,
                    "",
                    Msg::PlaneOfSketch,
                );
            }
            c |= element_picker(ui, cx, Msg::FieldFace, params, "face", PickedKind::Face);
            c |= expr(ui, doc, op, "plane_offset", Msg::FieldPlaneOffset, params);
            c
        },
    );
    changed | plane.unwrap_or(false)
}

/// Where the holes go (doc 17 E-15): clicks on the face, sketch points clicked in the
/// 3D view (`points`), or every point of a sketch following a rule (`sketch` +
/// `sketch_points`). The face of a sketch placed on a face fills the empty `face`.
fn hole_positions(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let has = |k: &str| match params.get(k) {
        Some(Json::Array(a)) => !a.is_empty(),
        Some(Json::String(t)) => !t.is_empty(),
        _ => false,
    };
    let mode = if has("sketch") {
        "sketch"
    } else if has("points") || cx.active.as_deref() == Some("points") {
        "points"
    } else {
        "positions"
    };
    field_label(ui, Msg::HoleSource.text());
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for (m, label, tip) in [
            ("positions", Msg::HoleSourceClicks, Msg::HoleSourceClicksTip),
            ("points", Msg::HoleSourcePoints, Msg::HoleSourcePointsTip),
            ("sketch", Msg::HoleSourceSketch, Msg::HoleSourceSketchTip),
        ] {
            if controls::choice(ui, mode == m, label.text())
                .on_hover_text(tip.text())
                .clicked()
                && mode != m
            {
                picked = Some(m);
            }
        }
    });
    let mut changed = false;
    let mode = match picked {
        Some(m) => {
            for k in ["positions", "points", "sketch", "sketch_points"] {
                remove(params, k);
            }
            match m {
                "sketch" => {
                    // L'esquisse la plus récente qui a des points.
                    let last = sketch_names(doc).into_iter().rev().find(|n| {
                        doc.by_name(n)
                            .and_then(|o| poncelet_core::sketch_points(doc, o.id).ok())
                            .is_some_and(|l| !l.is_empty())
                    });
                    if let Some(n) = last {
                        set(params, "sketch", json!(n));
                    }
                    *cx.active = None;
                }
                other => *cx.active = Some(other.to_string()),
            }
            changed = true;
            m
        }
        None => mode,
    };
    match mode {
        "points" => {
            changed |= list_box(
                ui,
                cx,
                Msg::FieldSketchPoints.text(),
                Msg::HoleSourcePointsHint.text(),
                params,
                "points",
            );
        }
        "sketch" => {
            let sketches = sketch_names(doc);
            let opts: Vec<(&str, &str)> =
                sketches.iter().map(|n| (n.as_str(), n.as_str())).collect();
            changed |= combo(
                ui,
                "hole-src",
                Msg::FieldFromSketch,
                params,
                "sketch",
                &opts,
                "",
            );
            let rules = [
                ("isolated", Msg::RuleIsolated.text()),
                ("centers", Msg::RuleCenters.text()),
                ("isolated_and_centers", Msg::RuleIsolatedCenters.text()),
                ("all", Msg::RuleAll.text()),
            ];
            changed |= combo(
                ui,
                "hole-rule",
                Msg::FieldPointRule,
                params,
                "sketch_points",
                &rules,
                // Défaut du cœur à la création (revue R-804).
                "isolated_and_centers",
            );
            let sketch = text_of(params, "sketch");
            if let Some(o) = doc.by_name(&sketch)
                && let Ok(points) = poncelet_core::sketch_points(doc, o.id)
            {
                let rule = Some(text_of(params, "sketch_points"))
                    .filter(|t| !t.trim().is_empty())
                    .and_then(|t| poncelet_core::PointRule::parse(&t).ok())
                    .unwrap_or(poncelet_core::PointRule::IsolatedAndCenters);
                let n = rule_count(&rule, &points);
                controls::muted(ui, Msg::HolePointCount.fmt(&[&n, &points.len()]));
            }
        }
        _ => changed |= list_picker(ui, cx, Msg::FieldPositions, params, "positions"),
    }
    // La face portant l'esquisse choisie remplit la face vide.
    let sketch = match mode {
        "sketch" => Some(text_of(params, "sketch")),
        "points" => params
            .get("points")
            .and_then(Json::as_array)
            .and_then(|l| l.first())
            .and_then(Json::as_str)
            .and_then(|n| n.rsplit_once("/P"))
            .map(|(s, _)| s.to_string()),
        _ => None,
    };
    if text_of(params, "face").is_empty()
        && let Some(sk) = sketch
        && let Some((face, body)) = crate::model::sketch_face_support(doc, &sk)
    {
        set(params, "face", json!(face));
        set(params, "target", json!(body));
        changed = true;
    }
    changed
}

/// Number of sketch points a hole rule keeps (coincident points once, as the core).
fn rule_count(rule: &poncelet_core::PointRule, points: &[poncelet_core::SketchPoint]) -> usize {
    let mut kept: Vec<[f64; 2]> = Vec::new();
    for p in points {
        if rule.keeps(p.id, &p.roles)
            && !kept
                .iter()
                .any(|q| (q[0] - p.uv[0]).hypot(q[1] - p.uv[1]) <= 1e-6)
        {
            kept.push(p.uv);
        }
    }
    kept.len()
}

/// ISO metric sizes of the hole wizard (`design.hole`).
pub const HOLE_SIZES: &[&str] = &[
    "M2", "M2.5", "M3", "M4", "M5", "M6", "M8", "M10", "M12", "M14", "M16", "M18", "M20", "M22",
    "M24",
];

fn hole_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let op = "design.hole";
    lot_h2::reset_on_open(ui, cx.editing);
    // Sélections : la face ; puis les paramètres (type, cotes) ; la liste des positions
    // vient en dernier, elle grandit à chaque clic (R-502).
    group_title(ui, Msg::GroupSelections.text());
    let mut changed = element_picker(ui, cx, Msg::FieldFace, params, "face", PickedKind::Face);
    group_title(ui, Msg::GroupParameters.text());
    let types = [
        ("simple", Msg::HoleSimple.text()),
        ("counterbore", Msg::HoleCounterbore.text()),
        ("countersink", Msg::HoleCountersink.text()),
        ("tapped", Msg::HoleTapped.text()),
    ];
    changed |= combo(
        ui,
        "hole-type",
        Msg::FieldHoleType,
        params,
        "hole_type",
        &types,
        "simple",
    );
    let kind = text_of(params, "hole_type");
    if kind == "tapped" {
        // Passage en Taraudé (R-006) : une taille de vis choisie avant (document
        // existant) devient la désignation correspondante. Sans taille, la désignation
        // reste vide (revue doc 19, R-1201 : aucune valeur préremplie).
        let current = text_of(params, "size");
        if HOLE_SIZES.contains(&current.as_str())
            && let Some(row) = row_of_designation(&current)
        {
            set(params, "size", json!(row));
            changed = true;
        }
        // Taraudé : normalisé (toutes les familles qui existent en intérieur) ou
        // personnalisé, comme un filetage posé sur des points (revue doc 19, lot H2,
        // R-1551).
        changed |= lot_h2::tapped_mode_switch(ui, params);
        if is_custom_thread(params) {
            changed |= lot_h2::hole_custom_fields(ui, doc, params);
        } else {
            changed |= family_and_size(ui, params, "hole", "size", Some(true), None);
        }
        changed |= lot_h2::follow_tap_drill(ui, doc, params);
        let family = family_of_designation(&text_of(params, "size"));
        if family.is_some_and(Family::tapered) {
            let practices = [
                ("straight", Msg::DrillStraight.text()),
                ("taper_ream", Msg::DrillTaperReam.text()),
            ];
            changed |= combo(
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
            changed = true;
        }
        // Ø de perçage libre (R-1201) ; vide : celui de la désignation, affiché.
        changed |= expr(ui, doc, op, "diameter", Msg::FieldDrillDiameter, params);
        if text_of(params, "diameter").trim().is_empty()
            && let Some(spec) = lot_h2::hole_thread_spec(doc, params)
        {
            controls::muted(
                ui,
                Msg::HoleFromTapDrill.fmt(&[
                    &gustave_widgets::numfmt::mm(spec.tap_drill_mm, 2),
                    &spec.row_name(),
                ]),
            );
        }
        changed |= lot_h2::tap_drill_note(ui, doc, params);
    } else {
        // Sortie de Taraudé : plus de taraudage personnalisé (R-1551).
        if is_custom_thread(params) {
            for k in lot_h2::HOLE_CUSTOM_KEYS {
                remove(params, k);
            }
            changed = true;
        }
        let current = text_of(params, "size");
        if !current.is_empty() && !HOLE_SIZES.contains(&current.as_str()) {
            // Retour d'un taraudage : la vis de même diamètre nominal (M6x1 → M6), sinon
            // plus de taille (les cotes se saisissent).
            let nominal = current.split(['x', '-']).next().unwrap_or_default();
            if HOLE_SIZES.contains(&nominal) {
                set(params, "size", json!(nominal));
            } else {
                remove(params, "size");
            }
            remove(params, "drill_practice");
            changed = true;
        }
        // Cotes libres, vides par défaut (R-1201) : valeur, expression ou paramètre.
        changed |= expr(ui, doc, op, "diameter", Msg::FieldDiameter, params);
        if kind == "counterbore" {
            changed |= expr(
                ui,
                doc,
                op,
                "cbore_diameter",
                Msg::FieldCboreDiameter,
                params,
            );
            changed |= expr(ui, doc, op, "cbore_depth", Msg::FieldCboreDepth, params);
        } else if kind == "countersink" {
            changed |= expr(
                ui,
                doc,
                op,
                "csink_diameter",
                Msg::FieldCsinkDiameter,
                params,
            );
            changed |= expr(ui, doc, op, "csink_angle", Msg::FieldCsinkAngle, params);
        }
        hole_size_hint(ui, params, &kind);
        changed |= hole_suggestion(ui, params, &kind);
    }
    let extents = [
        ("blind", Msg::ExtentBlind.text()),
        ("through_all", Msg::ExtentThroughAll.text()),
    ];
    changed |= combo(
        ui,
        "hole-extent",
        Msg::FieldExtent,
        params,
        "extent",
        &extents,
        "blind",
    );
    let blind = params
        .get("extent")
        .and_then(Json::as_str)
        .unwrap_or("blind")
        == "blind";
    if blind {
        // Profondeur libre, vide par défaut (R-1201 remplace la valeur préremplie de
        // R-317) : Valider reste grisé tant qu'elle manque, avec la raison ci-dessous.
        changed |= expr(ui, doc, op, "depth", Msg::FieldDepth, params);
        changed |= expr(ui, doc, op, "drill_point", Msg::FieldDrillPoint, params);
    }
    if kind == "tapped" {
        changed |= expr(ui, doc, op, "thread_depth", Msg::FieldThreadDepth, params);
    }
    if blind {
        lot_h2::through_note(ui, cx.through_holes);
    }
    changed |= hole_positions(ui, params, cx);
    // Cote manquante : la raison, sous la liste, une fois la face choisie (l'absence de
    // face est déjà dite au pied du dialogue).
    if !text_of(params, "face").is_empty() || !text_of(params, "sketch").is_empty() {
        let warn = gustave_widgets::style::theme(ui.ctx()).palette.warning;
        if kind != "tapped" && hole_missing_diameter(params) {
            controls::colored(ui, Msg::HoleNeedsDiameter.text(), warn);
        }
        // Raison précise d'un Valider grisé (revue doc 19, lot H2, R-1554).
        for r in lot_h2::hole_reasons(doc, params, &kind) {
            controls::colored(ui, r, warn);
        }
        if blind && text_of(params, "depth").trim().is_empty() {
            controls::colored(ui, Msg::HoleNeedsDepth.text(), warn);
        }
    }
    changed
}

/// Fit of the screw suggestion (dialog state, not a property: the suggestion only fills
/// the fields).
fn suggestion_fit(params: &Json) -> poncelet_core::hole_std::Fit {
    text_of(params, "fit")
        .parse()
        .unwrap_or(poncelet_core::hole_std::Fit::Normal)
}

/// `true` when a simple, counterbored or countersunk hole has neither a diameter nor a
/// screw size (document written before R-1201) to take it from.
pub(crate) fn hole_missing_diameter(params: &Json) -> bool {
    text_of(params, "diameter").trim().is_empty()
        && poncelet_core::hole_std::screw_holes(&text_of(params, "size")).is_none()
}

/// Values a screw size gives to the empty fields (document written before R-1201:
/// `size` without `diameter`), shown under the fields (« From M6: Ø 6.6 mm »).
fn hole_size_hint(ui: &mut Ui, params: &Json, kind: &str) {
    let size = text_of(params, "size");
    let Some(t) = poncelet_core::hole_std::screw_holes(&size) else {
        return;
    };
    let mm = |v: f64| gustave_widgets::numfmt::mm(v, 2);
    let empty = |k: &str| text_of(params, k).trim().is_empty();
    let mut parts = Vec::new();
    if empty("diameter") {
        parts.push(format!("Ø {}", mm(t.clearance(suggestion_fit(params)))));
    }
    if kind == "counterbore" {
        if empty("cbore_diameter") {
            parts.push(format!(
                "{} {}",
                Msg::FieldCboreDiameter.text(),
                mm(t.cbore_diameter)
            ));
        }
        if empty("cbore_depth") {
            parts.push(format!(
                "{} {}",
                Msg::FieldCboreDepth.text(),
                mm(t.cbore_depth)
            ));
        }
    }
    if kind == "countersink"
        && empty("csink_diameter")
        && let Some(c) = t.csink_diameter
    {
        parts.push(format!("{} {}", Msg::FieldCsinkDiameter.text(), mm(c)));
    }
    if !parts.is_empty() {
        controls::muted(ui, Msg::HoleFromSize.fmt(&[&size, &parts.join(" · ")]));
    }
}

/// Fills the free fields of a hole of type `kind` from the screw `t` and the fit
/// (suggestion of R-1201) and drops the screw size, which nothing needs any more.
/// Returns the screw name when the tables give it no countersink (field left as is).
pub(crate) fn fill_hole_from_screw(
    params: &mut Json,
    kind: &str,
    t: &poncelet_core::hole_std::ScrewHoles,
    fit: poncelet_core::hole_std::Fit,
) -> Option<String> {
    let mm = |v: f64| json!(format!("{} mm", fmt_mm(v)));
    let mut missing = None;
    set(params, "diameter", mm(t.clearance(fit)));
    if kind == "counterbore" {
        set(params, "cbore_diameter", mm(t.cbore_diameter));
        set(params, "cbore_depth", mm(t.cbore_depth));
    }
    if kind == "countersink" {
        match t.csink_diameter {
            Some(c) => set(params, "csink_diameter", mm(c)),
            None => missing = Some(t.name.to_string()),
        }
    }
    remove(params, "size");
    missing
}

/// Optional suggestion (R-1201): a screw size and its fit fill the diameter (ISO 273),
/// the counterbore and the countersink of the tables; the fields stay free and the
/// screw size is not kept (nothing else depends on it).
fn hole_suggestion(ui: &mut Ui, params: &mut Json, kind: &str) -> bool {
    let mut changed = false;
    field_label(ui, Msg::HoleSuggestion.text());
    let fit = suggestion_fit(params);
    let fits = [
        (poncelet_core::hole_std::Fit::Close, "close", Msg::FitClose),
        (
            poncelet_core::hole_std::Fit::Normal,
            "normal",
            Msg::FitNormal,
        ),
        (poncelet_core::hole_std::Fit::Loose, "loose", Msg::FitLoose),
    ];
    let mut picked = None;
    let mut new_fit = None;
    ui.horizontal(|ui| {
        controls::dropdown(ui, "hole-suggest", Msg::HoleSuggestionPick.text(), |ui| {
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    for name in HOLE_SIZES {
                        let Some(t) = poncelet_core::hole_std::screw_holes(name) else {
                            continue;
                        };
                        let label = format!(
                            "{name} · Ø {}",
                            gustave_widgets::numfmt::mm(t.clearance(fit), 2)
                        );
                        if controls::choice_item(ui, false, &label) {
                            picked = Some(*t);
                        }
                    }
                });
        })
        .on_hover_text(Msg::HoleSuggestionHint.text());
        let shown = fits
            .iter()
            .find(|f| f.0 == fit)
            .map_or(Msg::FitNormal.text(), |f| f.2.text());
        controls::dropdown(ui, "hole-suggest-fit", shown, |ui| {
            for (f, id, label) in &fits {
                if controls::choice_item(ui, *f == fit, label.text()) {
                    new_fit = Some(*id);
                }
            }
        });
    });
    if let Some(id) = new_fit {
        // Ajustement de la suggestion : retenu le temps du dialogue (`fit` est ignoré
        // par le cœur dès qu'un diamètre est saisi).
        set(params, "fit", json!(id));
        changed = true;
    }
    if let Some(t) = picked {
        if let Some(name) = fill_hole_from_screw(params, kind, &t, fit) {
            let warn = gustave_widgets::style::theme(ui.ctx()).palette.warning;
            controls::colored(ui, Msg::HoleNoCsink.fmt(&[&name]), warn);
        }
        changed = true;
    }
    changed
}

// ------------------------------------------------------------------ threads

/// Label of a thread family in the current language.
pub fn family_label(f: Family) -> &'static str {
    match f {
        Family::MetricCoarse => Msg::FamilyMetricCoarse,
        Family::MetricFine => Msg::FamilyMetricFine,
        Family::Unc => Msg::FamilyUnc,
        Family::Unf => Msg::FamilyUnf,
        Family::Unef => Msg::FamilyUnef,
        Family::G => Msg::FamilyG,
        Family::R => Msg::FamilyR,
        Family::Rc => Msg::FamilyRc,
        Family::Rp => Msg::FamilyRp,
        Family::Npt => Msg::FamilyNpt,
        Family::Custom => Msg::FamilyCustom,
    }
    .text()
}

/// Rows of every thread family (`design.thread.sizes`), read once.
pub fn thread_sizes() -> &'static [poncelet_core::SizesResult] {
    static SIZES: OnceLock<Vec<poncelet_core::SizesResult>> = OnceLock::new();
    SIZES.get_or_init(|| poncelet_core::thread_sizes(None).unwrap_or_default())
}

/// Family of a designation (`M10x1.5-6g` → metric coarse), if it parses.
pub fn family_of_designation(text: &str) -> Option<Family> {
    if text.trim().is_empty() {
        return None;
    }
    poncelet_core::threads::parse_designation(text)
        .ok()
        .map(|d| d.spec.family)
}

/// Table row of a designation (`M10x1.5-6g` → `M10x1.5`).
fn row_of_designation(text: &str) -> Option<String> {
    poncelet_core::threads::parse_designation(text)
        .ok()
        .map(|d| d.spec.row_name())
}

/// `true` when the row `row` suits the measured face: its accepted diameters contain
/// the measured one (zones of the core), or — taper family on a cylinder, whose cone
/// will be cut (`create_taper`) — its diameter is close.
pub fn row_fits(row: &str, face: &ThreadFace) -> bool {
    let Some(spec) = poncelet_core::threads::find_size(row) else {
        return false;
    };
    let f = spec.family;
    if !f.allows(face.internal) {
        return false;
    }
    let d = face.diameter_mm;
    if f.tapered() && !face.tapered() {
        let near = (spec.major_mm - d)
            .abs()
            .min((spec.minor_diameter_mm() - d).abs());
        return near <= 0.05 * d + 0.5;
    }
    if f.tapered() != face.tapered() {
        return false;
    }
    let tol = 0.02_f64.max(0.002 * d);
    poncelet_core::threads::check::diameter_fits(
        spec,
        face.internal,
        f.default_class(face.internal),
        d,
        tol,
    )
}

/// Family list and designation list of a thread (`design.thread`) or of a tapped hole
/// (`design.hole`, `key` = `size`). `internal` restricts the families (holes: internal),
/// `face` filters the rows by the measured diameter.
pub fn family_and_size(
    ui: &mut Ui,
    params: &mut Json,
    id: &str,
    key: &str,
    internal: Option<bool>,
    face: Option<&ThreadFace>,
) -> bool {
    family_and_size_with(ui, params, id, key, internal, face, false)
}

/// [`family_and_size`]; with `thread` (thread dialog) the families end with « Custom »
/// (`standard = "custom"`, dimensions in the « Dimensions » section) and, when the face
/// is brought to size (`sizing`), every size of the family is listed.
fn family_and_size_with(
    ui: &mut Ui,
    params: &mut Json,
    id: &str,
    key: &str,
    internal: Option<bool>,
    face: Option<&ThreadFace>,
    thread: bool,
) -> bool {
    let sizes = thread_sizes();
    let custom = thread && is_custom_thread(params);
    let all_rows = thread && params.get("sizing").and_then(Json::as_bool) == Some(true);
    let mut families: Vec<Family> = FAMILIES
        .iter()
        .copied()
        .filter(|f| internal.is_none_or(|i| f.allows(i)))
        .collect();
    // Taraudage gaz (E-60) : Rp, cylindrique, est le défaut du cœur ; Rc au choix après.
    if internal == Some(true)
        && let (Some(rc), Some(rp)) = (
            families.iter().position(|f| *f == Family::Rc),
            families.iter().position(|f| *f == Family::Rp),
        )
        && rp > rc
    {
        families.swap(rc, rp);
    }
    let rows_of = |f: Family| -> Vec<&poncelet_core::SizeRow> {
        sizes
            .iter()
            .find(|s| s.family == f.id())
            .map(|s| s.rows.iter().collect())
            .unwrap_or_default()
    };
    let fitting = |f: Family| -> Vec<&poncelet_core::SizeRow> {
        let rows = rows_of(f);
        match face {
            Some(_) if all_rows => rows,
            Some(face) => rows
                .into_iter()
                .filter(|r| row_fits(&r.row, face))
                .collect(),
            None => rows,
        }
    };
    if thread {
        families.push(Family::Custom);
    }
    let current = text_of(params, key);
    let family = (if custom { Some(Family::Custom) } else { None })
        .or_else(|| family_of_designation(&current))
        .filter(|f| families.contains(f))
        .or_else(|| {
            // Première famille qui a une taille adaptée à la face.
            families
                .iter()
                .copied()
                .find(|f| face.is_some() && !fitting(*f).is_empty())
        })
        .or_else(|| families.first().copied());
    let Some(family) = family else {
        return false;
    };
    let mut changed = false;
    field_label(ui, Msg::FieldFamily.text());
    let mut chosen = None;
    controls::dropdown(ui, &format!("{id}-family"), family_label(family), |ui| {
        for f in &families {
            if controls::choice_item(ui, *f == family, family_label(*f)) {
                chosen = Some(*f);
            }
        }
    });
    let family = match chosen.filter(|f| *f != family) {
        Some(Family::Custom) => {
            switch_to_custom(params, key, internal, face);
            return true;
        }
        Some(f) => {
            if custom {
                for k in CUSTOM_KEYS {
                    remove(params, k);
                }
            }
            // Nouvelle famille : sa première taille adaptée (ou sa première taille).
            let first = fitting(f)
                .first()
                .map(|r| r.row.clone())
                .or_else(|| rows_of(f).first().map(|r| r.row.clone()));
            if let Some(r) = first {
                set(params, key, json!(r));
                changed = true;
            }
            f
        }
        None => family,
    };
    if custom {
        return changed;
    }
    let mut rows = fitting(family);
    let none_fit = face.is_some() && rows.is_empty();
    if none_fit {
        rows = rows_of(family);
    }
    let current = text_of(params, key);
    let current_row = row_of_designation(&current);
    field_label(ui, Msg::FieldDesignation.text());
    let shown = if current.is_empty() {
        Msg::PickNone.text().to_string()
    } else {
        current.clone()
    };
    let mut picked = None;
    controls::dropdown(ui, &format!("{id}-size"), &shown, |ui| {
        egui::ScrollArea::vertical()
            .max_height(260.0)
            .show(ui, |ui| {
                for r in &rows {
                    let label = format!("{} · Ø{}", r.row, shown_mm(r.major_mm));
                    if controls::choice_item(ui, current_row.as_deref() == Some(&r.row), &label) {
                        picked = Some(r.row.clone());
                    }
                }
            });
    });
    if let Some(r) = picked
        && current_row.as_deref() != Some(r.as_str())
    {
        set(params, key, json!(r));
        changed = true;
    }
    if none_fit {
        controls::muted(ui, Msg::ThreadNoFit.text());
    }
    // Note d'aide du cœur pour les filetages gaz (`help` de design.thread.sizes, E-60).
    if sizes
        .iter()
        .find(|s| s.family == family.id())
        .is_some_and(|s| s.help.is_some())
    {
        pipe_thread_help(ui);
    }
    changed
}

/// Switches the thread parameters to a custom thread starting from the chosen size
/// (or from the measured diameter): its diameter, pitch, angle and taper become free
/// fields (doc 19 R-1003, R-1204).
pub(crate) fn switch_to_custom(
    params: &mut Json,
    key: &str,
    internal: Option<bool>,
    face: Option<&ThreadFace>,
) {
    let current = text_of(params, key);
    let spec = poncelet_core::threads::parse_designation(&current)
        .ok()
        .map(|d| d.spec.clone());
    let (major, pitch, tpi, angle, taper) = match &spec {
        Some(s) => {
            let major = match s.taper {
                Some(t) if internal == Some(true) => t.gauge_major_mm,
                Some(t) => t.gauge_major_mm - t.gauge_length_mm * t.ratio,
                None => s.major_mm,
            };
            (
                major,
                s.pitch_mm,
                s.tpi,
                s.angle_deg(),
                s.taper
                    .map(|t| poncelet_core::threads::custom::taper_text(t.ratio)),
            )
        }
        None => (face.map_or(10.0, |f| f.diameter_mm), 1.5, None, 60.0, None),
    };
    remove(params, key);
    remove(params, "tolerance_class");
    set(params, "standard", json!("custom"));
    set(
        params,
        "major_diameter",
        json!(format!("{} mm", fmt_mm(major))),
    );
    match tpi {
        Some(n) => set(params, "tpi", json!(n)),
        None => set(params, "pitch", json!(format!("{} mm", fmt_mm(pitch)))),
    }
    set(
        params,
        "flank_angle",
        json!(format!("{} deg", fmt_mm(angle))),
    );
    if let Some(t) = taper {
        set(params, "taper", json!(t));
    }
    if let Some(s) = &spec {
        set(params, "base", json!(s.row_name()));
    }
}

/// Help note of the pipe threads (R, Rp, Rc, G, NPT), translated from
/// `poncelet_core::threads::PIPE_THREAD_HELP`.
fn pipe_thread_help(ui: &mut Ui) {
    ui.add_space(4.0);
    controls::card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            let c = gustave_widgets::style::theme(ui.ctx())
                .palette
                .info
                .to_egui();
            gustave_widgets::Icon::Info.show(ui, 14.0, c);
            // Une phrase visible, le détail en infobulle (R-409).
            controls::muted(ui, Msg::PipeThreadHelpShort.text())
                .on_hover_text(Msg::PipeThreadHelp.text());
        });
    });
}

pub(crate) fn fmt_mm(v: f64) -> String {
    let t = format!("{v:.3}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Millimetres shown to the user, in the interface language (`12,5`, R-1126);
/// [`fmt_mm`] writes the sources stored in the document.
fn shown_mm(v: f64) -> String {
    gustave_widgets::numfmt::number(v, 3)
}

/// Signed millimetres: `+1`, `−0.2`.
fn signed_mm(v: f64) -> String {
    if v.abs() < 5e-4 {
        "0".into()
    } else if v > 0.0 {
        format!("+{}", shown_mm(v))
    } else {
        format!("−{}", shown_mm(-v))
    }
}

/// Properties of a custom thread (`standard = "custom"`), removed when the dialog goes
/// back to a standard size.
const CUSTOM_KEYS: &[&str] = &[
    "standard",
    "major_diameter",
    "pitch",
    "tpi",
    "flank_angle",
    "taper",
    "depth",
    "base",
    "custom_name",
    "major_min",
    "major_max",
    "pitch_min",
    "pitch_max",
    "minor_min",
    "minor_max",
];

/// `true` when the parameters describe a custom thread.
pub fn is_custom_thread(params: &Json) -> bool {
    Family::parse(&text_of(params, "standard")) == Some(Family::Custom)
}

/// Value of an expression field in base units (mm, rad), evaluated in the document.
fn base_value(doc: &Document, params: &Json, key: &str) -> Option<(f64, bool)> {
    match params.get(key)? {
        Json::Number(n) => n.as_f64().map(|x| (x, false)),
        Json::String(t) if !t.trim().is_empty() => {
            let t = t.trim().strip_prefix('=').unwrap_or(t.trim());
            if let Some(x) = gustave_units::parse_number(t) {
                return Some((x, false));
            }
            let q = EvalContext::evaluate_in(doc, t).ok()?;
            Some((
                q.base_value(),
                q.dimension() == gustave_units::Dimension::ANGLE,
            ))
        }
        _ => None,
    }
}

/// Thread row described by the dialog: the designation (an `R` designation in a hole
/// reads as Rp / Rc, as in the core), or the custom properties.
pub fn dialog_spec(
    doc: &Document,
    params: &Json,
    internal: bool,
) -> Option<poncelet_core::threads::ThreadSpec> {
    if is_custom_thread(params) {
        return lot_h2::custom_spec_of(doc, params, "depth");
    }
    let text = text_of(params, "designation");
    if text.trim().is_empty() {
        return None;
    }
    let d = if internal {
        poncelet_core::threads::internal_designation(&text).ok()?.0
    } else {
        poncelet_core::threads::parse_designation(&text).ok()?
    };
    Some(d.spec.clone())
}

/// Sets a standard designation (leaving the custom properties) and the sizing option.
fn set_designation(params: &mut Json, row: &str, sizing: bool) {
    for k in CUSTOM_KEYS {
        remove(params, k);
    }
    remove(params, "tolerance_class");
    set(params, "designation", json!(row));
    set(params, "sizing", json!(sizing));
}

/// Label of a suggestion in the list: the size, the diameter it is compared with (for a
/// hole, its convention: tap drill or nominal, revue doc 19, lot H2, R-1556) and the
/// deviation.
pub(crate) fn suggestion_label(c: &poncelet_core::threads::suggest::ThreadSuggestion) -> String {
    use poncelet_core::threads::suggest::SuggestReference as R;
    let dev = signed_mm(c.deviation_mm);
    let d = gustave_widgets::numfmt::mm(c.reference_diameter_mm, 3);
    let reference = match c.reference {
        R::TapDrill => Msg::SuggestRefTapDrill,
        R::Nominal => Msg::SuggestRefNominal,
        R::Major => Msg::SuggestRefMajor,
        R::Gauge => Msg::SuggestRefGauge,
    }
    .fmt(&[&d]);
    if c.fits {
        Msg::ThreadSuggestFits.fmt(&[&c.designation, &dev, &reference])
    } else if c.sizing.is_some() {
        Msg::ThreadSuggestSizing.fmt(&[&c.designation, &dev, &reference])
    } else {
        Msg::ThreadSuggestOff.fmt(&[&c.designation, &dev, &reference])
    }
}

/// Automatic choice of the thread (doc 19 R-1001): at the opening and when the face
/// changes, the best candidate of `design.thread.suggest` fills the designation (and the
/// sizing option); when the designation changes, the sizing option follows the need.
/// Then the ranked list, to pick another candidate. Never a lock: every field stays
/// editable.
fn thread_suggestions(
    ui: &mut Ui,
    doc: &Document,
    params: &mut Json,
    editing: Option<&str>,
    face: Option<&ThreadFace>,
) -> bool {
    let Some(f) = face else {
        return false;
    };
    let preferred = family_of_designation(&text_of(params, "designation"));
    let list = poncelet_core::threads::suggest::suggest(
        f.diameter_mm,
        f.internal,
        f.taper,
        preferred,
        poncelet_core::face_tolerance(f.diameter_mm),
    );
    let snapshot = |p: &Json| {
        (
            text_of(p, "face"),
            text_of(p, "designation"),
            text_of(p, "standard"),
        )
    };
    let id = egui::Id::unique(("poncelet.thread-auto", editing.unwrap_or("")));
    let prev: Option<(String, String, String)> = ui.ctx().data(|d| d.get_temp(id));
    let now = snapshot(params);
    let custom = is_custom_thread(params);
    let empty = now.1.trim().is_empty() && !custom;
    let face_changed = prev.as_ref().is_some_and(|p| p.0 != now.0);
    let mut changed = false;
    if (empty || face_changed) && !custom {
        if let Some(best) = list.first() {
            set_designation(params, &best.designation, best.sizing.is_some());
            changed = true;
        }
    } else if !custom && prev.as_ref().is_some_and(|p| p.1 != now.1) {
        // Nouvelle désignation : la mise aux cotes suit le besoin (cochée si la face ne
        // convient pas, décochée sinon).
        if let Some(spec) = dialog_spec(doc, params, f.internal) {
            let need = poncelet_core::threads::suggest::sizing_for(
                &spec,
                f.internal,
                f.diameter_mm,
                poncelet_core::face_tolerance(f.diameter_mm),
            )
            .is_some();
            if params.get("sizing").and_then(Json::as_bool) != Some(need) {
                set(params, "sizing", json!(need));
                changed = true;
            }
        }
    }
    let after = snapshot(params);
    ui.ctx().data_mut(|d| d.insert_temp(id, after));
    field_label(ui, Msg::FieldThreadSuggest.text());
    if list.is_empty() {
        controls::muted(ui, Msg::ThreadSuggestNone.text());
        return changed;
    }
    let current = row_of_designation(&text_of(params, "designation"));
    let shown = list
        .iter()
        .find(|c| current.as_deref() == Some(c.designation.as_str()))
        .unwrap_or(&list[0]);
    let mut picked = None;
    controls::dropdown(ui, "thread-suggest", &suggestion_label(shown), |ui| {
        for c in &list {
            let selected = current.as_deref() == Some(c.designation.as_str());
            if controls::choice_item(ui, selected, &suggestion_label(c)) {
                picked = Some(c.clone());
            }
        }
    });
    if let Some(c) = picked {
        set_designation(params, &c.designation, c.sizing.is_some());
        ui.ctx().data_mut(|d| d.insert_temp(id, snapshot(params)));
        changed = true;
    }
    changed
}

/// A metric row equal to a custom thread (60°, parallel, default depth, pitch in mm):
/// its designation (`Ø10 × 1.25` → `M10x1.25`).
pub(crate) fn matching_standard(doc: &Document, params: &Json) -> Option<String> {
    let set_and_not_null = |k: &str| params.get(k).is_some_and(|v| !v.is_null());
    if set_and_not_null("taper") || set_and_not_null("depth") || set_and_not_null("tpi") {
        return None;
    }
    if let Some((a, is_angle)) = base_value(doc, params, "flank_angle") {
        let deg = if is_angle { a.to_degrees() } else { a };
        if (deg - 60.0).abs() > 1e-9 {
            return None;
        }
    }
    let d = base_value(doc, params, "major_diameter")?.0;
    let p = base_value(doc, params, "pitch")?.0;
    poncelet_core::threads::lookup(Family::MetricCoarse, &format!("M{d}"), Some(p), None)
        .ok()
        .map(|s| s.row_name())
}

/// « Dimensions » section (doc 19 R-1003): the values of the chosen size — major
/// diameter (at the start for a taper), pitch or TPI, flank angle, taper, depth.
/// Changing one switches to a custom thread starting from the size; for a custom thread
/// the fields are its properties, and equal metric values offer « Use M10x1.25 ».
fn thread_dimensions(
    ui: &mut Ui,
    doc: &Document,
    params: &mut Json,
    spec: Option<&poncelet_core::threads::ThreadSpec>,
    internal: bool,
) -> bool {
    let op = "design.thread";
    let custom = is_custom_thread(params);
    if !custom && spec.is_none() {
        return false;
    }
    // Pas en mm ou filets par pouce (« 20 tpi »), conicité en français (revue doc 19,
    // lot H2, R-1560).
    form_layout::fold(
        ui,
        ("thread-dims", op),
        Msg::SectionThreadDimensions.text(),
        custom,
        |ui| {
            // Valeurs affichées : les propriétés (personnalisé) ou celles de la taille.
            let mut dims = if custom {
                params.clone()
            } else {
                let s = spec.expect("spec");
                let mut d = json!({});
                let major = match s.taper {
                    Some(t) if internal => t.gauge_major_mm,
                    Some(t) => t.gauge_major_mm - t.gauge_length_mm * t.ratio,
                    None => s.major_mm,
                };
                d["major_diameter"] = json!(format!("{} mm", fmt_mm(major)));
                match s.tpi {
                    Some(n) if n.fract() == 0.0 => d["tpi"] = json!(n as i64),
                    Some(n) => d["tpi"] = json!(n),
                    None => d["pitch"] = json!(format!("{} mm", fmt_mm(s.pitch_mm))),
                }
                d["flank_angle"] = json!(format!("{} deg", fmt_mm(s.angle_deg())));
                if let Some(t) = s.taper {
                    d["taper"] = json!(poncelet_core::threads::custom::taper_text(t.ratio));
                }
                d
            };
            let mut c = false;
            c |= expr(
                ui,
                doc,
                op,
                "major_diameter",
                Msg::FieldMajorDiameter,
                &mut dims,
            );
            c |= lot_h2::pitch_or_tpi(ui, doc, op, &mut dims);
            c |= expr(ui, doc, op, "flank_angle", Msg::FieldFlankAngle, &mut dims);
            c |= lot_h2::taper_field(ui, &mut dims);
            c |= expr(ui, doc, op, "depth", Msg::FieldProfileDepth, &mut dims);
            if text_of(&dims, "depth").trim().is_empty()
                && let Some(s) = spec
            {
                controls::muted(
                    ui,
                    format!(
                        "= {}",
                        gustave_widgets::numfmt::mm(0.5 * s.major_to_minor(), 3)
                    ),
                );
            }
            if custom {
                controls::muted(ui, Msg::ThreadCustomNote.text());
                // Valeurs d'une taille métrique : retour proposé (pas de bascule pendant
                // la frappe, « 1 » de « 1.25 » serait déjà M10x1).
                if !c
                    && let Some(row) = matching_standard(doc, params)
                    && Button::new(&Msg::ThreadUse.fmt(&[&row]))
                        .ghost()
                        .height(22.0)
                        .show(ui)
                        .clicked()
                {
                    let sizing = params
                        .get("sizing")
                        .and_then(Json::as_bool)
                        .unwrap_or(false);
                    set_designation(params, &row, sizing);
                    return true;
                }
            } else {
                controls::muted(ui, Msg::ThreadDimensionsHint.text());
            }
            if !c {
                return false;
            }
            // Bascule en personnalisé, à partir de la taille choisie.
            if !custom {
                let base = spec.map(|s| s.row_name()).unwrap_or_default();
                remove(params, "designation");
                remove(params, "tolerance_class");
                set(params, "standard", json!("custom"));
                set(params, "base", json!(base));
            }
            for k in [
                "major_diameter",
                "pitch",
                "tpi",
                "flank_angle",
                "taper",
                "depth",
            ] {
                match dims.get(k) {
                    Some(v) if !v.is_null() => set(params, k, v.clone()),
                    _ => remove(params, k),
                }
            }
            true
        },
    )
    .unwrap_or(false)
}

/// « Bring the face to size » option (doc 19 R-1002) and its summary: diameters before
/// and after, what is done, analytic volume.
fn sizing_option(
    ui: &mut Ui,
    params: &mut Json,
    spec: Option<&poncelet_core::threads::ThreadSpec>,
    face: Option<&ThreadFace>,
) -> bool {
    let (Some(f), Some(spec)) = (face, spec) else {
        return false;
    };
    let changed = checkbox(ui, Msg::FieldSizing, params, "sizing", false);
    if !params
        .get("sizing")
        .and_then(Json::as_bool)
        .unwrap_or(false)
    {
        return changed;
    }
    if spec.taper.is_some() {
        controls::muted(ui, Msg::ThreadSizingTaper.text());
        return changed;
    }
    let tol = poncelet_core::face_tolerance(f.diameter_mm);
    let Some(z) = poncelet_core::threads::suggest::sizing_for(spec, f.internal, f.diameter_mm, tol)
    else {
        controls::muted(ui, Msg::ThreadSizingFits.text());
        return changed;
    };
    use poncelet_core::threads::suggest::SizingAction;
    let offset = match params.get("start_offset") {
        Some(Json::Number(n)) => n.as_f64().unwrap_or(0.0),
        _ => 0.0,
    };
    let length = match (
        params.get("extent").and_then(Json::as_str),
        params.get("length"),
    ) {
        (Some("length"), Some(Json::Number(n))) => n.as_f64().unwrap_or(f.length_mm),
        _ => (f.length_mm - offset).max(0.0),
    };
    let span = if z.action.removes() {
        length + offset
    } else {
        length
    };
    let cm3 = std::f64::consts::FRAC_PI_4
        * (z.to_diameter_mm.powi(2) - z.from_diameter_mm.powi(2)).abs()
        * span
        / 1000.0;
    let (what, sign) = match z.action {
        SizingAction::Remove => (Msg::SizingRemove, "−"),
        SizingAction::Add => (Msg::SizingAdd, "+"),
        SizingAction::Bore => (Msg::SizingBore, "−"),
        SizingAction::Fill => (Msg::SizingFill, "+"),
    };
    let color = if z.action.removes() {
        gustave_widgets::style::theme(ui.ctx()).palette.warning
    } else {
        gustave_widgets::style::theme(ui.ctx()).palette.info
    };
    controls::colored(
        ui,
        Msg::ThreadSizingSummary.fmt(&[
            &shown_mm(z.from_diameter_mm),
            &shown_mm(z.to_diameter_mm),
            &what.text(),
            &format!("{sign}{}", gustave_widgets::numfmt::fixed(cm3, 2)),
        ]),
        color,
    );
    changed
}

fn thread_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let op = "design.thread";
    lot_h2::reset_on_open(ui, cx.editing);
    let mut changed = lot_e::selection(ui, params, cx);
    // Un filetage personnalisé n'a pas de classe de tolérance normalisée : une classe
    // restée de la taille précédente (écrite par sa liste) serait refusée par le cœur.
    if params.get("standard").and_then(Json::as_str) == Some("custom")
        && params.get("tolerance_class").is_some_and(|c| !c.is_null())
    {
        remove(params, "tolerance_class");
        changed = true;
    }
    let face = match &cx.thread_face {
        Some(Ok(f)) => {
            let mut what = if f.internal {
                Msg::ThreadInternal.text().to_string()
            } else {
                Msg::ThreadExternal.text().to_string()
            };
            if f.tapered() {
                what = format!(
                    "{what}, {}",
                    Msg::ThreadTapered.fmt(&[&gustave_widgets::numfmt::fixed(1.0 / f.taper, 1)])
                );
            }
            controls::muted(
                ui,
                Msg::ThreadFaceMeasure.fmt(&[&shown_mm(f.diameter_mm), &what]),
            );
            Some(*f)
        }
        Some(Err(e)) => {
            // Raison en clair, face nommée (revue doc 19, lot H2, R-1554).
            let name =
                single_listed_name(params, "face").unwrap_or_else(|| text_of(params, "face"));
            controls::colored(
                ui,
                lot_h2::face_refused_line(&name, e),
                gustave_widgets::style::theme(ui.ctx()).palette.warning,
            );
            None
        }
        None => None,
    };
    // Points seuls : un taraudage (R-1202).
    let kind = face
        .map(|f| f.internal)
        .or_else(|| lot_e::points_only(params).then_some(true));
    changed |= lot_e::mode_switch(ui, params, kind, face.as_ref());
    // Tailles normalisées proposées : sans objet en personnalisé (R-1560).
    if !is_custom_thread(params) {
        changed |= thread_suggestions(ui, doc, params, cx.editing, face.as_ref());
    }
    changed |= family_and_size_with(
        ui,
        params,
        "thread",
        "designation",
        kind,
        face.as_ref(),
        true,
    );
    let internal = kind.unwrap_or(false);
    let spec = dialog_spec(doc, params, internal);
    changed |= thread_dimensions(ui, doc, params, spec.as_ref(), internal);
    changed |= lot_e::custom_extras(ui, doc, params);
    let spec = dialog_spec(doc, params, internal);
    changed |= sizing_option(ui, params, spec.as_ref(), face.as_ref());
    changed |= lot_e::per_face_sizes(ui, params, cx, face.as_ref());
    changed |= lot_e::points_section(ui, doc, params, spec.as_ref());
    lot_h2::through_note(ui, cx.through_holes);
    let family = family_of_designation(&text_of(params, "designation"));
    if let Some(f) = family {
        let classes: Vec<&str> = f
            .classes(internal)
            .iter()
            .copied()
            .filter(|c| !c.is_empty())
            .collect();
        if !classes.is_empty() {
            let opts: Vec<(&str, &str)> = classes.iter().map(|c| (*c, *c)).collect();
            changed |= combo(
                ui,
                "thread-class",
                Msg::FieldClass,
                params,
                "tolerance_class",
                &opts,
                f.default_class(internal),
            );
        }
    }
    let hands = [
        ("right", Msg::HandRight.text()),
        ("left", Msg::HandLeft.text()),
    ];
    changed |= combo(
        ui,
        "thread-hand",
        Msg::FieldHand,
        params,
        "hand",
        &hands,
        "right",
    );
    // Nombre d'entrées : entier, rangé sous « Options » (revue doc 19, R-407).
    let tapered = family.is_some_and(Family::tapered);
    let mut extents = vec![
        ("full", Msg::ThreadExtentFull.text()),
        ("length", Msg::ThreadExtentLength.text()),
        ("up_to", Msg::ThreadExtentUpTo.text()),
    ];
    if tapered {
        extents.push(("taper_useful", Msg::ThreadExtentTaperUseful.text()));
    }
    changed |= combo(
        ui,
        "thread-extent",
        Msg::FieldExtent,
        params,
        "extent",
        &extents,
        "full",
    );
    match params
        .get("extent")
        .and_then(Json::as_str)
        .unwrap_or("full")
    {
        "length" => changed |= expr(ui, doc, op, "length", Msg::FieldLength, params),
        "up_to" => {
            changed |= element_picker(
                ui,
                cx,
                Msg::FieldUpTo,
                params,
                "up_to_face",
                PickedKind::Face,
            )
        }
        _ => {}
    }
    changed |= expr(ui, doc, op, "start_offset", Msg::FieldStartOffset, params);
    changed |= expr(ui, doc, op, "runout", Msg::FieldRunout, params);
    let reprs = [
        ("cosmetic", Msg::ReprCosmetic.text()),
        ("modeled", Msg::ReprModeled.text()),
    ];
    changed |= combo(
        ui,
        "thread-repr",
        Msg::FieldRepresentation,
        params,
        "representation",
        &reprs,
        "cosmetic",
    );
    if text_of(params, "representation") == "modeled" {
        changed |= expr(ui, doc, op, "chamfer", Msg::FieldChamfer, params);
        let profiles = [
            ("basic", Msg::ProfileBasic.text()),
            ("mean", Msg::ProfileMean.text()),
            ("print", Msg::ProfilePrint.text()),
        ];
        changed |= combo(
            ui,
            "thread-profile",
            Msg::FieldThreadProfile,
            params,
            "profile",
            &profiles,
            "basic",
        );
        if text_of(params, "profile") == "print" {
            changed |= expr(ui, doc, op, "clearance", Msg::FieldClearance, params);
        }
    }
    if spec.as_ref().is_some_and(|s| s.taper.is_some()) && !face.is_some_and(|f| f.tapered()) {
        changed |= checkbox(ui, Msg::FieldCreateTaper, params, "create_taper", false);
    }
    changed |= checkbox(ui, Msg::FieldReverse, params, "reverse", false);
    changed |= lot_e::pairing_section(
        ui,
        doc,
        params,
        cx.editing,
        kind,
        spec.as_ref(),
        face.as_ref(),
    );
    changed
}

fn severity_color(ui: &Ui, s: Severity) -> gustave_design_tokens::Rgba {
    let p = gustave_widgets::style::theme(ui.ctx()).palette;
    match s {
        Severity::Error => p.danger,
        Severity::Warning => p.warning,
        Severity::Info => p.text_muted,
    }
}

/// Recorded threads of the part with their findings (`thread_check`), as listed by
/// `design.check` / `design.thread.check`.
fn thread_list(ui: &mut Ui, doc: &Document) -> Vec<poncelet_core::ThreadCheckEntry> {
    let entries = poncelet_core::thread_checks(doc, &[]).unwrap_or_default();
    controls::section_header(ui, Msg::ChecksThreads.text());
    if entries.is_empty() {
        controls::muted(ui, Msg::ChecksNoThread.text());
    }
    for e in &entries {
        let kind = match e.kind.as_str() {
            "internal" => Msg::ThreadInternal.text(),
            "external" => Msg::ThreadExternal.text(),
            _ => "",
        };
        let title = if e.designation.is_empty() {
            e.feature.clone()
        } else {
            format!("{} — {} ({kind})", e.feature, e.designation)
        };
        controls::label(ui, title);
        if e.issues.is_empty() {
            controls::muted(ui, format!("  {}", Msg::ThreadNoIssue.text()));
        }
        for i in &e.issues {
            let c = severity_color(ui, i.severity);
            controls::colored(ui, format!("  • {}", crate::thread_texts::issue_text(i)), c);
        }
    }
    entries
}

/// Verdict of a pairing, inline.
fn pairing_verdict(ui: &mut Ui, doc: &Document, external: &str, internal: &str) {
    if external.is_empty() || internal.is_empty() {
        return;
    }
    let p = gustave_widgets::style::theme(ui.ctx()).palette;
    match poncelet_core::thread_pairing(doc, external, internal) {
        Ok(v) => {
            let color = match v.verdict {
                PairingVerdict::Ok => p.success,
                PairingVerdict::Warning => p.warning,
                PairingVerdict::Error => p.danger,
            };
            let mut text = crate::thread_texts::pairing_text(&v);
            if v.pressure_tight {
                text = format!("{text} ({})", Msg::PairTight.text());
            }
            controls::colored(ui, text, color);
        }
        Err(e) => {
            // Raison anglaise du cœur seulement en anglais (R-402).
            let text = match gustave_widgets::i18n::lang() {
                gustave_widgets::i18n::Lang::En => e,
                _ => Msg::PairingUnavailable.text().to_string(),
            };
            controls::colored(ui, text, p.danger);
        }
    }
}

/// Feature names offered for a side of a pairing.
fn pair_options(entries: &[poncelet_core::ThreadCheckEntry], kind: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for e in entries.iter().filter(|e| e.kind == kind) {
        if !v.contains(&e.feature) {
            v.push(e.feature.clone());
        }
    }
    v
}

fn pair_combo(ui: &mut Ui, id: &str, label: Msg, options: &[String], value: &mut String) -> bool {
    field_label(ui, label.text());
    let mut changed = false;
    let shown = if value.is_empty() {
        Msg::PickNone.text().to_string()
    } else {
        value.clone()
    };
    controls::dropdown(ui, id, &shown, |ui| {
        for o in options {
            if controls::choice_item(ui, o == value, o) {
                *value = o.clone();
                changed = true;
            }
        }
    });
    // Une désignation peut aussi être saisie (`R 1/2`, `Rc 1/2`…).
    if controls::text_input(ui, value, "R 1/2", f32::INFINITY).changed() {
        changed = true;
    }
    changed
}

fn check_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let names = body_names(doc);
    // Assemblage sans corps propre (R-707) : ni choix de corps, ni filetages de pièce.
    if cx.assembly.is_some() && names.is_empty() {
        assembly_check(ui, cx);
        return false;
    }
    // Valeur vide : « Tous les corps », sans « — choisir — » (R-1129).
    let opts: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), n.as_str())).collect();
    let mut b = json!({"b": text_of(params, "body")});
    let mut changed = false;
    if combo_with(
        ui,
        "check-body",
        Msg::FieldTarget,
        &mut b,
        "b",
        &opts,
        "",
        Msg::ExportAllBodies,
    ) {
        match b["b"].as_str() {
            Some("") | None => remove(params, "body"),
            Some(x) => set(params, "body", json!(x)),
        }
        changed = true;
    }
    // Assemblage (R-707) : liaisons, interférences, fichiers des pièces.
    assembly_check(ui, cx);
    // Sans filetage, ni liste ni appariement (R-1129).
    if poncelet_core::thread_checks(doc, &[]).is_ok_and(|t| t.is_empty()) {
        return changed;
    }
    let entries = thread_list(ui, doc);
    ui.add_space(4.0);
    controls::section_header(ui, Msg::ChecksPairing.text());
    // Appariement donné par les paramètres (script, dialogue rouvert) : repris (R-1552).
    if cx.pair.iter().all(String::is_empty) {
        let given = str_list(params, "pair");
        if let [a, b] = given.as_slice() {
            cx.pair[0] = a.clone();
            cx.pair[1] = b.clone();
        }
    }
    let ext = pair_options(&entries, "external");
    let int = pair_options(&entries, "internal");
    pair_combo(
        ui,
        "check-pair-ext",
        Msg::PairExternal,
        &ext,
        &mut cx.pair[0],
    );
    pair_combo(
        ui,
        "check-pair-int",
        Msg::PairInternal,
        &int,
        &mut cx.pair[1],
    );
    let (a, b) = (cx.pair[0].trim().to_string(), cx.pair[1].trim().to_string());
    pairing_verdict(ui, doc, &a, &b);
    // L'appariement fait partie de la vérification (revue doc 19, lot H2, R-1552) :
    // « Exécuter » le juge avec le reste, plus de second dialogue.
    let pair = if a.is_empty() || b.is_empty() {
        None
    } else {
        Some(json!([a, b]))
    };
    if params.get("pair").filter(|v| !v.is_null()) != pair.as_ref()
        && !(pair.is_none() && params.get("pair").is_some_and(|v| v == &json!([])))
    {
        match pair {
            Some(p) => set(params, "pair", p),
            None => remove(params, "pair"),
        }
        changed = true;
    }
    changed
}

fn pair_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let entries = thread_list(ui, doc);
    ui.add_space(4.0);
    controls::section_header(ui, Msg::ChecksPairing.text());
    let mut pair = str_list(params, "pair");
    pair.resize(2, String::new());
    let ext = pair_options(&entries, "external");
    let int = pair_options(&entries, "internal");
    let mut changed = pair_combo(ui, "pair-ext", Msg::PairExternal, &ext, &mut pair[0]);
    changed |= pair_combo(ui, "pair-int", Msg::PairInternal, &int, &mut pair[1]);
    if changed {
        if pair.iter().all(|p| p.trim().is_empty()) {
            set(params, "pair", json!([]));
        } else {
            set(params, "pair", json!(pair));
        }
    }
    pairing_verdict(ui, doc, pair[0].trim(), pair[1].trim());
    changed
}

/// Kinds of feature a pattern or a mirror can repeat (seeds).
pub(crate) fn is_seed_kind(kind: &str) -> bool {
    matches!(kind, "design.extrude" | "design.revolve" | "design.hole")
}

fn seeds_form(ui: &mut Ui, op: &str, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    // Libellé propre à l'opération (R-319) : on symétrise, on répète.
    let label = if op == "design.mirror" {
        Msg::FieldMirrorSeeds
    } else {
        Msg::FieldSeeds
    };
    field_label(ui, label.text());
    let target = text_of(params, "target");
    let body = poncelet_core::bodies(doc)
        .into_iter()
        .find(|b| target.is_empty() || b.name == target || b.features.contains(&target))
        .or_else(|| poncelet_core::bodies(doc).pop());
    let mut seeds = str_list(params, "seeds");
    let mut changed = false;
    if seeds.is_empty() {
        // Sans fonction cochée, tout le corps est repris : dit clairement (R-319).
        let warning = gustave_widgets::style::theme(ui.ctx()).palette.warning;
        controls::colored(ui, Msg::SeedsWholeBody.text(), warning);
    }
    for f in body.map(|b| b.features).unwrap_or_default() {
        let Some(o) = doc.by_name(&f) else { continue };
        if !is_seed_kind(&o.kind) {
            continue;
        }
        let mut on = seeds.contains(&f);
        if controls::checkbox(ui, &mut on, &f).changed() {
            if on {
                seeds.push(f.clone());
            } else {
                seeds.retain(|s| s != &f);
            }
            changed = true;
        }
    }
    if changed {
        set(params, "seeds", json!(seeds));
    }
    changed
}

fn pattern_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let op = "design.pattern";
    let mut changed = body_combo(ui, "pat-target", doc, params);
    let kinds = [
        ("linear", Msg::PatternLinear.text()),
        ("circular", Msg::PatternCircularKind.text()),
    ];
    if combo(
        ui,
        "pat-kind",
        Msg::FieldPattern,
        params,
        "pattern",
        &kinds,
        "linear",
    ) {
        *cx.active = default_active(op, params).map(String::from);
        changed = true;
    }
    if params.get("pattern").and_then(Json::as_str) == Some("circular") {
        let axes = axis_options(cx, false);
        changed |= ref_combo(
            ui,
            cx,
            "pat-axis",
            Msg::FieldAxis,
            params,
            "axis",
            &axes,
            "Z",
        );
        changed |= expr(ui, doc, op, "count", Msg::FieldCount, params);
        changed |= expr(ui, doc, op, "angle", Msg::FieldAngle, params);
    } else {
        let axes = axis_options(cx, true);
        changed |= ref_combo(
            ui,
            cx,
            "pat-dir",
            Msg::FieldDirection,
            params,
            "direction",
            &axes,
            "X",
        );
        changed |= expr(ui, doc, op, "count", Msg::FieldCount, params);
        changed |= expr(ui, doc, op, "spacing", Msg::FieldSpacing, params);
        controls::section_header(ui, Msg::FieldSecondDirection.text());
        // Pas de ligne vide : « Aucune » dit qu'il n'y a pas de seconde direction (R-319).
        changed |= ref_combo_with(
            ui,
            cx,
            "pat-dir2",
            Msg::FieldDirection,
            params,
            "direction2",
            &axes,
            "",
            Msg::SeedsNoSecondDirection,
        );
        if !text_of(params, "direction2").is_empty() {
            changed |= expr(ui, doc, op, "count2", Msg::FieldCount, params);
            changed |= expr(ui, doc, op, "spacing2", Msg::FieldSpacing, params);
        }
    }
    changed |= seeds_form(ui, op, params, cx);
    changed
}

/// Names of the objects that use `feature` (dependants), for the delete dialog.
pub fn dependants_of(doc: &Document, feature: &str) -> Vec<String> {
    doc.by_name(feature)
        .map(|o| {
            doc.dependants(o.id)
                .into_iter()
                .filter_map(|u| doc.get(u).map(|x| x.name.clone()))
                .collect()
        })
        .unwrap_or_default()
}

fn delete_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let names: Vec<String> = doc
        .objects()
        .filter(|o| o.kind != "core.parameter")
        .map(|o| o.name.clone())
        .collect();
    let opts: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), n.as_str())).collect();
    let mut changed = combo(
        ui,
        "del-feature",
        Msg::FieldFeature,
        params,
        "feature",
        &opts,
        "",
    );
    let f = text_of(params, "feature");
    if !f.is_empty() {
        let deps = dependants_of(doc, &f);
        if deps.is_empty() {
            controls::muted(ui, Msg::DeleteNoDependents.text());
        } else {
            controls::label(ui, Msg::DeleteDependents.fmt(&[&deps.join(", ")]));
        }
    }
    changed |= checkbox(ui, Msg::FieldReconnect, params, "reconnect", true);
    controls::muted(ui, Msg::DeleteReconnectHint.text());
    changed
}

// ------------------------------------------------------------------ assemblies

/// Datums of the part of an occurrence (construction geometry, hole frames and axes,
/// thread axes), from the `datums` output of its component.
fn part_datums(doc: &Document, occurrence: &str) -> Vec<String> {
    use gustave_document::Value;
    let Some(Value::Ref(c)) = doc
        .by_name(occurrence)
        .and_then(|o| o.props.get("component"))
    else {
        return Vec::new();
    };
    match doc.outputs(*c).and_then(|o| o.get("datums")) {
        Some(Value::List(l)) => l
            .iter()
            .filter_map(|v| match v {
                Value::Text(t) => Some(t.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Readable text of a mate side: « plaque1 · Face de fin de Extrude1 » (R-1140); a datum
/// keeps its name.
pub(crate) fn mate_side_text(occurrence: &str, entity: &str) -> String {
    format!("{occurrence} · {}", readable_element(entity))
}

/// One side of a mate: occurrence and face (picked in the 3D view) or datum of the part.
fn mate_side(ui: &mut Ui, cx: &mut FormCx<'_>, label: Msg, params: &mut Json, key: &str) -> bool {
    field_label(ui, label.text());
    let side = params.get(key).cloned().unwrap_or(Json::Null);
    let occ = side["occurrence"].as_str().unwrap_or("").to_string();
    let entity = side["face"]
        .as_str()
        .or_else(|| side["datum"].as_str())
        .unwrap_or("");
    ui.horizontal_wrapped(|ui| {
        if occ.is_empty() {
            controls::muted(ui, Msg::PickNone.text());
        } else {
            // R-1140 : face rédigée lisiblement ; le nom interne reste en infobulle.
            let text = mate_side_text(&occ, entity);
            controls::label(ui, short(&text, 48)).on_hover_text(format!("{occ} · {entity}"));
        }
    });
    let mut changed = false;
    picker_toggle(ui, key, cx.active);
    if !occ.is_empty() {
        let datums = part_datums(cx.doc, &occ);
        if !datums.is_empty() {
            let mut opts: Vec<(&str, &str)> = vec![("", "—")];
            opts.extend(datums.iter().map(|d| (d.as_str(), d.as_str())));
            let mut v = json!({"d": side["datum"].as_str().unwrap_or("")});
            if combo(
                ui,
                &format!("mate-datum-{key}"),
                Msg::FieldDatum,
                &mut v,
                "d",
                &opts,
                "",
            ) {
                let d = v["d"].as_str().unwrap_or("");
                if !d.is_empty() {
                    set(params, key, json!({"occurrence": occ, "datum": d}));
                    changed = true;
                }
            }
        }
    }
    changed
}

fn mate_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    use crate::model::{MATE_KINDS, mate_label};
    let opts: Vec<(&str, &str)> = MATE_KINDS.iter().map(|k| (*k, mate_label(k))).collect();
    let mut changed = combo(
        ui,
        "mate-kind",
        Msg::FieldMateKind,
        params,
        "mate",
        &opts,
        "planar",
    );
    changed |= mate_side(ui, cx, Msg::FieldFirstEntity, params, "first");
    changed |= mate_side(ui, cx, Msg::FieldSecondEntity, params, "second");
    let kind = params
        .get("mate")
        .and_then(Json::as_str)
        .unwrap_or("planar")
        .to_string();
    if matches!(kind.as_str(), "planar" | "revolute") {
        changed |= expr(
            ui,
            cx.doc,
            "design.mate",
            "offset",
            Msg::FieldOffset,
            params,
        );
    }
    if !matches!(kind.as_str(), "ball" | "fixed") {
        changed |= checkbox(ui, Msg::FieldFlip, params, "flip", false);
    }
    controls::muted(ui, Msg::MatePickHint.text());
    changed
}

/// Why a 3D click cannot fill the side `field` (`first` / `second`) of the mate being
/// defined (revue doc 19, R-702): an edge or a construction object instead of a face, a
/// face that belongs to no occurrence, or a face of the occurrence already chosen for
/// the other side. `None`: the click is accepted.
pub fn mate_pick_refusal(field: &str, ev: &PickEvent, params: &Json) -> Option<String> {
    if !matches!(field, "first" | "second") {
        return None;
    }
    let p = &ev.picked;
    if p.kind != PickedKind::Face {
        return Some(Msg::MatePickFaceOnly.text().to_string());
    }
    let Some((occ, _)) = p.body.split_once('/') else {
        return Some(Msg::MatePickNotOccurrence.text().to_string());
    };
    let other = if field == "first" { "second" } else { "first" };
    match params[other]["occurrence"].as_str() {
        Some(o) if o == occ => Some(Msg::MatePickSameOccurrence.fmt(&[&occ])),
        _ => None,
    }
}

/// Part files (`.gustave`, `.gustaveproj`) of a folder that can be inserted, sorted:
/// readable Gustave documents that are not assemblies (revue doc 19, lot H1, R-1505:
/// the list offered `asm.gustave` and a fake `.gustave`, refused afterwards).
pub fn part_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .map(|it| {
            it.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.extension()
                        .is_some_and(|e| e == "gustave" || e == "gustaveproj")
                })
                .filter(|p| is_insertable_part(p))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// `true` for a readable Gustave document that is not an assembly. The answer is kept
/// per file and modification time: the insertion dialog lists the folder at each frame.
pub fn is_insertable_part(path: &std::path::Path) -> bool {
    type Cache =
        std::collections::HashMap<std::path::PathBuf, (Option<std::time::SystemTime>, bool)>;
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Cache>> = std::sync::OnceLock::new();
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let cache = CACHE.get_or_init(Default::default);
    if let Ok(c) = cache.lock()
        && let Some((t, ok)) = c.get(path)
        && *t == modified
    {
        return *ok;
    }
    // Lecture d'en-tête d'abord (rapide), puis le document : un assemblage n'est pas une
    // pièce insérable (sous-assemblages non pris en charge).
    let ok = gustave_shell::host::is_document(path)
        && poncelet_core::assembly::load_part_document(path)
            .is_ok_and(|d| poncelet_core::assembly::occurrences(&d).is_empty());
    if let Ok(mut c) = cache.lock() {
        c.insert(path.to_path_buf(), (modified, ok));
    }
    ok
}

/// Extensions of the part files the insertion dialog offers: Gustave parts and the
/// exchange files inserted as components (revue doc 19, lot H1, R-1506).
const PART_EXTENSIONS: &[&str] = &[
    "gustave",
    "gustaveproj",
    "step",
    "stp",
    "stl",
    "obj",
    "3mf",
    "glb",
    "gltf",
];

/// Files the insertion browser accepts: a Gustave document or an exchange file.
fn insertable_file(path: &std::path::Path) -> bool {
    gustave_shell::host::is_document(path) || poncelet_core::assembly::is_exchange_file(path)
}

fn insert_browse_id() -> egui::Id {
    egui::Id::unique("poncelet.insert.browse")
}

/// Folder the insertion dialog lists and browses (revue doc 19, R-1136): the folder of
/// the typed file when it exists, else the folder last browsed, else `dir` (the
/// document's folder).
pub fn insert_folder(
    typed: &str,
    last: Option<&std::path::Path>,
    dir: Option<&std::path::Path>,
) -> Option<std::path::PathBuf> {
    let typed = std::path::Path::new(typed.trim());
    typed
        .parent()
        .filter(|d| !d.as_os_str().is_empty() && d.is_dir())
        .or(last.filter(|d| d.is_dir()))
        .or(dir)
        .map(std::path::Path::to_path_buf)
}

fn insert_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let mut changed = false;
    // R-1136 : la première occurrence est fixée par défaut (comme SolidWorks, Onshape) ;
    // la valeur est écrite pour que la case montre ce qui sera fait.
    let first = poncelet_core::assembly::occurrences(cx.doc).is_empty();
    if params.get("fixed").is_none_or(Json::is_null) {
        set(params, "fixed", json!(first));
        changed = true;
    }
    field_label(ui, Msg::FieldPartPath.text());
    let mut t = text_of(params, "path");
    let last: Option<std::path::PathBuf> = ui
        .ctx()
        .data(|d| d.get_temp::<std::path::PathBuf>(insert_browse_id().with("last")));
    let folder = insert_folder(&t, last.as_deref(), cx.dir);
    // Chemin et « Parcourir… » (sélecteur de fichiers du lot 6), comme l'export.
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 110.0).max(120.0);
        if controls::text_input(ui, &mut t, "piece.gustave", w).changed() {
            set(params, "path", json!(t.trim()));
            changed = true;
        }
        if Button::new(Msg::Browse.text()).show(ui).clicked() {
            let dir = folder
                .clone()
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
            let label = Msg::FileOfType.fmt(&[&PART_EXTENSIONS.join(", ")]);
            let fd = gustave_shell::file_dialog::FileDialog::open(
                Msg::ToolInsertPart.text(),
                dir,
                PART_EXTENSIONS,
                &label,
            )
            .with_check(insertable_file);
            ui.ctx().data_mut(|d| d.insert_temp(insert_browse_id(), fd));
        }
    });
    if let Some(mut fd) = ui
        .ctx()
        .data_mut(|d| d.get_temp::<gustave_shell::file_dialog::FileDialog>(insert_browse_id()))
    {
        use gustave_shell::file_dialog::{FileDialog, FileOutcome};
        let outcome = fd.show(ui.ctx());
        let browsed = fd.dir().to_path_buf();
        ui.ctx().data_mut(|d| {
            d.insert_temp(insert_browse_id().with("last"), browsed);
            if matches!(outcome, FileOutcome::Pending) {
                d.insert_temp(insert_browse_id(), fd);
            } else {
                d.remove::<FileDialog>(insert_browse_id());
            }
        });
        if let FileOutcome::Chosen(p) = outcome {
            t = p.display().to_string();
            set(params, "path", json!(t));
            changed = true;
        }
    }
    // R-708 : fichier absent dit en clair, avant l'aperçu.
    if !t.trim().is_empty() && !std::path::Path::new(t.trim()).is_file() {
        let p = gustave_widgets::style::theme(ui.ctx()).palette;
        controls::colored(ui, Msg::PartFileMissing.fmt(&[&t.trim()]), p.danger);
    }
    controls::muted(ui, Msg::PartPathHint.text());
    if first {
        // « posée à l'origine et fixée » : seulement si la case l'est encore.
        if params.get("fixed").and_then(Json::as_bool).unwrap_or(first) {
            controls::muted(ui, Msg::InsertFirstHint.text());
        }
    } else {
        controls::muted(ui, Msg::InsertBesideHint.text());
    }
    if let Some(dir) = folder.as_deref() {
        let files = part_files(dir);
        if !files.is_empty() {
            field_label(ui, Msg::PartFilesNearby.text());
            for f in files.iter().take(12) {
                let name = f
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let path = f.display().to_string();
                if controls::choice_item(ui, t == path, &name) {
                    set(params, "path", json!(path));
                    changed = true;
                }
            }
        }
    }
    changed |= checkbox(ui, Msg::FieldFixed, params, "fixed", first);
    changed
}

// ------------------------------------------------------------------ revue doc 19, lot 7

/// Length field in mm stored as a plain number (`tolerance` of the interference and
/// import operations): a typed quantity or expression is evaluated, an absent value
/// takes `default` as soon as the field is drawn (what is shown is what is written).
fn mm_number(
    ui: &mut Ui,
    doc: &Document,
    op: &str,
    key: &str,
    label: Msg,
    params: &mut Json,
    default: f64,
) -> bool {
    let mut changed = false;
    if params.get(key).is_none_or(Json::is_null) {
        set(params, key, json!(default));
        changed = true;
    }
    field_label(ui, label.text());
    let current = params.get(key).and_then(Json::as_f64).unwrap_or(default);
    let src = format!("{} mm", fmt_mm(current));
    let eval = |p: &gustave_widgets::expr_field::ParsedInput| -> Result<String, String> {
        use gustave_widgets::expr_field::ParsedInput;
        let text = match p {
            ParsedInput::Number(n) => return Ok(format!("{n} mm")),
            ParsedInput::Quantity(q) => return Ok(q.to_string()),
            ParsedInput::Expression(e) => e.clone(),
            _ => return Err(String::new()),
        };
        gustave_shell::doc_view::evaluate_text(doc, &text).map(|q| q.to_string())
    };
    let r = ValueField::new((op, key), &src)
        .evaluator(&eval)
        .live(true)
        .show(ui);
    if let Some(t) = r.changed.or(r.committed) {
        let t = t.trim().replace(',', ".");
        let mm = match t.parse::<f64>() {
            Ok(n) => Some(n),
            Err(_) => EvalContext::evaluate_in(doc, &t)
                .ok()
                .map(|q| q.base_value()),
        };
        if let Some(mm) = mm.filter(|v| v.is_finite())
            && params.get(key).and_then(Json::as_f64) != Some(mm)
        {
            set(params, key, json!(mm));
            changed = true;
        }
    }
    changed
}

/// Occurrences of the assembly, in document order.
fn occurrence_names(doc: &Document) -> Vec<String> {
    poncelet_core::assembly::occurrences(doc)
        .into_iter()
        .map(|o| o.name.clone())
        .collect()
}

/// Clickable list of interfering pairs: pair and rounded volume; a click selects the
/// first occurrence of the pair.
fn interference_table(
    ui: &mut Ui,
    list: &[&poncelet_core::assembly::Interference],
    doc: &Document,
    requests: &mut Vec<ShellRequest>,
) {
    let p = gustave_widgets::style::theme(ui.ctx()).palette;
    if list.is_empty() {
        controls::colored(ui, Msg::AssemblyNoInterference.text(), p.success);
        return;
    }
    for i in list {
        let text =
            Msg::InterferenceRow.fmt(&[&i.a, &i.b, &crate::model::volume_text(i.volume_mm3)]);
        if controls::choice_item(ui, false, &text)
            && let Some(o) = doc.by_name(&i.a)
        {
            requests.push(ShellRequest::Select(gustave_shell::Selection {
                object: Some(o.id.to_string()),
                entity: None,
            }));
        }
    }
}

/// `design.interference` (R-704): pieces to check, contact tolerance, hidden pieces;
/// the interferences of the assembly as computed for the view, in a table.
fn interference_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let mut changed = false;
    group_title(ui, Msg::GroupSelections.text());
    field_label(ui, Msg::FieldOccurrencesToCheck.text());
    let mut chosen = str_list(params, "occurrences");
    for name in occurrence_names(doc) {
        let mut on = chosen.contains(&name);
        if controls::checkbox(ui, &mut on, &name).changed() {
            if on {
                chosen.push(name.clone());
            } else {
                chosen.retain(|n| *n != name);
            }
            set(params, "occurrences", json!(chosen));
            changed = true;
        }
    }
    controls::muted(ui, Msg::OccurrencesAllHint.text());
    group_title(ui, Msg::GroupParameters.text());
    changed |= mm_number(
        ui,
        doc,
        "design.interference",
        "tolerance",
        Msg::FieldContactTolerance,
        params,
        poncelet_core::assembly::CONTACT_TOLERANCE,
    );
    controls::muted(ui, Msg::ContactToleranceHint.text());
    changed |= checkbox(ui, Msg::FieldVisibleOnly, params, "visible_only", false);
    // Interférences de l'assemblage (calculées pour la vue, pièces visibles, tolérance
    // par défaut), filtrées par la sélection et la tolérance.
    if let Some(a) = cx.assembly {
        ui.add_space(4.0);
        controls::section_header(ui, Msg::InterferencesFound.text());
        let tol = params
            .get("tolerance")
            .and_then(Json::as_f64)
            .unwrap_or(poncelet_core::assembly::CONTACT_TOLERANCE);
        let list: Vec<&poncelet_core::assembly::Interference> = a
            .real_interferences()
            .filter(|i| chosen.is_empty() || chosen.contains(&i.a) || chosen.contains(&i.b))
            .filter(|i| i.depth_mm > tol)
            .collect();
        interference_table(ui, &list, doc, cx.requests);
    }
    changed
}

/// Import formats: value of `format`, label.
const IMPORT_FORMATS: [(&str, &str); 6] = [
    ("step", "STEP (.step, .stp)"),
    ("stl", "STL"),
    ("obj", "OBJ"),
    ("3mf", "3MF"),
    ("glb", "glTF binaire (.glb)"),
    ("gltf", "glTF (.gltf)"),
];

/// Format of a file from its extension (as the import and export operations infer it).
fn format_of_path(path: &str) -> String {
    std::path::Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// Files of a folder with one of the `extensions`, sorted.
fn files_with(dir: &std::path::Path, extensions: &[&str]) -> Vec<std::path::PathBuf> {
    let mut out: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .map(|it| {
            it.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.extension().is_some_and(|e| {
                        extensions.contains(&e.to_string_lossy().to_ascii_lowercase().as_str())
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// Memory id of the file chooser of the import dialog (revue doc 19, lot H3, R-1609).
fn import_browse_id() -> egui::Id {
    egui::Id::unique("poncelet.import.browse")
}

/// Path field with « Browse… » (revue doc 19, lot H3, R-1609) and the files of the folder
/// offered below it; « Fichier introuvable » when `must_exist` and nothing is there.
#[allow(clippy::too_many_arguments)]
fn path_field(
    ui: &mut Ui,
    params: &mut Json,
    label: Msg,
    hint: &str,
    dir: Option<&std::path::Path>,
    extensions: &'static [&'static str],
    must_exist: bool,
) -> bool {
    let mut changed = false;
    field_label(ui, label.text());
    let mut t = text_of(params, "path");
    // « Parcourir… » comme l'export et l'insertion (R-1609) : sans lui, il fallait
    // connaître et taper le chemin exact.
    let last: Option<std::path::PathBuf> = ui
        .ctx()
        .data(|d| d.get_temp::<std::path::PathBuf>(import_browse_id().with("last")));
    let folder = insert_folder(&t, last.as_deref(), dir);
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 110.0).max(120.0);
        if controls::text_input(ui, &mut t, hint, w).changed() {
            set(params, "path", json!(t.trim()));
            changed = true;
        }
        if Button::new(Msg::Browse.text()).show(ui).clicked() {
            let start = folder
                .clone()
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
            let filter = Msg::FileOfType.fmt(&[&extensions.join(", ")]);
            let fd = gustave_shell::file_dialog::FileDialog::open(
                Msg::ToolImportShort.text(),
                start,
                extensions,
                &filter,
            );
            ui.ctx().data_mut(|d| d.insert_temp(import_browse_id(), fd));
        }
    });
    if let Some(mut fd) = ui
        .ctx()
        .data_mut(|d| d.get_temp::<gustave_shell::file_dialog::FileDialog>(import_browse_id()))
    {
        use gustave_shell::file_dialog::{FileDialog, FileOutcome};
        let outcome = fd.show(ui.ctx());
        let browsed = fd.dir().to_path_buf();
        ui.ctx().data_mut(|d| {
            d.insert_temp(import_browse_id().with("last"), browsed);
            if matches!(outcome, FileOutcome::Pending) {
                d.insert_temp(import_browse_id(), fd);
            } else {
                d.remove::<FileDialog>(import_browse_id());
            }
        });
        if let FileOutcome::Chosen(p) = outcome {
            t = p.display().to_string();
            set(params, "path", json!(t));
            changed = true;
        }
    }
    let p = gustave_widgets::style::theme(ui.ctx()).palette;
    if must_exist && !t.trim().is_empty() && !std::path::Path::new(t.trim()).is_file() {
        controls::colored(ui, Msg::PartFileMissing.fmt(&[&t.trim()]), p.danger);
    }
    if let Some(dir) = dir {
        let files = files_with(dir, extensions);
        if !files.is_empty() {
            field_label(ui, Msg::FilesNearby.text());
            for f in files.iter().take(12) {
                let name = f
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let path = f.display().to_string();
                if controls::choice_item(ui, t == path, &name) {
                    set(params, "path", json!(path));
                    changed = true;
                }
            }
        }
    }
    changed
}

/// Material choice (`material`, default steel).
fn material_combo(ui: &mut Ui, params: &mut Json) -> bool {
    let labels: Vec<(String, String)> = poncelet_core::MATERIALS
        .iter()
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
    combo(
        ui,
        "import-material",
        Msg::FieldMaterial,
        params,
        "material",
        &opts,
        poncelet_core::DEFAULT_MATERIAL,
    )
}

/// `design.import` (R-704): file, format (from the extension by default), unit of the
/// formats without one, tessellation tolerance (0,01 mm by default), material, name.
fn import_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    group_title(ui, Msg::GroupFile.text());
    let mut changed = path_field(
        ui,
        params,
        Msg::FieldImportPath,
        "/chemin/vers/piece.step",
        cx.dir,
        &["step", "stp", "stl", "obj", "3mf", "glb", "gltf"],
        true,
    );
    changed |= combo_with(
        ui,
        "import-format",
        Msg::FieldFileFormat,
        params,
        "format",
        &IMPORT_FORMATS,
        "",
        Msg::FormatFromExtension,
    );
    let format = match text_of(params, "format") {
        f if f.is_empty() => format_of_path(&text_of(params, "path")),
        f => f,
    };
    group_title(ui, Msg::GroupParameters.text());
    if matches!(format.as_str(), "stl" | "obj") {
        changed |= combo(
            ui,
            "import-unit",
            Msg::FieldFileUnit,
            params,
            "unit",
            &[
                ("mm", Msg::UnitMillimetre.text()),
                ("cm", Msg::UnitCentimetre.text()),
                ("m", Msg::UnitMetre.text()),
                ("in", Msg::UnitInch.text()),
                ("um", Msg::UnitMicrometre.text()),
            ],
            "mm",
        );
    } else if params.get("unit").is_some_and(|u| !u.is_null()) {
        // Les autres formats portent leur unité : le cœur refuse `unit`.
        remove(params, "unit");
        changed = true;
    }
    if !matches!(format.as_str(), "stl" | "obj") {
        changed |= mm_number(
            ui,
            doc,
            "design.import",
            "tolerance",
            Msg::FieldTessellationTolerance,
            params,
            0.01,
        );
        controls::muted(ui, Msg::TessellationToleranceHint.text());
    } else if params.get("tolerance").is_some_and(|t| !t.is_null()) {
        // Champ masqué : il ne reste pas dans les paramètres, où personne ne pourrait le
        // corriger (revue doc 19, R-1102). Le maillage importé n'a pas de surface courbe.
        remove(params, "tolerance");
        changed = true;
    }
    changed |= material_combo(ui, params);
    changed
}

/// `design.occurrence.move` (R-701): occurrence, translation (mm) and rotation about a
/// world axis through the centre of the occurrence.
fn move_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let names = occurrence_names(doc);
    let opts: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), n.as_str())).collect();
    group_title(ui, Msg::GroupSelections.text());
    let mut changed = combo(
        ui,
        "move-occurrence",
        Msg::KindOccurrence,
        params,
        "occurrence",
        &opts,
        names.first().map_or("", String::as_str),
    );
    group_title(ui, Msg::GroupParameters.text());
    field_label(ui, Msg::FieldTranslation.text());
    let mut t: [f64; 3] = params
        .get("translate")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or([0.0; 3]);
    let mut moved = false;
    ui.horizontal(|ui| {
        for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
            controls::muted(ui, *axis);
            moved |= ui
                .add(gustave_widgets::numfmt::drag_value(&mut t[i], "mm", 3).speed(0.5))
                .changed();
        }
    });
    if moved {
        if t == [0.0; 3] {
            remove(params, "translate");
        } else {
            set(params, "translate", json!(t));
        }
        changed = true;
    }
    let rot = params.get("rotate").cloned().unwrap_or(Json::Null);
    let mut axis = match rot["axis"].as_array().map(|a| {
        a.iter()
            .map(|v| v.as_f64().unwrap_or(0.0))
            .collect::<Vec<f64>>()
    }) {
        Some(a) if a == [1.0, 0.0, 0.0] => "x",
        Some(a) if a == [0.0, 1.0, 0.0] => "y",
        _ => "z",
    }
    .to_string();
    let mut angle = rot["angle"].as_f64().unwrap_or(0.0);
    // Liste locale (pas un paramètre de l'opération) : l'axe ne s'écrit qu'avec un angle.
    field_label(ui, Msg::FieldRotationAxis.text());
    let mut turned = false;
    controls::dropdown(ui, "move-axis", &axis.to_uppercase(), |ui| {
        for a in ["x", "y", "z"] {
            if controls::choice_item(ui, axis == a, &a.to_uppercase()) && axis != a {
                axis = a.to_string();
                turned = rot.is_object();
            }
        }
    });
    field_label(ui, Msg::FieldRotationAngle.text());
    turned |= ui
        .add(gustave_widgets::numfmt::drag_value(&mut angle, "°", 2).speed(1.0))
        .changed();
    if turned {
        let v = match axis.as_str() {
            "x" => [1.0, 0.0, 0.0],
            "y" => [0.0, 1.0, 0.0],
            _ => [0.0, 0.0, 1.0],
        };
        if angle == 0.0 {
            remove(params, "rotate");
        } else {
            set(params, "rotate", json!({"axis": v, "angle": angle}));
        }
        changed = true;
    }
    controls::muted(ui, Msg::MoveOccurrenceFormHint.text());
    changed
}

/// Assembly section of `design.check` (R-707): mates to fix, interferences, missing
/// part files, as known by the view (the run gives the same list).
fn assembly_check(ui: &mut Ui, cx: &mut FormCx<'_>) {
    let Some(a) = cx.assembly else {
        return;
    };
    let p = gustave_widgets::style::theme(ui.ctx()).palette;
    let doc = cx.doc;
    ui.add_space(4.0);
    controls::section_header(ui, Msg::CheckAssembly.text());
    let missing = poncelet_core::assembly::missing_parts(doc);
    let real: Vec<&poncelet_core::assembly::Interference> = a.real_interferences().collect();
    if a.status.problems.is_empty() && real.is_empty() && missing.is_empty() {
        controls::colored(ui, Msg::CheckAssemblyOk.text(), p.success);
    }
    for m in &a.status.mates {
        if matches!(
            m.state.as_str(),
            "conflicting" | "redundant" | "needs repair" | "error"
        ) {
            let state = match m.state.as_str() {
                "conflicting" => Msg::MateStateConflicting,
                "redundant" => Msg::MateStateRedundant,
                "needs repair" => Msg::MateStateNeedsRepair,
                _ => Msg::MateStateError,
            };
            let text = format!("{} · {}", m.name, state.text());
            if controls::choice_item(ui, false, &text)
                && let Some(o) = doc.by_name(&m.name)
            {
                cx.requests
                    .push(ShellRequest::Select(gustave_shell::Selection {
                        object: Some(o.id.to_string()),
                        entity: None,
                    }));
            }
        }
    }
    if !real.is_empty() {
        interference_table(ui, &real, doc, cx.requests);
    }
    for m in &missing {
        controls::colored(
            ui,
            Msg::CheckMissingPart.fmt(&[&m.component, &m.path]),
            p.danger,
        );
    }
    if a.status.dof > 0 {
        controls::colored(
            ui,
            Msg::CheckAssemblyFree.fmt(&[&crate::model::dof_text(a.status.dof)]),
            p.warning,
        );
    }
}

// ------------------------------------------------------------------ 3D picks

/// A click in the 3D view while a dialog is open: what was hit.
#[derive(Debug, Clone, PartialEq)]
pub struct PickEvent {
    /// The element (face, edge, construction object).
    pub picked: Picked,
    /// Point under the cursor on a body (model space), if any.
    pub point: Option<[f64; 3]>,
    /// Coordinates of the point in the canonical frame of the picked planar face.
    pub face_uv: Option<[f64; 2]>,
    /// Planar face and body carrying the sketch of a picked sketch point (fills the
    /// empty face of a hole).
    pub support: Option<(String, String)>,
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Applies a 3D pick to the active field of the dialog of `op`. Returns `true` when the
/// parameters changed.
pub fn apply_pick(op: &str, field: &str, ev: &PickEvent, params: &mut Json) -> bool {
    let p = &ev.picked;
    let push = |params: &mut Json, v: Json, max: usize| {
        let mut l = params
            .get(field)
            .and_then(Json::as_array)
            .cloned()
            .unwrap_or_default();
        if l.contains(&v) {
            l.retain(|x| x != &v);
        } else {
            l.push(v);
        }
        while l.len() > max {
            l.remove(0);
        }
        set(params, field, Json::Array(l));
    };
    match (field, p.kind) {
        // Plans : plan de construction nommé, ou face plane (clé `face`).
        ("base" | "plane" | "up_to", PickedKind::Plane) => {
            set(params, field, json!(p.name));
            if field != "up_to" {
                remove(params, "face");
            } else {
                remove(params, "up_to_face");
            }
        }
        ("base" | "plane", PickedKind::Face) => {
            set(params, "face", json!(p.name));
            remove(params, field);
            if op == "design.plane" || op == "design.extrude" {
                set(params, "body", json!(p.body));
            }
        }
        ("up_to", PickedKind::Face) | ("up_to_face", PickedKind::Face) => {
            set(params, "up_to_face", json!(p.name));
            remove(params, "up_to");
        }
        ("axis" | "direction" | "direction2", PickedKind::Axis) => {
            set(params, field, json!(p.name));
            if op == "design.revolve" {
                remove(params, "axis_edge");
                remove(params, "axis_body");
            }
        }
        ("axis", PickedKind::Edge) if op == "design.plane" => set(params, field, json!(p.name)),
        // Révolution autour d'une arête droite d'un corps (R-903).
        ("axis", PickedKind::Edge) if op == "design.revolve" => {
            set(params, "axis_edge", json!(p.name));
            set(params, "axis_body", json!(p.body));
            remove(params, "axis");
        }
        ("edge", PickedKind::Edge) => {
            set(params, "edge", json!(p.name));
            set(params, "body", json!(p.body));
        }
        ("faces", PickedKind::Face) if op == "design.thread" => {
            lot_e::toggle_face(params, &p.name, &p.body);
        }
        (
            "face" | "faces" | "points",
            PickedKind::SketchPoint | PickedKind::Point | PickedKind::Vertex,
        ) if op == "design.thread" => {
            return lot_e::toggle_point(params, ev);
        }
        ("points", PickedKind::Face) if op == "design.thread" => {
            return lot_e::toggle_point(params, ev);
        }
        ("face", PickedKind::Face) => {
            set(params, "face", json!(p.name));
            match op {
                "design.hole" | "design.thread" => {
                    set(params, "target", json!(p.body));
                }
                "design.mirror" => {
                    remove(params, "plane");
                }
                _ => set(params, "body", json!(p.body)),
            }
        }
        ("faces", PickedKind::Face) => {
            push(params, json!(p.name), usize::MAX);
            if params.get("target").and_then(Json::as_str).is_none() {
                set(params, "target", json!(p.body));
            }
        }
        // Congé, chanfrein : arêtes ; une face cliquée dans la liste d'arêtes donne
        // toutes ses arêtes (clé `faces`).
        ("edges", PickedKind::Edge) => {
            push(params, json!(p.name), usize::MAX);
            if params.get("target").and_then(Json::as_str).is_none() {
                set(params, "target", json!(p.body));
            }
        }
        ("edges", PickedKind::Face) => {
            let mut l = params
                .get("faces")
                .and_then(Json::as_array)
                .cloned()
                .unwrap_or_default();
            let v = json!(p.name);
            if l.contains(&v) {
                l.retain(|x| x != &v);
            } else {
                l.push(v);
            }
            set(params, "faces", Json::Array(l));
            if params.get("target").and_then(Json::as_str).is_none() {
                set(params, "target", json!(p.body));
            }
        }
        ("reference_face", PickedKind::Face) => set(params, "reference_face", json!(p.name)),
        // Liaisons : une face d'une occurrence (clé d'affichage `<occurrence>/<corps>`).
        ("first" | "second", PickedKind::Face) => match p.body.split_once('/') {
            Some((occ, _)) => set(params, field, json!({"occurrence": occ, "face": p.name})),
            None => return false,
        },
        ("planes", PickedKind::Plane) => push(params, json!(p.name), 2),
        ("points", PickedKind::Point) => push(params, json!(p.name), 3),
        ("points", PickedKind::Face | PickedKind::Edge) => match ev.point {
            Some(q) => push(
                params,
                json!([round3(q[0]), round3(q[1]), round3(q[2])]),
                if op == "design.axis" { 2 } else { 3 },
            ),
            None => return false,
        },
        // Points d'esquisse (E-15) : un perçage les prend comme références persistantes
        // (`points`, une seule esquisse) ; les autres dialogues prennent leur position.
        ("face" | "positions" | "points", PickedKind::SketchPoint) if op == "design.hole" => {
            for k in ["positions", "sketch", "sketch_points"] {
                remove(params, k);
            }
            let prefix = format!("{}/", p.body);
            let mut l: Vec<Json> = params
                .get("points")
                .and_then(Json::as_array)
                .cloned()
                .unwrap_or_default();
            l.retain(|v| v.as_str().is_some_and(|n| n.starts_with(&prefix)));
            let v = json!(p.name);
            if l.contains(&v) {
                l.retain(|x| x != &v);
            } else {
                l.push(v);
            }
            set(params, "points", Json::Array(l));
            if text_of(params, "face").is_empty()
                && let Some((face, body)) = &ev.support
            {
                set(params, "face", json!(face));
                set(params, "target", json!(body));
            }
        }
        ("points", PickedKind::SketchPoint) => match ev.point {
            Some(q) => push(
                params,
                json!([round3(q[0]), round3(q[1]), round3(q[2])]),
                if op == "design.axis" { 2 } else { 3 },
            ),
            None => return false,
        },
        ("xyz", PickedKind::SketchPoint) => match ev.point {
            Some(q) => {
                set(params, "x", json!(round3(q[0])));
                set(params, "y", json!(round3(q[1])));
                set(params, "z", json!(round3(q[2])));
            }
            None => return false,
        },
        ("positions", PickedKind::Face) => {
            let face = text_of(params, "face");
            if face.is_empty() {
                set(params, "face", json!(p.name));
                set(params, "target", json!(p.body));
            } else if face != p.name {
                return false;
            }
            match ev.face_uv {
                Some([u, v]) => push(params, json!([round3(u), round3(v)]), usize::MAX),
                None => return false,
            }
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(kind: PickedKind, name: &str) -> PickEvent {
        PickEvent {
            picked: Picked {
                body: if matches!(kind, PickedKind::Face | PickedKind::Edge) {
                    "Plate".into()
                } else {
                    String::new()
                },
                kind,
                name: name.into(),
            },
            point: Some([1.0, 2.0, 8.0]),
            face_uv: Some([1.0, 2.0]),
            support: None,
        }
    }

    #[test]
    fn sketch_points_feed_holes_and_point_lists() {
        let sp = |name: &str| {
            let mut ev = pick(PickedKind::SketchPoint, name);
            ev.picked.body = name.split('/').next().unwrap_or("").into();
            ev.face_uv = None;
            ev.support = Some(("Plate/end".into(), "Plate".into()));
            ev
        };
        // Perçage : références persistantes, face et corps depuis le support de l'esquisse.
        let mut p = json!({"positions": [[1, 2]]});
        assert!(apply_pick(
            "design.hole",
            "positions",
            &sp("Trous/P1"),
            &mut p
        ));
        assert_eq!(p["points"], json!(["Trous/P1"]));
        assert_eq!(p["face"], "Plate/end");
        assert_eq!(p["target"], "Plate");
        assert!(p.get("positions").is_none_or(Json::is_null), "{p}");
        assert!(apply_pick("design.hole", "points", &sp("Trous/P2"), &mut p));
        assert_eq!(p["points"], json!(["Trous/P1", "Trous/P2"]));
        // Un second clic retire le point ; une autre esquisse repart de zéro.
        assert!(apply_pick("design.hole", "points", &sp("Trous/P1"), &mut p));
        assert_eq!(p["points"], json!(["Trous/P2"]));
        assert!(apply_pick("design.hole", "points", &sp("Autre/P0"), &mut p));
        assert_eq!(p["points"], json!(["Autre/P0"]));
        // Plan par trois points, point 3D : la position du point d'esquisse.
        let mut q = json!({"method": "three_points"});
        assert!(apply_pick(
            "design.plane",
            "points",
            &sp("Trous/P1"),
            &mut q
        ));
        assert_eq!(q["points"], json!([[1.0, 2.0, 8.0]]));
        let mut r = json!({});
        assert!(apply_pick("design.point", "xyz", &sp("Trous/P1"), &mut r));
        assert_eq!((r["x"].clone(), r["z"].clone()), (json!(1.0), json!(8.0)));
        assert_eq!(default_active("design.point", &json!({})), Some("xyz"));
        assert_eq!(
            default_active("design.hole", &json!({"face": "F", "points": ["S/P1"]})),
            Some("points")
        );
    }

    #[test]
    fn mate_sides_take_faces_of_occurrences() {
        let mut params = json!({"mate": "coaxial"});
        let mut ev = pick(PickedKind::Face, "Axe/side[1:1]");
        ev.picked.body = "Axe1/Axe".into();
        assert!(apply_pick("design.mate", "first", &ev, &mut params));
        assert_eq!(
            params["first"],
            json!({"occurrence": "Axe1", "face": "Axe/side[1:1]"})
        );
        assert_eq!(default_active("design.mate", &params), Some("second"));
        // A face of a body of the assembly document itself is not an occurrence face.
        ev.picked.body = "Plaque".into();
        assert!(!apply_pick("design.mate", "second", &ev, &mut params));
    }

    #[test]
    fn picks_fill_the_active_field() {
        let mut p = json!({"base": "XY"});
        assert!(apply_pick(
            "design.plane",
            "base",
            &pick(PickedKind::Face, "Plate/end"),
            &mut p
        ));
        assert_eq!(p["face"], "Plate/end");
        assert_eq!(p["body"], "Plate");
        assert!(p["base"].is_null());
        assert!(apply_pick(
            "design.plane",
            "base",
            &pick(PickedKind::Plane, "P1"),
            &mut p
        ));
        assert_eq!(p["base"], "P1");
        assert!(p["face"].is_null());

        let mut p = json!({});
        assert!(apply_pick(
            "design.shell",
            "faces",
            &pick(PickedKind::Face, "A"),
            &mut p
        ));
        assert!(apply_pick(
            "design.shell",
            "faces",
            &pick(PickedKind::Face, "B"),
            &mut p
        ));
        assert_eq!(p["faces"], json!(["A", "B"]));
        assert_eq!(p["target"], "Plate");
        // Un second clic retire la face.
        assert!(apply_pick(
            "design.shell",
            "faces",
            &pick(PickedKind::Face, "A"),
            &mut p
        ));
        assert_eq!(p["faces"], json!(["B"]));

        let mut p = json!({});
        assert!(apply_pick(
            "design.hole",
            "positions",
            &pick(PickedKind::Face, "Plate/end"),
            &mut p
        ));
        assert_eq!(p["face"], "Plate/end");
        assert_eq!(p["positions"], json!([[1.0, 2.0]]));
        assert!(!apply_pick(
            "design.hole",
            "positions",
            &pick(PickedKind::Face, "Other"),
            &mut p
        ));

        let mut p = json!({});
        for _ in 0..4 {
            let mut e = pick(PickedKind::Face, "Plate/end");
            e.point = Some([
                p["points"].as_array().map_or(0.0, |l| l.len() as f64),
                0.0,
                0.0,
            ]);
            apply_pick("design.plane", "points", &e, &mut p);
        }
        assert_eq!(p["points"].as_array().map(Vec::len), Some(3));
        assert!(!apply_pick(
            "design.mirror",
            "plane",
            &pick(PickedKind::Axis, "A1"),
            &mut p
        ));
    }

    #[test]
    fn expressions_keep_numbers_typed() {
        assert_eq!(expr_json("12"), json!(12));
        assert_eq!(expr_json("2,5"), json!(2.5));
        assert_eq!(expr_json("epaisseur / 2"), json!("epaisseur / 2"));
        assert_eq!(default_active("design.hole", &json!({})), Some("face"));
        assert_eq!(
            default_active("design.hole", &json!({"face": "F"})),
            Some("positions")
        );
        assert_eq!(default_active("design.fillet", &json!({})), Some("edges"));
        // Lot 9 (R-903) : l'axe de révolution se choisit d'un clic dès l'ouverture.
        assert_eq!(default_active("design.revolve", &json!({})), Some("axis"));
    }
}
