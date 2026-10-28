//! Read-only views of a Poncelet document for the interface: display meshes of the
//! bodies, sketches placed on their plane, rows of the construction tree, and the
//! operations of the rollback bar. Pure functions on the document, tested without a
//! window.
//!
//! Barre de reprise : c'est celle du cœur (ADR-0015, `Document::rollback`). La déplacer
//! exécute `core.rollback.set` (une étape d'annulation) ; les fonctions sous la barre sont
//! « mises de côté » (ni recalculées ni affichées, état distinct de la désactivation) et
//! toute fonction créée pendant que la barre est remontée s'insère juste au-dessus d'elle.
//! Les paramètres ne sont jamais mis de côté (ils sont globaux).

use gustave_document::{Document, EvalContext, Object, ObjectId, ObjectState, Value};
use gustave_shell::doc_view::fault_text;
use gustave_viewport::{SceneLine, Vec3, ViewEdge, ViewMesh};
use poncelet_core::assembly::{
    AssemblyStatus, Interference, InterferenceOptions, MATE_KIND, OCCURRENCE_KIND, assembly_status,
    component_of, interferences, occurrence_pose, occurrences,
};
use poncelet_core::kernel_api::Mesh;
use poncelet_core::{
    BuiltShape, Frame, ShapeCache, SketchPlane, bodies, is_design_kind, key_from_text,
};
use serde_json::{Value as Json, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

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
    /// Suppressed by hand.
    Suppressed,
    /// Disabled by a deletion (`disabled_reason`, ADR-0019): transparent in its body.
    Disabled(String),
    /// Below the rollback bar (not evaluated).
    RolledBack,
    /// Evaluated without the listed features of its body, which are in error (review
    /// R-801: a failed feature is transparent like a suppressed one).
    Bypassed(String),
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
    /// Designations of the threads the feature records (thread, tapped hole), for its
    /// tooltip.
    pub detail: Option<String>,
    /// Component of an assembly occurrence (the occurrence is shown under it).
    pub parent: Option<ObjectId>,
    /// Variant refining the icon of the row: the `operation` of an extrusion (`cut`) or
    /// the `pattern` of a repetition (`circular`) (lot K, K4, R-2155).
    pub variant: Option<String>,
}

/// State of an object for the tree (texts in the interface language, R-402).
pub fn row_state(doc: &Document, o: &Object) -> RowState {
    if doc.is_rolled_back(o.id) {
        return RowState::RolledBack;
    }
    if o.suppressed {
        // Désactivée par une suppression (E-50) : sa raison ; « à réparer » quand une
        // référence est perdue (l'assistant de réparation la propose alors).
        return match poncelet_core::rebuild::disabled_fault(o) {
            Some(f) if poncelet_core::dressup::is_needs_repair(&f) => {
                RowState::NeedsRepair(fault_text(&f))
            }
            Some(f) => RowState::Disabled(fault_text(&f)),
            None => RowState::Suppressed,
        };
    }
    match doc.state(o.id) {
        ObjectState::Ok => match doc.outputs(o.id).and_then(|out| out.get("bypassed")) {
            Some(Value::List(names)) if !names.is_empty() => RowState::Bypassed(
                names
                    .iter()
                    .filter_map(|n| match n {
                        Value::Text(t) => Some(t.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join(" », « "),
            ),
            _ => RowState::Ok,
        },
        ObjectState::Dirty => RowState::Dirty,
        ObjectState::Error(f) if poncelet_core::dressup::is_needs_repair(&f) => {
            RowState::NeedsRepair(fault_text(&f))
        }
        ObjectState::Error(f) => RowState::Error(fault_with_edge(&f)),
        ObjectState::Blocked(f) => RowState::Blocked(fault_text(&f)),
    }
}

/// Text of a fault, followed by the readable name of the failing edge of a fillet or a
/// chamfer when the core designates it (`edge` parameter, R-1145).
pub fn fault_with_edge(f: &gustave_document::Fault) -> String {
    let text = fault_text(f);
    match f.params.get("edge").and_then(serde_json::Value::as_str) {
        Some(edge) => format!(
            "{text} {}",
            gustave_widgets::Msg::FailingEdge.fmt(&[&readable_element(edge)])
        ),
        None => text,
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
            rolled_back: doc.is_rolled_back(o.id),
            detail: thread_designations(doc, o.id),
            parent: match o.props.get("component") {
                Some(Value::Ref(c)) if o.kind == OCCURRENCE_KIND => Some(*c),
                _ => None,
            },
            variant: row_variant(o),
        })
        .collect()
}

/// Variant of a row for its icon (R-2155): `operation` of an extrusion, `pattern` of a
/// repetition.
fn row_variant(o: &Object) -> Option<String> {
    let key = match o.kind.as_str() {
        "design.extrude" => "operation",
        "design.pattern" => "pattern",
        _ => return None,
    };
    match o.props.get(key) {
        Some(Value::Text(t)) => Some(t.clone()),
        _ => None,
    }
}

/// Threads recorded by a feature (`threads` output of a thread or a tapped hole).
pub fn recorded_threads(doc: &Document, id: ObjectId) -> Vec<Json> {
    match doc.outputs(id).and_then(|o| o.get("threads")) {
        Some(Value::Json(Json::Array(l))) => l.clone(),
        _ => Vec::new(),
    }
}

fn thread_designations(doc: &Document, id: ObjectId) -> Option<String> {
    let d: Vec<String> = recorded_threads(doc, id)
        .iter()
        .filter_map(|t| t["designation"].as_str().map(String::from))
        .collect();
    (!d.is_empty()).then(|| d.join(", "))
}

/// Ids shown as hidden in the tree and the 3D view: objects carrying the persistent
/// `hidden` property, and every feature of a hidden body (`design.visibility.set`).
pub fn hidden_ids(doc: &Document) -> HashSet<ObjectId> {
    let mut out: HashSet<ObjectId> = doc
        .objects()
        .filter(|o| poncelet_core::is_hidden(o))
        .map(|o| o.id)
        .collect();
    for b in bodies(doc).into_iter().filter(|b| b.hidden) {
        out.extend(
            b.features
                .iter()
                .filter_map(|n| doc.by_name(n).map(|o| o.id)),
        );
    }
    out
}

/// Names of the hidden bodies.
pub fn hidden_bodies(doc: &Document) -> HashSet<String> {
    bodies(doc)
        .into_iter()
        .filter(|b| b.hidden)
        .map(|b| b.name)
        .collect()
}

/// `design.visibility.set` parameters showing or hiding `object` (a body is hidden as a
/// whole, whichever of its features is named).
pub fn visibility_params(object: &str, hidden: bool) -> Json {
    json!({"objects": [object], "hidden": hidden})
}

// ---------------------------------------------------------------------- threads

/// Face names carrying a thread → its designation (cosmetic threads: the threaded
/// face; modelled ones: their flank, crest and root faces).
pub fn thread_faces(doc: &Document) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for o in doc.objects() {
        for t in recorded_threads(doc, o.id) {
            let d = t["designation"].as_str().unwrap_or_default().to_string();
            for f in t["faces"].as_array().into_iter().flatten() {
                if let Some(f) = f.as_str() {
                    out.entry(f.to_string()).or_insert_with(|| d.clone());
                }
            }
        }
    }
    out
}

/// Axis of a cylindrical face of a display mesh: point on the axis, unit direction,
/// signed radius (> 0 when the normals point away from the axis), extent along the axis
/// `(tmin, tmax)` from the point. `None` when the face is not (close to) a cylinder.
pub fn cylinder_of_face(mesh: &ViewMesh, face: u32) -> Option<(Vec3, Vec3, f64, (f64, f64))> {
    let v3 = |a: [f32; 3]| Vec3::new(f64::from(a[0]), f64::from(a[1]), f64::from(a[2]));
    let verts: Vec<(Vec3, Vec3)> = mesh
        .vertex_faces
        .iter()
        .enumerate()
        .filter(|(_, f)| **f == face)
        .filter_map(|(i, _)| {
            let n = v3(*mesh.normals.get(i)?).normalized()?;
            Some((v3(*mesh.positions.get(i)?), n))
        })
        .collect();
    let &(p0, n0) = verts.first()?;
    // Normale la plus perpendiculaire à la première : l'axe est leur produit vectoriel.
    // (La plus opposée, prise auparavant, est exactement antiparallèle sur un trou à
    // nombre pair de facettes : produit nul, trou ignoré — revue doc 19, R-1142.)
    let &(pk, nk) = verts
        .iter()
        .max_by(|a, b| a.1.cross(n0).length().total_cmp(&b.1.cross(n0).length()))?;
    if nk.cross(n0).length() < 0.3 {
        return None;
    }
    let axis = n0.cross(nk).normalized()?;
    // p0 − r·n0 = pk − r·nk dans le plan perpendiculaire à l'axe.
    let flat = |v: Vec3| v - axis * v.dot(axis);
    let dn = flat(nk - n0);
    let r = flat(pk - p0).dot(dn) / dn.dot(dn).max(1e-12);
    if !r.is_finite() || r.abs() < 1e-6 {
        return None;
    }
    let c = p0 - n0 * r;
    // Toutes les normales perpendiculaires à l'axe, tous les points à |r| de l'axe.
    let tol = r.abs() * 0.05 + 1e-3;
    let cylinder = verts
        .iter()
        .all(|(p, n)| n.dot(axis).abs() < 0.1 && ((flat(*p - c)).length() - r.abs()).abs() < tol);
    if !cylinder {
        return None;
    }
    let (mut t0, mut t1) = (f64::INFINITY, f64::NEG_INFINITY);
    for (p, _) in &verts {
        let t = (*p - c).dot(axis);
        t0 = t0.min(t);
        t1 = t1.max(t);
    }
    Some((c, axis, r, (t0, t1)))
}

/// Lines showing the cosmetic threads of `doc` in the 3D view (revue doc 19, R-516):
/// rings on the threaded face every pitch, and the root diameter as circles at both
/// ends (minor diameter of an external thread, major diameter of a tapped hole).
/// `bodies`: (scene key, mesh) of the shown bodies.
/// Whether the face named `name` is `target` or comes from it through the wrappers of
/// the later features (boolean inputs `in0(…)`, pattern copies `i2(…)`).
fn descends_from(name: &str, target: &poncelet_core::kernel_api::TopoId) -> bool {
    use poncelet_core::kernel_api::FaceRole;
    let Ok(id) = poncelet_core::parse_topo_id(name) else {
        return false;
    };
    let mut cur = &id;
    loop {
        if cur == target {
            return true;
        }
        match &cur.role {
            FaceRole::FromInput { original, .. } | FaceRole::Instance { original, .. } => {
                cur = original;
            }
            _ => return false,
        }
    }
}

/// Meshes on which the cosmetic rings are drawn: the shown bodies, and the ghosts of the
/// dialog preview instead of the bodies they replace (a face brought to size exists in
/// the ghost only; revue doc 19, lot H2, R-1562).
pub fn thread_ring_meshes(
    items: &[gustave_viewport::SceneItem],
    replaced: &[String],
) -> Vec<(String, Arc<ViewMesh>)> {
    items
        .iter()
        .filter(|it| it.key.starts_with("ghost:") || (it.pickable && !replaced.contains(&it.key)))
        .map(|it| (it.key.clone(), it.mesh.clone()))
        .collect()
}

pub fn cosmetic_thread_lines(
    doc: &Document,
    bodies: &[(String, Arc<ViewMesh>)],
    color: [u8; 4],
) -> Vec<SceneLine> {
    let mut out = Vec::new();
    for o in doc.objects() {
        for t in recorded_threads(doc, o.id) {
            if t["representation"].as_str().unwrap_or("cosmetic") != "cosmetic" {
                continue;
            }
            let external = t["kind"].as_str() == Some("external");
            let pitch = t["pitch_mm"]
                .as_f64()
                .or_else(|| t["tpi"].as_f64().filter(|v| *v > 0.0).map(|tpi| 25.4 / tpi));
            for name in t["faces"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Json::as_str)
            {
                // R-1142 : la face filetée peut avoir été renommée en aval (booléen
                // `in0(…)`, copie `i2(…)`) : on suit son ascendance.
                let target = poncelet_core::parse_topo_id(name).ok();
                let faces = bodies.iter().flat_map(|(_, mesh)| {
                    mesh.face_names
                        .iter()
                        .enumerate()
                        .filter(|(_, n)| {
                            n.as_str() == name
                                || target.as_ref().is_some_and(|t| descends_from(n, t))
                        })
                        .map(move |(f, _)| (mesh, f as u32))
                });
                for (mesh, f) in faces {
                    let Some((c, axis, r, (t0, t1))) = cylinder_of_face(mesh, f) else {
                        continue;
                    };
                    let radius = r.abs();
                    let pitch = pitch.filter(|p| *p > 0.0).unwrap_or(radius * 0.15);
                    // Fond du filet : diamètre mineur (vis) ou majeur (taraudage).
                    let root = if external {
                        (radius - 0.6134 * pitch).max(radius * 0.5)
                    } else {
                        radius + 0.5413 * pitch
                    };
                    // Étendue filetée : toute la face, ou `length_mm` depuis l'extrémité
                    // libre (la plus éloignée du centre du corps).
                    let (mut a, mut b) = (t0, t1);
                    if let Some(len) = t["length_mm"].as_f64().filter(|l| *l > 0.0 && *l < t1 - t0)
                    {
                        let centre = mesh.bounds().center();
                        let mid = (centre - c).dot(axis);
                        if (mid - t0).abs() > (mid - t1).abs() {
                            b = t0 + len;
                        } else {
                            a = t1 - len;
                        }
                    }
                    let (u, v) = {
                        let any = if axis.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
                        let u = axis.cross(any).normalized().unwrap_or(Vec3::X);
                        (u, axis.cross(u))
                    };
                    let ring = |t: f64, rad: f64| -> Vec<Vec3> {
                        (0..=48)
                            .map(|i| {
                                let ang = std::f64::consts::TAU * f64::from(i) / 48.0;
                                c + axis * t + (u * ang.cos() + v * ang.sin()) * rad
                            })
                            .collect()
                    };
                    // Anneaux sur la surface (légèrement au-dessus pour rester visibles).
                    let surface = if external {
                        radius * 1.004
                    } else {
                        radius * 0.996
                    };
                    let n = (((b - a) / pitch).floor() as usize).clamp(1, 80);
                    let step = (b - a) / n as f64;
                    for k in 0..=n {
                        out.push(SceneLine {
                            points: ring(a + step * k as f64, surface),
                            color,
                            on_top: false,
                        });
                    }
                    // Diamètre de fond : cercles aux deux extrémités (sur les faces
                    // d'extrémité, comme sur un dessin).
                    for t in [a, b] {
                        out.push(SceneLine {
                            points: ring(t, root),
                            color,
                            on_top: false,
                        });
                    }
                }
            }
        }
    }
    out
}

/// Human description of a face for the selection overlay and the 3D tooltip: the part
/// of a modelled thread (`Thread1/flank[+]` → « filetage modélisé : flanc + »), or the
/// designation of the thread it carries. `None` for other faces.
pub fn face_role_label(name: &str, threads: &HashMap<String, String>) -> Option<String> {
    use gustave_widgets::Msg;
    use poncelet_core::kernel_api::{FaceRole, ThreadPart};
    let id = poncelet_core::parse_topo_id(name).ok()?;
    let mut cur = &id;
    // Le rôle d'origine : on traverse les enveloppes des booléens (`in0(…)`) et les
    // copies (`i2(…)`) jusqu'à la face génératrice.
    let part = loop {
        match &cur.role {
            FaceRole::Thread { part } => break Some(*part),
            FaceRole::FromInput { original, .. } | FaceRole::Instance { original, .. } => {
                cur = original;
            }
            _ => break None,
        }
    };
    let designation = threads.get(name).cloned();
    match part {
        Some(p) => {
            let what = match p {
                ThreadPart::FlankPlus => Msg::ThreadPartFlankPlus,
                ThreadPart::FlankMinus => Msg::ThreadPartFlankMinus,
                ThreadPart::Crest => Msg::ThreadPartCrest,
                ThreadPart::Root => Msg::ThreadPartRoot,
                ThreadPart::Runout => Msg::ThreadPartRunout,
            }
            .text();
            let text = Msg::RoleThread.fmt(&[&what]);
            Some(match designation {
                Some(d) => format!("{text} · {d}"),
                None => text,
            })
        }
        None => designation.map(|d| Msg::RoleCosmeticThread.fmt(&[&d])),
    }
}

// ------------------------------------------------------------------ noms lisibles

/// Business words of a face role, without the feature: « Face d'extrémité » (or, `short`,
/// « extrémité » for edge names). The feature is the one that created the face (boolean
/// wrappers are crossed).
fn face_parts(id: &poncelet_core::kernel_api::TopoId, short: bool) -> (String, String) {
    use gustave_widgets::Msg;
    use poncelet_core::kernel_api::FaceRole;
    let pick = |long: Msg, brief: Msg| if short { brief } else { long };
    let role = match &id.role {
        FaceRole::StartCap => pick(Msg::FaceStart, Msg::ShortStart).text().to_string(),
        FaceRole::EndCap => pick(Msg::FaceEnd, Msg::ShortEnd).text().to_string(),
        FaceRole::Side { segment_index, .. } => {
            pick(Msg::FaceSide, Msg::ShortSide).fmt(&[segment_index])
        }
        FaceRole::Revolved { segment_index, .. } => {
            pick(Msg::FaceRevolved, Msg::ShortRevolved).fmt(&[segment_index])
        }
        FaceRole::FromInput { original, .. } => return face_parts(original, short),
        FaceRole::Imported { index } => Msg::FaceImported.fmt(&[index]),
        FaceRole::Fillet { .. } => pick(Msg::FaceFillet, Msg::ShortFillet).text().to_string(),
        FaceRole::Chamfer { .. } => pick(Msg::FaceChamfer, Msg::ShortChamfer).text().to_string(),
        FaceRole::Corner { .. } => pick(Msg::FaceCorner, Msg::ShortCorner).text().to_string(),
        FaceRole::Instance { index, original } => {
            let (f, r) = face_parts(original, short);
            return (f, Msg::FaceCopy.fmt(&[&r, index]));
        }
        FaceRole::Offset { .. } => pick(Msg::FaceOffset, Msg::ShortOffset).text().to_string(),
        FaceRole::Thread { .. } => pick(Msg::FaceThread, Msg::ShortThread).text().to_string(),
    };
    (id.feature.clone(), role)
}

/// `true` when ` & ` joins two faces at the top level of `name` (an edge), not inside the
/// brackets of a face role.
fn top_level_and(name: &str) -> bool {
    let mut depth = 0i32;
    for (i, c) in name.char_indices() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth -= 1,
            ' ' if depth == 0 && name[i..].starts_with(" & ") => return true,
            _ => {}
        }
    }
    false
}

/// Readable name of a face, an edge (`A & B`), a sketch point (`Sketch/P3`) or a
/// construction object, in the interface language: « Face d'extrémité de Plaque »,
/// « Arête extrémité / latérale 3 (Plaque) », « Point 3 de Esquisse2 ». Unknown names
/// are returned as they are (the persistent name stays in the tooltips).
pub fn readable_element(name: &str) -> String {
    use gustave_widgets::Msg;
    let face = |n: &str, short: bool| {
        poncelet_core::parse_topo_id(n.trim())
            .ok()
            .map(|id| face_parts(&id, short))
    };
    // Une face de congé nomme ses deux faces entre crochets (`Congé1/fillet[A & B]`) :
    // c'est une face, pas une arête (revue doc 19, lot H2, R-1554).
    if top_level_and(name) {
        let base = name.split(" #").next().unwrap_or(name);
        // Coupure au premier niveau seulement (revue doc 19, lot H3, R-1607) : la face
        // d'un congé nomme les deux faces qu'il raccorde entre crochets (« Congé1/fillet[A
        // & B] & Extrusion1/end ») ; couper aussi dedans affichait le nom interne brut.
        let parts: Vec<_> = crate::workbench::edge_faces(base)
            .iter()
            .map(|n| face(n, true))
            .collect();
        if parts.len() == 2
            && let (Some((fa, ra)), Some((fb, rb))) = (&parts[0], &parts[1])
        {
            return if fa == fb {
                Msg::EdgeBetween.fmt(&[ra, rb, fa])
            } else {
                Msg::EdgeBetweenFeatures.fmt(&[ra, fa, rb, fb])
            };
        }
        return name.to_string();
    }
    if let Some((sketch, p)) = name.rsplit_once("/P")
        && let Ok(n) = p.parse::<u32>()
    {
        // Numérotation affichée depuis 1 (R-317) ; le nom interne reste `P0`.
        return Msg::SketchPointName.fmt(&[&(n + 1), &sketch]);
    }
    match face(name, false) {
        Some((f, r)) => Msg::FaceOf.fmt(&[&r, &f]),
        None => name.to_string(),
    }
}

/// Readable summary of several picked elements: « 4 arêtes de Plaque » when they are all
/// edges (or faces) of one body, the readable names otherwise.
pub fn readable_list(items: &[(bool, String, String)]) -> String {
    use gustave_widgets::Msg;
    let same_body = items.windows(2).all(|w| w[0].1 == w[1].1);
    if items.len() > 2 && same_body && !items[0].1.is_empty() {
        if items.iter().all(|i| i.0) {
            return Msg::EdgesOf.fmt(&[&items.len(), &items[0].1]);
        }
        if items.iter().all(|i| !i.0) {
            return Msg::FacesOf.fmt(&[&items.len(), &items[0].1]);
        }
    }
    items
        .iter()
        .map(|i| readable_element(&i.2))
        .collect::<Vec<_>>()
        .join(", ")
}

// ------------------------------------------------------------------ points d'esquisse

/// A point of a sketch shown in the 3D view (doc 17 E-15).
#[derive(Debug, Clone, PartialEq)]
pub struct SketchPoint3 {
    /// Sketch name.
    pub sketch: String,
    /// Persistent reference `<sketch>/P<id>` (design.hole `points`).
    pub name: String,
    /// Position in the part (mm).
    pub position: Vec3,
    /// Construction point (or only on construction geometry).
    pub construction: bool,
}

/// Points of the sketches of `doc` (`design.sketch.points`), hidden sketches excepted.
pub fn sketch_points_3d(doc: &Document, hidden: &HashSet<ObjectId>) -> Vec<SketchPoint3> {
    let mut out = Vec::new();
    for o in doc.objects() {
        if o.kind != poncelet_core::SKETCH_KIND || hidden.contains(&o.id) {
            continue;
        }
        let Ok(points) = poncelet_core::sketch_points(doc, o.id) else {
            continue;
        };
        for p in points {
            out.push(SketchPoint3 {
                sketch: o.name.clone(),
                name: p.name,
                position: Vec3::new(p.position[0], p.position[1], p.position[2]),
                construction: p.construction,
            });
        }
    }
    out
}

/// Planar face and body carrying a sketch placed on a face (props `face` and
/// `support`), for a hole drilled at its points.
pub fn sketch_face_support(doc: &Document, sketch: &str) -> Option<(String, String)> {
    let o = doc.by_name(sketch)?;
    let face = match o.props.get("face") {
        Some(Value::Json(j)) => j.get(0)?.get("id")?.as_str()?.to_string(),
        _ => return None,
    };
    let body = match o.props.get("support") {
        Some(Value::Ref(b)) => {
            let n = doc.get(*b)?.name.clone();
            poncelet_core::find_body(doc, &n).map_or(n, |b| b.name)
        }
        _ => return None,
    };
    Some((face, body))
}

/// Gauge planes of the taper threads of `doc` (`gauge_plane` output): a circle of the
/// gauge diameter in the plane, a square outline around it and a short stretch of the
/// thread axis, so that the plane reads as a datum in the 3D view.
pub fn gauge_lines(doc: &Document, hidden: &HashSet<ObjectId>, color: [u8; 4]) -> Vec<SceneLine> {
    let mut out = Vec::new();
    for o in doc.objects() {
        if o.kind != poncelet_core::THREAD_KIND || hidden.contains(&o.id) {
            continue;
        }
        let Some(Value::Json(g)) = doc.outputs(o.id).and_then(|out| out.get("gauge_plane")) else {
            continue;
        };
        let v = |k: &str| -> Option<Vec3> {
            let a = g[k].as_array()?;
            Some(Vec3::new(
                a.first()?.as_f64()?,
                a.get(1)?.as_f64()?,
                a.get(2)?.as_f64()?,
            ))
        };
        let (Some(c), Some(n)) = (v("origin"), v("normal")) else {
            continue;
        };
        let Some(n) = n.normalized() else { continue };
        let r = 0.5 * g["gauge_diameter_mm"].as_f64().unwrap_or(1.0).max(0.1);
        let u = if n.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
        let Some(a) = (u - n * u.dot(n)).normalized() else {
            continue;
        };
        let b = n.cross(a);
        let circle: Vec<Vec3> = (0..=72)
            .map(|i| {
                let t = std::f64::consts::TAU * i as f64 / 72.0;
                c + a * (r * t.cos()) + b * (r * t.sin())
            })
            .collect();
        let h = 1.4 * r;
        let square = vec![
            c + a * h + b * h,
            c - a * h + b * h,
            c - a * h - b * h,
            c + a * h - b * h,
            c + a * h + b * h,
        ];
        for points in [circle, square, vec![c - n * (0.6 * r), c + n * (0.6 * r)]] {
            out.push(SceneLine {
                points,
                color,
                on_top: true,
            });
        }
    }
    out
}

/// Position of the rollback bar: number of rows above it.
pub fn bar_index(rows: &[FeatureRow]) -> usize {
    rows.iter()
        .position(|r| r.rolled_back)
        .unwrap_or(rows.len())
}

/// `core.rollback.set` parameters moving the rollback bar so that `k` rows of the tree
/// stay above it, or `None` when the bar is already there. The bar is placed on the row's
/// object id (not on a document index), so parameters interleaved in the document order
/// never shift it.
pub fn rollback_params(doc: &Document, k: usize) -> Option<Json> {
    let rows = feature_rows(doc);
    let k = k.min(rows.len());
    if bar_index(&rows) == k {
        return None;
    }
    Some(match rows.get(k) {
        Some(r) => json!({"position": r.id.to_string()}),
        None => json!({"position": "end"}),
    })
}

// ---------------------------------------------------------------------- meshes

/// Display mesh of a built shape: render buffers (vertices split per face), face names
/// and named edges (polylines of the B-rep topology the mesh approximates).
pub fn view_mesh(shape: &BuiltShape) -> ViewMesh {
    view_mesh_of(shape.solid.mesh())
}

/// Display mesh of a named kernel mesh (render buffers, face names, named edges).
pub fn view_mesh_of(mesh: &Mesh) -> ViewMesh {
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
    // Sommets nommés (revue doc 19, R-904) : pickables avec le filtre « Sommets ».
    let vertices: Vec<gustave_viewport::ViewVertex> = topo
        .vertices
        .iter()
        .map(|v| {
            let p = v.descriptor.position;
            gustave_viewport::ViewVertex {
                name: v.descriptor.id.to_string(),
                point: [p.x as f32, p.y as f32, p.z as f32],
            }
        })
        .collect();
    match ViewMesh::new(
        rb.positions,
        rb.normals,
        rb.indices,
        rb.triangle_faces,
        names,
    ) {
        Ok(m) => m.with_edges(edges).with_vertices(vertices),
        Err(_) => ViewMesh::empty(),
    }
}

fn shape_key(doc: &Document, id: ObjectId) -> Option<u64> {
    match doc.outputs(id).and_then(|o| o.get("shape_key")) {
        Some(Value::Text(k)) => key_from_text(k),
        _ => None,
    }
}

/// Mass properties of a body shape for a unit density (mm, mm², mm³; multiply mass and
/// inertia by the density in kg/mm³).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitMass {
    /// Volume (mm³).
    pub volume: f64,
    /// Boundary area (mm²).
    pub area: f64,
    /// Centre of mass (mm).
    pub centroid: [f64; 3],
    /// Inertia tensor about the centre of mass, for a unit density (mm⁵).
    pub inertia: [[f64; 3]; 3],
    /// Bounding box `[min, max]` (mm).
    pub bbox: [[f64; 3]; 2],
}

/// Display meshes of feature shapes, keyed by `(feature, shape key)`.
#[derive(Default)]
pub struct MeshCache {
    map: HashMap<(ObjectId, u64), Arc<ViewMesh>>,
    /// Unit-density mass properties of the same shapes.
    mass: HashMap<(ObjectId, u64), UnitMass>,
    /// Placed bodies of occurrences, keyed by `(occurrence, part body, placement key)`.
    placed: HashMap<(ObjectId, String, u64), Arc<ViewMesh>>,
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
            self.mass.clear();
        }
        self.map.insert((id, key), m.clone());
        let u = &shape.unit_mass;
        self.mass.insert(
            (id, key),
            UnitMass {
                volume: u.volume,
                area: u.area,
                centroid: [u.centroid.x, u.centroid.y, u.centroid.z],
                inertia: u.inertia,
                bbox: [
                    [u.bbox.min.x, u.bbox.min.y, u.bbox.min.z],
                    [u.bbox.max.x, u.bbox.max.y, u.bbox.max.z],
                ],
            },
        );
        Some((key, m))
    }

    /// Unit-density mass properties of a shape meshed by [`MeshCache::mesh`].
    pub fn unit_mass(&self, id: ObjectId, key: u64) -> Option<UnitMass> {
        self.mass.get(&(id, key)).copied()
    }
}

/// Views of a part computed off the interface thread by the document host's worker
/// ([`view_builder`]): the display meshes of its bodies.
#[derive(Debug, Clone, Default)]
pub struct PartViews {
    /// Bodies with their display mesh (then the placed bodies of the occurrences).
    pub bodies: Vec<BodyView>,
    /// Assembly state and interferences, when the document has occurrences.
    pub assembly: Option<Arc<AssemblyView>>,
    /// `design.repair.list` of the document when a feature needs repair (computed on the
    /// worker with [`poncelet_core::repair_list`]: the repair assistant never runs an
    /// operation on the interface thread).
    pub repair: Option<Json>,
    /// `core.parameter.list` of the document (parameter table: expressions, values,
    /// users, problems in plain language), computed on the worker.
    pub parameters: Option<Arc<Json>>,
}

/// `true` when a feature of the document needs repair.
pub fn needs_repair(doc: &Document) -> bool {
    doc.objects()
        .any(|o| matches!(row_state(doc, o), RowState::NeedsRepair(_)))
}

/// `design.repair.list` of a document (on a copy: nothing is changed), through the
/// public API of the core ([`poncelet_core::repair_list`]).
pub fn repair_list(doc: &Document) -> Option<Json> {
    let mut session = poncelet_core::session(doc.clone(), gustave_shell::host::GUI_ORIGIN);
    poncelet_core::repair_list(&mut session, None)
        .ok()
        .and_then(|r| serde_json::to_value(r).ok())
}

/// `core.parameter.list` of a document (on a copy: nothing is changed), through the
/// operation registry of the core (doc 17 E-22: users of each parameter, problems).
pub fn parameter_list(doc: &Document) -> Option<Json> {
    static REGISTRY: std::sync::OnceLock<gustave_api::Registry> = std::sync::OnceLock::new();
    let registry = REGISTRY.get_or_init(poncelet_core::registry);
    let mut session = poncelet_core::session(doc.clone(), gustave_shell::host::GUI_ORIGIN);
    registry
        .execute(
            &mut session,
            "core.parameter.list",
            serde_json::json!({}),
            gustave_api::ExecOptions::default(),
        )
        .ok()
        .map(|r| r.result)
}

/// Builder of [`PartViews`] for [`gustave_shell::DocumentHost::with_views`]: runs on the
/// worker for every new document state and every preview, so that shape lookups, rebuilds
/// of evicted shapes and meshing never run on the interface thread. The mesh cache is
/// shared by the current document and the previews (unchanged bodies are not re-meshed).
pub fn view_builder() -> gustave_shell::ViewBuilder {
    let cache = std::sync::Mutex::new(MeshCache::default());
    let assembly = std::sync::Mutex::new(AssemblyCache::default());
    Arc::new(move |doc: &Document| {
        let mut cache = cache.lock().unwrap_or_else(|p| p.into_inner());
        let mut assembly = assembly.lock().unwrap_or_else(|p| p.into_inner());
        let views: gustave_shell::Views = Arc::new(PartViews {
            bodies: body_views(doc, &mut cache),
            assembly: assembly.view(doc),
            repair: needs_repair(doc).then(|| repair_list(doc)).flatten(),
            parameters: doc
                .objects()
                .any(|o| o.kind == "core.parameter")
                .then(|| parameter_list(doc).map(Arc::new))
                .flatten(),
        });
        views
    })
}

/// [`PartViews`] carried by worker views, if they are Poncelet's.
pub fn part_views(views: Option<&gustave_shell::Views>) -> Option<&PartViews> {
    views.and_then(|v| v.downcast_ref::<PartViews>())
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
    /// Unit-density mass properties (part bodies; `None` for placed occurrences).
    pub unit_mass: Option<UnitMass>,
}

/// Bodies of a document with their display mesh. A body whose tip is in error (needs
/// repair…) shows its last valid version, so that the part stays visible while it is
/// repaired.
pub fn body_views(doc: &Document, cache: &mut MeshCache) -> Vec<BodyView> {
    let mut out = part_body_views(doc, cache);
    out.extend(occurrence_views(doc, cache));
    out
}

fn part_body_views(doc: &Document, cache: &mut MeshCache) -> Vec<BodyView> {
    // Aval différé pendant l'édition d'une esquisse (R-115) : `Dirty` mais ses sorties
    // (et sa forme) d'avant sont toujours là, on continue de l'afficher.
    let deferred = doc.deferred_objects();
    bodies(doc)
        .into_iter()
        .filter_map(|b| {
            let tip = b.tip_id()?;
            let shown = std::iter::once(tip)
                .chain(
                    b.features
                        .iter()
                        .rev()
                        .filter_map(|n| doc.by_name(n).map(|o| o.id)),
                )
                .find(|id| {
                    let shown = match doc.state(*id) {
                        ObjectState::Ok => true,
                        ObjectState::Dirty => deferred.contains(id),
                        _ => false,
                    };
                    shown && shape_key(doc, *id).is_some()
                })?;
            let (key, mesh) = cache.mesh(doc, shown)?;
            Some(BodyView {
                name: b.name,
                tip: shown,
                tip_name: doc.get(shown).map(|o| o.name.clone()).unwrap_or(b.tip),
                key,
                mesh,
                unit_mass: cache.unit_mass(shown, key),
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

// ---------------------------------------------------------------------- assemblies

/// Part file of a component, or of the component of an occurrence, as stored
/// (`path` property).
pub fn part_path(doc: &Document, id: ObjectId) -> Option<String> {
    let o = doc.get(id)?;
    let comp = if o.kind == OCCURRENCE_KIND {
        match o.props.get("component") {
            Some(Value::Ref(c)) => doc.get(*c)?,
            _ => return None,
        }
    } else {
        o
    };
    match comp.props.get("path") {
        Some(Value::Text(t)) if comp.kind == poncelet_core::assembly::COMPONENT_KIND => {
            Some(t.clone())
        }
        _ => None,
    }
}

/// Where a stored part path points: as is when absolute or found from the current
/// folder, else relative to the folder of the assembly.
pub fn resolve_part_path(stored: &str, doc_dir: Option<&std::path::Path>) -> std::path::PathBuf {
    let p = std::path::PathBuf::from(stored);
    if p.is_absolute() || p.exists() {
        return p;
    }
    match doc_dir {
        Some(d) if d.join(&p).exists() => d.join(p),
        _ => p,
    }
}

/// Separator between an occurrence and a body of its part in display keys
/// (`Axe1/Axe`): occurrence names never contain it.
pub const OCCURRENCE_SEP: char = '/';

/// Occurrence of a display key `<occurrence>/<body>` whose occurrence exists in `doc`.
pub fn occurrence_of_key<'a>(doc: &Document, key: &'a str) -> Option<&'a str> {
    let (occ, _) = key.split_once(OCCURRENCE_SEP)?;
    doc.by_name(occ)
        .is_some_and(|o| o.kind == OCCURRENCE_KIND)
        .then_some(occ)
}

fn hash_of(parts: &[&[u8]]) -> u64 {
    use std::hash::{Hash, Hasher};
    // Clé d'affichage seulement (jamais enregistrée) : le hacheur de la bibliothèque
    // standard suffit.
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in parts {
        p.hash(&mut h);
    }
    h.finish()
}

/// Placed bodies of the visible occurrences (`<occurrence>/<body>`, tip = occurrence),
/// meshed from the frozen copy of their part: the persistent face names of the part are
/// kept, so a pick gives the occurrence and the face to mate.
pub fn occurrence_views(doc: &Document, cache: &mut MeshCache) -> Vec<BodyView> {
    let mut out = Vec::new();
    for o in occurrences(doc) {
        if !matches!(doc.state(o.id), ObjectState::Ok) || poncelet_core::is_hidden(o) {
            continue;
        }
        let (Ok(data), Ok(pose)) = (component_of(doc, o.id), occurrence_pose(o)) else {
            continue;
        };
        let placement = pose.to_json().to_string();
        let t = pose.transform();
        for b in data.bodies.iter().filter(|b| !b.hidden) {
            let key = hash_of(&[
                &data.key.to_le_bytes(),
                placement.as_bytes(),
                b.name.as_bytes(),
            ]);
            let slot = (o.id, b.name.clone(), key);
            let mesh = match cache.placed.get(&slot) {
                Some(m) => m.clone(),
                None => {
                    let m = Arc::new(view_mesh_of(&b.shape.solid.mesh().transformed(&t)));
                    if cache.placed.len() > 256 {
                        cache.placed.clear();
                    }
                    cache.placed.insert(slot, m.clone());
                    m
                }
            };
            out.push(BodyView {
                name: format!("{}{OCCURRENCE_SEP}{}", o.name, b.name),
                tip: o.id,
                tip_name: o.name.clone(),
                key,
                mesh,
                unit_mass: None,
            });
        }
    }
    out
}

/// Assembly state of a document for the interface (computed on the worker).
#[derive(Debug, Clone)]
pub struct AssemblyView {
    /// `design.assembly.status`.
    pub status: AssemblyStatus,
    /// Interfering pairs (`design.interference`), with their intersection mesh.
    pub interferences: Vec<Interference>,
    /// Display meshes of the intersections.
    pub meshes: Vec<Arc<ViewMesh>>,
}

/// How serious the state of an assembly is (colour of its summary, revue doc 19 R-705).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssemblySeverity {
    /// Interference, mate in conflict or redundant, reference to repair…: red.
    Problem,
    /// Degrees of freedom left: the normal state while assembling (orange).
    Free,
    /// Fully constrained (or empty), no interference.
    Done,
}

/// « 1 degré de liberté », « 3 degrés de liberté ».
pub fn dof_text(n: usize) -> String {
    use gustave_widgets::Msg;
    if n == 1 {
        Msg::AssemblyDofOne.text().to_string()
    } else {
        Msg::AssemblyDofMany.fmt(&[&n])
    }
}

/// Volume of an interference, rounded for people (« 61 mm³ », « 0,4 mm³ »,
/// « 17 750 mm³ » : milliers séparés par une espace fine insécable en français, revue
/// doc 19, lot H1, ENV3-14).
pub fn volume_text(v: f64) -> String {
    let t = if v >= 10.0 {
        format!("{v:.0}")
    } else if v >= 1.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    };
    let fr = gustave_widgets::i18n::lang() == gustave_widgets::i18n::Lang::Fr;
    let (int, frac) = t
        .split_once('.')
        .map_or((t.as_str(), None), |(i, f)| (i, Some(f)));
    let sep = if fr { '\u{202f}' } else { ',' };
    let digits: Vec<char> = int.chars().collect();
    let mut grouped = String::new();
    for (k, c) in digits.iter().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(3) && digits.len() > 4 {
            grouped.push(sep);
        }
        grouped.push(*c);
    }
    match frac {
        Some(f) => format!("{grouped}{}{f} mm³", if fr { ',' } else { '.' }),
        None => format!("{grouped} mm³"),
    }
}

impl AssemblyView {
    /// Interfering pairs that are not expected (threaded pairs left out).
    pub fn real_interferences(&self) -> impl Iterator<Item = &Interference> {
        self.interferences.iter().filter(|i| !i.threaded)
    }

    /// How serious the state is.
    pub fn severity(&self) -> AssemblySeverity {
        if self.real_interferences().next().is_some() || !self.status.problems.is_empty() {
            AssemblySeverity::Problem
        } else if self.status.dof > 0 {
            AssemblySeverity::Free
        } else {
            AssemblySeverity::Done
        }
    }

    /// One-line summary for the status of the view.
    pub fn summary(&self) -> String {
        use gustave_widgets::Msg;
        let s = &self.status;
        let word = match s.status_code.as_str() {
            "empty" => Msg::AssemblyEmpty,
            "fully_constrained" => Msg::AssemblyFullyConstrained,
            "over_constrained" => Msg::AssemblyOverConstrained,
            _ => Msg::AssemblyUnderConstrained,
        };
        let mut state = word.text().to_string();
        if s.dof > 0 {
            state.push_str(&format!(" · {}", dof_text(s.dof)));
        }
        match s.problems.len() {
            0 => {}
            1 => state.push_str(&format!(" · {}", Msg::AssemblyProblemOne.text())),
            n => state.push_str(&format!(" · {}", Msg::AssemblyProblemMany.fmt(&[&n]))),
        }
        let mut text = Msg::AssemblyStatus.fmt(&[&state]);
        let real: Vec<&Interference> = self.real_interferences().collect();
        text.push_str(" · ");
        let pairs: Vec<String> = real
            .iter()
            .map(|i| format!("{} ∩ {} ({})", i.a, i.b, volume_text(i.volume_mm3)))
            .collect();
        match real.len() {
            0 => text.push_str(Msg::AssemblyNoInterference.text()),
            1 => text.push_str(&Msg::AssemblyInterferenceOne.fmt(&[&pairs.join(", ")])),
            n => text.push_str(&Msg::AssemblyInterferenceMany.fmt(&[&n, &pairs.join(", ")])),
        }
        text
    }

    /// Remaining degrees of freedom of an occurrence (`None`: unknown occurrence).
    pub fn occurrence_dof(&self, name: &str) -> Option<(bool, usize)> {
        self.status
            .occurrences
            .iter()
            .find(|o| o.name == name)
            .map(|o| (o.fixed, o.dof))
    }
}

/// Problems of an assembly for the status bar (revue doc 19, R-705), in plain words:
/// interferences, mates in conflict, redundant or to repair, missing part files —
/// `(id of the object to select, text)`.
pub fn assembly_problems(doc: &Document, view: &AssemblyView) -> Vec<(String, String)> {
    use gustave_widgets::Msg;
    let id_of = |name: &str| doc.by_name(name).map(|o| o.id.to_string());
    let mut out = Vec::new();
    for i in view.real_interferences() {
        if let Some(id) = id_of(&i.a) {
            out.push((
                id,
                Msg::InterferenceRow.fmt(&[&i.a, &i.b, &volume_text(i.volume_mm3)]),
            ));
        }
    }
    for m in &view.status.mates {
        let state = match m.state.as_str() {
            "conflicting" => Msg::MateStateConflicting,
            "redundant" => Msg::MateStateRedundant,
            "needs repair" => Msg::MateStateNeedsRepair,
            "error" => Msg::MateStateError,
            _ => continue,
        };
        if let Some(id) = id_of(&m.name) {
            out.push((id, format!("{} · {}", m.name, state.text())));
        }
    }
    for p in poncelet_core::assembly::missing_parts(doc) {
        if let Some(id) = id_of(&p.component) {
            out.push((id, Msg::CheckMissingPart.fmt(&[&p.component, &p.path])));
        }
    }
    out
}

/// Last assembly view of the worker, reused while the occurrences, their parts and their
/// placements do not change (interference booleans are not redone for a rename…).
#[derive(Default)]
pub struct AssemblyCache {
    last: Option<(u64, Arc<AssemblyView>)>,
}

impl AssemblyCache {
    /// Assembly view of `doc` (`None` without occurrence).
    pub fn view(&mut self, doc: &Document) -> Option<Arc<AssemblyView>> {
        let occs = occurrences(doc);
        if occs.is_empty() {
            return None;
        }
        // Empreinte : objets d'assemblage (propriétés, état) et clés des composants.
        let mut parts: Vec<Vec<u8>> = Vec::new();
        for o in doc
            .objects()
            .filter(|o| poncelet_core::assembly::is_assembly_kind(&o.kind))
        {
            parts.push(o.name.as_bytes().to_vec());
            parts.push(format!("{:?}{:?}", o.props, doc.state(o.id)).into_bytes());
            if let Some(out) = doc.outputs(o.id) {
                parts.push(format!("{:?}", out.get("snapshot_key")).into_bytes());
            }
            parts.push(vec![
                u8::from(doc.is_rolled_back(o.id)),
                u8::from(o.suppressed),
            ]);
        }
        let refs: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
        let key = hash_of(&refs);
        if let Some((k, v)) = &self.last
            && *k == key
        {
            return Some(v.clone());
        }
        let status = assembly_status(doc);
        let report = interferences(
            doc,
            &InterferenceOptions {
                visible_only: true,
                with_meshes: true,
                ..InterferenceOptions::default()
            },
        );
        let list = report.map(|r| r.interferences).unwrap_or_default();
        let meshes = list
            .iter()
            .filter(|i| !i.threaded)
            .filter_map(|i| i.mesh.as_ref())
            .map(|m| Arc::new(view_mesh_of(m)))
            .collect();
        let view = Arc::new(AssemblyView {
            status,
            interferences: list,
            meshes,
        });
        self.last = Some((key, view.clone()));
        Some(view)
    }
}

/// Completes the tree rows of an assembly: mates in conflict are in error, redundant
/// mates blocked (warning), occurrences and mates get their state in the tooltip.
pub fn assembly_rows(rows: &mut [FeatureRow], view: &AssemblyView) {
    use gustave_widgets::Msg;
    for r in rows.iter_mut() {
        if r.kind == OCCURRENCE_KIND {
            if let Some((fixed, dof)) = view.occurrence_dof(&r.name) {
                r.detail = Some(if fixed {
                    Msg::AssemblyFixed.text().to_string()
                } else {
                    dof_text(dof)
                });
            }
        } else if r.kind == MATE_KIND
            && let Some(m) = view.status.mates.iter().find(|m| m.name == r.name)
        {
            let mut detail = format!(
                "{} · {}",
                mate_label(&m.mate),
                Msg::MateResidual.fmt(&[&gustave_widgets::numfmt::number(m.residual_mm, 4)])
            );
            // Verdict d'appariement et état de la liaison en mots, jamais la valeur
            // interne ni le message anglais du solveur (revue doc 19, R-402).
            if let Some(v) = m
                .thread_pairing
                .as_ref()
                .and_then(|p| p["verdict"].as_str())
            {
                let v = match v {
                    "ok" => Msg::PairingVerdictOk,
                    "warning" => Msg::PairingVerdictWarning,
                    _ => Msg::PairingVerdictError,
                };
                detail.push_str(&format!(" · {}", v.text()));
            }
            r.detail = Some(detail);
            if r.state == RowState::Ok {
                match m.state.as_str() {
                    "conflicting" => {
                        r.state = RowState::Error(Msg::MateStateConflicting.text().to_string())
                    }
                    "redundant" => {
                        r.state = RowState::Blocked(Msg::MateStateRedundant.text().to_string())
                    }
                    _ => {}
                }
            }
        }
    }
}

/// Mate kinds of `design.mate`, with their label.
pub const MATE_KINDS: [&str; 7] = [
    "planar", "coaxial", "revolute", "slider", "ball", "fixed", "screw",
];

/// Label of a mate kind (`planar` → « Plan sur plan »).
pub fn mate_label(kind: &str) -> &'static str {
    use gustave_widgets::Msg;
    match kind {
        "fixed" => Msg::MateFixed,
        "revolute" => Msg::MateRevolute,
        "slider" => Msg::MateSlider,
        "ball" => Msg::MateBall,
        "planar" => Msg::MatePlanar,
        // Lot L2 du doc 19 : liaison hélicoïdale (ADR-0033).
        "screw" => Msg::MateScrew,
        _ => Msg::MateCoaxial,
    }
    .text()
}

// ---------------------------------------------------------------------- sketches

/// First design feature using the sketch `sketch` as its profile.
fn profile_user(doc: &Document, sketch: ObjectId) -> Option<&Object> {
    doc.objects().find(|o| {
        is_design_kind(&o.kind)
            && matches!(o.props.get("profile"), Some(Value::Ref(r)) if *r == sketch)
    })
}

/// Length property in mm (number, quantity or expression), 0 when absent or invalid.
fn length_mm(doc: &Document, v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Quantity(q)) => q.value_in("mm").unwrap_or(0.0),
        Some(Value::Real(r)) => *r,
        Some(Value::Int(i)) => *i as f64,
        Some(Value::Expr(e)) | Some(Value::Text(e)) => EvalContext::evaluate_in(doc, e)
            .and_then(|q| q.value_in("mm").map_err(|e| e.to_string()))
            .unwrap_or(0.0),
        _ => 0.0,
    }
}

/// Sketch frame of a sketch (placement of the first design feature using it as profile,
/// `XY` otherwise) and whether a feature uses it.
///
/// Le repère vient de la sortie `frame` de la fonction (`poncelet_core::sketch_frame`) :
/// plan de base décalé, plan de construction ou face plane d'un corps, exactement celui
/// du solide. Tant que la fonction n'a pas de sortie (mise de côté par la barre de
/// reprise, en erreur), on retombe sur `plane` + `plane_offset` quand le plan est un plan
/// de base, puis sur le plan de construction référencé (sa sortie `frame`).
pub fn sketch_placement(doc: &Document, sketch: ObjectId) -> (Frame, bool) {
    let user = profile_user(doc, sketch);
    let used = user.is_some();
    // Le support de l'esquisse elle-même d'abord (plan, face, plan de construction :
    // celui de l'éditeur 2D), puis la fonction qui l'utilise (revue doc 19, R-1104 : une
    // esquisse libre sur YZ ou sur une face n'est plus dessinée à plat sur XY).
    if let Some(f) = poncelet_core::sketch_frame(doc, sketch) {
        return (f, used);
    }
    let own = doc
        .get(sketch)
        .filter(|o| poncelet_core::sketch_place::has_placement(o));
    let Some(user) = own.or(user) else {
        return (Frame::base(SketchPlane::XY, 0.0), false);
    };
    let offset = length_mm(doc, user.props.get("plane_offset"));
    let frame = match user.props.get("plane") {
        Some(Value::Text(t)) => Frame::base(t.parse().unwrap_or_default(), offset),
        Some(Value::Ref(r)) => datum_frame(doc, *r)
            .map(|f| f.offset(offset))
            .unwrap_or_else(|| Frame::base(SketchPlane::XY, offset)),
        _ => Frame::base(SketchPlane::XY, offset),
    };
    (frame, true)
}

/// Frame published by a construction plane (`frame` output).
pub fn datum_frame(doc: &Document, id: ObjectId) -> Option<Frame> {
    match doc.outputs(id).and_then(|o| o.get("frame")) {
        Some(Value::Json(j)) => Frame::from_json(j),
        _ => None,
    }
}

/// Polylines of a sketch scene on its plane (circles and arcs tessellated).
pub fn sketch_polylines(scene: &gustave_canvas2d::SketchScene, frame: &Frame) -> Vec<Vec<Vec3>> {
    use gustave_canvas2d::scene::Geom;
    let (o, ax, ay) = (frame.origin, frame.x, frame.y);
    let to3 = |x: f64, y: f64| {
        Vec3::new(
            o.x + ax.x * x + ay.x * y,
            o.y + ax.y * x + ay.y * y,
            o.z + ax.z * x + ay.z * y,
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
    // Points isolés (ni extrémité ni centre d'une courbe) : une petite croix, sinon un
    // point seul n'est visible dans aucune vue (revue doc 19, R-501).
    let mut anchors: Vec<(f64, f64)> = Vec::new();
    for p in &scene.prims {
        match p.geom {
            Geom::Line(a, b) => anchors.extend([(a.x, a.y), (b.x, b.y)]),
            Geom::Circle { center, .. } => anchors.push((center.x, center.y)),
            Geom::Arc {
                center,
                radius,
                start,
                sweep,
            } => anchors.extend([
                (center.x, center.y),
                (
                    center.x + radius * start.cos(),
                    center.y + radius * start.sin(),
                ),
                (
                    center.x + radius * (start + sweep).cos(),
                    center.y + radius * (start + sweep).sin(),
                ),
            ]),
            Geom::Point(_) => {}
        }
    }
    let b = &scene.bounds;
    let diag = ((b.max.x - b.min.x).powi(2) + (b.max.y - b.min.y).powi(2)).sqrt();
    let half = if diag.is_finite() {
        (diag * 0.03).max(1.0)
    } else {
        1.0
    };
    let crosses: Vec<Vec<Vec3>> = scene
        .prims
        .iter()
        .filter(|p| !p.construction && !scene.references.contains(&p.entity))
        .filter_map(|p| match p.geom {
            Geom::Point(c)
                if !anchors
                    .iter()
                    .any(|&(x, y)| (x - c.x).abs() < 1e-6 && (y - c.y).abs() < 1e-6) =>
            {
                Some(c)
            }
            _ => None,
        })
        .flat_map(|c| {
            [
                vec![to3(c.x - half, c.y), to3(c.x + half, c.y)],
                vec![to3(c.x, c.y - half), to3(c.x, c.y + half)],
            ]
        })
        .collect();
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
        .chain(crosses)
        .collect()
}

/// Sketch geometry for the 3D view: free sketches always, sketches used by a feature
/// only when selected (`selected` object id).
pub fn sketch_lines(
    doc: &Document,
    selected: Option<&str>,
    free: [u8; 4],
    highlight: [u8; 4],
    hidden: &HashSet<ObjectId>,
) -> Vec<SceneLine> {
    let mut out = Vec::new();
    for s in gustave_canvas2d::sketch_scenes(doc) {
        let Ok(id) = s.object_id.parse::<ObjectId>() else {
            continue;
        };
        if hidden.contains(&id) {
            continue;
        }
        let (frame, used) = sketch_placement(doc, id);
        let is_selected = selected == Some(s.object_id.as_str());
        if used && !is_selected {
            continue;
        }
        let color = if is_selected { highlight } else { free };
        for points in sketch_polylines(&s, &frame) {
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
    fn rollback_bar_sets_later_features_aside_and_inserts_at_the_bar() {
        let mut h = plate_with_fillet();
        let rows = feature_rows(h.doc());
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Plate_sketch", "Plate", "Fillet1"]);
        assert_eq!(bar_index(&rows), 3);
        assert!(rollback_params(h.doc(), 3).is_none(), "already at the end");
        let undo_before = h.doc().undo_labels().len();
        // Bar after the plate: the fillet is set aside (not suppressed).
        let p = rollback_params(h.doc(), 2).expect("params");
        h.execute("core.rollback.set", p, ExecOptions::default())
            .expect("rollback");
        assert_eq!(
            h.doc().undo_labels().len(),
            undo_before + 1,
            "one undo step"
        );
        let rows = feature_rows(h.doc());
        assert_eq!(bar_index(&rows), 2);
        assert_eq!(rows[2].state, RowState::RolledBack);
        assert!(!h.doc().by_name("Fillet1").expect("fillet").suppressed);
        let mut cache = MeshCache::default();
        assert_eq!(body_views(h.doc(), &mut cache)[0].tip_name, "Plate");
        assert!(h.doc().rollback().is_some());
        assert!(rollback_params(h.doc(), 2).is_none(), "already there");
        // A feature created now goes right above the bar.
        h.execute(
            "design.chamfer",
            json!({"name": "Chamfer1", "target": "Plate", "faces": ["Plate/end"], "distance": "1 mm"}),
            ExecOptions::default(),
        )
        .expect("chamfer at the bar");
        let names: Vec<String> = feature_rows(h.doc()).into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["Plate_sketch", "Plate", "Chamfer1", "Fillet1"]);
        assert_eq!(body_views(h.doc(), &mut cache)[0].tip_name, "Chamfer1");
        // Roll to the end: the fillet is recomputed on top of the chamfer.
        let p = rollback_params(h.doc(), 99).expect("params");
        h.execute("core.rollback.set", p, ExecOptions::default())
            .expect("forward");
        let rows = feature_rows(h.doc());
        assert_eq!(bar_index(&rows), 4);
        assert!(h.doc().rollback().is_none());
        assert_eq!(body_views(h.doc(), &mut cache)[0].tip_name, "Fillet1");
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
    fn sketches_on_construction_planes_and_faces_follow_their_frame() {
        let mut h = plate_host();
        let run = |h: &mut gustave_shell::DocumentHost, op: &str, p: Json| {
            h.execute(op, p, ExecOptions::default()).expect(op)
        };
        // Plan incliné de 30° autour de X, puis une esquisse extrudée dessus.
        run(
            &mut h,
            "design.plane",
            json!({"name": "Incline", "method": "angle", "base": "XY", "axis": "X", "angle": 30}),
        );
        run(&mut h, "sketch.create", json!({"name": "S"}));
        run(
            &mut h,
            "sketch.add_circle",
            json!({"sketch": "S", "center": [10, 0], "radius": 3}),
        );
        run(
            &mut h,
            "design.extrude",
            json!({"profile": "S", "distance": 2, "plane": "Incline", "operation": "new"}),
        );
        let s = h.doc().by_name("S").expect("S").id;
        let (frame, used) = sketch_placement(h.doc(), s);
        assert!(used);
        let n = frame.normal;
        assert!((n.z - 30f64.to_radians().cos()).abs() < 1e-9, "{n:?}");
        let sel = sketch_lines(
            h.doc(),
            Some(&s.to_string()),
            [0; 4],
            [255; 4],
            &HashSet::new(),
        );
        assert_eq!(sel.len(), 1);
        for p in &sel[0].points {
            // Sur le plan incliné (passant par l'origine) : n · p = 0.
            let d = n.x * p.x + n.y * p.y + n.z * p.z;
            assert!(d.abs() < 1e-9, "{p:?}");
        }
        // Esquisse posée sur la face supérieure de la plaque (z = 8).
        run(&mut h, "sketch.create", json!({"name": "OnTop"}));
        run(
            &mut h,
            "sketch.add_circle",
            json!({"sketch": "OnTop", "center": [5, 5], "radius": 2}),
        );
        run(
            &mut h,
            "design.extrude",
            json!({"profile": "OnTop", "distance": 3, "face": "Plate/end", "operation": "join", "target": "Plate"}),
        );
        let top = h.doc().by_name("OnTop").expect("OnTop").id;
        let lines = sketch_lines(
            h.doc(),
            Some(&top.to_string()),
            [0; 4],
            [255; 4],
            &HashSet::new(),
        );
        assert_eq!(lines.len(), 1);
        assert!(lines[0].points.iter().all(|p| (p.z - 8.0).abs() < 1e-9));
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
        let free = sketch_lines(h.doc(), None, [0; 4], [255; 4], &HashSet::new());
        assert_eq!(free.len(), 1);
        assert!(free[0].points.iter().all(|p| p.z.abs() < 1e-12));
        h.execute(
            "design.extrude",
            json!({"profile": "S", "distance": 5, "plane": "XZ", "plane_offset": "3 mm"}),
            ExecOptions::default(),
        )
        .expect("extrude");
        // Used by a feature: hidden unless selected, then on the XZ plane at y = -3.
        assert!(sketch_lines(h.doc(), None, [0; 4], [255; 4], &HashSet::new()).is_empty());
        let id = h.doc().by_name("S").expect("S").id.to_string();
        let sel = sketch_lines(h.doc(), Some(&id), [0; 4], [255; 4], &HashSet::new());
        assert_eq!(sel.len(), 1);
        for p in &sel[0].points {
            assert!((p.y + 3.0).abs() < 1e-9, "{p:?}");
            let r = ((p.x - 10.0).powi(2) + (p.z - 5.0).powi(2)).sqrt();
            assert!((r - 4.0).abs() < 1e-9);
        }
    }
}
