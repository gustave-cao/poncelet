//! The `design.plane` operation: parameters, references captured from names, and the
//! redefinition of an existing plane in place (lot M1 of review doc 19, ADR-0034).
//!
//! Conception (français) : l'opération traduit des noms (faces, arêtes, sommets, points
//! d'esquisse, objets de construction) en propriétés persistantes, comme les autres
//! opérations `design.*`. `replace` redéfinit un plan existant **en place** (même
//! identifiant : les esquisses, extrusions et symétries qui s'y appuient le suivent),
//! en une étape d'annulation : c'est ce qu'utilise le dialogue de modification, qui
//! peut ainsi changer de méthode. Une référence dont le nom n'a pas changé garde sa
//! sélection enregistrée (signature géométrique et corps d'appui d'origine) : modifier
//! la distance d'un plan ne le recâble pas sur la pointe actuelle du corps, qui peut
//! dépendre de lui. [`plane_params`] fait le chemin inverse (propriétés → paramètres).

use crate::body::{bodies, find_body};
use crate::datum_plane::{SKETCH_POINT_TAG, VERTEX_TAG};
use crate::dressup::EdgeSelection;
use crate::feature_ops::{
    DatumCreated, add_checked, axis_ref, body_tip, capture_face, datum_created, plane_ref,
    selection_json,
};
use crate::ops::{expr_value, fail, new_name, recompute, shape};
use crate::placement::{PLANE_KIND, POINT_KIND};
use gustave_api::{OpError, Session};
use gustave_document::{Document, Object, ObjectId, ObjectState, Value};
use kernel_api::{EdgeId, VertexId};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value as Json, json};
use std::collections::HashSet;

/// Parameters of `design.plane`.
#[derive(Deserialize, JsonSchema, Default)]
pub(crate) struct PlaneParams {
    /// Name (generated when omitted: `Plane1`…). With `replace`, a new name renames it.
    #[serde(default)]
    pub name: Option<String>,
    /// `offset` (default: from `base` or `face`, by `distance`); `three_points`
    /// (`points`); `angle` (contains `axis` or the straight `edge`, at `angle` from
    /// `base` or the planar `face`); `tangent` (to the cylindrical or conical `face`, or
    /// to the arc / circle `curve` of `sketch`, along the generator given by `point` or
    /// `angle`); `edge_point` (contains the straight `edge` or the `axis`, through
    /// `point`); `midplane` (halfway between `face` or `base` and `face2` or `base2`);
    /// `normal_to_curve` (perpendicular to the `edge` or to the `curve` of `sketch`, at
    /// the point nearest to `point` or at `ratio` of its length).
    #[serde(default)]
    pub method: Option<String>,
    /// Base plane: `XY`, `XZ`, `YZ` or a construction plane name.
    #[serde(default)]
    pub base: Option<String>,
    /// Face (persistent name): planar for `offset`, `angle`, `midplane`; cylindrical
    /// or conical for `tangent`.
    #[serde(default)]
    pub face: Option<String>,
    /// Body holding `face` (default: the body that has it).
    #[serde(default)]
    pub body: Option<String>,
    /// Offset distance along the normal (`offset`): number (mm) or expression; default 0.
    #[serde(default)]
    pub distance: Option<Json>,
    /// Three points (`three_points`), each a point (see `point`).
    #[serde(default)]
    pub points: Vec<Json>,
    /// Axis (`angle`, `edge_point`): `X`, `Y`, `Z` or a construction axis.
    #[serde(default)]
    pub axis: Option<String>,
    /// Angle: from the base plane (`angle`, number in degrees or expression), or position
    /// of the generator about the axis (`tangent`, from the x axis of the sketch or of
    /// the canonical frame across the face axis).
    #[serde(default)]
    pub angle: Option<Json>,
    /// Straight edge (`angle`, `edge_point`) or any edge (`normal_to_curve`), by
    /// persistent name (see design.edge.list).
    #[serde(default)]
    pub edge: Option<String>,
    /// Body holding `edge` (default: the latest body that has it).
    #[serde(default)]
    pub edge_body: Option<String>,
    /// Second planar face (`midplane`).
    #[serde(default)]
    pub face2: Option<String>,
    /// Body holding `face2` (default: the body that has it).
    #[serde(default)]
    pub body2: Option<String>,
    /// Second plane (`midplane`): `XY`, `XZ`, `YZ` or a construction plane name.
    #[serde(default)]
    pub base2: Option<String>,
    /// A point: `[x, y, z]` in mm (fixed), a construction point name, a sketch point
    /// (`Sketch1/P3`, follows the sketch) or a vertex (`{"vertex": name, "body": …}`,
    /// or the vertex name, joined faces with `&`).
    #[serde(default)]
    pub point: Option<Json>,
    /// Sketch holding `curve` (`tangent`, `normal_to_curve`).
    #[serde(default)]
    pub sketch: Option<String>,
    /// Curve of `sketch`: `E5`, `Sketch1/E5` or the entity number.
    #[serde(default)]
    pub curve: Option<Json>,
    /// Position along the curve (`normal_to_curve`) when no `point` is given: 0 at its
    /// start, 1 at its end (number or expression); default 0.
    #[serde(default)]
    pub ratio: Option<Json>,
    /// Reverse the normal.
    #[serde(default)]
    pub flip: bool,
    /// Redefine this existing construction plane in place (same object: what is built
    /// on it follows) instead of creating one.
    #[serde(default)]
    pub replace: Option<String>,
}

/// Objects depending (transitively) on `id`, and `id` itself.
fn downstream(doc: &Document, id: ObjectId) -> HashSet<ObjectId> {
    let mut seen = HashSet::from([id]);
    let mut todo = vec![id];
    while let Some(x) = todo.pop() {
        for d in doc.dependants(x) {
            if seen.insert(d) {
                todo.push(d);
            }
        }
    }
    seen
}

/// Context of the references: the plane redefined (its stored properties, and the
/// objects that may not be referenced since they depend on it).
struct Refs<'a> {
    previous: Option<&'a Object>,
    avoid: HashSet<ObjectId>,
}

impl Refs<'_> {
    /// Stored selection `key` of the previous definition when it still names `name`.
    fn kept(&self, key: &str, name: &str) -> Option<Value> {
        let v = self.previous?.props.get(key)?;
        let Value::Json(j) = v else { return None };
        let sels: Vec<EdgeSelection> = serde_json::from_value(j.clone()).ok()?;
        (sels.len() == 1 && sels[0].id == name.trim()).then(|| v.clone())
    }

    fn kept_ref(&self, key: &str) -> Option<Value> {
        self.previous?.props.get(key).cloned()
    }

    /// Tip of `body`, stepped back below the plane being redefined.
    fn tip(&self, s: &Session, body: &str) -> Result<ObjectId, OpError> {
        let mut tip = body_tip(s, body)?;
        while self.avoid.contains(&tip) {
            tip = s
                .doc
                .get(tip)
                .and_then(crate::feature::chain_target)
                .ok_or_else(|| {
                    fail(format!(
                        "body `{body}` is built on this plane: it cannot define it"
                    ))
                })?;
        }
        Ok(tip)
    }

    /// Candidate tips: the given body, else every body (latest first).
    fn tips(&self, s: &Session, body: Option<&str>) -> Result<Vec<ObjectId>, OpError> {
        match body {
            Some(b) => Ok(vec![self.tip(s, b)?]),
            None => Ok(bodies(&s.doc)
                .iter()
                .rev()
                .filter_map(|b| self.tip(s, &b.name).ok())
                .collect()),
        }
    }
}

/// Face stored under `key`, its body under `support_key`.
fn face_props(
    s: &mut Session,
    refs: &Refs<'_>,
    mut o: Object,
    (key, support_key): (&str, &str),
    face: &str,
    body: Option<&str>,
) -> Result<Object, OpError> {
    if let (Some(sel), Some(sup)) = (refs.kept(key, face), refs.kept_ref(support_key)) {
        return Ok(o.with(key, sel).with(support_key, sup));
    }
    let default = match body {
        Some(b) => Some(refs.tip(s, b)?),
        None => None,
    };
    let (support, sel) = capture_face(s, None, default, face)?;
    if refs.avoid.contains(&support) {
        return Err(fail(format!(
            "face `{face}` belongs to a feature built on this plane: it cannot define it"
        )));
    }
    o = o
        .with(key, selection_json(&[sel])?)
        .with(support_key, Value::Ref(support));
    Ok(o)
}

/// Edge stored under `edge`, its body under `edge_support`.
fn edge_props(
    s: &mut Session,
    refs: &Refs<'_>,
    o: Object,
    edge: &str,
    body: Option<&str>,
) -> Result<Object, OpError> {
    if let (Some(sel), Some(sup)) = (refs.kept("edge", edge), refs.kept_ref("edge_support")) {
        return Ok(o.with("edge", sel).with("edge_support", sup));
    }
    let id: EdgeId = edge.trim().parse().map_err(fail)?;
    for tip in refs.tips(s, body)? {
        let built = shape(s, tip)?;
        let topo = built.solid.topology();
        if let Some(d) = topo.edges.iter().find(|e| e.descriptor.id == id) {
            let sel = EdgeSelection::edge(&d.descriptor);
            return Ok(o
                .with("edge", selection_json(&[sel])?)
                .with("edge_support", Value::Ref(tip)));
        }
    }
    Err(fail(format!(
        "no edge `{id}` (list them with design.edge.list)"
    )))
}

/// A vertex reference `["vertex", @body, [selection]]`.
fn vertex_value(
    s: &mut Session,
    refs: &Refs<'_>,
    name: &str,
    body: Option<&str>,
) -> Result<Value, OpError> {
    let id: VertexId = name.trim().parse().map_err(fail)?;
    for tip in refs.tips(s, body)? {
        let built = shape(s, tip)?;
        let topo = built.solid.topology();
        if let Some(d) = topo.vertices.iter().find(|v| v.descriptor.id == id) {
            let sel = crate::datum::vertex_selection(&d.descriptor);
            return Ok(Value::List(vec![
                Value::Text(VERTEX_TAG.into()),
                Value::Ref(tip),
                selection_json(&[sel])?,
            ]));
        }
    }
    Err(fail(format!(
        "no vertex `{id}` (list them with design.vertex.list)"
    )))
}

/// Stored form of a point parameter (see [`PlaneParams::point`]).
fn point_param(s: &mut Session, refs: &Refs<'_>, v: &Json, what: &str) -> Result<Value, OpError> {
    match v {
        Json::Array(a) if a.len() == 3 && a.iter().all(Json::is_number) => {
            Ok(Value::Json(v.clone()))
        }
        Json::Object(m) => {
            let name = m
                .get("vertex")
                .and_then(Json::as_str)
                .ok_or_else(|| fail(format!("`{what}`: a vertex is {{\"vertex\": name}}")))?;
            let body = m.get("body").and_then(Json::as_str);
            // Sommet inchangé d'une redéfinition : sa référence enregistrée.
            if let Some(prev) = refs.previous.map(|p| &p.props) {
                for stored in prev.values().flat_map(|v| match v {
                    Value::List(l) if l.first() == Some(&Value::Text(VERTEX_TAG.into())) => {
                        vec![v]
                    }
                    Value::List(l) => l.iter().collect(),
                    _ => Vec::new(),
                }) {
                    if let Value::List(l) = stored
                        && let [Value::Text(t), _, Value::Json(j)] = l.as_slice()
                        && t == VERTEX_TAG
                        && j[0]["id"].as_str() == Some(name.trim())
                    {
                        return Ok(stored.clone());
                    }
                }
            }
            vertex_value(s, refs, name, body)
        }
        Json::String(t) => {
            let t = t.trim();
            if let Some(o) = s.doc.by_name(t) {
                if o.kind != POINT_KIND {
                    return Err(fail(format!(
                        "`{what}`: `{t}` is a {}, not a construction point",
                        o.kind
                    )));
                }
                return Ok(Value::Ref(o.id));
            }
            if let Ok((Some(sk), id)) = crate::sketch_place::parse_point_ref(t) {
                let sk = crate::ops::sketch_id(s, &sk)?;
                return Ok(Value::List(vec![
                    Value::Text(SKETCH_POINT_TAG.into()),
                    Value::Ref(sk),
                    Value::Int(i64::from(id)),
                ]));
            }
            if t.contains('&') {
                return vertex_value(s, refs, t, None);
            }
            Err(fail(format!(
                "`{what}`: `{t}` is neither a construction point, a sketch point \
                 (`Sketch1/P3`) nor a vertex"
            )))
        }
        _ => Err(fail(format!(
            "`{what}`: a point is [x, y, z] in mm, a construction point, `Sketch1/P3` or a \
             vertex"
        ))),
    }
}

/// `sketch` + `curve` properties.
fn curve_props(
    s: &Session,
    mut o: Object,
    sketch: Option<&str>,
    curve: Option<&Json>,
) -> Result<Object, OpError> {
    let curve = curve.ok_or_else(|| {
        crate::ops::missing_value(
            "curve",
            "missing `curve` (a curve of the sketch, e.g. `E3`)",
        )
    })?;
    let (sk_name, id) = match curve {
        Json::Number(n) => (None, n.as_u64()),
        Json::String(t) => {
            let t = t.trim();
            let (sk, e) = match t.rsplit_once('/') {
                Some((a, b)) => (Some(a.trim().to_string()), b.trim()),
                None => (None, t),
            };
            (
                sk,
                e.strip_prefix(['E', 'e']).unwrap_or(e).parse::<u64>().ok(),
            )
        }
        _ => (None, None),
    };
    let id = id.ok_or_else(|| {
        fail(format!(
            "`curve`: `{curve}` is not a sketch curve (e.g. `E3`)"
        ))
    })?;
    let sk_name = sketch.map(str::to_string).or(sk_name).ok_or_else(|| {
        crate::ops::missing_value("sketch", "missing `sketch` (the sketch holding `curve`)")
    })?;
    let sk = crate::ops::sketch_id(s, &sk_name)?;
    o = o
        .with("sketch", Value::Ref(sk))
        .with("curve", Value::Int(i64::try_from(id).map_err(fail)?));
    Ok(o)
}

fn point_prop(
    s: &mut Session,
    refs: &Refs<'_>,
    o: Object,
    p: &PlaneParams,
    required: bool,
) -> Result<Object, OpError> {
    match &p.point {
        Some(v) if !v.is_null() => Ok(o.with("point", point_param(s, refs, v, "point")?)),
        _ if required => Err(crate::ops::missing_value(
            "point",
            "missing `point` (a point, a sketch point or a vertex)",
        )),
        _ => Ok(o),
    }
}

/// Builds (or redefines) a construction plane.
pub(crate) fn run(s: &mut Session, p: PlaneParams) -> Result<DatumCreated, OpError> {
    recompute(s);
    let previous = match &p.replace {
        Some(n) => {
            let o = s.doc.resolve(n.trim())?.clone();
            if o.kind != PLANE_KIND {
                return Err(fail(format!(
                    "`replace`: `{n}` is a {}, not a construction plane",
                    o.kind
                )));
            }
            Some(o)
        }
        None => None,
    };
    let avoid = previous
        .as_ref()
        .map(|o| downstream(&s.doc, o.id))
        .unwrap_or_default();
    let refs = Refs {
        previous: previous.as_ref(),
        avoid,
    };
    let name = match &previous {
        Some(o) => o.name.clone(),
        None => new_name(s, p.name.clone(), "Plane")?,
    };
    let method = p
        .method
        .clone()
        .unwrap_or_else(|| "offset".into())
        .trim()
        .to_ascii_lowercase();
    let mut o = Object::new(PLANE_KIND, name.clone()).with("method", Value::Text(method.clone()));
    match method.as_str() {
        "offset" => {
            if let Some(f) = text(&p.face) {
                o = face_props(s, &refs, o, ("face", "support"), f, text(&p.body))?;
            } else {
                let b = text(&p.base).unwrap_or("XY");
                o = o.with("base", plane_ref(s, b, "base")?);
            }
            if let Some(d) = &p.distance {
                o = o.with("distance", expr_value(d, "distance", "mm")?);
            }
        }
        "three_points" => {
            if p.points.len() != 3 {
                return Err(fail("`three_points` needs exactly 3 `points`"));
            }
            let mut pts = Vec::new();
            for v in &p.points {
                pts.push(point_param(s, &refs, v, "points")?);
            }
            o = o.with("points", Value::List(pts));
        }
        "angle" => {
            if let Some(f) = text(&p.face) {
                o = face_props(s, &refs, o, ("face", "support"), f, text(&p.body))?;
            } else {
                let b = text(&p.base).unwrap_or("XY");
                o = o.with("base", plane_ref(s, b, "base")?);
            }
            o = hinge(s, &refs, o, &p)?;
            let ang = p
                .angle
                .as_ref()
                .ok_or_else(|| crate::ops::missing_value("angle", "missing `angle`"))?;
            o = o.with("angle", expr_value(ang, "angle", "deg")?);
        }
        "tangent" => {
            if let Some(f) = text(&p.face) {
                o = face_props(s, &refs, o, ("face", "support"), f, text(&p.body))?;
            } else {
                o = curve_props(s, o, text(&p.sketch), p.curve.as_ref())?;
            }
            o = point_prop(s, &refs, o, &p, false)?;
            if o.props.get("point").is_none()
                && let Some(a) = &p.angle
            {
                o = o.with("angle", expr_value(a, "angle", "deg")?);
            }
        }
        "edge_point" => {
            o = hinge(s, &refs, o, &p)?;
            o = point_prop(s, &refs, o, &p, true)?;
        }
        "midplane" => {
            match (text(&p.face), text(&p.base)) {
                (Some(f), _) => o = face_props(s, &refs, o, ("face", "support"), f, text(&p.body))?,
                (None, Some(b)) => o = o.with("base", plane_ref(s, b, "base")?),
                (None, None) => {
                    return Err(crate::ops::missing_value(
                        "face",
                        "missing the first side (`face` or `base`)",
                    ));
                }
            }
            match (text(&p.face2), text(&p.base2)) {
                (Some(f), _) => {
                    o = face_props(s, &refs, o, ("face2", "support2"), f, text(&p.body2))?
                }
                (None, Some(b)) => o = o.with("base2", plane_ref(s, b, "base2")?),
                (None, None) => {
                    return Err(crate::ops::missing_value(
                        "face2",
                        "missing the second side (`face2` or `base2`)",
                    ));
                }
            }
        }
        "normal_to_curve" => {
            if let Some(e) = text(&p.edge) {
                o = edge_props(s, &refs, o, e, text(&p.edge_body))?;
            } else {
                o = curve_props(s, o, text(&p.sketch), p.curve.as_ref())?;
            }
            o = point_prop(s, &refs, o, &p, false)?;
            if o.props.get("point").is_none()
                && let Some(r) = p.ratio.as_ref().filter(|r| !r.is_null())
            {
                o = o.with("ratio", expr_value(r, "ratio", "")?);
            }
        }
        other => {
            return Err(fail(format!(
                "unknown plane method `{other}` (expected {})",
                crate::datum_plane::PLANE_METHODS.join(", ")
            )));
        }
    }
    if p.flip {
        o = o.with("flip", Value::Bool(true));
    }
    let id = match &previous {
        None => add_checked(s, o, format!("Plane {name}"))?,
        Some(prev) => {
            let new_name = text(&p.name)
                .filter(|n| *n != prev.name)
                .map(str::to_string);
            redefine(s, prev, o, new_name)?
        }
    };
    Ok(datum_created(s, id))
}

/// Axis or straight edge of `angle` / `edge_point`.
fn hinge(s: &mut Session, refs: &Refs<'_>, o: Object, p: &PlaneParams) -> Result<Object, OpError> {
    if let Some(e) = text(&p.edge) {
        return edge_props(s, refs, o, e, text(&p.edge_body));
    }
    let a = text(&p.axis).ok_or_else(|| {
        crate::ops::missing_value("axis", "missing `axis` (or a straight `edge`)")
    })?;
    Ok(o.with("axis", axis_ref(s, a, "axis")?))
}

fn text(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|t| !t.is_empty())
}

/// Properties kept by a redefinition (not part of the definition of the plane).
const KEPT_KEYS: &[&str] = &["hidden", "comment"];

/// Replaces the definition of `prev` by the properties of `o` (one undo step).
fn redefine(
    s: &mut Session,
    prev: &Object,
    o: Object,
    rename: Option<String>,
) -> Result<ObjectId, OpError> {
    let id = prev.id;
    let unchanged = prev
        .props
        .iter()
        .filter(|(k, _)| !KEPT_KEYS.contains(&k.as_str()))
        .all(|(k, v)| o.props.get(k) == Some(v))
        && o.props.keys().all(|k| prev.props.contains_key(k));
    if unchanged && rename.is_none() {
        // Rien à changer : pas d'étape d'annulation vide.
        return Ok(id);
    }
    let label = format!("Modifier {}", prev.name);
    let origin = s.origin.clone();
    let features = &s.features;
    s.doc.group(label.clone(), origin.clone(), |doc| {
        doc.transact(label, origin, |t| {
            for k in prev.props.keys() {
                if !o.props.contains_key(k) && !KEPT_KEYS.contains(&k.as_str()) {
                    t.set(id, k, None)?;
                }
            }
            for (k, v) in &o.props {
                if prev.props.get(k) != Some(v) {
                    t.set(id, k, Some(v.clone()))?;
                }
            }
            if let Some(n) = &rename {
                t.rename(id, n)?;
            }
            Ok::<_, OpError>(())
        })?;
        doc.recompute(features);
        match doc.state(id) {
            ObjectState::Error(m) | ObjectState::Blocked(m) => Err(fail(m)),
            _ => Ok(()),
        }
    })?;
    Ok(id)
}

// ------------------------------------------------------------------- prefill

fn name_of(doc: &Document, id: ObjectId) -> Option<String> {
    doc.get(id).map(|o| o.name.clone())
}

fn body_of(doc: &Document, v: Option<&Value>) -> Option<String> {
    let Some(Value::Ref(id)) = v else { return None };
    let n = name_of(doc, *id)?;
    Some(find_body(doc, &n).map(|b| b.name).unwrap_or(n))
}

fn selection_name(v: Option<&Value>) -> Option<String> {
    let Some(Value::Json(j)) = v else { return None };
    j.get(0)?.get("id")?.as_str().map(String::from)
}

fn expr_text(v: &Value) -> Json {
    match v {
        Value::Quantity(q) => json!(q.to_string()),
        Value::Expr(e) | Value::Text(e) => json!(e),
        Value::Real(r) => json!(r),
        Value::Int(i) => json!(i),
        _ => Json::Null,
    }
}

fn plane_text(doc: &Document, v: &Value) -> Option<String> {
    match v {
        Value::Text(t) => Some(t.clone()),
        Value::Ref(id) => name_of(doc, *id),
        _ => None,
    }
}

/// Parameter form of a stored point (inverse of the operation).
pub fn point_json(doc: &Document, v: &Value) -> Json {
    match v {
        Value::Json(j) => j.clone(),
        Value::Ref(id) => name_of(doc, *id).map_or(Json::Null, Json::String),
        Value::List(l) => match l.as_slice() {
            [Value::Text(t), Value::Ref(sk), Value::Int(i)] if t == SKETCH_POINT_TAG => {
                name_of(doc, *sk).map_or(Json::Null, |n| json!(format!("{n}/P{i}")))
            }
            [Value::Text(t), b @ Value::Ref(_), sel] if t == VERTEX_TAG => {
                json!({"vertex": selection_name(Some(sel)), "body": body_of(doc, Some(b))})
            }
            _ => Json::Null,
        },
        _ => Json::Null,
    }
}

/// Parameters of `design.plane` that define the existing plane `name` (its dialog
/// pre-fill; with `replace` they redefine it identically). `None` when `name` is not a
/// construction plane.
pub fn plane_params(doc: &Document, name: &str) -> Option<Json> {
    let o = doc.by_name(name)?;
    if o.kind != PLANE_KIND {
        return None;
    }
    let mut m = serde_json::Map::new();
    m.insert("name".into(), json!(o.name));
    let get = |k: &str| o.props.get(k);
    m.insert(
        "method".into(),
        json!(match get("method") {
            Some(Value::Text(t)) => t.clone(),
            _ => "offset".into(),
        }),
    );
    for (k, body_key, support) in [
        ("face", "body", "support"),
        ("face2", "body2", "support2"),
        ("edge", "edge_body", "edge_support"),
    ] {
        if let Some(n) = selection_name(get(k)) {
            m.insert(k.into(), json!(n));
            if let Some(b) = body_of(doc, get(support)) {
                m.insert(body_key.into(), json!(b));
            }
        }
    }
    for k in ["base", "base2", "axis"] {
        if let Some(t) = get(k).and_then(|v| plane_text(doc, v)) {
            m.insert(k.into(), json!(t));
        }
    }
    for k in ["distance", "angle", "ratio"] {
        if let Some(v) = get(k) {
            m.insert(k.into(), expr_text(v));
        }
    }
    if let Some(Value::List(l)) = get("points") {
        m.insert(
            "points".into(),
            Json::Array(l.iter().map(|v| point_json(doc, v)).collect()),
        );
    }
    if let Some(v) = get("point") {
        m.insert("point".into(), point_json(doc, v));
    }
    if let Some(Value::Ref(sk)) = get("sketch") {
        m.insert(
            "sketch".into(),
            name_of(doc, *sk).map_or(Json::Null, Json::String),
        );
    }
    if let Some(Value::Int(i)) = get("curve") {
        m.insert("curve".into(), json!(format!("E{i}")));
    }
    if matches!(get("flip"), Some(Value::Bool(true))) {
        m.insert("flip".into(), json!(true));
    }
    Some(Json::Object(m))
}
