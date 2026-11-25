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

use super::inspect::{Bvh, gap_between, shells, thin_sheets, thin_spots};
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
    /// Stable kind. Errors: `open_mesh`, `shells`, `thin`, `thin_wall`, `finger`,
    /// `stones_overlap`, `ring_thin`, `feature_error`, `bodies_unjoined`, `body_apart`,
    /// `stone_unset`, `stone_in_metal`, `stone_through`, `alert` (prong or wall under the
    /// minimum, stone not held, bead floating or missing). Warnings: `seat_edge`,
    /// `stone_web`, `stones_close`, `ring_thin_warn`, `sprue_present`, `alert`.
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
    /// The other body of a pair (`bodies_unjoined`, `body_apart`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<String>,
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
            other: None,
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
    near_stone_ids(gems, w, reach).len()
}

/// Indices of the stones of [`near_stones`].
pub fn near_stone_ids(gems: &[GemInfo], w: [f64; 3], reach: f64) -> Vec<usize> {
    stones_around(gems, w, reach, false)
}

/// Stones within `reach` (in plan) of `w`, from their culet (`column`: from anywhere
/// under them: the light holes and their webs) to just above their table.
fn stones_around(gems: &[GemInfo], w: [f64; 3], reach: f64, column: bool) -> Vec<usize> {
    gems.iter()
        .enumerate()
        .filter(|(_, g)| {
            let t = &g.transform;
            let d = [w[0] - t[0][3], w[1] - t[1][3], w[2] - t[2][3]];
            let q: Vec<f64> = (0..3)
                .map(|j| (0..3).map(|i| t[i][j] * d[i]).sum())
                .collect();
            if (!column && q[2] < g.bottom - 0.2) || q[2] > g.top + 1.0 {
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
        .map(|(i, _)| i)
        .collect()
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
    let all_bodies = bodies(&s.doc);
    let list: Vec<Body> = all_bodies
        .iter()
        .filter(|b| only.is_none_or(|n| n == b.name))
        .cloned()
        .collect();
    let mut stones: Vec<(String, Mesh)> = Vec::new();
    let mut metal: Vec<(String, Mesh)> = Vec::new();
    let mut reports = Vec::new();
    let named_gems: Vec<(String, GemInfo)> = s
        .doc
        .objects()
        .filter(|o| o.kind == GEM_KIND && s.doc.state(o.id) == ObjectState::Ok)
        .filter_map(|o| gem_info(s, &o.name).map(|g| (o.name.clone(), g)))
        .collect();
    let gems: Vec<GemInfo> = named_gems.iter().map(|(_, g)| g.clone()).collect();
    let settings = settings_seen(s);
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
        thin_issues(&mut out, &b.name, &thin, &named_gems, &settings, t);
        // Paroi de structure (plaque, anneau plat) : épaisseur mesurée sur le maillage,
        // loin des pierres (doc 24, F-06).
        if closed {
            let skip = |w: [f64; 3]| !stones_around(&gems, w, 1.0, true).is_empty();
            for z in thin_sheets(&mesh, &bvh, t.wall_min, &skip).iter().take(6) {
                out.push((
                    Issue::new(
                        "error",
                        "thin_wall",
                        format!(
                            "a wall of `{}` is only {:.2} mm thick over {:.1} mm² (structural \
                             minimum {} mm)",
                            b.name, z.thickness_mm, z.area_mm2, t.wall_min
                        ),
                    )
                    .body(&b.name)
                    .at(z.at)
                    .value("thickness_mm", z.thickness_mm)
                    .value("area_mm2", z.area_mm2)
                    .value("min_mm", t.wall_min),
                    true,
                ));
            }
        }
        reports.push(BodyReport {
            body: b.name.clone(),
            closed,
            shells: sh.len(),
            volume_mm3: mesh.volume(),
            thinnest_mm: thin.first().map(|z| z.thickness_mm),
        });
        metal.push((b.name.clone(), mesh));
    }
    // Le fichier entier : plusieurs corps de métal sont autant de pièces pour le fondeur
    // (doc 24, F-02 : une tête en corps séparé, flottante ou posée sur l'anneau).
    if only.is_none() && metal.len() > 1 {
        body_contacts(&mut out, &metal);
    }
    // Corps de bague : épaisseur saisie, au dos et au-dessus (doc 23, E-10 ; doc 24, F-06).
    let rings: Vec<gustave_document::Object> = s
        .doc
        .objects()
        .filter(|o| o.kind == RING_KIND)
        .cloned()
        .collect();
    for r in &rings {
        let th = real_prop(s, r, "thickness").unwrap_or(1.8);
        let th = real_prop(s, r, "top_thickness").map_or(th, |top| th.min(top));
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
    let mut at_finger: Vec<String> = Vec::new();
    for (g, info) in &named_gems {
        let p = culet_point(info);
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
                at_finger.push(g.clone());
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
    // Pierres : sertie, hors du métal, culasse dans le métal (doc 24, F-04).
    let findings = s
        .doc
        .objects()
        .any(|o| o.kind == super::FINDING_KIND && s.doc.state(o.id) == ObjectState::Ok);
    for (g, info) in &named_gems {
        let mine: Vec<&SettingSeen> = settings.iter().filter(|x| &x.gem == g).collect();
        let checked = |body: &Option<String>| {
            only.is_none() || body.as_deref().is_some_and(|b| Some(b) == only)
        };
        if mine.is_empty() {
            let hung = info.family == "briolette" && findings;
            if only.is_none() && !metal.is_empty() && !hung {
                out.push((
                    Issue::new(
                        "error",
                        "stone_unset",
                        format!("`{g}` has no setting: nothing holds it (design.setting)"),
                    )
                    .feature(g)
                    .at(girdle_point(info)),
                    true,
                ));
            }
        } else if !mine.iter().any(|x| checked(&x.body)) {
            continue;
        }
        // Culasse qui sort au dos du corps où la pierre est sertie.
        if at_finger.contains(g) {
            continue;
        }
        for x in mine.iter().filter(|x| x.on_target) {
            let Some((b, m)) = metal
                .iter()
                .find(|(n, _)| x.body.as_deref() == Some(n.as_str()))
            else {
                continue;
            };
            if let Some(below) = culet_out(info, &Bvh::new(m)) {
                out.push((
                    Issue::new(
                        "error",
                        "stone_through",
                        format!(
                            "the culet of `{g}` comes {below:.2} mm out of the back of `{b}`: \
                             the metal is too thin for this stone"
                        ),
                    )
                    .feature(g)
                    .body(b)
                    .at({
                        let c = culet_point(info);
                        [c.x, c.y, c.z]
                    })
                    .value("mm", below),
                    true,
                ));
            }
        }
    }
    // Alertes des sertis (doc 23, A-07) : celles qui rendent le serti impossible sont
    // des erreurs (doc 24, F-03, F-04).
    for x in &settings {
        if only.is_some() && x.body.as_deref() != only {
            continue;
        }
        for a in &x.alerts {
            let Some(severity) = alert_severity(a, t) else {
                continue;
            };
            let mut i = Issue::new(severity, "alert", a.message.clone()).feature(&x.name);
            i.values = a.values.clone();
            i.detail = Some(a.kind.clone());
            if a.kind == "hole_small" {
                i.values.insert("min_mm".into(), t.opening_min);
            }
            if let Some(g) = named_gems.iter().find(|(n, _)| n == &x.gem) {
                i.at = Some(girdle_point(&g.1));
            }
            out.push((i, severity == "error"));
        }
    }
    // Tige de coulée modélisée (doc 24, F-13).
    let sprues: Vec<String> = s
        .doc
        .objects()
        .filter(|o| o.kind == super::FINDING_KIND)
        .filter(|o| {
            matches!(s.doc.outputs(o.id).and_then(|m| m.get("type")),
                Some(Value::Text(k)) if k == "sprue")
        })
        .map(|o| o.name.clone())
        .collect();
    for f in sprues {
        out.push((
            Issue::new(
                "warning",
                "sprue_present",
                format!(
                    "`{f}` is a sprue: many casting services sprue the piece themselves and \
                     refuse modelled sprues; ask yours"
                ),
            )
            .feature(&f),
            false,
        ));
    }
    REPORTS.with(|r| *r.borrow_mut() = reports);
    out
}

/// Stones inside the metal, measured on the document as it is (doc 24, F-04): the
/// casting check runs it with every setting closed on its stone, where no metal may
/// enter a stone (the open seats are smaller than the stone on purpose).
pub fn stone_metal_issues(s: &mut Session, only: Option<&str>) -> Vec<(Issue, bool)> {
    crate::ops::recompute(s);
    let mut out = Vec::new();
    let all = bodies(&s.doc);
    let settings = settings_seen(s);
    let mut stones: Vec<(String, String, Mesh)> = Vec::new();
    let mut metal: Vec<(String, Mesh)> = Vec::new();
    for b in &all {
        let Some(mesh) = tip_mesh(s, b) else { continue };
        if is_stone_body(s, b) {
            if let Some(g) = b.features.first() {
                stones.push((g.clone(), b.name.clone(), mesh));
            }
        } else if only.is_none_or(|n| n == b.name) {
            metal.push((b.name.clone(), mesh));
        }
    }
    for (g, _, stone) in &stones {
        let mine: Vec<&SettingSeen> = settings.iter().filter(|x| &x.gem == g).collect();
        if only.is_some() && !mine.iter().any(|x| x.body.as_deref() == only) {
            continue;
        }
        let info = gem_info(s, g);
        let sb = stone.bbox();
        for (b, m) in &metal {
            let mb = m.bbox();
            if sb.max.x < mb.min.x
                || mb.max.x < sb.min.x
                || sb.max.y < mb.min.y
                || mb.max.y < sb.min.y
                || sb.max.z < mb.min.z
                || mb.max.z < sb.min.z
            {
                continue;
            }
            // Points à 0,02 mm sous la surface de la pierre : le contact ne compte pas.
            let p = super::inspect::stone_in_metal(stone, &Bvh::new(m), 0.02);
            if p.inside > 0 && p.depth_mm > 0.025 {
                let mut i = Issue::new(
                    "error",
                    "stone_in_metal",
                    format!(
                        "`{g}` lies {:.2} mm inside the metal of `{b}`: it cannot be set (cut \
                         a seat, or place it in the metal)",
                        p.depth_mm
                    ),
                )
                .feature(g)
                .body(b)
                .value("depth_mm", p.depth_mm)
                .value("points", p.inside as f64);
                if let Some(info) = &info {
                    i = i.at(girdle_point(info));
                }
                out.push((i, true));
            }
        }
    }
    out
}

/// What the check reads of a setting.
struct SettingSeen {
    name: String,
    gem: String,
    body: Option<String>,
    on_target: bool,
    alerts: Vec<Alert>,
}

fn settings_seen(s: &Session) -> Vec<SettingSeen> {
    let all = bodies(&s.doc);
    s.doc
        .objects()
        .filter(|o| o.kind == SETTING_KIND && s.doc.state(o.id) == ObjectState::Ok)
        .filter_map(|o| {
            let out = s.doc.outputs(o.id)?;
            let alerts = match out.get("alerts") {
                Some(Value::Json(j)) => serde_json::from_value(j.clone()).unwrap_or_default(),
                _ => Vec::new(),
            };
            let gem = match o.props.get("gem") {
                Some(Value::Ref(id)) => s.doc.get(*id)?.name.clone(),
                _ => return None,
            };
            let style = match out.get("style") {
                Some(Value::Text(t)) => super::setting::Style::parse(t),
                _ => None,
            };
            Some(SettingSeen {
                name: o.name.clone(),
                gem,
                body: all
                    .iter()
                    .find(|b| b.features.iter().any(|f| f == &o.name))
                    .map(|b| b.name.clone()),
                on_target: style.is_some_and(|st| st.on_target()),
                alerts,
            })
        })
        .collect()
}

/// Severity of a setting alert in the casting check (`None`: not a problem with these
/// thresholds).
fn alert_severity(a: &Alert, t: &Thresholds) -> Option<&'static str> {
    let v = |k: &str| a.values.get(k).copied();
    Some(match a.kind.as_str() {
        // Griffe ou paroi sous le minimum de fonte : elle ne se coule pas.
        "prong_thin" => {
            let min = v("min_mm").unwrap_or(t.detail_min).min(t.detail_min);
            if v("prong_mm").is_some_and(|x| x < min - 1e-9) {
                "error"
            } else {
                "warning"
            }
        }
        "wall_thin" => {
            let min = v("min_mm").unwrap_or(t.detail_min).min(t.detail_min);
            if v("wall_mm").is_some_and(|x| x < min - 1e-9) {
                "error"
            } else {
                "warning"
            }
        }
        // La pierre n'est pas tenue, ou un grain ne touche rien.
        "wire_thin" | "stone_high" | "bead_floating" | "bead_missing" => "error",
        // Trou de lumière : comparé à l'ouverture minimale du préréglage.
        "hole_small" => {
            if v("hole_mm").is_some_and(|x| x >= t.opening_min) {
                return None;
            }
            "warning"
        }
        _ => "warning",
    })
}

/// World point at the middle of the girdle of a stone.
fn girdle_point(g: &GemInfo) -> [f64; 3] {
    let c = Transform3 { m: g.transform }.apply_point(Point3::new(
        0.0,
        0.0,
        0.5 * (g.girdle_top + g.girdle_bottom),
    ));
    [c.x, c.y, c.z]
}

/// How far the culet of a stone comes out under the metal around its seat (mm), if it
/// does: the bottom of the metal is probed 0.3 mm outside the girdle, in 8 directions.
fn culet_out(g: &GemInfo, bvh: &Bvh) -> Option<f64> {
    let tr = Transform3 { m: g.transform };
    let down = tr.apply_vec(Vec3::new(0.0, 0.0, -1.0));
    let from = g.top + 5.0;
    let span = from - g.bottom + 10.0;
    let mut bottom = f64::INFINITY;
    for k in 0..8 {
        let a = std::f64::consts::TAU * k as f64 / 8.0;
        let u = [a.cos(), a.sin()];
        let r = g
            .outline
            .iter()
            .map(|p| p[0] * u[0] + p[1] * u[1])
            .fold(0.0, f64::max)
            + 0.3;
        let o = tr.apply_point(Point3::new(u[0] * r, u[1] * r, from));
        if let Some(t) = bvh
            .hits(o, down, span)
            .into_iter()
            .fold(None, |m: Option<f64>, t| Some(m.map_or(t, |m| m.max(t))))
        {
            bottom = bottom.min(from - t);
        }
    }
    (bottom.is_finite() && g.bottom < bottom - 0.05).then_some(bottom - g.bottom)
}

/// Thin zones of a metal body: a tapered edge around one stone (the rim of a seat, a
/// prong tip) or a web between two stones is a warning, grouped by stone; metal thin
/// all through (a wall, a prong, a wire) is an error (doc 24, F-03, F-30).
fn thin_issues(
    out: &mut Vec<(Issue, bool)>,
    body: &str,
    thin: &[super::inspect::ThinSpot],
    gems: &[(String, GemInfo)],
    settings: &[SettingSeen],
    t: &Thresholds,
) {
    let infos: Vec<GemInfo> = gems.iter().map(|(_, g)| g.clone()).collect();
    // Par pierre (ou paire de pierres) : nombre de zones, la plus mince et sa place.
    let mut edges: BTreeMap<Vec<usize>, (usize, f64, [f64; 3])> = BTreeMap::new();
    let mut errors = 0;
    for z in thin {
        let near = near_stone_ids(&infos, z.at, SEAT_EDGE_REACH);
        // Cloison : une seconde pierre un peu plus loin (sous le rondiste, les sièges se
        // resserrent avec les pavillons).
        let web = near.len() >= 2
            || (near.len() == 1 && near_stone_ids(&infos, z.at, 2.0 * SEAT_EDGE_REACH).len() >= 2);
        // Arête vive d'un siège : épaisseur qui croît vite dans la zone, ou zone minuscule.
        let tapered = z.tapered >= 0.5 || z.area_mm2 < 0.1;
        if web || (near.len() == 1 && tapered) {
            // Cloisons : un seul avertissement par corps ; bords de siège : un par pierre.
            let key = if web { Vec::new() } else { near };
            let e = edges.entry(key).or_insert((0, f64::INFINITY, z.at));
            e.0 += 1;
            if z.thickness_mm < e.1 {
                e.1 = z.thickness_mm;
                e.2 = z.at;
            }
            continue;
        }
        errors += 1;
        if errors > THIN_LISTED {
            continue;
        }
        let mut i = Issue::new(
            "error",
            "thin",
            format!(
                "`{body}` is only {:.2} mm thick here (minimum {} mm)",
                z.thickness_mm, t.detail_min
            ),
        )
        .body(body)
        .at(z.at)
        .value("thickness_mm", z.thickness_mm)
        .value("min_mm", t.detail_min);
        if let Some(&k) = near.first()
            && let Some(x) = settings.iter().find(|x| x.gem == gems[k].0)
        {
            i = i.feature(&x.name);
        }
        out.push((i, true));
    }
    for (key, (count, thinnest, at)) in edges {
        let (kind, message) = if key.is_empty() {
            (
                "stone_web",
                format!(
                    "{count} web(s) between stones of `{body}` down to {thinnest:.2} mm: usual in \
                     pavé and rows (0.15 mm between girdles at least), set by a setter"
                ),
            )
        } else {
            (
                "seat_edge",
                format!(
                    "{count} edge(s) of the seat of `{}` taper to {thinnest:.2} mm: the setter \
                     forms them",
                    gems[key[0]].0
                ),
            )
        };
        let mut i = Issue::new("warning", kind, message)
            .body(body)
            .at(at)
            .value("thickness_mm", thinnest)
            .value("count", count as f64)
            .value("min_mm", t.detail_min);
        if let Some(x) = key
            .first()
            .and_then(|k| settings.iter().find(|x| x.gem == gems[*k].0))
        {
            i = i.feature(&x.name);
        }
        out.push((i, false));
    }
    if errors > THIN_LISTED {
        out.push((
            Issue::new(
                "error",
                "thin",
                format!("`{body}` has {} more thin places", errors - THIN_LISTED),
            )
            .body(body)
            .value("count", (errors - THIN_LISTED) as f64)
            .value("min_mm", t.detail_min),
            true,
        ));
    }
}

/// Thin places listed one by one per body (the others are counted in one issue).
const THIN_LISTED: usize = 8;

/// Separate metal bodies in one casting file (doc 24, F-02): bodies that touch must be
/// joined; a body that touches none of the main group would cast as a separate piece.
fn body_contacts(out: &mut Vec<(Issue, bool)>, metal: &[(String, Mesh)]) {
    let n = metal.len();
    let bvhs: Vec<Bvh> = metal.iter().map(|(_, m)| Bvh::new(m)).collect();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (metal[i].1.bbox(), metal[j].1.bbox());
            let m = 0.05;
            if a.max.x + m < b.min.x
                || b.max.x + m < a.min.x
                || a.max.y + m < b.min.y
                || b.max.y + m < a.min.y
                || a.max.z + m < b.min.z
                || b.max.z + m < a.min.z
            {
                continue;
            }
            let touch = metal[i].1.positions.iter().any(|p| bvhs[j].contains(*p))
                || metal[j].1.positions.iter().any(|p| bvhs[i].contains(*p));
            if !touch {
                continue;
            }
            let (ri, rj) = (find(&mut parent, i), find(&mut parent, j));
            parent[ri] = rj;
            let (bi, bj) = (&metal[i].0, &metal[j].0);
            let mut issue = Issue::new(
                "error",
                "bodies_unjoined",
                format!(
                    "`{bi}` and `{bj}` touch but are separate bodies: the file holds two \
                     overlapping pieces; join them (setting `target`, or a union)"
                ),
            )
            .body(bi);
            issue.other = Some(bj.clone());
            out.push((issue, true));
        }
    }
    // Groupe principal : le plus gros volume.
    let mut volume: BTreeMap<usize, f64> = BTreeMap::new();
    for (i, (_, m)) in metal.iter().enumerate() {
        *volume.entry(find(&mut parent, i)).or_default() += m.volume().abs();
    }
    let main = volume
        .iter()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map_or(0, |(k, _)| *k);
    let main_name = (0..n)
        .find(|&i| find(&mut parent, i) == main)
        .map(|i| metal[i].0.clone())
        .unwrap_or_default();
    for (i, (name, mesh)) in metal.iter().enumerate() {
        if find(&mut parent, i) == main {
            continue;
        }
        let bb = mesh.bbox();
        let mut issue = Issue::new(
            "error",
            "body_apart",
            format!(
                "`{}` does not touch `{main_name}`: it would cast as a separate piece; join \
                 it, or export each body alone (`body`)",
                name
            ),
        )
        .body(name)
        .at([
            0.5 * (bb.min.x + bb.max.x),
            0.5 * (bb.min.y + bb.max.y),
            0.5 * (bb.min.z + bb.max.z),
        ]);
        issue.other = Some(main_name.clone());
        out.push((issue, true));
    }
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
    let mut found = check_as_is(s, only, &t);
    let reports = REPORTS.with(|r| std::mem::take(&mut *r.borrow_mut()));
    // Pierres dans le métal : sertis fermés sur leur pierre (doc 24, F-04).
    s.doc = super::with_setting_state(&original, State::Set);
    found.extend(stone_metal_issues(s, only));
    REPORTS.with(|r| *r.borrow_mut() = reports);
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

/// [`grow`], except the vertices for which `keep` is true (the finger side of a ring,
/// the seats of the stones): they stay where they are (doc 24, F-11).
pub fn grow_except(mesh: &Mesh, d: f64, keep: &dyn Fn(Point3) -> bool) -> Mesh {
    let grown = grow(mesh, d);
    let mut out = grown.clone();
    for (i, p) in mesh.positions.iter().enumerate() {
        if keep(*p) {
            out.positions[i] = *p;
        }
    }
    out.recompute_normals();
    out
}

/// What a finishing allowance must not move in the document `s` (doc 24, F-11): the
/// inside of every ring shank (its size) and the metal against a stone (its seat).
pub fn allowance_keep(s: &Session) -> impl Fn(Point3) -> bool + use<> {
    let rings: Vec<(f64, f64)> = s
        .doc
        .objects()
        .filter(|o| o.kind == RING_KIND)
        .filter_map(|o| {
            let d = real_prop(s, o, "inside_diameter")?;
            let w = real_prop(s, o, "width").unwrap_or(2.5);
            Some((d / 2.0, w))
        })
        .collect();
    let gems: Vec<GemInfo> = s
        .doc
        .objects()
        .filter(|o| o.kind == GEM_KIND)
        .filter_map(|o| gem_info(s, &o.name))
        .collect();
    move |p: Point3| {
        let finger = rings
            .iter()
            .any(|(r, w)| p.x.hypot(p.z) < r + 0.01 && p.y.abs() < w / 2.0 + 3.0);
        finger || !near_stone_ids(&gems, [p.x, p.y, p.z], 0.05).is_empty()
    }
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
