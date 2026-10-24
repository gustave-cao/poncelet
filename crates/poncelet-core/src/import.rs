//! Imported, non-parametric bodies: `design.import` objects.
//!
//! Conception (français) : un corps importé (STEP, ou maillage STL / OBJ / 3MF / glTF) n'a
//! pas d'arbre de
//! construction ; l'objet `design.import` du document porte directement son maillage
//! fermé (propriété `mesh`, JSON compact : positions à plat, triangles, numéro de face
//! STEP par triangle), si bien que le document reste autonome (le fichier source peut
//! disparaître) et se recharge à l'identique. Les noms de face sont
//! `<objet>/imported[<i>]`, `i` étant l'ordre de la face dans le fichier. Le corps se
//! combine ensuite comme les autres (`join`, `cut`, `intersect` d'une fonction qui le
//! vise) ; seuls son matériau ou sa densité sont modifiables.
//!
//! Un maillage importé n'a pas de faces au sens B-rep : les triangles adjacents
//! coplanaires sont regroupés en faces planes (`imported[i]`, numérotées dans l'ordre du
//! premier triangle), si bien qu'une face plane d'un STL se sélectionne, se perce ou se
//! lie comme celle d'un STEP ; une surface courbe reste une face par facette.

use crate::cache::{BuiltShape, StableHasher};
use crate::feature::{Engine, Evaluated, Operation, kernel_error, material_of, operation_of};
use gustave_document::Fault;
use gustave_document::{EvalContext, Object, Value};
use kernel_api::gustave_math::Point3;
use kernel_api::{FaceRole, Mesh, TopoHistory, TopoId};
use kernel_mesh::MeshSolid;
use std::sync::Arc;

/// Kind of imported bodies.
pub const IMPORT_KIND: &str = "design.import";

/// Serialises a mesh for the `mesh` property (face names are not stored: they are
/// rebuilt from the object name).
pub fn mesh_to_json(mesh: &Mesh) -> serde_json::Value {
    let positions: Vec<f64> = mesh
        .positions
        .iter()
        .flat_map(|p| [p.x, p.y, p.z])
        .collect();
    let triangles: Vec<u32> = mesh.triangles.iter().flatten().copied().collect();
    serde_json::json!({
        "positions": positions,
        "triangles": triangles,
        "face_ids": mesh.face_ids,
        "faces": mesh.faces.len(),
    })
}

/// Rebuilds a mesh from the `mesh` property, naming faces `<feature>/imported[i]`.
pub fn mesh_from_json(v: &serde_json::Value, feature: &str) -> Result<Mesh, String> {
    let bad = |what: &str| format!("the stored mesh is unreadable ({what})");
    let nums = |key: &str| -> Result<&Vec<serde_json::Value>, String> {
        v.get(key)
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| bad(key))
    };
    let pos: Vec<f64> = nums("positions")?
        .iter()
        .map(serde_json::Value::as_f64)
        .collect::<Option<_>>()
        .ok_or_else(|| bad("positions"))?;
    let idx = |key: &str| -> Result<Vec<u32>, String> {
        nums(key)?
            .iter()
            .map(|x| x.as_u64().and_then(|u| u32::try_from(u).ok()))
            .collect::<Option<_>>()
            .ok_or_else(|| bad(key))
    };
    let tris = idx("triangles")?;
    let face_ids = idx("face_ids")?;
    let nfaces = v
        .get("faces")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| bad("faces"))? as usize;
    if !pos.len().is_multiple_of(3) || tris.len() % 3 != 0 || nfaces > 10_000_000 {
        return Err(bad("sizes"));
    }
    let positions = pos
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| Point3::new(c[0], c[1], c[2]))
        .collect();
    let triangles = tris
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| [c[0], c[1], c[2]])
        .collect();
    let faces = (0..nfaces as u32)
        .map(|index| TopoId::new(feature, FaceRole::Imported { index }))
        .collect();
    Mesh::new(positions, triangles, face_ids, faces).map_err(|e| bad(&e.to_string()))
}

/// Builds the closed mesh of an imported triangle soup: positions scaled by `scale`,
/// identical vertices merged, degenerate triangles dropped, orientation made outward,
/// adjacent coplanar triangles grouped into planar faces named `<feature>/imported[i]`.
/// Fails (with the reason) if the result is not a closed 2-manifold.
pub fn mesh_from_part(
    part: &kernel_api::io::MeshPart,
    scale: f64,
    feature: &str,
) -> Result<Mesh, String> {
    let positions: Vec<Point3> = part
        .positions
        .iter()
        .map(|p| Point3::new(p.x * scale, p.y * scale, p.z * scale))
        .collect();
    let n = part.triangles.len();
    let mut mesh = Mesh::new(
        positions,
        part.triangles.clone(),
        vec![0; n],
        vec![TopoId::new(feature, FaceRole::Imported { index: 0 })],
    )
    .map_err(|e| e.to_string())?;
    mesh.merge_vertices(0.0);
    // Triangles dégénérés (sommets confondus après fusion) retirés.
    let mut tris: Vec<[u32; 3]> = mesh
        .triangles
        .iter()
        .copied()
        .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
        .collect();
    let mut probe = Mesh::new(
        mesh.positions.clone(),
        tris.clone(),
        vec![0; tris.len()],
        mesh.faces.clone(),
    )
    .map_err(|e| e.to_string())?;
    let stats = probe.edge_stats();
    if tris.is_empty() || !stats.is_closed_manifold() {
        return Err(format!(
            "not a closed solid ({} open, {} non-manifold, {} inconsistently oriented edges)",
            stats.boundary, stats.non_manifold, stats.inconsistent
        ));
    }
    if probe.volume() < 0.0 {
        for t in &mut tris {
            t.swap(1, 2);
        }
    }
    let face_ids = planar_regions(&probe.positions, &tris);
    let nfaces = face_ids.iter().max().map_or(0, |m| m + 1);
    let faces = (0..nfaces)
        .map(|index| TopoId::new(feature, FaceRole::Imported { index }))
        .collect();
    probe = Mesh::new(std::mem::take(&mut probe.positions), tris, face_ids, faces)
        .map_err(|e| e.to_string())?;
    Ok(probe)
}

/// Face number of every triangle: edge-adjacent triangles with the same plane share a
/// face (numbered in order of their first triangle).
fn planar_regions(positions: &[Point3], tris: &[[u32; 3]]) -> Vec<u32> {
    use std::collections::HashMap;
    let plane = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| positions[i as usize]);
        let n = (b - a).cross(c - a);
        let len = n.length();
        let n = if len > 0.0 { n / len } else { n };
        (n, n.dot(a - Point3::ORIGIN))
    };
    let planes: Vec<_> = tris.iter().map(plane).collect();
    let mut edges: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            edges.entry((a.min(b), a.max(b))).or_default().push(i);
        }
    }
    let scale = positions
        .iter()
        .fold(0.0f64, |m, p| {
            m.max(p.x.abs()).max(p.y.abs()).max(p.z.abs())
        })
        .max(1.0);
    let mut face = vec![u32::MAX; tris.len()];
    let mut next = 0u32;
    let mut stack = Vec::new();
    for seed in 0..tris.len() {
        if face[seed] != u32::MAX {
            continue;
        }
        face[seed] = next;
        stack.push(seed);
        let (n0, d0) = planes[seed];
        while let Some(i) = stack.pop() {
            let t = tris[i];
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                for &j in edges
                    .get(&(a.min(b), a.max(b)))
                    .map_or(&[][..], Vec::as_slice)
                {
                    let (n, d) = planes[j];
                    if face[j] == u32::MAX
                        && n.dot(n0) > 1.0 - 1e-9
                        && (d - d0).abs() <= 1e-9 * scale
                    {
                        face[j] = next;
                        stack.push(j);
                    }
                }
            }
        }
        next += 1;
    }
    face
}

impl Engine {
    /// Evaluates a `design.import` object.
    pub(crate) fn evaluate_import(
        &self,
        ctx: &EvalContext<'_>,
        o: &Object,
    ) -> Result<Evaluated, Fault> {
        let operation = operation_of(o)?;
        if operation != Operation::New {
            return Err(
                "an imported body always starts a body (operation `new`); combine it from \
                 another feature instead"
                    .into(),
            );
        }
        let material = material_of(ctx, o, None)?;
        let json = match o.props.get("mesh") {
            Some(Value::Json(j)) => j,
            Some(other) => {
                return Err(format!("`mesh` must be JSON, got {}", other.type_name()).into());
            }
            None => return Err("missing `mesh` (re-import the file with design.import)".into()),
        };
        let mut h = StableHasher::new();
        h.str(&o.kind).str(&o.id.to_string()).str(&o.name);
        hash_json(&mut h, json);
        let key = h.finish();
        if let Some(shape) = self.cache.get(o.id, key) {
            return Ok(Evaluated {
                shape,
                key,
                body: o.name.clone(),
                operation,
                material,
                cached: true,
                extra: Vec::new(),
            });
        }
        let mesh = mesh_from_json(json, &o.name)?;
        let history = TopoHistory {
            generated: mesh.faces.clone(),
            ..TopoHistory::default()
        };
        let solid = MeshSolid::from_mesh(mesh).map_err(kernel_error)?;
        let built = Arc::new(BuiltShape::new(&self.kernel, solid, history)?);
        self.cache.insert(o.id, key, built.clone());
        Ok(Evaluated {
            shape: built,
            key,
            body: o.name.clone(),
            operation,
            material,
            cached: false,
            extra: Vec::new(),
        })
    }
}

pub(crate) fn hash_json(h: &mut StableHasher, v: &serde_json::Value) {
    match v {
        serde_json::Value::Null => {
            h.str("n");
        }
        serde_json::Value::Bool(b) => {
            h.u64(u64::from(*b));
        }
        serde_json::Value::Number(n) => {
            h.f64(n.as_f64().unwrap_or(f64::NAN));
        }
        serde_json::Value::String(s) => {
            h.str(s);
        }
        serde_json::Value::Array(a) => {
            h.u64(a.len() as u64);
            for x in a {
                hash_json(h, x);
            }
        }
        serde_json::Value::Object(m) => {
            h.u64(m.len() as u64);
            for (k, x) in m {
                h.str(k);
                hash_json(h, x);
            }
        }
    }
}

/// Evaluator of `design.import` objects.
#[derive(Debug, Clone)]
pub struct ImportFeature {
    engine: Engine,
}

impl ImportFeature {
    /// Feature using the given shape cache.
    pub fn new(cache: crate::ShapeCache) -> Self {
        Self {
            engine: Engine::with_cache(cache),
        }
    }
}

impl Default for ImportFeature {
    /// Feature using [`crate::ShapeCache::global`].
    fn default() -> Self {
        Self::new(crate::ShapeCache::global().clone())
    }
}

impl gustave_document::Feature for ImportFeature {
    fn kind(&self) -> &'static str {
        IMPORT_KIND
    }

    fn evaluate(
        &self,
        ctx: &EvalContext<'_>,
        object: &Object,
    ) -> Result<gustave_document::Outputs, Fault> {
        self.engine.outputs(ctx, object)
    }
}

/// A valid, unused object name derived from `wanted` (letters, digits and `_`).
pub(crate) fn object_name(
    doc: &gustave_document::Document,
    wanted: &str,
    taken: &[String],
) -> String {
    let mut base: String = wanted
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(100)
        .collect();
    let base_trim = base.trim_matches('_').to_string();
    base = if base_trim.is_empty() {
        "Import".into()
    } else {
        base_trim
    };
    if !base.chars().next().is_some_and(char::is_alphabetic) {
        base = format!("B_{base}");
    }
    let free = |n: &str| doc.by_name(n).is_none() && !taken.iter().any(|t| t == n);
    if free(&base) {
        return base;
    }
    (2..)
        .map(|i| format!("{base}{i}"))
        .find(|n| free(n))
        .unwrap_or(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_json_roundtrip_and_names() {
        let k = kernel_mesh::MeshKernel::new();
        let p = kernel_api::Profile::rectangle(
            kernel_api::gustave_math::Transform3::IDENTITY,
            0.0,
            0.0,
            2.0,
            3.0,
        )
        .expect("profile");
        let s = kernel_api::Kernel::extrude(&k, &p, &kernel_api::ExtrudeParams::new("E", 4.0))
            .expect("extrude")
            .shape;
        let j = mesh_to_json(s.mesh());
        let m = mesh_from_json(&j, "Imp").expect("back");
        assert_eq!(m.positions, s.mesh().positions);
        assert_eq!(m.triangles, s.mesh().triangles);
        assert_eq!(m.faces[0].to_string(), "Imp/imported[0]");
        assert!(mesh_from_json(&serde_json::json!({"positions": [1]}), "x").is_err());
        let doc = gustave_document::Document::new("t");
        assert_eq!(object_name(&doc, "peg-1 é", &[]), "peg_1_é");
        assert_eq!(object_name(&doc, "3d", &[]), "B_3d");
        assert_eq!(object_name(&doc, "", &["Import".into()]), "Import2");
    }
}
