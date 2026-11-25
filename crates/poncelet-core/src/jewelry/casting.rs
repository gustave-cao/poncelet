//! « Vérifier avant la fonte » (doc 23, A-01), récapitulatif du bijou (A-05) and the
//! casting export adjustments (A-06): shrinkage scale and finishing allowance.
//!
//! Conception (français) :
//! - le contrôle travaille sur une **copie** du document, sertis à l'état exporté pour la
//!   fonte (ouvert par défaut), comme l'export : la pièce ne change pas ;
//! - il signale des **erreurs** (le fondeur refusera le fichier ou la pièce sortira
//!   fausse : coque flottante, maillage ouvert, métal plus mince que le minimum de détail,
//!   culasse dans le doigt, pierres qui se chevauchent, fonction en erreur) et des
//!   **avertissements** (alertes de sertis, anneau mince, pierres trop proches) ;
//! - chaque problème porte un `kind` stable, ses valeurs et, quand c'est un endroit, sa
//!   position `at` : l'interface le rédige dans sa langue et le marque dans la vue ;
//! - les seuils viennent d'un **préréglage** (`standard`, `fine`, `robust`) que chaque
//!   champ peut remplacer. Sources : Stuller, Cooksongold, Shapeways, Formlabs
//!   (`PROVENANCE.md`, « Contrôle avant la fonte »).

use super::inspect::{Bvh, gap_between, shells, thin_spots};
use super::setting::{Alert, GemInfo, State};
use super::{GEM_KIND, RING_KIND, SETTING_KIND};
use crate::body::{Body, bodies};
use gustave_api::Session;
use gustave_document::{ObjectState, Value};
use kernel_api::Mesh;
use kernel_api::gustave_math::{Point3, Transform3, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Thresholds of the casting check (mm).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Thresholds {
    /// Preset the values come from.
    pub preset: String,
    /// Smallest structural wall (ring shank, plate).
    pub wall_min: f64,
    /// Smallest detail anywhere (prong, wire, bead, decoration).
    pub detail_min: f64,
    /// Smallest opening (light hole, gap).
    pub opening_min: f64,
    /// Smallest distance from a culet to the finger.
    pub finger_gap_min: f64,
    /// Smallest gap between two stones.
    pub stone_gap_min: f64,
    /// Ring shank under this thickness: warning (comfort and wear).
    pub ring_min: f64,
}

/// Presets: `standard` (lost-wax casting services: walls 0.8, details 0.5, openings
/// 0.4 mm), `fine` (careful caster, printed resin: details 0.4 mm), `robust` (wires and
/// walls of 0.8 to 1.0 mm, for cheap casting or heavy wear).
pub fn preset(id: &str) -> Option<Thresholds> {
    let base = Thresholds {
        preset: "standard".into(),
        wall_min: 0.8,
        detail_min: 0.5,
        opening_min: 0.4,
        finger_gap_min: 0.5,
        stone_gap_min: 0.15,
        ring_min: 1.2,
    };
    Some(match id {
        "standard" => base,
        "fine" => Thresholds {
            preset: "fine".into(),
            wall_min: 0.6,
            detail_min: 0.4,
            opening_min: 0.3,
            ..base.clone()
        },
        "robust" => Thresholds {
            preset: "robust".into(),
            wall_min: 1.0,
            detail_min: 0.8,
            opening_min: 0.5,
            ..base
        },
        _ => return None,
    })
}

/// Preset identifiers.
pub const PRESETS: &[&str] = &["standard", "fine", "robust"];

/// One problem found by the casting check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Issue {
    /// `error` (the file or the casting would be wrong) or `warning`.
    pub severity: String,
    /// Stable kind: `open_mesh`, `shells`, `thin`, `finger`, `stones_overlap`,
    /// `stones_close`, `ring_thin`, `ring_thin_warn`, `feature_error`, `alert`.
    pub kind: String,
    /// Body concerned.
    pub body: Option<String>,
    /// Feature concerned (setting, ring, stone).
    pub feature: Option<String>,
    /// Place of the problem (mm, part frame).
    pub at: Option<[f64; 3]>,
    /// Values (`thickness_mm`, `min_mm`, `shells`…; an alert carries its own).
    pub values: BTreeMap<String, f64>,
    /// Alert kind (`kind = alert`) or the error code (`feature_error`).
    pub detail: Option<String>,
    /// English sentence.
    pub message: String,
}

impl Issue {
    fn new(severity: &str, kind: &str, message: String) -> Self {
        Issue {
            severity: severity.into(),
            kind: kind.into(),
            body: None,
            feature: None,
            at: None,
            values: BTreeMap::new(),
            detail: None,
            message,
        }
    }

    fn body(mut self, b: &str) -> Self {
        self.body = Some(b.into());
        self
    }

    fn feature(mut self, f: &str) -> Self {
        self.feature = Some(f.into());
        self
    }

    fn at(mut self, p: [f64; 3]) -> Self {
        self.at = Some(p);
        self
    }

    fn value(mut self, k: &str, v: f64) -> Self {
        self.values.insert(k.into(), v);
        self
    }
}

/// What the check measured on a metal body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct BodyReport {
    /// Body name.
    pub body: String,
    /// Closed, 2-manifold surface.
    pub closed: bool,
    /// Separate shells (1 expected).
    pub shells: usize,
    /// Volume (mm³).
    pub volume_mm3: f64,
    /// Thinnest place found under the detail minimum (mm), if any.
    pub thinnest_mm: Option<f64>,
}

/// Result of the casting check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CastingCheck {
    /// No error (warnings allowed): the file can go to the caster.
    pub ok: bool,
    /// State of the settings checked (`open` by default, as cast).
    pub state: String,
    /// Thresholds used.
    pub thresholds: Thresholds,
    /// Metal bodies checked.
    pub bodies: Vec<BodyReport>,
    /// Problems, errors first.
    pub issues: Vec<Issue>,
    /// Number of errors.
    pub errors: usize,
    /// Number of warnings.
    pub warnings: usize,
}

/// `true` when the body is a stone (its first feature is a `design.gem`).
pub fn is_stone_body(s: &Session, b: &Body) -> bool {
    b.features
        .first()
        .and_then(|f| s.doc.by_name(f))
        .is_some_and(|o| o.kind == GEM_KIND)
}

fn tip_mesh(s: &mut Session, b: &Body) -> Option<Mesh> {
    let tip = b.tip_id()?;
    if s.doc.state(tip) != ObjectState::Ok {
        return None;
    }
    crate::ops::shape(s, tip)
        .ok()
        .map(|sh| sh.solid.mesh().clone())
}

/// Distance from a girdle (in plan) within which thin metal is the edge of a seat (mm).
pub const SEAT_EDGE_REACH: f64 = 0.35;

/// Number of stones whose girdle is within `reach` (in plan) of the world point `w`, at
/// a height between their culet and just above their table.
pub fn near_stones(gems: &[GemInfo], w: [f64; 3], reach: f64) -> usize {
    gems.iter()
        .filter(|g| {
            let t = &g.transform;
            let d = [w[0] - t[0][3], w[1] - t[1][3], w[2] - t[2][3]];
            let q: Vec<f64> = (0..3)
                .map(|j| (0..3).map(|i| t[i][j] * d[i]).sum())
                .collect();
            if q[2] < g.bottom - 0.2 || q[2] > g.top + 1.0 {
                return false;
            }
            let rho = q[0].hypot(q[1]);
            if rho < 1e-9 {
                return true;
            }
            let r = g
                .outline
                .iter()
                .map(|p| (p[0] * q[0] + p[1] * q[1]) / rho)
                .fold(0.0, f64::max);
            // Au-dessus du rondiste : le bord du siège ; dessous, dans le cône du pavillon.
            rho < r + reach
        })
        .count()
}

/// Stone info (`gem` output) of a `design.gem` feature.
pub fn gem_info(s: &Session, name: &str) -> Option<GemInfo> {
    let o = s.doc.by_name(name)?;
    match s.doc.outputs(o.id)?.get("gem")? {
        Value::Json(j) => serde_json::from_value(j.clone()).ok(),
        _ => None,
    }
}

/// World point of the culet of a stone.
pub fn culet_point(info: &GemInfo) -> Point3 {
    Transform3 { m: info.transform }.apply_point(Point3::new(0.0, 0.0, info.bottom))
}

fn real_prop(s: &Session, o: &gustave_document::Object, key: &str) -> Option<f64> {
    match s.doc.outputs(o.id)?.get(key)? {
        Value::Real(x) => Some(*x),
        Value::Int(i) => Some(*i as f64),
        Value::Quantity(q) => Some(q.base_value()),
        _ => None,
    }
}

/// Runs the casting check on the document as it is (settings as they are).
pub fn check_as_is(s: &mut Session, only: Option<&str>, t: &Thresholds) -> Vec<(Issue, bool)> {
    crate::ops::recompute(s);
    let mut out: Vec<(Issue, bool)> = Vec::new();
    // Fonctions en erreur (un serti qui échoue à l'état ouvert : doc 23, E-05).
    let failed: Vec<(String, gustave_document::Fault)> = s
        .doc
        .objects()
        .filter_map(|o| match s.doc.state(o.id) {
            ObjectState::Error(f) | ObjectState::Blocked(f) => Some((o.name.clone(), f)),
            _ => None,
        })
        .collect();
    for (name, f) in failed {
        let mut i = Issue::new(
            "error",
            "feature_error",
            format!("`{name}` cannot be built: {}", f.message),
        )
        .feature(&name);
        i.detail = Some(f.code.clone());
        out.push((i, true));
    }
    let list: Vec<Body> = bodies(&s.doc)
        .into_iter()
        .filter(|b| only.is_none_or(|n| n == b.name))
        .collect();
    let mut stones: Vec<(String, Mesh)> = Vec::new();
    let mut reports = Vec::new();
    let gems: Vec<GemInfo> = s
        .doc
        .objects()
        .filter(|o| o.kind == GEM_KIND)
        .filter_map(|o| gem_info(s, &o.name))
        .collect();
    for b in &list {
        let Some(mesh) = tip_mesh(s, b) else { continue };
        if is_stone_body(s, b) {
            stones.push((b.name.clone(), mesh));
            continue;
        }
        let closed = mesh.edge_stats().is_closed_manifold();
        let sh = shells(&mesh);
        if !closed {
            out.push((
                Issue::new(
                    "error",
                    "open_mesh",
                    format!(
                        "`{}` is not a closed solid: the caster cannot use it",
                        b.name
                    ),
                )
                .body(&b.name),
                true,
            ));
        }
        if sh.len() > 1 {
            for extra in &sh[1..] {
                let c = [
                    0.5 * (extra.bbox[0][0] + extra.bbox[1][0]),
                    0.5 * (extra.bbox[0][1] + extra.bbox[1][1]),
                    0.5 * (extra.bbox[0][2] + extra.bbox[1][2]),
                ];
                out.push((
                    Issue::new(
                        "error",
                        "shells",
                        format!(
                            "`{}` has a separate piece of {:.2} mm³ that does not touch the rest",
                            b.name,
                            extra.volume_mm3.abs()
                        ),
                    )
                    .body(&b.name)
                    .at(c)
                    .value("shells", sh.len() as f64)
                    .value("volume_mm3", extra.volume_mm3.abs()),
                    true,
                ));
            }
        }
        let bvh = Bvh::new(&mesh);
        let thin = if closed {
            thin_spots(&mesh, &bvh, t.detail_min, 0.02)
        } else {
            Vec::new()
        };
        let mut kept = 0;
        for z in &thin {
            // Bord d'un siège ou cloison entre deux pierres d'un rang (0,15 mm au moins
            // entre rondistes, Stuller) : le métal y est mince par nature, le sertisseur
            // le reprend. Avertissement, pas erreur (doc 23, A-08).
            let near = near_stones(&gems, z.at, SEAT_EDGE_REACH);
            let (severity, kind, message) = match near {
                0 => (
                    "error",
                    "thin",
                    format!(
                        "`{}` is only {:.2} mm thick here (minimum {} mm)",
                        b.name, z.thickness_mm, t.detail_min
                    ),
                ),
                1 => (
                    "warning",
                    "seat_edge",
                    format!(
                        "the edge of a seat of `{}` is {:.2} mm thick: the setter forms it",
                        b.name, z.thickness_mm
                    ),
                ),
                _ => (
                    "warning",
                    "stone_web",
                    format!(
                        "the metal between two stones of `{}` is {:.2} mm thick: usual in \
                         pavé and rows, set by a setter",
                        b.name, z.thickness_mm
                    ),
                ),
            };
            if kept >= 12 && severity == "warning" {
                continue;
            }
            if kept >= 24 {
                break;
            }
            kept += 1;
            out.push((
                Issue::new(severity, kind, message)
                    .body(&b.name)
                    .at(z.at)
                    .value("thickness_mm", z.thickness_mm)
                    .value("min_mm", t.detail_min),
                severity == "error",
            ));
        }
        reports.push(BodyReport {
            body: b.name.clone(),
            closed,
            shells: sh.len(),
            volume_mm3: mesh.volume(),
            thinnest_mm: thin.first().map(|z| z.thickness_mm),
        });
    }
    // Corps de bague : épaisseur (doc 23, E-10).
    let rings: Vec<gustave_document::Object> = s
        .doc
        .objects()
        .filter(|o| o.kind == RING_KIND)
        .cloned()
        .collect();
    for r in &rings {
        let th = real_prop(s, r, "thickness").unwrap_or(1.8);
        if th < t.wall_min {
            out.push((
                Issue::new(
                    "error",
                    "ring_thin",
                    format!(
                        "the shank `{}` is {th:.2} mm thick, under the {} mm casting minimum",
                        r.name, t.wall_min
                    ),
                )
                .feature(&r.name)
                .value("thickness_mm", th)
                .value("min_mm", t.wall_min),
                true,
            ));
        } else if th < t.ring_min {
            out.push((
                Issue::new(
                    "warning",
                    "ring_thin_warn",
                    format!(
                        "the shank `{}` is {th:.2} mm thick: under {} mm it bends and wears \
                         quickly",
                        r.name, t.ring_min
                    ),
                )
                .feature(&r.name)
                .value("thickness_mm", th)
                .value("min_mm", t.ring_min),
                false,
            ));
        }
    }
    // Culasse et doigt : l'anneau est d'axe Y, centré à l'origine.
    let gems: Vec<String> = s
        .doc
        .objects()
        .filter(|o| o.kind == GEM_KIND && s.doc.state(o.id) == ObjectState::Ok)
        .map(|o| o.name.clone())
        .collect();
    for g in &gems {
        let Some(info) = gem_info(s, g) else { continue };
        let p = culet_point(&info);
        for r in &rings {
            let Some(d) = real_prop(s, r, "inside_diameter") else {
                continue;
            };
            let width = real_prop(s, r, "width").unwrap_or(2.5);
            if p.y.abs() > width / 2.0 + 3.0 {
                continue;
            }
            let gap = p.x.hypot(p.z) - d / 2.0;
            if gap < t.finger_gap_min {
                out.push((
                    Issue::new(
                        "error",
                        "finger",
                        format!(
                            "the culet of `{g}` is {gap:.2} mm from the finger (minimum {} mm)",
                            t.finger_gap_min
                        ),
                    )
                    .feature(g)
                    .at([p.x, p.y, p.z])
                    .value("gap_mm", gap)
                    .value("min_mm", t.finger_gap_min),
                    true,
                ));
            }
        }
    }
    // Pierres qui se touchent.
    for i in 0..stones.len() {
        for j in i + 1..stones.len() {
            let (a, b) = (&stones[i], &stones[j]);
            let (ba, bb) = (a.1.bbox(), b.1.bbox());
            let m = t.stone_gap_min;
            if ba.max.x + m < bb.min.x
                || bb.max.x + m < ba.min.x
                || ba.max.y + m < bb.min.y
                || bb.max.y + m < ba.min.y
                || ba.max.z + m < bb.min.z
                || bb.max.z + m < ba.min.z
            {
                continue;
            }
            let bvh = Bvh::new(&b.1);
            let gap =
                gap_between(&a.1, &bvh, &b.1, m).min(gap_between(&b.1, &Bvh::new(&a.1), &a.1, m));
            let c = [
                0.5 * (ba.min.x + ba.max.x + bb.min.x + bb.max.x) / 2.0,
                0.5 * (ba.min.y + ba.max.y + bb.min.y + bb.max.y) / 2.0,
                0.5 * (ba.min.z + ba.max.z + bb.min.z + bb.max.z) / 2.0,
            ];
            if gap <= 0.0 {
                out.push((
                    Issue::new(
                        "error",
                        "stones_overlap",
                        format!("stones `{}` and `{}` overlap", a.0, b.0),
                    )
                    .feature(&a.0)
                    .body(&b.0)
                    .at(c),
                    true,
                ));
            } else if gap < m {
                out.push((
                    Issue::new(
                        "warning",
                        "stones_close",
                        format!(
                            "stones `{}` and `{}` are {gap:.2} mm apart (at least {m} mm)",
                            a.0, b.0
                        ),
                    )
                    .feature(&a.0)
                    .body(&b.0)
                    .at(c)
                    .value("gap_mm", gap)
                    .value("min_mm", m),
                    false,
                ));
            }
        }
    }
    // Alertes des sertis (doc 23, A-07).
    let settings: Vec<(String, Vec<Alert>, Option<GemInfo>)> = s
        .doc
        .objects()
        .filter(|o| o.kind == SETTING_KIND && s.doc.state(o.id) == ObjectState::Ok)
        .map(|o| {
            let alerts = match s.doc.outputs(o.id).and_then(|out| out.get("alerts")) {
                Some(Value::Json(j)) => serde_json::from_value(j.clone()).unwrap_or_default(),
                _ => Vec::new(),
            };
            let gem = match o.props.get("gem") {
                Some(Value::Ref(id)) => s.doc.get(*id).and_then(|g| gem_info(s, &g.name)),
                _ => None,
            };
            (o.name.clone(), alerts, gem)
        })
        .collect();
    for (name, alerts, gem) in settings {
        for a in alerts {
            let mut i = Issue::new("warning", "alert", a.message.clone()).feature(&name);
            i.values = a.values.clone();
            i.detail = Some(a.kind.clone());
            if let Some(g) = &gem {
                let c = Transform3 { m: g.transform }.apply_point(Point3::new(
                    0.0,
                    0.0,
                    0.5 * (g.girdle_top + g.girdle_bottom),
                ));
                i.at = Some([c.x, c.y, c.z]);
            }
            out.push((i, false));
        }
    }
    REPORTS.with(|r| *r.borrow_mut() = reports);
    out
}

thread_local! {
    static REPORTS: std::cell::RefCell<Vec<BodyReport>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The casting check: on a copy of the document whose settings are in `state` (open,
/// as cast, by default). The part does not change.
pub fn casting_check(
    s: &mut Session,
    only: Option<&str>,
    state: Option<State>,
    t: Thresholds,
) -> CastingCheck {
    let state = state.unwrap_or(State::Open);
    let copy = super::with_setting_state(&s.doc, state);
    let original = std::mem::replace(&mut s.doc, copy);
    let found = check_as_is(s, only, &t);
    s.doc = original;
    crate::ops::recompute(s);
    let mut issues: Vec<Issue> = found.into_iter().map(|(i, _)| i).collect();
    issues.sort_by_key(|i| if i.severity == "error" { 0 } else { 1 });
    let errors = issues.iter().filter(|i| i.severity == "error").count();
    let bodies = REPORTS.with(|r| std::mem::take(&mut *r.borrow_mut()));
    CastingCheck {
        ok: errors == 0,
        state: state.id().into(),
        thresholds: t,
        bodies,
        warnings: issues.len() - errors,
        errors,
        issues,
    }
}

// ---------------------------------------------------------------------------------
// Export pour la fonte : retrait et surépaisseur (doc 23, A-06).

/// Grows a closed mesh by `d` mm along its vertex normals (finishing allowance). Each
/// vertex moves so that its neighbouring faces move by about `d`; small enough
/// allowances (0.05 to 0.3 mm) keep the surface valid on jewellery parts.
pub fn grow(mesh: &Mesh, d: f64) -> Mesh {
    if d.abs() < 1e-12 {
        return mesh.clone();
    }
    let n = mesh.positions.len();
    let mut acc = vec![Vec3::new(0.0, 0.0, 0.0); n];
    let mut faces: Vec<Vec<Vec3>> = vec![Vec::new(); n];
    for t in &mesh.triangles {
        let p = t.map(|i| mesh.positions[i as usize]);
        let nrm = (p[1] - p[0]).cross(p[2] - p[0]);
        let Some(u) = nrm.normalized() else { continue };
        for k in 0..3 {
            let (a, b, c) = (p[k], p[(k + 1) % 3], p[(k + 2) % 3]);
            let (e1, e2) = ((b - a).normalized(), (c - a).normalized());
            let angle = match (e1, e2) {
                (Some(e1), Some(e2)) => e1.dot(e2).clamp(-1.0, 1.0).acos(),
                _ => 0.0,
            };
            let vi = t[k] as usize;
            acc[vi] += u * angle;
            faces[vi].push(u);
        }
    }
    let mut out = mesh.clone();
    for i in 0..n {
        let Some(v) = acc[i].normalized() else {
            continue;
        };
        let worst = faces[i]
            .iter()
            .map(|f| f.dot(v))
            .fold(1.0_f64, f64::min)
            .max(0.5);
        out.positions[i] += v * (d / worst);
    }
    out.recompute_normals();
    out
}

/// Scales a mesh about `centre` by `k`.
pub fn scale_about(mesh: &Mesh, centre: Point3, k: f64) -> Mesh {
    let mut out = mesh.clone();
    for p in &mut out.positions {
        *p = centre + (*p - centre) * k;
    }
    out.recompute_normals();
    out
}

/// Scale that compensates a casting shrinkage of `pct` % (the model is enlarged so that
/// the metal comes out at size).
pub fn shrink_scale(pct: f64) -> f64 {
    1.0 / (1.0 - pct / 100.0)
}
