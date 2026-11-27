//! `design.gem.row`: rows of stones around a ring, along a line, in a grid or around a
//! centre stone (doc 23, A-08 and A-16). One `design.gem` and one `design.setting` per
//! place, created in one undo step.
//!
//! Conception (français) : la disposition vient de [`crate::jewelry::row`] ; chaque pierre
//! est une pierre ordinaire (elle se modifie, se pèse et passe au récapitulatif comme les
//! autres). Autour d'une bague, la pierre est posée sur le dessus (`plane_offset`) puis
//! tournée autour du doigt (`orbit`). Dans un halo, elle reprend le placement de la
//! pierre centrale et s'en écarte dans son repère (`offset_x`, `offset_y`, `offset_z`,
//! `spin`) : elle suit la pierre centrale quand celle-ci bouge.

use super::{GemParams, SettingOpParams, StoneArgs, create_gem, create_setting};
use crate::jewelry::casting::gem_info;
use crate::jewelry::gem::GemSpec;
use crate::jewelry::ops_casting::{PlaceParams, place};
use crate::jewelry::row::{self, GAP_DEFAULT, Layout, Place};
use crate::jewelry::setting::{GemInfo, Style};
use crate::jewelry::{GEM_KIND, RING_KIND};
use crate::ops::{expr_value, fail};
use gustave_api::{OpError, Registry, Risk, Session, TypedOp};
use gustave_document::{Fault, Value};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

fn row_fault(key: &str, message: impl Into<String>) -> OpError {
    OpError::Failed(Fault::new(crate::codes::ROW_INVALID, message).with("key", key))
}

#[derive(Deserialize, JsonSchema)]
struct RowParams {
    #[serde(flatten)]
    stone: StoneArgs,
    /// `ring` (around a design.ring: eternity band, half eternity), `line` (a rail or a
    /// line of stones on a plane), `grid` (simple pavé: `rows` lines), `halo` (around
    /// the stone `around`). Default: `halo` with `around`, else `ring` when the part has
    /// a ring, else `line`.
    #[serde(default)]
    layout: Option<String>,
    /// Ring shank of a `ring` layout (default: the only ring of the part).
    #[serde(default)]
    ring: Option<String>,
    /// Centre stone of a `halo` layout.
    #[serde(default)]
    around: Option<String>,
    /// Arc of the ring covered by the stones (degrees, default 360: full eternity;
    /// 180: half eternity), centred on the top.
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    arc: Option<f64>,
    /// Number of stones (default: as many as fit in a ring or a halo; 5 in a line).
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    count: Option<f64>,
    /// Lines of a grid (default 1).
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    rows: Option<f64>,
    /// Grid: odd lines shifted by half a pitch, closer lines (round stones).
    #[serde(default)]
    stagger: bool,
    /// Gap between the girdles of two neighbours (mm, default 0.2, at least 0.15).
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    gap: Option<f64>,
    /// Line or grid: plane (`XY` default).
    #[serde(default)]
    plane: Option<String>,
    /// Line or grid: start of the line in the plane (mm).
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    x: Option<f64>,
    /// See `x`.
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    y: Option<f64>,
    /// Line or grid: direction of the line (degrees, default 0: along X).
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    direction: Option<f64>,
    /// Line or grid without a body to set the stones in: height of the girdles above
    /// the plane (mm).
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    plane_offset: Option<f64>,
    /// Ring: rotation of each stone about its axis (degrees; 90 puts the length of a
    /// baguette across the band).
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    angle: Option<f64>,
    /// Setting of each stone: `bead` (default: beads, pavé, eternity), `seat` (plain
    /// seats), `flush`, `channel` (rails joined to the band; ring and line), `prong`, or
    /// `none` (stones only).
    #[serde(default)]
    style: Option<String>,
    /// Body the seats are cut into (default: the ring of a `ring` layout; for a halo,
    /// a halo frame is built around the centre stone).
    #[serde(default)]
    target: Option<String>,
    /// How far each table goes below the metal surface (mm, default 0: flush).
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    depth: Option<f64>,
    /// State of the settings: `set` (default) or `open`.
    #[serde(default)]
    state: Option<String>,
    /// Bead diameter (mm, bead setting).
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    bead_diameter: Option<f64>,
    /// Shape of the light holes (ajours) under the stones: `outline` (default), `round`,
    /// `square`, `cone`.
    #[serde(default)]
    hole_shape: Option<String>,
    /// Metal of joined settings (channel, prong) and of a halo frame (default: the
    /// metal of the body).
    #[serde(default)]
    metal: Option<String>,
}

/// A note about a row (worded by the interface from `kind`: code `row.note`).
#[derive(Serialize, JsonSchema, Debug, Clone)]
pub(crate) struct RowNote {
    /// `not_resizable` (full eternity), `gap_wider` (stones spread to share the full
    /// circle), `stone_too_deep`, `stone_too_wide` (stones too big for the band; doc 24,
    /// F-18), `halo_unsupported` (a halo frame joined to nothing, F-05), `domed_band`,
    /// `subcontract` (bead and channel setting is usually left to a setter).
    kind: String,
    /// Values (`gap_mm`…).
    values: std::collections::BTreeMap<String, f64>,
    /// English sentence.
    message: String,
}

fn note(kind: &str, values: &[(&str, f64)], message: impl Into<String>) -> RowNote {
    RowNote {
        kind: kind.into(),
        values: values.iter().map(|(k, v)| ((*k).into(), *v)).collect(),
        message: message.into(),
    }
}

#[derive(Serialize, JsonSchema)]
struct RowResult {
    /// Layout used.
    layout: String,
    /// Number of stones.
    count: usize,
    /// Stones created.
    stones: Vec<String>,
    /// Settings created (empty with `style: none`).
    settings: Vec<String>,
    /// Halo frame created (halo without `target`).
    frame: Option<String>,
    /// Centre spacing (mm, at the girdle).
    pitch_mm: f64,
    /// Real gap between neighbouring girdles (mm).
    gap_mm: f64,
    /// Length of the line of stones (mm): circumference at the girdles for a ring,
    /// perimeter for a halo.
    length_mm: f64,
    /// Total weight of the stones (ct, 3D model).
    carats_total: f64,
    /// Notes (not resizable, gap, setter).
    notes: Vec<RowNote>,
}

fn real(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Real(x) => Some(*x),
        Value::Int(i) => Some(*i as f64),
        Value::Quantity(q) => Some(q.base_value()),
        _ => None,
    }
}

fn output(s: &Session, name: &str, key: &str) -> Option<f64> {
    let o = s.doc.by_name(name)?;
    real(s.doc.outputs(o.id)?.get(key))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ring,
    Line,
    Grid,
    Halo,
}

fn gem_params(stone: &StoneArgs, place: &Place, extra: serde_json::Value) -> GemParams {
    let num = |v: f64| Some(json!((v * 1e6).round() / 1e6));
    let get = |k: &str| extra.get(k).cloned();
    GemParams {
        name: None,
        stone: stone.clone(),
        plane: extra
            .get("plane")
            .and_then(|v| v.as_str())
            .map(String::from),
        face: None,
        body: None,
        x: if place.x != 0.0 {
            num(place.x)
        } else {
            get("x")
        },
        y: if place.y != 0.0 {
            num(place.y)
        } else {
            get("y")
        },
        plane_offset: get("plane_offset"),
        angle: if place.angle_deg != 0.0 {
            num(place.angle_deg)
        } else {
            None
        },
        flip: false,
        orbit: if place.orbit_deg != 0.0 {
            num(place.orbit_deg)
        } else {
            None
        },
    }
}

fn set_props(s: &mut Session, name: &str, props: Vec<(&str, Value)>) -> Result<(), OpError> {
    let id = s.doc.resolve(name)?.id;
    let origin = s.origin.clone();
    s.doc
        .transact(format!("Row {name}"), origin, |t| {
            for (k, v) in props {
                t.set(id, k, Some(v))?;
            }
            Ok::<(), gustave_document::DocError>(())
        })
        .map_err(OpError::from)
}

fn row(s: &mut Session, p: RowParams) -> Result<RowResult, OpError> {
    crate::ops::recompute(s);
    let kind = match p.layout.as_deref().map(super::super::cut::normalise) {
        Some(t) => match t.as_str() {
            "ring" | "bague" | "eternity" | "eternite" | "alliance" => Kind::Ring,
            "line" | "ligne" | "rail" => Kind::Line,
            "grid" | "pave" | "grille" => Kind::Grid,
            "halo" => Kind::Halo,
            other => {
                return Err(row_fault(
                    "layout",
                    format!("unknown layout `{other}` (ring, line, grid, halo)"),
                ));
            }
        },
        None if p.around.is_some() => Kind::Halo,
        None if s.doc.objects().any(|o| o.kind == RING_KIND) => Kind::Ring,
        None => Kind::Line,
    };
    let style_text = p.style.clone().unwrap_or_else(|| "bead".into());
    let style =
        match super::super::cut::normalise(&style_text).as_str() {
            "none" | "aucun" | "sans" => None,
            _ => Some(Style::parse(&style_text).ok_or_else(|| {
                row_fault("style", format!("unknown setting style `{style_text}`"))
            })?),
        };
    if matches!(
        style,
        Some(Style::Tension | Style::Bezel | Style::HalfBezel | Style::Illusion)
    ) {
        return Err(row_fault(
            "style",
            "a row of stones takes beads, seats, flush settings, rails or prongs",
        ));
    }
    let (spec, _, _) = p.stone.spec()?;
    let gem = spec
        .build()
        .map_err(|e| row_fault("cut", e.message.to_string()))?;
    // Largeur donnée comme grand côté : la pierre est tournée d'un quart de tour.
    let swap = GemSpec::long_cut(spec.cut)
        && matches!(
            (p.stone.length.or(p.stone.diameter), p.stone.width),
            (Some(l), Some(w)) if w > l
        );
    let turn = if swap { 90.0 } else { 0.0 };
    let gap = p.gap.unwrap_or(GAP_DEFAULT);
    let depth = p.depth.unwrap_or(0.0);
    let on_target = style.is_some_and(|st| st.on_target());
    let mut notes = Vec::new();
    let mark = s.doc.begin_group();
    let outcome = (|| -> Result<RowResult, OpError> {
        let mut stones: Vec<String> = Vec::new();
        let mut frame_name = None;
        let (layout, target): (Layout, Option<String>) = match kind {
            Kind::Ring => {
                let ring = match &p.ring {
                    Some(r) => r.clone(),
                    None => {
                        let rings: Vec<String> = s
                            .doc
                            .objects()
                            .filter(|o| o.kind == RING_KIND)
                            .map(|o| o.name.clone())
                            .collect();
                        match rings.as_slice() {
                            [one] => one.clone(),
                            _ => {
                                return Err(row_fault(
                                    "ring",
                                    "give the ring shank (`ring`): the part has none or several",
                                ));
                            }
                        }
                    }
                };
                if s.doc.by_name(&ring).map(|o| o.kind.as_str()) != Some(RING_KIND) {
                    return Err(row_fault("ring", format!("`{ring}` is not a ring shank")));
                }
                let top_z = output(s, &ring, "top_z")
                    .ok_or_else(|| row_fault("ring", format!("ring `{ring}` has no geometry")))?;
                let angle = p.angle.unwrap_or(0.0) + turn;
                let half = row::half_extent(&gem.outline, -angle.to_radians());
                let h0 = if on_target {
                    top_z - depth - gem.top
                } else {
                    top_z + 0.1 - gem.bottom
                };
                let first = Place {
                    x: 0.0,
                    y: 0.0,
                    angle_deg: p.angle.unwrap_or(0.0),
                    orbit_deg: 0.0,
                };
                let c = create_gem(s, gem_params(&p.stone, &first, json!({"plane_offset": h0})))?;
                let target = p.target.clone().unwrap_or_else(|| ring.clone());
                // Table au niveau du dessus de l'anneau, sur sa ligne médiane (sur un
                // anneau bombé, la médiane des bords donnerait une pierre trop enfoncée).
                let h = h0;
                let domed = !matches!(
                    s.doc.by_name(&ring).and_then(|o| o.props.get("profile")),
                    Some(Value::Text(t)) if t == "flat"
                );
                if domed && on_target {
                    notes.push(note(
                        "domed_band",
                        &[],
                        "the band is domed: beside the stones the metal ends in thin edges; \
                         a flat band suits a row of set stones better",
                    ));
                }
                // Doc 24, F-18 : pierre trop profonde ou trop large pour l'anneau.
                if on_target {
                    let thick = output(s, &ring, "thickness").unwrap_or(f64::INFINITY);
                    let gap_finger = thick - depth - (gem.top - gem.bottom);
                    let min =
                        super::super::casting::preset("standard").map_or(0.5, |t| t.finger_gap_min);
                    if gap_finger < min {
                        notes.push(note(
                            "stone_too_deep",
                            &[
                                ("gap_mm", gap_finger),
                                ("min_mm", min),
                                ("thickness_mm", thick),
                            ],
                            format!(
                                "the culets come {gap_finger:.2} mm from the finger in a \
                                 {thick:.2} mm band (at least {min} mm): smaller stones or a \
                                 thicker band"
                            ),
                        ));
                    }
                    let band = output(s, &ring, "width").unwrap_or(f64::INFINITY);
                    let across = 2.0 * row::half_extent(&gem.outline, (90.0 - angle).to_radians());
                    let side = 0.5 * (band - across);
                    let min = super::super::setting::CAST_DETAIL_MIN;
                    if side < min {
                        notes.push(note(
                            "stone_too_wide",
                            &[("side_mm", side), ("min_mm", min), ("width_mm", band)],
                            format!(
                                "stones {across:.2} mm across leave {side:.2} mm of metal on \
                                 each side of a {band:.2} mm band (at least {min} mm)"
                            ),
                        ));
                    }
                }
                let full = p.arc.unwrap_or(360.0) > 359.999;
                let layout = row::around_ring(
                    half,
                    h + gem.girdle_bottom,
                    gap,
                    p.arc.unwrap_or(360.0),
                    p.count.map(|n| n.round().max(0.0) as usize),
                    p.angle.unwrap_or(0.0),
                )
                .map_err(|e| row_fault(e.key, e.message))?;
                if full {
                    notes.push(note(
                        "not_resizable",
                        &[],
                        "stones all around the band: a full eternity cannot be resized; \
                         make it at the exact size",
                    ));
                    if layout.gap_mm > gap + 0.02 {
                        notes.push(note(
                            "gap_wider",
                            &[("gap_mm", layout.gap_mm), ("asked_mm", gap)],
                            format!(
                                "the stones are spread evenly round the band: gap {:.2} mm \
                                 instead of {gap:.2} mm",
                                layout.gap_mm
                            ),
                        ));
                    }
                }
                let off = (h * 1000.0).round() / 1000.0;
                let o0 = layout.places[0].orbit_deg;
                let mut props = vec![(
                    "plane_offset",
                    expr_value(&json!(off), "plane_offset", "mm")?,
                )];
                if o0 != 0.0 {
                    props.push(("orbit", expr_value(&json!(o0), "orbit", "deg")?));
                }
                set_props(s, &c.name, props)?;
                stones.push(c.name);
                for pl in &layout.places[1..] {
                    let c = create_gem(s, gem_params(&p.stone, pl, json!({"plane_offset": off})))?;
                    stones.push(c.name);
                }
                (layout, Some(target))
            }
            Kind::Line | Kind::Grid => {
                let dir = p.direction.unwrap_or(0.0);
                let half = row::half_extent(&gem.outline, -turn.to_radians());
                let across = row::half_extent(&gem.outline, (90.0 - turn).to_radians());
                let rows = if kind == Kind::Grid {
                    p.rows.unwrap_or(3.0).round().max(0.0) as usize
                } else {
                    1
                };
                let layout = row::line(
                    half,
                    across,
                    gap,
                    [p.x.unwrap_or(0.0), p.y.unwrap_or(0.0)],
                    dir,
                    p.count.unwrap_or(5.0).round().max(0.0) as usize,
                    rows,
                    p.stagger,
                )
                .map_err(|e| row_fault(e.key, e.message))?;
                if on_target && p.target.is_none() {
                    return Err(row_fault(
                        "target",
                        "give the body to set the stones in (`target`), or `style: none`",
                    ));
                }
                let extra = json!({
                    "plane": p.plane.clone().unwrap_or_else(|| "XY".into()),
                    "plane_offset": p.plane_offset.unwrap_or(0.0),
                });
                for pl in &layout.places {
                    let c = create_gem(s, gem_params(&p.stone, pl, extra.clone()))?;
                    if let (true, Some(t)) = (on_target, &p.target) {
                        place(
                            s,
                            &PlaceParams {
                                gem: c.name.clone(),
                                target: Some(t.clone()),
                                how: Some("flush".into()),
                                depth: Some(depth),
                            },
                        )?;
                    }
                    stones.push(c.name);
                }
                (layout, p.target.clone())
            }
            Kind::Halo => {
                let centre_name = p
                    .around
                    .clone()
                    .ok_or_else(|| row_fault("around", "give the centre stone (`around`)"))?;
                let centre = s.doc.resolve(&centre_name)?.clone();
                if centre.kind != GEM_KIND {
                    return Err(row_fault(
                        "around",
                        format!("`{centre_name}` is not a stone"),
                    ));
                }
                let info = gem_info(s, &centre.name).ok_or_else(|| {
                    row_fault("around", format!("stone `{centre_name}` has no geometry"))
                })?;
                let small = row::half_extent(&gem.outline, 0.0)
                    .max(row::half_extent(&gem.outline, std::f64::consts::FRAC_PI_2));
                let hull = convex(&info.outline);
                let layout = row::halo(
                    &hull,
                    small,
                    gap,
                    p.count.map(|n| n.round().max(0.0) as usize),
                )
                .map_err(|e| row_fault(e.key, e.message))?;
                // Cadre du halo : une plaque autour de la pierre centrale, qui la tient
                // (serti illusion élargi), si aucun corps n'est donné.
                let target = match &p.target {
                    Some(t) => t.clone(),
                    None => {
                        // Bord du cadre au-delà des pierres du halo : le minimum de détail
                        // (0,5 mm) et le jeu ; plaque assez épaisse pour leurs culasses.
                        let rim = super::super::setting::CAST_DETAIL_MIN + 0.1;
                        let plate = (gem.top - gem.bottom + depth + 0.25)
                            .max(super::super::setting::ILLUSION_PLATE_MIN);
                        let mut sp: SettingOpParams = serde_json::from_value(json!({
                            "gem": centre.name,
                            "style": "illusion",
                            "wall": ((gap + 2.0 * small + rim) * 1000.0).round() / 1000.0,
                            "lip": (plate * 1000.0).round() / 1000.0,
                        }))
                        .map_err(fail)?;
                        sp.material = p.metal.clone();
                        sp.state = p.state.clone();
                        // Doc 24, F-05 : le cadre est une pièce à part, posée sur la
                        // pierre centrale ; rien ne le relie encore à l'anneau (le
                        // contrôle avant la fonte le signale). Le dire tout de suite.
                        if s.doc.objects().any(|o| o.kind == RING_KIND) {
                            notes.push(note(
                                "halo_unsupported",
                                &[],
                                "the halo frame is a separate piece joined to nothing: model \
                                 a head or a gallery from the frame down to the band, and \
                                 join them, before casting",
                            ));
                        }
                        let f = create_setting(s, sp)?;
                        frame_name = Some(f.name.clone());
                        f.body
                    }
                };
                // Chaque pierre du halo suit la pierre centrale (`follow`) : posée dans son
                // repère, elle bouge avec elle.
                for pl in &layout.places {
                    let zero = Place {
                        x: 0.0,
                        y: 0.0,
                        angle_deg: 0.0,
                        orbit_deg: 0.0,
                    };
                    let c = create_gem(s, gem_params(&p.stone, &zero, json!({})))?;
                    let r4 = |v: f64| (v * 1e4).round() / 1e4;
                    let props = vec![
                        ("follow", Value::Ref(centre.id)),
                        ("offset_x", expr_value(&json!(r4(pl.x)), "offset_x", "mm")?),
                        ("offset_y", expr_value(&json!(r4(pl.y)), "offset_y", "mm")?),
                        ("spin", expr_value(&json!(r4(pl.angle_deg)), "spin", "deg")?),
                    ];
                    set_props(s, &c.name, props)?;
                    crate::ops::recompute(s);
                    if on_target {
                        let r = place(
                            s,
                            &PlaceParams {
                                gem: c.name.clone(),
                                target: Some(target.clone()),
                                how: Some("flush".into()),
                                depth: Some(depth),
                            },
                        )?;
                        // La hauteur trouvée passe dans le décalage (le plan de pose est
                        // celui de la pierre centrale).
                        let id = s.doc.resolve(&c.name)?.id;
                        let dz = expr_value(&json!(r4(r.moved_mm)), "offset_z", "mm")?;
                        let origin = s.origin.clone();
                        s.doc.transact("Row".to_string(), origin, |t| {
                            t.set(id, "plane_offset", None)?;
                            t.set(id, "offset_z", Some(dz))?;
                            Ok::<(), gustave_document::DocError>(())
                        })?;
                    }
                    stones.push(c.name);
                }
                (layout, Some(target))
            }
        };
        // Un serti par pierre ; grains partagés entre voisines.
        let mut settings = Vec::new();
        crate::ops::recompute(s);
        let infos: Vec<GemInfo> = stones
            .iter()
            .map(|g| {
                gem_info(s, g)
                    .ok_or_else(|| row_fault("cut", format!("stone `{g}` has no geometry")))
            })
            .collect::<Result<_, _>>()?;
        let n = stones.len();
        let (pairs, cyclic_rows): (Vec<(usize, usize)>, Vec<RowSpan>) = match kind {
            Kind::Ring => {
                let full = p.arc.unwrap_or(360.0) > 359.999 && n > 2;
                (neighbours(0, n, full), vec![(0, n, full)])
            }
            Kind::Line => (neighbours(0, n, false), vec![(0, n, false)]),
            Kind::Grid => {
                let per = p.count.unwrap_or(5.0).round().max(0.0) as usize;
                let mut all = Vec::new();
                let mut rows = Vec::new();
                for start in (0..n).step_by(per.max(1)) {
                    let len = per.min(n - start);
                    all.extend(neighbours(start, len, false));
                    rows.push((start, len, false));
                }
                (all, rows)
            }
            Kind::Halo => (neighbours(0, n, n > 2), vec![(0, n, n > 2)]),
        };
        let rb = p.bead_diameter.unwrap_or(super::super::setting::BEAD_MAX) / 2.0;
        // Trous de lumière : la cloison entre deux trous voisins garde le minimum de détail
        // (0,5 mm) ; autour d'un anneau, les trous se rapprochent vers le doigt.
        let spacing = match kind {
            Kind::Ring => {
                let r_in = p
                    .ring
                    .as_deref()
                    .or(target.as_deref())
                    .and_then(|r| output(s, r, "inside_diameter"))
                    .map_or(layout.pitch_mm, |d| {
                        let a = if layout.places.len() > 1 {
                            (layout.places[1].orbit_deg - layout.places[0].orbit_deg)
                                .abs()
                                .to_radians()
                        } else {
                            std::f64::consts::PI
                        };
                        d * (a / 2.0).sin()
                    });
                r_in.min(layout.pitch_mm)
            }
            _ => layout.pitch_mm,
        };
        let width = gem.dims.width_mm.min(gem.dims.length_mm);
        let hole_pct =
            (100.0 * (spacing - super::super::setting::CAST_DETAIL_MIN) / width).clamp(0.0, 75.0);
        // Trou plus petit que l'ouverture minimale de fonte : pas de trou.
        let hole_pct = if hole_pct * width / 100.0 < 0.5 {
            0.0
        } else {
            hole_pct
        };
        let beads = shared_beads(&infos, &pairs, &cyclic_rows, rb);
        if let Some(st) = style {
            let metal = p.metal.clone().or_else(|| {
                let t = target.as_ref()?;
                let b = crate::find_body(&s.doc, t).ok()?;
                let o = s.doc.by_name(&b.name).or_else(|| s.doc.by_name(t))?;
                match o.props.get("material") {
                    Some(Value::Text(m)) => Some(m.clone()),
                    _ => None,
                }
            });
            if matches!(st, Style::Bead | Style::Channel) {
                notes.push(note(
                    "subcontract",
                    &[],
                    "bead and channel setting of small stones is usually left to a setter",
                ));
            }
            for g in &stones {
                let mut sp: SettingOpParams = serde_json::from_value(json!({
                    "gem": g,
                    "style": st.id(),
                }))
                .map_err(fail)?;
                sp.target = target.clone();
                if !st.on_target() {
                    sp.operation = target.as_ref().map(|_| "join".to_string());
                    sp.material = metal.clone();
                }
                sp.state = p.state.clone();
                if let Some(b) = p.bead_diameter {
                    sp.bead_diameter = Some(json!(b));
                }
                if matches!(st, Style::Bead | Style::Seat | Style::Flush) {
                    sp.hole_pct = Some((hole_pct * 10.0).round() / 10.0);
                    sp.hole_shape = p.hole_shape.clone();
                }
                if st == Style::Bead {
                    let k = stones.iter().position(|x| x == g).unwrap_or(0);
                    sp.beads = Some(beads[k].clone());
                }
                if st == Style::Channel {
                    // Rails voisins qui se recouvrent sans entrer dans le siège d'à côté.
                    sp.rail_ext = Some((gap / 2.0 + 0.05).min(0.3));
                }
                settings.push(create_setting(s, sp)?.name);
            }
        }
        crate::ops::recompute(s);
        let carats_total = stones
            .iter()
            .filter_map(|g| output(s, g, "carats"))
            .sum::<f64>();
        Ok(RowResult {
            layout: match kind {
                Kind::Ring => "ring",
                Kind::Line => "line",
                Kind::Grid => "grid",
                Kind::Halo => "halo",
            }
            .into(),
            count: stones.len(),
            stones,
            settings,
            frame: frame_name,
            pitch_mm: layout.pitch_mm,
            gap_mm: layout.gap_mm,
            length_mm: layout.length_mm,
            carats_total,
            notes: notes.clone(),
        })
    })();
    match outcome {
        Ok(r) => {
            let origin = s.origin.clone();
            s.doc
                .commit_group(mark, format!("Row of {} stones", r.count), origin)
                .map_err(OpError::from)?;
            Ok(r)
        }
        Err(e) => {
            let _ = s.doc.abort_group(mark);
            crate::ops::recompute(s);
            Err(e)
        }
    }
}

/// A line of a row: first stone, number of stones, closed on itself.
type RowSpan = (usize, usize, bool);

/// Neighbouring pairs of a line of `len` stones from index `start` (`cyclic`: the last
/// one touches the first).
fn neighbours(start: usize, len: usize, cyclic: bool) -> Vec<(usize, usize)> {
    let mut v: Vec<(usize, usize)> = (1..len).map(|i| (start + i - 1, start + i)).collect();
    if cyclic && len > 2 {
        v.push((start + len - 1, start));
    }
    v
}

/// World position of a stone-frame point.
fn world(t: &[[f64; 4]; 3], p: [f64; 3]) -> [f64; 3] {
    let mut out = [0.0; 3];
    for (i, o) in out.iter_mut().enumerate() {
        *o = t[i][0] * p[0] + t[i][1] * p[1] + t[i][2] * p[2] + t[i][3];
    }
    out
}

/// Stone-frame position of a world point (rigid transform).
fn local(t: &[[f64; 4]; 3], w: [f64; 3]) -> [f64; 3] {
    let d = [w[0] - t[0][3], w[1] - t[1][3], w[2] - t[2][3]];
    let mut out = [0.0; 3];
    for (j, o) in out.iter_mut().enumerate() {
        *o = (0..3).map(|i| t[i][j] * d[i]).sum();
    }
    out
}

/// Shared beads of a row (doc 23, A-08): two beads in each gap between neighbours
/// (owned by the first stone of the pair), two at the outer end of an open line. Each
/// bead is `[x, y, dx, dy]` in its stone's frame: start of the set bead and the way it
/// moves back to clear the crown (`dx = dy = 0`: a bead in the hollow between three
/// stones of a staggered pavé, raised instead). Beads that would fall on another stone
/// are dropped.
fn shared_beads(
    infos: &[GemInfo],
    pairs: &[(usize, usize)],
    rows: &[(usize, usize, bool)],
    rb: f64,
) -> Vec<Vec<[f64; 4]>> {
    let reach = |g: &GemInfo, u: [f64; 2]| {
        g.outline
            .iter()
            .map(|p| p[0] * u[0] + p[1] * u[1])
            .fold(0.0, f64::max)
    };
    let mut out: Vec<Vec<[f64; 4]>> = vec![Vec::new(); infos.len()];
    let c = super::super::setting::SET_CLEARANCE;
    // Grain sur une autre pierre (rangs voisins d'un pavé) : écarté. La voisine avec qui
    // le grain est partagé n'est pas testée (il la touche par construction : doc 24,
    // F-01), ni les pierres tournées de plus de 60° (l'autre côté d'un anneau), ni celles
    // dont le grain est loin au-dessus ou au-dessous.
    let axis = |g: &GemInfo| [g.transform[0][2], g.transform[1][2], g.transform[2][2]];
    let mut push = |k: usize, partners: &[usize], b: [f64; 4]| {
        let w = world(&infos[k].transform, [b[0], b[1], 0.0]);
        let ak = axis(&infos[k]);
        let blocked = infos.iter().enumerate().any(|(j, g)| {
            if j == k || partners.contains(&j) {
                return false;
            }
            let aj = axis(g);
            if ak[0] * aj[0] + ak[1] * aj[1] + ak[2] * aj[2] < 0.5 {
                return false;
            }
            let q = local(&g.transform, w);
            if q[2] < g.bottom - rb || q[2] > g.top + rb {
                return false;
            }
            let rho = q[0].hypot(q[1]);
            rho < 1e-9 || rho < reach(g, [q[0] / rho, q[1] / rho]) + rb + c + 0.05
        });
        if !blocked {
            out[k].push(b);
        }
    };
    for &(k, j) in pairs {
        let cj = world(&infos[j].transform, [0.0; 3]);
        let v = local(&infos[k].transform, cj);
        let d = v[0].hypot(v[1]);
        if d < 1e-9 {
            continue;
        }
        let e = [v[0] / d, v[1] / d];
        let n = [-e[1], e[0]];
        let m = d / 2.0;
        let r = reach(&infos[k], e) + c + 0.25 * rb;
        let y0 = (r * r - m * m).max((0.3 * rb).powi(2)).sqrt();
        let ak = axis(&infos[k]);
        for sgn in [1.0, -1.0] {
            // Pavé en quinconce : une troisième pierre ferme le creux de ce côté. Le grain
            // va au centre du creux, à égale distance des trois pierres, et se lève au
            // lieu de reculer (il tient les trois).
            let third = infos.iter().enumerate().find_map(|(q, g)| {
                if q == k || q == j {
                    return None;
                }
                let aq = axis(g);
                if ak[0] * aq[0] + ak[1] * aq[1] + ak[2] * aq[2] < 0.5 {
                    return None;
                }
                let u = local(&infos[k].transform, world(&g.transform, [0.0; 3]));
                let side = (u[0] * n[0] + u[1] * n[1]) * sgn;
                let dk = u[0].hypot(u[1]);
                let dj = (u[0] - v[0]).hypot(u[1] - v[1]);
                (side > 0.0 && dk < 1.25 * d && dj < 1.25 * d).then_some((q, [u[0], u[1]]))
            });
            if let Some((q, u)) = third
                && let Some(cc) = circumcentre([0.0, 0.0], [v[0], v[1]], u)
            {
                push(k, &[j, q], [cc[0], cc[1], 0.0, 0.0]);
                continue;
            }
            push(
                k,
                &[j],
                [
                    e[0] * m + sgn * n[0] * y0,
                    e[1] * m + sgn * n[1] * y0,
                    sgn * n[0],
                    sgn * n[1],
                ],
            );
        }
    }
    for &(start, len, cyclic) in rows {
        if cyclic || len == 0 {
            continue;
        }
        let ends: Vec<(usize, Option<usize>)> = if len == 1 {
            vec![(start, None)]
        } else {
            vec![
                (start, Some(start + 1)),
                (start + len - 1, Some(start + len - 2)),
            ]
        };
        for (k, other) in ends {
            let away = match other {
                Some(o) => {
                    let v = local(&infos[k].transform, world(&infos[o].transform, [0.0; 3]));
                    let d = v[0].hypot(v[1]).max(1e-12);
                    [-v[0] / d, -v[1] / d]
                }
                None => [-1.0, 0.0],
            };
            let dirs: Vec<f64> = if other.is_none() {
                vec![45.0, -45.0, 135.0, -135.0]
            } else {
                vec![45.0, -45.0]
            };
            for a in dirs {
                let (s, co) = a.to_radians().sin_cos();
                let u = [away[0] * co - away[1] * s, away[0] * s + away[1] * co];
                let rr = reach(&infos[k], u) + c + 0.25 * rb;
                push(k, &[], [u[0] * rr, u[1] * rr, u[0], u[1]]);
            }
        }
    }
    out
}

/// Centre of the circle through three plan points (`None` when they are aligned).
fn circumcentre(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Option<[f64; 2]> {
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    if d.abs() < 1e-9 {
        return None;
    }
    let (a2, b2, c2) = (
        a[0] * a[0] + a[1] * a[1],
        b[0] * b[0] + b[1] * b[1],
        c[0] * c[0] + c[1] * c[1],
    );
    Some([
        (a2 * (b[1] - c[1]) + b2 * (c[1] - a[1]) + c2 * (a[1] - b[1])) / d,
        (a2 * (c[0] - b[0]) + b2 * (a[0] - c[0]) + c2 * (b[0] - a[0])) / d,
    ])
}

/// Convex hull of an outline (the hollow of a heart is bridged).
fn convex(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut pts: Vec<[f64; 2]> = points.to_vec();
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let mut h: Vec<[f64; 2]> = Vec::new();
    for pass in 0..2 {
        let start = h.len();
        let iter: Box<dyn Iterator<Item = &[f64; 2]>> = if pass == 0 {
            Box::new(pts.iter())
        } else {
            Box::new(pts.iter().rev())
        };
        for &p in iter {
            while h.len() >= start + 2 && cross(h[h.len() - 2], h[h.len() - 1], p) <= 0.0 {
                h.pop();
            }
            h.push(p);
        }
        h.pop();
    }
    h
}

pub(super) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.gem.row",
        "Set a row of stones: eternity band, rail, simple pavé, halo",
        "Creates stones of the same cut and size and their settings in one undo step: \
         around a design.ring (`layout: ring`; `arc` 360 for a full eternity, 180 for a \
         half eternity; the number of stones is the circumference at the girdles divided \
         by the stone plus the `gap`, at least 0.15 mm between girdles), along a line on a \
         plane (`line`, from `x`, `y` along `direction`), in `rows` lines (`grid`, simple \
         pavé, `stagger` for round stones) or round a centre stone (`halo`, `around`: the \
         halo stones follow it, a halo frame holds it). Each stone is placed table flush \
         in the body (`depth` sinks it) and gets its setting (`style`: `bead` default, \
         `seat`, `flush`, `channel`, `prong`, `none`). Notes: a full eternity cannot be \
         resized; small-stone setting is usually left to a setter.",
        Risk::Write,
        vec![
            (
                "A full eternity of 2 mm stones",
                json!({"layout": "ring", "cut": "round", "diameter": 2.0}),
            ),
            (
                "A half eternity, 1.5 mm stones",
                json!({"layout": "ring", "cut": "round", "diameter": 1.5, "arc": 180}),
            ),
            (
                "A halo of 1.2 mm stones round Gem1",
                json!({"layout": "halo", "around": "Gem1", "cut": "round", "diameter": 1.2}),
            ),
            (
                "Simple pavé in a plate",
                json!({"layout": "grid", "cut": "round", "diameter": 1.5, "count": 4, "rows": 3,
                       "stagger": true, "x": 3, "y": 5, "target": "Plate"}),
            ),
        ],
        |s, p: RowParams| row(s, p),
    ));
}
