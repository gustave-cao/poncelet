//! Thumbnails of saved elements: a small isometric picture (PNG), written with the
//! package (`thumbnails/iso.png`, the `.cuvpkg` layout).
//!
//! Conception (français) : rendu logiciel minimal et déterministe (z-buffer, ombrage plat
//! par la normale de chaque triangle), sans dépendance : la partie à ajouter en gris
//! bleuté, la partie à enlever en orangé, sur fond transparent. Le PNG est écrit sans
//! compression (blocs « stockés » de deflate) : un fichier valide, de quelques dizaines
//! de Ko, identique octet pour octet d'une exécution à l'autre.

use gustave_math::{Point3, Vec3};
use kernel_api::Mesh;

/// Side of the thumbnails, in pixels.
pub const SIZE: u32 = 128;

/// RGBA pixels (`size × size × 4`) of an isometric view of `parts` (mesh, base colour),
/// framed on their common bounding box.
pub fn render(parts: &[(&Mesh, [u8; 3])], size: u32) -> Vec<u8> {
    let n = size as usize;
    let mut rgba = vec![0u8; n * n * 4];
    let mut depth = vec![f64::NEG_INFINITY; n * n];
    // Vue isométrique : œil à (+1, −1, +1), Z vers le haut.
    let eye = Vec3::new(1.0, -1.0, 1.0).normalized().unwrap_or(Vec3::Z);
    let right = Vec3::new(1.0, 1.0, 0.0).normalized().unwrap_or(Vec3::X);
    let up = eye.cross(right);
    let light = Vec3::new(0.3, -0.5, 0.8).normalized().unwrap_or(Vec3::Z);
    let project = |p: Point3| {
        let v = p.to_vec();
        (v.dot(right), v.dot(up), v.dot(eye))
    };
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for (mesh, _) in parts {
        for p in &mesh.positions {
            let (u, v, _) = project(*p);
            lo = [lo[0].min(u), lo[1].min(v)];
            hi = [hi[0].max(u), hi[1].max(v)];
        }
    }
    if !(lo[0].is_finite() && hi[0].is_finite()) {
        return rgba;
    }
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-9);
    let margin = 0.08 * f64::from(size);
    let scale = (f64::from(size) - 2.0 * margin) / span;
    let cx = 0.5 * (lo[0] + hi[0]);
    let cy = 0.5 * (lo[1] + hi[1]);
    let half = 0.5 * f64::from(size);
    for (mesh, colour) in parts {
        for t in 0..mesh.triangles.len() {
            let tri = mesh.triangle(t);
            let normal = (tri[1] - tri[0]).cross(tri[2] - tri[0]);
            let Some(nn) = normal.normalized() else {
                continue;
            };
            if nn.dot(eye) <= 0.0 {
                continue;
            }
            let shade = 0.35 + 0.65 * nn.dot(light).abs();
            let c = colour.map(|k| (f64::from(k) * shade).round().clamp(0.0, 255.0) as u8);
            let pts = tri.map(|p| {
                let (u, v, d) = project(p);
                (half + (u - cx) * scale, half - (v - cy) * scale, d)
            });
            fill(&mut rgba, &mut depth, n, pts, c);
        }
    }
    rgba
}

/// Fills a projected triangle (pixel centres inside, nearest wins).
fn fill(rgba: &mut [u8], depth: &mut [f64], n: usize, p: [(f64, f64, f64); 3], c: [u8; 3]) {
    let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
    if area.abs() < 1e-12 {
        return;
    }
    let min_x = p
        .iter()
        .map(|q| q.0)
        .fold(f64::INFINITY, f64::min)
        .floor()
        .max(0.0) as usize;
    let max_x = p
        .iter()
        .map(|q| q.0)
        .fold(f64::NEG_INFINITY, f64::max)
        .ceil();
    let min_y = p
        .iter()
        .map(|q| q.1)
        .fold(f64::INFINITY, f64::min)
        .floor()
        .max(0.0) as usize;
    let max_y = p
        .iter()
        .map(|q| q.1)
        .fold(f64::NEG_INFINITY, f64::max)
        .ceil();
    let max_x = (max_x.max(0.0) as usize).min(n.saturating_sub(1));
    let max_y = (max_y.max(0.0) as usize).min(n.saturating_sub(1));
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let w0 = ((p[1].0 - px) * (p[2].1 - py) - (p[2].0 - px) * (p[1].1 - py)) / area;
            let w1 = ((p[2].0 - px) * (p[0].1 - py) - (p[0].0 - px) * (p[2].1 - py)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-9 || w1 < -1e-9 || w2 < -1e-9 {
                continue;
            }
            let d = w0 * p[0].2 + w1 * p[1].2 + w2 * p[2].2;
            let i = y * n + x;
            if d <= depth[i] {
                continue;
            }
            depth[i] = d;
            rgba[i * 4..i * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// PNG file (8-bit RGBA, no compression) of `rgba` pixels of a `w × h` picture.
pub fn png(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut raw = Vec::with_capacity(rgba.len() + h as usize);
    for row in rgba.chunks((w as usize * 4).max(1)).take(h as usize) {
        raw.push(0); // filtre « aucun »
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let len = b.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(b);
    }
    if blocks.is_empty() {
        z.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_and_adler_match_known_values() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }

    #[test]
    fn png_has_its_signature_and_chunks() {
        let px = vec![255u8; 4 * 4 * 4];
        let p = png(&px, 4, 4);
        assert_eq!(&p[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert_eq!(&p[12..16], b"IHDR");
        assert_eq!(&p[p.len() - 8..p.len() - 4], b"IEND");
    }
}
