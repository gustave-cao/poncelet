//! `design.gem*` and `design.setting` operations.

use super::cut::{Cut, CutInfo, catalogue, unknown_cut};
use super::estimate::{Calibrated, Estimate, calibrated, estimate, estimate_with, size_for_carats};
use super::feature::{DEFAULT_METAL, GEM_KIND, RING_KIND, SETTING_KIND};
use super::gem::GemSpec;
use super::setting::{STYLES, State, Style};
use super::shape::{Measures, PavilionStyle, Quality};
use super::stones::{DEFAULT_STONE, Stone, stone, stones};
use crate::feature::Operation;
use crate::ops::{
    PlacementArgs, add_object, check_material, expr_value, fail, missing_value, resolve_target,
};
use gustave_api::{OpError, Registry, Risk, TypedOp};
use gustave_document::{Fault, Object, Value};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Reads a number written as text (`"6,5"`, `"6.5 mm"`, `"1 ct"`, `"34.5°"`).
pub fn parse_number(text: &str) -> Option<f64> {
    let t = text.trim();
    let t = ["mm", "ct", "deg", "°", "%"]
        .iter()
        .fold(t, |t, u| t.strip_suffix(u).unwrap_or(t).trim_end());
    t.replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
}

/// A number given as a JSON number or as text (dialog fields, command line).
///
/// Conception : le schéma de ces champs est « toute valeur » (`Option<Value>`), pas
/// `number` : le formulaire générique de l'interface garde alors le texte tapé (« 7 mm »,
/// « 6,5 ») au lieu de le refuser comme nombre invalide, et la modification d'une pierre
/// préremplie de ses cotes stockées (« 6.5 mm ») passe.
pub(crate) fn de_num<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    use serde::de::Error;
    match Option::<serde_json::Value>::deserialize(d)? {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(n)) => Ok(n.as_f64()),
        Some(serde_json::Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(serde_json::Value::String(s)) => parse_number(&s)
            .map(Some)
            .ok_or_else(|| D::Error::custom(format!("`{s}` is not a number"))),
        Some(other) => Err(D::Error::custom(format!("expected a number, got {other}"))),
    }
}

/// Proportions given to an operation (absent: the defaults of the cut).
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
struct ProportionArgs {
    /// Table width, % of the width (brilliants: corner to corner).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    table_pct: Option<f64>,
    /// Crown angle of a brilliant (degrees).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    crown_angle: Option<f64>,
    /// Pavilion angle of a brilliant (degrees).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    pavilion_angle: Option<f64>,
    /// Crown height of a step cut, rose or cabochon dome, % of the width.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    crown_height_pct: Option<f64>,
    /// Pavilion depth of a step cut, % of the width.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    pavilion_depth_pct: Option<f64>,
    /// Girdle thickness, % of the width.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    girdle_pct: Option<f64>,
    /// Star length of a brilliant, %.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    star_pct: Option<f64>,
    /// Lower half length of a brilliant, %.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    lower_half_pct: Option<f64>,
    /// Culet (brilliant) or keel (step cut) width, % of the width.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    culet_pct: Option<f64>,
    /// Corner cut of an emerald, asscher or radiant, % of the width.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    corner_pct: Option<f64>,
    /// Crown steps (step cut) or rows above (briolette).
    #[serde(default)]
    crown_steps: Option<u32>,
    /// Pavilion steps (step cut) or rows below (briolette).
    #[serde(default)]
    pavilion_steps: Option<u32>,
}

impl ProportionArgs {
    fn apply(&self, spec: &mut GemSpec) {
        let p = &mut spec.proportions;
        let set = |dst: &mut f64, v: Option<f64>| {
            if let Some(v) = v {
                *dst = v;
            }
        };
        set(&mut p.table_pct, self.table_pct);
        set(&mut p.crown_angle_deg, self.crown_angle);
        set(&mut p.pavilion_angle_deg, self.pavilion_angle);
        set(&mut p.crown_height_pct, self.crown_height_pct);
        set(&mut p.pavilion_depth_pct, self.pavilion_depth_pct);
        set(&mut p.girdle_pct, self.girdle_pct);
        set(&mut p.star_pct, self.star_pct);
        set(&mut p.lower_half_pct, self.lower_half_pct);
        set(&mut p.culet_pct, self.culet_pct);
        set(&mut p.corner_pct, self.corner_pct);
        if let Some(n) = self.crown_steps {
            p.crown_steps = n;
        }
        if let Some(n) = self.pavilion_steps {
            p.pavilion_steps = n;
        }
    }

    /// Properties of the feature (only the given ones).
    fn props(&self) -> Vec<(&'static str, Value)> {
        let mut out = Vec::new();
        let num = |k: &'static str, v: Option<f64>, out: &mut Vec<(&'static str, Value)>| {
            if let Some(v) = v {
                out.push((k, Value::Real(v)));
            }
        };
        num("table_pct", self.table_pct, &mut out);
        num("crown_height_pct", self.crown_height_pct, &mut out);
        num("pavilion_depth_pct", self.pavilion_depth_pct, &mut out);
        num("girdle_pct", self.girdle_pct, &mut out);
        num("star_pct", self.star_pct, &mut out);
        num("lower_half_pct", self.lower_half_pct, &mut out);
        num("culet_pct", self.culet_pct, &mut out);
        num("corner_pct", self.corner_pct, &mut out);
        for (k, v) in [
            ("crown_angle", self.crown_angle),
            ("pavilion_angle", self.pavilion_angle),
        ] {
            if let Some(v) = v
                && let Ok(q) = gustave_units::Quantity::new(v, "deg")
            {
                out.push((k, Value::Quantity(q)));
            }
        }
        for (k, v) in [
            ("crown_steps", self.crown_steps),
            ("pavilion_steps", self.pavilion_steps),
        ] {
            if let Some(v) = v {
                out.push((k, Value::Int(i64::from(v))));
            }
        }
        out
    }
}

/// Advanced shape given to an operation (absent: the cut's; doc 22 §3.6).
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
struct ShapeArgs {
    /// Cutting quality of the default proportions: `precision` (well cut, default) or
    /// `commercial` (native coloured stone: deeper bulged pavilion, thick girdle,
    /// lower crown). French « commerce » accepted.
    #[serde(default)]
    quality: Option<String>,
    /// Shoulders of an oval, pear or marquise outline (Lamé exponent: 2 = ellipse,
    /// 2.3 = default oval, more = fuller shoulders, less = flatter flanks towards the
    /// ends); exponent of a cushion's superellipse (default 3.2).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    shoulders: Option<f64>,
    /// Ends of an oval or of the round end of a pear (1 = point, 2 = round, more =
    /// flat).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    ends: Option<f64>,
    /// Asymmetry of an oval, pear or marquise: position of the widest point as a
    /// fraction of the half length (−0.6 … 0.6, positive towards +X; pear default from
    /// its ratio, round end a half circle).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    asymmetry: Option<f64>,
    /// Number of pavilion mains of a brilliant (3 … 16; default the crown's, 8).
    #[serde(default)]
    pavilion_mains: Option<u32>,
    /// Pavilion layout: `brilliant` (mains and halves) or `step` (concentric steps:
    /// the « mixed cut » of coloured stones).
    #[serde(default)]
    pavilion: Option<String>,
    /// Rows of a step pavilion (1 … 6, default 3).
    #[serde(default)]
    pavilion_rows: Option<u32>,
    /// Bulge of the pavilion (degrees, 0 … 15): the girdle-side facets are this much
    /// steeper (commercial stones: 8).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    bulge: Option<f64>,
    /// Keel of an elongated brilliant (oval, pear, marquise, cushion, radiant): the
    /// culet is a line along the length, this % of the length long (0 … 40, default 0).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    keel_pct: Option<f64>,
}

impl ShapeArgs {
    fn quality(&self) -> Result<Option<Quality>, OpError> {
        self.quality
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| {
                Quality::parse(t).ok_or_else(|| {
                    gem_fault(
                        "quality",
                        format!("unknown quality `{t}` (precision, commercial)"),
                    )
                })
            })
            .transpose()
    }

    fn pavilion(&self) -> Result<Option<PavilionStyle>, OpError> {
        self.pavilion
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| {
                PavilionStyle::parse(t).ok_or_else(|| {
                    gem_fault(
                        "pavilion",
                        format!("unknown pavilion `{t}` (brilliant, step)"),
                    )
                })
            })
            .transpose()
    }

    fn apply(&self, spec: &mut GemSpec) -> Result<(), OpError> {
        let sh = &mut spec.shape;
        for (dst, v) in [
            (&mut sh.shoulders, self.shoulders),
            (&mut sh.ends, self.ends),
            (&mut sh.asymmetry, self.asymmetry),
            (&mut sh.bulge_deg, self.bulge),
            (&mut sh.keel_pct, self.keel_pct),
        ] {
            if v.is_some() {
                *dst = v;
            }
        }
        if self.pavilion_mains.is_some() {
            sh.pavilion_mains = self.pavilion_mains;
        }
        if self.pavilion_rows.is_some() {
            sh.pavilion_rows = self.pavilion_rows;
        }
        if let Some(p) = self.pavilion()? {
            sh.pavilion = Some(p);
        }
        Ok(())
    }

    fn props(&self) -> Result<Vec<(&'static str, Value)>, OpError> {
        let mut out = Vec::new();
        if let Some(q) = self.quality()? {
            out.push(("quality", Value::Text(q.id().into())));
        }
        for (k, v) in [
            ("shoulders", self.shoulders),
            ("ends", self.ends),
            ("asymmetry", self.asymmetry),
            ("keel_pct", self.keel_pct),
        ] {
            if let Some(v) = v {
                out.push((k, Value::Real(v)));
            }
        }
        for (k, v) in [
            ("pavilion_mains", self.pavilion_mains),
            ("pavilion_rows", self.pavilion_rows),
        ] {
            if let Some(v) = v {
                out.push((k, Value::Int(i64::from(v))));
            }
        }
        if let Some(p) = self.pavilion()? {
            out.push(("pavilion", Value::Text(p.id().into())));
        }
        if let Some(b) = self.bulge
            && let Ok(q) = gustave_units::Quantity::new(b, "deg")
        {
            out.push(("bulge", Value::Quantity(q)));
        }
        Ok(out)
    }
}

/// What was measured on the real stone (calipers, scale).
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
struct MeasureArgs {
    /// Measured total depth, table to culet (mm): the pavilion angle (pavilion depth
    /// of a step cut) is solved so that the model has exactly this depth.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    depth: Option<f64>,
    /// Measured crown height, girdle to table (mm): sets the crown angle.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    crown_height: Option<f64>,
    /// Measured table width (mm, across the width): sets the table %.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    table_width: Option<f64>,
    /// Weighed weight of the stone (carats): compared with the model's (confidence:
    /// `good` within 5 %, `fair` within 12 %, else `poor`).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    carats_measured: Option<f64>,
}

impl MeasureArgs {
    fn measures(&self) -> Measures {
        Measures {
            depth: self.depth,
            crown_height: self.crown_height,
            table: self.table_width,
            carats: self.carats_measured,
        }
    }

    fn props(&self) -> Result<Vec<(&'static str, Value)>, OpError> {
        let mut out = Vec::new();
        for (k, v) in [
            ("depth", self.depth),
            ("crown_height", self.crown_height),
            ("table_width", self.table_width),
        ] {
            if let Some(v) = v {
                out.push((k, expr_value(&json!(round_mm(v)), k, "mm")?));
            }
        }
        if let Some(c) = self.carats_measured {
            out.push(("carats_measured", Value::Real(c)));
        }
        Ok(out)
    }
}

/// How a stone is named by the caller.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
struct StoneArgs {
    /// Cut: `round`, `oval`, `pear`, `marquise`, `heart`, `cushion`, `princess`,
    /// `radiant`, `trillion`, `emerald`, `asscher`, `baguette`, `tapered_baguette`,
    /// `cabochon_round`, `cabochon_oval`, `briolette`, `rose` (French names accepted:
    /// « rond brillant », « navette », « cœur »…). See design.gem.cuts.
    #[serde(default)]
    cut: Option<String>,
    /// Diameter of a round stone (mm), same as `length`.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    diameter: Option<f64>,
    /// Length (mm): along X; side of a trillion; total height of a briolette.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    length: Option<f64>,
    /// Width (mm); default from the usual ratio of the cut (= length when round or
    /// square).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    width: Option<f64>,
    /// Narrow end of a tapered baguette (mm).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    width2: Option<f64>,
    /// Weight (carats): without a length, the size is computed from it.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    carats: Option<f64>,
    /// Length / width ratio used with `carats` (default: the usual ratio of the cut).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    ratio: Option<f64>,
    /// Stone material (default `diamond`; see design.gem.cuts, `stones`).
    #[serde(default)]
    material: Option<String>,
    #[serde(flatten)]
    proportions: ProportionArgs,
    #[serde(flatten)]
    shape: ShapeArgs,
    #[serde(flatten)]
    measures: MeasureArgs,
}

fn gem_fault(key: &str, message: impl Into<String>) -> OpError {
    OpError::Failed(Fault::new(crate::codes::GEM_INVALID, message).with("key", key))
}

impl StoneArgs {
    fn cut(&self) -> Result<Cut, OpError> {
        let text = self
            .cut
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .ok_or_else(|| missing_value("cut", "missing `cut` (round, oval, emerald…)"))?;
        Cut::parse(text).ok_or_else(|| {
            OpError::Failed(
                Fault::new(crate::codes::GEM_UNKNOWN_CUT, unknown_cut(text)).with("cut", text),
            )
        })
    }

    /// `true` when a coloured stone takes the commercial proportions by default (no
    /// quality given, not a diamond).
    fn coloured_default(&self, stone: &Stone) -> bool {
        self.shape
            .quality
            .as_deref()
            .is_none_or(|t| t.trim().is_empty())
            && stone.id != DEFAULT_STONE
    }

    fn stone(&self) -> Result<Stone, OpError> {
        let name = self.material.as_deref().unwrap_or(DEFAULT_STONE);
        stone(name).ok_or_else(|| fail(crate::material::unknown_material(name)))
    }

    /// The stone definition: from its plan size, or from its weight.
    fn spec(&self) -> Result<(GemSpec, Stone, bool), OpError> {
        let cut = self.cut()?;
        let stone = self.stone()?;
        let length = self.length.or(self.diameter);
        let mut spec = match (length, self.carats) {
            (Some(l), _) => GemSpec::new(cut, l, self.width),
            (None, Some(_)) => {
                let ratio = self.ratio.unwrap_or(cut.info().ratio);
                if !(ratio.is_finite() && ratio > 0.0) {
                    return Err(gem_fault("ratio", "the ratio must be positive"));
                }
                let mut s = GemSpec::new(cut, 1.0, None);
                if self.ratio.is_some() {
                    s.width = 1.0 / ratio;
                    s.width2 = s.width * 0.6;
                }
                s
            }
            (None, None) => {
                return Err(missing_value(
                    "length",
                    "give the size of the stone (`length`, `diameter`) or its weight (`carats`)",
                ));
            }
        };
        if let Some(w2) = self.width2 {
            spec.width2 = w2;
        }
        spec.swap_if_wider();
        if let Some(q) = self.shape.quality()? {
            spec = spec.with_quality(q);
        } else if self.coloured_default(&stone) {
            // Pierre de couleur sans qualité donnée : proportions du commerce, plus
            // profondes que celles du diamant (JCK : 60 à 70 % ; doc 23, A-11).
            spec = spec.with_quality(Quality::Commercial);
        }
        self.proportions.apply(&mut spec);
        self.shape.apply(&mut spec)?;
        let m = self.measures.measures();
        if !m.is_empty() {
            let mut pr = spec.proportions;
            super::shape::apply_measures(spec.cut, spec.width, &mut pr, &m).map_err(
                |(k, msg)| {
                    OpError::Failed(super::feature::depth_fault(
                        spec.cut, spec.width, &pr, &m, k, msg,
                    ))
                },
            )?;
            spec.proportions = pr;
        }
        spec.check().map_err(|e| gem_fault(e.key, e.message))?;
        let from_weight = length.is_none();
        if let (None, Some(ct)) = (length, self.carats) {
            spec = size_for_carats(&spec, &stone, ct).map_err(|e| gem_fault(e.key, e.message))?;
        }
        Ok((spec, stone, from_weight))
    }
}

#[derive(Deserialize, JsonSchema)]
struct EstimateParams {
    #[serde(flatten)]
    stone: StoneArgs,
}

#[derive(Serialize, JsonSchema)]
struct EstimateResult {
    /// `true` when the size was computed from the weight (`carats`).
    from_weight: bool,
    /// Length (mm).
    length: f64,
    /// Width (mm).
    width: f64,
    /// The estimate (dimensions, weight, calibrated sizes).
    #[serde(flatten)]
    estimate: Estimate,
}

#[derive(Serialize, JsonSchema)]
struct CutEntry {
    /// The cut.
    #[serde(flatten)]
    info: CutInfo,
    /// Calibrated trade sizes.
    calibrated: Vec<Calibrated>,
}

#[derive(Serialize, JsonSchema)]
struct StyleEntry {
    /// Identifier.
    id: &'static str,
    /// French name.
    name_fr: &'static str,
    /// Cut into an existing body (`target` required).
    on_target: bool,
}

#[derive(Serialize, JsonSchema)]
struct CutsResult {
    /// Cuts, with default proportions and calibrated sizes.
    cuts: Vec<CutEntry>,
    /// Gem materials (density, refractive index).
    stones: Vec<Stone>,
    /// Setting styles.
    styles: Vec<StyleEntry>,
}

#[derive(Deserialize, JsonSchema)]
struct Empty {}

#[derive(Deserialize, JsonSchema)]
pub(super) struct GemParams {
    /// Feature name (default `Gem1`, `Gem2`…).
    #[serde(default)]
    name: Option<String>,
    #[serde(flatten)]
    stone: StoneArgs,
    /// Plane: `XY` (default), `XZ`, `YZ` or a construction plane; the girdle centre is
    /// posed on it, table along the normal.
    #[serde(default)]
    plane: Option<String>,
    /// Planar face of a body to pose the stone on (persistent name).
    #[serde(default)]
    face: Option<String>,
    /// Body holding `face`.
    #[serde(default)]
    body: Option<String>,
    /// Position in the plane or face frame (mm or expression).
    #[serde(default)]
    x: Option<serde_json::Value>,
    /// See `x`.
    #[serde(default)]
    y: Option<serde_json::Value>,
    /// Distance of the girdle centre along the normal (mm or expression).
    #[serde(default)]
    plane_offset: Option<serde_json::Value>,
    /// Rotation about the normal (degrees or expression).
    #[serde(default)]
    angle: Option<serde_json::Value>,
    /// Table down.
    #[serde(default)]
    flip: bool,
    /// Rotation of the posed stone about the Y axis through the origin — the finger
    /// axis of a design.ring (degrees or expression): the stones of a band.
    #[serde(default)]
    orbit: Option<serde_json::Value>,
}

#[derive(Deserialize, JsonSchema)]
pub(super) struct SettingOpParams {
    /// Feature name (default `Setting1`…).
    #[serde(default)]
    name: Option<String>,
    /// The stone to set (a design.gem feature).
    gem: String,
    /// `prong` (default), `bezel`, `half_bezel`, `channel`, `tension`, `illusion`,
    /// `bead`, `flush`, `seat` (French names accepted: « griffes », « clos »…).
    #[serde(default)]
    style: Option<String>,
    /// Number of prongs (prong head; default from the stone).
    #[serde(default)]
    prongs: Option<u32>,
    /// Prong diameter (mm; default 13 % of the stone width, from 0.5 mm — 0.45 mm for a
    /// stone under 2 mm — to 1.3 mm).
    #[serde(default)]
    prong_diameter: Option<serde_json::Value>,
    /// Wall thickness of a bezel, rails, plate or jaws (mm).
    #[serde(default)]
    wall: Option<serde_json::Value>,
    /// Height of a bezel above the girdle, overlap of channel rails, thickness of an
    /// illusion plate or halo frame (mm; illusion: default 0.8).
    #[serde(default)]
    lip: Option<serde_json::Value>,
    /// Clearance between stone and metal (mm; default 0.05 in the set state, 0 in the
    /// open state).
    #[serde(default)]
    clearance: Option<serde_json::Value>,
    /// Light hole under the culet, % of the stone width.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    hole_pct: Option<f64>,
    /// Openings (ajours) in a bezel wall.
    #[serde(default)]
    openings: Option<u32>,
    /// `new` (default for a head, bezel…: a separate metal body) or `join`; bead,
    /// flush and seat settings always cut into `target`.
    #[serde(default)]
    operation: Option<String>,
    /// Body to join or to cut the seat into.
    #[serde(default)]
    target: Option<String>,
    /// Metal (default `gold-18k-yellow`; see design.material.list).
    #[serde(default)]
    material: Option<String>,
    /// `set` (default: the finished piece, metal closed on the stone) or `open` (before
    /// setting, as cast: long splayed prongs, straight bezel, raised beads, rails and
    /// tension jaws apart, clean-up allowance). French « serti » / « ouvert » accepted.
    #[serde(default)]
    state: Option<String>,
    /// Open state: clean-up allowance on prongs and walls (mm, default 0.1).
    #[serde(default)]
    allowance: Option<serde_json::Value>,
    /// Open state: outward splay of the prongs (degrees, default 5).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    splay: Option<f64>,
    /// Open state: seat size, % of the stone (default 98, 95 for the channel of a round
    /// stone). The setter opens the seat with a bur to the real stone.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    seat_pct: Option<f64>,
    /// Bead diameter of a bead setting (mm, default 0.5; bead settings use 0.4 to 0.5 mm
    /// beads).
    #[serde(default)]
    bead_diameter: Option<serde_json::Value>,
    /// Channel: how far the rails go past the ends of the stone (mm, default the wall).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    rail_ext: Option<f64>,
    /// Bead setting: places of the beads, `[x, y, dx, dy]` in the stone frame (start of
    /// the bead and the direction it moves back along to clear the crown). Default: at
    /// the corners or the diagonals. Given by design.gem.row for shared beads.
    #[serde(default)]
    beads: Option<Vec<[f64; 4]>>,
    /// Prong head: gallery rails, 1 (default) or 2 (a basket: upper and lower gallery).
    #[serde(default)]
    galleries: Option<u32>,
    /// Shape of the light hole (ajour) under the stone: `outline` (default, the outline
    /// of the stone reduced), `round`, `square`, `cone` (wider towards the back).
    #[serde(default)]
    hole_shape: Option<String>,
}

/// A setting created, and whether its other state builds too.
#[derive(Serialize, JsonSchema)]
struct SettingCreated {
    #[serde(flatten)]
    created: crate::ops::FeatureCreated,
    /// The setting in its other state (open when it is set, set when it is open),
    /// computed at once (doc 23, E-05): a casting export no longer fails at the last
    /// moment.
    other_state: OtherState,
    /// Alerts of the setting as built (doc 24, F-15): thin prongs or walls, stone
    /// standing out of or sunk in the metal, floating or missing beads, no room for a
    /// second gallery…
    alerts: Vec<super::setting::Alert>,
}

/// Outcome of the other state of a setting.
#[derive(Serialize, JsonSchema)]
struct OtherState {
    /// `open` or `set`.
    state: String,
    /// `true` when it builds.
    ok: bool,
    /// Why it does not.
    error: Option<Fault>,
}

/// Builds the other state of `setting` on a copy of the document (doc 23, E-05).
fn other_state_check(s: &mut gustave_api::Session, setting: &str) -> OtherState {
    let current = s
        .doc
        .by_name(setting)
        .and_then(|o| match o.props.get("state") {
            Some(Value::Text(t)) => State::parse(t),
            _ => None,
        })
        .unwrap_or_default();
    let other = match current {
        State::Set => State::Open,
        State::Open => State::Set,
    };
    let mut copy = s.doc.clone();
    if let Some(id) = copy.by_name(setting).map(|o| o.id) {
        let _ = copy.transact("Other state".to_string(), "check".to_string(), |t| {
            t.set(id, "state", Some(Value::Text(other.id().into())))?;
            Ok::<(), gustave_document::DocError>(())
        });
    }
    copy.recompute(&s.features);
    let error = copy.by_name(setting).and_then(|o| match copy.state(o.id) {
        gustave_document::ObjectState::Error(f) | gustave_document::ObjectState::Blocked(f) => {
            Some(f)
        }
        _ => None,
    });
    OtherState {
        state: other.id().into(),
        ok: error.is_none(),
        error,
    }
}

/// State of a setting read from a parameter (`set`, `open`, « serti », « ouvert »).
pub fn setting_state_of(text: &str) -> Result<State, OpError> {
    parse_state(text)
}

/// Copy of `doc` whose settings are all in `state` (export of one state without
/// changing the part).
pub fn with_setting_state(
    doc: &gustave_document::Document,
    state: State,
) -> gustave_document::Document {
    let mut copy = doc.clone();
    let ids: Vec<gustave_document::ObjectId> = copy
        .objects()
        .filter(|o| o.kind == SETTING_KIND)
        .map(|o| o.id)
        .collect();
    if !ids.is_empty() {
        let _ = copy.transact("Export state".to_string(), "export".to_string(), |t| {
            for id in &ids {
                t.set(*id, "state", Some(Value::Text(state.id().into())))?;
            }
            Ok::<(), gustave_document::DocError>(())
        });
    }
    copy
}

/// Takes `by` mm off the clean-up allowance of every open setting of `doc` (doc 24,
/// F-11): a finishing allowance added to the whole casting file already covers it.
pub fn reduce_open_allowance(doc: &mut gustave_document::Document, by: f64) {
    let list: Vec<(gustave_document::ObjectId, f64)> = doc
        .objects()
        .filter(|o| o.kind == SETTING_KIND)
        .map(|o| {
            let x = match o.props.get("allowance") {
                Some(Value::Real(x)) => *x,
                Some(Value::Int(i)) => *i as f64,
                _ => super::setting::OPEN_ALLOWANCE,
            };
            (o.id, (x - by).max(0.0))
        })
        .collect();
    if !list.is_empty() {
        let _ = doc.transact("Export allowance".to_string(), "export".to_string(), |t| {
            for (id, x) in &list {
                t.set(*id, "allowance", Some(Value::Real(*x)))?;
            }
            Ok::<(), gustave_document::DocError>(())
        });
    }
}

fn parse_state(text: &str) -> Result<State, OpError> {
    State::parse(text).ok_or_else(|| {
        OpError::Failed(
            Fault::new(
                crate::codes::SETTING_INVALID,
                format!("unknown setting state `{text}` (`set` or `open`)"),
            )
            .with("key", "state"),
        )
    })
}

#[derive(Deserialize, JsonSchema)]
struct SettingStateParams {
    /// `set` or `open` (« serti », « ouvert »).
    state: String,
    /// Settings to change (default: every setting of the part).
    #[serde(default)]
    settings: Option<Vec<String>>,
}

#[derive(Serialize, JsonSchema)]
struct SettingStateResult {
    /// State given.
    state: String,
    /// Settings changed (already in that state: not listed).
    changed: Vec<String>,
}

fn op_label(e: &Estimate) -> String {
    match e.carats_trade {
        Some(t) => format!("{:.2} ct", t),
        None => format!("{:.2} ct", e.carats_model),
    }
}

#[path = "ops_finding.rs"]
mod finding_op;
#[path = "ops_photo.rs"]
mod photo_op;
#[path = "ops_render.rs"]
mod render_op;
#[path = "ops_resize.rs"]
mod resize_op;
/// Registers the jewellery operations.
#[path = "ops_row.rs"]
mod row_op;

pub(crate) fn register(r: &mut Registry) {
    register_compare(r);
    row_op::register(r);
    photo_op::register(r);
    finding_op::register(r);
    resize_op::register(r);
    render_op::register(r);
    super::ops_casting::register(r);
    super::ops_print::register(r);
    r.register(TypedOp::new(
        "design.gem.cuts",
        "List the gemstone cuts, gem materials and setting styles",
        "Lists every cut that design.gem can build (identifier, French and English \
         names, facet family, usual length / width ratio, default proportions, \
         calibrated trade sizes), the gem materials (density, refractive index, \
         critical angle) and the setting styles of design.setting.",
        Risk::Read,
        vec![("Everything", json!({}))],
        |_s, _p: Empty| {
            Ok(CutsResult {
                cuts: catalogue()
                    .iter()
                    .map(|i| CutEntry {
                        info: *i,
                        calibrated: calibrated(i.cut),
                    })
                    .collect(),
                stones: stones(),
                styles: STYLES
                    .iter()
                    .map(|s| StyleEntry {
                        id: s.id(),
                        name_fr: s.name_fr(),
                        on_target: s.on_target(),
                    })
                    .collect(),
            })
        },
    ));

    r.register(TypedOp::new(
        "design.gem.estimate",
        "Estimate a stone before buying it: dimensions, carats, calibrated sizes",
        "From the cut and what is known of the stone — its plan size (`length` × \
         `width`, or `diameter`) or its weight (`carats`, with an optional `ratio`) — \
         gives its probable full dimensions (total depth, crown height, pavilion depth, \
         table, girdle) from well-cut proportions (or the given ones), its weight by the \
         usual trade formula of the cut and by the volume of the 3D model (density of \
         `material`, diamond by default), and the closest calibrated trade sizes. A \
         measured `depth` replaces the default depth. Nothing is changed.",
        Risk::Read,
        vec![
            (
                "A 6.5 mm round diamond",
                json!({"cut": "round", "diameter": 6.5}),
            ),
            (
                "An oval sapphire of 7 × 5 mm",
                json!({"cut": "oval", "length": 7, "width": 5, "material": "sapphire"}),
            ),
            (
                "Size of a 1 carat emerald-cut diamond",
                json!({"cut": "emerald", "carats": 1}),
            ),
        ],
        |_s, p: EstimateParams| {
            let (spec, stone, from_weight) = p.stone.spec()?;
            let mut e = estimate_with(&spec, &stone, p.stone.measures.carats_measured)
                .map_err(|e| gem_fault(e.key, e.message))?;
            // Profondeur mesurée : la fourchette selon la profondeur n'a plus lieu d'être.
            if p.stone.measures.depth.is_some() {
                e.carats_depth_range = None;
            }
            Ok(EstimateResult {
                from_weight,
                length: spec.length,
                width: spec.width,
                estimate: e,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.gem",
        "Create a cut gemstone",
        "Creates a `design.gem` feature: the exact faceted shape of a cut stone (table, \
         crown, girdle, pavilion, culet) from its cut and size (`length` × `width`, \
         `diameter`, or `carats`), with well-cut default proportions (Tolkowsky for the \
         round brilliant) that every proportion argument overrides. The stone is its \
         own body (material: diamond by default), posed girdle centre on a plane or a \
         face like a saved element (`x`, `y`, `angle`, `plane_offset`, `flip`). Its \
         outputs give its weight (`carats`), dimensions and facet names; a \
         design.setting built around it follows its changes.",
        Risk::Write,
        vec![
            ("A 1 ct round brilliant", json!({"cut": "round", "diameter": 6.5})),
            (
                "An emerald-cut emerald 8 × 6 mm, 2 mm above the plane",
                json!({"cut": "emerald", "length": 8, "width": 6, "material": "emerald", "plane_offset": 2}),
            ),
            (
                "A 0.5 ct pear with a 60 % table",
                json!({"cut": "pear", "carats": 0.5, "table_pct": 60}),
            ),
        ],
        create_gem,
    ));

    r.register(TypedOp::new(
        "design.setting",
        "Create a setting around a stone",
        "Creates a `design.setting` feature around a design.gem stone: a prong head \
         (`prong`: prongs and gallery rails, V prongs on the points of pears, marquises, \
         hearts, princesses and trillions), a bezel (`bezel`, `half_bezel`, with \
         optional `openings`), a `channel`, a `tension` setting, an `illusion` plate — \
         a metal body of its own (`operation` `new`) or joined to `target` — or a seat \
         cut into a body (`bead` with its beads, `flush`, `seat`; `target` required). \
         Every dimension (prong diameter, wall, lip, clearance, light hole) defaults \
         from the stone and can be given. The seat follows the pavilion angle. The \
         setting follows its stone; a stone that no longer suits the style puts it in \
         the \"needs repair\" state.",
        Risk::Write,
        vec![
            (
                "A 6-prong head",
                json!({"gem": "Gem1", "style": "prong", "prongs": 6}),
            ),
            (
                "A bezel in platinum",
                json!({"gem": "Gem1", "style": "bezel", "material": "platinum-950"}),
            ),
            (
                "A bead seat in a plate",
                json!({"gem": "Gem1", "style": "bead", "target": "Plate"}),
            ),
        ],
        |s, p: SettingOpParams| {
            let created = create_setting(s, p)?;
            crate::ops::recompute(s);
            let alerts = s
                .doc
                .by_name(&created.name)
                .and_then(|o| s.doc.outputs(o.id))
                .and_then(|out| match out.get("alerts") {
                    Some(Value::Json(j)) => serde_json::from_value(j.clone()).ok(),
                    _ => None,
                })
                .unwrap_or_default();
            Ok(SettingCreated {
                other_state: other_state_check(s, &created.name),
                alerts,
                created,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.setting.state",
        "Open or close settings (before / after setting the stone)",
        "Sets the `state` of settings in one undo step: `open` (before setting, as cast: \
         long splayed prongs, straight bezel standing above the girdle, raised beads, \
         rails and tension jaws apart, clean-up allowance) or `set` (the finished piece). \
         Every setting of the part by default, or the ones named in `settings`. The \
         stones do not change. To export one state without changing the part, give \
         `setting_state` to design.export instead.",
        Risk::Write,
        vec![
            ("Every setting as cast", json!({"state": "open"})),
            (
                "One setting closed",
                json!({"state": "set", "settings": ["Setting1"]}),
            ),
        ],
        |s, p: SettingStateParams| {
            let state = parse_state(&p.state)?;
            let ids: Vec<gustave_document::ObjectId> = match &p.settings {
                Some(names) => {
                    let mut v = Vec::new();
                    for n in names {
                        let o = s.doc.resolve(n)?;
                        if o.kind != SETTING_KIND {
                            return Err(fail(format!("`{n}` is a {}, not a setting", o.kind)));
                        }
                        v.push(o.id);
                    }
                    v
                }
                None => s
                    .doc
                    .objects()
                    .filter(|o| o.kind == SETTING_KIND)
                    .map(|o| o.id)
                    .collect(),
            };
            if ids.is_empty() {
                return Err(fail(
                    "the part has no setting (create one with design.setting)",
                ));
            }
            let todo: Vec<(gustave_document::ObjectId, String)> = ids
                .into_iter()
                .filter_map(|id| s.doc.get(id))
                .filter(|o| {
                    let current = match o.props.get("state") {
                        Some(Value::Text(t)) => State::parse(t).unwrap_or_default(),
                        _ => State::default(),
                    };
                    current != state
                })
                .map(|o| (o.id, o.name.clone()))
                .collect();
            if !todo.is_empty() {
                let label = match state {
                    State::Open => "Open settings",
                    State::Set => "Close settings",
                };
                let origin = s.origin.clone();
                s.doc.transact(label.to_string(), origin, |t| {
                    for (id, _) in &todo {
                        t.set(*id, "state", Some(Value::Text(state.id().into())))?;
                    }
                    Ok::<(), gustave_document::DocError>(())
                })?;
            }
            let changed = todo.into_iter().map(|(_, n)| n).collect();
            Ok(SettingStateResult {
                state: state.id().into(),
                changed,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.ring.size",
        "Convert a ring size",
        "Converts a ring size between systems through the inside circumference (ISO \
         8653): `fr` (circumference in mm, also ISO and most of Europe), `us` (US and \
         Canada, quarter sizes), `uk` (UK and Australia letters, `N½`), `ch` \
         (Switzerland, Italy, Spain: circumference − 40), `de` (inside diameter), `jp` \
         (approximate). Give `size` with its `system`, or a `diameter` / \
         `circumference` in mm. Nothing is changed.",
        Risk::Read,
        vec![
            ("US 7 in every system", json!({"system": "us", "size": "7"})),
            ("A UK N½", json!({"system": "uk", "size": "N½"})),
            ("From a measured inside diameter", json!({"diameter": 17.3})),
        ],
        |_s, p: RingSizeParams| ring_sizes(&p),
    ));

    r.register(TypedOp::new(
        "design.ring",
        "Create a ring shank",
        "Creates a `design.ring` feature: a ring band of axis Y centred at the origin, \
         its top (where a head is posed) towards +Z, from the ring size (`size` in \
         `system`, default `fr`, or `diameter`), its `width` (along the finger, default \
         2.5 mm), its `thickness` (default 1.8 mm) and `profile` (`flat`, \
         `half_round` default, `comfort`). Material: 18 kt yellow gold by default; its \
         `mass` output is the metal weight. Output `top_z` is the height of the top of \
         the band, to pose a stone and its setting. Shoulders (`top_width`, \
         `top_thickness`: the band widens and thickens smoothly towards the top), a flat \
         `seat` for the head and `cathedral` arches (height, `cathedral_gap` between \
         them) shape a solitaire shank.",
        Risk::Write,
        vec![
            ("A French size 54 band", json!({"size": "54"})),
            (
                "A US 7 comfort band in platinum",
                json!({"system": "us", "size": "7", "profile": "comfort", "material": "platinum-950"}),
            ),
        ],
        |s, p: RingParams| {
            let sizes = ring_sizes(&p.size)?;
            check_material(&p.material)?;
            let name = crate::ops::new_name(s, p.name.clone(), "Ring")?;
            let label = format!("Ring FR {}", sizes.fr);
            let mut o = Object::new(RING_KIND, name)
                .with(
                    "diameter",
                    expr_value(&json!(round_mm(sizes.diameter_mm)), "diameter", "mm")?,
                )
                .with("operation", Value::Text(Operation::New.as_str().into()))
                .with(
                    "material",
                    Value::Text(p.material.clone().unwrap_or_else(|| DEFAULT_METAL.into())),
                );
            for (key, v) in [
                ("width", &p.width),
                ("thickness", &p.thickness),
                ("top_width", &p.top_width),
                ("top_thickness", &p.top_thickness),
                ("seat", &p.seat),
                ("cathedral", &p.cathedral),
                ("cathedral_gap", &p.cathedral_gap),
            ] {
                if let Some(v) = v {
                    o = o.with(key, expr_value(v, key, "mm")?);
                }
            }
            if let Some(pr) = &p.profile {
                let profile = super::ring::Profile::parse(pr).ok_or_else(|| {
                    OpError::Failed(
                        Fault::new(crate::codes::RING_INVALID, format!("unknown profile `{pr}`"))
                            .with("key", "profile"),
                    )
                })?;
                o = o.with("profile", Value::Text(profile.id().into()));
            }
            add_object(s, o, label)
        },
    ));
}

/// Creates a `design.gem` feature (operation `design.gem`, also used by the rows of
/// stones, doc 23, A-08).
pub(super) fn create_gem(
    s: &mut gustave_api::Session,
    p: GemParams,
) -> Result<crate::ops::FeatureCreated, OpError> {
    let (spec, stone, _) = p.stone.spec()?;
    let e = estimate(&spec, &stone, None).map_err(|e| gem_fault(e.key, e.message))?;
    let name = crate::ops::new_name(s, p.name.clone(), "Gem")?;
    let label = format!("Gem {} {}", spec.cut.info().name_fr, op_label(&e));
    let mut o = Object::new(GEM_KIND, name)
        .with("cut", Value::Text(spec.cut.id().into()))
        .with(
            "length",
            expr_value(&json!(round_mm(spec.length)), "length", "mm")?,
        )
        .with("material", Value::Text(stone.id.into()))
        .with("operation", Value::Text(Operation::New.as_str().into()));
    if !spec.cut.is_symmetric() || p.stone.width.is_some() {
        o = o.with(
            "width",
            expr_value(&json!(round_mm(spec.width)), "width", "mm")?,
        );
    }
    if spec.cut == Cut::TaperedBaguette {
        o = o.with(
            "width2",
            expr_value(&json!(round_mm(spec.width2)), "width2", "mm")?,
        );
    }
    for (k, v) in p.stone.proportions.props() {
        o = o.with(k, v);
    }
    for (k, v) in p.stone.shape.props()? {
        o = o.with(k, v);
    }
    // Qualité du commerce prise d'office pour une pierre de couleur : écrite dans la
    // fonction, pour que la pierre reste la même (doc 23, A-11).
    if p.stone.coloured_default(&stone) {
        o = o.with("quality", Value::Text(Quality::Commercial.id().into()));
    }
    for (k, v) in p.stone.measures.props()? {
        o = o.with(k, v);
    }
    let place = PlacementArgs {
        plane: &p.plane,
        plane_offset: &p.plane_offset,
        face: &p.face,
        body: &p.body,
    };
    o = crate::feature_ops::placement_props(s, o, &place, None)?;
    // Largeur donnée comme grand côté : longueur et largeur échangées, pierre
    // tournée d'un quart de tour (doc 23, E-08).
    let swapped = GemSpec::long_cut(spec.cut)
        && matches!(
            (p.stone.length.or(p.stone.diameter), p.stone.width),
            (Some(l), Some(w)) if w > l
        );
    let angle = if swapped {
        Some(match &p.angle {
            None => json!(90.0),
            Some(serde_json::Value::Number(n)) => json!(n.as_f64().unwrap_or(0.0) + 90.0),
            Some(serde_json::Value::String(t)) => json!(format!("({t}) + 90 deg")),
            Some(other) => other.clone(),
        })
    } else {
        p.angle.clone()
    };
    for (key, v, unit) in [
        ("x", &p.x, "mm"),
        ("y", &p.y, "mm"),
        ("angle", &angle, "deg"),
        ("orbit", &p.orbit, "deg"),
    ] {
        if let Some(v) = v {
            o = o.with(key, expr_value(v, key, unit)?);
        }
    }
    if p.flip {
        o = o.with("flip", Value::Bool(true));
    }
    add_object(s, o, label)
}

/// Creates a `design.setting` feature (operation `design.setting`, also used by the
/// rows of stones).
pub(super) fn create_setting(
    s: &mut gustave_api::Session,
    p: SettingOpParams,
) -> Result<crate::ops::FeatureCreated, OpError> {
    // `""` : aucun corps à fusionner, choisi dans le dialogue (doc 24, F-02).
    let mut p = p;
    if p.target.as_deref().is_some_and(|t| t.trim().is_empty()) {
        p.target = None;
    }
    let gem = s.doc.resolve(&p.gem)?;
    if gem.kind != GEM_KIND {
        return Err(fail(format!(
            "`{}` is a {}, not a stone (create one with design.gem)",
            p.gem, gem.kind
        )));
    }
    let gem_id = gem.id;
    let style_text = p.style.clone().unwrap_or_else(|| "prong".into());
    let style = Style::parse(&style_text).ok_or_else(|| {
        OpError::Failed(
            Fault::new(
                crate::codes::SETTING_UNKNOWN_STYLE,
                format!("unknown setting style `{style_text}`"),
            )
            .with("style", style_text.as_str()),
        )
    })?;
    let op = if style.on_target() {
        Operation::Join
    } else {
        match p.operation.as_deref() {
            None => {
                if p.target.is_some() {
                    Operation::Join
                } else {
                    Operation::New
                }
            }
            Some(t) => t.parse::<Operation>().map_err(fail)?,
        }
    };
    if !matches!(op, Operation::New | Operation::Join) {
        return Err(fail(
            "a setting is a new body (`new`) or joins a body (`join`)",
        ));
    }
    if style.on_target() && p.target.is_none() {
        return Err(OpError::Failed(
            Fault::new(
                crate::codes::SETTING_NEEDS_TARGET,
                format!("a {} setting is cut into a body: give `target`", style.id()),
            )
            .with("style", style.id()),
        ));
    }
    check_material(&p.material)?;
    let target_id = resolve_target(&s.doc, op, p.target.as_deref(), None)?;
    if target_id.is_some_and(|t| {
        crate::body::find_body(&s.doc, &p.gem)
            .ok()
            .and_then(|b| b.tip_id())
            == Some(t)
    }) {
        return Err(fail("the setting cannot be joined to its own stone"));
    }
    let name = crate::ops::new_name(s, p.name.clone(), "Setting")?;
    let label = format!("{} {}", style.name_fr(), p.gem);
    let mut o = Object::new(SETTING_KIND, name)
        .with("style", Value::Text(style.id().into()))
        .with("gem", Value::Ref(gem_id))
        .with("operation", Value::Text(op.as_str().into()));
    if let Some(t) = target_id {
        o = o.with("target", Value::Ref(t));
    }
    if !style.on_target() {
        o = o.with(
            "material",
            Value::Text(p.material.clone().unwrap_or_else(|| DEFAULT_METAL.into())),
        );
    } else if let Some(m) = &p.material {
        o = o.with("material", Value::Text(m.clone()));
    }
    if let Some(n) = p.prongs {
        o = o.with("prongs", Value::Int(i64::from(n)));
    }
    if let Some(t) = &p.hole_shape {
        let h = super::setting::HoleShape::parse(t).ok_or_else(|| {
            OpError::Failed(
                Fault::new(
                    crate::codes::SETTING_INVALID,
                    format!("unknown hole shape `{t}` (outline, round, square, cone)"),
                )
                .with("key", "hole_shape"),
            )
        })?;
        o = o.with("hole_shape", Value::Text(h.id().into()));
    }
    if let Some(n) = p.galleries {
        o = o.with("galleries", Value::Int(i64::from(n)));
    }
    if let Some(n) = p.openings {
        o = o.with("openings", Value::Int(i64::from(n)));
    }
    if let Some(h) = p.hole_pct {
        o = o.with("hole_pct", Value::Real(h));
    }
    if let Some(t) = &p.state {
        o = o.with("state", Value::Text(parse_state(t)?.id().into()));
    }
    if let Some(sp) = p.splay {
        o = o.with("splay", Value::Real(sp));
    }
    if let Some(b) = &p.beads {
        o = o.with("beads", Value::Json(json!(b)));
    }
    if let Some(k) = p.rail_ext {
        o = o.with("rail_ext", Value::Real(k));
    }
    if let Some(k) = p.seat_pct {
        o = o.with("seat_pct", Value::Real(k));
    }
    for (key, v) in [
        ("prong_diameter", &p.prong_diameter),
        ("wall", &p.wall),
        ("lip", &p.lip),
        ("clearance", &p.clearance),
        ("allowance", &p.allowance),
        ("bead_diameter", &p.bead_diameter),
    ] {
        if let Some(v) = v {
            o = o.with(key, expr_value(v, key, "mm")?);
        }
    }
    add_object(s, o, label)
}

#[derive(Deserialize, JsonSchema)]
struct RingSizeParams {
    /// `fr` (default), `us`, `uk`, `ch`, `de`, `jp`.
    #[serde(default)]
    system: Option<String>,
    /// Size in that system (`54`, `7.25`, `N½`).
    #[serde(default)]
    size: Option<String>,
    /// Inside diameter (mm), instead of a size.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    diameter: Option<f64>,
    /// Inside circumference (mm), instead of a size.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    circumference: Option<f64>,
}

#[derive(Deserialize, JsonSchema)]
struct RingParams {
    /// Feature name (default `Ring1`…).
    #[serde(default)]
    name: Option<String>,
    #[serde(flatten)]
    size: RingSizeParams,
    /// Width along the finger (mm or expression, default 2.5 mm).
    #[serde(default)]
    width: Option<serde_json::Value>,
    /// Radial thickness (mm or expression, default 1.8 mm).
    #[serde(default)]
    thickness: Option<serde_json::Value>,
    /// `flat`, `half_round` (default), `comfort`.
    #[serde(default)]
    profile: Option<String>,
    /// Metal (default `gold-18k-yellow`).
    #[serde(default)]
    material: Option<String>,
    /// Shoulders: width at the top, under the head (mm; default the band width). The
    /// band widens smoothly from the bottom to the top.
    #[serde(default)]
    top_width: Option<serde_json::Value>,
    /// Shoulders: thickness at the top (mm; default the band thickness).
    #[serde(default)]
    top_thickness: Option<serde_json::Value>,
    /// Flat seat for the head on the top, its length along the band (mm; default none).
    #[serde(default)]
    seat: Option<serde_json::Value>,
    /// Cathedral arches: their height above the band beside the head (mm; default
    /// none).
    #[serde(default)]
    cathedral: Option<serde_json::Value>,
    /// Opening between the cathedral arches, where the head sits (mm, default 4).
    #[serde(default)]
    cathedral_gap: Option<serde_json::Value>,
}

fn ring_sizes(p: &RingSizeParams) -> Result<super::ring::RingSizes, OpError> {
    let bad = |key: &str, m: String| {
        OpError::Failed(Fault::new(crate::codes::RING_INVALID, m).with("key", key))
    };
    let c = match (p.circumference, p.diameter, &p.size) {
        (Some(c), _, _) => c,
        (None, Some(d), _) => d * std::f64::consts::PI,
        (None, None, Some(size)) => {
            let text = p.system.as_deref().unwrap_or("fr");
            let system = super::ring::System::parse(text)
                .ok_or_else(|| bad("system", format!("unknown ring size system `{text}`")))?;
            super::ring::circumference(system, size).ok_or_else(|| {
                bad(
                    "size",
                    format!("`{size}` is not a ring size of the `{text}` system"),
                )
            })?
        }
        (None, None, None) => {
            return Err(missing_value(
                "size",
                "give `size` (with `system`) or `diameter`",
            ));
        }
    };
    if !(30.0..=100.0).contains(&c) {
        return Err(bad(
            "size",
            format!("an inside circumference of {c:.1} mm is not a ring size"),
        ));
    }
    Ok(super::ring::sizes(c))
}

/// Rounds a computed size to 0.01 mm for the feature properties.
fn round_mm(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

// ---------------------------------------------------------------------------------
// Faire correspondre le modèle à la vraie pierre (doc 22 §3.7 et §3.8).

/// A stone named by an existing `design.gem` feature (`gem`) or described by the
/// stone arguments.
#[derive(Deserialize, JsonSchema)]
struct StoneRef {
    /// An existing stone (design.gem feature); otherwise the stone arguments below
    /// describe it.
    #[serde(default)]
    gem: Option<String>,
    #[serde(flatten)]
    stone: StoneArgs,
}

impl StoneRef {
    /// Definition and material of the stone.
    fn resolve(&self, s: &mut gustave_api::Session) -> Result<(GemSpec, Stone), OpError> {
        let Some(name) = self.gem.as_deref().filter(|g| !g.trim().is_empty()) else {
            let (spec, stone, _) = self.stone.spec()?;
            return Ok((spec, stone));
        };
        let o = s.doc.resolve(name)?;
        if o.kind != GEM_KIND {
            return Err(fail(format!("`{name}` is a {}, not a stone", o.kind)));
        }
        let id = o.id;
        let material = match o.props.get("material") {
            Some(Value::Text(t)) => t.clone(),
            _ => DEFAULT_STONE.to_string(),
        };
        s.doc.recompute(&s.features);
        let spec = match s.doc.outputs(id).and_then(|out| out.get("spec")) {
            Some(Value::Json(j)) => serde_json::from_value::<GemSpec>(j.clone()).ok(),
            _ => None,
        }
        .ok_or_else(|| fail(format!("the stone `{name}` is in error: fix it first")))?;
        let stone =
            stone(&material).ok_or_else(|| fail(crate::material::unknown_material(&material)))?;
        Ok((spec, stone))
    }
}

#[derive(Deserialize, JsonSchema)]
struct FitOutlineParams {
    #[serde(flatten)]
    stone: StoneRef,
    /// Points on the edge of the stone seen from above (mm, any frame: a calibrated
    /// photo), at least 4; 6 to 12 spread around the stone are best.
    points: Vec<[f64; 2]>,
}

#[derive(Serialize, JsonSchema)]
struct FitOutlineResult {
    /// The fit.
    #[serde(flatten)]
    fit: super::fit::OutlineFit,
    /// Stone parameters to apply (`length`, `width`, `shoulders`, `ends`,
    /// `asymmetry`).
    apply: serde_json::Value,
}

#[derive(Deserialize, JsonSchema)]
struct FitProfileParams {
    #[serde(flatten)]
    stone: StoneRef,
    /// Points on the silhouette of the stone seen from the side (mm, table up), at
    /// least 4.
    points: Vec<[f64; 2]>,
    /// The photo looks along the length (the silhouette spans the width) instead of
    /// across it.
    #[serde(default)]
    across: bool,
}

#[derive(Serialize, JsonSchema)]
struct FitProfileResult {
    /// The fit.
    #[serde(flatten)]
    fit: super::fit::ProfileFit,
    /// Stone parameters to apply (angles or heights, girdle).
    apply: serde_json::Value,
}

#[derive(Deserialize, JsonSchema)]
struct PrintParams {
    #[serde(flatten)]
    stone: StoneRef,
    /// File to write: `.pdf` or `.svg` (A4, real size).
    path: String,
    /// Magnification of the enlarged view (default: 10, 5, 4, 3 or 2, the largest
    /// that fits).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    magnify: Option<f64>,
    /// Language of the texts: `fr` (default) or `en`.
    #[serde(default)]
    lang: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct PrintResult {
    /// File written (nothing is written in a dry run).
    path: String,
    /// `pdf` or `svg`.
    format: String,
    /// Paper size (mm).
    paper_mm: [f64; 2],
    /// Size of the file (bytes).
    bytes: usize,
}

#[derive(Deserialize, JsonSchema)]
struct TargetParams {
    /// File to write: `.pdf` or `.svg` (A4, real size).
    path: String,
    /// Language: `fr` (default) or `en`.
    #[serde(default)]
    lang: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct Print3dParams {
    #[serde(flatten)]
    stone: StoneRef,
    /// File to write (`.stl`).
    path: String,
    /// `stone` (the stone alone, enlarged `scale` times, table on the bed), `gauge`
    /// (plates pierced by the outline, one per offset) or `profile` (plate with a
    /// notch of the side silhouette, to check the depth).
    #[serde(default)]
    kind: Option<String>,
    /// Enlargement of `stone` (1 to 10, default 1).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    scale: Option<f64>,
    /// Clearance added to the outline of a gauge (mm, default 0.1: printers make
    /// holes smaller).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    clearance: Option<f64>,
    /// Plate thickness (mm, default 1.2 for a gauge, 1.6 for a profile).
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    thickness: Option<f64>,
    /// Gauge offsets (mm, default −0.2, −0.1, 0, 0.1, 0.2: five plates, the tightest
    /// marked by a stud).
    #[serde(default)]
    offsets: Option<Vec<f64>>,
    /// Profile across the width instead of along the length.
    #[serde(default)]
    across: bool,
}

#[derive(Serialize, JsonSchema)]
struct Print3dResult {
    /// File written (nothing in a dry run).
    path: String,
    /// What was made.
    kind: String,
    /// Triangles.
    triangles: usize,
    /// Size of the print (mm).
    size_mm: [f64; 3],
}

fn lang_fr(l: &Option<String>) -> bool {
    !matches!(
        l.as_deref().map(str::trim),
        Some("en") | Some("EN") | Some("En")
    )
}

/// Title and data lines of the sheet of a stone.
fn sheet_texts(
    spec: &GemSpec,
    stone: &Stone,
    measured: Option<f64>,
    fr: bool,
) -> (String, Vec<String>) {
    let f = |x: f64, d: usize| {
        let t = format!("{x:.d$}");
        if fr { t.replace('.', ",") } else { t }
    };
    let info = spec.cut.info();
    let name = if fr { info.name_fr } else { info.name_en };
    let title = format!("{name} {} × {} mm", f(spec.length, 2), f(spec.width, 2));
    let mut lines = Vec::new();
    if let Ok(e) = estimate_with(spec, stone, None) {
        let d = e.dimensions;
        lines.push(if fr {
            format!(
                "Profondeur {} mm ({} %), couronne {} mm, rondiste {} mm, pavillon {} mm, table {} mm",
                f(d.depth_mm, 2),
                f(d.depth_pct, 1),
                f(d.crown_height_mm, 2),
                f(d.girdle_mm, 2),
                f(d.pavilion_depth_mm, 2),
                f(d.table_mm, 2)
            )
        } else {
            format!(
                "Depth {} mm ({} %), crown {} mm, girdle {} mm, pavilion {} mm, table {} mm",
                f(d.depth_mm, 2),
                f(d.depth_pct, 1),
                f(d.crown_height_mm, 2),
                f(d.girdle_mm, 2),
                f(d.pavilion_depth_mm, 2),
                f(d.table_mm, 2)
            )
        });
        // Noms français de la matière, de la disposition et de la qualité (doc 23,
        // E-25) ; poids pesé et écart (E-28).
        let material = if fr {
            super::stones::name_fr(stone.id).to_string()
        } else {
            stone.name.to_string()
        };
        lines.push(if fr {
            format!(
                "Poids du modèle {} ct ({material}) ; formule du commerce {} ct",
                f(e.carats_model, 3),
                e.carats_trade.map_or("—".into(), |t| f(t, 3))
            )
        } else {
            format!(
                "Model weight {} ct ({material}); trade formula {} ct",
                f(e.carats_model, 3),
                e.carats_trade.map_or("—".into(), |t| f(t, 3))
            )
        });
        if let Some(m) = measured.filter(|m| *m > 0.0) {
            let gap = 100.0 * (e.carats_model / m - 1.0);
            lines.push(if fr {
                format!(
                    "Poids pesé {} ct ; écart du modèle {}{} %",
                    f(m, 3),
                    if gap >= 0.0 { "+" } else { "−" },
                    f(gap.abs(), 1)
                )
            } else {
                format!(
                    "Weighed {} ct; model {}{} %",
                    f(m, 3),
                    if gap >= 0.0 { "+" } else { "−" },
                    f(gap.abs(), 1)
                )
            });
        }
        let sh = spec.shape();
        lines.push(if fr {
            format!(
                "Épaules {}, extrémités {}, asymétrie {}, {} principales de pavillon ({}), bombé {}°, qualité {}",
                f(sh.shoulders, 2),
                f(sh.ends, 2),
                f(sh.asymmetry, 2),
                sh.pavilion_mains,
                match sh.pavilion {
                    PavilionStyle::Step => "à gradins",
                    _ => "brillant",
                },
                f(sh.bulge_deg, 1),
                match spec.quality {
                    Quality::Commercial => "commerciale",
                    _ => "bien taillée",
                }
            )
        } else {
            format!(
                "Shoulders {}, ends {}, asymmetry {}, {} pavilion mains ({}), bulge {}°, quality {}",
                f(sh.shoulders, 2),
                f(sh.ends, 2),
                f(sh.asymmetry, 2),
                sh.pavilion_mains,
                sh.pavilion.id(),
                f(sh.bulge_deg, 1),
                spec.quality.id()
            )
        });
    }
    (title, lines)
}

fn sheet_bytes(
    sheet: &super::compare::Sheet,
    path: &str,
) -> Result<(Vec<u8>, &'static str), OpError> {
    let ext = std::path::Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "pdf" => Ok((super::compare::to_pdf(sheet), "pdf")),
        "svg" => Ok((super::compare::to_svg(sheet).into_bytes(), "svg")),
        _ => Err(fail(format!("`{path}`: write a .pdf or a .svg file"))),
    }
}

fn register_compare(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.gem.fit_outline",
        "Fit the outline of a stone to points clicked on a photo",
        "Fits the outline of the model (length, width, shoulders, ends of an oval, \
         asymmetry of a pear or an oval, angle and centre) by least squares to points on \
         the edge of the real stone seen from above, in mm (a photo calibrated on a ruler, \
         mm paper or the Gustave target). The shape parameters are pulled gently towards \
         the cut's defaults, so few points keep them. Gives the signed distance of every \
         point (mm, positive outside), the largest and mean distance, the fitted outline \
         and the parameters to apply to the stone. Nothing is changed.",
        Risk::Read,
        vec![(
            "An oval from 8 points",
            json!({"cut": "oval", "length": 7, "width": 5, "points": [[3.6,0],[2.6,1.9],[0,2.55],[-2.6,1.9],[-3.6,0],[-2.6,-1.9],[0,-2.55],[2.6,-1.9]]}),
        )],
        |s, p: FitOutlineParams| {
            let (spec, _) = p.stone.resolve(s)?;
            let fit = super::fit::fit_outline(&spec, &p.points)
                .ok_or_else(|| gem_fault("points", "give at least 4 finite points"))?;
            let mut apply = serde_json::Map::new();
            apply.insert("length".into(), json!(round_mm(fit.length)));
            apply.insert("width".into(), json!(round_mm(fit.width)));
            for (k, v) in [
                ("shoulders", fit.shoulders),
                ("ends", fit.ends),
                ("asymmetry", fit.asymmetry),
            ] {
                if let Some(v) = v {
                    apply.insert(k.into(), json!((v * 100.0).round() / 100.0));
                }
            }
            Ok(FitOutlineResult {
                fit,
                apply: serde_json::Value::Object(apply),
            })
        },
    ));

    r.register(TypedOp::new(
        "design.gem.fit_profile",
        "Fit the crown and pavilion of a stone to a side photo",
        "Fits the crown and pavilion of the model (angles of a brilliant, heights of a step \
         cut or a cabochon) and its girdle by least squares to points on the silhouette of \
         the real stone seen from the side, table up, in mm. The plan size stays the \
         stone's. Gives the distances, the fitted depth and the parameters to apply. \
         Nothing is changed.",
        Risk::Read,
        vec![(
            "Profile of an oval along its length",
            json!({"cut": "oval", "length": 7, "width": 5, "points": [[-3.5,0],[-2,0.6],[0,0.75],[2,0.6],[3.5,0],[2,-1.4],[0,-2.4],[-2,-1.4]]}),
        )],
        |s, p: FitProfileParams| {
            let (spec, _) = p.stone.resolve(s)?;
            let fit = super::fit::fit_profile(&spec, &p.points, p.across)
                .ok_or_else(|| gem_fault("points", "give at least 4 finite points"))?;
            let r1 = |v: f64| (v * 10.0).round() / 10.0;
            let mut apply = serde_json::Map::new();
            for (k, v) in [
                ("crown_angle", fit.crown_angle),
                ("pavilion_angle", fit.pavilion_angle),
                ("crown_height_pct", fit.crown_height_pct),
                ("pavilion_depth_pct", fit.pavilion_depth_pct),
                ("girdle_pct", Some(fit.girdle_pct)),
            ] {
                if let Some(v) = v {
                    apply.insert(k.into(), json!(r1(v)));
                }
            }
            Ok(FitProfileResult {
                fit,
                apply: serde_json::Value::Object(apply),
            })
        },
    ));

    r.register(TypedOp::new(
        "design.gem.print",
        "Print a stone at 1:1 to compare it with the real one (PDF or SVG)",
        "Writes an A4 sheet at real size (`.pdf` or `.svg`): the stone seen from above, \
         from the front and from the side (outline, visible facet edges, pavilion edges \
         dashed on the top view), its dimensions and weight, a scale check (10 mm square, \
         50 mm ruler) to make sure the printer did not scale the page, the top view \
         enlarged (×2 to ×10) to compare with a loupe, and a gauge card (the outline at \
         −0.2 … +0.2 mm, to cut out). Lay the stone on the sheet. Print at 100 %. The \
         stone is an existing `gem` or is described by the stone arguments.",
        Risk::Write,
        vec![
            (
                "Sheet of a stone of the part",
                json!({"gem": "Gem1", "path": "ovale-1-1.pdf"}),
            ),
            (
                "A 7 × 5 oval, SVG in English",
                json!({"cut": "oval", "length": 7, "width": 5, "path": "oval.svg", "lang": "en"}),
            ),
        ],
        |s, p: PrintParams| {
            let (spec, stone) = p.stone.resolve(s)?;
            let g = spec.build().map_err(|e| gem_fault(e.key, e.message))?;
            let fr = lang_fr(&p.lang);
            let measured = p.stone.stone.measures.carats_measured.or_else(|| {
                let name = p.stone.gem.as_deref()?;
                match s.doc.by_name(name)?.props.get("carats_measured")? {
                    Value::Real(x) => Some(*x),
                    Value::Int(i) => Some(*i as f64),
                    _ => None,
                }
            });
            let (title, lines) = sheet_texts(&spec, &stone, measured, fr);
            if let Some(k) = p.magnify
                && !(1.0..=20.0).contains(&k)
            {
                return Err(gem_fault(
                    "magnify",
                    "the magnification is between 1 and 20",
                ));
            }
            let sheet = super::compare::stone_sheet(&g, &title, &lines, p.magnify, fr);
            let (bytes, format) = sheet_bytes(&sheet, &p.path)?;
            if !s.dry_run {
                std::fs::write(&p.path, &bytes).map_err(|e| fail(format!("{}: {e}", p.path)))?;
            }
            Ok(PrintResult {
                path: p.path.clone(),
                format: format.into(),
                paper_mm: [sheet.size.0, sheet.size.1],
                bytes: bytes.len(),
            })
        },
    ));

    r.register(TypedOp::new(
        "design.gem.target",
        "Print the photo target (to photograph a stone at a known scale)",
        "Writes the Gustave photo target, A4 at real size (`.pdf` or `.svg`): a black \
         20 mm square found automatically on the photo to set the scale, a light \
         millimetre grid where the stone is laid, a scale check and instructions. Print \
         at 100 %, lay the stone table up in the grid, photograph from straight above.",
        Risk::Write,
        vec![("PDF target", json!({"path": "mire.pdf"}))],
        |s, p: TargetParams| {
            let sheet = super::compare::photo_target(lang_fr(&p.lang));
            let (bytes, format) = sheet_bytes(&sheet, &p.path)?;
            if !s.dry_run {
                std::fs::write(&p.path, &bytes).map_err(|e| fail(format!("{}: {e}", p.path)))?;
            }
            Ok(PrintResult {
                path: p.path.clone(),
                format: format.into(),
                paper_mm: [sheet.size.0, sheet.size.1],
                bytes: bytes.len(),
            })
        },
    ));

    r.register(TypedOp::new(
        "design.gem.print3d",
        "3D-print a stone or a gauge to check a real stone (STL)",
        "Writes an STL to print: `stone` — the stone alone, enlarged `scale` times (×2 to \
         ×5 shows the facets), table on the bed; `gauge` — plates pierced by the exact \
         outline plus `clearance`, one per offset (default −0.2 … +0.2 mm), to try the real \
         stone in (the one it just passes is its size; the tightest plate carries a stud); \
         `profile` — a plate with a notch shaped like the side silhouette, walls straight \
         above the girdle: laid table up in it, a stone of the predicted depth has its \
         table level with the top edge. The stone is an existing `gem` or is described by \
         the stone arguments.",
        Risk::Write,
        vec![
            (
                "Gauge plates",
                json!({"gem": "Gem1", "kind": "gauge", "path": "calibres.stl"}),
            ),
            (
                "The stone ×3",
                json!({"gem": "Gem1", "kind": "stone", "scale": 3, "path": "pierre-x3.stl"}),
            ),
            (
                "Depth gauge",
                json!({"gem": "Gem1", "kind": "profile", "path": "cale.stl"}),
            ),
        ],
        |s, p: Print3dParams| {
            let (spec, _) = p.stone.resolve(s)?;
            let g = spec.build().map_err(|e| gem_fault(e.key, e.message))?;
            let kind = p
                .kind
                .as_deref()
                .unwrap_or("gauge")
                .trim()
                .to_ascii_lowercase();
            let clearance = p.clearance.unwrap_or(0.1);
            if !(-0.5..=2.0).contains(&clearance) {
                return Err(gem_fault(
                    "clearance",
                    "the clearance is between −0.5 and 2 mm",
                ));
            }
            let mesh = match kind.as_str() {
                "stone" | "pierre" => {
                    let k = p.scale.unwrap_or(1.0);
                    if !(0.5..=10.0).contains(&k) {
                        return Err(gem_fault("scale", "the scale is between 0.5 and 10"));
                    }
                    super::compare::print_stone(&g, k)
                }
                "gauge" | "gabarit" | "calibres" => {
                    let t = p.thickness.unwrap_or(1.2);
                    let offsets = p
                        .offsets
                        .clone()
                        .unwrap_or_else(|| super::compare::CARD_OFFSETS.to_vec());
                    if offsets.is_empty() || offsets.len() > 12 || !(0.4..=10.0).contains(&t) {
                        return Err(gem_fault(
                            "offsets",
                            "1 to 12 offsets and a thickness of 0.4 to 10 mm",
                        ));
                    }
                    super::compare::outline_gauges(&g, clearance, t, &offsets)
                }
                "profile" | "cale" | "profil" => {
                    let t = p.thickness.unwrap_or(1.6);
                    super::compare::profile_gauge(&g, clearance, t, p.across)
                }
                other => {
                    return Err(gem_fault(
                        "kind",
                        format!("unknown kind `{other}` (stone, gauge, profile)"),
                    ));
                }
            }
            .map_err(fail)?;
            let mut buf = Vec::new();
            kernel_api::io::write_stl_binary(&mesh, &mut buf).map_err(fail)?;
            if !s.dry_run {
                std::fs::write(&p.path, &buf).map_err(|e| fail(format!("{}: {e}", p.path)))?;
            }
            let bb = mesh.bbox();
            Ok(Print3dResult {
                path: p.path.clone(),
                kind,
                triangles: mesh.triangle_count(),
                size_mm: [
                    bb.max.x - bb.min.x,
                    bb.max.y - bb.min.y,
                    bb.max.z - bb.min.z,
                ],
            })
        },
    ));
}
