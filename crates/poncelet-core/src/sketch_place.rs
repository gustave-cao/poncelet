//! Sketches with their own support (doc 17, E-10) and reusable sketch points (E-15).
//!
//! Conception (français) :
//! - Historiquement, une esquisse n'a pas de plan propre : la fonction qui l'utilise la
//!   place (`plane`, `face`, `plane_offset`). Une esquisse peut maintenant porter son
//!   **support** avec les mêmes propriétés (`plane` = `XY`/`XZ`/`YZ` ou plan de
//!   construction, ou `face` + `support` = face plane d'un corps par nom topologique
//!   persistant, et `plane_offset`). Poncelet remplace l'évaluateur des esquisses
//!   ([`PlacedSketchFeature`]) : il résout l'esquisse comme avant puis publie son repère
//!   (sortie `frame`), calculé comme celui d'une fonction (repère canonique de la face,
//!   déterministe). Une fonction sans placement propre prend celui de son esquisse ; une
//!   fonction qui garde le sien (documents existants) n'est pas touchée.
//! - Si la face d'appui bouge (paramètre modifié), le repère suit au recalcul ; si elle
//!   disparaît, l'esquisse passe « à réparer » avec les candidats (même mécanisme que les
//!   fonctions : `design.repair.list` / `design.repair`, clé `face`).
//! - Points réutilisables : chaque point d'une esquisse a un nom stable `<esquisse>/P<id>`
//!   (identifiant d'entité) ; [`sketch_points`] les liste avec leur rôle (isolé, centre,
//!   extrémité) et leur position 3D. Un perçage les prend comme positions avec une règle
//!   explicite ([`PointRule`]) ou une liste de points ; il les relit à chaque recalcul,
//!   si bien qu'il suit les modifications de l'esquisse.

use crate::feature::{Engine, plane_offset};
use crate::placement::{Frame, feature_frame};
use crate::profile::SketchPlane;
use gustave_document::Fault;
use gustave_document::{Document, EvalContext, Feature, Object, ObjectId, Outputs, Value};
use gustave_math::Point2;
use gustave_sketch::{EntityKind, PointId, Sketch};
use kernel_api::gustave_math::Point3;
use schemars::JsonSchema;
use serde::Serialize;

/// Kind of sketch objects.
pub use crate::feature::SKETCH_KIND;

/// `true` when a sketch (or a feature) carries its own placement (`plane` or `face`).
pub fn has_placement(o: &Object) -> bool {
    o.props.contains_key("plane") || o.props.contains_key("face")
}

/// Evaluator of `sketch.sketch` objects in Poncelet: the built-in sketch solver, plus the
/// `frame` output (origin, axes, normal) of a sketch that has its own support.
#[derive(Debug, Clone)]
pub struct PlacedSketchFeature {
    engine: Engine,
}

impl PlacedSketchFeature {
    /// Evaluator using the given shape cache (to resolve faces of bodies).
    pub fn new(cache: crate::ShapeCache) -> Self {
        Self {
            engine: Engine::with_cache(cache),
        }
    }
}

impl Default for PlacedSketchFeature {
    /// Evaluator using [`crate::ShapeCache::global`].
    fn default() -> Self {
        Self::new(crate::ShapeCache::global().clone())
    }
}

/// Records under `bypassed` the features in error that the body reference of `o`
/// (`target` of its chain, or its face `support`) walked past (revue R-801 : « calculée
/// sans … »). Nothing is written when there is none.
pub(crate) fn insert_bypassed(out: &mut Outputs, doc: &Document, o: &Object) {
    let start = crate::feature::chain_target(o).or_else(|| {
        o.props
            .contains_key("face")
            .then(|| crate::placement::support_of(o))
            .flatten()
    });
    let Some(start) = start else { return };
    let names = crate::feature::bypassed_failures(doc, start);
    if !names.is_empty() {
        out.insert(
            "bypassed".into(),
            Value::List(names.into_iter().map(Value::Text).collect()),
        );
    }
}

/// Frame of a sketch with its own support.
pub(crate) fn own_frame(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
) -> Result<Frame, Fault> {
    let offset = plane_offset(ctx, o)?;
    Ok(feature_frame(engine, ctx, o, offset, 0)?.0)
}

impl Feature for PlacedSketchFeature {
    fn kind(&self) -> &'static str {
        SKETCH_KIND
    }

    fn evaluate(&self, ctx: &EvalContext<'_>, object: &Object) -> Result<Outputs, Fault> {
        // Le support d'abord : une face perdue met l'esquisse « à réparer » même si la
        // géométrie 2D est correcte.
        let frame = if has_placement(object) {
            Some(own_frame(&self.engine, ctx, object)?)
        } else {
            None
        };
        // Arêtes projetées de la face d'appui : remises à la position actuelle de leur
        // arête avant la résolution (revue doc 19, R-102).
        let mut out = match (&frame, object.props.get("sketch")) {
            (Some(f), Some(Value::Json(j))) if object.props.contains_key("face") => {
                let mut sketch: Sketch = serde_json::from_value(j.clone())
                    .map_err(|e| Fault::from(format!("`sketch` is unreadable: {e}")))?;
                crate::sketch_refs::refresh_edge_refs(&self.engine, ctx, object, f, &mut sketch);
                gustave_features::SketchFeature.evaluate_sketch(ctx, object, sketch)?
            }
            _ => gustave_features::SketchFeature.evaluate(ctx, object)?,
        };
        if let Some(f) = frame {
            out.insert("frame".into(), Value::Json(f.to_json()));
        }
        insert_bypassed(&mut out, ctx.doc(), object);
        Ok(out)
    }

    fn passes_failed_input(
        &self,
        doc: &gustave_document::Document,
        object: &Object,
        input: gustave_document::ObjectId,
    ) -> bool {
        crate::feature::passes_failed_body(doc, object, input)
    }

    fn before_delete(
        &self,
        doc: &Document,
        object: &Object,
        plan: &mut gustave_document::DeletePlan,
    ) {
        gustave_features::SketchFeature.before_delete(doc, object, plan);
    }
}

/// Frame given by the profile sketch of a feature that has no placement of its own
/// (`None` when the feature has one, or the sketch has no support).
pub(crate) fn profile_frame(ctx: &EvalContext<'_>, o: &Object) -> Option<Frame> {
    if has_placement(o) {
        return None;
    }
    let Some(Value::Ref(sk)) = o.props.get("profile") else {
        return None;
    };
    match ctx.output(*sk, "frame") {
        Some(Value::Json(j)) => Frame::from_json(j),
        _ => None,
    }
}

/// Role of a sketch point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PointRole {
    /// A point used by no line, circle or arc.
    Isolated,
    /// Centre of a circle or an arc.
    Center,
    /// End point of a line or an arc.
    Endpoint,
}

/// A point of a sketch, as a persistent reference.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct SketchPoint {
    /// Entity id in the sketch.
    pub id: u32,
    /// Stable name: `<sketch>/P<id>`.
    pub name: String,
    /// Roles (a point may be the end of a line and the centre of an arc).
    pub roles: Vec<PointRole>,
    /// Belongs only to construction geometry (or is a construction point).
    pub construction: bool,
    /// Position in the sketch (mm, snapped to the 1 nm grid).
    pub uv: [f64; 2],
    /// Position in the part (mm).
    pub position: [f64; 3],
}

/// Which points of a sketch a hole uses.
///
/// Règle choisie (documentée dans le README) : par défaut les **points isolés** (points
/// posés exprès, comportement historique) ; `centers` = centres des cercles et des arcs ;
/// `isolated_and_centers` = les deux ; `all` = tous les points (y compris extrémités de
/// segments). Des points confondus ne comptent qu'une fois (le plus petit identifiant).
/// Une liste explicite d'identifiants garde les points qui existent encore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PointRule {
    /// Points used by no other entity (default).
    Isolated,
    /// Centres of circles and arcs.
    Centers,
    /// Isolated points and centres.
    IsolatedAndCenters,
    /// Every point.
    All,
    /// These point entities (those still present).
    Ids(Vec<u32>),
}

impl PointRule {
    /// Parses a rule name: `isolated`, `centers`, `isolated_and_centers`, `all`.
    pub fn parse(text: &str) -> Result<Self, String> {
        match text
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '-', '+'], "_")
            .as_str()
        {
            "" | "isolated" => Ok(Self::Isolated),
            "centers" | "centres" | "center" | "centre" => Ok(Self::Centers),
            "isolated_and_centers" | "isolated_centers" | "isolated_and_centres" => {
                Ok(Self::IsolatedAndCenters)
            }
            "all" => Ok(Self::All),
            other => Err(format!(
                "unknown sketch point rule `{other}` (isolated, centers, isolated_and_centers \
                 or all, or a list of point ids)"
            )),
        }
    }

    /// Reads the `sketch_points` property of a hole (absent: isolated points).
    pub(crate) fn of(o: &Object) -> Result<Self, String> {
        match o.props.get("sketch_points") {
            None => Ok(Self::Isolated),
            Some(Value::Text(t)) => Self::parse(t),
            Some(Value::List(items)) => items
                .iter()
                .map(|v| match v {
                    Value::Int(i) if *i >= 0 => u32::try_from(*i).map_err(|e| e.to_string()),
                    other => Err(format!(
                        "`sketch_points` lists point ids (integers), got {}",
                        other.type_name()
                    )),
                })
                .collect::<Result<Vec<_>, _>>()
                .map(Self::Ids),
            Some(other) => Err(format!(
                "`sketch_points` must be a rule name or a list of point ids, got {}",
                other.type_name()
            )),
        }
    }

    /// Whether the rule keeps the point `id` with these roles (before coincident points
    /// are merged).
    pub fn keeps(&self, id: u32, roles: &[PointRole]) -> bool {
        let isolated = roles.contains(&PointRole::Isolated);
        let center = roles.contains(&PointRole::Center);
        match self {
            Self::Isolated => isolated,
            Self::Centers => center,
            Self::IsolatedAndCenters => isolated || center,
            Self::All => true,
            Self::Ids(ids) => ids.contains(&id),
        }
    }

    /// Short description, for messages.
    pub fn describe(&self) -> String {
        match self {
            Self::Isolated => "isolated point".into(),
            Self::Centers => "circle or arc centre".into(),
            Self::IsolatedAndCenters => "isolated point or centre".into(),
            Self::All => "point".into(),
            Self::Ids(ids) => format!(
                "of the points {}",
                ids.iter()
                    .map(|i| format!("P{i}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
}

fn snap(v: f64) -> f64 {
    let r = (v / crate::SNAP).round() * crate::SNAP;
    if r == 0.0 { 0.0 } else { r }
}

/// Points of a solved sketch with their roles, in entity order (uv in sketch
/// coordinates, snapped).
pub(crate) fn solved_points(sk: &Sketch) -> Vec<(u32, Vec<PointRole>, bool, Point2)> {
    let mut roles: std::collections::BTreeMap<u32, (Vec<PointRole>, bool)> =
        std::collections::BTreeMap::new();
    for (_, e) in sk.entities().filter(|(_, e)| !e.is_external()) {
        let mut add = |p: PointId, r: PointRole| {
            let entry = roles.entry(p.0.0).or_insert((Vec::new(), true));
            if !entry.0.contains(&r) {
                entry.0.push(r);
            }
            entry.1 &= e.construction;
        };
        match e.kind {
            EntityKind::Point { .. } => {}
            EntityKind::Line { start, end } => {
                add(start, PointRole::Endpoint);
                add(end, PointRole::Endpoint);
            }
            EntityKind::Circle { center, .. } => add(center, PointRole::Center),
            EntityKind::Arc { center, start, end } => {
                add(center, PointRole::Center);
                add(start, PointRole::Endpoint);
                add(end, PointRole::Endpoint);
            }
        }
    }
    let mut out = Vec::new();
    for (id, e) in sk.entities() {
        // Références externes (origine, axes, arêtes projetées) : pas des points de
        // l'esquisse (revue doc 19, R-102).
        if e.is_external() {
            continue;
        }
        if !matches!(e.kind, EntityKind::Point { .. }) {
            continue;
        }
        let Ok(p) = sk.point(PointId(id)) else {
            continue;
        };
        let (mut r, cons) = roles
            .get(&id.0)
            .cloned()
            .unwrap_or((vec![PointRole::Isolated], false));
        r.sort_by_key(|x| *x as u8);
        out.push((
            id.0,
            r,
            e.construction || (cons && roles.contains_key(&id.0)),
            Point2::new(snap(p.x), snap(p.y)),
        ));
    }
    out
}

/// Points of a solved sketch kept by `rule` (coincident points once, lowest id first).
pub(crate) fn rule_points(sk: &Sketch, rule: &PointRule) -> Vec<(u32, Point2)> {
    let mut out: Vec<(u32, Point2)> = Vec::new();
    for (id, roles, _, p) in solved_points(sk) {
        if !rule.keeps(id, &roles) {
            continue;
        }
        if out.iter().any(|(_, q)| q.distance(p) <= 1e-6) {
            continue;
        }
        out.push((id, p));
    }
    out
}

/// Frame of a sketch for 3D display and point positions: its own support, else the
/// placement of the first feature using it, else `XY`.
pub fn display_frame(doc: &Document, sketch: ObjectId) -> Frame {
    crate::placement::sketch_frame(doc, sketch).unwrap_or(Frame::base(SketchPlane::XY, 0.0))
}

/// Points of a sketch as persistent references (`<sketch>/P<id>`), with their roles and
/// their position in the part, read from the last recompute of `doc`.
pub fn sketch_points(doc: &Document, sketch: ObjectId) -> Result<Vec<SketchPoint>, String> {
    let o = doc.get(sketch).ok_or("the sketch no longer exists")?;
    if o.kind != SKETCH_KIND {
        return Err(format!("`{}` is a {}, not a sketch", o.name, o.kind));
    }
    let solved: Sketch = match doc.outputs(sketch).and_then(|out| out.get("solved")) {
        Some(Value::Json(j)) => serde_json::from_value(j.clone())
            .map_err(|e| format!("sketch `{}` is unreadable: {e}", o.name))?,
        _ => {
            return Err(format!(
                "sketch `{}` has no solution (is it in error or suppressed?)",
                o.name
            ));
        }
    };
    let frame = display_frame(doc, sketch);
    let t = frame.transform();
    Ok(solved_points(&solved)
        .into_iter()
        .map(|(id, roles, construction, p)| {
            let w = t.apply_point(Point3::new(p.x, p.y, 0.0));
            SketchPoint {
                id,
                name: format!("{}/P{id}", o.name),
                roles,
                construction,
                uv: [p.x, p.y],
                position: [w.x, w.y, w.z],
            }
        })
        .collect())
}

/// Parses a point reference `P3`, `3` or `<sketch>/P3`; returns the sketch name (if
/// given) and the id.
pub fn parse_point_ref(text: &str) -> Result<(Option<String>, u32), String> {
    let t = text.trim();
    let (sketch, pt) = match t.rsplit_once('/') {
        Some((s, p)) => (Some(s.trim().to_string()), p.trim()),
        None => (None, t),
    };
    let digits = pt.strip_prefix(['P', 'p']).unwrap_or(pt);
    let id = digits
        .parse::<u32>()
        .map_err(|_| format!("`{text}` is not a sketch point (e.g. `Sketch1/P3`)"))?;
    Ok((sketch, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_refs_and_rules_parse() {
        assert_eq!(
            parse_point_ref("Sketch1/P3"),
            Ok((Some("Sketch1".into()), 3))
        );
        assert_eq!(parse_point_ref("p7"), Ok((None, 7)));
        assert_eq!(parse_point_ref("12"), Ok((None, 12)));
        assert!(parse_point_ref("Sketch1/E3").is_err());
        assert_eq!(PointRule::parse("centres"), Ok(PointRule::Centers));
        assert_eq!(
            PointRule::parse("isolated+centers"),
            Ok(PointRule::IsolatedAndCenters)
        );
        assert!(PointRule::parse("corners").is_err());
    }

    #[test]
    fn roles_and_rules_on_a_sketch() {
        let mut s = Sketch::new();
        let a = s.add_point(Point2::new(0.0, 0.0));
        let b = s.add_point(Point2::new(10.0, 0.0));
        s.add_line(a, b).expect("line");
        let c = s.add_point(Point2::new(5.0, 5.0));
        s.add_circle(c, 2.0).expect("circle");
        let iso = s.add_point(Point2::new(20.0, 3.0));
        // A second point on top of the first isolated one counts once.
        let _dup = s.add_point(Point2::new(20.0, 3.0));
        let pts = solved_points(&s);
        let role = |id: PointId| pts.iter().find(|p| p.0 == id.0.0).expect("pt").1.clone();
        assert_eq!(role(a), vec![PointRole::Endpoint]);
        assert_eq!(role(c), vec![PointRole::Center]);
        assert_eq!(role(iso), vec![PointRole::Isolated]);
        let ids = |r: PointRule| rule_points(&s, &r).iter().map(|p| p.0).collect::<Vec<_>>();
        assert_eq!(ids(PointRule::Isolated), vec![iso.0.0]);
        assert_eq!(ids(PointRule::Centers), vec![c.0.0]);
        assert_eq!(ids(PointRule::IsolatedAndCenters), vec![c.0.0, iso.0.0]);
        assert_eq!(ids(PointRule::All), vec![a.0.0, b.0.0, c.0.0, iso.0.0]);
        assert_eq!(ids(PointRule::Ids(vec![b.0.0, 99])), vec![b.0.0]);
    }
}
