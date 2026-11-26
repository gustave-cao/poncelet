//! Editing an existing feature with the dialog that created it (doc 17 E-43): the
//! feature's properties pre-fill the creation form, and the edited parameters are
//! translated into one `core.batch` of property changes (one undo step).
//!
//! Conception : le cœur n'a pas (encore) d'opération « modifier une fonction » ; la
//! traduction se fait donc ici, derrière une seule fonction remplaçable
//! ([`translate`]) :
//!
//! - les expressions (longueurs, angles, nombres) deviennent `core.property.set` avec une
//!   valeur `=expr` ;
//! - les choix (étendue, sens…) deviennent du texte, les cases des booléens ;
//! - les références d'objets (`profile`, `target`…) deviennent `{"ref": id}` ;
//! - opération booléenne et corps cible passent par `design.set_operation` ;
//! - les listes d'arêtes ou de faces enregistrées (sélections persistantes) passent par
//!   `design.repair` : remplacer, retirer ou ajouter (`add`, revue R-807) un élément ;
//! - un champ vidé retire la propriété, un nouveau nom renomme la fonction.
//!
//! Quand le cœur offrira `design.feature.edit` (chantier C), [`translate`] se réduira à
//! un appel à cette opération.

use gustave_document::{Document, Object, Value};
use gustave_shell::EditDialog;
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;

/// Properties that hold expressions (unit of a plain number).
const EXPR_KEYS: &[(&str, &str)] = &[
    ("distance", "mm"),
    ("distance2", "mm"),
    ("draft", "deg"),
    ("plane_offset", "mm"),
    ("radius", "mm"),
    ("angle", "deg"),
    ("thickness", "mm"),
    ("depth", "mm"),
    ("drill_point", "deg"),
    ("thread_depth", "mm"),
    ("spacing", "mm"),
    ("spacing2", "mm"),
    ("count", ""),
    ("count2", ""),
    ("starts", ""),
    ("length", "mm"),
    ("start_offset", "mm"),
    ("runout", "mm"),
    ("chamfer", "mm"),
    ("clearance", "mm"),
    ("tolerance", "mm"),
    ("x", "mm"),
    ("y", "mm"),
    ("z", "mm"),
    // Revue doc 19, lot H2 (R-1551) : taraudage personnalisé d'un perçage.
    ("major_diameter", "mm"),
    ("pitch", "mm"),
    ("flank_angle", "deg"),
    ("profile_depth", "mm"),
    ("major_min", "mm"),
    ("major_max", "mm"),
    ("pitch_min", "mm"),
    ("pitch_max", "mm"),
    ("minor_min", "mm"),
    ("minor_max", "mm"),
    // Lot K3 du doc 19 : cotes de l'entrée d'un perçage (lamage, fraisure).
    ("cbore_diameter", "mm"),
    ("cbore_depth", "mm"),
    ("csink_diameter", "mm"),
    ("csink_angle", "deg"),
    // Lot K2 du doc 19 (R-2051) : cotes de la gorge de dégagement.
    ("relief_width", "mm"),
    ("relief_diameter", "mm"),
    ("relief_radius", "mm"),
    // Lot BJ : pierres et sertis.
    ("width", "mm"),
    ("width2", "mm"),
    ("crown_angle", "deg"),
    ("pavilion_angle", "deg"),
    ("table_pct", ""),
    ("girdle_pct", ""),
    ("crown_height_pct", ""),
    ("pavilion_depth_pct", ""),
    ("corner_pct", ""),
    ("prongs", ""),
    ("prong_diameter", "mm"),
    ("wall", "mm"),
    ("lip", "mm"),
    ("hole_pct", ""),
    ("openings", ""),
    ("allowance", "mm"),
    ("splay", ""),
];

/// Properties holding persistent selections, and the kind of their elements for
/// `design.repair`.
fn selection_kind(key: &str) -> &'static str {
    match key {
        "edges" | "edge" => "edge",
        "vertex" => "vertex",
        _ => "face",
    }
}

/// Feature kinds whose creation dialog can edit them (the operation id is the kind).
pub fn editable(kind: &str) -> bool {
    matches!(
        kind,
        "design.extrude"
            | "design.revolve"
            | "design.fillet"
            | "design.chamfer"
            | "design.shell"
            | "design.hole"
            | "design.thread"
            | "design.pattern"
            | "design.mirror"
            | "design.plane"
            | "design.axis"
            | "design.point"
            | "design.mate"
            // Lot L1 : élément inséré (position, rotation, opération).
            | "design.element"
            // Lot BJ : pierre, serti et corps de bague.
            | "design.gem"
            | "design.setting"
            | "design.ring"
            | "design.finding"
    )
}

/// Operation whose dialog edits an object of `kind`. An occurrence is not edited by
/// the insertion dialog (revue doc 19, R-701): a double click opens its part, and its
/// position changes through « Déplacer… » (`design.occurrence.move`).
fn dialog_op(kind: &str) -> &str {
    kind
}

/// Text of an element of a persistent selection (`{"id": …}` or a plain string).
fn selection_id(v: &Json) -> Option<String> {
    match v {
        Json::String(s) => Some(s.clone()),
        Json::Object(m) => m.get("id").and_then(Json::as_str).map(String::from),
        _ => None,
    }
}

/// `true` for a stored persistent selection (list of `{"id": …}` or one of them).
fn is_selection(v: &Value) -> bool {
    match v {
        Value::Json(Json::Array(items)) => {
            !items.is_empty() && items.iter().all(|i| i.get("id").is_some())
        }
        Value::Json(Json::Object(m)) => m.contains_key("id"),
        _ => false,
    }
}

/// Form value of a stored property.
fn prop_json(doc: &Document, v: &Value) -> Json {
    match v {
        Value::Bool(b) => json!(b),
        Value::Int(i) => json!(i),
        Value::Real(r) => json!(r),
        Value::Quantity(q) => json!(q.to_string()),
        Value::Text(t) | Value::Expr(t) => json!(t),
        Value::Ref(id) => doc
            .get(*id)
            .map_or_else(|| json!(id.to_string()), |o| json!(o.name)),
        Value::Refs(ids) => Json::Array(
            ids.iter()
                .map(|id| {
                    doc.get(*id)
                        .map_or_else(|| json!(id.to_string()), |o| json!(o.name))
                })
                .collect(),
        ),
        Value::List(items) => Json::Array(items.iter().map(|i| prop_json(doc, i)).collect()),
        Value::Json(Json::Array(items)) if is_selection(v) => Json::Array(
            items
                .iter()
                .filter_map(selection_id)
                .map(Json::String)
                .collect(),
        ),
        Value::Json(j @ Json::Object(_)) if is_selection(v) => {
            selection_id(j).map_or(Json::Null, Json::String)
        }
        Value::Json(j) => j.clone(),
    }
}

/// `true` for a property naming one element (`face`, `edge`, `vertex`, `axis_edge`,
/// `up_to_face`…), as opposed to lists (`faces`, `edges`, `points`, `positions`).
fn single_element_key(key: &str) -> bool {
    !key.ends_with('s') || key.ends_with("axis")
}

/// Parameters of the creation dialog pre-filled from the object's properties.
pub fn prefill_of(doc: &Document, o: &Object) -> Json {
    let mut m = Map::new();
    for (k, v) in &o.props {
        // `merge` (lot K1) : les corps fusionnés, décidés par l'opération « Automatique »,
        // jamais saisis dans le formulaire.
        // `frozen` (lot L1) : la géométrie figée de l'élément, jamais montrée au formulaire.
        if matches!(
            k.as_str(),
            "hidden" | "comment" | "mesh" | "merge" | "frozen"
        ) {
            continue;
        }
        let mut value = prop_json(doc, v);
        // Sélection d'un seul élément (`face` d'un filetage, `edge` d'un axe…) : le cœur la
        // stocke en liste, le dialogue la lit comme un nom (revue doc 19, R-1101).
        if is_selection(v) && single_element_key(k) {
            value = match value {
                Json::Array(mut items) if items.len() == 1 => items.remove(0),
                other => other,
            };
        }
        m.insert(k.clone(), value);
    }
    // Opération absente d'un ancien document : « Nouveau corps » (ce que fait le cœur),
    // pas la valeur par défaut de la liste, « Automatique » (lot K1, ADR-0026).
    if additive(&o.kind) && !m.contains_key("operation") {
        m.insert("operation".into(), json!("new"));
    }
    m.insert("name".into(), json!(o.name));
    Json::Object(m)
}

/// Feature kinds with an operation (`auto`, `new`, `join`, `cut`, `intersect`).
fn additive(kind: &str) -> bool {
    matches!(
        kind,
        "design.extrude" | "design.revolve" | "design.sweep" | "design.loft" | "design.element"
    )
}

/// Edit dialog of the feature `object` (`None` when its kind cannot be edited so).
pub fn edit_dialog(doc: &Document, object: &str) -> Option<EditDialog> {
    let o = doc.by_name(object)?;
    if !editable(&o.kind) {
        return None;
    }
    // Lot M1 (ADR-0034) : un plan se redéfinit en place par `design.plane` + `replace`
    // (une étape d'annulation, la méthode peut changer), depuis ses paramètres de
    // création rendus par le cœur.
    if o.kind == poncelet_core::PLANE_KIND {
        let name = o.name.clone();
        return Some(EditDialog {
            op: o.kind.clone(),
            object: name.clone(),
            params: poncelet_core::plane_params(doc, &name)?,
            translate: Arc::new(move |params, _doc| Ok(plane_redefinition(&name, params))),
        });
    }
    // Lot BJ : le corps de bague garde son diamètre intérieur ; le dialogue le montre en
    // taille (tour de doigt, système France) et le rend en diamètre à la validation.
    if o.kind == poncelet_core::jewelry::RING_KIND {
        let original = prefill_of(doc, o);
        let name = o.name.clone();
        let base = original.clone();
        return Some(EditDialog {
            op: o.kind.clone(),
            object: name.clone(),
            params: ring_size_shown(original),
            translate: Arc::new(move |params, doc| {
                translate(doc, &name, &base, &ring_size_stored(&base, params)?)
            }),
        });
    }
    let original = prefill_of(doc, o);
    let name = o.name.clone();
    let base = original.clone();
    let hole = o.kind == "design.hole";
    Some(EditDialog {
        op: dialog_op(&o.kind).to_string(),
        object: name.clone(),
        params: if hole {
            hole_points_shown(original)
        } else {
            original
        },
        translate: Arc::new(move |params, doc| {
            if hole {
                translate(doc, &name, &base, &hole_points_stored(params))
            } else {
                translate(doc, &name, &base, params)
            }
        }),
    })
}

/// Ring stored by its inside diameter: the dialog shows it as a France size (the inside
/// circumference in mm, `system = fr`), as its creation dialog writes it.
fn ring_size_shown(mut params: Json) -> Json {
    let Some(m) = params.as_object_mut() else {
        return params;
    };
    if m.contains_key("size") {
        return params;
    }
    let d = m.get("diameter").and_then(mm_of);
    if let Some(d) = d {
        let c = d * std::f64::consts::PI;
        m.remove("diameter");
        m.insert("system".into(), json!("fr"));
        m.insert(
            "size".into(),
            json!(crate::dialogs::lot_bj::size_in(
                poncelet_core::jewelry::ring::System::Fr,
                c
            )),
        );
    }
    params
}

/// Millimetres of a stored length (`17.19`, `"17.19 mm"`); `None` for an expression.
fn mm_of(v: &Json) -> Option<f64> {
    match v {
        Json::Number(n) => n.as_f64(),
        Json::String(t) => poncelet_core::jewelry::parse_number(t),
        _ => None,
    }
}

/// Inverse of [`ring_size_shown`]: the size of the dialog becomes the stored diameter,
/// unchanged when the size still gives it (0.01 mm).
fn ring_size_stored(original: &Json, params: &Json) -> Result<Json, String> {
    let mut out = params.clone();
    let Some(before) = original.get("diameter").filter(|v| mm_of(v).is_some()) else {
        return Ok(out);
    };
    let c = crate::dialogs::lot_bj::ring_circumference(params).map_err(|e| match e {
        crate::dialogs::lot_bj::SizeIssue::Missing => {
            gustave_widgets::Msg::RingSizeMissing.text().to_string()
        }
        crate::dialogs::lot_bj::SizeIssue::Unknown(t) => {
            gustave_widgets::Msg::RingSizeUnknown.fmt(&[&t])
        }
    })?;
    let d = c / std::f64::consts::PI;
    let same = mm_of(before).is_some_and(|b| (b - d).abs() < 0.005);
    if let Some(m) = out.as_object_mut() {
        m.remove("system");
        m.remove("size");
        let value = if same {
            before.clone()
        } else {
            json!(format!("{:.2} mm", d))
        };
        m.insert("diameter".into(), value);
    }
    Ok(out)
}

/// `design.plane` call redefining the plane `object` with the edited `params` (empty
/// fields dropped).
pub fn plane_redefinition(object: &str, params: &Json) -> (String, Json) {
    let mut m: Map<String, Json> = params
        .as_object()
        .map(|m| {
            m.iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        })
        .unwrap_or_default();
    m.insert("replace".into(), json!(object));
    ("design.plane".into(), Json::Object(m))
}

/// Hole made at chosen sketch points (`sketch` + `sketch_points = [3, 7]`, as a thread
/// at points writes it): the dialog shows them as the list of points it creates them
/// from (`points = ["Trous/P3", "Trous/P7"]`, revue doc 19, lot H2, R-1551), not as « all
/// the points of the sketch ».
fn hole_points_shown(mut params: Json) -> Json {
    let Some(m) = params.as_object_mut() else {
        return params;
    };
    let ids: Option<Vec<i64>> = m
        .get("sketch_points")
        .and_then(Json::as_array)
        .and_then(|l| l.iter().map(Json::as_i64).collect());
    if let (Some(ids), Some(sketch)) = (ids, m.get("sketch").and_then(Json::as_str)) {
        let points: Vec<Json> = ids
            .iter()
            .map(|i| json!(format!("{sketch}/P{i}")))
            .collect();
        m.remove("sketch");
        m.remove("sketch_points");
        m.insert("points".into(), Json::Array(points));
    }
    params
}

/// Inverse of [`hole_points_shown`]: the list of points of the dialog becomes the stored
/// `sketch` and `sketch_points`.
fn hole_points_stored(params: &Json) -> Json {
    let mut out = params.clone();
    let Some(m) = out.as_object_mut() else {
        return out;
    };
    let refs: Vec<(String, i64)> = m
        .get("points")
        .and_then(Json::as_array)
        .map(|l| {
            l.iter()
                .filter_map(Json::as_str)
                .filter_map(|t| t.rsplit_once("/P"))
                .filter_map(|(s, p)| Some((s.to_string(), p.parse().ok()?)))
                .collect()
        })
        .unwrap_or_default();
    m.remove("points");
    if let Some((sketch, _)) = refs.first() {
        let ids: Vec<Json> = refs.iter().map(|(_, i)| json!(i)).collect();
        m.insert("sketch".into(), json!(sketch));
        m.insert("sketch_points".into(), Json::Array(ids));
    }
    out
}

/// Expression value for `core.property.set` (`=expr`).
fn expr_value(key: &str, v: &Json) -> Json {
    let unit = EXPR_KEYS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or("", |(_, u)| *u);
    match v {
        Json::Number(n) if unit.is_empty() => json!(format!("={n}")),
        Json::Number(n) => json!(format!("={n} {unit}")),
        Json::String(s) => json!(format!("={}", s.trim().trim_start_matches('='))),
        other => other.clone(),
    }
}

/// Translates the edited parameters of `object` into the operation that applies them:
/// a `core.batch` of property changes (one undo step). `original` is the pre-fill.
pub fn translate(
    doc: &Document,
    object: &str,
    original: &Json,
    params: &Json,
) -> Result<(String, Json), String> {
    let o = doc
        .by_name(object)
        .ok_or_else(|| format!("« {object} » n'existe plus"))?;
    let empty = Map::new();
    let before = original.as_object().unwrap_or(&empty);
    let after = params.as_object().unwrap_or(&empty);
    let mut steps: Vec<Json> = Vec::new();
    let mut set_operation: Option<Json> = None;
    let mut rename: Option<String> = None;
    let mut keys: Vec<&String> = after.keys().collect();
    keys.extend(before.keys().filter(|k| !after.contains_key(*k)));
    for key in keys {
        let old = before.get(key).unwrap_or(&Json::Null);
        let new = after.get(key).unwrap_or(&Json::Null);
        if old == new || (new.is_null() && !before.contains_key(key)) {
            continue;
        }
        // Propriétés que le formulaire ne montre pas (lot L1) : le paquet d'origine d'un
        // élément (`source`) et le corps portant la face (`support`). Absentes du
        // formulaire, elles restent ; `support` part avec la face qu'il porte.
        if matches!(key.as_str(), "source" | "support") && !after.contains_key(key) {
            let face_removed = after.get("face").is_some_and(Json::is_null)
                || (before.contains_key("face") && !after.contains_key("face"));
            if key != "support" || !face_removed {
                continue;
            }
        }
        // Clé absente du préremplissage que le formulaire écrit à sa valeur vide ou par
        // défaut (`faces = []`, `symmetric = false`) : ce n'est pas une modification (R-311).
        // Exception : la propagation tangente vaut `true` en son absence (R-1603) ; `false`
        // est un choix, `true` n'est pas un changement.
        if key == "tangent" && !before.contains_key(key) {
            if new == &Json::Bool(true) {
                continue;
            }
        } else if !before.contains_key(key) && is_blank(new) {
            continue;
        }
        // Valeur par défaut que le dialogue écrit pour une propriété absente et que le
        // cœur applique déjà en son absence (`extent = blind`) : pas un changement (R-1150).
        if !before.contains_key(key)
            && implicit_default(&o.kind, key).is_some_and(|d| new.as_str() == Some(d))
        {
            continue;
        }
        match key.as_str() {
            "name" => {
                if let Some(n) = new.as_str().map(str::trim).filter(|n| !n.is_empty()) {
                    rename = Some(n.to_string());
                }
                continue;
            }
            // Opération que le formulaire ne montre pas (pierre, corps de bague : lot BJ) :
            // absente des paramètres, elle n'est pas « retirée », elle reste.
            "operation" if new.is_null() => continue,
            "operation" | "target" if o.props.contains_key("operation") || additive(&o.kind) => {
                let op = set_operation.get_or_insert_with(|| json!({"feature": object}));
                op[key.as_str()] = new.clone();
                continue;
            }
            _ => {}
        }
        let stored = o.props.get(key.as_str());
        if new.is_null() || new.as_str().is_some_and(|s| s.trim().is_empty()) {
            if stored.is_some() {
                steps.push(json!({"op": "core.property.remove",
                    "params": {"object": object, "key": key}}));
            }
            continue;
        }
        if let Some(v) = stored.filter(|v| is_selection(v)) {
            steps.extend(selection_steps(object, key, v, old, new)?);
            continue;
        }
        // Face d'arrêt choisie à la modification (lot K3 : perçage « jusqu'à une face ») :
        // une sélection persistante, pas un texte.
        if key == "up_to_face"
            && stored.is_none()
            && let Some(face) = new.as_str()
        {
            steps.push(json!({"op": "core.property.set",
                "params": {"object": object, "key": key,
                           "value": {"json": [{"select": "face", "id": face}]}}}));
            continue;
        }
        let value = match (stored, new) {
            (Some(Value::Ref(_) | Value::Refs(_)), _) => ref_value(doc, new)?,
            (Some(Value::Expr(_) | Value::Quantity(_)), _) => expr_value(key, new),
            (_, Json::Bool(_)) => new.clone(),
            (Some(Value::Json(_)), _) => json!({"json": new}),
            (Some(Value::Int(_) | Value::Real(_)), Json::Number(_)) => new.clone(),
            _ if EXPR_KEYS.iter().any(|(k, _)| k == key) => expr_value(key, new),
            (_, Json::String(s)) => json!({"text": s}),
            (_, Json::Array(_)) => new.clone(),
            _ => json!({"json": new}),
        };
        steps.push(json!({"op": "core.property.set",
            "params": {"object": object, "key": key, "value": value}}));
    }
    // « Automatique » (lot K1) : modifier la fonction refait la décision au contact, avec
    // ses nouveaux paramètres (après eux) ; une reconstruction seule ne la refait jamais.
    let auto = after.get("operation").and_then(Json::as_str) == Some("auto");
    if auto && (set_operation.is_some() || !steps.is_empty()) {
        set_operation = Some(json!({"feature": object, "operation": "auto"}));
    }
    if let Some(p) = set_operation {
        steps.push(json!({"op": "design.set_operation", "params": p}));
    }
    if let Some(to) = rename.filter(|n| n != object) {
        steps.push(json!({"op": "core.object.rename",
            "params": {"object": object, "name": to}}));
    }
    Ok((
        "core.batch".into(),
        json!({"label": format!("Modifier {object}"), "steps": steps}),
    ))
}

/// Empty or default value written by a form for a key it did not receive.
/// Value the core gives to the property `key` of a feature of `kind` when it is absent
/// (and that the creation dialog writes as its default choice).
fn implicit_default(kind: &str, key: &str) -> Option<&'static str> {
    Some(match (kind, key) {
        ("design.extrude" | "design.hole", "extent") => "blind",
        ("design.extrude" | "design.revolve", "operation") => "new",
        ("design.hole", "hole_type") => "simple",
        // Lot K3 du doc 19 : entrée simple et pointe de foret par défaut.
        ("design.hole", "entry") => "simple",
        ("design.hole", "bottom") => "point",
        ("design.hole", "fit") => "normal",
        // Famille de tête fraisée par défaut (hole_std::CsinkHead::DEFAULT).
        ("design.hole", "csink_head") => "iso10642",
        // Lot J3 (FIL4-4, ENV4-1) : une représentation absente est dessinée ; la montrer
        // à l'édition n'est pas une modification.
        ("design.hole" | "design.thread", "representation") => "cosmetic",
        ("design.hole" | "design.thread", "profile") => "basic",
        // Lot BJ : demi-jonc par défaut.
        ("design.ring", "profile") => "half_round",
        // Un serti sans état est serti (bijou fini).
        ("design.setting", "state") => "set",
        _ => return None,
    })
}

fn is_blank(v: &Json) -> bool {
    match v {
        Json::Null | Json::Bool(false) => true,
        Json::String(s) => s.trim().is_empty(),
        Json::Array(a) => a.is_empty(),
        Json::Object(m) => m.is_empty(),
        Json::Number(_) | Json::Bool(true) => false,
    }
}

/// `{"ref": id}` (or `{"refs": […]}`) for object names.
fn ref_value(doc: &Document, v: &Json) -> Result<Json, String> {
    let id = |n: &str| {
        doc.by_name(n)
            .map(|o| o.id.to_string())
            .ok_or_else(|| format!("« {n} » n'existe pas"))
    };
    match v {
        Json::String(n) => Ok(json!({"ref": id(n)?})),
        Json::Array(items) => Ok(json!({"refs": items
            .iter()
            .filter_map(Json::as_str)
            .map(id)
            .collect::<Result<Vec<_>, _>>()?})),
        other => Err(format!("référence inattendue : {other}")),
    }
}

/// `design.repair` steps turning the stored selection `old` into `new`: replaced elements
/// are reconnected, removed ones dropped (from the end so that indices stay valid), new
/// ones appended (`add`, review R-807).
fn selection_steps(
    object: &str,
    key: &str,
    stored: &Value,
    old: &Json,
    new: &Json,
) -> Result<Vec<Json>, String> {
    let list = |v: &Json| -> Vec<String> {
        match v {
            Json::Array(items) => items.iter().filter_map(selection_id).collect(),
            Json::String(s) => vec![s.clone()],
            _ => Vec::new(),
        }
    };
    let (old, new) = (list(old), list(new));
    let _ = stored;
    // Éléments gardés : ceux de l'ancienne liste toujours présents restent à leur place ;
    // les autres places sont reconnectées sur les nouveaux, le surplus est ajouté.
    if new.len() > old.len() && old.iter().all(|a| new.contains(a)) {
        let kind = selection_kind(key);
        return Ok(new
            .iter()
            .filter(|b| !old.contains(b))
            .map(|b| {
                json!({"op": "design.repair",
                    "params": {"feature": object, "key": key, "add": true, kind: b}})
            })
            .collect());
    }
    let kind = selection_kind(key);
    let mut steps = Vec::new();
    for (i, (a, b)) in old.iter().zip(&new).enumerate() {
        if a != b {
            steps.push(json!({"op": "design.repair",
                "params": {"feature": object, "key": key, "reference": i, kind: b}}));
        }
    }
    for i in (new.len()..old.len()).rev() {
        steps.push(json!({"op": "design.repair",
            "params": {"feature": object, "key": key, "reference": i, "remove": true}}));
    }
    for b in new.iter().skip(old.len()) {
        steps.push(json!({"op": "design.repair",
            "params": {"feature": object, "key": key, "add": true, kind: b}}));
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gustave_api::ExecOptions;

    fn host_with_extrude() -> gustave_shell::DocumentHost {
        let mut host = crate::demo::new_host(Document::new("t"));
        let exec = |h: &mut gustave_shell::DocumentHost, op: &str, p: Json| {
            h.execute(op, p, ExecOptions::default()).expect(op);
        };
        exec(&mut host, "sketch.create", json!({"name": "S"}));
        exec(
            &mut host,
            "sketch.rectangle",
            json!({"sketch": "S", "width": "40 mm", "height": "20 mm"}),
        );
        exec(
            &mut host,
            "design.extrude",
            json!({"profile": "S", "distance": "10 mm", "name": "E"}),
        );
        host
    }

    #[test]
    fn extrude_round_trips_through_its_dialog() {
        let mut host = host_with_extrude();
        let d = edit_dialog(host.doc(), "E").expect("editable");
        assert_eq!(d.op, "design.extrude");
        assert_eq!(d.params["profile"], "S");
        assert_eq!(d.params["name"], "E");
        // Rien de changé : lot vide.
        let (op, p) = (d.translate)(&d.params, host.doc()).expect("translate");
        assert_eq!(op, "core.batch");
        assert_eq!(p["steps"], json!([]));
        // Distance liée à une expression, sens inversé, nouveau nom : une seule étape.
        let mut edited = d.params.clone();
        edited["distance"] = json!("25 mm");
        edited["direction"] = json!("reverse");
        edited["name"] = json!("Base");
        let (op, p) = (d.translate)(&edited, host.doc()).expect("translate");
        let steps = host.undo_labels_len();
        host.execute(&op, p, ExecOptions::default()).expect("batch");
        assert_eq!(host.undo_labels_len(), steps + 1);
        let o = host.doc().by_name("Base").expect("renamed");
        assert_eq!(o.props.get("distance"), Some(&Value::Expr("25 mm".into())));
        assert_eq!(
            o.props.get("direction"),
            Some(&Value::Text("reverse".into()))
        );
    }

    #[test]
    fn adding_to_a_stored_selection_appends_references() {
        // R-807 : une arête de plus en modification devient un ajout de référence.
        let old = json!(["A"]);
        let new = json!(["B", "A", "C"]);
        let stored = Value::Json(json!([{"id": "A"}]));
        let steps = selection_steps("F", "edges", &stored, &old, &new).expect("steps");
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0]["params"]["add"], true);
        assert_eq!(steps[0]["params"]["edge"], "B");
        assert_eq!(steps[1]["params"]["edge"], "C");
        let steps = selection_steps(
            "F",
            "edges",
            &Value::Json(json!([{"id": "A"}, {"id": "B"}])),
            &json!(["A", "B"]),
            &json!(["C"]),
        )
        .expect("steps");
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0]["params"]["edge"], "C");
        assert_eq!(steps[1]["params"]["remove"], true);
    }

    trait UndoLen {
        fn undo_labels_len(&self) -> usize;
    }

    impl UndoLen for gustave_shell::DocumentHost {
        fn undo_labels_len(&self) -> usize {
            self.doc().undo_labels().len()
        }
    }
}
