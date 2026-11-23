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
}
