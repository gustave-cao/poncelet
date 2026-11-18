//! Anchor rules: how an anchor of an element is found on its shape.
//!
//! Conception (français, lot L3 du doc 19, doc 21 §2.2) : un repère d'accroche garde ses
//! valeurs (origine, axe X, normale) **et** la règle qui les a données :
//! - `base` : centre du dessous de la boîte englobante, normale +Z ;
//! - `origin` : origine de la pièce d'origine, axes du monde ;
//! - `face` : centre d'une face plane, normale vers l'intérieur du corps ;
//! - `edge` : une arête nommée (nom persistant `A & B`). Arête **fermée** (bord d'un
//!   trou, d'un cylindre) : origine au centre du cercle, normale selon son axe, tournée
//!   vers la matière, axe X vers le premier point du bord. Arête **ouverte** (arête
//!   d'une charnière, d'un coin) : origine au milieu, axe X le long de l'arête, normale
//!   sur la bissectrice des deux faces, vers la matière ;
//! - `point` : un sommet nommé (`A & B & C`) ou un point donné (point de construction,
//!   coordonnées) ; normale choisie (+Z par défaut).
//!
//! Pour une forme figée, la règle n'est qu'une indication (les valeurs suffisent). Pour un
//! gabarit paramétrique, elle est **réappliquée** sur la forme produite avec les
//! paramètres de l'insertion : le repère « dessous » d'un clip plus haut reste dessous,
//! le centre d'un trou plus large reste au centre (noms persistants des faces et arêtes du
//! gabarit, stables tant que sa topologie ne change pas).

use super::Anchor;
use crate::cache::BuiltShape;
use crate::placement::Frame;
use gustave_document::Fault;
use gustave_math::{Point3, Vec3};
use kernel_api::{EdgeId, TopoId, VertexId};
use serde::{Deserialize, Serialize};

/// How an anchor is found on the shape of an element (element coordinates).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AnchorRule {
    /// Bottom of the bounding box, at its centre, normal +Z.
    Base,
    /// Origin of the source part, world axes.
    Origin,
    /// Centre of a planar face, normal into the body.
    Face {
        /// Persistent face name.
        face: String,
    },
    /// Centre of a closed edge (axis normal) or middle of an open edge (X along it).
    Edge {
        /// Persistent edge name (`A & B`).
        edge: String,
    },
    /// A vertex of the body or a fixed point, with a chosen normal.
    Point {
        /// Persistent vertex name (`A & B & C`); `None`: the point `at`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        vertex: Option<String>,
        /// Fixed point (mm), when no vertex is named.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<[f64; 3]>,
        /// Normal (into the element), default +Z.
        #[serde(default = "plus_z")]
        normal: [f64; 3],
    },
}

fn plus_z() -> [f64; 3] {
    [0.0, 0.0, 1.0]
}

impl AnchorRule {
    /// `base`, `origin`, `face`, `edge` or `point`.
    pub fn kind(&self) -> &'static str {
        match self {
            AnchorRule::Base => "base",
            AnchorRule::Origin => "origin",
            AnchorRule::Face { .. } => "face",
            AnchorRule::Edge { .. } => "edge",
            AnchorRule::Point { .. } => "point",
        }
    }
}

pub(crate) fn arr(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn lost(name: &str, what: &str) -> Fault {
    Fault::new(
        crate::codes::ELEMENT_ANCHOR_LOST,
        format!("anchor `{name}`: {what}"),
    )
    .with("anchor", name)
    .with("detail", what)
}

/// Area-weighted outward normal of the faces `ids` of a mesh (not normalised).
fn face_normal(shape: &BuiltShape, id: &TopoId) -> Vec3 {
    let mesh = shape.solid.mesh();
    let idx: Vec<u32> = mesh
        .faces
        .iter()
        .enumerate()
        .filter(|(_, f)| *f == id || f.descends_from(id))
        .map(|(i, _)| i as u32)
        .collect();
    let mut n = Vec3::ZERO;
    for (t, f) in mesh.face_ids.iter().enumerate() {
        if idx.contains(f) {
            let [a, b, c] = mesh.triangle(t);
            n += (b - a).cross(c - a) * 0.5;
        }
    }
    n
}

/// X axis of a frame of normal `n` (the canonical one of the sketches).
fn canonical_x(n: Vec3) -> Option<Vec3> {
    Frame::canonical(Point3::ORIGIN, n).map(|f| f.x)
}

/// Anchor `name` found by `rule` on `shape` (element coordinates).
pub fn resolve(rule: &AnchorRule, name: &str, shape: &BuiltShape) -> Result<Anchor, Fault> {
    let mesh = shape.solid.mesh();
    let make = |o: Point3, x: Vec3, n: Vec3| Anchor {
        name: name.to_string(),
        origin: [o.x, o.y, o.z],
        x: arr(x),
        normal: arr(n),
        rule: Some(rule.clone()),
    };
    match rule {
        AnchorRule::Base => {
            let b = mesh.bbox();
            Ok(make(
                Point3::new(
                    0.5 * (b.min.x + b.max.x),
                    0.5 * (b.min.y + b.max.y),
                    b.min.z,
                ),
                Vec3::X,
                Vec3::Z,
            ))
        }
        AnchorRule::Origin => Ok(make(Point3::ORIGIN, Vec3::X, Vec3::Z)),
        AnchorRule::Face { face } => {
            let id: TopoId = face
                .trim()
                .parse()
                .map_err(|e: kernel_api::ParseIdError| lost(name, &e.to_string()))?;
            let ids: Vec<TopoId> = shape
                .faces
                .iter()
                .filter(|f| f.id == id || f.id.descends_from(&id))
                .map(|f| f.id.clone())
                .collect();
            if ids.is_empty() {
                return Err(lost(name, &format!("face `{face}` is not on the body")));
            }
            let (c, n) = crate::placement::planar_faces(shape, &ids[..1])?;
            let inward = -n;
            let x = canonical_x(inward).ok_or_else(|| lost(name, "the face has no normal"))?;
            Ok(make(c, x, inward))
        }
        AnchorRule::Edge { edge } => {
            let id: EdgeId = edge
                .trim()
                .parse()
                .map_err(|e: kernel_api::ParseIdError| lost(name, &e.to_string()))?;
            let topo = shape.solid.topology();
            let found = topo.find_edges(&id);
            let e = found
                .first()
                .map(|e| &e.descriptor)
                .ok_or_else(|| lost(name, &format!("edge `{edge}` is not on the body")))?;
            let n1 = face_normal(shape, &e.id.faces[0]);
            let n2 = face_normal(shape, &e.id.faces[1]);
            if e.closed {
                let pts: &[Point3] = match e.points.split_last() {
                    Some((_, rest)) if rest.len() >= 3 => rest,
                    _ => return Err(lost(name, "the closed edge has too few points")),
                };
                let k = 1.0 / pts.len() as f64;
                let c = pts.iter().fold(Vec3::ZERO, |acc, p| acc + p.to_vec() * k);
                let c = Point3::ORIGIN + c;
                // Normale de Newell du contour, puis orientée vers la matière : à l'opposé
                // de la face plane voisine qui lui est parallèle (le dessus d'un plot, la
                // face où débouche un trou).
                let mut newell = Vec3::ZERO;
                for (i, p) in pts.iter().enumerate() {
                    let q = pts[(i + 1) % pts.len()];
                    newell += (p.to_vec()).cross(q.to_vec());
                }
                let axis = newell
                    .normalized()
                    .ok_or_else(|| lost(name, "the closed edge is degenerate"))?;
                let flat = [n1, n2]
                    .into_iter()
                    .filter_map(|n| n.normalized())
                    .find(|n| n.dot(axis).abs() > 0.9);
                let inward = match flat {
                    Some(n) => -n,
                    None => {
                        let b = mesh.bbox();
                        let centre = Point3::new(
                            0.5 * (b.min.x + b.max.x),
                            0.5 * (b.min.y + b.max.y),
                            0.5 * (b.min.z + b.max.z),
                        );
                        if (centre - c).dot(axis) >= 0.0 {
                            axis
                        } else {
                            -axis
                        }
                    }
                };
                let x = (pts[0] - c) - inward * (pts[0] - c).dot(inward);
                let x = x
                    .normalized()
                    .or_else(|| canonical_x(inward))
                    .ok_or_else(|| lost(name, "the closed edge is degenerate"))?;
                Ok(make(c, x, inward))
            } else {
                let (Some(a), Some(b)) = (e.points.first(), e.points.last()) else {
                    return Err(lost(name, "the edge has no points"));
                };
                let x = (*b - *a)
                    .normalized()
                    .ok_or_else(|| lost(name, "the edge has no length"))?;
                let bis = -(n1.normalized().unwrap_or(Vec3::ZERO)
                    + n2.normalized().unwrap_or(Vec3::ZERO));
                let inward = (bis - x * bis.dot(x))
                    .normalized()
                    .or_else(|| {
                        let m = -n1;
                        (m - x * m.dot(x)).normalized()
                    })
                    .ok_or_else(|| lost(name, "the faces of the edge give no normal"))?;
                Ok(make(e.midpoint, x, inward))
            }
        }
        AnchorRule::Point { vertex, at, normal } => {
            let n = Vec3::new(normal[0], normal[1], normal[2])
                .normalized()
                .ok_or_else(|| lost(name, "the normal is zero"))?;
            let p = match (vertex, at) {
                (Some(v), _) => {
                    let id: VertexId = v
                        .trim()
                        .parse()
                        .map_err(|e: kernel_api::ParseIdError| lost(name, &e.to_string()))?;
                    shape
                        .solid
                        .topology()
                        .vertices
                        .iter()
                        .find(|t| t.descriptor.id == id)
                        .map(|t| t.descriptor.position)
                        .ok_or_else(|| lost(name, &format!("vertex `{v}` is not on the body")))?
                }
                (None, Some(a)) => Point3::new(a[0], a[1], a[2]),
                (None, None) => return Err(lost(name, "no vertex nor point given")),
            };
            let x = canonical_x(n).ok_or_else(|| lost(name, "the normal is zero"))?;
            Ok(make(p, x, n))
        }
    }
}

/// Default name of an anchor of this rule (`Base`, `Origin`, `Face`, `Edge`, `Point`).
pub fn default_name(rule: &AnchorRule) -> &'static str {
    match rule {
        AnchorRule::Base => super::ANCHOR_BASE,
        AnchorRule::Origin => super::ANCHOR_ORIGIN,
        AnchorRule::Face { .. } => "Face",
        AnchorRule::Edge { .. } => "Edge",
        AnchorRule::Point { .. } => "Point",
    }
}
