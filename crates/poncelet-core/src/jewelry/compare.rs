//! Comparing a real stone with its model: a 1:1 printable sheet (SVG or PDF), a
//! printable target for photos, and 3D-printable checks (stone, outline gauge, profile
//! gauge).
//!
//! Conception (français, doc 22 §3.8) :
//! - la **feuille 1:1** montre la pierre de dessus, de face et de côté (contour épais,
//!   arêtes vues en trait fin, arêtes cachées en pointillé sur la vue de dessus), les
//!   cotes, une **mire de contrôle** (carré de 10 mm, règle de 50 mm) pour vérifier que
//!   l'imprimante n'a pas mis à l'échelle, un contour **agrandi** (×2 à ×10) pour
//!   comparer à la loupe, et une **carte de calibres** : le contour réel à −0,2 … +0,2 mm,
//!   à découper pour faire des trous d'essai ;
//! - la **mire photo** : un carré noir plein de 20 mm (repéré automatiquement sur la
//!   photo), un quadrillage millimétré gris clair où poser la pierre et une règle ;
//! - PDF écrit sans bibliothèque (sous-ensemble minuscule de la norme : traits, aplats,
//!   texte en Helvetica non embarquée, encodage WinAnsi), comme l'export PDF de Monge.
//!   Les coordonnées de page sont en mm, origine en haut à gauche.

use super::fit::convex_hull;
use super::gem::Gem;
use super::mesh::{Piece, loft};
use kernel_api::Mesh;
use kernel_api::gustave_math::Point3;
use std::collections::HashMap;
use std::fmt::Write;

/// A4 portrait, mm.
pub const A4: (f64, f64) = (210.0, 297.0);

/// Stroke style.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pen {
    /// Outline (0.25 mm, black).
    Thick,
    /// Visible edge (0.1 mm, black).
    Thin,
    /// Hidden edge (0.08 mm, grey, dashed).
    Hidden,
    /// Grid line (0.08 mm, light grey).
    Grid,
    /// Darker grid line (0.12 mm, grey).
    Grid5,
}

/// A drawing item (page mm, y down).
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A polyline.
    Line {
        /// Points.
        pts: Vec<[f64; 2]>,
        /// Closed.
        closed: bool,
        /// Style.
        pen: Pen,
    },
    /// A filled black polygon.
    Fill(Vec<[f64; 2]>),
    /// A text, `size` mm high, left-aligned at `at` (baseline).
    Text {
        /// Baseline start.
        at: [f64; 2],
        /// Height (mm).
        size: f64,
        /// Text.
        text: String,
    },
}

/// A page of drawing items.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sheet {
    /// Paper size (mm).
    pub size: (f64, f64),
    /// Items.
    pub items: Vec<Item>,
}

impl Sheet {
    /// Empty A4 page.
    pub fn new() -> Self {
        Sheet {
            size: A4,
            items: Vec::new(),
        }
    }

    /// Adds a polyline.
    pub fn line(&mut self, pts: Vec<[f64; 2]>, closed: bool, pen: Pen) {
        self.items.push(Item::Line { pts, closed, pen });
    }

    /// Adds a text, `size` mm high, baseline at `(x, y)`.
    pub fn text(&mut self, x: f64, y: f64, size: f64, text: impl Into<String>) {
        self.items.push(Item::Text {
            at: [x, y],
            size,
            text: text.into(),
        });
    }

    /// Scale check: a 10 mm square and a 50 mm ruler with mm ticks at `(x, y)`.
    fn scale_check(&mut self, x: f64, y: f64, fr: bool) {
        self.line(
            vec![[x, y], [x + 10.0, y], [x + 10.0, y + 10.0], [x, y + 10.0]],
            true,
            Pen::Thick,
        );
        self.text(
            x + 12.0,
            y + 4.0,
            2.5,
            if fr {
                "Ce carré doit mesurer 10 mm"
            } else {
                "This square must measure 10 mm"
            },
        );
        self.text(
            x + 12.0,
            y + 8.0,
            2.5,
            if fr {
                "(imprimer à 100 %, sans ajuster à la page)"
            } else {
                "(print at 100 %, no fit to page)"
            },
        );
        let ry = y + 16.0;
        self.line(vec![[x, ry], [x + 50.0, ry]], false, Pen::Thin);
        for i in 0..=50 {
            let h = if i % 10 == 0 {
                3.0
            } else if i % 5 == 0 {
                2.0
            } else {
                1.0
            };
            let xi = x + i as f64;
            self.line(vec![[xi, ry], [xi, ry + h]], false, Pen::Thin);
            if i % 10 == 0 {
                self.text(xi - 0.8, ry + 6.0, 2.2, format!("{}", i / 10));
            }
        }
        self.text(x + 51.5, ry + 3.0, 2.2, "cm");
    }
}

/// Feature edges of a stone mesh: `(a, b, visible)` for a view direction `toward` the
/// viewer.
fn edges(g: &Gem, toward: [f64; 3]) -> Vec<(Point3, Point3, bool)> {
    let normal = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| g.positions[i as usize]);
        let n = (b - a).cross(c - a);
        n.x * toward[0] + n.y * toward[1] + n.z * toward[2]
    };
    let mut map: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (i, t) in g.triangles.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            map.entry((a.min(b), a.max(b))).or_default().push(i);
        }
    }
    let mut out = Vec::new();
    let mut keys: Vec<_> = map.into_iter().collect();
    keys.sort_by_key(|(k, _)| *k);
    for ((a, b), tris) in keys {
        if tris.len() != 2 || g.face_ids[tris[0]] == g.face_ids[tris[1]] {
            continue;
        }
        let vis = tris.iter().any(|&t| normal(&g.triangles[t]) > 1e-12);
        out.push((g.positions[a as usize], g.positions[b as usize], vis));
    }
    out
}

/// A view of the stone: `proj` maps a model point to view coordinates (mm, y up).
fn view(
    sheet: &mut Sheet,
    g: &Gem,
    centre: [f64; 2],
    scale: f64,
    toward: [f64; 3],
    proj: &dyn Fn(Point3) -> [f64; 2],
    hidden: bool,
) {
    let page = |q: [f64; 2]| [centre[0] + scale * q[0], centre[1] - scale * q[1]];
    let pts: Vec<[f64; 2]> = g.positions.iter().map(|&p| proj(p)).collect();
    let hull = convex_hull(&pts);
    for (a, b, vis) in edges(g, toward) {
        if !vis && !hidden {
            continue;
        }
        sheet.line(
            vec![page(proj(a)), page(proj(b))],
            false,
            if vis { Pen::Thin } else { Pen::Hidden },
        );
    }
    sheet.line(hull.into_iter().map(page).collect(), true, Pen::Thick);
}

fn num(x: f64, fr: bool) -> String {
    let t = format!("{x:.2}");
    if fr { t.replace('.', ",") } else { t }
}

/// Offsets a counter-clockwise polygon outward by `d` (mm; negative: inward).
pub fn offset_polygon(poly: &[[f64; 2]], d: f64) -> Vec<[f64; 2]> {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let (p, q, r) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
            let n1 = normal2(p, q);
            let n2 = normal2(q, r);
            let m = [n1[0] + n2[0], n1[1] + n2[1]];
            let l = (m[0] * m[0] + m[1] * m[1]).sqrt().max(1e-12);
            let m = [m[0] / l, m[1] / l];
            // Longueur corrigée pour garder la distance d aux deux côtés (coins limités).
            let c = (m[0] * n1[0] + m[1] * n1[1]).max(0.35);
            [q[0] + m[0] * d / c, q[1] + m[1] * d / c]
        })
        .collect()
}

fn normal2(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    let e = [b[0] - a[0], b[1] - a[1]];
    let l = (e[0] * e[0] + e[1] * e[1]).sqrt().max(1e-12);
    [e[1] / l, -e[0] / l]
}

/// Magnification of the enlarged view: the largest of 10, 5, 4, 3, 2 that fits 120 mm.
pub fn magnification(length: f64) -> f64 {
    [10.0, 5.0, 4.0, 3.0, 2.0]
        .into_iter()
        .find(|k| k * length <= 120.0)
        .unwrap_or(1.0)
}

/// Offsets of the gauge card (mm).
pub const CARD_OFFSETS: [f64; 5] = [-0.2, -0.1, 0.0, 0.1, 0.2];

/// The 1:1 comparison sheet of a stone. `title` names the cut and the stone; `lines`
/// are data lines (dimensions, weight); `fr`: French texts.
pub fn stone_sheet(
    g: &Gem,
    title: &str,
    lines: &[String],
    magnify: Option<f64>,
    fr: bool,
) -> Sheet {
    let mut s = Sheet::new();
    let (l, w) = (g.spec.length, g.spec.width);
    let depth = g.top - g.bottom;
    s.text(12.0, 16.0, 4.5, title);
    s.text(
        12.0,
        22.0,
        2.8,
        if fr {
            "Gabarit à l'échelle 1:1 — posez la pierre sur les vues pour la comparer au modèle."
        } else {
            "1:1 template — lay the stone on the views to compare it with the model."
        },
    );
    s.scale_check(118.0, 28.0, fr);
    // Vues 1:1 : dessus, face (le long de la longueur), côté.
    let y0 = 58.0 + w.max(depth) / 2.0;
    // Vues espacées d'au moins 36 mm, pour que leurs légendes ne se chevauchent pas.
    let x_top = 20.0 + l / 2.0;
    let x_front = x_top + (l + 14.0).max(36.0);
    let x_side = x_front + (l / 2.0 + 14.0 + w / 2.0).max(36.0);
    let zm = (g.top + g.bottom) / 2.0;
    view(
        &mut s,
        g,
        [x_top, y0],
        1.0,
        [0.0, 0.0, 1.0],
        &|p| [p.x, p.y],
        true,
    );
    view(
        &mut s,
        g,
        [x_front, y0],
        1.0,
        [0.0, -1.0, 0.0],
        &|p| [p.x, p.z - zm],
        false,
    );
    view(
        &mut s,
        g,
        [x_side, y0],
        1.0,
        [1.0, 0.0, 0.0],
        &|p| [-p.y, p.z - zm],
        false,
    );
    let ylab = y0 + w.max(depth) / 2.0 + 6.0;
    let (t_top, t_front, t_side) = if fr {
        ("Dessus", "Face", "Côté")
    } else {
        ("Top", "Front", "Side")
    };
    s.text(x_top - l / 2.0, ylab, 2.5, t_top);
    s.text(
        x_top - l / 2.0,
        ylab + 3.5,
        2.2,
        format!("{} × {} mm", num(l, fr), num(w, fr)),
    );
    s.text(x_front - l / 2.0, ylab, 2.5, t_front);
    s.text(
        x_front - l / 2.0,
        ylab + 3.5,
        2.2,
        format!("{} mm", num(depth, fr)),
    );
    s.text(x_side - w / 2.0, ylab, 2.5, t_side);
    // Cotes de la vue de dessus.
    let yd = y0 + w / 2.0 + 2.0;
    s.line(
        vec![[x_top - l / 2.0, yd], [x_top + l / 2.0, yd]],
        false,
        Pen::Thin,
    );
    for x in [x_top - l / 2.0, x_top + l / 2.0] {
        s.line(vec![[x, yd - 1.0], [x, yd + 1.0]], false, Pen::Thin);
    }
    // Données.
    let mut y = ylab + 11.0;
    for line in lines {
        s.text(12.0, y, 2.8, line.clone());
        y += 4.2;
    }
    // Vue agrandie.
    let k = magnify.unwrap_or_else(|| magnification(l.max(w)));
    let ye = y + 6.0 + k * w / 2.0;
    s.text(
        12.0,
        y + 3.0,
        2.8,
        if fr {
            format!("Dessus agrandi × {k} (à comparer à la loupe ; les pointillés sont les arêtes du pavillon)")
        } else {
            format!("Top view enlarged × {k} (compare with a loupe; dashed: pavilion edges)")
        },
    );
    view(
        &mut s,
        g,
        [105.0, ye],
        k,
        [0.0, 0.0, 1.0],
        &|p| [p.x, p.y],
        true,
    );
    // Carte de calibres.
    let yc = (ye + k * w / 2.0 + 14.0).min(A4.1 - 26.0);
    s.text(
        12.0,
        yc - 4.0,
        2.8,
        if fr {
            "Carte de calibres : découpez les contours (−0,2 à +0,2 mm) ; la pierre passe juste dans le bon."
        } else {
            "Gauge card: cut out the outlines (−0.2 to +0.2 mm); the stone just fits the right one."
        },
    );
    let outline = &g.outline;
    let mut x = 14.0 + l / 2.0;
    for d in CARD_OFFSETS {
        let o = offset_polygon(outline, d);
        let c = [x, yc + w / 2.0 + 1.0];
        s.line(
            o.iter().map(|q| [c[0] + q[0], c[1] - q[1]]).collect(),
            true,
            Pen::Thick,
        );
        let label = if d == 0.0 {
            "0".to_string()
        } else {
            format!("{}{}", if d > 0.0 { "+" } else { "−" }, num(d.abs(), fr))
        };
        s.text(x - 2.0, yc + w + 6.0, 2.5, label);
        x += l + 8.0;
        if x + l / 2.0 > A4.0 - 10.0 {
            break;
        }
    }
    s.text(
        12.0,
        A4.1 - 8.0,
        2.2,
        if fr {
            "Gustave Poncelet — feuille générée ; les proportions sont celles du modèle."
        } else {
            "Gustave Poncelet — generated sheet; the proportions are those of the model."
        },
    );
    s
}

/// The printable photo target: a black 20 mm square (found automatically on the
/// photo), a light mm grid where the stone is laid, a ruler.
pub fn photo_target(fr: bool) -> Sheet {
    let mut s = Sheet::new();
    s.text(
        12.0,
        16.0,
        4.5,
        if fr {
            "Mire photo Gustave"
        } else {
            "Gustave photo target"
        },
    );
    let lines: [&str; 4] = if fr {
        [
            "1. Imprimez à 100 % ; vérifiez le carré de 10 mm à la règle.",
            "2. Posez la pierre à plat, table dessus, dans le quadrillage.",
            "3. Photographiez bien d'aplomb, de 20 à 30 cm, sans ombre ni flash.",
            "4. Le carré noir de 20 mm doit être entier sur la photo.",
        ]
    } else {
        [
            "1. Print at 100 %; check the 10 mm square with a ruler.",
            "2. Lay the stone flat, table up, in the grid.",
            "3. Shoot straight from above, 20 to 30 cm away, no shadow or flash.",
            "4. The black 20 mm square must be whole on the photo.",
        ]
    };
    for (i, l) in lines.iter().enumerate() {
        s.text(12.0, 24.0 + 4.5 * i as f64, 2.8, *l);
    }
    s.scale_check(118.0, 26.0, fr);
    // Carré noir de 20 mm.
    let (qx, qy) = (20.0, 60.0);
    s.items.push(Item::Fill(vec![
        [qx, qy],
        [qx + 20.0, qy],
        [qx + 20.0, qy + 20.0],
        [qx, qy + 20.0],
    ]));
    s.text(qx, qy + 25.0, 2.5, "20 mm");
    // Quadrillage de 100 × 80 mm.
    let (gx, gy, gw, gh) = (60.0, 60.0, 120.0, 100.0);
    for i in 0..=(gw as usize) {
        let x = gx + i as f64;
        s.line(
            vec![[x, gy], [x, gy + gh]],
            false,
            if i % 5 == 0 { Pen::Grid5 } else { Pen::Grid },
        );
    }
    for j in 0..=(gh as usize) {
        let y = gy + j as f64;
        s.line(
            vec![[gx, y], [gx + gw, y]],
            false,
            if j % 5 == 0 { Pen::Grid5 } else { Pen::Grid },
        );
    }
    s.text(
        gx,
        gy + gh + 6.0,
        2.5,
        if fr {
            "Quadrillage millimétré (traits forts tous les 5 mm)"
        } else {
            "Millimetre grid (bold lines every 5 mm)"
        },
    );
    s.text(12.0, A4.1 - 8.0, 2.2, "Gustave Poncelet — mire photo");
    s
}

/// Pen of an item: stroke width (mm), grey level (0 black … 1 white), dash.
fn pen(p: Pen) -> (f64, f64, Option<(f64, f64)>) {
    match p {
        Pen::Thick => (0.25, 0.0, None),
        Pen::Thin => (0.1, 0.0, None),
        Pen::Hidden => (0.08, 0.45, Some((0.6, 0.4))),
        Pen::Grid => (0.08, 0.82, None),
        Pen::Grid5 => (0.12, 0.65, None),
    }
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// SVG of a sheet, sized in millimetres (`width="210mm"`, view box in mm).
pub fn to_svg(s: &Sheet) -> String {
    let (w, h) = s.size;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" viewBox=\"0 0 {w} {h}\">"
    );
    let _ = writeln!(out, "<rect width=\"{w}\" height=\"{h}\" fill=\"white\"/>");
    for item in &s.items {
        match item {
            Item::Line {
                pts,
                closed,
                pen: p,
            } => {
                let (sw, grey, dash) = pen(*p);
                let g = (grey * 255.0).round() as u8;
                let d: Vec<String> = pts
                    .iter()
                    .map(|q| format!("{:.3},{:.3}", q[0], q[1]))
                    .collect();
                let tag = if *closed { "polygon" } else { "polyline" };
                let dash = dash.map_or(String::new(), |(a, b)| {
                    format!(" stroke-dasharray=\"{a} {b}\"")
                });
                let _ = writeln!(
                    out,
                    "<{tag} points=\"{}\" fill=\"none\" stroke=\"rgb({g},{g},{g})\" stroke-width=\"{sw}\" stroke-linejoin=\"round\"{dash}/>",
                    d.join(" ")
                );
            }
            Item::Fill(pts) => {
                let d: Vec<String> = pts
                    .iter()
                    .map(|q| format!("{:.3},{:.3}", q[0], q[1]))
                    .collect();
                let _ = writeln!(out, "<polygon points=\"{}\" fill=\"black\"/>", d.join(" "));
            }
            Item::Text { at, size, text } => {
                let _ = writeln!(
                    out,
                    "<text x=\"{:.2}\" y=\"{:.2}\" font-family=\"Helvetica, Arial, sans-serif\" font-size=\"{size}\">{}</text>",
                    at[0],
                    at[1],
                    xml(text)
                );
            }
        }
    }
    out.push_str("</svg>\n");
    out
}

/// Points per millimetre.
const PT: f64 = 72.0 / 25.4;

/// WinAnsi byte of a character (`?` when it has none).
fn winansi(c: char) -> u8 {
    match c {
        '—' => 0x97,
        '–' => 0x96,
        '’' => 0x92,
        '‘' => 0x91,
        '“' => 0x93,
        '”' => 0x94,
        '…' => 0x85,
        'œ' => 0x9C,
        'Œ' => 0x8C,
        '€' => 0x80,
        '−' => b'-',
        '\u{a0}' | '\u{202f}' => b' ',
        c if (c as u32) < 0x100 => c as u32 as u8,
        _ => b'?',
    }
}

/// PDF (ISO 32000-1 subset) of a sheet at its real size.
pub fn to_pdf(s: &Sheet) -> Vec<u8> {
    let (w, h) = s.size;
    let mut c: Vec<u8> = Vec::new();
    let p = |q: [f64; 2]| (q[0] * PT, (h - q[1]) * PT);
    let put = |c: &mut Vec<u8>, t: String| c.extend_from_slice(t.as_bytes());
    put(&mut c, "1 J 1 j\n".into());
    for item in &s.items {
        match item {
            Item::Line {
                pts,
                closed,
                pen: pn,
            } => {
                if pts.len() < 2 {
                    continue;
                }
                let (sw, grey, dash) = pen(*pn);
                let mut t = format!("{:.3} w {grey:.2} G ", sw * PT);
                match dash {
                    Some((a, b)) => {
                        let _ = write!(t, "[{:.2} {:.2}] 0 d ", a * PT, b * PT);
                    }
                    None => t.push_str("[] 0 d "),
                }
                let (x0, y0) = p(pts[0]);
                let _ = write!(t, "{x0:.3} {y0:.3} m ");
                for q in &pts[1..] {
                    let (x, y) = p(*q);
                    let _ = write!(t, "{x:.3} {y:.3} l ");
                }
                t.push_str(if *closed { "s\n" } else { "S\n" });
                put(&mut c, t);
            }
            Item::Fill(pts) => {
                let mut t = String::from("0 g ");
                for (i, q) in pts.iter().enumerate() {
                    let (x, y) = p(*q);
                    let _ = write!(t, "{x:.3} {y:.3} {} ", if i == 0 { "m" } else { "l" });
                }
                t.push_str("h f\n");
                put(&mut c, t);
            }
            Item::Text { at, size, text } => {
                let (x, y) = p(*at);
                put(
                    &mut c,
                    format!("0 g BT /F1 {:.2} Tf {x:.3} {y:.3} Td (", size * PT * 1.35),
                );
                for ch in text.chars() {
                    let b = winansi(ch);
                    match b {
                        b'(' | b')' | b'\\' => {
                            c.push(b'\\');
                            c.push(b);
                        }
                        0x20..=0x7e => c.push(b),
                        _ => c.extend_from_slice(format!("\\{b:03o}").as_bytes()),
                    }
                }
                put(&mut c, ") Tj ET\n".into());
            }
        }
    }
    let mut out: Vec<u8> = Vec::new();
    let mut offsets = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n");
    let objs: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
            w * PT,
            h * PT
        )
        .into_bytes(),
        {
            let mut v = format!("<< /Length {} >>\nstream\n", c.len()).into_bytes();
            v.extend_from_slice(&c);
            v.extend_from_slice(b"\nendstream");
            v
        },
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    ];
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1
        )
        .as_bytes(),
    );
    out
}

// ---------------------------------------------------------------------------------
// Impression 3D.

/// The stone alone, enlarged `scale` times, table down on the bed (z ≥ 0).
pub fn print_stone(g: &Gem, scale: f64) -> Result<Mesh, String> {
    let mut m = g.mesh("Stone")?;
    // Demi-tour autour de X : table en bas (posée sur le plateau).
    let top = g.top;
    for p in &mut m.positions {
        *p = Point3::new(p.x * scale, -p.y * scale, (top - p.z) * scale);
    }
    Mesh::new(m.positions, m.triangles, m.face_ids, m.faces).map_err(|e| e.to_string())
}

/// Ring of a plate outline matched to `inner` (same count): the point of the rounded
/// rectangle `a × b` in the direction of every inner vertex.
fn outer_ring(inner: &[[f64; 2]], a: f64, b: f64) -> Vec<[f64; 2]> {
    inner
        .iter()
        .map(|q| {
            let t = q[1].atan2(q[0]);
            let (c, s) = (t.cos(), t.sin());
            // Superellipse d'exposant 8 (rectangle arrondi), rayon dans la direction t.
            let r = ((c.abs() / a).powf(8.0) + (s.abs() / b).powf(8.0)).powf(-1.0 / 8.0);
            [r * c, r * s]
        })
        .collect()
}

/// Outline gauges: one plate per offset (mm, added to `clearance`), each pierced by
/// the girdle outline, side by side along X; `thickness` mm.
pub fn outline_gauges(
    g: &Gem,
    clearance: f64,
    thickness: f64,
    offsets: &[f64],
) -> Result<Mesh, String> {
    let (l, w) = (g.spec.length, g.spec.width);
    let margin = 3.0_f64.max(0.25 * w);
    let mut out = Mesh::default();
    let mut x = 0.0;
    for (i, d) in offsets.iter().enumerate() {
        let hole = offset_polygon(&g.outline, clearance + d);
        let (a, b) = (l / 2.0 + margin, w / 2.0 + margin);
        let outer = outer_ring(&hole, a, b);
        let lift = |r: &[[f64; 2]], z: f64| -> Vec<Point3> {
            r.iter().map(|q| Point3::new(q[0] + x, q[1], z)).collect()
        };
        let piece = loft(
            &[
                lift(&outer, 0.0),
                lift(&outer, thickness),
                lift(&hole, thickness),
                lift(&hole, 0.0),
            ],
            true,
        );
        out.append(&piece.mesh("Gauge", i as u32)?);
        // Repère : un plot sur la première plaque (la plus serrée).
        if i == 0 {
            let s = 0.8;
            let c = [x - a + 1.5, b - 1.5];
            let square = |z: f64| {
                vec![
                    Point3::new(c[0] - s, c[1] - s, z),
                    Point3::new(c[0] + s, c[1] - s, z),
                    Point3::new(c[0] + s, c[1] + s, z),
                    Point3::new(c[0] - s, c[1] + s, z),
                ]
            };
            let mark = loft(&[square(thickness - 0.01), square(thickness + 0.6)], false);
            out.append(&mark.mesh("Gauge", 100)?);
        }
        x += 2.0 * a + 3.0;
    }
    Ok(out)
}

/// Ear-clipping triangulation of a simple counter-clockwise polygon.
fn triangulate(poly: &[[f64; 2]]) -> Vec<[usize; 3]> {
    let mut idx: Vec<usize> = (0..poly.len()).collect();
    let mut out = Vec::new();
    let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let inside = |p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        cross(a, b, p) > 0.0 && cross(b, c, p) > 0.0 && cross(c, a, p) > 0.0
    };
    let mut guard = 0;
    while idx.len() > 3 && guard < 100_000 {
        guard += 1;
        let n = idx.len();
        let mut clipped = false;
        for k in 0..n {
            let (i0, i1, i2) = (idx[(k + n - 1) % n], idx[k], idx[(k + 1) % n]);
            let (a, b, c) = (poly[i0], poly[i1], poly[i2]);
            if cross(a, b, c) <= 1e-14 {
                continue;
            }
            if idx
                .iter()
                .any(|&j| j != i0 && j != i1 && j != i2 && inside(poly[j], a, b, c))
            {
                continue;
            }
            out.push([i0, i1, i2]);
            idx.remove(k);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

/// Extrudes a simple counter-clockwise polygon from `z0` to `z1`.
fn extrude(poly: &[[f64; 2]], z0: f64, z1: f64) -> Piece {
    let n = poly.len();
    let mut p = Piece::default();
    for q in poly {
        p.positions.push(Point3::new(q[0], q[1], z0));
    }
    for q in poly {
        p.positions.push(Point3::new(q[0], q[1], z1));
    }
    for t in triangulate(poly) {
        p.triangles.push([t[0] as u32, t[2] as u32, t[1] as u32]);
        p.triangles
            .push([(t[0] + n) as u32, (t[1] + n) as u32, (t[2] + n) as u32]);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let (a, b, c, d) = (i as u32, j as u32, (j + n) as u32, (i + n) as u32);
        p.triangles.push([a, b, c]);
        p.triangles.push([a, c, d]);
    }
    p
}

/// Profile gauge: a plate whose top edge has a notch shaped like the stone's side
/// silhouette below the girdle (offset by `clearance`), with straight walls up to the
/// table height. Laid table up in the notch, a stone of the right depth has its table
/// level with the top edge and its culet touching the bottom. `across`: silhouette
/// across the width instead of the length.
pub fn profile_gauge(
    g: &Gem,
    clearance: f64,
    thickness: f64,
    across: bool,
) -> Result<Mesh, String> {
    let pts: Vec<[f64; 2]> = g
        .positions
        .iter()
        .map(|p| [if across { p.y } else { p.x }, p.z])
        .collect();
    let hull = convex_hull(&pts);
    let sil = offset_polygon(&hull, clearance);
    let top = g.top + clearance;
    // Demi-silhouette du bas : points sous le haut du rondiste, de gauche à droite.
    let mut below: Vec<[f64; 2]> = sil
        .iter()
        .copied()
        .filter(|q| q[1] <= g.girdle_top)
        .collect();
    below.sort_by(|a, b| a[0].total_cmp(&b[0]));
    if below.len() < 3 {
        return Err("the stone has no pavilion to gauge".into());
    }
    let half = below.iter().map(|q| q[0].abs()).fold(0.0, f64::max);
    let margin = 4.0;
    let bottom = g.bottom - clearance - margin;
    let (xl, xr) = (-half - margin, half + margin);
    // Contour de la plaque (sens trigonométrique) : bas, côté droit, bord du haut,
    // encoche (du côté droit vers le gauche, en passant par le fond), bord du haut.
    let mut poly = vec![[xl, bottom], [xr, bottom], [xr, top]];
    let first = below[below.len() - 1];
    poly.push([first[0], top]);
    for q in below.iter().rev() {
        poly.push(*q);
    }
    let last = below[0];
    poly.push([last[0], top]);
    poly.push([xl, top]);
    poly.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
    // Plaque verticale : (x, z) du profil → (x, y) du plateau, épaisseur en z.
    let piece = extrude(&poly, 0.0, thickness);
    piece.mesh("Profile", 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jewelry::cut::Cut;
    use crate::jewelry::gem::GemSpec;

    fn oval() -> Gem {
        GemSpec::new(Cut::Oval, 7.0, Some(5.0))
            .build()
            .expect("oval")
    }

    #[test]
    fn the_svg_is_in_real_millimetres() {
        let g = oval();
        let s = stone_sheet(&g, "Ovale 7 × 5", &["x".into()], None, true);
        let svg = to_svg(&s);
        assert!(svg.contains("width=\"210mm\" height=\"297mm\" viewBox=\"0 0 210 297\""));
        // Le carré de contrôle mesure 10 unités du viewBox, donc 10 mm.
        let sq = s
            .items
            .iter()
            .find_map(|i| match i {
                Item::Line {
                    pts, closed: true, ..
                } if pts.len() == 4 => Some(pts.clone()),
                _ => None,
            })
            .expect("square");
        assert!((sq[1][0] - sq[0][0] - 10.0).abs() < 1e-12);
        assert!((sq[2][1] - sq[1][1] - 10.0).abs() < 1e-12);
        // La vue de dessus 1:1 mesure la longueur de la pierre.
        let top = s
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Line {
                    pts,
                    closed: true,
                    pen: Pen::Thick,
                } if pts.len() > 20 => Some(pts),
                _ => None,
            })
            .next()
            .expect("top view");
        let (lo, hi) = top
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), q| (a.min(q[0]), b.max(q[0])));
        assert!((hi - lo - 7.0).abs() < 0.01, "{}", hi - lo);
        assert_eq!(magnification(7.0), 10.0);
    }

    #[test]
    fn the_pdf_page_is_a4_at_real_size() {
        let pdf = to_pdf(&stone_sheet(&oval(), "Ovale — 7 × 5 mm", &[], None, true));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.starts_with("%PDF-1.4"));
        // 210 × 297 mm = 595,276 × 841,890 pt.
        assert!(
            text.contains("/MediaBox [0 0 595.276 841.890]"),
            "{}",
            &text[..300]
        );
        assert!(text.ends_with("%%EOF\n"));
        let xref: usize = text
            .rsplit("startxref\n")
            .next()
            .and_then(|t| t.lines().next())
            .and_then(|t| t.parse().ok())
            .expect("xref");
        assert_eq!(&pdf[xref..xref + 4], b"xref");
        // Carré de contrôle de 118 à 128 mm : 334,488 et 362,835 pt (10 mm = 28,346 pt).
        assert!(text.contains("334.488") && text.contains("362.835"));
        let target = to_pdf(&photo_target(true));
        assert!(String::from_utf8_lossy(&target).contains("h f"));
    }

    #[test]
    fn printable_checks_are_closed_solids() {
        let g = oval();
        let stone = print_stone(&g, 3.0).expect("stone");
        assert!(stone.edge_stats().is_closed_manifold());
        let bb = stone.bbox();
        assert!((bb.max.x - bb.min.x - 21.0).abs() < 0.05 && bb.min.z.abs() < 1e-9);
        let gauges = outline_gauges(&g, 0.1, 1.2, &CARD_OFFSETS).expect("gauges");
        assert!(gauges.edge_stats().is_closed_manifold());
        assert!(gauges.volume() > 0.0);
        let prof = profile_gauge(&g, 0.1, 1.5, false).expect("profile");
        assert!(prof.edge_stats().is_closed_manifold());
        assert!(prof.volume() > 0.0);
    }
}
