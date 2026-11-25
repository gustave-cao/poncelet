//! Scale of a photo taken on the Gustave target: finding its black 20 mm square.
//!
//! Conception (français) : seuil sur la luminance, composantes connexes des pixels
//! sombres, puis on garde la plus grande tache qui a la **signature d'un carré** :
//! moments d'inertie égaux dans toutes les directions (rapport < 1,2, ce qui écarte un
//! ovale allongé) et aire ≈ 2 × (distance maximale au centre)² (un disque donne π, ce
//! qui écarte une pierre ronde). Le côté vaut √aire, d'où l'échelle en pixels par mm.
//! Le quadrillage gris clair de la mire reste au-dessus du seuil.

use serde::{Deserialize, Serialize};

/// Side of the black square of the target (mm).
pub const TARGET_SQUARE_MM: f64 = 20.0;

/// The square found on a photo.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SquareFound {
    /// Scale (pixels per mm).
    pub px_per_mm: f64,
    /// Centre of the square (pixels).
    pub centre: [f64; 2],
    /// Side of the square (pixels).
    pub side_px: f64,
}

/// Finds the target square on a grey image (`luma`, row-major, `w × h`).
pub fn find_target_square(w: usize, h: usize, luma: &[u8]) -> Option<SquareFound> {
    if w == 0 || h == 0 || luma.len() < w * h {
        return None;
    }
    let mean = luma.iter().map(|&v| f64::from(v)).sum::<f64>() / (w * h) as f64;
    let threshold = (mean * 0.45).clamp(40.0, 110.0) as u8;
    let mut label = vec![0u32; w * h];
    let mut next = 0u32;
    let mut best: Option<(f64, SquareFound)> = None;
    let mut stack = Vec::new();
    let min_area = ((w.min(h) as f64) * 0.02).powi(2);
    for start in 0..w * h {
        if luma[start] >= threshold || label[start] != 0 {
            continue;
        }
        next += 1;
        label[start] = next;
        stack.push(start);
        let mut pts: Vec<(f64, f64)> = Vec::new();
        let mut touches_border = false;
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            pts.push((x as f64, y as f64));
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                touches_border = true;
            }
            let mut visit = |j: usize| {
                if luma[j] < threshold && label[j] == 0 {
                    label[j] = next;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        let area = pts.len() as f64;
        if touches_border || area < min_area {
            continue;
        }
        let (cx, cy) = pts
            .iter()
            .fold((0.0, 0.0), |(a, b), p| (a + p.0 / area, b + p.1 / area));
        let (mut sxx, mut syy, mut sxy, mut rmax) = (0.0, 0.0, 0.0, 0.0f64);
        for p in &pts {
            let (dx, dy) = (p.0 - cx, p.1 - cy);
            sxx += dx * dx;
            syy += dy * dy;
            sxy += dx * dy;
            rmax = rmax.max(dx * dx + dy * dy);
        }
        let tr = sxx + syy;
        let det = sxx * syy - sxy * sxy;
        let disc = (tr * tr / 4.0 - det).max(0.0).sqrt();
        let (l1, l2) = (tr / 2.0 + disc, (tr / 2.0 - disc).max(1e-9));
        let iso = l1 / l2;
        let fill = area / rmax.max(1.0);
        if iso < 1.2 && (fill - 2.0).abs() < 0.35 {
            let side = area.sqrt();
            let found = SquareFound {
                px_per_mm: side / TARGET_SQUARE_MM,
                centre: [cx, cy],
                side_px: side,
            };
            if best.as_ref().is_none_or(|b| area > b.0) {
                best = Some((area, found));
            }
        }
    }
    best.map(|b| b.1)
}

/// Edge of a stone found on a photo (doc 23, A-12).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct EdgeFound {
    /// Points on the edge (pixels), one per kept ray, counter-clockwise on screen.
    pub points_px: Vec<[f64; 2]>,
    /// Rays dropped (no edge, or an edge far from its neighbours: a reflection, a
    /// shadow, a grid line).
    pub rejected: usize,
    /// Point the rays start from (pixels): inside the stone.
    pub seed: [f64; 2],
    /// Luminance of the background (paper) and of the stone (0 … 255).
    pub background: f64,
    /// See `background`.
    pub stone: f64,
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn sample(w: usize, h: usize, luma: &[u8], x: f64, y: f64) -> Option<f64> {
    if x < 0.0 || y < 0.0 || x > (w - 1) as f64 || y > (h - 1) as f64 {
        return None;
    }
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f64, y - y0 as f64);
    let g = |xx: usize, yy: usize| f64::from(luma[yy * w + xx]);
    Some(
        g(x0, y0) * (1.0 - fx) * (1.0 - fy)
            + g(x1, y0) * fx * (1.0 - fy)
            + g(x0, y1) * (1.0 - fx) * fy
            + g(x1, y1) * fx * fy,
    )
}

/// Luminance of the background (paper): median of the whole image, one pixel in 16
/// (the border alone can be a grid line).
fn background_level(w: usize, h: usize, luma: &[u8]) -> f64 {
    let mut v: Vec<f64> = (0..h)
        .step_by(4)
        .flat_map(|y| (0..w).step_by(4).map(move |x| y * w + x))
        .map(|i| f64::from(luma[i]))
        .collect();
    median(&mut v)
}

/// A point inside the stone: the centre of the largest blob that stands out from the
/// background, is not the target square and does not touch the border.
pub fn find_stone_seed(w: usize, h: usize, luma: &[u8]) -> Option<[f64; 2]> {
    if w < 8 || h < 8 || luma.len() < w * h {
        return None;
    }
    let bg = background_level(w, h, luma);
    let stands_out = |v: u8| (f64::from(v) - bg).abs() > 0.35 * bg.max(255.0 - bg);
    let square = find_target_square(w, h, luma);
    let mut seen = vec![false; w * h];
    let mut best: Option<(usize, [f64; 2])> = None;
    let mut stack = Vec::new();
    for start in 0..w * h {
        if seen[start] || !stands_out(luma[start]) {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let (mut n, mut sx, mut sy, mut border) = (0usize, 0.0, 0.0, false);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            n += 1;
            sx += x as f64;
            sy += y as f64;
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                border = true;
            }
            for j in [
                (x > 0).then(|| i - 1),
                (x + 1 < w).then(|| i + 1),
                (y > 0).then(|| i - w),
                (y + 1 < h).then(|| i + w),
            ]
            .into_iter()
            .flatten()
            {
                if !seen[j] && stands_out(luma[j]) {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        let c = [sx / n as f64, sy / n as f64];
        let is_square = square
            .is_some_and(|q| (q.centre[0] - c[0]).hypot(q.centre[1] - c[1]) < 0.25 * q.side_px);
        if border || is_square || n < 50 {
            continue;
        }
        if best.is_none_or(|b| n > b.0) {
            best = Some((n, c));
        }
    }
    best.map(|b| b.1)
}

/// Finds the edge of a stone around `seed` (pixels, inside the stone): `rays` rays from
/// the seed; along each, the edge is where the luminance, smoothed, crosses half-way
/// between the stone and the background for the last time before reaching the
/// background for good (a reflection on the table is crossed, not taken). An edge far
/// from those of its neighbouring rays (more than 15 %) is dropped.
pub fn detect_edge(
    w: usize,
    h: usize,
    luma: &[u8],
    seed: [f64; 2],
    rays: usize,
) -> Option<EdgeFound> {
    if w < 8 || h < 8 || luma.len() < w * h || rays < 8 {
        return None;
    }
    let bg = background_level(w, h, luma);
    let r_max = (w.min(h) as f64) * 0.5;
    let near_bg = |v: f64, stone: f64| (v - bg).abs() < 0.25 * (stone - bg).abs().max(20.0);
    // (`stone` : niveau de bg ± le plus fort contraste du rayon.)
    let mut radii: Vec<Option<f64>> = Vec::with_capacity(rays);
    let mut stones = Vec::new();
    for k in 0..rays {
        let a = std::f64::consts::TAU * k as f64 / rays as f64;
        let (dx, dy) = (a.cos(), -a.sin());
        // Profil lissé (moyenne sur 3 px), pas d'un demi-pixel.
        let step = 0.5;
        let mut prof: Vec<f64> = Vec::new();
        let mut t = 0.0;
        while t < r_max {
            match sample(w, h, luma, seed[0] + dx * t, seed[1] + dy * t) {
                Some(v) => prof.push(v),
                None => break,
            }
            t += step;
        }
        let smooth: Vec<f64> = (0..prof.len())
            .map(|i| {
                let lo = i.saturating_sub(3);
                let hi = (i + 3).min(prof.len() - 1);
                prof[lo..=hi].iter().sum::<f64>() / (hi - lo + 1) as f64
            })
            .collect();
        // Fond atteint pour de bon : 6 px de suite proches du fond. « Proche » se juge
        // d'après le plus fort contraste du rayon (la pierre), pas d'après son départ
        // (un reflet sur la table) : le quadrillage du papier reste du fond.
        let contrast = smooth.iter().map(|v| (v - bg).abs()).fold(0.0, f64::max);
        let mut stone_est = bg + contrast;
        let mut reached = None;
        let run = (6.0 / step) as usize;
        let mut count = 0;
        // Le fond se cherche après le corps de la pierre (un reflet clair près du départ
        // ressemble au papier).
        let body = smooth
            .iter()
            .position(|v| (v - bg).abs() > 0.5 * contrast)
            .unwrap_or(0);
        for (i, &v) in smooth.iter().enumerate().skip(body) {
            if near_bg(v, stone_est) {
                count += 1;
                if count >= run {
                    reached = Some(i + 1 - run);
                    break;
                }
            } else {
                count = 0;
            }
        }
        let Some(end) = reached else {
            radii.push(None);
            continue;
        };
        if end < 4 {
            radii.push(None);
            continue;
        }
        // Niveau de la pierre : médiane du profil avant le fond (reflet compris, il ne
        // pèse pas sur la médiane).
        let mut inner: Vec<f64> = smooth[..end].to_vec();
        stone_est = median(&mut inner);
        stones.push(stone_est);
        let mid = 0.5 * (stone_est + bg);
        let side = |v: f64| (v - mid) * (stone_est - mid) > 0.0;
        // Dernier passage du côté pierre vers le côté fond avant `end`.
        let mut cross = None;
        for i in (1..=end.min(smooth.len() - 1)).rev() {
            if side(smooth[i - 1]) && !side(smooth[i]) {
                let (a0, a1) = (smooth[i - 1] - mid, smooth[i] - mid);
                let f = a0 / (a0 - a1);
                cross = Some(((i - 1) as f64 + f) * step);
                break;
            }
        }
        radii.push(cross);
    }
    let n = radii.len();
    let mut keep: Vec<Option<f64>> = radii.clone();
    let mut rejected = 0;
    for k in 0..n {
        let Some(r) = radii[k] else {
            rejected += 1;
            continue;
        };
        let mut nb: Vec<f64> = [n - 2, n - 1, 1, 2]
            .iter()
            .filter_map(|&d| radii[(k + d) % n])
            .collect();
        if nb.len() >= 2 {
            let m = median(&mut nb);
            if (r - m).abs() > 0.15 * m {
                keep[k] = None;
                rejected += 1;
            }
        }
    }
    let points_px: Vec<[f64; 2]> = keep
        .iter()
        .enumerate()
        .filter_map(|(k, r)| {
            let r = (*r)?;
            let a = std::f64::consts::TAU * k as f64 / n as f64;
            Some([seed[0] + a.cos() * r, seed[1] - a.sin() * r])
        })
        .collect();
    if points_px.len() < 6 {
        return None;
    }
    Some(EdgeFound {
        points_px,
        rejected,
        seed,
        background: bg,
        stone: median(&mut stones),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_square_is_found_and_the_stone_is_not() {
        // Photo de synthèse : 800 × 600, fond clair, quadrillage gris, carré de 20 mm à
        // 8 px/mm tourné de 20°, une pierre ronde sombre de 6 mm et un ovale sombre.
        let (w, h) = (800usize, 600usize);
        let k = 8.0;
        let mut img = vec![235u8; w * h];
        let (s, c) = (20f64.to_radians().sin(), 20f64.to_radians().cos());
        for y in 0..h {
            for x in 0..w {
                let (xf, yf) = (x as f64, y as f64);
                if x % 8 == 0 || y % 8 == 0 {
                    img[y * w + x] = 200;
                }
                let (dx, dy) = (xf - 200.0, yf - 300.0);
                let (u, v) = (c * dx + s * dy, -s * dx + c * dy);
                if u.abs() <= 10.0 * k && v.abs() <= 10.0 * k {
                    img[y * w + x] = 20;
                }
                if ((xf - 520.0).powi(2) + (yf - 300.0).powi(2)).sqrt() <= 3.0 * k {
                    img[y * w + x] = 30;
                }
                if ((xf - 650.0) / (3.5 * k)).powi(2) + ((yf - 450.0) / (2.5 * k)).powi(2) <= 1.0 {
                    img[y * w + x] = 25;
                }
            }
        }
        let f = find_target_square(w, h, &img).expect("square");
        assert!((f.px_per_mm - k).abs() < 0.08, "{}", f.px_per_mm);
        assert!((f.centre[0] - 200.0).abs() < 1.0 && (f.centre[1] - 300.0).abs() < 1.0);
        assert!(find_target_square(10, 10, &[255; 100]).is_none());
    }

    #[test]
    fn the_edge_of_a_stone_is_found_through_its_reflection() {
        // Ovale sombre 7 × 5 mm à 12 px/mm sur papier quadrillé, reflet clair sur la
        // table, carré de la mire à côté.
        let (w, h) = (900usize, 600usize);
        let k = 12.0;
        let (cx, cy) = (600.0, 300.0);
        let mut img = vec![236u8; w * h];
        for y in 0..h {
            for x in 0..w {
                let (xf, yf) = (x as f64, y as f64);
                if x % 12 == 0 || y % 12 == 0 {
                    img[y * w + x] = 205;
                }
                if (60.0..300.0).contains(&xf) && (180.0..420.0).contains(&yf) {
                    img[y * w + x] = 15;
                }
                let e = ((xf - cx) / (3.5 * k)).powi(2) + ((yf - cy) / (2.5 * k)).powi(2);
                if e <= 1.0 {
                    img[y * w + x] = if e < 0.08 { 190 } else { 40 };
                }
            }
        }
        let seed = find_stone_seed(w, h, &img).expect("seed");
        assert!(
            (seed[0] - cx).abs() < 3.0 && (seed[1] - cy).abs() < 3.0,
            "{seed:?}"
        );
        let e = detect_edge(w, h, &img, seed, 36).expect("edge");
        assert!(e.points_px.len() >= 30, "{}", e.points_px.len());
        for p in &e.points_px {
            let (u, v) = ((p[0] - cx) / (3.5 * k), (p[1] - cy) / (2.5 * k));
            let r = (u * u + v * v).sqrt();
            // À un pixel près (0,08 mm à 12 px/mm).
            assert!((r - 1.0).abs() < 1.5 / (2.5 * k), "{p:?} {r}");
        }
        assert!(detect_edge(10, 10, &[200; 100], [5.0, 5.0], 36).is_none());
    }
}
