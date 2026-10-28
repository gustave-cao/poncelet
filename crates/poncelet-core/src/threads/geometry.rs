//! Exact thread profiles for the helical sweep of modelled threads.
//!
//! Conception (français) : l'outil balayé est l'**espace entre deux filets** dans le
//! demi-plan axial, coordonnées `(dz, dr)` relatives au point de l'hélice et au rayon
//! du diamètre extérieur de base `D/2` de la ligne de la table (au plan considéré pour
//! un filetage conique). Filetage mâle : le creux part du fond (`dr = −profondeur`) et
//! déborde de la face filetée (`dr = top`) ; taraudage : le creux part du fond du
//! taraudage (`dr = 0`) et déborde dans le trou (`dr = inner`). Profils :
//!
//! - 60° ISO 68-1 / Unified : plats `P/8` au sommet, `P/4` au fond (profil de base) ;
//! - 60° NPT : hauteur `0,8 P`, troncatures égales (`0,033 P`) ;
//! - personnalisé (ADR-0020) : trapèze ISO généralisé à l'angle et à la profondeur
//!   choisis, plat `P/8` au sommet de la vis et `P/4` au sommet de l'écrou ;
//! - 55° Whitworth : arrondis de rayon `0,137329 P` tangents aux flancs, discrétisés à
//!   la tolérance de corde ; les arrondis de sommet des filets voisins sont suivis
//!   jusqu'à `δ = 0,03 P` du milieu (bande résiduelle de hauteur ≈ `0,0033 P`, sous la
//!   tolérance de corde) pour que deux spires voisines ne se touchent jamais.
//!
//! Variantes : `basic` (profil de base), `mean` (flancs déplacés au milieu de la
//! tolérance sur flancs de la classe), `print` (jeu normal aux flancs pour
//! l'impression 3D, `clearance`).

use super::{Form, ThreadSpec};
use kernel_api::ThreadPart;

/// Variant of the modelled profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileMode {
    /// Basic profile of the standard.
    Basic,
    /// Flanks at the middle of the pitch diameter tolerance of the class.
    Mean,
    /// Basic profile with a normal clearance on the flanks (3D printing).
    Print,
}

impl ProfileMode {
    /// Parses `basic` / `mean` / `print`.
    pub fn parse(text: &str) -> Result<ProfileMode, String> {
        match text.trim().to_ascii_lowercase().as_str() {
            "" | "basic" => Ok(ProfileMode::Basic),
            "mean" | "nominal" => Ok(ProfileMode::Mean),
            "print" | "printing" | "3d" => Ok(ProfileMode::Print),
            other => Err(format!("unknown profile `{other}` (basic, mean or print)")),
        }
    }
}

/// A profile vertex `(dz, dr)` and the part of the edge to the next vertex.
pub type GroovePoint = (f64, f64, ThreadPart);

/// Extra axial half-width of the groove for a profile mode (mm, ≥ 0).
pub fn extra_half_width(
    spec: &ThreadSpec,
    internal: bool,
    class: &str,
    mode: ProfileMode,
    clearance: f64,
) -> Result<f64, String> {
    let beta = (0.5 * spec.angle_deg()).to_radians();
    Ok(match mode {
        ProfileMode::Basic => 0.0,
        ProfileMode::Print => {
            if clearance < 0.0 {
                return Err("`clearance` must not be negative".into());
            }
            clearance / beta.cos()
        }
        ProfileMode::Mean => {
            let l = spec
                .limits(internal, class)
                .map_err(|e| format!("profile `mean` needs the limits of the class: {e}"))?;
            let p = l.pitch.ok_or("profile `mean`: no pitch diameter limits")?;
            let mean = 0.5 * (p.min + p.max);
            let d2 = spec.pitch_diameter_mm();
            // Mâle : d2 moyen < d2 de base ; taraudage : D2 moyen > D2 de base. Dans les
            // deux cas le creux s'élargit de |Δd2|/2 · tan β de chaque côté.
            let delta = if internal { mean - d2 } else { d2 - mean };
            (0.5 * delta.max(0.0)) * beta.tan()
        }
    })
}

fn arc_points(
    centre: (f64, f64),
    r: f64,
    a0: f64,
    a1: f64,
    chord: f64,
    part: ThreadPart,
    out: &mut Vec<GroovePoint>,
) {
    let step = 2.0 * (1.0 - (chord / r).min(1.0)).acos();
    let n = if step > 1e-9 {
        (((a1 - a0).abs() / step).ceil() as usize).max(2)
    } else {
        2
    };
    for k in 0..n {
        let a = a0 + (a1 - a0) * (k as f64) / (n as f64);
        out.push((centre.0 + r * a.cos(), centre.1 + r * a.sin(), part));
    }
}

/// Whitworth profile curve of an external groove from `dz = −(P/2 − δ)` to
/// `P/2 − δ`, left to right: root arc at 0, crest arcs of the neighbouring teeth at
/// ±P/2; the flanks are moved apart by `extra` on each side.
fn whitworth_curve(p: f64, extra: f64, delta: f64, chord: f64) -> Vec<GroovePoint> {
    use ThreadPart::{Crest, FlankMinus, FlankPlus, Root};
    use std::f64::consts::{PI, TAU};
    let form = Form::Whitworth55;
    let beta = (0.5 * form.angle_deg()).to_radians();
    let hh = form.sharp_height(p);
    let r = form.round_radius(p);
    let crest_c = hh / 6.0 - r / beta.sin();
    let root_c = -5.0 * hh / 6.0 + r / beta.sin();
    let half = 0.5 * p;
    // Pièces (centre, angle de départ, angle d'arrivée, partie) de gauche à droite ;
    // les flancs relient les extrémités des arcs successifs.
    type Piece = ((f64, f64), f64, f64, ThreadPart, ThreadPart);
    let pieces: [Piece; 3] = [
        ((-half, crest_c), 0.5 * PI, beta, Crest, FlankMinus),
        ((0.0, root_c), PI + beta, TAU - beta, Root, FlankPlus),
        ((half, crest_c), PI - beta, 0.5 * PI, Crest, Crest),
    ];
    let mut raw: Vec<GroovePoint> = Vec::new();
    for (c, a0, a1, part, after) in pieces {
        let mut arc = Vec::new();
        arc_points(c, r, a0, a1, chord, part, &mut arc);
        arc.push((c.0 + r * a1.cos(), c.1 + r * a1.sin(), after));
        raw.extend(arc);
    }
    // Écartement des flancs : côté gauche vers −dz, côté droit vers +dz (un plat
    // apparaît au milieu).
    let shifted: Vec<GroovePoint> = raw
        .into_iter()
        .map(|(x, y, part)| {
            let dx = if x < -1e-12 {
                -extra
            } else if x > 1e-12 {
                extra
            } else {
                0.0
            };
            (x + dx, y, part)
        })
        .collect();
    // Rognage à |dz| ≤ P/2 − δ (interpolation linéaire sur la polyligne).
    let lim = half - delta;
    let mut out: Vec<GroovePoint> = Vec::new();
    for w in shifted.windows(2) {
        let (a, b) = (w[0], w[1]);
        let ina = a.0.abs() <= lim;
        let inb = b.0.abs() <= lim;
        if ina {
            out.push(a);
        }
        if ina != inb && (b.0 - a.0).abs() > 1e-15 {
            let edge = if b.0.abs() > lim && b.0 > 0.0 || a.0.abs() > lim && a.0 > 0.0 {
                lim
            } else {
                -lim
            };
            let t = (edge - a.0) / (b.0 - a.0);
            out.push((edge, a.1 + (b.1 - a.1) * t, a.2));
        }
    }
    if let Some(l) = shifted.last()
        && l.0.abs() <= lim
    {
        out.push(*l);
    }
    out
}

/// Radial clearance of the face above the basic minor diameter required by a
/// modelled internal Whitworth thread: height of the crest rounding of the nut
/// (`r·(1 − sin β)`) plus a margin.
pub fn crest_clearance(p: f64, chord: f64) -> f64 {
    let form = Form::Whitworth55;
    let beta = (0.5 * form.angle_deg()).to_radians();
    form.round_radius(p) * (1.0 - beta.sin()) + (0.02 * p).max(4.0 * chord)
}

fn too_wide(w: f64) -> String {
    format!("the thread groove ({w:.3} mm) is as wide as the pitch: reduce the clearance")
}

/// Trapezoidal profile of a 60° ISO / Unified / NPT or custom thread: half-angle
/// `β`, depth of the external groove below the basic major diameter, half-width of
/// the external root flat and of the internal root flat (at the major diameter).
fn trapezoid(spec: &ThreadSpec) -> Option<(f64, f64, f64, f64)> {
    let p = spec.pitch_mm;
    if let Some(c) = &spec.custom {
        // Profil ISO généralisé : plat de P/8 au sommet de la vis, P/4 au sommet de
        // l'écrou ; les fonds se déduisent de l'angle et de la profondeur.
        let beta = (0.5 * c.flank_angle_deg).to_radians();
        let tb = beta.tan();
        let depth = c.depth_mm;
        return Some((
            beta,
            depth,
            (7.0 * p / 16.0 - depth * tb).max(0.0),
            (3.0 * p / 8.0 - depth * tb).max(0.0),
        ));
    }
    let form = spec.family.form();
    let beta = (0.5 * form.angle_deg()).to_radians();
    let h = form.sharp_height(p);
    match form {
        Form::Iso60 => Some((beta, 5.0 * h / 8.0, p / 8.0, p / 16.0)),
        Form::Npt60 => {
            let f = 0.5 * (h - 0.8 * p) * beta.tan();
            Some((beta, 0.8 * p, f, f))
        }
        Form::Whitworth55 => None,
    }
}

/// Groove profile (closed polygon, counter-clockwise in `(dz, dr)`).
///
/// `outer` is the radial offset (from `D/2`) the profile must reach outside the
/// material: external threads, `top ≥` face radius − `D/2` + margin; internal
/// threads, `inner ≤` face radius − `D/2` − margin.
pub fn groove(
    spec: &ThreadSpec,
    internal: bool,
    extra: f64,
    outer: f64,
    chord: f64,
) -> Result<Vec<GroovePoint>, String> {
    let p = spec.pitch_mm;
    let form = spec.family.form();
    use ThreadPart::{Crest, FlankMinus, FlankPlus, Root};
    let mut pts: Vec<GroovePoint> = Vec::new();
    match trapezoid(spec) {
        Some((beta, depth, half_root, half_top_int)) => {
            let tb = beta.tan();
            // Demi-largeur limitée à P/2 − 0,015·P (les tours voisins de l'outil ne
            // se touchent pas) ; au-delà, parois verticales jusqu'à la hauteur
            // demandée hors matière.
            let w_lim = 0.485 * p;
            if internal {
                // Creux femelle : plat de fond à dr = 0, flancs vers l'intérieur.
                let w0 = half_top_int + extra;
                let w = |dr: f64| w0 + (-dr) * tb;
                let inner = outer.min(-0.05 * p);
                let crest = -0.5 * spec.major_to_minor();
                if w(inner) <= w_lim {
                    pts.push((-w(inner), inner, Crest));
                    pts.push((w(inner), inner, FlankPlus));
                } else {
                    let dr_lim = -(w_lim - w0) / tb;
                    // Face au-dessus du mineur de base (trou d'un taraudage au profil
                    // d'impression, lot I4) : le sommet de l'écrou est à la face.
                    if dr_lim > crest.max(outer + 0.05 * p) - 0.005 * p {
                        return Err(too_wide(2.0 * w(crest)));
                    }
                    pts.push((-w_lim, inner, Crest));
                    pts.push((w_lim, inner, Crest));
                    pts.push((w_lim, dr_lim, FlankPlus));
                }
                pts.push((w0, 0.0, Root));
                pts.push((-w0, 0.0, FlankMinus));
                if w(inner) > w_lim {
                    pts.push((-w_lim, -(w_lim - w0) / tb, Crest));
                }
            } else {
                let wr = half_root + extra;
                let w = |dr: f64| wr + (dr + depth) * tb;
                let top = outer.max(0.05 * p);
                pts.push((-wr, -depth, Root));
                pts.push((wr, -depth, FlankPlus));
                if w(top) <= w_lim {
                    pts.push((w(top), top, Crest));
                    pts.push((-w(top), top, FlankMinus));
                } else {
                    let dr_lim = (w_lim - wr) / tb - depth;
                    // Les flancs se rejoignent au-dessus de la face (`outer` = face +
                    // 0,05·P) : une face sous le nominal (tige au profil d'impression,
                    // lot I4) garde un sommet de filet.
                    if dr_lim < (outer - 0.05 * p).min(0.0) + 0.005 * p {
                        return Err(too_wide(2.0 * w(0.0)));
                    }
                    pts.push((w_lim, dr_lim, Crest));
                    pts.push((w_lim, top, Crest));
                    pts.push((-w_lim, top, Crest));
                    pts.push((-w_lim, dr_lim, FlankMinus));
                }
            }
        }
        None if internal => {
            let beta = (0.5 * form.angle_deg()).to_radians();
            let tb = beta.tan();
            // Creux femelle : arrondi de fond (au diamètre extérieur) et flancs
            // droits prolongés jusque hors matière. Les arrondis de sommet de
            // l'écrou (côté face) sont dans le vide : la face est au-dessus de leur
            // zone (corps alésé au besoin, voir `crest_clearance`).
            let r = form.round_radius(p);
            let hh = form.sharp_height(p);
            let c = (0.0, hh / 6.0 - r / beta.sin());
            let mut arc = Vec::new();
            arc_points(
                c,
                r,
                beta,
                std::f64::consts::PI - beta,
                chord,
                Root,
                &mut arc,
            );
            let shift = |(x, y, part): GroovePoint| -> GroovePoint {
                let dx = if x < -1e-12 {
                    -extra
                } else if x > 1e-12 {
                    extra
                } else {
                    0.0
                };
                (x + dx, y, part)
            };
            let tl = shift((-r * beta.cos(), c.1 + r * beta.sin(), FlankMinus));
            let tr = shift((r * beta.cos(), c.1 + r * beta.sin(), Root));
            let cap = outer.min(-0.5 * form.major_to_minor(p) - 0.05 * p);
            let w_lim = 0.485 * p;
            let x_at = |t: GroovePoint, y: f64| t.0.abs() + (t.1 - y) * tb;
            if x_at(tr, cap) <= w_lim {
                pts.push((-x_at(tl, cap), cap, Crest));
                pts.push((x_at(tr, cap), cap, FlankPlus));
            } else {
                let y_lim = tr.1 - (w_lim - tr.0) / tb;
                // Les flancs se rejoignent au-dessus de la face (dans la matière) : plus
                // de sommet d'écrou. La face est au-dessus de l'arrondi de sommet, plus
                // haut encore au profil d'impression (`outer` = face − 0,05·P, lot K2).
                let face = (-0.5 * form.major_to_minor(p) + crest_clearance(p, chord))
                    .max(outer + 0.05 * p);
                if y_lim > face - 0.005 * p {
                    return Err(too_wide(2.0 * x_at(tr, cap)));
                }
                pts.push((-w_lim, cap, Crest));
                pts.push((w_lim, cap, Crest));
                pts.push((w_lim, y_lim, FlankPlus));
            }
            pts.extend(arc.into_iter().map(shift));
            pts.push(tl);
            if x_at(tr, cap) > w_lim {
                pts.push((-w_lim, tl.1 - (w_lim - tl.0.abs()) / tb, Crest));
            }
        }
        None => {
            // Rognage des arrondis voisins de la face : là où l'arc est descendu de
            // dm sous son sommet (le corps est tronqué au préalable à 0,03·P sous le
            // sommet : ni contact rasant avec la face, ni copeau mince).
            let r = form.round_radius(p);
            let dm = (0.01 * p).min(0.5 * r);
            let delta = (r * r - (r - dm) * (r - dm)).sqrt();
            pts = whitworth_curve(p, extra, delta, chord);
            let x0 = pts.first().map_or(-(0.5 * p - delta), |q| q.0);
            let x1 = pts.last().map_or(0.5 * p - delta, |q| q.0);
            let cap = outer.max(0.05 * p);
            // Fermeture hors matière : verticale, plat, verticale.
            if let Some(l) = pts.last_mut() {
                l.2 = Crest;
            }
            pts.push((x1, cap, Crest));
            pts.push((x0, cap, Crest));
        }
    }
    // Contrôles : polygone simple, plus étroit que le pas.
    let (lo, hi) = pts
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| {
            (a.min(q.0), b.max(q.0))
        });
    if hi - lo >= p - 1e-9 {
        return Err(too_wide(hi - lo));
    }
    // Orientation trigonométrique.
    let area: f64 = (0..pts.len())
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum();
    if area < 0.0 {
        // Inverse l'ordre en gardant à chaque arête sa partie.
        let n = pts.len();
        let parts: Vec<ThreadPart> = pts.iter().map(|q| q.2).collect();
        let mut rev: Vec<GroovePoint> = Vec::with_capacity(n);
        for k in 0..n {
            let i = (n - k) % n;
            // L'arête (i → i−1) inversée est l'ancienne arête (i−1 → i).
            let prev = (i + n - 1) % n;
            rev.push((pts[i].0, pts[i].1, parts[prev]));
        }
        pts = rev;
    }
    // Points confondus (arrondis tangents) supprimés.
    let mut clean: Vec<GroovePoint> = Vec::with_capacity(pts.len());
    for q in pts {
        if clean
            .last()
            .is_none_or(|l: &GroovePoint| (l.0 - q.0).abs() + (l.1 - q.1).abs() > 1e-9)
        {
            clean.push(q);
        }
    }
    if clean.len() > 2 {
        let (f, l) = (clean[0], clean[clean.len() - 1]);
        if (f.0 - l.0).abs() + (f.1 - l.1).abs() <= 1e-9 {
            clean.pop();
        }
    }
    Ok(clean)
}
