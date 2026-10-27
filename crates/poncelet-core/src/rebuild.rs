//! Suppression avec reconstruction (doc 17, E-50 ; ADR 0019) : `design.remove` et sa
//! requête à blanc `design.remove.impact`.
//!
//! Une suppression est toujours possible. Mode `rebuild` (défaut), règles appliquées
//! dans cet ordre, en une seule étape d'annulation :
//!
//! 1. références directes à un objet supprimé :
//!    - suivant de chaîne (`target`) ou autre référence à une version de corps : relié à
//!      la version précédente du corps ; si l'objet supprimé commençait le corps, la
//!      première extrusion ou révolution `join` qui suit commence un nouveau corps, les
//!      fonctions intermédiaires sont désactivées ;
//!    - listes (`seeds`…) : l'élément est retiré, la fonction désactivée si la liste
//!      devient vide ;
//!    - autre référence (profil, plan d'esquisse, esquisse d'un perçage…) : la propriété
//!      est retirée et la fonction désactivée ;
//!    - expressions (`Extrude1.distance`, `Sketch1.dim_3`) : la valeur actuelle est
//!      écrite à la place (littéral avec unité) ;
//! 2. entités d'esquisse : les courbes qui utilisent un point supprimé et les points
//!    devenus orphelins partent avec, les cotes des contraintes retirées aussi ; un
//!    perçage perd seulement les positions disparues, un point de construction posé sur
//!    un point disparu est désactivé ;
//! 3. reconstruction : tant qu'une fonction saine avant la suppression est en erreur, la
//!    première (ordre du document) est traitée : extrusion ou révolution dont le profil
//!    a des courbes ouvertes → on garde les contours fermés (`contours = "closed"`) ;
//!    références persistantes perdues → congés, chanfreins et coques gardent celles qui
//!    se résolvent encore, une référence perdue est reconnectée quand un seul candidat
//!    partage sa lignée ; sinon la fonction est désactivée (`disabled_reason` dit
//!    pourquoi, `design.repair.list` la montre, `design.repair` la répare et la réactive).
//!
//! Une fonction désactivée est transparente dans la chaîne de son corps : rien d'autre
//! ne casse. Mode `cascade` : tout ce que `rebuild` désactiverait ou amputerait est
//! supprimé aussi, jusqu'au point fixe (les paramètres et les utilisateurs d'expressions
//! seulement reçoivent la valeur, ils ne sont pas supprimés).

use crate::bodyops::HOLE_KIND;
use crate::codes;
use crate::dressup_ops::{auto_repair, reference_keys};
use crate::feature::{
    EXTRUDE_KIND, Operation, REVOLVE_KIND, SKETCH_KIND, chain_target, is_design_kind, operation_of,
};
use crate::ops::{fail, recompute};
use crate::placement::POINT_KIND;
use crate::sketch_place::{PointRule, rule_points};
use gustave_api::{OpError, Registry, Risk, Session, TypedOp};
use gustave_document::{
    Document, EvalContext, Fault, ObjectId, ObjectState, Transaction, Value, inline_references,
};
use gustave_sketch::{EntityId, Sketch};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Property telling why `design.remove` disabled a feature (English text; meaningful
/// while the feature is suppressed). Its structured form is [`DISABLED_FAULT`].
pub const DISABLED_REASON: &str = "disabled_reason";

/// Property holding the [`Fault`] (code, parameters, message) of a feature disabled by
/// `design.remove` (json; ADR-0021). Read it with [`disabled_fault`].
pub const DISABLED_FAULT: &str = "disabled_fault";

/// Why `design.remove` disabled `o` (`None` when it is not disabled that way): the
/// stored [`DISABLED_FAULT`], or, for documents written before it existed, the
/// [`DISABLED_REASON`] text classified once for compatibility.
pub fn disabled_fault(o: &gustave_document::Object) -> Option<Fault> {
    if !o.suppressed {
        return None;
    }
    if let Some(Value::Json(j)) = o.props.get(DISABLED_FAULT)
        && let Ok(f) = serde_json::from_value::<Fault>(j.clone())
    {
        return Some(f);
    }
    match o.props.get(DISABLED_REASON) {
        Some(Value::Text(t)) => Some(legacy_disabled_fault(t)),
        _ => None,
    }
}

/// Compatibility only (documents written before [`DISABLED_FAULT`]): the code of an old
/// `disabled_reason` text. The only place where an English text is read, and only to
/// open older files (ADR-0021).
fn legacy_disabled_fault(text: &str) -> Fault {
    // compat: textes anglais des versions antérieures à l'ADR-0021.
    if text.starts_with("needs repair:") {
        return Fault::new(codes::NEEDS_REPAIR, text);
    }
    // compat: textes anglais des versions antérieures à l'ADR-0021.
    let input = text
        .strip_prefix("it uses `")
        .and_then(|r| r.strip_suffix("`, which is disabled"));
    match input {
        Some(n) => uses_disabled(n),
        None => Fault::generic(text),
    }
}

/// What happens to an object when another one is deleted (most severe last).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Recomputed with its inputs changed; its definition is untouched.
    Rebuilt,
    /// An expression used the deleted object: its current value was written instead.
    ValueInlined,
    /// Re-attached to the previous version of the body, or a lost reference reconnected
    /// to its only candidate.
    Reconnected,
    /// Part of its input was dropped (open contours, lost edges, lost hole positions,
    /// seeds), the rest kept.
    ReferencesDropped,
    /// Disabled until repaired: a persistent reference is lost (see design.repair).
    ToRepair,
    /// Disabled: nothing usable is left of its input (`disabled_reason`).
    Disabled,
    /// Deleted.
    Deleted,
}

impl Outcome {
    /// Outcomes that `cascade` turns into a deletion.
    fn is_casualty(self) -> bool {
        matches!(
            self,
            Outcome::ReferencesDropped | Outcome::ToRepair | Outcome::Disabled
        )
    }
}

/// Deletion mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum RemoveMode {
    /// Keep and rebuild the dependants (default).
    #[default]
    Rebuild,
    /// Delete the dependants that would not survive intact as well.
    Cascade,
}

/// Effect of a deletion on one object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Impact {
    /// Object name (before the deletion).
    pub name: String,
    /// Object kind.
    pub kind: String,
    /// What happens to it.
    pub outcome: Outcome,
    /// Why, in plain words (English).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// Why, structured (ADR-0021): one fault per reason with a code (`remove.*` notes,
    /// or the error that disables the object) and its parameters, for an interface to
    /// word its own text. Reasons without a code are left out (see `detail`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<Fault>,
}

/// Result of `design.remove` (or one mode of `design.remove.impact`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RemoveReport {
    /// Mode used.
    pub mode: RemoveMode,
    /// Objects deleted (document order).
    pub removed: Vec<String>,
    /// Sketch entities deleted (ids, with the curves and orphan points that went with
    /// them).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entities: Vec<u32>,
    /// Every other object affected, in document order.
    pub impacts: Vec<Impact>,
    /// Features disabled until repaired.
    pub to_repair: usize,
    /// Features disabled.
    pub disabled: usize,
    /// One sentence for the confirmation dialog.
    pub summary: String,
}

/// What to delete: objects and/or entities of one sketch.
#[derive(Debug, Clone, Default)]
pub(crate) struct Removal {
    objects: Vec<ObjectId>,
    entities: Option<(ObjectId, Vec<u32>)>,
    /// Constraints (dimensions included) of the sketch of `entities`, deleted with them
    /// (revue doc 19, R-121).
    constraints: Vec<u32>,
}

/// Outcomes gathered during a deletion, by object.
struct Recorder {
    order: HashMap<ObjectId, usize>,
    names: HashMap<ObjectId, (String, String)>,
    items: HashMap<ObjectId, (Outcome, Vec<Fault>)>,
}

impl Recorder {
    fn new(doc: &Document) -> Self {
        Self {
            order: doc.objects().enumerate().map(|(i, o)| (o.id, i)).collect(),
            names: doc
                .objects()
                .map(|o| (o.id, (o.name.clone(), o.kind.clone())))
                .collect(),
            items: HashMap::new(),
        }
    }

    fn note(&mut self, id: ObjectId, outcome: Outcome, detail: impl Into<Fault>) {
        let detail = detail.into();
        let e = self.items.entry(id).or_insert((outcome, Vec::new()));
        e.0 = e.0.max(outcome);
        if !detail.message.is_empty() && !e.1.contains(&detail) {
            e.1.push(detail);
        }
    }

    fn name(&self, id: ObjectId) -> String {
        self.names.get(&id).map(|n| n.0.clone()).unwrap_or_default()
    }

    /// Recorded objects in document order.
    fn sorted(&self) -> Vec<(ObjectId, Outcome, String, Vec<Fault>)> {
        let mut v: Vec<_> = self
            .items
            .iter()
            .map(|(id, (o, d))| {
                let text: Vec<&str> = d.iter().map(|f| f.message.as_str()).collect();
                let coded: Vec<Fault> = d
                    .iter()
                    .filter(|f| !f.is(gustave_document::codes::GENERIC))
                    .cloned()
                    .collect();
                (*id, *o, text.join("; "), coded)
            })
            .collect();
        v.sort_by_key(|(id, ..)| self.order.get(id).copied().unwrap_or(usize::MAX));
        v
    }
}

/// Internal result: the report plus outcomes by id (for `cascade`).
struct Outcomes {
    report: RemoveReport,
    by_id: Vec<(ObjectId, Outcome, String, Vec<Fault>)>,
}

/// Why a feature is disabled only because it uses `name` (design.repair re-enables it
/// with `name`): [`codes::INPUT_DISABLED`], parameter `input`.
pub(crate) fn uses_disabled(name: &str) -> Fault {
    Fault::new(
        codes::INPUT_DISABLED,
        format!("it uses `{name}`, which is disabled"),
    )
    .with("input", name)
}

/// Outcome of a feature disabled with `fault`: to repair when a reference is lost.
fn disabled_outcome(fault: &Fault) -> Outcome {
    if fault.is(codes::NEEDS_REPAIR) {
        Outcome::ToRepair
    } else {
        Outcome::Disabled
    }
}

fn text(v: Option<&Value>) -> Option<&str> {
    match v {
        Some(Value::Text(t)) => Some(t),
        _ => None,
    }
}

/// Extrusion or revolution that may start its own body (`join` or `new`).
fn promotable(o: &gustave_document::Object) -> bool {
    (o.kind == EXTRUDE_KIND || o.kind == REVOLVE_KIND)
        && matches!(operation_of(o), Ok(Operation::Join | Operation::New))
}

/// Property edits making a feature start its own body: no target, operation `new` —
/// or still `auto` (lot K1: without a target it starts a body, and its merged bodies
/// are dropped), so that the choice of the user stays.
fn promote_edits(o: &gustave_document::Object) -> Vec<(String, Option<Value>)> {
    if crate::feature::requested_operation(o) == Ok(Operation::Auto) {
        vec![
            ("target".into(), None),
            (crate::feature::MERGE_KEY.into(), None),
        ]
    } else {
        vec![
            ("target".into(), None),
            ("operation".into(), Some(Value::Text("new".into()))),
        ]
    }
}

fn disable(t: &mut Transaction<'_>, id: ObjectId, reason: &Fault) -> Result<(), OpError> {
    t.set_suppressed(id, true)?;
    t.set(
        id,
        DISABLED_REASON,
        Some(Value::Text(reason.message.clone())),
    )?;
    t.set(
        id,
        DISABLED_FAULT,
        Some(Value::Json(serde_json::to_value(reason).map_err(fail)?)),
    )?;
    Ok(())
}

/// Entity ids to delete: the given ones, the curves using a deleted point, then the
/// points no curve uses any more.
fn entity_closure(sk: &Sketch, ids: &[u32]) -> Result<BTreeSet<u32>, String> {
    for id in ids {
        if sk.entity(EntityId(*id)).is_none() {
            return Err(format!("the sketch has no entity {id}"));
        }
    }
    let mut gone: BTreeSet<u32> = ids.iter().copied().collect();
    loop {
        let more: Vec<u32> = sk
            .entities()
            .filter(|(id, e)| {
                !gone.contains(&id.0) && e.referenced_points().iter().any(|p| gone.contains(&p.0.0))
            })
            .map(|(id, _)| id.0)
            .collect();
        if more.is_empty() {
            break;
        }
        gone.extend(more);
    }
    let freed: BTreeSet<u32> = gone
        .iter()
        .filter_map(|id| sk.entity(EntityId(*id)))
        .flat_map(|e| e.referenced_points().into_iter().map(|p| p.0.0))
        .collect();
    for p in freed {
        let used = sk
            .entities()
            .any(|(id, e)| !gone.contains(&id.0) && e.references(EntityId(p)));
        if !used {
            gone.insert(p);
        }
    }
    Ok(gone)
}

/// Deletes `gone` from the sketch (users first); returns the removed constraint ids.
fn remove_entities(sk: &mut Sketch, gone: &BTreeSet<u32>) -> Result<Vec<u32>, String> {
    let mut left: Vec<u32> = gone.iter().copied().collect();
    let mut constraints = Vec::new();
    while !left.is_empty() {
        let pos = left
            .iter()
            .position(|id| !sk.entities().any(|(_, e)| e.references(EntityId(*id))))
            .ok_or("sketch entities reference each other in a loop")?;
        let id = left.remove(pos);
        let removed = sk.remove_entity(EntityId(id)).map_err(|e| e.to_string())?;
        constraints.extend(removed.into_iter().map(|c| c.0));
    }
    constraints.sort_unstable();
    Ok(constraints)
}

fn load_sketch(o: &gustave_document::Object) -> Result<Sketch, String> {
    match o.props.get("sketch") {
        Some(Value::Json(j)) => serde_json::from_value(j.clone()).map_err(|e| e.to_string()),
        None => Ok(Sketch::new()),
        Some(_) => Err(format!("sketch `{}` is unreadable", o.name)),
    }
}

/// Every object depending, directly or not, on `seeds` (seeds excluded).
fn dependants_closure(doc: &Document, seeds: &[ObjectId]) -> Vec<ObjectId> {
    let mut seen: BTreeSet<ObjectId> = seeds.iter().copied().collect();
    let mut queue: Vec<ObjectId> = seeds.to_vec();
    let mut out = Vec::new();
    while let Some(id) = queue.pop() {
        for u in doc.dependants(id) {
            if seen.insert(u) {
                out.push(u);
                queue.push(u);
            }
        }
    }
    out
}

/// One change decided by the reconstruction loop.
enum Fix {
    Set(Vec<(String, Option<Value>)>, Outcome, Fault),
    Disable(Outcome, Fault),
}

/// What to do with a feature in error after the deletion.
fn decide(s: &mut Session, o: &gustave_document::Object, fault: &Fault) -> Result<Fix, OpError> {
    let closed = text(o.props.get("contours")) == Some("closed");
    if (o.kind == EXTRUDE_KIND || o.kind == REVOLVE_KIND)
        && !closed
        && fault.is(codes::PROFILE_INVALID_REGION)
    {
        let sk = match o.props.get("profile") {
            Some(Value::Ref(id)) => s.doc.get(*id).map(|x| x.name.clone()).unwrap_or_default(),
            _ => String::new(),
        };
        return Ok(Fix::Set(
            vec![("contours".into(), Some(Value::Text("closed".into())))],
            Outcome::ReferencesDropped,
            Fault::new(
                codes::REMOVE_CLOSED_CONTOURS,
                format!("keeps the closed contours of `{sk}`; its open curves are ignored"),
            )
            .with("profile", sk.as_str()),
        ));
    }
    if fault.is(codes::BASE_DISABLED) {
        if promotable(o) {
            return Ok(Fix::Set(
                promote_edits(o),
                Outcome::Reconnected,
                Fault::new(
                    codes::REMOVE_NEW_BODY,
                    "starts its own body now (the features it built on are gone or disabled)",
                ),
            ));
        }
        return Ok(Fix::Disable(
            Outcome::Disabled,
            Fault::new(codes::BODY_GONE, "the body it modifies no longer exists"),
        ));
    }
    if !reference_keys(o).is_empty() {
        let ar = auto_repair(s, o).map_err(fail)?;
        if ar.unresolved.is_empty() && !ar.edits.is_empty() {
            let mut detail = Vec::new();
            if !ar.reconnected.is_empty() {
                detail.push(format!("reconnected {}", ar.reconnected.join(", ")));
            }
            if !ar.dropped.is_empty() {
                detail.push(format!(
                    "dropped {} (gone), kept the others",
                    ar.dropped
                        .iter()
                        .map(|d| format!("`{d}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            let outcome = if ar.dropped.is_empty() {
                Outcome::Reconnected
            } else {
                Outcome::ReferencesDropped
            };
            let note = Fault::new(codes::REMOVE_AUTO_REPAIRED, detail.join("; "))
                .with("reconnected", ar.reconnected.len())
                .with("dropped", ar.dropped.len());
            return Ok(Fix::Set(
                ar.edits
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), Some(v)))
                    .collect(),
                outcome,
                note,
            ));
        }
    }
    // Entrée désactivée par cette suppression (esquisse, plan…) : on le dit simplement.
    let disabled_input = o
        .props
        .values()
        .flat_map(Value::referenced_ids)
        .filter_map(|id| s.doc.get(id))
        .find(|x| x.suppressed && !is_design_kind(&x.kind))
        .map(|x| x.name.clone());
    if let Some(n) = disabled_input {
        return Ok(Fix::Disable(Outcome::Disabled, uses_disabled(&n)));
    }
    Ok(Fix::Disable(disabled_outcome(fault), fault.clone()))
}

/// Applies a removal in `rebuild` mode to the document of `s` (several transactions:
/// the caller groups them into one undo step, or works on a copy).
fn remove_in_place(
    s: &mut Session,
    rm: &Removal,
    mode: RemoveMode,
    cascaded: &HashMap<ObjectId, String>,
) -> Result<Outcomes, OpError> {
    recompute(s);
    let before = s.doc.clone();
    let mut rec = Recorder::new(&before);
    let healthy: BTreeSet<ObjectId> = before
        .objects()
        .filter(|o| {
            !o.suppressed
                && !before.is_rolled_back(o.id)
                && matches!(before.state(o.id), ObjectState::Ok)
        })
        .map(|o| o.id)
        .collect();

    // Objets supprimés (avec ceux que leurs crochets suppriment : liaisons…).
    let mut removed: Vec<ObjectId> = Vec::new();
    for id in &rm.objects {
        let plan = s.features.plan_delete(&s.doc, *id)?;
        plan.check()?;
        for r in plan.removed() {
            if !removed.contains(r) {
                removed.push(*r);
            }
        }
    }
    removed.sort_by_key(|id| rec.order.get(id).copied().unwrap_or(usize::MAX));
    let rset: BTreeSet<ObjectId> = removed.iter().copied().collect();
    for id in &removed {
        let detail = cascaded.get(id).cloned().unwrap_or_default();
        rec.note(*id, Outcome::Deleted, detail);
    }
    let mut seeds = removed.clone();
    if let Some((sk, _)) = &rm.entities {
        seeds.push(*sk);
    }
    let closure: Vec<ObjectId> = dependants_closure(&before, &seeds)
        .into_iter()
        .filter(|id| !rset.contains(id))
        .collect();

    let mut edits: Vec<(ObjectId, String, Option<Value>)> = Vec::new();
    let mut inputs: Vec<(ObjectId, Vec<ObjectId>)> = Vec::new();
    let mut to_disable: Vec<(ObjectId, Outcome, Fault)> = Vec::new();

    // 1. Références directes.
    let prev_live = |x: ObjectId| -> Option<ObjectId> {
        let mut cur = x;
        for _ in 0..10_000 {
            let p = chain_target(before.get(cur)?)?;
            if !rset.contains(&p) {
                return Some(p);
            }
            cur = p;
        }
        None
    };
    let mut users: Vec<ObjectId> = Vec::new();
    for r in &removed {
        for u in before.dependants(*r) {
            if !rset.contains(&u) && !users.contains(&u) {
                users.push(u);
            }
        }
    }
    users.sort_by_key(|id| rec.order.get(id).copied().unwrap_or(usize::MAX));
    for u in &users {
        let Some(uo) = before.get(*u) else { continue };
        for (k, v) in &uo.props {
            match v {
                Value::Ref(x) if rset.contains(x) => {
                    let xname = rec.name(*x);
                    let xdesign = before.get(*x).is_some_and(|xo| is_design_kind(&xo.kind));
                    if let Some(p) = xdesign.then(|| prev_live(*x)).flatten() {
                        edits.push((*u, k.clone(), Some(Value::Ref(p))));
                        let pn = rec.name(p);
                        let d = if k == "target" {
                            Fault::new(
                                codes::REMOVE_REBUILDS_ON,
                                format!("builds on `{pn}` now (`{xname}` was deleted)"),
                            )
                        } else {
                            Fault::new(
                                codes::REMOVE_REFERS_TO,
                                format!("`{k}` refers to `{pn}` now, the body before `{xname}`"),
                            )
                            .with("key", k.as_str())
                        }
                        .with("to", pn.as_str())
                        .with("deleted", xname.as_str());
                        rec.note(*u, Outcome::Reconnected, d);
                    } else if k == "target" && is_design_kind(&uo.kind) {
                        edits.push((*u, "target".into(), None));
                        if promotable(uo) {
                            edits.extend(
                                promote_edits(uo)
                                    .into_iter()
                                    .filter(|(k, _)| k != "target")
                                    .map(|(k, v)| (*u, k, v)),
                            );
                            rec.note(
                                *u,
                                Outcome::Reconnected,
                                Fault::new(
                                    codes::REMOVE_NEW_BODY,
                                    format!("starts its own body now (`{xname}` started it)"),
                                )
                                .with("deleted", xname.as_str()),
                            );
                        } else {
                            to_disable.push((
                                *u,
                                Outcome::Disabled,
                                Fault::new(
                                    codes::INPUT_DELETED,
                                    format!("the body it modified was deleted with `{xname}`"),
                                )
                                .with("key", k.as_str())
                                .with("input", xname.as_str()),
                            ));
                        }
                    } else {
                        edits.push((*u, k.clone(), None));
                        to_disable.push((
                            *u,
                            Outcome::Disabled,
                            Fault::new(
                                codes::INPUT_DELETED,
                                format!("its `{k}` (`{xname}`) was deleted"),
                            )
                            .with("key", k.as_str())
                            .with("input", xname.as_str()),
                        ));
                    }
                }
                // Corps fusionnés d'une jointure (lot K1) : chacun suit la version d'avant
                // de son corps ; sans version d'avant, il sort de la liste, et une liste
                // vide est retirée sans désactiver la fonction (elle joint toujours sa
                // cible).
                Value::Refs(ids)
                    if k == crate::feature::MERGE_KEY && ids.iter().any(|x| rset.contains(x)) =>
                {
                    let kept: Vec<ObjectId> = ids
                        .iter()
                        .filter_map(|x| {
                            if rset.contains(x) {
                                prev_live(*x)
                            } else {
                                Some(*x)
                            }
                        })
                        .collect();
                    let lost: Vec<String> = ids
                        .iter()
                        .filter(|x| rset.contains(x))
                        .map(|x| format!("`{}`", rec.name(*x)))
                        .collect();
                    edits.push((
                        *u,
                        k.clone(),
                        (!kept.is_empty()).then_some(Value::Refs(kept)),
                    ));
                    rec.note(
                        *u,
                        Outcome::ReferencesDropped,
                        Fault::new(
                            codes::REMOVE_REFERENCES_DROPPED,
                            format!("`{k}` no longer includes {}", lost.join(", ")),
                        )
                        .with("key", k.as_str())
                        .with("count", lost.len()),
                    );
                }
                Value::Refs(_) | Value::List(_)
                    if v.referenced_ids().iter().any(|x| rset.contains(x)) =>
                {
                    let lost: Vec<String> = v
                        .referenced_ids()
                        .iter()
                        .filter(|x| rset.contains(x))
                        .map(|x| format!("`{}`", rec.name(*x)))
                        .collect();
                    let kept = match v {
                        Value::Refs(ids) => {
                            let ids: Vec<ObjectId> =
                                ids.iter().filter(|x| !rset.contains(x)).copied().collect();
                            (!ids.is_empty()).then_some(Value::Refs(ids))
                        }
                        Value::List(items) => {
                            let items: Vec<Value> = items
                                .iter()
                                .filter(|it| !it.referenced_ids().iter().any(|x| rset.contains(x)))
                                .cloned()
                                .collect();
                            (!items.is_empty()).then_some(Value::List(items))
                        }
                        _ => None,
                    };
                    match kept {
                        Some(nv) => {
                            edits.push((*u, k.clone(), Some(nv)));
                            rec.note(
                                *u,
                                Outcome::ReferencesDropped,
                                Fault::new(
                                    codes::REMOVE_REFERENCES_DROPPED,
                                    format!("`{k}` no longer includes {}", lost.join(", ")),
                                )
                                .with("key", k.as_str())
                                .with("count", lost.len()),
                            );
                        }
                        None => {
                            edits.push((*u, k.clone(), Some(Value::List(Vec::new()))));
                            to_disable.push((
                                *u,
                                Outcome::Disabled,
                                Fault::new(
                                    codes::INPUT_DELETED,
                                    format!("every element of its `{k}` was deleted"),
                                )
                                .with("key", k.as_str()),
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
        if uo.inputs.iter().any(|x| rset.contains(x)) {
            let kept: Vec<ObjectId> = uo
                .inputs
                .iter()
                .filter(|x| !rset.contains(x))
                .copied()
                .collect();
            inputs.push((*u, kept));
            rec.note(
                *u,
                Outcome::ReferencesDropped,
                Fault::new(codes::REMOVE_INPUT_DROPPED, "lost a deleted input"),
            );
        }
    }

    // Expressions : la valeur actuelle remplace la référence.
    let mut exprs: BTreeMap<(usize, String), (ObjectId, String)> = BTreeMap::new();
    let mut inline = |rec: &mut Recorder,
                      to_disable: &mut Vec<(ObjectId, Outcome, Fault)>,
                      name: &str,
                      only: Option<&str>| {
        for use_ in before.expression_uses(name) {
            if rset.contains(&use_.object) {
                continue;
            }
            let pos = rec.order.get(&use_.object).copied().unwrap_or(usize::MAX);
            let slot = exprs
                .entry((pos, use_.key.clone()))
                .or_insert((use_.object, use_.source.clone()));
            let mut unknown = None;
            let new = inline_references(&slot.1, |path| {
                let head = path.split('.').next().unwrap_or_default();
                if head != name || only.is_some_and(|o| o != path) {
                    return None;
                }
                match EvalContext::evaluate_in(&before, path) {
                    Ok(q) => Some(q),
                    Err(_) => {
                        unknown = Some(path.to_string());
                        None
                    }
                }
            });
            match (new, unknown) {
                (Ok(Some(n)), None) => {
                    rec.note(
                        use_.object,
                        Outcome::ValueInlined,
                        Fault::new(
                            codes::REMOVE_VALUE_INLINED,
                            format!("`{}` = `{n}` (it used `{name}`)", use_.key),
                        )
                        .with("key", use_.key.as_str())
                        .with("value", n.as_str())
                        .with("input", name),
                    );
                    slot.1 = n;
                }
                (Ok(None), None) => {}
                (_, unknown) => {
                    let what = unknown.unwrap_or_else(|| name.to_string());
                    to_disable.push((
                        use_.object,
                        Outcome::Disabled,
                        Fault::new(
                            codes::INPUT_DELETED,
                            format!("its `{}` used `{what}`, whose value is unknown", use_.key),
                        )
                        .with("key", use_.key.as_str())
                        .with("input", what.as_str()),
                    ));
                    slot.1.clear();
                }
            }
        }
    };
    for r in &removed {
        let name = rec.name(*r);
        inline(&mut rec, &mut to_disable, &name, None);
    }

    // 2. Entités d'esquisse.
    let mut gone_entities: Vec<u32> = Vec::new();
    if let Some((sk, ids)) = &rm.entities {
        let sko = before
            .get(*sk)
            .ok_or_else(|| fail("the sketch no longer exists"))?;
        if sko.kind != SKETCH_KIND {
            return Err(fail(format!("`{}` is not a sketch", sko.name)));
        }
        let skname = sko.name.clone();
        let mut sketch = load_sketch(sko).map_err(fail)?;
        let original = sketch.clone();
        let gone = entity_closure(&sketch, ids).map_err(|e| fail(format!("{skname}: {e}")))?;
        // Contraintes choisies explicitement (avec les entités, R-121), puis celles des
        // entités supprimées.
        let mut constraints = Vec::new();
        for c in &rm.constraints {
            if sketch
                .constraint(gustave_sketch::ConstraintId(*c))
                .is_some()
            {
                sketch
                    .remove_constraint(gustave_sketch::ConstraintId(*c))
                    .map_err(|e| fail(e.to_string()))?;
                constraints.push(*c);
            }
        }
        constraints.extend(remove_entities(&mut sketch, &gone).map_err(fail)?);
        gone_entities = gone.iter().copied().collect();
        edits.push((
            *sk,
            "sketch".into(),
            Some(Value::Json(serde_json::to_value(&sketch).map_err(fail)?)),
        ));
        for c in &constraints {
            let key = format!("dim_{c}");
            if sko.props.contains_key(&key) {
                edits.push((*sk, key.clone(), None));
                let path = format!("{skname}.{key}");
                inline(&mut rec, &mut to_disable, &skname, Some(&path));
            }
        }
        // Cotes nommées supprimées (revue doc 19, lot I1, ADR-0024) : les autres cotes de
        // l'esquisse qui les reprenaient gardent leur dernière valeur.
        let removed_dims: BTreeSet<u32> = constraints.iter().copied().collect();
        let (unlink, _) = gustave_features::sketch_refs::unlink_removed(
            sko,
            before.outputs(*sk),
            &original,
            &removed_dims,
        );
        edits.extend(unlink.into_iter().map(|(k, v)| (*sk, k, v)));
        rec.note(
            *sk,
            Outcome::Rebuilt,
            Fault::new(
                codes::REMOVE_ENTITIES_DELETED,
                format!(
                    "entities {} deleted",
                    gone.iter()
                        .map(u32::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
            .with("count", gone.len()),
        );
        let old_solved: Option<Sketch> = match before.outputs(*sk).and_then(|o| o.get("solved")) {
            Some(Value::Json(j)) => serde_json::from_value(j.clone()).ok(),
            _ => None,
        };
        for u in before.dependants(*sk) {
            if rset.contains(&u) {
                continue;
            }
            let Some(uo) = before.get(u) else { continue };
            let uses_sketch = matches!(uo.props.get("sketch"), Some(Value::Ref(x)) if x == sk);
            if uo.kind == HOLE_KIND && uses_sketch {
                if let Some(Value::List(items)) = uo.props.get("sketch_points") {
                    let all: Vec<i64> = items
                        .iter()
                        .filter_map(|v| match v {
                            Value::Int(i) => Some(*i),
                            _ => None,
                        })
                        .collect();
                    let is_gone = |i: &i64| u32::try_from(*i).is_ok_and(|i| gone.contains(&i));
                    let lost: Vec<String> = all
                        .iter()
                        .filter(|i| is_gone(i))
                        .map(|i| format!("P{i}"))
                        .collect();
                    if lost.is_empty() {
                        continue;
                    }
                    let kept: Vec<Value> = all
                        .iter()
                        .filter(|i| !is_gone(i))
                        .map(|i| Value::Int(*i))
                        .collect();
                    if kept.is_empty() {
                        to_disable.push((
                            u,
                            Outcome::Disabled,
                            Fault::new(
                                codes::INPUT_DELETED,
                                format!("every point it used was deleted from `{skname}`"),
                            )
                            .with("key", "sketch_points")
                            .with("input", skname.as_str()),
                        ));
                    } else {
                        edits.push((u, "sketch_points".into(), Some(Value::List(kept))));
                        rec.note(
                            u,
                            Outcome::ReferencesDropped,
                            Fault::new(
                                codes::REMOVE_POSITIONS_LOST,
                                format!(
                                    "loses positions {} (deleted from `{skname}`)",
                                    lost.join(", ")
                                ),
                            )
                            .with("sketch", skname.as_str())
                            .with("count", lost.len()),
                        );
                    }
                } else if let Some(old) = &old_solved {
                    let rule = PointRule::of(uo).unwrap_or(PointRule::Isolated);
                    let lost: Vec<String> = rule_points(old, &rule)
                        .iter()
                        .filter(|(id, _)| gone.contains(id))
                        .map(|(id, _)| format!("P{id}"))
                        .collect();
                    if !lost.is_empty() {
                        rec.note(
                            u,
                            Outcome::ReferencesDropped,
                            Fault::new(
                                codes::REMOVE_POSITIONS_LOST,
                                format!(
                                    "loses positions {} (deleted from `{skname}`)",
                                    lost.join(", ")
                                ),
                            )
                            .with("sketch", skname.as_str())
                            .with("count", lost.len()),
                        );
                    }
                }
            } else if uo.kind == POINT_KIND
                && text(uo.props.get("method")) == Some("sketch_point")
                && uses_sketch
                && let Some(Value::Int(i)) = uo.props.get("point")
                && u32::try_from(*i).is_ok_and(|i| gone.contains(&i))
            {
                to_disable.push((
                    u,
                    Outcome::Disabled,
                    Fault::new(
                        codes::INPUT_DELETED,
                        format!("point P{i} was deleted from `{skname}`"),
                    )
                    .with("key", "point")
                    .with("input", skname.as_str()),
                ));
            }
        }
    }

    // Application, une transaction.
    let label = "Remove".to_string();
    let origin = s.origin.clone();
    for ((_, key), (id, src)) in &exprs {
        let v = (!src.is_empty()).then(|| Value::Expr(src.clone()));
        edits.push((*id, key.clone(), v));
    }
    s.doc.transact(label.clone(), origin.clone(), |t| {
        for (id, k, v) in &edits {
            t.set(*id, k, v.clone())?;
        }
        for (id, inp) in &inputs {
            t.set_inputs(*id, inp.clone())?;
        }
        let mut left = removed.clone();
        // Les derniers d'abord : un objet part quand plus rien ne l'utilise.
        while !left.is_empty() {
            let i = left
                .iter()
                .rposition(|id| t.doc().dependants(*id).is_empty())
                .unwrap_or(0);
            let id = left.remove(i);
            t.remove(id)?;
        }
        for (id, _, reason) in &to_disable {
            disable(t, *id, reason)?;
        }
        Ok::<_, OpError>(())
    })?;
    for (id, outcome, reason) in to_disable {
        rec.note(id, outcome, reason);
    }

    // 3. Reconstruction.
    let mut attempts: HashMap<ObjectId, u32> = HashMap::new();
    for _ in 0..(healthy.len() * 4 + 8) {
        recompute(s);
        let next = s
            .doc
            .objects()
            .filter(|o| healthy.contains(&o.id) && !o.suppressed && !s.doc.is_rolled_back(o.id))
            .find_map(|o| match s.doc.state(o.id) {
                ObjectState::Error(m) => Some((o.clone(), m)),
                _ => None,
            });
        let Some((o, m)) = next else { break };
        let n = attempts.entry(o.id).or_default();
        *n += 1;
        let fix = if *n > 3 {
            Fix::Disable(disabled_outcome(&m), m.clone())
        } else {
            decide(s, &o, &m)?
        };
        let id = o.id;
        match fix {
            Fix::Set(props, outcome, detail) => {
                s.doc.transact(label.clone(), origin.clone(), |t| {
                    for (k, v) in &props {
                        t.set(id, k, v.clone())?;
                    }
                    Ok::<_, OpError>(())
                })?;
                rec.note(id, outcome, detail);
            }
            Fix::Disable(outcome, reason) => {
                s.doc
                    .transact(label.clone(), origin.clone(), |t| disable(t, id, &reason))?;
                rec.note(id, outcome, reason);
            }
        }
    }
    // Ce qui reste en erreur ou bloqué est désactivé : le reste de l'arbre tient.
    recompute(s);
    let stuck: Vec<(ObjectId, Fault)> = s
        .doc
        .objects()
        .filter(|o| healthy.contains(&o.id) && !o.suppressed && !s.doc.is_rolled_back(o.id))
        .filter_map(|o| match s.doc.state(o.id) {
            ObjectState::Error(m) | ObjectState::Blocked(m) => Some((o.id, m)),
            _ => None,
        })
        .collect();
    if !stuck.is_empty() {
        s.doc.transact(label, origin, |t| {
            for (id, m) in &stuck {
                disable(t, *id, m)?;
            }
            Ok::<_, OpError>(())
        })?;
        for (id, m) in stuck {
            rec.note(id, disabled_outcome(&m), m);
        }
        recompute(s);
    }
    for id in closure {
        if healthy.contains(&id) && !rec.items.contains_key(&id) {
            rec.note(id, Outcome::Rebuilt, "");
        }
    }

    let by_id = rec.sorted();
    let impacts: Vec<Impact> = by_id
        .iter()
        .filter(|(_, o, ..)| *o != Outcome::Deleted)
        .map(|(id, outcome, detail, reasons)| {
            let (name, kind) = rec.names.get(id).cloned().unwrap_or_default();
            Impact {
                name,
                kind,
                outcome: *outcome,
                detail: detail.clone(),
                reasons: reasons.clone(),
            }
        })
        .collect();
    let removed_names: Vec<String> = removed.iter().map(|id| rec.name(*id)).collect();
    let count = |o: Outcome| impacts.iter().filter(|i| i.outcome == o).count();
    let to_repair = count(Outcome::ToRepair);
    let disabled = count(Outcome::Disabled);
    let summary = summarize(&removed_names, &gone_entities, &impacts, rm);
    Ok(Outcomes {
        report: RemoveReport {
            mode,
            removed: removed_names,
            entities: gone_entities,
            impacts,
            to_repair,
            disabled,
            summary,
        },
        by_id,
    })
}

fn summarize(removed: &[String], entities: &[u32], impacts: &[Impact], rm: &Removal) -> String {
    let what = if removed.is_empty() {
        format!(
            "{} sketch entit{}",
            entities.len(),
            if entities.len() == 1 { "y" } else { "ies" }
        )
    } else if removed.len() == 1 && rm.entities.is_none() {
        format!("`{}`", removed[0])
    } else {
        let mut parts: Vec<String> = removed.iter().map(|n| format!("`{n}`")).collect();
        if !entities.is_empty() {
            parts.push(format!("{} sketch entities", entities.len()));
        }
        parts.join(", ")
    };
    let mut counts: Vec<String> = Vec::new();
    for (o, word) in [
        (Outcome::Rebuilt, "rebuilt"),
        (Outcome::ValueInlined, "frozen to their value"),
        (Outcome::Reconnected, "reconnected"),
        (Outcome::ReferencesDropped, "partly kept"),
        (Outcome::ToRepair, "to repair"),
        (Outcome::Disabled, "disabled"),
    ] {
        let n = impacts.iter().filter(|i| i.outcome == o).count();
        if n > 0 {
            counts.push(format!("{n} {word}"));
        }
    }
    if counts.is_empty() {
        format!("Deletes {what}; nothing else changes.")
    } else {
        format!("Deletes {what}; other objects: {}.", counts.join(", "))
    }
}

/// Objects to delete in `cascade` mode: the requested ones plus, until nothing changes,
/// every object that `rebuild` would disable or cut down (computed on copies).
fn cascade_removal(
    s: &Session,
    rm: &Removal,
) -> Result<(Removal, HashMap<ObjectId, String>), OpError> {
    let mut cur = rm.clone();
    let mut why: HashMap<ObjectId, String> = HashMap::new();
    for _ in 0..256 {
        let mut copy = s.dry_run_copy();
        let out = remove_in_place(&mut copy, &cur, RemoveMode::Rebuild, &why)?;
        let more: Vec<(ObjectId, String)> = out
            .by_id
            .into_iter()
            .filter(|(id, o, ..)| o.is_casualty() && !cur.objects.contains(id))
            .map(|(id, _, d, _)| (id, d))
            .collect();
        if more.is_empty() {
            return Ok((cur, why));
        }
        for (id, d) in more {
            why.insert(id, format!("dependant: {d}"));
            cur.objects.push(id);
        }
    }
    Err(fail("the cascade does not settle"))
}

/// Deletes in the given mode as one undo step.
fn remove(s: &mut Session, rm: &Removal, mode: RemoveMode) -> Result<RemoveReport, OpError> {
    // Recalcul différé pendant l'édition d'une esquisse (R-115) : la suppression (et son
    // essai à blanc) recalcule quand même toute la suite, sinon une fonction aval cassée
    // par la suppression n'est vue qu'à « Terminer l'esquisse » et l'impact annonce
    // « 0 à réparer » (revue doc 19, lot H1, R-1503). Le report reprend ensuite.
    let deferred = s.doc.deferred_root();
    s.doc.defer_dependants(None);
    let out = remove_undeferred(s, rm, mode);
    s.doc.defer_dependants(deferred);
    out
}

fn remove_undeferred(
    s: &mut Session,
    rm: &Removal,
    mode: RemoveMode,
) -> Result<RemoveReport, OpError> {
    let (rm, why) = match mode {
        RemoveMode::Rebuild => (rm.clone(), HashMap::new()),
        RemoveMode::Cascade => cascade_removal(s, rm)?,
    };
    let mark = s.doc.begin_group();
    match remove_in_place(s, &rm, mode, &why) {
        Ok(out) => {
            let label = format!("Remove {}", out.report.summary_target());
            let origin = s.origin.clone();
            s.doc.commit_group(mark, label, origin)?;
            Ok(out.report)
        }
        Err(e) => {
            s.doc.abort_group(mark)?;
            recompute(s);
            Err(e)
        }
    }
}

impl RemoveReport {
    fn summary_target(&self) -> String {
        match (self.removed.as_slice(), self.entities.len()) {
            ([one], 0) => one.clone(),
            ([], n) => format!("{n} sketch entities"),
            (many, 0) => many.join(", "),
            (many, n) => format!("{} and {n} sketch entities", many.join(", ")),
        }
    }
}

#[derive(Deserialize, JsonSchema)]
struct RemoveTarget {
    /// Object to delete (feature, sketch, construction geometry…).
    #[serde(default)]
    feature: Option<String>,
    /// Several objects at once.
    #[serde(default)]
    features: Vec<String>,
    /// Sketch whose `entities` are deleted.
    #[serde(default)]
    sketch: Option<String>,
    /// Sketch entities: ids (`3`), `E3`, `P3` or `Sketch1/P3`. Curves using a deleted
    /// point and points left unused go with them.
    #[serde(default)]
    entities: Vec<serde_json::Value>,
    /// Constraints and dimensions of `sketch` (ids) deleted in the same step.
    #[serde(default)]
    constraints: Vec<u32>,
}

#[derive(Deserialize, JsonSchema)]
struct RemoveParams {
    #[serde(flatten)]
    target: RemoveTarget,
    /// `rebuild` (default: keep and rebuild the dependants) or `cascade` (delete the
    /// dependants that would not survive intact too).
    #[serde(default)]
    mode: RemoveMode,
}

#[derive(Serialize, JsonSchema)]
struct ImpactResult {
    /// What `rebuild` would do (absent when only `cascade` was asked).
    #[serde(skip_serializing_if = "Option::is_none")]
    rebuild: Option<RemoveReport>,
    /// What `cascade` would do (absent when only `rebuild` was asked).
    #[serde(skip_serializing_if = "Option::is_none")]
    cascade: Option<RemoveReport>,
}

#[derive(Deserialize, JsonSchema)]
struct ImpactParams {
    #[serde(flatten)]
    target: RemoveTarget,
    /// Only this mode (`rebuild` or `cascade`); both when absent.
    #[serde(default)]
    mode: Option<RemoveMode>,
}

fn entity_id(v: &serde_json::Value) -> Result<(Option<String>, u32), String> {
    match v {
        serde_json::Value::Number(n) => n
            .as_u64()
            .and_then(|x| u32::try_from(x).ok())
            .map(|x| (None, x))
            .ok_or_else(|| format!("`{n}` is not an entity id")),
        serde_json::Value::String(t) => {
            let (sk, id) = match t.trim().rsplit_once('/') {
                Some((sk, id)) => (Some(sk.trim().to_string()), id.trim()),
                None => (None, t.trim()),
            };
            let digits = id.trim_start_matches(['E', 'e', 'P', 'p']);
            digits
                .parse::<u32>()
                .map(|x| (sk, x))
                .map_err(|_| format!("`{t}` is not a sketch entity (`3`, `E3`, `P3`)"))
        }
        other => Err(format!("`{other}` is not a sketch entity")),
    }
}

fn removal_of(s: &Session, p: &RemoveTarget) -> Result<Removal, OpError> {
    let mut rm = Removal::default();
    for name in p.feature.iter().chain(&p.features) {
        let id = s.doc.resolve(name)?.id;
        if !rm.objects.contains(&id) {
            rm.objects.push(id);
        }
    }
    rm.constraints = p.constraints.clone();
    if !p.entities.is_empty() || !p.constraints.is_empty() {
        let mut sketch = p.sketch.clone();
        let mut ids = Vec::new();
        for v in &p.entities {
            let (sk, id) = entity_id(v).map_err(fail)?;
            if let Some(sk) = sk {
                match &sketch {
                    Some(cur) if *cur != sk => {
                        return Err(fail(format!(
                            "entities must come from one sketch (`{cur}` and `{sk}`)"
                        )));
                    }
                    _ => sketch = Some(sk),
                }
            }
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        let sk = sketch.ok_or_else(|| fail("`entities` need their `sketch`"))?;
        let skid = crate::ops::sketch_id(s, &sk)?;
        if rm.objects.contains(&skid) {
            return Err(fail(format!(
                "`{sk}` is deleted as a whole: do not list its entities"
            )));
        }
        rm.entities = Some((skid, ids));
    } else if p.sketch.is_some() {
        return Err(fail(
            "`sketch` names the sketch of `entities`: give them (or delete the sketch with `feature`)",
        ));
    }
    if rm.objects.is_empty() && rm.entities.is_none() {
        return Err(fail(
            "give `feature` (or `features`), or `sketch` and `entities`",
        ));
    }
    Ok(rm)
}

/// What deleting would do, in one mode or both, on copies: nothing changes. Asking for
/// one `mode` computes only that one (revue R-810).
fn impact(s: &Session, rm: &Removal, mode: Option<RemoveMode>) -> Result<ImpactResult, OpError> {
    let run = |mode: RemoveMode| {
        let mut copy = s.dry_run_copy();
        remove(&mut copy, rm, mode)
    };
    let wants = |m: RemoveMode| mode.is_none_or(|x| x == m);
    let rebuild = wants(RemoveMode::Rebuild)
        .then(|| run(RemoveMode::Rebuild))
        .transpose()?;
    let cascade = wants(RemoveMode::Cascade)
        .then(|| run(RemoveMode::Cascade))
        .transpose()?;
    Ok(ImpactResult { rebuild, cascade })
}

pub(crate) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.remove",
        "Delete and rebuild",
        "Deletes objects (features, sketches, construction geometry…) or entities of a \
         sketch (with constraints and dimensions of that sketch listed in `constraints`); \
         always possible, one undo step. `rebuild` (default): the next feature of \
         the body is re-attached to the previous version (the first `join` extrusion \
         starts the body if its first feature goes); extrusions and revolutions keep the \
         closed contours left in their profile; fillets, chamfers and shells keep the \
         edges and faces that still resolve; a lost reference with a single candidate is \
         reconnected; holes lose only the positions that disappeared; expressions using \
         the object get its value; whatever cannot be kept is disabled (transparent in \
         its body, `disabled_reason` says why; design.repair.list shows it, design.repair \
         reconnects and re-enables it). `cascade`: whatever `rebuild` would disable or \
         cut down is deleted too. Preview with design.remove.impact.",
        Risk::Destructive,
        vec![
            ("Delete a boss, keep the rest", json!({"feature": "Boss"})),
            (
                "Delete a circle of a sketch",
                json!({"sketch": "Plate_sketch", "entities": ["E5"]}),
            ),
            (
                "Delete a sketch and what uses it",
                json!({"feature": "Sketch2", "mode": "cascade"}),
            ),
        ],
        |s, p: RemoveParams| {
            let rm = removal_of(s, &p.target)?;
            remove(s, &rm, p.mode)
        },
    ));

    r.register(TypedOp::new(
        "design.remove.impact",
        "What would a deletion do?",
        "Computes, without changing anything, what design.remove would do in both modes \
         (or only `mode`): \
         for every affected object its outcome (`rebuilt`, `value_inlined`, \
         `reconnected`, `references_dropped`, `to_repair`, `disabled`, `deleted`) and \
         why, plus a one-sentence summary for a confirmation dialog.",
        Risk::Read,
        vec![
            ("Impact of deleting a sketch", json!({"feature": "Sketch1"})),
            (
                "Impact of deleting sketch entities",
                json!({"sketch": "Sketch1", "entities": [3, 7]}),
            ),
        ],
        |s, p: ImpactParams| {
            let rm = removal_of(s, &p.target)?;
            impact(s, &rm, p.mode)
        },
    ));
}
