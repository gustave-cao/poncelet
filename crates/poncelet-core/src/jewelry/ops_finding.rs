//! `design.finding`: a pendant bail or an earring post pad (doc 23, A-15).

use super::{DEFAULT_METAL, add_object, check_material, expr_value, fail, resolve_target};
use crate::feature::Operation;
use crate::jewelry::finding::{FINDING_KIND, FindingType};
use gustave_api::{OpError, Registry, Risk, TypedOp};
use gustave_document::{Fault, Object, Value};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Deserialize, JsonSchema)]
struct FindingParams {
    /// Feature name (default `Finding1`…).
    #[serde(default)]
    name: Option<String>,
    /// `bail` (default: a pendant bail) or `post` (pad and pilot hole for an earring
    /// post soldered after casting).
    #[serde(default, rename = "type")]
    kind: Option<String>,
    /// Bail: widest part of the chain or of its clasp (mm); the inside diameter is
    /// this plus 1.75 mm.
    #[serde(default)]
    chain: Option<serde_json::Value>,
    /// Bail: inside diameter (mm), instead of `chain`. Post: diameter of the post (mm,
    /// default 0.8).
    #[serde(default)]
    inside: Option<serde_json::Value>,
    /// Bail: wire diameter (mm, default 1.0).
    #[serde(default)]
    wire: Option<serde_json::Value>,
    /// Sprue: length (mm, default 6).
    #[serde(default)]
    length: Option<serde_json::Value>,
    /// Sprue: direction from the piece (default −Z).
    #[serde(default)]
    dx: Option<serde_json::Value>,
    /// See `dx`.
    #[serde(default)]
    dy: Option<serde_json::Value>,
    /// See `dx`.
    #[serde(default)]
    dz: Option<serde_json::Value>,
    /// Foot of the bail, or centre of the post pad on the back (mm).
    #[serde(default)]
    x: Option<serde_json::Value>,
    /// See `x`.
    #[serde(default)]
    y: Option<serde_json::Value>,
    /// See `x`.
    #[serde(default)]
    z: Option<serde_json::Value>,
    /// Body to join (default: a new body).
    #[serde(default)]
    target: Option<String>,
    /// Metal of a new body (default `gold-18k-yellow`).
    #[serde(default)]
    material: Option<String>,
}

fn create(
    s: &mut gustave_api::Session,
    p: FindingParams,
) -> Result<crate::ops::FeatureCreated, OpError> {
    let text = p.kind.clone().unwrap_or_else(|| "bail".into());
    let kind = FindingType::parse(&text).ok_or_else(|| {
        OpError::Failed(
            Fault::new(
                crate::codes::SETTING_INVALID,
                format!("unknown finding `{text}` (bail, post, sprue)"),
            )
            .with("key", "type"),
        )
    })?;
    check_material(&p.material)?;
    let op = if p.target.is_some() {
        Operation::Join
    } else {
        Operation::New
    };
    let target = resolve_target(&s.doc, op, p.target.as_deref(), None)?;
    let name = crate::ops::new_name(
        s,
        p.name.clone(),
        if kind == FindingType::Sprue {
            "Sprue"
        } else {
            "Finding"
        },
    )?;
    let label = match kind {
        FindingType::Bail => "Bail".to_string(),
        FindingType::Post => "Earring post pad".to_string(),
        FindingType::Sprue => "Sprue".to_string(),
    };
    let mut o = Object::new(FINDING_KIND, name)
        .with("type", Value::Text(kind.id().into()))
        .with("operation", Value::Text(op.as_str().into()));
    if let Some(t) = target {
        o = o.with("target", Value::Ref(t));
    } else {
        o = o.with(
            "material",
            Value::Text(p.material.clone().unwrap_or_else(|| DEFAULT_METAL.into())),
        );
    }
    for (key, v) in [("dx", &p.dx), ("dy", &p.dy), ("dz", &p.dz)] {
        if let Some(v) = v {
            o = o.with(key, expr_value(v, key, "mm")?);
        }
    }
    for (key, v) in [
        ("chain", &p.chain),
        ("inside", &p.inside),
        ("wire", &p.wire),
        ("length", &p.length),
        ("x", &p.x),
        ("y", &p.y),
        ("z", &p.z),
    ] {
        if let Some(v) = v {
            o = o.with(key, expr_value(v, key, "mm")?);
        }
    }
    if kind == FindingType::Post && p.chain.is_some() {
        return Err(fail("`chain` is for a bail"));
    }
    add_object(s, o, label)
}

#[derive(Deserialize, JsonSchema)]
struct SprueParams {
    /// Metal body to sprue (default: the only metal body of the part).
    #[serde(default)]
    body: Option<String>,
    /// Section of the sprue, % of the section of the piece where it joins (70 to 150,
    /// default 100).
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    section_pct: Option<f64>,
    /// Length (mm, default 6).
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    length: Option<f64>,
    /// Sprue diameter at the piece (mm), instead of `section_pct`.
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    diameter: Option<f64>,
}

#[derive(Serialize, JsonSchema)]
struct SprueResult {
    /// Sprue feature created.
    name: String,
    /// Body it joins.
    body: String,
    /// Attachment point (mm) and direction.
    at: [f64; 3],
    /// See `at`.
    direction: [f64; 3],
    /// Thickness of the piece there (mm, along the direction).
    thickness_mm: f64,
    /// Estimated section of the piece there (mm²: thickness × narrowest width).
    section_mm2: f64,
    /// Diameter at the piece and at the far end (mm).
    diameter_mm: f64,
    /// See `diameter_mm`.
    end_diameter_mm: f64,
    /// Length (mm).
    length_mm: f64,
    /// `service_refuses` (casting services refuse sprues: remove it before sending the
    /// file), `section_low` / `section_high` (outside 70 to 150 %).
    notes: Vec<String>,
}

/// Thickest place of a closed mesh: `(point, outward normal, thickness, section)`.
fn thickest(mesh: &kernel_api::Mesh) -> Option<([f64; 3], [f64; 3], f64, f64)> {
    use crate::jewelry::inspect::Bvh;
    use kernel_api::gustave_math::Vec3;
    let bvh = Bvh::new(mesh);
    let n = mesh.triangle_count();
    let stride = (n / 3000).max(1);
    let mut best: Option<([f64; 3], [f64; 3], f64, f64)> = None;
    for i in (0..n).step_by(stride) {
        let [a, b, c] = mesh.triangle(i);
        let Some(nn) = (b - a).cross(c - a).normalized() else {
            continue;
        };
        let centre = kernel_api::gustave_math::Point3::new(
            (a.x + b.x + c.x) / 3.0,
            (a.y + b.y + c.y) / 3.0,
            (a.z + b.z + c.z) / 3.0,
        );
        let o = centre - nn * 1e-4;
        let Some(t) = bvh.first_hit(o, -nn, 50.0) else {
            continue;
        };
        let mid = centre - nn * (t / 2.0);
        let e1 = nn
            .cross(if nn.z.abs() < 0.9 { Vec3::Z } else { Vec3::X })
            .normalized()?;
        let e2 = nn.cross(e1);
        let chord = (0..4)
            .map(|k| {
                let a = std::f64::consts::PI * k as f64 / 4.0;
                let d = e1 * a.cos() + e2 * a.sin();
                let f = bvh.first_hit(mid, d, 50.0).unwrap_or(50.0);
                let g = bvh.first_hit(mid, -d, 50.0).unwrap_or(50.0);
                f + g
            })
            .fold(f64::INFINITY, f64::min);
        let section = t * chord.min(50.0);
        if best.is_none_or(|b| section > b.3) {
            best = Some((
                [centre.x, centre.y, centre.z],
                [nn.x, nn.y, nn.z],
                t,
                section,
            ));
        }
    }
    best
}

fn sprue(s: &mut gustave_api::Session, p: SprueParams) -> Result<SprueResult, OpError> {
    use crate::jewelry::finding::{SPRUE_LENGTH, SPRUE_SECTION_PCT, SPRUE_TAPER};
    crate::ops::recompute(s);
    let metal: Vec<String> = crate::body::bodies(&s.doc)
        .into_iter()
        .filter(|b| !crate::jewelry::casting::is_stone_body(s, b))
        .map(|b| b.name)
        .collect();
    let body = match &p.body {
        Some(b) => crate::find_body(&s.doc, b).map_err(fail)?.name,
        None => match metal.as_slice() {
            [one] => one.clone(),
            _ => {
                return Err(OpError::Failed(
                    Fault::new(
                        crate::codes::SETTING_INVALID,
                        "give the metal body to sprue (`body`): the part has none or several",
                    )
                    .with("key", "body"),
                ));
            }
        },
    };
    let b = crate::find_body(&s.doc, &body).map_err(fail)?;
    let tip = b
        .tip_id()
        .ok_or_else(|| fail(format!("`{body}` has no geometry")))?;
    let mesh = crate::ops::shape(s, tip)?.solid.mesh().clone();
    let (at, dir, t, section) =
        thickest(&mesh).ok_or_else(|| fail(format!("`{body}` has no thickness to measure")))?;
    let pct = p.section_pct.unwrap_or(SPRUE_SECTION_PCT.1);
    let mut notes = vec!["service_refuses".to_string()];
    if pct < SPRUE_SECTION_PCT.0 {
        notes.push("section_low".into());
    }
    if pct > SPRUE_SECTION_PCT.2 {
        notes.push("section_high".into());
    }
    let d = p
        .diameter
        .unwrap_or_else(|| (4.0 * section * pct / 100.0 / std::f64::consts::PI).sqrt());
    let d = (d * 100.0).round() / 100.0;
    let length = p.length.unwrap_or(SPRUE_LENGTH);
    let r3 = |x: f64| (x * 1000.0).round() / 1000.0;
    let params: FindingParams = serde_json::from_value(json!({
        "type": "sprue",
        "target": body,
        "inside": d,
        "length": length,
        "x": r3(at[0]), "y": r3(at[1]), "z": r3(at[2]),
        "dx": r3(dir[0]), "dy": r3(dir[1]), "dz": r3(dir[2]),
    }))
    .map_err(fail)?;
    let c = create(s, params)?;
    Ok(SprueResult {
        name: c.name,
        body,
        at,
        direction: dir,
        thickness_mm: t,
        section_mm2: section,
        diameter_mm: d,
        end_diameter_mm: d * SPRUE_TAPER,
        length_mm: length,
        notes,
    })
}

pub(super) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.casting.sprue",
        "Add a casting sprue on the thickest part",
        "For casting yourself: finds the thickest part of a metal `body` (largest \
         section: thickness × narrowest width) and joins a straight tapered sprue there, \
         along the outward normal: section `section_pct` % of the piece's (70 to 150, \
         default 100, E. Bell on Ganoksin), 1.1 times wider at the far end, `length` \
         6 mm by default. Creates a `design.finding` of type `sprue`, editable and \
         removable. Casting services refuse sprues: remove it before sending the file.",
        Risk::Write,
        vec![
            ("Sprue the only body", json!({})),
            (
                "A thinner, longer sprue",
                json!({"section_pct": 80, "length": 8}),
            ),
        ],
        sprue,
    ));
    r.register(TypedOp::new(
        "design.finding",
        "Add a finding: a pendant bail or an earring post pad",
        "Creates a `design.finding` feature, a new body or joined to `target`: a pendant \
         `bail` (a wire loop in the YZ plane, the chain running along X, its foot at `x`, \
         `y`, `z` sunk half a wire into the piece; inside diameter = widest part of the \
         `chain` or clasp + 1.75 mm, or `inside`; `wire` 1.0 mm by default, alert under \
         0.8 mm or when the clasp would not pass) or a `post` pad on the back (towards −Z) \
         with a pilot hole of the post diameter (0.8 mm by default) and twice as deep, for \
         a post soldered after casting, or a casting `sprue` (straight, tapered 1.1:1, \
         from `x`, `y`, `z` along `dx`, `dy`, `dz`, diameter `inside` at the piece, \
         `length`; see design.casting.sprue to place it on the thickest part). \
         design.jewel.summary warns when an earring weighs \
         more than 4 g.",
        Risk::Write,
        vec![
            (
                "A bail for a 2.5 mm chain",
                json!({"type": "bail", "chain": 2.5, "y": 10, "target": "Pendant"}),
            ),
            (
                "A post pad on the back of an earring",
                json!({"type": "post", "x": 5, "y": 5, "target": "Earring"}),
            ),
        ],
        create,
    ));
}
