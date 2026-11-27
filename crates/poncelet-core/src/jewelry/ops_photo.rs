//! `design.gem.photo_edge`: the edge of a stone found on a photo (doc 23, A-12).
//!
//! Conception (français) : la photo est lue (PNG ou JPEG, réduite à 2000 px comme dans
//! le dialogue), l'échelle vient de la mire (carré noir de 20 mm) ou de `px_per_mm`, le
//! point de départ est donné (`seed`, un clic dans la pierre) ou trouvé (la plus grande
//! tache qui tranche sur le papier, hors carré de la mire). Les points du bord sont
//! rendus en mm, prêts pour `design.gem.fit_outline` ; avec une pierre (`gem` ou `cut`),
//! l'ajustement est fait aussitôt, avec son incertitude (E-23).

use super::{StoneRef, gem_fault, round_mm};
use crate::jewelry::photo::{EdgeFound, detect_edge, find_stone_seed, find_target_square};
use gustave_api::{OpError, Registry, Risk, TypedOp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Deserialize, JsonSchema)]
struct EdgeParams {
    /// Photo of the stone seen from above (PNG or JPEG), on the Gustave target or with
    /// `px_per_mm`.
    path: String,
    /// Scale (pixels per mm of the photo reduced to 2000 px at most); default: found
    /// from the black 20 mm square of the target.
    #[serde(default, deserialize_with = "super::de_num")]
    #[schemars(with = "Option<serde_json::Value>")]
    px_per_mm: Option<f64>,
    /// A point inside the stone (pixels of the reduced photo); default: the largest blob
    /// that stands out from the paper.
    #[serde(default)]
    seed: Option<[f64; 2]>,
    /// Rays cast from the seed (default 36, 12 to 180): one edge point per ray.
    #[serde(default)]
    rays: Option<u32>,
    /// Optional stone to fit the points to (`gem`, or `cut` with its size).
    #[serde(flatten)]
    stone: StoneRef,
}

#[derive(Serialize, JsonSchema)]
struct EdgeResult {
    /// Scale used (pixels per mm).
    px_per_mm: f64,
    /// Points on the edge (mm, Y up, origin at the seed): the `points` of
    /// design.gem.fit_outline.
    points: Vec<[f64; 2]>,
    /// The edge in pixels (rays kept, the seed, background and stone luminance).
    #[serde(flatten)]
    edge: EdgeFound,
    /// Size of the photo read (pixels, after reduction).
    size_px: [usize; 2],
    /// Fit of the stone to the points, when a stone is given.
    fit: Option<super::super::fit::OutlineFit>,
    /// Stone parameters to apply (with a fit).
    apply: Option<serde_json::Value>,
}

/// Largest side of a photo read (px), as in the dialog.
const MAX_PX: u32 = 2000;

fn edge(s: &mut gustave_api::Session, mut p: EdgeParams) -> Result<EdgeResult, OpError> {
    let bad = |m: String| gem_fault("path", m);
    let img = image::open(p.path.trim()).map_err(|e| bad(format!("unreadable photo: {e}")))?;
    let img = if img.width().max(img.height()) > MAX_PX {
        img.resize(MAX_PX, MAX_PX, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let luma = img.to_luma8();
    let (w, h) = (luma.width() as usize, luma.height() as usize);
    let raw = luma.as_raw();
    let k = match p.px_per_mm {
        Some(k) if k.is_finite() && k > 0.0 => k,
        Some(_) => return Err(gem_fault("px_per_mm", "the scale must be positive")),
        None => find_target_square(w, h, raw)
            .map(|f| f.px_per_mm)
            .ok_or_else(|| {
                gem_fault(
                    "px_per_mm",
                    "no 20 mm square of the target on the photo: give the scale (`px_per_mm`)",
                )
            })?,
    };
    let seed = match p.seed {
        Some(s) => s,
        None => find_stone_seed(w, h, raw)
            .ok_or_else(|| gem_fault("seed", "no stone found on the photo: give `seed`"))?,
    };
    let rays = p.rays.unwrap_or(36).clamp(12, 180) as usize;
    let found = detect_edge(w, h, raw, seed, rays).ok_or_else(|| {
        gem_fault(
            "seed",
            "no clear edge around this point: photograph the stone on plain paper, lit \
             evenly, or click its edge by hand",
        )
    })?;
    let points: Vec<[f64; 2]> = found
        .points_px
        .iter()
        .map(|q| [(q[0] - seed[0]) / k, -(q[1] - seed[1]) / k])
        .collect();
    let wants_fit =
        p.stone.gem.as_deref().is_some_and(|g| !g.trim().is_empty()) || p.stone.stone.cut.is_some();
    let (fit, apply) = if wants_fit {
        // Taille seule : la longueur et la largeur viennent des points.
        if p.stone.gem.is_none() && p.stone.stone.length.or(p.stone.stone.diameter).is_none() {
            let ext = |i: usize| {
                let (lo, hi) = points
                    .iter()
                    .fold((f64::MAX, f64::MIN), |(a, b), q| (a.min(q[i]), b.max(q[i])));
                hi - lo
            };
            let (a, b) = (ext(0), ext(1));
            p.stone.stone.length = Some(round_mm(a.max(b)));
            p.stone.stone.width = Some(round_mm(a.min(b)));
        }
        let (spec, _) = p.stone.resolve(s)?;
        let fit = super::super::fit::fit_outline(&spec, &points)
            .ok_or_else(|| gem_fault("points", "too few edge points to fit the stone"))?;
        let mut a = serde_json::Map::new();
        a.insert("length".into(), json!(round_mm(fit.length)));
        a.insert("width".into(), json!(round_mm(fit.width)));
        for (key, v) in [
            ("shoulders", fit.shoulders),
            ("ends", fit.ends),
            ("asymmetry", fit.asymmetry),
        ] {
            if let Some(v) = v {
                a.insert(key.into(), json!((v * 100.0).round() / 100.0));
            }
        }
        (Some(fit), Some(serde_json::Value::Object(a)))
    } else {
        (None, None)
    };
    Ok(EdgeResult {
        px_per_mm: k,
        points,
        edge: found,
        size_px: [w, h],
        fit,
        apply,
    })
}

pub(super) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.gem.photo_edge",
        "Find the edge of a stone on a photo",
        "Reads a photo of a stone seen from above (PNG or JPEG) and finds its edge: rays \
         from a point inside the stone (`seed`, else the largest blob that stands out from \
         the paper), one edge point per ray where the luminance crosses half-way between \
         the stone and the paper for the last time (a reflection on the table is crossed), \
         edges far from their neighbours dropped. The scale comes from the black 20 mm \
         square of the target, or `px_per_mm`. Gives the points in mm for \
         design.gem.fit_outline; with a stone (`gem`, or `cut`), fits it at once with its \
         uncertainty. Nothing is changed.",
        Risk::Read,
        vec![
            (
                "Edge of the stone on a target photo",
                json!({"path": "ovale.jpg"}),
            ),
            (
                "Edge and fit of an oval",
                json!({"path": "ovale.jpg", "cut": "oval"}),
            ),
        ],
        edge,
    ));
}
