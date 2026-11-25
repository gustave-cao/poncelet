//! `design.casting.check` (« Vérifier avant la fonte », doc 23 A-01),
//! `design.gem.place` (« Poser dans le métal », A-03) and `design.jewel.summary`
//! (récapitulatif du bijou et fiche du sertisseur, A-05).

use super::casting::{self, PRESETS, Thresholds, gem_info, is_stone_body};
use super::gem::GemSpec;
use super::inspect::Bvh;
use super::setting::{GemInfo, State, Style};
use super::{GEM_KIND, RING_KIND, SETTING_KIND};
use crate::body::bodies;
use crate::ops::{expr_value, fail};
use gustave_api::{OpError, Registry, Risk, Session, TypedOp};
use gustave_document::{Fault, ObjectState, Value};
use kernel_api::gustave_math::{Point3, Transform3, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

fn casting_fault(key: &str, message: impl Into<String>) -> OpError {
    OpError::Failed(Fault::new(crate::codes::JEWEL_INVALID, message).with("key", key))
}

/// « Poser dans le métal » impossible, avec sa raison (doc 24, F-17).
fn place_fault(reason: &str, target: Option<&str>, message: impl Into<String>) -> OpError {
    let mut f = Fault::new(crate::codes::PLACE_INVALID, message).with("reason", reason);
    if let Some(t) = target {
        f = f.with("target", t);
    }
    OpError::Failed(f)
}

#[derive(Deserialize, JsonSchema)]
struct CheckParams {
    /// One metal body (default: every body).
    #[serde(default)]
    body: Option<String>,
    /// `standard` (default: walls 0.8, details 0.5, openings 0.4 mm), `fine` (0.6 /
    /// 0.4 / 0.3) or `robust` (1.0 / 0.8 / 0.5).
    #[serde(default)]
    preset: Option<String>,
    /// Smallest structural wall (mm), instead of the preset's.
    #[serde(default, deserialize_with = "super::ops::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    wall_min: Option<f64>,
    /// Smallest detail (prong, wire, bead; mm).
    #[serde(default, deserialize_with = "super::ops::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    detail_min: Option<f64>,
    /// Smallest opening (mm).
    #[serde(default, deserialize_with = "super::ops::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    opening_min: Option<f64>,
    /// Smallest distance from a culet to the finger (mm, default 0.5).
    #[serde(default, deserialize_with = "super::ops::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    finger_gap_min: Option<f64>,
    /// Smallest gap between two stones (mm, default 0.15).
    #[serde(default, deserialize_with = "super::ops::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    stone_gap_min: Option<f64>,
    /// State of the settings checked: `open` (default, as cast) or `set`.
    #[serde(default)]
    state: Option<String>,
}

fn thresholds(p: &CheckParams) -> Result<Thresholds, OpError> {
    let id = p.preset.as_deref().unwrap_or("standard");
    let mut t = casting::preset(id).ok_or_else(|| {
        casting_fault(
            "preset",
            format!("unknown preset `{id}` ({})", PRESETS.join(", ")),
        )
    })?;
    for (v, dst) in [
        (p.wall_min, &mut t.wall_min),
        (p.detail_min, &mut t.detail_min),
        (p.opening_min, &mut t.opening_min),
        (p.finger_gap_min, &mut t.finger_gap_min),
        (p.stone_gap_min, &mut t.stone_gap_min),
    ] {
        if let Some(v) = v {
            if !(v.is_finite() && (0.0..=5.0).contains(&v)) {
                return Err(OpError::Failed(
                    Fault::new(
                        crate::codes::JEWEL_INVALID,
                        "a threshold is between 0 and 5 mm",
                    )
                    .with("key", "threshold")
                    .with("min", 0.0)
                    .with("max", 5.0),
                ));
            }
            *dst = v;
        }
    }
    Ok(t)
}

#[derive(Deserialize, JsonSchema)]
pub(super) struct PlaceParams {
    /// The stone to place (a design.gem feature).
    pub(super) gem: String,
    /// Body whose surface the stone is placed against (default: the body its setting
    /// cuts or joins, else the only ring of the part).
    #[serde(default)]
    pub(super) target: Option<String>,
    /// `flush`: table level with the metal surface (bead, flush and seat settings);
    /// `head`: a prong or bezel head on a ring, its culet just above the band; `auto`
    /// (default): from the setting of the stone.
    #[serde(default)]
    pub(super) how: Option<String>,
    /// `flush`: how far the table goes below the surface (mm, default 0; negative:
    /// above). `head`: gap between the culet and the band (mm, default 0.1).
    #[serde(default, deserialize_with = "super::ops::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    pub(super) depth: Option<f64>,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct PlaceResult {
    /// Stone moved.
    gem: String,
    /// Body used.
    target: String,
    /// `flush` or `head`.
    how: String,
    /// New `plane_offset` of the stone (mm).
    pub(super) plane_offset: f64,
    /// Displacement along the stone axis (mm; positive: up).
    pub(super) moved_mm: f64,
    /// Distance from the culet to the finger after the move (mm), when on a ring.
    culet_to_finger_mm: Option<f64>,
}

#[derive(Deserialize, JsonSchema)]
struct SummaryParams {
    /// Price of the metal per gram, applied to every alloy without its own price.
    #[serde(default, deserialize_with = "super::ops::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    price_per_gram: Option<f64>,
    /// Price per gram by alloy (`{"gold-18k-yellow": 62.0}`).
    #[serde(default)]
    prices: Option<BTreeMap<String, f64>>,
    /// Write the summary and the setter's sheet: `.pdf` or `.svg` (A4).
    #[serde(default)]
    path: Option<String>,
    /// Language of the sheet: `fr` (default) or `en`.
    #[serde(default)]
    lang: Option<String>,
}

/// Metal of one alloy in the piece.
#[derive(Serialize, JsonSchema, Debug, Clone)]
struct MetalLine {
    /// Material identifier.
    material: String,
    /// Material name (English).
    name: String,
    /// Density (g/cm³).
    density_g_cm3: f64,
    /// Bodies of this alloy.
    bodies: Vec<String>,
    /// Volume to cast: settings open, as they come out of the casting (mm³).
    volume_cast_mm3: f64,
    /// Volume of the finished piece: settings set (mm³).
    volume_finished_mm3: f64,
    /// Weight to cast (g): what the caster bills, before the sprue.
    mass_cast_g: f64,
    /// Estimated weight of the finished piece (g).
    mass_finished_g: f64,
    /// Weight of the wax model (g; wax at 0.97 g/cm³).
    wax_g: f64,
    /// Weight of a printed castable resin model (g; 1.18 g/cm³).
    resin_g: f64,
    /// Price per gram used.
    price_per_gram: Option<f64>,
    /// Price of the metal to cast.
    price: Option<f64>,
}

/// Stones of one kind in the piece.
#[derive(Serialize, JsonSchema, Debug, Clone)]
struct StoneLine {
    /// Cut identifier.
    cut: String,
    /// Cut name (French).
    cut_name_fr: String,
    /// Cut name (English).
    cut_name_en: String,
    /// Stone material.
    material: String,
    /// Length, width, depth (mm).
    length_mm: f64,
    /// See `length_mm`.
    width_mm: f64,
    /// See `length_mm`.
    depth_mm: f64,
    /// Number of stones.
    quantity: usize,
    /// Weight of one stone (ct, 3D model).
    carats_each: f64,
    /// Weight of all of them (ct).
    carats_total: f64,
    /// Feature names.
    names: Vec<String>,
}

/// A setting for the setter.
#[derive(Serialize, JsonSchema, Debug, Clone)]
struct SettingLine {
    /// Feature name.
    name: String,
    /// Style identifier.
    style: String,
    /// Stone set.
    gem: String,
    /// State in the part (`set` or `open`).
    state: String,
    /// Seat of the open state, % of the stone.
    seat_pct: f64,
    /// Prongs (prong head).
    prongs: u32,
    /// Prong diameter (mm).
    prong_diameter: f64,
    /// Alerts of the setting (kinds).
    alerts: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct SummaryResult {
    /// Metal by alloy.
    metals: Vec<MetalLine>,
    /// Stones, grouped by cut, size and material.
    stones: Vec<StoneLine>,
    /// Settings.
    settings: Vec<SettingLine>,
    /// Total weight to cast (g).
    mass_cast_g: f64,
    /// Total estimated finished weight (g).
    mass_finished_g: f64,
    /// Total weight of the stones (ct).
    carats: f64,
    /// Number of stones.
    stone_count: usize,
    /// Price of the metal to cast, when prices are given.
    price: Option<f64>,
    /// File written.
    path: Option<String>,
    /// Notes: `earring_heavy` (an earring of more than 4 g, finished), `earring_very_heavy`
    /// (8 g or more), with `body` and `mass_g` (doc 23, A-15).
    notes: Vec<SummaryNote>,
    /// French guarantee of each precious alloy (doc 23, A-23): legal title, hallmark of
    /// guarantee required or not (3 g gold and platinum, 30 g silver), a reminder with no
    /// legal value; the maker's mark is always required to sell.
    legal: Vec<super::legal::LegalLine>,
}

/// A note of the summary.
#[derive(Serialize, JsonSchema, Debug, Clone)]
struct SummaryNote {
    /// Kind of note.
    kind: String,
    /// Body concerned.
    body: String,
    /// Its finished weight (g).
    mass_g: f64,
}

/// Volume of each metal body (bodies that are not stones) in the current document.
pub(crate) fn metal_volumes(s: &mut Session) -> Vec<(String, String, f64, f64)> {
    crate::ops::recompute(s);
    let mut out = Vec::new();
    for b in bodies(&s.doc) {
        if is_stone_body(s, &b) {
            continue;
        }
        let Some(tip) = b.tip_id() else { continue };
        if s.doc.state(tip) != ObjectState::Ok {
            continue;
        }
        let Ok(sh) = crate::ops::shape(s, tip) else {
            continue;
        };
        let outs = s.doc.outputs(tip);
        let material = match outs.and_then(|o| o.get("material")) {
            Some(Value::Text(t)) => t.clone(),
            _ => crate::DEFAULT_MATERIAL.to_string(),
        };
        let density = match outs.and_then(|o| o.get("density")) {
            Some(Value::Real(d)) => crate::base_to_g_cm3(*d),
            Some(Value::Quantity(q)) => crate::base_to_g_cm3(q.base_value()),
            _ => crate::material(&material).map_or(7.85, |m| m.density_g_cm3),
        };
        out.push((b.name.clone(), material, density, sh.solid.mesh().volume()));
    }
    out
}

fn volumes_in(s: &mut Session, state: State) -> Vec<(String, String, f64, f64)> {
    let mut copy = super::with_setting_state(&s.doc, state);
    // Les tiges de coulée ne font pas partie du bijou (doc 24, F-13).
    let sprues: Vec<gustave_document::ObjectId> = copy
        .objects()
        .filter(|o| o.kind == super::FINDING_KIND)
        .filter(|o| matches!(o.props.get("type"), Some(Value::Text(t)) if t == "sprue"))
        .map(|o| o.id)
        .collect();
    if !sprues.is_empty() {
        let _ = copy.transact("Summary".to_string(), "summary".to_string(), |t| {
            for id in &sprues {
                t.set_suppressed(*id, true)?;
            }
            Ok::<(), gustave_document::DocError>(())
        });
    }
    let original = std::mem::replace(&mut s.doc, copy);
    let v = metal_volumes(s);
    s.doc = original;
    v
}

fn summary(s: &mut Session, p: &SummaryParams) -> Result<SummaryResult, OpError> {
    let cast = volumes_in(s, State::Open);
    let fin = volumes_in(s, State::Set);
    crate::ops::recompute(s);
    let mut metals: BTreeMap<String, MetalLine> = BTreeMap::new();
    for (body, material, density, v) in &cast {
        let name = crate::material(material).map_or_else(|| material.clone(), |m| m.name.into());
        let e = metals.entry(material.clone()).or_insert_with(|| MetalLine {
            material: material.clone(),
            name,
            density_g_cm3: *density,
            bodies: Vec::new(),
            volume_cast_mm3: 0.0,
            volume_finished_mm3: 0.0,
            mass_cast_g: 0.0,
            mass_finished_g: 0.0,
            wax_g: 0.0,
            resin_g: 0.0,
            price_per_gram: None,
            price: None,
        });
        e.bodies.push(body.clone());
        e.volume_cast_mm3 += v;
        let vf = fin
            .iter()
            .find(|(b, ..)| b == body)
            .map_or(*v, |(_, _, _, vf)| *vf);
        e.volume_finished_mm3 += vf;
    }
    for m in metals.values_mut() {
        m.mass_cast_g = m.volume_cast_mm3 * 1e-3 * m.density_g_cm3;
        m.mass_finished_g = m.volume_finished_mm3 * 1e-3 * m.density_g_cm3;
        m.wax_g = m.volume_cast_mm3 * 1e-3 * WAX_G_CM3;
        m.resin_g = m.volume_cast_mm3 * 1e-3 * RESIN_G_CM3;
        let price = p
            .prices
            .as_ref()
            .and_then(|map| map.get(&m.material).copied())
            .or(p.price_per_gram);
        if let Some(pg) = price {
            if !(pg.is_finite() && pg >= 0.0) {
                return Err(OpError::Failed(
                    Fault::new(crate::codes::JEWEL_INVALID, "a price is positive")
                        .with("key", "price_per_gram")
                        .with("min", 0.0),
                ));
            }
            m.price_per_gram = Some(pg);
            m.price = Some(pg * m.mass_cast_g);
        }
    }
    // Pierres, regroupées par taille, dimensions et matière.
    let mut stones: Vec<StoneLine> = Vec::new();
    let gems: Vec<gustave_document::Object> = s
        .doc
        .objects()
        .filter(|o| o.kind == GEM_KIND && s.doc.state(o.id) == ObjectState::Ok)
        .cloned()
        .collect();
    for g in &gems {
        let outs = s.doc.outputs(g.id);
        let spec: Option<GemSpec> = match outs.and_then(|o| o.get("spec")) {
            Some(Value::Json(j)) => serde_json::from_value(j.clone()).ok(),
            _ => None,
        };
        let Some(spec) = spec else { continue };
        let info = gem_info(s, &g.name);
        let carats = match outs.and_then(|o| o.get("carats")) {
            Some(Value::Real(c)) => *c,
            _ => 0.0,
        };
        let material = info
            .as_ref()
            .map_or_else(|| "diamond".to_string(), |i| i.material.clone());
        let depth = info.as_ref().map_or(0.0, |i| i.dims.depth_mm);
        let r2 = |x: f64| (x * 100.0).round() / 100.0;
        let (l, w, d) = (r2(spec.length), r2(spec.width), r2(depth));
        match stones.iter_mut().find(|st| {
            st.cut == spec.cut.id()
                && st.material == material
                && st.length_mm == l
                && st.width_mm == w
                && st.depth_mm == d
        }) {
            Some(st) => {
                st.quantity += 1;
                st.carats_total += carats;
                st.names.push(g.name.clone());
            }
            None => stones.push(StoneLine {
                cut: spec.cut.id().into(),
                cut_name_fr: spec.cut.info().name_fr.into(),
                cut_name_en: spec.cut.info().name_en.into(),
                material,
                length_mm: l,
                width_mm: w,
                depth_mm: d,
                quantity: 1,
                carats_each: carats,
                carats_total: carats,
                names: vec![g.name.clone()],
            }),
        }
    }
    let settings: Vec<SettingLine> = s
        .doc
        .objects()
        .filter(|o| o.kind == SETTING_KIND && s.doc.state(o.id) == ObjectState::Ok)
        .map(|o| {
            let outs = s.doc.outputs(o.id);
            let resolved: Option<super::setting::Resolved> =
                match outs.and_then(|out| out.get("setting")) {
                    Some(Value::Json(j)) => serde_json::from_value(j.clone()).ok(),
                    _ => None,
                };
            let alerts: Vec<super::setting::Alert> = match outs.and_then(|out| out.get("alerts")) {
                Some(Value::Json(j)) => serde_json::from_value(j.clone()).unwrap_or_default(),
                _ => Vec::new(),
            };
            let gem = match o.props.get("gem") {
                Some(Value::Ref(id)) => s.doc.get(*id).map(|g| g.name.clone()),
                _ => None,
            }
            .unwrap_or_default();
            let style = resolved.as_ref().map_or(Style::Prong, |r| r.style);
            // Siège de l'état ouvert, tel que la fonte le livre.
            let open_seat = o
                .props
                .get("seat_pct")
                .and_then(|v| match v {
                    Value::Real(x) => Some(*x),
                    Value::Int(i) => Some(*i as f64),
                    _ => None,
                })
                .unwrap_or_else(|| {
                    gem_info(s, &gem).map_or(98.0, |g| super::setting::default_seat_pct(style, &g))
                });
            SettingLine {
                name: o.name.clone(),
                style: style.id().into(),
                gem,
                state: resolved.as_ref().map_or("set", |r| r.state.id()).into(),
                seat_pct: open_seat,
                prongs: resolved.as_ref().map_or(0, |r| r.prongs),
                prong_diameter: resolved.as_ref().map_or(0.0, |r| r.prong_diameter),
                alerts: alerts.into_iter().map(|a| a.kind).collect(),
            }
        })
        .collect();
    let metals: Vec<MetalLine> = metals.into_values().collect();
    let price = metals
        .iter()
        .try_fold(0.0, |acc, m| m.price.map(|p| acc + p));
    let mut out = SummaryResult {
        mass_cast_g: metals.iter().map(|m| m.mass_cast_g).sum(),
        mass_finished_g: metals.iter().map(|m| m.mass_finished_g).sum(),
        carats: stones.iter().map(|s| s.carats_total).sum(),
        stone_count: stones.iter().map(|s| s.quantity).sum(),
        price: if metals.is_empty() { None } else { price },
        metals,
        stones,
        settings,
        path: None,
        notes: earring_notes(s, &fin),
        legal: Vec::new(),
    };
    out.legal = out
        .metals
        .iter()
        .filter_map(|m| super::legal::legal_line(&m.material, m.mass_finished_g))
        .collect();
    if let Some(path) = &p.path {
        let fr = !matches!(p.lang.as_deref().map(str::trim), Some("en" | "EN" | "En"));
        let sheet = summary_sheet(&s.doc.meta.title, &out, fr);
        let ext = std::path::Path::new(path)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let bytes = match ext.as_str() {
            "pdf" => super::compare::to_pdf(&sheet),
            "svg" => super::compare::to_svg(&sheet).into_bytes(),
            _ => return Err(fail(format!("`{path}`: write a .pdf or a .svg file"))),
        };
        if !s.dry_run {
            std::fs::write(path, &bytes).map_err(|e| fail(format!("{path}: {e}")))?;
        }
        out.path = Some(path.clone());
    }
    Ok(out)
}

/// Earrings of the part (bodies holding a post pad) heavier than is comfortable.
fn earring_notes(s: &Session, fin: &[(String, String, f64, f64)]) -> Vec<SummaryNote> {
    use super::finding::{EARRING_COMFORT_G, EARRING_HEAVY_G, FINDING_KIND};
    let mut out = Vec::new();
    let posts: Vec<String> = s
        .doc
        .objects()
        .filter(|o| o.kind == FINDING_KIND)
        .filter(|o| matches!(o.props.get("type"), Some(Value::Text(t)) if t == "post"))
        .filter_map(|o| crate::find_body(&s.doc, &o.name).ok().map(|b| b.name))
        .collect();
    for (body, _, density, v) in fin {
        if !posts.contains(body) {
            continue;
        }
        let g = v * density / 1000.0;
        let kind = if g >= EARRING_HEAVY_G {
            "earring_very_heavy"
        } else if g > EARRING_COMFORT_G {
            "earring_heavy"
        } else {
            continue;
        };
        out.push(SummaryNote {
            kind: kind.into(),
            body: body.clone(),
            mass_g: g,
        });
    }
    out
}

/// Density of modelling wax (g/cm³): the metal / wax ratios of the trade (silver 10.5,
/// 18 kt gold 16, platinum 22) give 0.95 to 1.0.
pub const WAX_G_CM3: f64 = 0.97;
/// Density of a cured castable resin (g/cm³, 1.17 to 1.18).
pub const RESIN_G_CM3: f64 = 1.18;

fn n(x: f64, digits: usize, fr: bool) -> String {
    let t = format!("{x:.digits$}");
    if fr { t.replace('.', ",") } else { t }
}

fn style_name(id: &str, fr: bool) -> String {
    Style::parse(id).map_or_else(
        || id.to_string(),
        |s| if fr { s.name_fr() } else { s.name_en() }.to_string(),
    )
}

/// Words of the stone material in the language of the sheet.
fn stone_name(id: &str, fr: bool) -> String {
    if fr {
        super::stones::name_fr(id).to_string()
    } else {
        super::stones::stone(id).map_or_else(|| id.to_string(), |s| s.name.to_string())
    }
}

/// The A4 summary: metal, wax, stones, settings, and what the setter needs to know.
fn summary_sheet(title: &str, r: &SummaryResult, fr: bool) -> super::compare::Sheet {
    let mut sh = super::compare::Sheet::new();
    let t = |f: &str, e: &str| if fr { f.to_string() } else { e.to_string() };
    let mut y = 20.0;
    let x = 15.0;
    sh.text(
        x,
        y,
        5.0,
        format!(
            "{} — {}",
            t("Récapitulatif du bijou", "Piece summary"),
            if title.is_empty() { "?" } else { title }
        ),
    );
    y += 10.0;
    sh.text(x, y, 3.5, t("Métal", "Metal"));
    y += 6.0;
    for m in &r.metals {
        let name = if fr {
            crate::material(&m.material).map_or(m.name.clone(), |_| french_metal(&m.material))
        } else {
            m.name.clone()
        };
        sh.text(
            x + 2.0,
            y,
            2.8,
            format!(
                "{name} : {} {} {} g ; {} {} g ; {} {} g",
                t("à couler", "to cast"),
                t("(sertis ouverts)", "(settings open)"),
                n(m.mass_cast_g, 2, fr),
                t("fini", "finished"),
                n(m.mass_finished_g, 2, fr),
                t("cire", "wax"),
                n(m.wax_g, 2, fr),
            ),
        );
        y += 5.0;
        let mut line = format!(
            "{} {} g · {}",
            t("résine", "resin"),
            n(m.resin_g, 2, fr),
            m.bodies.join(", ")
        );
        if let (Some(pg), Some(p)) = (m.price_per_gram, m.price) {
            line.push_str(&format!(
                " · {} {} × {} g = {}",
                t("prix", "price"),
                n(pg, 2, fr),
                n(m.mass_cast_g, 2, fr),
                n(p, 2, fr)
            ));
        }
        sh.text(x + 6.0, y, 2.5, line);
        y += 6.0;
    }
    if r.metals.is_empty() {
        sh.text(x + 2.0, y, 2.8, t("aucun corps de métal", "no metal body"));
        y += 6.0;
    }
    y += 4.0;
    sh.text(
        x,
        y,
        3.5,
        format!(
            "{} ({} ; {} ct)",
            t("Pierres", "Stones"),
            r.stone_count,
            n(r.carats, 3, fr)
        ),
    );
    y += 6.0;
    for st in &r.stones {
        let size = if (st.length_mm - st.width_mm).abs() < 1e-9 {
            format!("{} mm", n(st.length_mm, 2, fr))
        } else {
            format!("{} × {} mm", n(st.length_mm, 2, fr), n(st.width_mm, 2, fr))
        };
        sh.text(
            x + 2.0,
            y,
            2.8,
            format!(
                "{} × {} {size}, {} {} mm, {} : {} ct {} ({} ct)",
                st.quantity,
                if fr { &st.cut_name_fr } else { &st.cut_name_en },
                t("profondeur", "depth"),
                n(st.depth_mm, 2, fr),
                stone_name(&st.material, fr),
                n(st.carats_each, 3, fr),
                t("chacune", "each"),
                n(st.carats_total, 3, fr),
            ),
        );
        y += 5.0;
        if y > 200.0 {
            break;
        }
    }
    y += 5.0;
    sh.text(x, y, 3.5, t("Pour le sertisseur", "For the setter"));
    y += 6.0;
    for se in &r.settings {
        let mut line = format!("{} : {} {}", se.name, style_name(&se.style, fr), se.gem);
        if se.prongs > 0 {
            line.push_str(&format!(
                " ; {} {} {} mm",
                se.prongs,
                t("griffes de", "prongs of"),
                n(se.prong_diameter, 2, fr)
            ));
        }
        line.push_str(&format!(
            " ; {} {} %",
            t("siège coulé à", "seat cast at"),
            n(se.seat_pct, 0, fr)
        ));
        sh.text(x + 2.0, y, 2.8, line);
        y += 5.0;
        if y > 270.0 {
            break;
        }
    }
    // Doc 23, A-23 : titres légaux et poinçons (France), simple rappel.
    if !r.legal.is_empty() && y < 250.0 {
        y += 3.0;
        sh.text(
            x,
            y,
            3.5,
            t(
                "Titre et poinçons (France)",
                "Fineness and hallmarks (France)",
            ),
        );
        y += 6.0;
        for l in &r.legal {
            let what = match l.hallmark.as_str() {
                "required" => t(
                    "poinçon de garantie exigé (bureau de garantie)",
                    "hallmark of guarantee required (assay office)",
                ),
                "exempt" => format!(
                    "{} {} g",
                    t(
                        "dispensé du poinçon de garantie : moins de",
                        "no hallmark of guarantee: under"
                    ),
                    n(l.threshold_g.unwrap_or(0.0), 0, fr)
                ),
                "not_legal" => t(
                    "ce titre n'est pas un titre légal en France",
                    "this fineness is not a legal title in France",
                ),
                _ => t(
                    "le palladium n'est pas couvert par la garantie française",
                    "palladium is not covered by the French guarantee",
                ),
            };
            sh.text(
                x + 2.0,
                y,
                2.8,
                format!("{} ‰, {} g : {what}", l.fineness, n(l.mass_g, 2, fr)),
            );
            y += 5.0;
        }
        sh.text(
            x + 2.0,
            y,
            2.5,
            t(
                "Pour vendre : poinçon du fabricant toujours exigé (Code de commerce, L.832-2, L.833-2, L.833-7).",
                "To sell: the maker's mark is always required (French Code de commerce, L.832-2, L.833-2, L.833-7).",
            ),
        );
        y += 5.0;
    }
    y += 4.0;
    for line in [
        t(
            "Les sièges sont coulés un peu plus petits que la pierre (95 à 98 %) :",
            "Seats are cast a little smaller than the stone (95 to 98 %):",
        ),
        t(
            "ouvrez-les à la fraise à la taille de la vraie pierre.",
            "open them with a bur to the real stone.",
        ),
        t(
            "Poids à couler : sertis ouverts, sans jets ni masselotte (comptez environ 10 % de plus).",
            "Weight to cast: settings open, without sprue (allow about 10 % more).",
        ),
    ] {
        if y > 285.0 {
            break;
        }
        sh.text(x, y, 2.5, line);
        y += 4.5;
    }
    sh
}

fn french_metal(id: &str) -> String {
    let n = super::stones::name_fr(id);
    let mut c = n.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// Height of the target surface around a stone, along its axis: rays cast down at
/// eight points around the girdle (outside the seat and the beads), median of the hits
/// (stone frame z; `None`: no metal around the stone).
fn surface_around(info: &GemInfo, target: &kernel_api::Mesh, ring: f64) -> Option<f64> {
    let t = Transform3 { m: info.transform };
    let bvh = Bvh::new(target);
    let axis = t.apply_vec(Vec3::new(0.0, 0.0, -1.0));
    let axis = axis.normalized()?;
    let from = info.top + 30.0;
    let mut hits = Vec::new();
    for k in 0..16 {
        let a = std::f64::consts::TAU * k as f64 / 16.0;
        let u = [a.cos(), a.sin()];
        let reach = info
            .outline
            .iter()
            .map(|p| p[0] * u[0] + p[1] * u[1])
            .fold(0.0, f64::max);
        let r = reach + ring;
        let o = t.apply_point(Point3::new(u[0] * r, u[1] * r, from));
        if let Some(h) = bvh.first_hit(o, axis, 80.0) {
            hits.push(from - h);
        }
    }
    if hits.is_empty() {
        return None;
    }
    hits.sort_by(f64::total_cmp);
    Some(hits[hits.len() / 2])
}

pub(super) fn place(s: &mut Session, p: &PlaceParams) -> Result<PlaceResult, OpError> {
    crate::ops::recompute(s);
    let gem = s.doc.resolve(&p.gem)?.clone();
    if gem.kind != GEM_KIND {
        return Err(fail(format!("`{}` is a {}, not a stone", p.gem, gem.kind)));
    }
    if matches!(gem.props.get("flip"), Some(Value::Bool(true))) {
        return Err(place_fault(
            "flipped",
            None,
            "the stone is turned table down (`flip`): turn it back first",
        ));
    }
    let info = gem_info(s, &gem.name).ok_or_else(|| {
        fail(format!(
            "stone `{}` has no geometry (is it in error?)",
            p.gem
        ))
    })?;
    // Serti de la pierre et corps visé.
    let setting = s
        .doc
        .objects()
        .find(|o| o.kind == SETTING_KIND && o.props.get("gem") == Some(&Value::Ref(gem.id)))
        .cloned();
    let style = setting.as_ref().and_then(|o| match o.props.get("style") {
        Some(Value::Text(t)) => Style::parse(t),
        _ => None,
    });
    let how = match p.how.as_deref().unwrap_or("auto") {
        "auto" => match style {
            Some(st) if !st.on_target() => "head",
            Some(_) => "flush",
            None => "flush",
        },
        "flush" | "table" | "affleurante" => "flush",
        "head" | "chaton" => "head",
        other => {
            return Err(place_fault(
                "how",
                None,
                format!("unknown placement `{other}` (flush, head, auto)"),
            ));
        }
    };
    let target_name = match &p.target {
        Some(t) => t.clone(),
        None => {
            let from_setting = setting.as_ref().and_then(|o| match o.props.get("target") {
                Some(Value::Ref(id)) => s.doc.get(*id).map(|t| t.name.clone()),
                _ => None,
            });
            let ring = || {
                let rings: Vec<String> = s
                    .doc
                    .objects()
                    .filter(|o| o.kind == RING_KIND)
                    .map(|o| o.name.clone())
                    .collect();
                (rings.len() == 1).then(|| rings[0].clone())
            };
            from_setting.or_else(ring).ok_or_else(|| {
                place_fault(
                    "no_target",
                    None,
                    "give the body to place the stone in (`target`): the stone has no setting \
                     in a body and the part has no single ring",
                )
            })?
        }
    };
    let body = crate::find_body(&s.doc, &target_name).map_err(fail)?;
    // Corps visé sans le serti de cette pierre : la version d'avant le serti s'il le
    // creuse (le trou fausserait la mesure), sinon la pointe du corps.
    let before_setting = setting.as_ref().and_then(|o| {
        let pos = body.features.iter().position(|f| f == &o.name)?;
        pos.checked_sub(1).map(|i| body.features[i].clone())
    });
    let feature = before_setting.unwrap_or(body.tip.clone());
    let fid = s
        .doc
        .by_name(&feature)
        .map(|o| o.id)
        .ok_or_else(|| fail(format!("no feature `{feature}`")))?;
    let mesh = crate::ops::shape(s, fid)?.solid.mesh().clone();
    let old = match s.doc.outputs(gem.id).and_then(|o| o.get("plane_offset")) {
        Some(Value::Real(x)) => *x,
        _ => 0.0,
    };
    let depth = p.depth;
    let delta = match how {
        "flush" => {
            let z = surface_around(&info, &mesh, 0.6).ok_or_else(|| {
                place_fault(
                    "no_surface",
                    Some(&target_name),
                    format!("no surface of `{target_name}` around the stone: is it on the body?"),
                )
            })?;
            // Table à `depth` sous la surface.
            z - depth.unwrap_or(0.0) - info.top
        }
        _ => {
            // Chaton sur une bague : la colette juste au-dessus du métal, sous la pierre.
            let t = Transform3 { m: info.transform };
            let bvh = Bvh::new(&mesh);
            let axis = t
                .apply_vec(Vec3::new(0.0, 0.0, -1.0))
                .normalized()
                .ok_or_else(|| fail("bad stone frame"))?;
            let from = info.top + 30.0;
            // Un peu à côté de l'axe : pas pile sur une arête du maillage.
            let o = t.apply_point(Point3::new(1.3e-4, 0.7e-4, from));
            let hit = bvh.first_hit(o, axis, 80.0).ok_or_else(|| {
                place_fault(
                    "no_surface",
                    Some(&target_name),
                    format!("no surface of `{target_name}` under the stone"),
                )
            })?;
            let surface = from - hit;
            surface + depth.unwrap_or(0.1) - info.bottom
        }
    };
    let new = ((old + delta) * 1000.0).round() / 1000.0;
    let origin = s.origin.clone();
    let id = gem.id;
    let value = expr_value(&json!(new), "plane_offset", "mm")?;
    s.doc.transact(
        format!("Place {} in {target_name}", gem.name),
        origin,
        |t| {
            t.set(id, "plane_offset", Some(value))?;
            Ok::<(), gustave_document::DocError>(())
        },
    )?;
    crate::ops::recompute(s);
    let culet = gem_info(s, &gem.name).map(|i| casting::culet_point(&i));
    let finger = culet.and_then(|c| {
        s.doc
            .objects()
            .filter(|o| o.kind == RING_KIND)
            .filter_map(|r| match s.doc.outputs(r.id)?.get("inside_diameter")? {
                Value::Real(d) => Some(c.x.hypot(c.z) - d / 2.0),
                _ => None,
            })
            .reduce(f64::min)
    });
    Ok(PlaceResult {
        gem: gem.name.clone(),
        target: target_name,
        how: how.into(),
        plane_offset: new,
        moved_mm: new - old,
        culet_to_finger_mm: finger,
    })
}

/// Registers the casting operations.
pub(crate) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.casting.check",
        "Check the piece before casting",
        "Checks what a caster will receive, on a copy of the part with every setting in \
         `state` (`open`, as cast, by default; the part does not change). Errors (the file \
         or the piece would be wrong, or a stone could not be set): a body that is not a \
         closed solid, a separate shell (floating bead), several metal bodies in the file \
         (a head left as a separate body, touching the band or floating: join it, or \
         check each `body` alone), metal thinner than the detail minimum (a wall or prong \
         thin all through, even beside a stone), a plate or flat band under the wall \
         minimum, a shank under the wall minimum, a culet closer to the finger than \
         `finger_gap_min` or coming out of the back of its body, a stone without a \
         setting or inside the metal once set, overlapping stones, a prong or wall under \
         the casting minimum, a stone not held, a floating or missing bead, a feature that \
         cannot be built. Warnings: tapered seat edges and webs between stones (grouped), \
         other setting alerts, stones closer than `stone_gap_min`, a shank under 1.2 mm, a \
         light hole under `opening_min`, a modelled sprue. Each issue has a stable \
         `kind`, its values and, for a place, its position `at`. Thresholds come from a \
         `preset` (`standard`: walls 0.8, details 0.5, light holes 0.4 mm; `fine`; \
         `robust`), each can be given. `ok` is false when there is an error; the casting \
         export refuses the file then.",
        Risk::Read,
        vec![
            ("Whole piece, as cast", json!({})),
            (
                "One body, fine casting",
                json!({"body": "Ring1", "preset": "fine"}),
            ),
            (
                "Thicker details for a cheap casting",
                json!({"detail_min": 0.8}),
            ),
        ],
        |s, p: CheckParams| {
            let t = thresholds(&p)?;
            let state = match p.state.as_deref() {
                None => None,
                Some(x) => Some(super::setting_state_of(x)?),
            };
            Ok(casting::casting_check(s, p.body.as_deref(), state, t))
        },
    ));

    r.register(TypedOp::new(
        "design.gem.place",
        "Place a stone in the metal",
        "Moves a design.gem stone along its axis (its `plane_offset`) against a body: \
         `flush` puts the table level with the metal surface around the stone (bead, \
         flush and seat settings; `depth` sinks it further), `head` puts the culet just \
         above the band of a ring (`depth`: gap, default 0.1 mm) so that a prong or bezel \
         head joined to the ring is anchored in it and clear of the finger. `auto` \
         (default) chooses from the setting of the stone. The target is the body the \
         setting cuts or joins, else the only ring of the part. One undo step.",
        Risk::Write,
        vec![
            (
                "Table flush with the plate",
                json!({"gem": "Gem1", "target": "Plate"}),
            ),
            (
                "Sunk 0.1 mm under the surface",
                json!({"gem": "Gem1", "how": "flush", "depth": 0.1}),
            ),
            ("Head on the ring", json!({"gem": "Gem1", "how": "head"})),
        ],
        |s, p: PlaceParams| place(s, &p),
    ));

    r.register(TypedOp::new(
        "design.jewel.summary",
        "Summary of the piece: metal, wax, stones, setter's sheet",
        "Sums up the piece: for each alloy, the weight to cast (settings open, as the \
         caster bills it, without the sprue) and the estimated finished weight (settings \
         set), the weight of the wax model (0.97 g/cm³) and of a printed castable resin \
         model (1.18 g/cm³), and its price from `price_per_gram` or `prices` by alloy; \
         the stones grouped by cut, size and material (quantity, carats each and in all); \
         the settings (style, prongs, seat cast at 95 to 98 % of the stone). With `path` \
         (`.pdf` or `.svg`), writes it on an A4 sheet that is also the setter's brief. \
         `legal` recalls the French guarantee of each precious alloy: legal title (gold \
         999/916/750/585/375, silver 999/925/800, platinum 999/950/900/850), hallmark of \
         guarantee required from 3 g (gold, platinum) or 30 g (silver), the maker's mark \
         always required to sell (a reminder, not legal advice). \
         Nothing in the part changes; nothing is written during a dry run.",
        Risk::Read,
        vec![
            ("Summary", json!({})),
            (
                "With the price of gold and a PDF sheet",
                json!({"price_per_gram": 62.5, "path": "bague-recapitulatif.pdf"}),
            ),
        ],
        |s, p: SummaryParams| summary(s, &p),
    ));
}
