//! Face-up picture of a stone traced through its facets (doc 23, A-18, limited version).
//!
//! Conception (français) : le rendu réaliste de toute la pièce demanderait un moteur de
//! rendu (chantier hors bijouterie). Ce module fait ce qui sert à juger une **pierre** :
//! une vue de dessus calculée en suivant la lumière dans la pierre, d'après son indice
//! et sa dispersion, et deux mesures physiques qui ne dépendent d'aucun éclairage :
//! - la **lumière rendue** : part de la lumière entrée par le dessus qui ressort par la
//!   couronne (une face tournée vers le haut) ;
//! - la **fuite** : part qui ressort par le pavillon ; un pavillon trop
//!   plat ou trop creux « fuit » (fenêtre, extinction).
//!
//! Physique : réfraction de Snell-Descartes, réflexion totale, part réfléchie de Fresnel
//! (lumière non polarisée), trois longueurs d'onde (rouge, vert, bleu) dont les indices
//! s'écartent de ± la moitié de la dispersion B–G autour de l'indice typique
//! (approximation linéaire [EST]). La dispersion vient de [`dispersion`] (Wikipedia et
//! 24carat.co.uk, `PROVENANCE.md`, « Phase 3 ») ; sans valeur, une seule longueur d'onde.
//!
//! L'éclairage de l'image est un choix [EST], pas une mesure : ciel clair au-dessus de
//! l'horizon, sauf un cône sombre de 15° autour de l'œil (la tête de l'observateur,
//! comme dans les visionneuses de bijoutier), fond noir en dessous. Le métal n'est pas
//! rendu.

use super::inspect::Bvh;
use kernel_api::Mesh;
use kernel_api::gustave_math::{Point3, Vec3};
use serde::Serialize;

/// Dispersion (B–G interval, 686.7 to 430.8 nm) of the gem materials that have one.
pub fn dispersion(stone: &str) -> Option<f64> {
    Some(match stone {
        "diamond" => 0.044,
        "corundum" => 0.018,
        "emerald" | "aquamarine" | "morganite" => 0.014,
        "spinel" => 0.020,
        "garnet-pyrope" => 0.022,
        "garnet-almandine" => 0.027,
        "tsavorite" => 0.020,
        "cubic-zirconia" => 0.060,
        "moissanite" => 0.104,
        "quartz" => 0.013,
        "topaz" => 0.014,
        "tourmaline" => 0.017,
        "peridot" => 0.020,
        _ => return None,
    })
}

/// Half-angle of the dark cone round the eye (degrees, [EST]).
const HEAD_DEG: f64 = 15.0;
/// Brightness of the observer's head (0 to 1, [EST]).
const HEAD_LIGHT: f64 = 0.12;
/// Traced paths below this weight are dropped.
const MIN_WEIGHT: f64 = 0.004;
/// Bounces followed inside the stone.
const MAX_DEPTH: usize = 14;

/// What a picture measured.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Rendered {
    /// Width and height (pixels).
    pub size: [u32; 2],
    /// RGB pixels, row by row from the top (the stone seen from above, +X to the right).
    #[serde(skip)]
    pub rgb: Vec<u8>,
    /// Share of the light entering through the top that leaves through the crown (0 to 1).
    pub light_return: f64,
    /// Share that leaves through the pavilion (0 to 1).
    pub leakage: f64,
    /// Share reflected off the top at once (0 to 1).
    pub surface_reflection: f64,
    /// Refractive indices traced (red, green, blue).
    pub indices: [f64; 3],
    /// Dispersion used (`None`: unknown, one wavelength).
    pub dispersion: Option<f64>,
}

fn refract(d: Vec3, n: Vec3, eta: f64) -> Option<Vec3> {
    // `n` face au rayon (d·n < 0), eta = n1 / n2.
    let cos_i = -d.dot(n);
    let k = 1.0 - eta * eta * (1.0 - cos_i * cos_i);
    if k < 0.0 {
        return None;
    }
    Some(d * eta + n * (eta * cos_i - k.sqrt()))
}

fn reflect(d: Vec3, n: Vec3) -> Vec3 {
    d - n * (2.0 * d.dot(n))
}

/// Fresnel reflectance of unpolarised light (`cos_i`, `cos_t` positive).
fn fresnel(n1: f64, n2: f64, cos_i: f64, cos_t: f64) -> f64 {
    let rs = (n1 * cos_i - n2 * cos_t) / (n1 * cos_i + n2 * cos_t);
    let rp = (n1 * cos_t - n2 * cos_i) / (n1 * cos_t + n2 * cos_i);
    0.5 * (rs * rs + rp * rp)
}

/// Light seen along a direction leaving the stone (world, +Z towards the eye).
fn sky(d: Vec3) -> f64 {
    if d.z <= 0.0 {
        return 0.0;
    }
    if d.z > HEAD_DEG.to_radians().cos() {
        HEAD_LIGHT
    } else {
        1.0
    }
}

/// Totals of one traced ray: `(seen light, up, down)`.
fn trace_inside(bvh: &Bvh, o: Point3, d: Vec3, n: f64, w: f64, depth: usize) -> (f64, f64, f64) {
    if w < MIN_WEIGHT || depth > MAX_DEPTH {
        return (0.0, 0.0, 0.0);
    }
    let Some((t, normal)) = bvh.first_hit_normal(o + d * 1e-6, d, 100.0) else {
        // Sorti sans toucher (maillage ouvert) : compté comme une fuite.
        return (0.0, 0.0, w);
    };
    let p = o + d * (t + 1e-6);
    let p = p - normal * 2e-6;
    // Sortie de la pierre : de n vers 1.
    let inward = -normal;
    let cos_i = -d.dot(inward);
    let reflected = reflect(d, inward);
    match refract(d, inward, n) {
        None => trace_inside(bvh, p, reflected, n, w, depth + 1),
        Some(out) => {
            let cos_t = (-out.dot(inward)).abs();
            let r = fresnel(n, 1.0, cos_i.abs(), cos_t);
            let (s, u, dn) = trace_inside(bvh, p, reflected, n, w * r, depth + 1);
            let leave = w * (1.0 - r);
            // Par la couronne (face tournée vers le haut) ou par le pavillon.
            let (up, down) = if normal.z > 0.0 {
                (leave, 0.0)
            } else {
                (0.0, leave)
            };
            (s + leave * sky(out), u + up, dn + down)
        }
    }
}

/// Traces the stone `mesh` (its own frame: table up, +Z towards the eye) seen from above,
/// `px` pixels across its widest side, for a material of index `ri` and `dispersion`.
pub fn render(mesh: &Mesh, ri: f64, dispersion: Option<f64>, px: u32) -> Rendered {
    let bvh = Bvh::new(mesh);
    let bb = mesh.bbox();
    let margin = 0.04 * (bb.max.x - bb.min.x).max(bb.max.y - bb.min.y);
    let (x0, x1) = (bb.min.x - margin, bb.max.x + margin);
    let (y0, y1) = (bb.min.y - margin, bb.max.y + margin);
    let scale = (x1 - x0).max(y1 - y0) / f64::from(px.max(8));
    let w = ((x1 - x0) / scale).ceil().max(1.0) as u32;
    let h = ((y1 - y0) / scale).ceil().max(1.0) as u32;
    let dd = dispersion.unwrap_or(0.0);
    let indices = [ri - dd / 2.0, ri, ri + dd / 2.0];
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    let (mut up_sum, mut down_sum, mut surf_sum, mut n_in) = (0.0, 0.0, 0.0, 0.0);
    let top = bb.max.z + 1.0;
    let down = Vec3::new(0.0, 0.0, -1.0);
    for j in 0..h {
        for i in 0..w {
            let x = x0 + (f64::from(i) + 0.5) * scale;
            let y = y1 - (f64::from(j) + 0.5) * scale;
            let o = Point3::new(x, y, top);
            let k = ((j * w + i) * 3) as usize;
            let Some((t, normal)) = bvh.first_hit_normal(o, down, 100.0) else {
                // Fond : gris sombre.
                rgb[k..k + 3].copy_from_slice(&[28, 28, 32]);
                continue;
            };
            let p = o + down * t;
            let cos_i = -down.dot(normal);
            let mut colour = [0.0; 3];
            for (c, &n) in indices.iter().enumerate() {
                let Some(inside) = refract(down, normal, 1.0 / n) else {
                    continue;
                };
                let cos_t = -inside.dot(normal);
                let r = fresnel(1.0, n, cos_i, cos_t);
                // Reflet direct de la face : vu dans la direction réfléchie.
                let seen_r = r * sky(reflect(down, normal));
                let (s, u, dn) = trace_inside(&bvh, p - normal * 2e-6, inside, n, 1.0 - r, 0);
                colour[c] = seen_r + s;
                if c == 1 {
                    up_sum += u;
                    down_sum += dn;
                    surf_sum += r;
                    n_in += 1.0;
                }
            }
            if dispersion.is_none() {
                colour = [colour[1]; 3];
            }
            for c in 0..3 {
                // Gamma 2,2 pour l'écran.
                let v = colour[c].clamp(0.0, 1.0).powf(1.0 / 2.2);
                rgb[k + c] = (v * 255.0).round() as u8;
            }
        }
    }
    let n_in = f64::max(n_in, 1.0);
    Rendered {
        size: [w, h],
        rgb,
        light_return: up_sum / n_in,
        leakage: down_sum / n_in,
        surface_reflection: surf_sum / n_in,
        indices,
        dispersion,
    }
}

/// Renders a stone `spec` in `material` (`px` pixels across).
pub fn render_spec(
    spec: &super::gem::GemSpec,
    material: &str,
    px: u32,
) -> Result<Rendered, String> {
    let gem = spec.build().map_err(|e| e.message.to_string())?;
    let mesh = gem.mesh("render")?;
    let ri = super::stones::stone(material).map_or(1.5, |s| s.ri);
    Ok(render(&mesh, ri, dispersion(material), px))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jewelry::cut::Cut;
    use crate::jewelry::gem::GemSpec;

    fn mesh_of(spec: &GemSpec) -> Mesh {
        spec.build().expect("gem").mesh("G").expect("mesh")
    }

    #[test]
    fn energy_is_kept_and_a_shallow_pavilion_leaks() {
        let ideal = GemSpec::new(Cut::Round, 6.5, None);
        let r = render(&mesh_of(&ideal), 2.418, dispersion("diamond"), 80);
        let total = r.light_return + r.leakage + r.surface_reflection;
        assert!((total - 1.0).abs() < 0.03, "{r:?}");
        // Une pierre bien taillée rend la plus grande part de la lumière.
        assert!(r.light_return > 0.5, "{r:?}");
        let mut shallow = ideal;
        shallow.proportions.pavilion_angle_deg = 32.0;
        let s = render(&mesh_of(&shallow), 2.418, dispersion("diamond"), 80);
        assert!(
            s.leakage > r.leakage + 0.05,
            "{} vs {}",
            s.leakage,
            r.leakage
        );
        // Trop creux aussi (centre sombre).
        let mut deep = ideal;
        deep.proportions.pavilion_angle_deg = 46.0;
        let d = render(&mesh_of(&deep), 2.418, dispersion("diamond"), 80);
        assert!(
            d.leakage > r.leakage + 0.05,
            "{} vs {}",
            d.leakage,
            r.leakage
        );
        // Le quartz, d'indice bas, fuit davantage taillé comme un diamant.
        let q = render(&mesh_of(&ideal), 1.548, dispersion("quartz"), 80);
        assert!(q.leakage > r.leakage, "{} vs {}", q.leakage, r.leakage);
        assert_eq!(r.rgb.len() as u32, r.size[0] * r.size[1] * 3);
    }
}
