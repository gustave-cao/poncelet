//! `design.gem.render`: a stone seen from above, traced through its facets (doc 23,
//! A-18, limited version: the stone only, see [`crate::jewelry::render`]).

use super::fail;
use crate::jewelry::GEM_KIND;
use crate::jewelry::gem::GemSpec;
use crate::jewelry::render::{Rendered, render_spec};
use gustave_api::{OpError, Registry, Risk, Session, TypedOp};
use gustave_document::{Fault, Value};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Deserialize, JsonSchema)]
struct RenderParams {
    /// Stone (`design.gem` feature; default: the only stone of the part).
    #[serde(default)]
    gem: Option<String>,
    /// Width of the picture (pixels, 64 to 1200, default 400).
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    size: Option<f64>,
    /// Write the picture (`.png`).
    #[serde(default)]
    path: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct RenderResult {
    /// Stone rendered.
    gem: String,
    /// Its material.
    material: String,
    /// What the picture measured.
    #[serde(flatten)]
    rendered: Rendered,
    /// File written.
    path: Option<String>,
}

/// Spec and material of a `design.gem` feature (its evaluated `spec` output).
pub(crate) fn gem_spec(s: &Session, name: &str) -> Option<(GemSpec, String)> {
    let o = s.doc.by_name(name).filter(|o| o.kind == GEM_KIND)?;
    let out = s.doc.outputs(o.id)?;
    let spec: GemSpec = match out.get("spec")? {
        Value::Json(j) => serde_json::from_value(j.clone()).ok()?,
        _ => return None,
    };
    let material = match o.props.get("material") {
        Some(Value::Text(t)) => t.clone(),
        _ => super::DEFAULT_STONE.to_string(),
    };
    Some((spec, material))
}

fn run(s: &mut Session, p: RenderParams) -> Result<RenderResult, OpError> {
    crate::ops::recompute(s);
    let name = match &p.gem {
        Some(g) => g.clone(),
        None => {
            let gems: Vec<String> = s
                .doc
                .objects()
                .filter(|o| o.kind == GEM_KIND)
                .map(|o| o.name.clone())
                .collect();
            match gems.as_slice() {
                [one] => one.clone(),
                _ => {
                    return Err(OpError::Failed(
                        Fault::new(
                            crate::codes::GEM_INVALID,
                            "give the stone (`gem`): the part has none or several",
                        )
                        .with("key", "gem"),
                    ));
                }
            }
        }
    };
    let (spec, material) = gem_spec(s, &name).ok_or_else(|| {
        OpError::Failed(
            Fault::new(
                crate::codes::GEM_INVALID,
                format!("`{name}` is not a stone"),
            )
            .with("key", "gem"),
        )
    })?;
    let px = p.size.unwrap_or(400.0).clamp(64.0, 1200.0) as u32;
    let rendered = render_spec(&spec, &material, px).map_err(fail)?;
    if let Some(path) = &p.path {
        if !path.to_ascii_lowercase().ends_with(".png") {
            return Err(fail(format!("`{path}`: write a .png file")));
        }
        if !s.dry_run {
            let img =
                image::RgbImage::from_raw(rendered.size[0], rendered.size[1], rendered.rgb.clone())
                    .ok_or_else(|| fail("bad picture size"))?;
            img.save(path).map_err(|e| fail(format!("{path}: {e}")))?;
        }
    }
    Ok(RenderResult {
        gem: name,
        material,
        rendered,
        path: p.path,
    })
}

pub(super) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.gem.render",
        "See a stone sparkle: a face-up picture traced through its facets",
        "Traces light through a design.gem seen from above (table up) with its \
         refractive index and dispersion (three wavelengths; one when the dispersion of \
         the material is unknown): refraction, total internal reflection and Fresnel \
         reflection. Gives `light_return` (share of the light entering from the top that \
         leaves through the crown), `leakage` (share leaving through the pavilion: a window or a \
         dark centre) and `surface_reflection`, which depend on no lighting. The \
         picture (`path`, .png) is lit by a clear sky with a dark cone round the eye \
         and a black ground: a chosen studio, not a measurement. The metal is not \
         rendered. Nothing in the part changes.",
        Risk::Read,
        vec![
            ("The only stone", json!({})),
            (
                "A picture of Gem2",
                json!({"gem": "Gem2", "path": "gem2.png", "size": 600}),
            ),
        ],
        run,
    ));
}
