//! Tree features of the jewellery tools: `design.gem` (a stone, its own body) and
//! `design.setting` (a setting built around a stone).
//!
//! Conception (français) :
//! - `design.gem` : propriétés `cut`, `length`, `width`, `width2`, proportions
//!   (`table_pct`, `crown_angle`, `pavilion_angle`, `crown_height_pct`,
//!   `pavilion_depth_pct`, `girdle_pct`, `star_pct`, `lower_half_pct`, `culet_pct`,
//!   `corner_pct`, `crown_steps`, `pavilion_steps` ; absentes : valeurs de la taille),
//!   `material` (pierre, diamant par défaut), placement comme un élément enregistré
//!   (`plane` ou `face` + `support`, `x`, `y`, `angle`, `flip`, `plane_offset`). La pierre
//!   commence toujours un corps (`operation = new`). Sorties en plus des sorties
//!   habituelles : `carats`, `cut`, `dimensions`, `facets` et `gem` (ce qu'un serti doit
//!   savoir, [`GemInfo`]).
//! - `design.setting` : `style`, `gem` (référence à la pierre), cotes facultatives
//!   (`prongs`, `prong_diameter`, `wall`, `lip`, `clearance`, `hole_pct`, `openings`),
//!   `operation` `new` (corps de métal à part) ou `join` avec `target` ; les sertis
//!   `bead`, `flush` et `seat` exigent une cible (le corps où creuser). Le serti suit la
//!   pierre : la changer de taille ou de dimensions le reconstruit ; si la nouvelle
//!   pierre ne convient plus au serti (une briolette, un cabochon pour un serti grain…),
//!   le serti passe « à réparer » (`feature.needs_repair`, `select = gem`) avec la
//!   raison.

use super::cut::{Cut, Family, unknown_cut};
use super::gem::GemSpec;
use super::setting::{GemInfo, SettingParams, State, Style, incompatibility, resolve};
use super::shape::{Measures, PavilionStyle, Quality};
use crate::cache::{BuiltShape, StableHasher};
use crate::codes;
use crate::element::{hash_transform, placement_frame, placement_transform};
use crate::feature::{
    Engine, Evaluated, Operation, bool_prop, boolean_fault, kernel_error, material_of,
    operation_of, quantity_prop, target_input, text_prop,
};
use crate::material::base_to_g_cm3;
use gustave_document::{EvalContext, Fault, Object, ObjectId, Value};
use gustave_math::{Point3, Transform3, Vec3};
use gustave_units::Dimension;
use kernel_api::{BooleanKind, Kernel, TopoHistory};
use kernel_mesh::MeshSolid;
use std::sync::Arc;

/// Other tessellations tried when the kernel fails on a setting.
const VARIANTS: u32 = 8;

/// Kind of stones.
pub const GEM_KIND: &str = "design.gem";
/// Kind of settings.
pub const SETTING_KIND: &str = "design.setting";
/// Kind of ring shanks.
pub const RING_KIND: &str = "design.ring";

/// Default metal of a setting.
pub const DEFAULT_METAL: &str = "gold-18k-yellow";

/// Proportion properties that are plain numbers (percent of the width).
pub const PERCENT_KEYS: &[&str] = &[
    "table_pct",
    "crown_height_pct",
    "pavilion_depth_pct",
    "girdle_pct",
    "star_pct",
    "lower_half_pct",
    "culet_pct",
    "corner_pct",
];

fn number_prop(ctx: &EvalContext<'_>, o: &Object, key: &str) -> Result<Option<f64>, Fault> {
    let Some(raw) = o.props.get(key) else {
        return Ok(None);
    };
    let v = ctx.eval_value_fault(raw).map_err(|f| f.with("key", key))?;
    let x = match &v {
        Value::Real(x) => *x,
        Value::Int(i) => *i as f64,
        Value::Quantity(q) if q.dimension().is_none() => q.base_value(),
        other => {
            return Err(Fault::from(format!(
                "`{key}` must be a number, got {}",
                other.type_name()
            ))
            .with("key", key));
        }
    };
    if !x.is_finite() {
        return Err(Fault::from(format!("`{key}` is not a finite number")).with("key", key));
    }
    Ok(Some(x))
}

fn count_prop(ctx: &EvalContext<'_>, o: &Object, key: &str) -> Result<Option<u32>, Fault> {
    Ok(number_prop(ctx, o, key)?.map(|x| x.round().clamp(0.0, 1000.0) as u32))
}

fn invalid(key: &str, message: impl Into<String>) -> Fault {
    Fault::new(codes::GEM_INVALID, message).with("key", key)
}

/// Fault of an impossible measure; a depth carries the value typed and the possible
/// range (`value_mm`, `min_mm`, `max_mm`) so that the interface says it in the user's
/// words (doc 23, E-31).
pub fn depth_fault(
    cut: Cut,
    width: f64,
    p: &super::cut::Proportions,
    m: &Measures,
    key: &str,
    message: String,
) -> Fault {
    let mut f = invalid(key, message);
    if key == "depth"
        && let (Some(d), Some((lo, hi))) = (m.depth, super::shape::depth_range(cut, width, p))
    {
        f = f
            .with("value_mm", (d * 100.0).round() / 100.0)
            .with("min_mm", (lo * 100.0).round() / 100.0)
            .with("max_mm", (hi * 100.0).round() / 100.0);
    }
    f
}

/// Reads the stone definition of a `design.gem` feature.
pub fn gem_spec(ctx: &EvalContext<'_>, o: &Object) -> Result<GemSpec, Fault> {
    let cut_text = text_prop(o, "cut")?.ok_or_else(|| {
        Fault::new(
            gustave_document::codes::OBJECT_MISSING_PROPERTY,
            "missing `cut` (round, oval, emerald…)",
        )
        .with("key", "cut")
    })?;
    let cut = Cut::parse(&cut_text).ok_or_else(|| {
        Fault::new(codes::GEM_UNKNOWN_CUT, unknown_cut(&cut_text)).with("cut", cut_text.as_str())
    })?;
    let length = quantity_prop(ctx, o, "length", Dimension::LENGTH, "6.5 mm", true)?
        .ok_or_else(|| invalid("length", "missing `length` (mm)"))?;
    let width = quantity_prop(ctx, o, "width", Dimension::LENGTH, "5 mm", true)?;
    let mut spec = GemSpec::new(cut, length, width);
    if let Some(w2) = quantity_prop(ctx, o, "width2", Dimension::LENGTH, "1.5 mm", true)? {
        spec.width2 = w2;
    }
    spec.swap_if_wider();
    if let Some(q) = text_prop(o, "quality")? {
        let quality = Quality::parse(&q).ok_or_else(|| {
            invalid(
                "quality",
                format!("unknown quality `{q}` (precision, commercial)"),
            )
        })?;
        spec = spec.with_quality(quality);
    }
    let p = &mut spec.proportions;
    for key in PERCENT_KEYS {
        if let Some(x) = number_prop(ctx, o, key)? {
            *match *key {
                "table_pct" => &mut p.table_pct,
                "crown_height_pct" => &mut p.crown_height_pct,
                "pavilion_depth_pct" => &mut p.pavilion_depth_pct,
                "girdle_pct" => &mut p.girdle_pct,
                "star_pct" => &mut p.star_pct,
                "lower_half_pct" => &mut p.lower_half_pct,
                "culet_pct" => &mut p.culet_pct,
                _ => &mut p.corner_pct,
            } = x;
        }
    }
    if let Some(a) = quantity_prop(ctx, o, "crown_angle", Dimension::ANGLE, "34.5 deg", true)? {
        p.crown_angle_deg = a.to_degrees();
    }
    if let Some(a) = quantity_prop(
        ctx,
        o,
        "pavilion_angle",
        Dimension::ANGLE,
        "40.75 deg",
        true,
    )? {
        p.pavilion_angle_deg = a.to_degrees();
    }
    if let Some(n) = count_prop(ctx, o, "crown_steps")? {
        p.crown_steps = n;
    }
    if let Some(n) = count_prop(ctx, o, "pavilion_steps")? {
        p.pavilion_steps = n;
    }
    let sh = &mut spec.shape;
    for (key, dst) in [
        ("shoulders", &mut sh.shoulders),
        ("ends", &mut sh.ends),
        ("asymmetry", &mut sh.asymmetry),
        ("keel_pct", &mut sh.keel_pct),
    ] {
        if let Some(x) = number_prop(ctx, o, key)? {
            *dst = Some(x);
        }
    }
    if let Some(n) = count_prop(ctx, o, "pavilion_mains")? {
        sh.pavilion_mains = Some(n);
    }
    if let Some(n) = count_prop(ctx, o, "pavilion_rows")? {
        sh.pavilion_rows = Some(n);
    }
    if let Some(t) = text_prop(o, "pavilion")? {
        sh.pavilion = Some(PavilionStyle::parse(&t).ok_or_else(|| {
            invalid(
                "pavilion",
                format!("unknown pavilion `{t}` (brilliant, step)"),
            )
        })?);
    }
    if let Some(a) = quantity_prop(ctx, o, "bulge", Dimension::ANGLE, "4 deg", true)? {
        sh.bulge_deg = Some(a.to_degrees());
    }
    let m = measures_of(ctx, o)?;
    if !m.is_empty() {
        let mut p = spec.proportions;
        super::shape::apply_measures(spec.cut, spec.width, &mut p, &m)
            .map_err(|(key, message)| depth_fault(spec.cut, spec.width, &p, &m, key, message))?;
        spec.proportions = p;
    }
    spec.check().map_err(|e| invalid(e.key, e.message))?;
    Ok(spec)
}

/// Measurements of the real stone stored on a `design.gem` feature (`depth`,
/// `crown_height`, `table_width` in mm, `carats_measured`).
pub fn measures_of(ctx: &EvalContext<'_>, o: &Object) -> Result<Measures, Fault> {
    Ok(Measures {
        depth: quantity_prop(ctx, o, "depth", Dimension::LENGTH, "3.1 mm", true)?,
        crown_height: quantity_prop(ctx, o, "crown_height", Dimension::LENGTH, "0.7 mm", true)?,
        table: quantity_prop(ctx, o, "table_width", Dimension::LENGTH, "3 mm", true)?,
        carats: number_prop(ctx, o, "carats_measured")?,
    })
}

fn family_id(f: Family) -> &'static str {
    match f {
        Family::Brilliant => "brilliant",
        Family::Step => "step",
        Family::Cabochon => "cabochon",
        Family::Briolette => "briolette",
        Family::Rose => "rose",
    }
}

fn hash_spec(h: &mut StableHasher, spec: &GemSpec) {
    let p = &spec.proportions;
    h.str(spec.cut.id())
        .f64(spec.length)
        .f64(spec.width)
        .f64(spec.width2);
    for x in [
        p.table_pct,
        p.crown_angle_deg,
        p.pavilion_angle_deg,
        p.crown_height_pct,
        p.pavilion_depth_pct,
        p.girdle_pct,
        p.star_pct,
        p.lower_half_pct,
        p.culet_pct,
        p.corner_pct,
    ] {
        h.f64(x);
    }
    h.u64(u64::from(p.crown_steps))
        .u64(u64::from(p.pavilion_steps));
    let sh = spec.shape();
    for x in [
        sh.shoulders,
        sh.ends,
        sh.asymmetry,
        sh.bulge_deg,
        sh.keel_pct,
    ] {
        h.f64(x);
    }
    h.u64(u64::from(sh.pavilion_mains))
        .u64(u64::from(sh.pavilion_rows))
        .str(sh.pavilion.id())
        .u64(u64::from(spec.shape.marquise_arcs()));
}

fn transform_of(m: &[[f64; 4]; 3]) -> Transform3 {
    Transform3 { m: *m }
}

impl Engine {
    /// Evaluates a `design.gem` feature.
    pub(crate) fn evaluate_gem(
        &self,
        ctx: &EvalContext<'_>,
        o: &Object,
        depth: usize,
    ) -> Result<Evaluated, Fault> {
        let operation = operation_of(o)?;
        if operation != Operation::New {
            return Err("a stone always starts its own body (operation `new`)".into());
        }
        let spec = gem_spec(ctx, o)?;
        let material = material_of(ctx, o, None)?;
        let flip = bool_prop(o, "flip")?;
        let (frame, centre) = placement_frame(self, ctx, o, depth)?;
        let at = [
            quantity_prop(ctx, o, "x", Dimension::LENGTH, "10 mm", true)?.unwrap_or(centre[0]),
            quantity_prop(ctx, o, "y", Dimension::LENGTH, "10 mm", true)?.unwrap_or(centre[1]),
        ];
        let angle =
            quantity_prop(ctx, o, "angle", Dimension::ANGLE, "90 deg", true)?.unwrap_or(0.0);
        // Largeur donnée comme le grand côté : la pierre est tournée d'un quart de tour
        // pour garder sa place (doc 23, E-08).
        let swapped = {
            let l = quantity_prop(ctx, o, "length", Dimension::LENGTH, "6.5 mm", true)?;
            let w = quantity_prop(ctx, o, "width", Dimension::LENGTH, "5 mm", true)?;
            GemSpec::long_cut(spec.cut) && matches!((l, w), (Some(l), Some(w)) if w > l)
        };
        let angle = if swapped {
            angle + std::f64::consts::FRAC_PI_2
        } else {
            angle
        };
        let local = if flip {
            Transform3::from_frame(
                Point3::ORIGIN,
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, -1.0, 0.0),
            )
            .unwrap_or(Transform3::IDENTITY)
        } else {
            Transform3::IDENTITY
        };
        // Décalage dans le repère posé (pierres d'un halo autour de leur pierre
        // centrale, qui suivent son placement : doc 23, A-16).
        let shift = [
            quantity_prop(ctx, o, "offset_x", Dimension::LENGTH, "1 mm", true)?.unwrap_or(0.0),
            quantity_prop(ctx, o, "offset_y", Dimension::LENGTH, "1 mm", true)?.unwrap_or(0.0),
            quantity_prop(ctx, o, "offset_z", Dimension::LENGTH, "1 mm", true)?.unwrap_or(0.0),
        ];
        let spin = quantity_prop(ctx, o, "spin", Dimension::ANGLE, "30 deg", true)?.unwrap_or(0.0);
        let local = if shift == [0.0; 3] && spin == 0.0 {
            local
        } else {
            Transform3::rotation(Vec3::new(0.0, 0.0, 1.0), spin)
                .then(&Transform3::translation(Vec3::new(
                    shift[0], shift[1], shift[2],
                )))
                .then(&local)
        };
        // Pierre qui suit une autre pierre (halo, doc 23, A-16) : posée dans son repère,
        // décalée de `offset_*` et tournée de `spin`.
        let follow = match o.props.get("follow") {
            Some(Value::Ref(id)) => {
                let base: GemInfo = match ctx.output(*id, "gem") {
                    Some(Value::Json(j)) => serde_json::from_value(j.clone())
                        .map_err(|e| format!("the followed stone is unreadable: {e}"))?,
                    _ => return Err("the followed stone has no geometry".into()),
                };
                Some(transform_of(&base.transform))
            }
            _ => None,
        };
        let transform = match &follow {
            Some(base) => Transform3::rotation(Vec3::new(0.0, 0.0, 1.0), angle)
                .then(&local)
                .then(base),
            None => placement_transform(&frame, at, angle, &local),
        };
        // Rotation autour de l'axe Y passant par l'origine, l'axe du doigt d'un
        // `design.ring` : les pierres d'une alliance (doc 23, A-08).
        let orbit =
            quantity_prop(ctx, o, "orbit", Dimension::ANGLE, "15 deg", true)?.unwrap_or(0.0);
        let transform = if orbit == 0.0 || follow.is_some() {
            transform
        } else {
            transform.then(&Transform3::rotation(Vec3::new(0.0, 1.0, 0.0), orbit))
        };
        let gem = spec.build().map_err(|e| invalid(e.key, e.message))?;
        let sg = base_to_g_cm3(material.1);
        let info = GemInfo {
            cut: spec.cut.id().into(),
            family: family_id(spec.cut.family()).into(),
            material: material.0.clone(),
            envelope: gem.envelope(),
            outline: gem.outline.clone(),
            girdle_top: gem.girdle_top,
            girdle_bottom: gem.girdle_bottom,
            top: gem.top,
            bottom: gem.bottom,
            corners: gem.corners.clone(),
            dims: gem.dims,
            transform: transform.m,
        };
        let mut h = StableHasher::new();
        h.str(&o.kind).str(&o.id.to_string()).str(&o.name);
        hash_spec(&mut h, &spec);
        hash_transform(&mut h, &transform);
        let key = h.finish();
        let extra = vec![
            ("cut".to_string(), Value::Text(spec.cut.id().into())),
            (
                "carats".to_string(),
                Value::Real(super::estimate::carats_of_volume(gem.volume(), sg)),
            ),
            (
                "dimensions".to_string(),
                Value::Json(serde_json::to_value(gem.dims).unwrap_or_default()),
            ),
            (
                "spec".to_string(),
                Value::Json(serde_json::to_value(spec).unwrap_or_default()),
            ),
            (
                "fit".to_string(),
                match measures_of(ctx, o)?.carats {
                    Some(ct) if ct > 0.0 => Value::Json(
                        serde_json::to_value(super::shape::weight_check(
                            super::estimate::carats_of_volume(gem.volume(), sg),
                            ct,
                        ))
                        .unwrap_or_default(),
                    ),
                    _ => Value::Json(serde_json::Value::Null),
                },
            ),
            (
                "facets".to_string(),
                Value::List(gem.facets.iter().map(|f| Value::Text(f.clone())).collect()),
            ),
            (
                "gem".to_string(),
                Value::Json(serde_json::to_value(&info).unwrap_or_default()),
            ),
            ("frame".to_string(), Value::Json(frame.to_json())),
            (
                "plane_offset".to_string(),
                Value::Real(crate::feature::plane_offset(ctx, o).unwrap_or(0.0)),
            ),
        ];
        if let Some(shape) = self.cache.get(o.id, key) {
            return Ok(Evaluated {
                shape,
                key,
                body: o.name.clone(),
                operation,
                material,
                cached: true,
                extra,
            });
        }
        let mut mesh = gem.mesh(&o.name).map_err(Fault::generic)?;
        mesh.transform(&transform);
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
            extra,
        })
    }

    /// Evaluates a `design.setting` feature.
    pub(crate) fn evaluate_setting(
        &self,
        ctx: &EvalContext<'_>,
        o: &Object,
        depth: usize,
    ) -> Result<Evaluated, Fault> {
        let style_text = text_prop(o, "style")?.unwrap_or_else(|| "prong".into());
        let style = Style::parse(&style_text).ok_or_else(|| {
            Fault::new(
                codes::SETTING_UNKNOWN_STYLE,
                format!("unknown setting style `{style_text}`"),
            )
            .with("style", style_text.as_str())
        })?;
        let gem_id: ObjectId = match o.props.get("gem") {
            Some(Value::Ref(id)) => *id,
            _ => {
                return Err(Fault::new(
                    gustave_document::codes::OBJECT_MISSING_PROPERTY,
                    "missing `gem` (the stone to set)",
                )
                .with("key", "gem"));
            }
        };
        let gem_name = ctx
            .doc()
            .get(gem_id)
            .map(|g| g.name.clone())
            .ok_or("the stone of this setting no longer exists")?;
        let info: GemInfo = match ctx.output(gem_id, "gem") {
            Some(Value::Json(j)) => serde_json::from_value(j.clone())
                .map_err(|e| format!("stone `{gem_name}` is unreadable: {e}"))?,
            _ => {
                return Err(
                    format!("`{gem_name}` is not a stone (design.gem) or has no geometry").into(),
                );
            }
        };
        if let Some(reason) = incompatibility(style, &info) {
            return Err(Fault::new(
                codes::NEEDS_REPAIR,
                format!("needs repair: {reason}; choose another stone or setting style"),
            )
            .with("feature", o.name.as_str())
            .with("key", "gem")
            .with("select", "gem")
            .with("id", gem_name.as_str())
            .with("style", style.id())
            .with("reason", reason));
        }
        let len = |key: &str| quantity_prop(ctx, o, key, Dimension::LENGTH, "0.8 mm", true);
        let params = SettingParams {
            prongs: count_prop(ctx, o, "prongs")?,
            prong_diameter: len("prong_diameter")?,
            wall: len("wall")?,
            lip: len("lip")?,
            clearance: len("clearance")?,
            hole_pct: number_prop(ctx, o, "hole_pct")?,
            openings: count_prop(ctx, o, "openings")?,
            state: match text_prop(o, "state")? {
                None => None,
                Some(t) => Some(State::parse(&t).ok_or_else(|| {
                    Fault::new(
                        codes::SETTING_INVALID,
                        format!("unknown setting state `{t}` (`set` or `open`)"),
                    )
                    .with("key", "state")
                })?),
            },
            allowance: len("allowance")?,
            splay: number_prop(ctx, o, "splay")?,
            seat_pct: number_prop(ctx, o, "seat_pct")?,
            bead_diameter: len("bead_diameter")?,
            rail_ext: len("rail_ext")?,
            galleries: count_prop(ctx, o, "galleries")?,
            hole_shape: match text_prop(o, "hole_shape")? {
                None => None,
                Some(t) => Some(super::setting::HoleShape::parse(&t).ok_or_else(|| {
                    Fault::new(
                        codes::SETTING_INVALID,
                        format!("unknown hole shape `{t}` (outline, round, square, cone)"),
                    )
                    .with("key", "hole_shape")
                })?),
            },
            beads: match o.props.get("beads") {
                Some(Value::Json(j)) => Some(serde_json::from_value(j.clone()).map_err(|e| {
                    Fault::new(codes::SETTING_INVALID, format!("unreadable `beads`: {e}"))
                        .with("key", "beads")
                })?),
                _ => None,
            },
        };
        let mut resolved = resolve(style, &info, &params)
            .map_err(|e| Fault::new(codes::SETTING_INVALID, e.message).with("key", e.key))?;
        let operation = operation_of(o)?;
        if style.on_target() && operation != Operation::Join {
            return Err(Fault::new(
                codes::SETTING_NEEDS_TARGET,
                format!(
                    "a {} setting is cut into a body: give the body (`target`)",
                    style.id()
                ),
            )
            .with("style", style.id()));
        }
        if !matches!(operation, Operation::New | Operation::Join) {
            return Err("a setting is a new body (`new`) or joins a body (`join`)".into());
        }
        let target = target_input(ctx, o, operation)?;
        let material = material_of(ctx, o, target.as_ref())?;
        let gem_key = match ctx.output(gem_id, "shape_key") {
            Some(Value::Text(t)) => t.clone(),
            _ => String::new(),
        };
        let mut h = StableHasher::new();
        h.str(&o.kind)
            .str(&o.id.to_string())
            .str(&o.name)
            .str(&gem_key)
            .str(&serde_json::to_string(&resolved).unwrap_or_default())
            .str(operation.as_str())
            .f64(self.kernel.approximation_tolerance())
            .u64(target.as_ref().map_or(0, |t| t.key));
        let key = h.finish();
        let base_target = match &target {
            Some(t) => Some(self.target_shape(ctx, t, depth)?),
            None => None,
        };
        let transform = transform_of(&info.transform);
        // Surface de la cible au-dessus d'un point du plan de la pierre (grains posés
        // sur le métal, pierre trop haute ou trop basse : doc 23, E-03).
        let target_bvh = base_target
            .as_ref()
            .filter(|_| style.on_target())
            .map(|b| super::inspect::Bvh::new(b.solid.mesh()));
        // Métal sous la pointe, dans la cible pleine : le trou de lumière la traverse
        // plutôt que d'y laisser une peau mince (doc 24, F-09).
        if let Some(bvh) = &target_bvh {
            let culet = transform.apply_point(Point3::new(0.0, 0.0, info.bottom));
            let d = transform.apply_vec(Vec3::new(0.0, 0.0, -1.0));
            if let Some(u) = d.normalized()
                && bvh.contains(culet)
            {
                resolved.floor = bvh.first_hit(culet, u, 60.0);
            }
        }
        let surface = |p: [f64; 2]| -> Option<f64> {
            let bvh = target_bvh.as_ref()?;
            let from = info.top + 20.0;
            let o = transform.apply_point(Point3::new(p[0], p[1], from));
            let d = transform.apply_vec(Vec3::new(0.0, 0.0, -1.0));
            let l = d.length();
            if l < 1e-12 {
                return None;
            }
            bvh.first_hit(o, d * (1.0 / l), 60.0).map(|t| from - t)
        };
        let geometry = super::setting::build_on(&info, &resolved, Some(&surface));
        let body = target
            .as_ref()
            .map_or_else(|| o.name.clone(), |t| t.body.clone());
        let extra = vec![
            ("style".to_string(), Value::Text(style.id().into())),
            ("gem_name".to_string(), Value::Text(gem_name.clone())),
            (
                "setting".to_string(),
                Value::Json(serde_json::to_value(&resolved).unwrap_or_default()),
            ),
            (
                "warnings".to_string(),
                Value::List(
                    geometry
                        .warnings
                        .iter()
                        .map(|w| Value::Text(w.message.clone()))
                        .collect(),
                ),
            ),
            (
                "alerts".to_string(),
                Value::Json(serde_json::to_value(&geometry.warnings).unwrap_or_default()),
            ),
        ];
        if let Some(shape) = self.cache.get(o.id, key) {
            return Ok(Evaluated {
                shape,
                key,
                body,
                operation,
                material,
                cached: true,
                extra,
            });
        }
        // Le noyau polyédrique échoue parfois sur des contacts presque exacts entre
        // pièces symétriques. Si un booléen échoue malgré les décalages, le serti est
        // reconstruit avec un autre découpage des tubes (nombre de côtés, phase des
        // fils) : la forme est la même au centième, les contacts ne le sont plus
        // (doc 23, E-04 : le chaton tient sur toutes les tailles calibrées).
        let base_target = &base_target;
        let attempt = |variant: u32| -> Result<(MeshSolid, TopoHistory), Fault> {
            let rebuilt;
            let geometry = if variant == 0 {
                &geometry
            } else {
                rebuilt = super::setting::build_variant(&info, &resolved, Some(&surface), variant);
                &rebuilt
            };
            let mut history = TopoHistory::default();
            let mut index = 0u32;
            let mut solid = |p: &super::mesh::Piece| -> Result<MeshSolid, Fault> {
                let mut m = p.mesh(&o.name, index).map_err(Fault::generic)?;
                index += 1;
                m.transform(&transform);
                history.generated.extend(m.faces.iter().cloned());
                MeshSolid::from_mesh(m).map_err(|e| Fault::generic(kernel_error(e)))
            };
            let adds: Vec<MeshSolid> = geometry
                .add
                .iter()
                .map(&mut solid)
                .collect::<Result<_, _>>()?;
            let cuts: Vec<MeshSolid> = geometry
                .cuts
                .iter()
                .map(&mut solid)
                .collect::<Result<_, _>>()?;
            let extras: Vec<MeshSolid> = geometry
                .extra
                .iter()
                .map(&mut solid)
                .collect::<Result<_, _>>()?;
            let combine =
                |a: &MeshSolid, b: &MeshSolid, kind: BooleanKind, history: &mut TopoHistory| {
                    let op = match kind {
                        BooleanKind::Difference => Operation::Cut,
                        _ => Operation::Join,
                    };
                    let mut result = self.kernel.boolean(a, b, kind, &o.name);
                    // Les pièces d'un serti sont symétriques : un contact exact entre deux
                    // pièces peut faire échouer le booléen polyédrique. On réessaie avec la
                    // pièce décalée de quelques micromètres (sans effet visible ni sur la masse).
                    // Les enlèvements (fraise) essaient deux directions de plus.
                    // Puis, en dernier recours, des tolérances de soudure un peu plus larges
                    // (de 0,01 à 1 µm, bien sous la précision d'une impression de cire) et une
                    // légère rotation autour de l'axe de la pierre : le chaton tient alors
                    // sur toutes les tailles calibrées (doc 23, E-04).
                    let dirs = [(1.3, 0.7, 1.1), (-0.9, 1.4, -0.6), (0.5, -1.2, 1.5)];
                    for ((dx, dy, dz), k) in dirs.iter().flat_map(|&d| (1..=3).map(move |k| (d, k)))
                    {
                        if result.is_ok() {
                            break;
                        }
                        let d = 2e-3 * k as f64;
                        let shift = Transform3::translation(Vec3::new(dx * d, dy * d, dz * d));
                        if let Ok(moved) = self.kernel.transform(b, &shift) {
                            let retry = self.kernel.boolean(a, &moved.shape, kind, &o.name);
                            if retry.is_ok() {
                                result = retry;
                            }
                        }
                    }
                    let axis = transform.apply_vec(Vec3::new(0.0, 0.0, 1.0));
                    let centre = transform.apply_point(Point3::ORIGIN);
                    for (weld, eps, turn) in [
                        (1e-5, 1e-6, 0.0),
                        (1e-5, 1e-6, 0.07),
                        (1e-4, 1e-5, 0.0),
                        (1e-4, 1e-5, -0.11),
                        (1e-3, 1e-5, 0.17),
                    ] {
                        if result.is_ok() {
                            break;
                        }
                        let loose =
                            kernel_mesh::MeshKernel::with_options(kernel_mesh::MeshKernelOptions {
                                weld_tolerance: weld,
                                plane_epsilon: eps,
                                ..kernel_mesh::MeshKernelOptions::default()
                            });
                        let moved = if turn == 0.0 {
                            Some(b.clone())
                        } else {
                            let t = Transform3::translation(Point3::ORIGIN - centre)
                                .then(&Transform3::rotation(axis, f64::to_radians(turn)))
                                .then(&Transform3::translation(centre - Point3::ORIGIN));
                            self.kernel.transform(b, &t).ok().map(|m| m.shape)
                        };
                        if let Some(moved) = moved {
                            let retry = loose.boolean(a, &moved, kind, &o.name);
                            if retry.is_ok() {
                                result = retry;
                            }
                        }
                    }
                    result
                        .map(|r| {
                            history.extend(r.history);
                            r.shape
                        })
                        .map_err(|e| boolean_fault(e, op, &body, Some((a, b))))
                };
            let mut current = if style.on_target() {
                base_target
                    .as_ref()
                    .map(|b| b.solid.clone())
                    .ok_or("this setting needs a target body")?
            } else {
                // Réunion des pièces ; si le noyau échoue dans un ordre, on essaie l'ordre
                // inverse (le résultat est le même volume).
                let union_all =
                    |order: &[usize], history: &mut TopoHistory| -> Result<MeshSolid, Fault> {
                        let mut acc = adds
                            .get(order[0])
                            .cloned()
                            .ok_or("the setting has no metal part")?;
                        for &i in &order[1..] {
                            acc = combine(&acc, &adds[i], BooleanKind::Union, history)?;
                        }
                        Ok(acc)
                    };
                if adds.is_empty() {
                    return Err("the setting has no metal part".into());
                }
                let forward: Vec<usize> = (0..adds.len()).collect();
                let backward: Vec<usize> = forward.iter().rev().copied().collect();
                let mut h1 = TopoHistory::default();
                match union_all(&forward, &mut h1) {
                    Ok(s) => {
                        history.extend(h1);
                        s
                    }
                    Err(first) => {
                        let mut h2 = TopoHistory::default();
                        match union_all(&backward, &mut h2) {
                            Ok(s) => {
                                history.extend(h2);
                                s
                            }
                            Err(_) => return Err(first),
                        }
                    }
                }
            };
            for c in &cuts {
                current = combine(&current, c, BooleanKind::Difference, &mut history)?;
            }
            for e in &extras {
                current = combine(&current, e, BooleanKind::Union, &mut history)?;
            }
            if !style.on_target()
                && let Some(b) = &base_target
            {
                current = combine(&b.solid, &current, BooleanKind::Union, &mut history)?;
            }
            Ok((current, history))
        };
        let mut outcome = attempt(0);
        for variant in 1..=VARIANTS {
            if outcome.is_ok() {
                break;
            }
            if let Ok(r) = attempt(variant) {
                outcome = Ok(r);
            }
        }
        // Échec du noyau : un message dans les mots de l'utilisateur (doc 23, E-31).
        let (current, history) = outcome.map_err(|f| {
            if f.code == codes::KERNEL_BOOLEAN_FAILED {
                Fault::new(
                    codes::SETTING_BUILD_FAILED,
                    format!(
                        "the {} setting could not be built (the volumes of its parts meet \
                         badly): change the prong diameter or their number a little",
                        style.id()
                    ),
                )
                .with("style", style.id())
                .with("state", resolved.state.id())
                .with("detail", f.message.as_str())
            } else {
                f
            }
        })?;
        let built = Arc::new(BuiltShape::new(&self.kernel, current, history)?);
        self.cache.insert(o.id, key, built.clone());
        Ok(Evaluated {
            shape: built,
            key,
            body,
            operation,
            material,
            cached: false,
            extra,
        })
    }
}

macro_rules! feature_type {
    ($name:ident, $kind:expr, $doc:literal) => {
        #[doc = $doc]
        #[derive(Debug, Clone)]
        pub struct $name {
            engine: Engine,
        }

        impl $name {
            /// Feature using the given shape cache.
            pub fn new(cache: crate::ShapeCache) -> Self {
                Self {
                    engine: Engine::with_cache(cache),
                }
            }
        }

        impl Default for $name {
            /// Feature using [`crate::ShapeCache::global`].
            fn default() -> Self {
                Self::new(crate::ShapeCache::global().clone())
            }
        }

        impl gustave_document::Feature for $name {
            fn kind(&self) -> &'static str {
                $kind
            }

            fn evaluate(
                &self,
                ctx: &EvalContext<'_>,
                object: &Object,
            ) -> Result<gustave_document::Outputs, Fault> {
                self.engine.outputs(ctx, object)
            }

            fn passes_failed_input(
                &self,
                doc: &gustave_document::Document,
                object: &Object,
                input: ObjectId,
            ) -> bool {
                crate::feature::passes_failed_body(doc, object, input)
            }
        }
    };
}

feature_type!(GemFeature, GEM_KIND, "Evaluator of `design.gem` features.");
feature_type!(
    SettingFeature,
    SETTING_KIND,
    "Evaluator of `design.setting` features."
);
feature_type!(
    RingFeature,
    RING_KIND,
    "Evaluator of `design.ring` features."
);

/// Inside diameter (mm) of a `design.ring` feature: `diameter`, else `size` in
/// `system` (default `fr`).
pub fn ring_diameter(ctx: &EvalContext<'_>, o: &Object) -> Result<f64, Fault> {
    if let Some(d) = quantity_prop(ctx, o, "diameter", Dimension::LENGTH, "17.3 mm", true)? {
        return Ok(d);
    }
    let system_text = text_prop(o, "system")?.unwrap_or_else(|| "fr".into());
    let system = super::ring::System::parse(&system_text).ok_or_else(|| {
        Fault::new(
            codes::RING_INVALID,
            format!("unknown ring size system `{system_text}`"),
        )
        .with("key", "system")
    })?;
    let size = match o.props.get("size") {
        Some(Value::Text(t)) => t.clone(),
        Some(Value::Int(i)) => i.to_string(),
        Some(Value::Real(r)) => r.to_string(),
        Some(other) => other.to_string(),
        None => {
            return Err(Fault::new(
                gustave_document::codes::OBJECT_MISSING_PROPERTY,
                "missing `size` (ring size) or `diameter`",
            )
            .with("key", "size"));
        }
    };
    super::ring::circumference(system, &size)
        .map(|c| c / std::f64::consts::PI)
        .ok_or_else(|| {
            Fault::new(
                codes::RING_INVALID,
                format!("`{size}` is not a ring size of the `{system_text}` system"),
            )
            .with("key", "size")
        })
}

impl Engine {
    /// Evaluates a `design.ring` feature.
    pub(crate) fn evaluate_ring(
        &self,
        ctx: &EvalContext<'_>,
        o: &Object,
    ) -> Result<Evaluated, Fault> {
        let operation = operation_of(o)?;
        if operation != Operation::New {
            return Err("a ring shank always starts its own body (operation `new`)".into());
        }
        let d = ring_diameter(ctx, o)?;
        let len = |key: &str, default: f64| -> Result<f64, Fault> {
            Ok(quantity_prop(ctx, o, key, Dimension::LENGTH, "2 mm", true)?.unwrap_or(default))
        };
        let width = len("width", 2.5)?;
        let thickness = len("thickness", 1.8)?;
        for (k, v, lo, hi) in [
            ("width", width, 0.5, 40.0),
            ("thickness", thickness, 0.5, 15.0),
        ] {
            if !(lo..=hi).contains(&v) {
                return Err(Fault::new(
                    codes::RING_INVALID,
                    format!("`{k}` must be between {lo} and {hi} mm"),
                )
                .with("key", k));
            }
        }
        let profile_text = text_prop(o, "profile")?.unwrap_or_else(|| "half_round".into());
        let profile = super::ring::Profile::parse(&profile_text).ok_or_else(|| {
            Fault::new(
                codes::RING_INVALID,
                format!("unknown ring profile `{profile_text}`"),
            )
            .with("key", "profile")
        })?;
        // Épaulements, siège de la tête, cathédrale (doc 23, A-09).
        let opt = |key: &str| quantity_prop(ctx, o, key, Dimension::LENGTH, "2 mm", true);
        let sh = super::ring::Shoulders {
            top_width: opt("top_width")?,
            top_thickness: opt("top_thickness")?,
            seat: opt("seat")?.unwrap_or(0.0),
            cathedral: opt("cathedral")?.unwrap_or(0.0),
            cathedral_gap: opt("cathedral_gap")?.unwrap_or(super::ring::CATHEDRAL_GAP_DEFAULT),
        };
        for (k, v, lo, hi) in [
            ("top_width", sh.top_width, 0.5, 40.0),
            ("top_thickness", sh.top_thickness, 0.5, 15.0),
            ("seat", Some(sh.seat), 0.0, 20.0),
            ("cathedral", Some(sh.cathedral), 0.0, 8.0),
            ("cathedral_gap", Some(sh.cathedral_gap), 1.0, 30.0),
        ] {
            if let Some(v) = v
                && !(lo..=hi).contains(&v)
            {
                return Err(Fault::new(
                    codes::RING_INVALID,
                    format!("`{k}` must be between {lo} and {hi} mm"),
                )
                .with("key", k));
            }
        }
        let top_thickness = sh.top_thickness.unwrap_or(thickness);
        let material = material_of(ctx, o, None)?;
        let mut h = StableHasher::new();
        h.str(&o.kind)
            .str(&o.id.to_string())
            .str(&o.name)
            .f64(d)
            .f64(width)
            .f64(thickness)
            .str(profile.id())
            .str(&serde_json::to_string(&sh).unwrap_or_default());
        let key = h.finish();
        let sizes = super::ring::sizes(d * std::f64::consts::PI);
        let extra = vec![
            (
                "sizes".to_string(),
                Value::Json(serde_json::to_value(&sizes).unwrap_or_default()),
            ),
            ("inside_diameter".to_string(), Value::Real(d)),
            ("thickness".to_string(), Value::Real(thickness)),
            ("width".to_string(), Value::Real(width)),
            // Dessus extérieur du corps de bague : là où poser un chaton (z).
            ("top_z".to_string(), Value::Real(d / 2.0 + top_thickness)),
            (
                "top_width".to_string(),
                Value::Real(sh.top_width.unwrap_or(width)),
            ),
            // Épaisseur sous la tête, contrôlée avant la fonte (doc 24, F-06).
            ("top_thickness".to_string(), Value::Real(top_thickness)),
        ];
        if let Some(shape) = self.cache.get(o.id, key) {
            return Ok(Evaluated {
                shape,
                key,
                body: o.name.clone(),
                operation,
                material,
                cached: true,
                extra,
            });
        }
        let mesh = super::ring::shank_with(d, width, thickness, profile, &sh)
            .mesh(&o.name, 0)
            .map_err(Fault::generic)?;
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
            extra,
        })
    }
}

feature_type!(
    FindingFeature,
    super::finding::FINDING_KIND,
    "Evaluator of `design.finding` features (bails, earring post pads)."
);

impl Engine {
    /// Evaluates a `design.finding` feature (doc 23, A-15).
    pub(crate) fn evaluate_finding(
        &self,
        ctx: &EvalContext<'_>,
        o: &Object,
        depth: usize,
    ) -> Result<Evaluated, Fault> {
        use super::finding::{FindingType, alerts, dims, pieces};
        let operation = operation_of(o)?;
        if !matches!(operation, Operation::New | Operation::Join) {
            return Err("a finding is a new body (`new`) or joins a body (`join`)".into());
        }
        let type_text = text_prop(o, "type")?.unwrap_or_else(|| "bail".into());
        let kind = FindingType::parse(&type_text).ok_or_else(|| {
            Fault::new(
                codes::FINDING_INVALID,
                format!("unknown finding `{type_text}` (bail, post, sprue)"),
            )
            .with("key", "type")
        })?;
        let len = |key: &str| quantity_prop(ctx, o, key, Dimension::LENGTH, "1 mm", true);
        let chain = len("chain")?;
        let fourth = if kind == FindingType::Sprue {
            len("length")?
        } else {
            len("wire")?
        };
        let d = dims(kind, chain, len("inside")?, fourth)
            .map_err(|(k, m)| Fault::new(codes::FINDING_INVALID, m).with("key", k))?;
        let at = [
            len("x")?.unwrap_or(0.0),
            len("y")?.unwrap_or(0.0),
            len("z")?.unwrap_or(0.0),
        ];
        let target = target_input(ctx, o, operation)?;
        let material = material_of(ctx, o, target.as_ref())?;
        let dir = [
            len("dx")?.unwrap_or(0.0),
            len("dy")?.unwrap_or(0.0),
            len("dz")?.unwrap_or(-1.0),
        ];
        if kind == FindingType::Sprue && dir.iter().map(|v| v * v).sum::<f64>() < 1e-12 {
            return Err(
                Fault::new(codes::FINDING_INVALID, "the sprue direction is zero").with("key", "dx"),
            );
        }
        let warnings = alerts(&d, chain);
        let mut h = StableHasher::new();
        h.str(&o.kind)
            .str(&o.id.to_string())
            .str(&o.name)
            .str(&serde_json::to_string(&d).unwrap_or_default())
            .f64(at[0])
            .f64(at[1])
            .f64(at[2])
            .f64(dir[0])
            .f64(dir[1])
            .f64(dir[2])
            .str(operation.as_str())
            .u64(target.as_ref().map_or(0, |t| t.key));
        let key = h.finish();
        let body = target
            .as_ref()
            .map_or_else(|| o.name.clone(), |t| t.body.clone());
        let extra = vec![
            ("type".to_string(), Value::Text(kind.id().into())),
            (
                "finding".to_string(),
                Value::Json(serde_json::to_value(d).unwrap_or_default()),
            ),
            ("inside_diameter".to_string(), Value::Real(d.inside)),
            (
                "alerts".to_string(),
                Value::Json(serde_json::to_value(&warnings).unwrap_or_default()),
            ),
            (
                "warnings".to_string(),
                Value::List(
                    warnings
                        .iter()
                        .map(|w| Value::Text(w.message.clone()))
                        .collect(),
                ),
            ),
        ];
        if let Some(shape) = self.cache.get(o.id, key) {
            return Ok(Evaluated {
                shape,
                key,
                body,
                operation,
                material,
                cached: true,
                extra,
            });
        }
        let (add, cut) = pieces(&d, at, dir);
        let mut history = TopoHistory::default();
        let mut solid_of = |p: &super::mesh::Piece, i: u32| -> Result<MeshSolid, Fault> {
            let m = p.mesh(&o.name, i).map_err(Fault::generic)?;
            history.generated.extend(m.faces.iter().cloned());
            MeshSolid::from_mesh(m).map_err(|e| Fault::generic(kernel_error(e)))
        };
        let add = solid_of(&add, 0)?;
        let cut = cut.map(|c| solid_of(&c, 1)).transpose()?;
        let mut current = match &target {
            Some(t) => {
                let base = self.target_shape(ctx, t, depth)?;
                let r = self
                    .kernel
                    .boolean(&base.solid, &add, BooleanKind::Union, &o.name)
                    .map_err(|e| {
                        boolean_fault(e, Operation::Join, &body, Some((&base.solid, &add)))
                    })?;
                history.extend(r.history);
                r.shape
            }
            None => add,
        };
        if let Some(c) = cut {
            let r = self
                .kernel
                .boolean(&current, &c, BooleanKind::Difference, &o.name)
                .map_err(|e| boolean_fault(e, Operation::Cut, &body, Some((&current, &c))))?;
            history.extend(r.history);
            current = r.shape;
        }
        let built = Arc::new(BuiltShape::new(&self.kernel, current, history)?);
        self.cache.insert(o.id, key, built.clone());
        Ok(Evaluated {
            shape: built,
            key,
            body,
            operation,
            material,
            cached: false,
            extra,
        })
    }
}
