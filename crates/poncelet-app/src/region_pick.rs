//! Profile regions picked in the 3D view (revue doc 19, R-902).
//!
//! Conception (français) : quand le champ « Régions » d'une extrusion ou d'une
//! révolution est actif, le rayon du curseur coupe le plan de l'esquisse ; la région qui
//! contient ce point (arrangement de `poncelet_core::regions`) est hachurée au survol et
//! un clic l'ajoute à la liste `regions` du dialogue ou l'en retire. Les régions déjà
//! choisies restent hachurées dans la couleur de sélection. L'arrangement est gardé tant
//! que la sortie de l'esquisse ne change pas.
//!
//! Même mécanique pour l'axe d'une révolution (R-903) : champ « Axe » actif, la ligne de
//! l'esquisse du profil la plus proche du curseur (6 px, lignes de construction
//! comprises) est surlignée ; un clic la prend comme axe (`axis = "E<id>"`).

use gustave_document::{Document, ObjectId};
use gustave_viewport::{SceneLine, Vec3, ViewFrame};
use poncelet_core::Frame;
use poncelet_core::regions::{Arrangement, RegionInfo, sketch_arrangement};
use serde_json::Value as Json;
use std::sync::Arc;

/// Operations whose dialog has a « Regions » field.
pub const REGION_OPS: &[&str] = &["design.extrude", "design.revolve", "design.sweep"];

/// Distance (pixels) under which a sketch line is picked as revolution axis.
const LINE_PX: f64 = 6.0;

/// What a click in the view gives to the open dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickTarget {
    /// A region of the profile sketch (field `regions`).
    Regions(ObjectId),
    /// A line of the profile sketch as revolution axis (field `axis`).
    AxisLine(ObjectId),
}

/// Arrangement cache and hovered region.
#[derive(Default)]
pub struct RegionPicker {
    cache: Option<(ObjectId, usize, Arc<Arrangement>)>,
    /// Region under the cursor (name), when the field is active.
    pub hover: Option<String>,
}

/// Sketch whose regions the dialog `op` / `params` picks, when its field `regions` is
/// active.
pub fn target(doc: &Document, op: &str, field: Option<&str>, params: &Json) -> Option<PickTarget> {
    let name = params.get("profile").and_then(Json::as_str)?;
    let sk = doc.by_name(name).map(|o| o.id)?;
    match field {
        Some("regions") if REGION_OPS.contains(&op) => Some(PickTarget::Regions(sk)),
        Some("axis") if op == "design.revolve" => Some(PickTarget::AxisLine(sk)),
        _ => None,
    }
}

/// Applies a click on `name` (region name, or `E<id>` line) to the dialog parameters.
pub fn apply(t: PickTarget, params: &mut Json, name: &str) {
    match t {
        PickTarget::Regions(_) => toggle(params, name),
        PickTarget::AxisLine(_) => {
            if let Some(obj) = params.as_object_mut() {
                obj.insert("axis".into(), Json::String(name.to_string()));
                obj.remove("axis_edge");
                obj.remove("axis_body");
            }
        }
    }
}

/// Lines of the solved sketch `sketch` (construction included): `(id, a, b)` in sketch
/// coordinates.
fn sketch_lines(doc: &Document, sketch: ObjectId) -> Vec<(u32, [f64; 2], [f64; 2])> {
    use gustave_document::Value;
    use gustave_sketch::{EntityKind, LineId};
    let solved: gustave_sketch::Sketch = match doc.outputs(sketch).and_then(|o| o.get("solved")) {
        Some(Value::Json(j)) => match serde_json::from_value(j.clone()) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    solved
        .entities()
        .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
        .filter_map(|(id, _)| {
            let (a, b) = solved.line(LineId(id)).ok()?;
            Some((id.0, [a.x, a.y], [b.x, b.y]))
        })
        .collect()
}

/// Names of the regions chosen in the dialog parameters.
pub fn chosen(params: &Json) -> Vec<String> {
    params
        .get("regions")
        .and_then(Json::as_array)
        .map(|l| {
            l.iter()
                .filter_map(Json::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// Adds the region `name` to the `regions` list of `params`, or removes it.
pub fn toggle(params: &mut Json, name: &str) {
    let mut l = chosen(params);
    if let Some(i) = l.iter().position(|n| n == name) {
        l.remove(i);
    } else {
        l.push(name.to_string());
    }
    if let Some(obj) = params.as_object_mut() {
        obj.insert(
            "regions".into(),
            Json::Array(l.into_iter().map(Json::String).collect()),
        );
    }
}

fn to3(f: &Frame, p: [f64; 2]) -> Vec3 {
    let (o, x, y) = (f.origin, f.x, f.y);
    Vec3::new(
        o.x + x.x * p[0] + y.x * p[1],
        o.y + x.y * p[0] + y.y * p[1],
        o.z + x.z * p[0] + y.z * p[1],
    )
}

/// Hatching of a region (sketch coordinates): its outline, its holes and parallel
/// strokes inside it (even-odd rule), `step` apart.
fn hatch(r: &RegionInfo, step: f64) -> Vec<Vec<[f64; 2]>> {
    let mut out: Vec<Vec<[f64; 2]>> = Vec::new();
    let loops: Vec<&Vec<[f64; 2]>> = std::iter::once(&r.outline).chain(r.holes.iter()).collect();
    for l in &loops {
        let mut c = (*l).clone();
        if let Some(first) = l.first() {
            c.push(*first);
        }
        out.push(c);
    }
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in &r.outline {
        // Hachures à 45° : abscisse u = x − y.
        lo = lo.min(p[0] - p[1]);
        hi = hi.max(p[0] - p[1]);
    }
    if !lo.is_finite() || step <= 0.0 {
        return out;
    }
    let mut u = (lo / step).floor() * step + step * 0.5;
    let mut guard = 0;
    while u < hi && guard < 400 {
        // Droite x − y = u, paramétrée par t = x + y.
        let mut ts: Vec<f64> = Vec::new();
        for l in &loops {
            let n = l.len();
            for i in 0..n {
                let (a, b) = (l[i], l[(i + 1) % n]);
                let (ua, ub) = (a[0] - a[1], b[0] - b[1]);
                if (ua - u) * (ub - u) < 0.0 {
                    let k = (u - ua) / (ub - ua);
                    ts.push((a[0] + a[1]) + k * ((b[0] + b[1]) - (a[0] + a[1])));
                }
            }
        }
        ts.sort_by(f64::total_cmp);
        for pair in ts.as_chunks::<2>().0 {
            let p = |t: f64| [(t + u) / 2.0, (t - u) / 2.0];
            out.push(vec![p(pair[0]), p(pair[1])]);
        }
        u += step;
        guard += 1;
    }
    out
}

impl RegionPicker {
    /// Arrangement of `sketch` (cached while its outputs are unchanged).
    pub fn arrangement(&mut self, doc: &Document, sketch: ObjectId) -> Option<Arc<Arrangement>> {
        let stamp = doc
            .outputs(sketch)
            .map(|o| std::ptr::from_ref(o) as usize)?;
        if let Some((id, s, a)) = &self.cache
            && *id == sketch
            && *s == stamp
        {
            return Some(a.clone());
        }
        let a = Arc::new(sketch_arrangement(doc, sketch)?);
        self.cache = Some((sketch, stamp, a.clone()));
        Some(a)
    }

    /// Region (or axis line `E<id>`) of the target under the screen point (`sx`, `sy`).
    pub fn at(
        &mut self,
        doc: &Document,
        t: PickTarget,
        view: &ViewFrame,
        sx: f64,
        sy: f64,
    ) -> Option<String> {
        let sketch = match t {
            PickTarget::Regions(sk) => sk,
            PickTarget::AxisLine(sk) => return line_at(doc, sk, view, sx, sy),
        };
        let arr = self.arrangement(doc, sketch)?;
        let (f, _) = crate::model::sketch_placement(doc, sketch);
        let ray = view.ray(sx, sy);
        let o = Vec3::new(f.origin.x, f.origin.y, f.origin.z);
        let n = Vec3::new(f.normal.x, f.normal.y, f.normal.z);
        let t = ray.hit_plane(o, n)?;
        let w = ray.origin + ray.dir * t;
        let d = w - o;
        let p = gustave_math::Point2::new(
            d.dot(Vec3::new(f.x.x, f.x.y, f.x.z)),
            d.dot(Vec3::new(f.y.x, f.y.y, f.y.z)),
        );
        let i = arr.region_at(p)?;
        Some(arr.regions()[i].name.clone())
    }

    /// Hatched outlines of the chosen regions (`chosen` colour) and of the hovered one
    /// (`hover` colour), drawn over the solids.
    pub fn lines(
        &mut self,
        doc: &Document,
        t: PickTarget,
        params: &Json,
        chosen_color: [u8; 4],
        hover_color: [u8; 4],
    ) -> Vec<SceneLine> {
        let sketch = match t {
            PickTarget::Regions(sk) => sk,
            PickTarget::AxisLine(sk) => {
                let (f, _) = crate::model::sketch_placement(doc, sk);
                let current = params
                    .get("axis")
                    .and_then(Json::as_str)
                    .map(|a| a.trim().trim_start_matches(['E', 'e']).to_string());
                return sketch_lines(doc, sk)
                    .into_iter()
                    .filter_map(|(id, a, b)| {
                        let name = format!("E{id}");
                        let color = if self.hover.as_deref() == Some(name.as_str()) {
                            hover_color
                        } else if current.as_deref() == Some(id.to_string().as_str()) {
                            chosen_color
                        } else {
                            return None;
                        };
                        Some(SceneLine {
                            points: vec![to3(&f, a), to3(&f, b)],
                            color,
                            on_top: true,
                        })
                    })
                    .collect();
            }
        };
        let picked = chosen(params);
        let Some(arr) = self.arrangement(doc, sketch) else {
            return Vec::new();
        };
        let (f, _) = crate::model::sketch_placement(doc, sketch);
        let regions = arr.regions();
        let mut out = Vec::new();
        for r in &regions {
            let hovered = self.hover.as_deref() == Some(r.name.as_str());
            let color = if hovered {
                hover_color
            } else if picked.contains(&r.name) {
                chosen_color
            } else {
                continue;
            };
            let size = r.area.abs().sqrt().max(1.0);
            for stroke in hatch(r, (size / 12.0).clamp(0.5, 8.0)) {
                out.push(SceneLine {
                    points: stroke.iter().map(|p| to3(&f, *p)).collect(),
                    color,
                    on_top: true,
                });
            }
        }
        out
    }
}

/// Line of `sketch` nearest the screen point (`sx`, `sy`) within [`LINE_PX`]: `E<id>`.
fn line_at(doc: &Document, sketch: ObjectId, view: &ViewFrame, sx: f64, sy: f64) -> Option<String> {
    let (f, _) = crate::model::sketch_placement(doc, sketch);
    let mut best: Option<(f64, u32)> = None;
    for (id, a, b) in sketch_lines(doc, sketch) {
        let (Some(p), Some(q)) = (view.project(to3(&f, a)), view.project(to3(&f, b))) else {
            continue;
        };
        let (dx, dy) = (q.x - p.x, q.y - p.y);
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 {
            (((sx - p.x) * dx + (sy - p.y) * dy) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let d = (sx - (p.x + t * dx)).hypot(sy - (p.y + t * dy));
        if d <= LINE_PX && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, id));
        }
    }
    best.map(|(_, id)| format!("E{id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hatching_stays_inside_the_region() {
        let r = RegionInfo {
            name: "E1".into(),
            area: 100.0,
            entities: vec![1],
            outline: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            holes: Vec::new(),
        };
        let strokes = hatch(&r, 2.0);
        assert!(strokes.len() > 5);
        for s in &strokes {
            for p in s {
                assert!((-1e-9..=10.0 + 1e-9).contains(&p[0]), "{p:?}");
                assert!((-1e-9..=10.0 + 1e-9).contains(&p[1]), "{p:?}");
            }
        }
        let mut params = serde_json::json!({});
        toggle(&mut params, "E1");
        toggle(&mut params, "E2");
        toggle(&mut params, "E1");
        assert_eq!(chosen(&params), vec!["E2".to_string()]);
    }
}
