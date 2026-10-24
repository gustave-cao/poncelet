//! Revolution axis on a straight edge of a body (revue doc 19, R-903).
//!
//! Conception (français) : l'arête est mémorisée comme les autres références
//! persistantes (`axis_edge` : sélection JSON, `axis_support` : fonction du corps qui la
//! porte, celle de bout de corps au moment du choix). À chaque reconstruction l'arête
//! est retrouvée sur cette forme, son tracé doit être droit ; l'axe suit donc les
//! changements de cote du corps. L'axe doit, comme un axe de construction, être dans le
//! plan de l'esquisse (contrôle commun de la révolution).

use crate::cache::BuiltShape;
use crate::codes;
use crate::dressup::EdgeSelection;
use crate::feature::Engine;
use crate::placement::{WorldAxis, resolve_edge, selections_at};
use gustave_document::{EvalContext, Fault, Object, ObjectId, Value};
use std::sync::Arc;

/// Straight line of edge `id` of `shape`: origin and unit direction.
fn straight(shape: &BuiltShape, id: &kernel_api::EdgeId) -> Result<WorldAxis, Fault> {
    let topo = shape.solid.topology();
    let e = topo
        .edges
        .iter()
        .find(|e| &e.descriptor.id == id)
        .ok_or("the axis edge no longer exists")?;
    let pts = &e.descriptor.points;
    let not_straight = || {
        Fault::new(
            codes::REVOLVE_AXIS_NOT_STRAIGHT,
            format!("edge `{id}` is not straight: it cannot be a revolution axis"),
        )
        .with("edge", id.to_string())
    };
    let (Some(a), Some(b)) = (pts.first().copied(), pts.last().copied()) else {
        return Err(not_straight());
    };
    let d = (b - a).normalized().ok_or_else(not_straight)?;
    for p in pts {
        let v = *p - a;
        if (v - d * v.dot(d)).length() > 1e-6 {
            return Err(not_straight());
        }
    }
    Ok(WorldAxis {
        origin: a,
        direction: d,
    })
}

/// Axis of a revolution on a body edge (`axis_edge`), `None` when it has none.
pub(crate) fn edge_axis(
    engine: &Engine,
    ctx: &EvalContext<'_>,
    o: &Object,
    depth: usize,
) -> Result<Option<WorldAxis>, Fault> {
    let sels = selections_at(o, "axis_edge")?;
    let Some(sel) = sels.first() else {
        return Ok(None);
    };
    let Some(Value::Ref(support)) = o.props.get("axis_support") else {
        return Err("missing `axis_support` (the body holding the axis edge)".into());
    };
    let shape = engine.shape_of(ctx, *support, depth + 1)?;
    let ids = resolve_edge(&shape, sel).map_err(|e| e.fault(&o.name, Some("axis_edge")))?;
    let id = ids.first().ok_or("the axis edge no longer exists")?;
    straight(&shape, id).map(Some)
}

/// Properties of a revolution about the straight edge `edge` of the body tip `tip`
/// (shape `built`): refused at once when the edge is not straight.
pub(crate) fn edge_props(
    o: Object,
    tip: ObjectId,
    built: &Arc<BuiltShape>,
    edge: &str,
) -> Result<Object, gustave_api::OpError> {
    let id: kernel_api::EdgeId = edge.trim().parse().map_err(crate::ops::fail)?;
    let topo = built.solid.topology();
    let d = topo
        .edges
        .iter()
        .find(|e| e.descriptor.id == id)
        .ok_or_else(|| crate::ops::fail(format!("no edge `{id}` (see design.edge.list)")))?;
    straight(built, &id).map_err(crate::ops::fail)?;
    let sel = EdgeSelection::edge(&d.descriptor);
    Ok(
        o.with("axis_edge", crate::feature_ops::selection_json(&[sel])?)
            .with("axis_support", Value::Ref(tip)),
    )
}
