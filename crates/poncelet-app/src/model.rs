//! Read-only views of a Poncelet document for the interface: display meshes of the
//! bodies, sketches placed on their plane, rows of the construction tree, and the
//! operations of the rollback bar. Pure functions on the document, tested without a
//! window.
//!
//! Barre de reprise (choix de conception) : le cœur n'a pas encore de « position de
//! reprise ». La barre s'appuie donc sur la **désactivation** existante
//! (`core.object.suppress`) : la descendre ou la remonter exécute **un** `core.batch`
//! (une étape d'annulation, auditée comme toute opération) qui désactive les objets
//! situés sous la barre et les marque `rolled_back = true` ; la remonter en fin d'arbre
//! ne réactive que les objets marqués (une fonction désactivée à la main le reste). Les
//! paramètres ne sont jamais mis de côté (ils sont globaux). La position est enregistrée
//! avec le document (la propriété est un champ ordinaire). Les fonctions sous la barre ne
//! sont pas recalculées : le modèle affiché est exactement l'état à la barre.
//! Limite : créer une fonction pendant que la barre est remontée l'ajouterait en fin de
//! document ; l'interface le refuse tant que le cœur ne sait pas insérer à une position
//! (voir le README).

use gustave_document::{Document, EvalContext, Object, ObjectId, ObjectState, Value};
use gustave_viewport::{SceneLine, Vec3, ViewEdge, ViewMesh};
use poncelet_core::{BuiltShape, ShapeCache, SketchPlane, bodies, is_design_kind, key_from_text};
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::sync::Arc;

/// Property marking an object set aside by the rollback bar.
pub const ROLLBACK_PROP: &str = "rolled_back";

/// Kind of parameters (never rolled back, listed apart).
const PARAMETER_KIND: &str = "core.parameter";

/// State of a feature in the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowState {
    /// Evaluated.
    Ok,
    /// Not yet evaluated.
    Dirty,
    /// In error.
    Error(String),
    /// A persistent reference is lost (`needs repair:`).
    NeedsRepair(String),
    /// An input is in error.
    Blocked(String),
    /// Suppressed (by hand or by the rollback bar).
    Suppressed,
}

/// A row of the construction tree.
#[derive(Debug, Clone, PartialEq)]
pub struct FeatureRow {
    /// Object id.
    pub id: ObjectId,
    /// Object name.
    pub name: String,
    /// Object kind.
    pub kind: String,
    /// State.
    pub state: RowState,
    /// Set aside by the rollback bar.
    pub rolled_back: bool,
}

/// `true` when the rollback bar has set the object aside.
pub fn is_rolled_back(o: &Object) -> bool {
    matches!(o.props.get(ROLLBACK_PROP), Some(Value::Bool(true)))
}

/// State of an object for the tree.
pub fn row_state(doc: &Document, o: &Object) -> RowState {
    if o.suppressed {
        return RowState::Suppressed;
    }
    match doc.state(o.id) {
        ObjectState::Ok => RowState::Ok,
        ObjectState::Dirty => RowState::Dirty,
        ObjectState::Error(m) if poncelet_core::dressup::is_repair_message(&m) => {
            RowState::NeedsRepair(m)
        }
        ObjectState::Error(m) => RowState::Error(m),
        ObjectState::Blocked(m) => RowState::Blocked(m),
    }
}

/// Rows of the construction tree: every object but the parameters, in document order.
pub fn feature_rows(doc: &Document) -> Vec<FeatureRow> {
    doc.objects()
        .filter(|o| o.kind != PARAMETER_KIND)
        .map(|o| FeatureRow {
            id: o.id,
            name: o.name.clone(),
            kind: o.kind.clone(),
            state: row_state(doc, o),
            rolled_back: is_rolled_back(o),
        })
        .collect()
}

/// Position of the rollback bar: number of rows above it.
pub fn bar_index(rows: &[FeatureRow]) -> usize {
    rows.iter()
        .position(|r| r.rolled_back)
        .unwrap_or(rows.len())
}

/// `core.batch` parameters moving the rollback bar so that `k` rows stay above it, or
/// `None` when nothing changes.
pub fn rollback_batch(doc: &Document, k: usize) -> Option<Json> {
    let rows = feature_rows(doc);
    let k = k.min(rows.len());
    let mut steps = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let suppressed = r.state == RowState::Suppressed;
        if i >= k && !r.rolled_back && !suppressed {
            steps.push(json!({"op": "core.property.set",
                              "params": {"object": r.name, "key": ROLLBACK_PROP, "value": true}}));
            steps.push(json!({"op": "core.object.suppress",
                              "params": {"object": r.name, "suppressed": true}}));
        } else if i < k && r.rolled_back {
            steps.push(json!({"op": "core.object.suppress",
                              "params": {"object": r.name, "suppressed": false}}));
            steps.push(json!({"op": "core.property.remove",
                              "params": {"object": r.name, "key": ROLLBACK_PROP}}));
        }
    }
    if steps.is_empty() {
        return None;
    }
    let label = if k >= rows.len() {
        "Roll to end".to_string()
    } else if k == 0 {
        "Rollback to start".to_string()
    } else {
        format!("Rollback after {}", rows[k - 1].name)
    };
    Some(json!({"label": label, "steps": steps}))
}

/// `true` when some object is set aside by the rollback bar.
pub fn is_rolled_back_doc(doc: &Document) -> bool {
    doc.objects().any(is_rolled_back)
}

// ---------------------------------------------------------------------- meshes

/// Display mesh of a built shape: render buffers (vertices split per face), face names
/// and named edges (polylines of the B-rep topology the mesh approximates).
pub fn view_mesh(shape: &BuiltShape) -> ViewMesh {
    let mesh = shape.solid.mesh();
    let rb = mesh.render_buffers();
    let names: Vec<String> = mesh.faces.iter().map(ToString::to_string).collect();
    let topo = mesh.topology();
    let edges: Vec<ViewEdge> = topo
        .edges
        .iter()
        .map(|e| ViewEdge {
            name: e.descriptor.id.to_string(),
            points: e
                .descriptor
                .points
                .iter()
                .map(|p| [p.x as f32, p.y as f32, p.z as f32])
                .collect(),
        })
        .collect();
    match ViewMesh::new(
        rb.positions,
        rb.normals,
        rb.indices,
        rb.triangle_faces,
        names,
    ) {
        Ok(m) => m.with_edges(edges),
        Err(_) => ViewMesh::empty(),
    }
}

fn shape_key(doc: &Document, id: ObjectId) -> Option<u64> {
    match doc.outputs(id).and_then(|o| o.get("shape_key")) {
        Some(Value::Text(k)) => key_from_text(k),
        _ => None,
    }
}

/// Display meshes of feature shapes, keyed by `(feature, shape key)`.
#[derive(Default)]
pub struct MeshCache {
    map: HashMap<(ObjectId, u64), Arc<ViewMesh>>,
}

impl MeshCache {
    /// Display mesh of the shape of the design feature `id` (from the shape cache, or
    /// rebuilt on a copy of the document if it was evicted).
    pub fn mesh(&mut self, doc: &Document, id: ObjectId) -> Option<(u64, Arc<ViewMesh>)> {
        let key = shape_key(doc, id)?;
        if let Some(m) = self.map.get(&(id, key)) {
            return Some((key, m.clone()));
        }
        let shape = match ShapeCache::global().get(id, key) {
            Some(s) => s,
            None => {
                let mut copy = doc.clone();
                poncelet_core::feature_shape(&mut copy, &poncelet_core::features(), id).ok()?
            }
        };
        let m = Arc::new(view_mesh(&shape));
        if self.map.len() > 256 {
            self.map.clear();
        }
        self.map.insert((id, key), m.clone());
        Some((key, m))
    }
}

/// A body as shown in the 3D view.
#[derive(Debug, Clone)]
pub struct BodyView {
    /// Body name.
    pub name: String,
    /// Tip feature.
    pub tip: ObjectId,
    /// Tip feature name.
    #[cfg_attr(not(test), allow(dead_code))]
    pub tip_name: String,
    /// Shape key of the tip.
    pub key: u64,
    /// Display mesh.
    pub mesh: Arc<ViewMesh>,
}

/// Bodies of a document with their display mesh (tips in error are skipped).
pub fn body_views(doc: &Document, cache: &mut MeshCache) -> Vec<BodyView> {
    bodies(doc)
        .into_iter()
        .filter_map(|b| {
            let tip = b.tip_id()?;
            if !matches!(doc.state(tip), ObjectState::Ok) {
                return None;
            }
            let (key, mesh) = cache.mesh(doc, tip)?;
            Some(BodyView {
                name: b.name,
                tip,
                tip_name: b.tip,
                key,
                mesh,
            })
        })
        .collect()
}

/// Bodies of a preview document that differ from the current ones (the ghost), and the
/// names of the current bodies they would replace.
pub fn ghost_bodies(current: &[BodyView], preview: &[BodyView]) -> (Vec<BodyView>, Vec<String>) {
    let ghosts: Vec<BodyView> = preview
        .iter()
        .filter(|p| !current.iter().any(|c| c.tip == p.tip && c.key == p.key))
        .cloned()
        .collect();
    let replaced = current
        .iter()
        .filter(|c| ghosts.iter().any(|g| g.name == c.name))
        .map(|c| c.name.clone())
        .collect();
    (ghosts, replaced)
}

/// Body whose current version is the feature `id`, or which contains it.
pub fn body_of_feature(doc: &Document, id: ObjectId) -> Option<String> {
    let name = &doc.get(id)?.name;
    poncelet_core::find_body(doc, name).ok().map(|b| b.name)
}

// ---------------------------------------------------------------------- sketches

/// Plane and offset of a sketch: those of the first design feature using it as profile
/// (`XY` at 0 otherwise), and whether a feature uses it.
pub fn sketch_placement(doc: &Document, sketch: ObjectId) -> (SketchPlane, f64, bool) {
    let user = doc.objects().find(|o| {
        is_design_kind(&o.kind)
            && matches!(o.props.get("profile"), Some(Value::Ref(r)) if *r == sketch)
    });
    let Some(f) = user else {
        return (SketchPlane::XY, 0.0, false);
    };
    let plane = match f.props.get("plane") {
        Some(Value::Text(t)) => t.parse().unwrap_or_default(),
        _ => SketchPlane::XY,
    };
    let offset = match f.props.get("plane_offset") {
        Some(Value::Quantity(q)) => q.value_in("mm").unwrap_or(0.0),
        Some(Value::Real(r)) => *r,
        Some(Value::Int(i)) => *i as f64,
        Some(Value::Expr(e)) | Some(Value::Text(e)) => EvalContext::evaluate_in(doc, e)
            .and_then(|q| q.value_in("mm").map_err(|e| e.to_string()))
            .unwrap_or(0.0),
        _ => 0.0,
    };
    (plane, offset, true)
}

/// Polylines of a sketch scene on its plane (circles and arcs tessellated).
pub fn sketch_polylines(
    scene: &gustave_canvas2d::SketchScene,
    plane: SketchPlane,
    offset: f64,
) -> Vec<Vec<Vec3>> {
    use gustave_canvas2d::scene::Geom;
    let (ax, ay) = plane.axes();
    let n = plane.normal();
    let to3 = |x: f64, y: f64| {
        Vec3::new(
            ax.x * x + ay.x * y + n.x * offset,
            ax.y * x + ay.y * y + n.y * offset,
            ax.z * x + ay.z * y + n.z * offset,
        )
    };
    let arc = |cx: f64, cy: f64, r: f64, start: f64, sweep: f64| {
        let segs = ((sweep.abs() / std::f64::consts::TAU) * 72.0)
            .ceil()
            .max(4.0) as usize;
        (0..=segs)
            .map(|i| {
                let a = start + sweep * i as f64 / segs as f64;
                to3(cx + r * a.cos(), cy + r * a.sin())
            })
            .collect::<Vec<_>>()
    };
    scene
        .prims
        .iter()
        .filter(|p| !p.construction)
        .filter_map(|p| match p.geom {
            Geom::Line(a, b) => Some(vec![to3(a.x, a.y), to3(b.x, b.y)]),
            Geom::Circle { center, radius } => {
                Some(arc(center.x, center.y, radius, 0.0, std::f64::consts::TAU))
            }
            Geom::Arc {
                center,
                radius,
                start,
                sweep,
            } => Some(arc(center.x, center.y, radius, start, sweep)),
            Geom::Point(_) => None,
        })
        .collect()
}

/// Sketch geometry for the 3D view: free sketches always, sketches used by a feature
/// only when selected (`selected` object id).
pub fn sketch_lines(
    doc: &Document,
    selected: Option<&str>,
    free: [u8; 4],
    highlight: [u8; 4],
) -> Vec<SceneLine> {
    let mut out = Vec::new();
    for s in gustave_canvas2d::sketch_scenes(doc) {
        let Ok(id) = s.object_id.parse::<ObjectId>() else {
            continue;
        };
        let (plane, offset, used) = sketch_placement(doc, id);
        let is_selected = selected == Some(s.object_id.as_str());
        if used && !is_selected {
            continue;
        }
        let color = if is_selected { highlight } else { free };
        for points in sketch_polylines(&s, plane, offset) {
            out.push(SceneLine {
                points,
                color,
                on_top: is_selected,
            });
        }
    }
    out
}

/// Documents shared by the tests of the application.
#[cfg(test)]
pub mod tests_support {
    use super::*;
    use gustave_api::ExecOptions;
    use gustave_shell::DocumentHost;

    /// A 60 × 40 × 8 plate with four holes (`design.plate`).
    pub fn plate_host() -> DocumentHost {
        let mut h = crate::demo::new_host(Document::new("t"));
        h.execute(
            "design.plate",
            json!({"width": 60, "height": 40, "thickness": "8 mm", "hole_diameter": "6 mm"}),
            ExecOptions::default(),
        )
        .expect("plate");
        h
    }

    /// Names of the vertical (±Z) edges of the latest body.
    pub fn vertical_edges(h: &mut DocumentHost) -> Vec<String> {
        let edges = h
            .execute("design.edge.list", json!({}), ExecOptions::default())
            .expect("edges")
            .result;
        edges["edges"]
            .as_array()
            .map(|l| {
                l.iter()
                    .filter(|e| {
                        e["direction"]
                            .as_array()
                            .is_some_and(|d| d[2].as_f64().is_some_and(|z| z.abs() > 0.99))
                    })
                    .filter_map(|e| e["id"].as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The plate with its four vertical edges rounded (`Fillet1`, 3 mm).
    pub fn plate_with_fillet() -> DocumentHost {
        let mut h = plate_host();
        let vertical = vertical_edges(&mut h);
        assert_eq!(vertical.len(), 4);
        h.execute(
            "design.fillet",
            json!({"edges": vertical, "radius": "3 mm"}),
            ExecOptions::default(),
        )
        .expect("fillet");
        h
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::*;
    use super::*;
    use gustave_api::ExecOptions;

    #[test]
    fn plate_body_has_a_mesh_with_named_faces_and_edges() {
        let h = plate_host();
        let mut cache = MeshCache::default();
        let bodies = body_views(h.doc(), &mut cache);
        assert_eq!(bodies.len(), 1);
        let m = &bodies[0].mesh;
        assert!(m.triangle_count() > 50);
        assert!(
            m.face_names.iter().any(|n| n.ends_with("/end")),
            "{:?}",
            m.face_names
        );
        assert!(m.edges.iter().any(|e| e.name.contains(" & ")));
        let b = m.bounds();
        assert!((b.max.x - b.min.x - 60.0).abs() < 1e-3 && (b.max.z - b.min.z - 8.0).abs() < 1e-3);
        // Cached by (feature, key).
        let again = body_views(h.doc(), &mut cache);
        assert!(Arc::ptr_eq(&again[0].mesh, m));
    }

    #[test]
    fn rollback_suppresses_later_features_in_one_step_and_rolls_forward() {
        let mut h = plate_with_fillet();
        let rows = feature_rows(h.doc());
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Plate_sketch", "Plate", "Fillet1"]);
        assert_eq!(bar_index(&rows), 3);
        let undo_before = h.doc().undo_labels().len();
        // Bar after the plate: the fillet is set aside.
        let batch = rollback_batch(h.doc(), 2).expect("batch");
        h.execute("core.batch", batch, ExecOptions::default())
            .expect("rollback");
        assert_eq!(
            h.doc().undo_labels().len(),
            undo_before + 1,
            "one undo step"
        );
        let rows = feature_rows(h.doc());
        assert_eq!(bar_index(&rows), 2);
        assert_eq!(rows[2].state, RowState::Suppressed);
        let mut cache = MeshCache::default();
        let bodies = body_views(h.doc(), &mut cache);
        assert_eq!(bodies[0].tip_name, "Plate");
        assert!(is_rolled_back_doc(h.doc()));
        assert!(rollback_batch(h.doc(), 2).is_none(), "already there");
        // Roll to the end.
        let batch = rollback_batch(h.doc(), 99).expect("batch");
        h.execute("core.batch", batch, ExecOptions::default())
            .expect("forward");
        let rows = feature_rows(h.doc());
        assert_eq!(bar_index(&rows), 3);
        assert_eq!(rows[2].state, RowState::Ok);
        assert!(!is_rolled_back_doc(h.doc()));
        assert_eq!(body_views(h.doc(), &mut cache)[0].tip_name, "Fillet1");
        // A feature suppressed by hand stays suppressed when rolling forward.
        h.execute(
            "core.object.suppress",
            json!({"object": "Fillet1", "suppressed": true}),
            ExecOptions::default(),
        )
        .expect("suppress");
        let b = rollback_batch(h.doc(), 1).expect("batch");
        h.execute("core.batch", b, ExecOptions::default())
            .expect("rollback");
        let b = rollback_batch(h.doc(), 99).expect("batch");
        h.execute("core.batch", b, ExecOptions::default())
            .expect("forward");
        let f = h.doc().by_name("Fillet1").expect("fillet");
        assert!(f.suppressed && !is_rolled_back(f));
        assert!(!h.doc().by_name("Plate").expect("plate").suppressed);
    }

    #[test]
    fn ghost_bodies_are_the_changed_ones() {
        let h = plate_host();
        let mut cache = MeshCache::default();
        let cur = body_views(h.doc(), &mut cache);
        let (g, r) = ghost_bodies(&cur, &cur);
        assert!(g.is_empty() && r.is_empty());
        let mut host = plate_host();
        let (_, doc) = host
            .preview(
                "core.parameter.set",
                json!({"name": "Plate_thickness", "value": "20 mm", "unit": "mm"}),
            )
            .expect("preview");
        let cur = body_views(host.doc(), &mut cache);
        let prev = body_views(&doc, &mut cache);
        let (g, r) = ghost_bodies(&cur, &prev);
        assert_eq!(g.len(), 1);
        assert_eq!(r, ["Plate"]);
        assert!((g[0].mesh.bounds().max.z - 20.0).abs() < 1e-3);
    }

    #[test]
    fn sketches_are_placed_on_their_plane() {
        let mut h = crate::demo::new_host(Document::new("t"));
        for (op, p) in [
            ("sketch.create", json!({"name": "S"})),
            (
                "sketch.add_circle",
                json!({"sketch": "S", "center": [10, 5], "radius": 4}),
            ),
        ] {
            h.execute(op, p, ExecOptions::default()).expect(op);
        }
        let free = sketch_lines(h.doc(), None, [0; 4], [255; 4]);
        assert_eq!(free.len(), 1);
        assert!(free[0].points.iter().all(|p| p.z.abs() < 1e-12));
        h.execute(
            "design.extrude",
            json!({"profile": "S", "distance": 5, "plane": "XZ", "plane_offset": "3 mm"}),
            ExecOptions::default(),
        )
        .expect("extrude");
        // Used by a feature: hidden unless selected, then on the XZ plane at y = -3.
        assert!(sketch_lines(h.doc(), None, [0; 4], [255; 4]).is_empty());
        let id = h.doc().by_name("S").expect("S").id.to_string();
        let sel = sketch_lines(h.doc(), Some(&id), [0; 4], [255; 4]);
        assert_eq!(sel.len(), 1);
        for p in &sel[0].points {
            assert!((p.y + 3.0).abs() < 1e-9, "{p:?}");
            let r = ((p.x - 10.0).powi(2) + (p.z - 5.0).powi(2)).sqrt();
            assert!((r - 4.0).abs() < 1e-9);
        }
    }
}
