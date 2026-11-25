//! `design.finding`: a pendant bail or an earring post pad (doc 23, A-15).

use super::{DEFAULT_METAL, add_object, check_material, expr_value, fail, resolve_target};
use crate::feature::Operation;
use crate::jewelry::finding::{FINDING_KIND, FindingType};
use gustave_api::{OpError, Registry, Risk, TypedOp};
use gustave_document::{Fault, Object, Value};
use schemars::JsonSchema;
use serde::Deserialize;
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
                format!("unknown finding `{text}` (bail, post)"),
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
    let name = crate::ops::new_name(s, p.name.clone(), "Finding")?;
    let label = match kind {
        FindingType::Bail => "Bail".to_string(),
        FindingType::Post => "Earring post pad".to_string(),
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
    for (key, v) in [
        ("chain", &p.chain),
        ("inside", &p.inside),
        ("wire", &p.wire),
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

pub(super) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.finding",
        "Add a finding: a pendant bail or an earring post pad",
        "Creates a `design.finding` feature, a new body or joined to `target`: a pendant \
         `bail` (a wire loop in the YZ plane, the chain running along X, its foot at `x`, \
         `y`, `z` sunk half a wire into the piece; inside diameter = widest part of the \
         `chain` or clasp + 1.75 mm, or `inside`; `wire` 1.0 mm by default, alert under \
         0.8 mm or when the clasp would not pass) or a `post` pad on the back (towards −Z) \
         with a pilot hole of the post diameter (0.8 mm by default) and twice as deep, for \
         a post soldered after casting. design.jewel.summary warns when an earring weighs \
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
