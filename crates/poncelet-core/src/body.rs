//! Bodies, shape lookup and persistent face names.
//!
//! A *body* starts with a feature whose operation is `new`; each `join`, `cut` or
//! `intersect` feature targeting it produces its next version. The current version of a
//! body is its *tip*: a design feature that no other feature targets. A body is named
//! after its first feature.

use crate::cache::{BuiltShape, ShapeCache, key_from_text};
use crate::feature::{Operation, is_design_kind, operation_of};
use gustave_document::{Document, FeatureRegistry, Object, ObjectId, ObjectState, Value};
use kernel_api::{FaceRole, TopoId};
use serde::Serialize;
use std::collections::HashSet;
use std::sync::Arc;

/// A body of the part.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Body {
    /// Body name (its first feature's name; the tip's name if several branches exist).
    pub name: String,
    /// Feature holding the current version.
    pub tip: String,
    /// Features of the body, first to last.
    pub features: Vec<String>,
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) tip_id: Option<ObjectId>,
}

impl Body {
    /// Id of the tip feature.
    pub fn tip_id(&self) -> Option<ObjectId> {
        self.tip_id
    }
}

fn target_of(o: &Object) -> Option<ObjectId> {
    match (operation_of(o), o.props.get("target")) {
        (Ok(op), Some(Value::Ref(id))) if op != Operation::New => Some(*id),
        _ => None,
    }
}

/// Bodies of a document, in the order of their tips.
pub fn bodies(doc: &Document) -> Vec<Body> {
    let design: Vec<&Object> = doc
        .objects()
        .filter(|o| is_design_kind(&o.kind) && !o.suppressed)
        .collect();
    let targeted: HashSet<ObjectId> = design.iter().filter_map(|o| target_of(o)).collect();
    let mut out: Vec<Body> = Vec::new();
    for tip in design.iter().filter(|o| !targeted.contains(&o.id)) {
        let mut chain = vec![tip.name.clone()];
        let mut seen = HashSet::from([tip.id]);
        let mut cur: &Object = tip;
        while let Some(t) = target_of(cur).and_then(|id| doc.get(id)) {
            if !seen.insert(t.id) {
                break;
            }
            chain.push(t.name.clone());
            cur = t;
        }
        chain.reverse();
        let root = chain[0].clone();
        let name = if out.iter().any(|b| b.name == root) {
            tip.name.clone()
        } else {
            root
        };
        out.push(Body {
            name,
            tip: tip.name.clone(),
            features: chain,
            tip_id: Some(tip.id),
        });
    }
    out
}

/// Finds the body named `name`, or the body containing the feature named `name`.
pub fn find_body(doc: &Document, name: &str) -> Result<Body, String> {
    let all = bodies(doc);
    if let Some(b) = all.iter().find(|b| b.name == name) {
        return Ok(b.clone());
    }
    if let Some(b) = all.iter().find(|b| b.features.iter().any(|f| f == name)) {
        return Ok(b.clone());
    }
    let names: Vec<&str> = all.iter().map(|b| b.name.as_str()).collect();
    Err(if names.is_empty() {
        format!("no body named `{name}`: the part has no body yet")
    } else {
        format!("no body named `{name}` (bodies: {})", names.join(", "))
    })
}

/// The tip of the most recent body (default target of join/cut/intersect).
pub fn last_body_tip(doc: &Document) -> Option<ObjectId> {
    bodies(doc).last().and_then(|b| b.tip_id)
}

/// Fetches the solid of a design feature after recomputing the document. A shape
/// evicted from the cache is rebuilt by recomputing the feature again.
pub fn feature_shape(
    doc: &mut Document,
    features: &FeatureRegistry,
    id: ObjectId,
) -> Result<Arc<BuiltShape>, String> {
    doc.recompute(features);
    let cache = ShapeCache::global();
    for attempt in 0..2 {
        let o = doc.get(id).ok_or("the feature no longer exists")?;
        let name = o.name.clone();
        if !is_design_kind(&o.kind) {
            return Err(format!("`{name}` is a {}, not a body feature", o.kind));
        }
        if o.suppressed {
            return Err(format!("`{name}` is suppressed"));
        }
        match doc.state(id) {
            ObjectState::Error(m) | ObjectState::Blocked(m) => {
                return Err(format!("`{name}` is in error: {m}"));
            }
            _ => {}
        }
        let key = match doc.outputs(id).and_then(|out| out.get("shape_key")) {
            Some(Value::Text(k)) => key_from_text(k),
            _ => None,
        }
        .ok_or_else(|| {
            format!(
                "`{name}` has no shape: the session must use the Poncelet features \
                 (poncelet_core::features())"
            )
        })?;
        if let Some(s) = cache.get(id, key) {
            return Ok(s);
        }
        if attempt == 0 {
            doc.mark_dirty(id);
            doc.recompute(features);
        }
    }
    Err("the shape could not be rebuilt (custom shape cache in use?)".into())
}

/// Parses the text form of a [`TopoId`] (as printed by its `Display`): `F/start`,
/// `F/end`, `F/side[l:s]`, `F/rev[l:s]`, `F/in<k>(<name>)`, `F/imported[i]`.
pub fn parse_topo_id(text: &str) -> Result<TopoId, String> {
    let bad = || format!("`{text}` is not a face name (e.g. `Extrude1/side[2:5]`)");
    let t = text.trim();
    let (feature, role) = t.split_once('/').ok_or_else(bad)?;
    if feature.is_empty() {
        return Err(bad());
    }
    let pair = |inner: &str| -> Option<(u32, u32)> {
        let (a, b) = inner.split_once(':')?;
        Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
    };
    let role = if role == "start" {
        FaceRole::StartCap
    } else if role == "end" {
        FaceRole::EndCap
    } else if let Some(inner) = role.strip_prefix("side[").and_then(|r| r.strip_suffix(']')) {
        let (l, s) = pair(inner).ok_or_else(bad)?;
        FaceRole::Side {
            loop_index: l,
            segment_index: s,
        }
    } else if let Some(inner) = role.strip_prefix("rev[").and_then(|r| r.strip_suffix(']')) {
        let (l, s) = pair(inner).ok_or_else(bad)?;
        FaceRole::Revolved {
            loop_index: l,
            segment_index: s,
        }
    } else if let Some(inner) = role
        .strip_prefix("imported[")
        .and_then(|r| r.strip_suffix(']'))
    {
        FaceRole::Imported {
            index: inner.trim().parse().map_err(|_| bad())?,
        }
    } else if let Some(rest) = role.strip_prefix("in") {
        let open = rest.find('(').ok_or_else(bad)?;
        let input: u32 = rest[..open].parse().map_err(|_| bad())?;
        let inner = rest[open + 1..].strip_suffix(')').ok_or_else(bad)?;
        FaceRole::FromInput {
            input,
            original: Box::new(parse_topo_id(inner)?),
        }
    } else {
        return Err(bad());
    };
    Ok(TopoId::new(feature, role))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topo_ids_roundtrip_through_text() {
        let side = TopoId::new(
            "Extrude1",
            FaceRole::Side {
                loop_index: 2,
                segment_index: 5,
            },
        );
        let ids = [
            side.clone(),
            TopoId::new("E", FaceRole::StartCap),
            TopoId::new("E", FaceRole::EndCap),
            TopoId::new(
                "R",
                FaceRole::Revolved {
                    loop_index: 0,
                    segment_index: 1,
                },
            ),
            TopoId::new("I", FaceRole::Imported { index: 3 }),
            TopoId::from_input("Cut2", 0, TopoId::from_input("Cut1", 1, side)),
        ];
        for id in ids {
            assert_eq!(parse_topo_id(&id.to_string()), Ok(id.clone()), "{id}");
        }
        for bad in ["", "x", "/start", "E/side[1]", "E/in0(E/start", "E/what"] {
            assert!(parse_topo_id(bad).is_err(), "{bad}");
        }
    }
}
