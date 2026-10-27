//! Profile regions picked in the 3D view (revue doc 19, R-902).
//!
//! Conception (français) : quand le champ « Régions » d'une extrusion ou d'une
//! révolution est actif, le rayon du curseur coupe le plan de l'esquisse ; la région qui
//! contient ce point (arrangement de `poncelet_core::regions`) est hachurée au survol et
//! un clic l'ajoute à la liste `regions` du dialogue ou l'en retire. Les régions déjà
//! choisies restent hachurées dans la couleur de sélection. L'arrangement est gardé tant
//! que la sortie de l'esquisse ne change pas.
//!
//! Lot I, I2 (R-1752, R-1753) : dès qu'une fonction qui prend un profil est ouverte
//! (extrusion, enlèvement, révolution, balayage) et que son champ actif n'attend pas une
//! face ou un plan, les régions de **toutes** les esquisses dessinées dans la vue sont
//! candidates, avant les faces : une esquisse posée sur une face se choisit d'un clic sur
//! sa région (la face dessous ne l'est plus), le survol hachure la région visée (et la
//! face n'est plus pré-sélectionnée), un clic sur une autre esquisse en fait le profil.
//! Une région cachée derrière le solide ne passe pas devant lui. Pour choisir la face
//! (plan d'esquisse, « Jusqu'à »), on active son champ dans le dialogue : les faces
//! reprennent alors la main. Le profil choisi reste hachuré tant que la fonction est
//! ouverte (régions choisies, ou tout le profil quand aucune ne l'est).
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

/// The loft: a click on a sketch drawn in the view adds it to the sections, or removes it
/// (lot J2 du doc 19, PIE4-6).
pub const LOFT_OP: &str = "design.loft";

/// Section sketches of a loft dialog, in order.
pub fn sections(params: &Json) -> Vec<String> {
    params
        .get("sections")
        .and_then(Json::as_array)
        .map(|l| {
            l.iter()
                .filter_map(Json::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// Adds the sketch `name` after the sections of a loft, or removes it when it is one.
pub fn toggle_section(params: &mut Json, name: &str) {
    let mut l = sections(params);
    if let Some(i) = l.iter().position(|n| n == name) {
        l.remove(i);
    } else {
        l.push(name.to_string());
    }
    if let Some(obj) = params.as_object_mut() {
        obj.insert(
            "sections".into(),
            Json::Array(l.into_iter().map(Json::String).collect()),
        );
    }
}

/// Is a click in the view a profile pick for the dialog `op` whose active field is
/// `field` (Lot I, I2, R-1752)? Yes for the operations with a « Regions » field, unless
/// the active field waits for something else (a face, a plane, a path…).
pub fn takes_profile(op: &str, field: Option<&str>) -> bool {
    REGION_OPS.contains(&op) && matches!(field, None | Some("regions" | "profile"))
}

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
    cache: Vec<(ObjectId, usize, Arc<Arrangement>)>,
    /// Region under the cursor (name), when the field is active.
    pub hover: Option<String>,
    /// Region of a sketch under the cursor while a dialog takes a profile (Lot I, I2,
    /// R-1752): `(sketch, region)`; it hides the hover of the face under it.
    pub profile_hover: Option<(ObjectId, String)>,
}

/// Applies a click on the region `region` of `sketch` (named `name`) to the parameters of
/// a dialog that takes a profile (Lot I, I2, R-1752): another sketch becomes the profile
/// (with this region when it has several); a region of the current profile is added to
/// its regions or removed (several regions), or kept (a single one). Returns `true` when
/// the parameters changed.
pub fn apply_profile_click(
    doc: &Document,
    params: &mut Json,
    name: &str,
    region: &str,
    regions: usize,
) -> bool {
    let current = params.get("profile").and_then(Json::as_str) == Some(name);
    if current {
        if regions < 2 {
            return false;
        }
        toggle(params, region);
        return true;
    }
    let Some(obj) = params.as_object_mut() else {
        return false;
    };
    obj.insert("profile".into(), Json::String(name.to_string()));
    if regions >= 2 {
        obj.insert("regions".into(), serde_json::json!([region]));
    } else {
        obj.remove("regions");
    }
    // L'esquisse posée sur une face s'ajoute au corps porteur (R-318), sans plan propre
    // (R-322), comme au préremplissage.
    if let Some((_, body)) = crate::model::sketch_face_support(doc, name) {
        obj.remove("plane");
        obj.remove("face");
        // « Nouveau corps » est la valeur par défaut de la liste (elle est écrite dès son
        // affichage, R-006) : sur une face, c'est « Ajouter » au corps porteur ; un
        // enlèvement ou une intersection gardent leur opération.
        if obj
            .get("operation")
            .and_then(Json::as_str)
            .is_none_or(|o| o == "new")
        {
            obj.insert("operation".into(), Json::String("join".into()));
        }
        if obj.get("operation").and_then(Json::as_str) != Some("new") {
            obj.insert("target".into(), Json::String(body));
        }
    }
    true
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

/// Spacing of the hatching of a region of area `area` (sketch units).
fn step_of(area: f64) -> f64 {
    // Rayures lisibles comme telles (une demi-douzaine sur la largeur), pas un aplat.
    (area.abs().sqrt().max(1.0) / 6.0).clamp(0.5, 8.0)
}

/// Boundary segments of a region (outline and holes, sketch coordinates).
fn region_segments(r: &RegionInfo) -> Vec<([f64; 2], [f64; 2])> {
    std::iter::once(&r.outline)
        .chain(r.holes.iter())
        .flat_map(|l| (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])))
        .collect()
}

/// Hatching of a region (sketch coordinates): its outline, its holes and parallel
/// strokes inside it (even-odd rule), `step` apart.
fn hatch(r: &RegionInfo, step: f64) -> Vec<Vec<[f64; 2]>> {
    hatch_segments(&region_segments(r), step)
}

/// Cross-hatching of a region: its outline and strokes in both diagonal directions (the
/// chosen profile, lot J2 du doc 19, PIE4-3).
fn cross_hatch(r: &RegionInfo, step: f64) -> Vec<Vec<[f64; 2]>> {
    let segments = region_segments(r);
    let mut out = hatch_segments(&segments, step);
    out.extend(diagonal_strokes(&segments, step, -1.0));
    out
}

/// Hatching of the whole profile (no region chosen, Lot I, I2, R-1753): what the
/// extrusion takes by default, the even-odd union of the closed contours. The boundary
/// pieces shared by two regions are counted once (the contours of the sketch).
///
/// Lot J2 du doc 19 (PIE4-3) : quadrillage (deux diagonales) et non plus rayures
/// simples, pour qu'un profil ne se confonde jamais avec une face rayée (faces modifiées,
/// rayures à 45° en pixels d'écran) ni avec une face sélectionnée (aplat).
fn whole_profile_hatch(regions: &[RegionInfo]) -> Vec<Vec<[f64; 2]>> {
    if let [r] = regions {
        return cross_hatch(r, step_of(r.area));
    }
    let key = |p: [f64; 2]| ((p[0] * 1e6).round() as i64, (p[1] * 1e6).round() as i64);
    let mut seen = std::collections::BTreeSet::new();
    let mut segments = Vec::new();
    let mut area = 0.0;
    for r in regions {
        area += r.area.abs();
        for l in std::iter::once(&r.outline).chain(r.holes.iter()) {
            for i in 0..l.len() {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                let (ka, kb) = (key(a), key(b));
                if seen.insert(if ka <= kb { (ka, kb) } else { (kb, ka) }) {
                    segments.push((a, b));
                }
            }
        }
    }
    let mut out = hatch_segments(&segments, step_of(area));
    out.extend(diagonal_strokes(&segments, step_of(area), -1.0));
    out
}

/// Hatching bounded by `segments` (closed contours, sketch coordinates): the segments
/// themselves and strokes at 45° inside them (even-odd rule), `step` apart.
fn hatch_segments(segments: &[([f64; 2], [f64; 2])], step: f64) -> Vec<Vec<[f64; 2]>> {
    let mut out: Vec<Vec<[f64; 2]>> = segments.iter().map(|(a, b)| vec![*a, *b]).collect();
    out.extend(diagonal_strokes(segments, step, 1.0));
    out
}

/// Strokes inside `segments` (even-odd rule), `step` apart, along the diagonal `x − y`
/// constant (`sign` = 1, 45°) or `x + y` constant (`sign` = −1, 135°).
fn diagonal_strokes(segments: &[([f64; 2], [f64; 2])], step: f64, sign: f64) -> Vec<Vec<[f64; 2]>> {
    let mut out = Vec::new();
    // Abscisse u = x − sign·y le long de la normale aux traits, paramètre t = x + sign·y.
    let u_of = |p: [f64; 2]| p[0] - sign * p[1];
    let t_of = |p: [f64; 2]| p[0] + sign * p[1];
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for (p, _) in segments {
        lo = lo.min(u_of(*p));
        hi = hi.max(u_of(*p));
    }
    if !lo.is_finite() || step <= 0.0 {
        return out;
    }
    let mut u = (lo / step).floor() * step + step * 0.5;
    let mut guard = 0;
    while u < hi && guard < 400 {
        let mut ts: Vec<f64> = Vec::new();
        for (a, b) in segments {
            let (ua, ub) = (u_of(*a), u_of(*b));
            if (ua - u) * (ub - u) < 0.0 {
                let k = (u - ua) / (ub - ua);
                ts.push(t_of(*a) + k * (t_of(*b) - t_of(*a)));
            }
        }
        ts.sort_by(f64::total_cmp);
        for pair in ts.as_chunks::<2>().0 {
            let p = |t: f64| [(t + u) / 2.0, sign * (t - u) / 2.0];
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
        if let Some((_, _, a)) = self
            .cache
            .iter()
            .find(|(id, s, _)| *id == sketch && *s == stamp)
        {
            return Some(a.clone());
        }
        let a = Arc::new(sketch_arrangement(doc, sketch)?);
        self.cache.retain(|(id, _, _)| *id != sketch);
        // Quelques esquisses candidates à la fois (R-1752) : un petit cache suffit.
        if self.cache.len() >= 16 {
            self.cache.remove(0);
        }
        self.cache.push((sketch, stamp, a.clone()));
        Some(a)
    }

    /// Region of one of `sketches` under the screen point (`sx`, `sy`), the nearest along
    /// the ray, not hidden behind the solid hit at `solid_t` (Lot I, I2, R-1752):
    /// `(sketch, region, number of regions of the sketch)`.
    pub fn profile_at(
        &mut self,
        doc: &Document,
        sketches: &[ObjectId],
        view: &ViewFrame,
        sx: f64,
        sy: f64,
        solid_t: Option<f64>,
    ) -> Option<(ObjectId, String, usize)> {
        let ray = view.ray(sx, sy);
        let mut best: Option<(f64, ObjectId, String, usize)> = None;
        for &sk in sketches {
            let Some(arr) = self.arrangement(doc, sk) else {
                continue;
            };
            let (f, _) = crate::model::sketch_placement(doc, sk);
            let o = Vec3::new(f.origin.x, f.origin.y, f.origin.z);
            let n = Vec3::new(f.normal.x, f.normal.y, f.normal.z);
            let Some(t) = ray.hit_plane(o, n) else {
                continue;
            };
            // Esquisse posée sur la face touchée : même distance, aux arrondis près.
            if solid_t.is_some_and(|st| t > st + 1e-3 + 1e-4 * st.abs()) {
                continue;
            }
            if best.as_ref().is_some_and(|(bt, ..)| *bt <= t) {
                continue;
            }
            let w = ray.origin + ray.dir * t;
            let d = w - o;
            let p = gustave_math::Point2::new(
                d.dot(Vec3::new(f.x.x, f.x.y, f.x.z)),
                d.dot(Vec3::new(f.y.x, f.y.y, f.y.z)),
            );
            if let Some(i) = arr.region_at(p) {
                let regions = arr.regions();
                best = Some((t, sk, regions[i].name.clone(), regions.len()));
            }
        }
        best.map(|(_, sk, name, n)| (sk, name, n))
    }

    /// Hatching of the profile of the open dialog (Lot I, I2, R-1753): its chosen regions,
    /// or the whole profile when none is chosen, in `chosen_color`; the hovered region in
    /// `hover_color`. Drawn over the solids.
    pub fn profile_lines(
        &mut self,
        doc: &Document,
        profile: Option<ObjectId>,
        params: &Json,
        chosen_color: [u8; 4],
        hover_color: [u8; 4],
    ) -> Vec<SceneLine> {
        let mut out = Vec::new();
        let picked = chosen(params);
        let hover = self.profile_hover.clone();
        if let Some(sk) = profile
            && let Some(arr) = self.arrangement(doc, sk)
        {
            let (f, _) = crate::model::sketch_placement(doc, sk);
            let regions = arr.regions();
            let strokes: Vec<Vec<[f64; 2]>> = if picked.is_empty() {
                whole_profile_hatch(&regions)
            } else {
                regions
                    .iter()
                    .filter(|r| picked.contains(&r.name))
                    .filter(|r| hover.as_ref() != Some(&(sk, r.name.clone())))
                    .flat_map(|r| cross_hatch(r, step_of(r.area)))
                    .collect()
            };
            out.extend(strokes.into_iter().map(|s| SceneLine {
                points: s.iter().map(|p| to3(&f, *p)).collect(),
                color: chosen_color,
                on_top: true,
            }));
        }
        if let Some((sk, name)) = hover
            && let Some(arr) = self.arrangement(doc, sk)
            && let Some(r) = arr.regions().into_iter().find(|r| r.name == name)
        {
            let (f, _) = crate::model::sketch_placement(doc, sk);
            out.extend(hatch(&r, step_of(r.area)).into_iter().map(|s| SceneLine {
                points: s.iter().map(|p| to3(&f, *p)).collect(),
                color: hover_color,
                on_top: true,
            }));
        }
        out
    }

    /// Cross-hatching of a whole sketch (section of a loft, PIE4-6), drawn over the solids.
    pub fn section_lines(
        &mut self,
        doc: &Document,
        sketch: ObjectId,
        color: [u8; 4],
    ) -> Vec<SceneLine> {
        let Some(arr) = self.arrangement(doc, sketch) else {
            return Vec::new();
        };
        let (f, _) = crate::model::sketch_placement(doc, sketch);
        whole_profile_hatch(&arr.regions())
            .into_iter()
            .map(|s| SceneLine {
                points: s.iter().map(|p| to3(&f, *p)).collect(),
                color,
                on_top: true,
            })
            .collect()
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
            for stroke in hatch(r, step_of(r.area)) {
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

    /// Lot J2 du doc 19 (PIE4-3) : le profil choisi est quadrillé (traits dans les deux
    /// diagonales), à l'intérieur de sa région, pour ne pas ressembler à une face rayée.
    #[test]
    fn the_chosen_profile_is_cross_hatched_inside_its_region() {
        let r = RegionInfo {
            name: "E1".into(),
            area: 100.0,
            entities: vec![1],
            outline: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            holes: Vec::new(),
        };
        let strokes = cross_hatch(&r, 2.0);
        let dir = |s: &Vec<[f64; 2]>| {
            let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
            (dx * dy).signum()
        };
        // Contour (4 côtés), puis traits à 45° (dx·dy > 0) et à 135° (dx·dy < 0).
        let up = strokes.iter().skip(4).filter(|s| dir(s) > 0.0).count();
        let down = strokes.iter().skip(4).filter(|s| dir(s) < 0.0).count();
        assert!(up >= 5 && down >= 5, "{up} / {down}");
        for s in &strokes {
            for p in s {
                assert!((-1e-9..=10.0 + 1e-9).contains(&p[0]), "{p:?}");
                assert!((-1e-9..=10.0 + 1e-9).contains(&p[1]), "{p:?}");
            }
        }
        // Les rayures simples (survol) gardent une seule direction.
        assert!(hatch(&r, 2.0).iter().skip(4).all(|s| dir(s) > 0.0));
    }

    /// PIE4-6 : un clic sur une esquisse l'ajoute à la suite des sections du lissage ; un
    /// second clic l'en retire.
    #[test]
    fn a_click_adds_a_section_after_the_others() {
        let mut p = serde_json::json!({"sections": ["A"]});
        toggle_section(&mut p, "B");
        assert_eq!(sections(&p), ["A", "B"]);
        toggle_section(&mut p, "A");
        assert_eq!(sections(&p), ["B"]);
    }
}
