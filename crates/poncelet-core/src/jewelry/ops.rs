//! `design.gem*` and `design.setting` operations.

use super::cut::{Cut, CutInfo, catalogue, unknown_cut};
use super::estimate::{Calibrated, Estimate, calibrated, estimate, size_for_carats};
use super::feature::{DEFAULT_METAL, GEM_KIND, RING_KIND, SETTING_KIND};
use super::gem::GemSpec;
use super::setting::{STYLES, State, Style};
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
fn de_num<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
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
        self.proportions.apply(&mut spec);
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
    /// Measured total depth (mm), if known: the estimate uses it instead of the
    /// default proportions.
    #[serde(default, deserialize_with = "de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    depth: Option<f64>,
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
struct GemParams {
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
}

#[derive(Deserialize, JsonSchema)]
struct SettingOpParams {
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
    /// Prong diameter (mm; default 13 % of the stone width, 0.6 to 1.3 mm).
    #[serde(default)]
    prong_diameter: Option<serde_json::Value>,
    /// Wall thickness of a bezel, rails, plate or jaws (mm).
    #[serde(default)]
    wall: Option<serde_json::Value>,
    /// Height of a bezel above the girdle, overlap of channel rails (mm).
    #[serde(default)]
    lip: Option<serde_json::Value>,
    /// Clearance between stone and metal (mm, default 0.05).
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

/// Registers the jewellery operations.
pub(crate) fn register(r: &mut Registry) {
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
            let e = estimate(&spec, &stone, p.depth).map_err(|e| gem_fault(e.key, e.message))?;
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
        |s, p: GemParams| {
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
                o = o.with("width", expr_value(&json!(round_mm(spec.width)), "width", "mm")?);
            }
            if spec.cut == Cut::TaperedBaguette {
                o = o.with("width2", expr_value(&json!(round_mm(spec.width2)), "width2", "mm")?);
            }
            for (k, v) in p.stone.proportions.props() {
                o = o.with(k, v);
            }
            let place = PlacementArgs {
                plane: &p.plane,
                plane_offset: &p.plane_offset,
                face: &p.face,
                body: &p.body,
            };
            o = crate::feature_ops::placement_props(s, o, &place, None)?;
            for (key, v, unit) in [("x", &p.x, "mm"), ("y", &p.y, "mm"), ("angle", &p.angle, "deg")] {
                if let Some(v) = v {
                    o = o.with(key, expr_value(v, key, unit)?);
                }
            }
            if p.flip {
                o = o.with("flip", Value::Bool(true));
            }
            add_object(s, o, label)
        },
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
            for (key, v) in [
                ("prong_diameter", &p.prong_diameter),
                ("wall", &p.wall),
                ("lip", &p.lip),
                ("clearance", &p.clearance),
                ("allowance", &p.allowance),
            ] {
                if let Some(v) = v {
                    o = o.with(key, expr_value(v, key, "mm")?);
                }
            }
            add_object(s, o, label)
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
         the band, to pose a stone and its setting.",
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
            for (key, v) in [("width", &p.width), ("thickness", &p.thickness)] {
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
