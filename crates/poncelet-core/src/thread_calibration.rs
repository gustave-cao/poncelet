//! Calibration part of the radial clearance of a 3D printer (lot I4 of doc 19, R-1857).
//!
//! Conception (français) : ADR-0025 §5. Le profil « Impression 3D » du filetage
//! modélisé creuse chaque filet du jeu radial choisi ; ce jeu dépend de l'imprimante.
//! La pièce d'étalonnage le fait trouver par l'essai : une plaque « écrous » percée de
//! taraudages modélisés au profil d'impression, chacun au jeu de sa colonne (0,10 /
//! 0,15 / 0,20 / 0,25 / 0,30 mm par défaut), et une barrette de tiges filetées
//! modélisées **au même profil et au même jeu que l'écrou de leur colonne** (lot J3 du
//! doc 19, FIL4-3 : la paire « 20 » est exactement ce que Poncelet fera d'une vis et
//! d'un écrou imprimés au jeu 0,20 — flancs de chaque pièce décalés du jeu, crête de la
//! tige abaissée et crête de l'écrou relevée de jeu / sin β, fonds au profil de base),
//! le jeu gravé en centièmes de millimètre sous chaque trou et chaque tige (chiffres à
//! sept segments : des rectangles disjoints, sans police de caractères). On imprime, on
//! visse la tige N dans l'écrou N ; le plus petit jeu qui se visse à la main sans point
//! dur est le jeu de l'imprimante, à saisir tel quel au profil « Impression 3D » des
//! pièces imprimées.
//!
//! [`calibration_steps`] rend les étapes d'un `core.batch` (une étape d'annulation,
//! tout ou rien, déterministe) : n'importe quel client (interface, ligne de commande,
//! assistant) construit la même pièce dans un document vide, modifiable ensuite comme
//! toute pièce, et l'exporte en STL / 3MF / STEP avec `design.export`.

use crate::threads::{fmt_num, parse_designation};
use serde_json::{Value as Json, json};

/// Names given to the objects of the calibration part (the interface gives them in its
/// language).
#[derive(Debug, Clone, PartialEq)]
pub struct CalibrationNames {
    /// Plate of the tapped holes (body).
    pub nuts: String,
    /// Bar of the studs (body).
    pub studs: String,
    /// Prefix of the sketches.
    pub sketch: String,
    /// Prefix of the holes.
    pub hole: String,
    /// Prefix of the threads.
    pub thread: String,
    /// Prefix of the engravings.
    pub engraving: String,
}

impl Default for CalibrationNames {
    fn default() -> Self {
        Self {
            nuts: "Nuts".into(),
            studs: "Studs".into(),
            sketch: "Sketch".into(),
            hole: "Hole".into(),
            thread: "Thread".into(),
            engraving: "Engraving".into(),
        }
    }
}

/// What the calibration part tests.
#[derive(Debug, Clone, PartialEq)]
pub struct Calibration {
    /// Thread size (a standard designation, `M8` by default).
    pub designation: String,
    /// Radial clearances tried, one column each (mm).
    pub clearances: Vec<f64>,
    /// Engrave the clearance (hundredths of a millimetre) under each hole and stud.
    pub engrave: bool,
    /// Object names.
    pub names: CalibrationNames,
}

/// Clearances tried by default (mm).
pub const DEFAULT_CLEARANCES: [f64; 5] = [0.1, 0.15, 0.2, 0.25, 0.3];

impl Default for Calibration {
    fn default() -> Self {
        Self {
            designation: "M8".into(),
            clearances: DEFAULT_CLEARANCES.to_vec(),
            engrave: true,
            names: CalibrationNames::default(),
        }
    }
}

/// Segments of a seven-segment digit: a, b, c, d, e, f, g (top, top right, bottom
/// right, bottom, bottom left, top left, middle).
fn segments(digit: u32) -> [bool; 7] {
    match digit {
        0 => [true, true, true, true, true, true, false],
        1 => [false, true, true, false, false, false, false],
        2 => [true, true, false, true, true, false, true],
        3 => [true, true, true, true, false, false, true],
        4 => [false, true, true, false, false, true, true],
        5 => [true, false, true, true, false, true, true],
        6 => [true, false, true, true, true, true, true],
        7 => [true, true, true, false, false, false, false],
        8 => [true; 7],
        _ => [true, true, true, true, false, true, true],
    }
}

/// Width of a seven-segment digit of height `h`, and the advance from a digit to the
/// next one.
fn digit_size(h: f64) -> (f64, f64) {
    (0.6 * h, 0.95 * h)
}

/// Disjoint rectangles `[x, y, w, h]` (mm) drawing `text` (digits) in seven segments,
/// lower left corner at `at`, digits `h` high. No two rectangles touch: each one is a
/// closed contour of its own.
pub fn digit_rectangles(text: &str, at: [f64; 2], h: f64) -> Vec<[f64; 4]> {
    let (w, advance) = digit_size(h);
    let t = 0.14 * h;
    let g = 0.05 * h;
    let half = 0.5 * h;
    let mut out = Vec::new();
    for (k, c) in text.chars().filter_map(|c| c.to_digit(10)).enumerate() {
        let x0 = at[0] + k as f64 * advance;
        let y0 = at[1];
        let horiz = |y: f64| [x0 + t + g, y, w - 2.0 * (t + g), t];
        let upper = |x: f64| [x, y0 + half + g, t, half - 2.0 * g];
        let lower = |x: f64| [x, y0 + g, t, half - 2.0 * g];
        let all = [
            horiz(y0 + h - t),
            upper(x0 + w - t),
            lower(x0 + w - t),
            horiz(y0),
            lower(x0),
            upper(x0),
            horiz(y0 + half - 0.5 * t),
        ];
        for (on, r) in segments(c).iter().zip(all) {
            if *on {
                out.push(r);
            }
        }
    }
    out
}

/// Width of `text` drawn by [`digit_rectangles`].
pub fn digits_width(text: &str, h: f64) -> f64 {
    let (w, advance) = digit_size(h);
    let n = text.chars().filter(char::is_ascii_digit).count();
    if n == 0 {
        0.0
    } else {
        (n - 1) as f64 * advance + w
    }
}

/// Label of a clearance: hundredths of a millimetre (`0.15` → `15`).
pub fn clearance_label(c: f64) -> String {
    format!("{}", (c * 100.0).round() as i64)
}

/// Steps of the `core.batch` building the calibration part in an empty document.
pub fn calibration_steps(c: &Calibration) -> Result<Vec<Json>, String> {
    let d = parse_designation(&c.designation).map_err(|e| e.to_string())?;
    if d.spec.taper.is_some() {
        return Err("the calibration part takes a parallel thread (M8, 1/4-20 UNC…)".into());
    }
    if c.clearances.is_empty() || c.clearances.iter().any(|x| !(x.is_finite() && *x >= 0.0)) {
        return Err("give one clearance or more, each ≥ 0 mm".into());
    }
    // Jeux au-delà de ce que la taille permet (lot K2) : écartés, la pièce garde ceux qui
    // laissent un filet (M6 : 0,10 à 0,20 mm).
    let max = crate::threads::relief::max_print_clearance(d.spec);
    let kept: Vec<f64> = c
        .clearances
        .iter()
        .copied()
        .filter(|x| *x <= max + 1e-9)
        .collect();
    if kept.is_empty() {
        return Err(format!(
            "every clearance is too large for {} (at most {} mm)",
            d.spec.row_name(),
            fmt_num(max)
        ));
    }
    let c = &Calibration {
        clearances: kept,
        ..c.clone()
    };
    let n = &c.names;
    let major = d.spec.major_mm;
    let pitch = d.spec.pitch_mm;
    let row = d.spec.row_name();
    let mm = |v: f64| json!(format!("{} mm", fmt_num((v * 1e4).round() / 1e4)));
    let count = c.clearances.len();
    // Colonnes : pas de 2,2 × d (au moins d + 8 mm) ; bande de gravure de 8 mm.
    let col = (2.2 * major).max(major + 8.0);
    let band = if c.engrave { 8.0 } else { 3.0 };
    let width = col * count as f64;
    let nut_h = band + 2.0 * major + 4.0;
    let nut_t = major.max(6.0);
    let stud_y0 = nut_h + 10.0;
    let stud_h = band + 2.0 * major + 4.0;
    let stud_t = 4.0;
    let x_of = |i: usize| col * (i as f64 + 0.5);
    let hole_y = band + major + 2.0;
    let stud_y = stud_y0 + band + major + 2.0;
    let mut steps = Vec::new();
    let mut step = |op: &str, params: Json| steps.push(json!({"op": op, "params": params}));
    let sk = |k: u32| format!("{}{k}", n.sketch);
    // Plaque des taraudages.
    step("sketch.create", json!({"name": sk(1)}));
    step(
        "sketch.rectangle",
        json!({"sketch": sk(1), "corner": [0, 0], "width": mm(width), "height": mm(nut_h)}),
    );
    step(
        "design.extrude",
        json!({"name": n.nuts, "profile": sk(1), "distance": mm(nut_t)}),
    );
    // Barrette des tiges, à côté.
    step("sketch.create", json!({"name": sk(2)}));
    step(
        "sketch.rectangle",
        json!({"sketch": sk(2), "corner": [0, stud_y0], "width": mm(width), "height": mm(stud_h)}),
    );
    step(
        "design.extrude",
        json!({"name": n.studs, "profile": sk(2), "distance": mm(stud_t), "operation": "new"}),
    );
    // Gravure des jeux, en centièmes de millimètre (avant les filetages : la face du
    // dessus garde son nom simple).
    if c.engrave {
        let h = 6.0;
        for (k, (body, y0)) in [(n.nuts.as_str(), 1.0), (n.studs.as_str(), stud_y0 + 1.0)]
            .into_iter()
            .enumerate()
        {
            let name = sk(3 + k as u32);
            step(
                "design.sketch.create",
                json!({"name": name, "face": format!("{body}/end"), "body": body}),
            );
            for (i, cl) in c.clearances.iter().enumerate() {
                let label = clearance_label(*cl);
                let text_w = digits_width(&label, h);
                for r in digit_rectangles(&label, [x_of(i) - 0.5 * text_w, y0], h) {
                    step(
                        "sketch.rectangle",
                        json!({"sketch": name, "corner": [r[0], r[1]], "width": mm(r[2]),
                               "height": mm(r[3])}),
                    );
                }
            }
            step(
                "design.extrude",
                json!({"name": format!("{}{}", n.engraving, k + 1), "profile": name,
                       "distance": "0.6 mm", "direction": "reverse", "operation": "cut",
                       "target": body}),
            );
        }
    }
    // Taraudages et tiges modélisés, profil « Impression 3D », un jeu par colonne : la
    // tige et l'écrou d'une colonne portent le même jeu (FIL4-3).
    for (i, cl) in c.clearances.iter().enumerate() {
        step(
            "design.thread",
            json!({"target": n.nuts, "points": [[x_of(i), hole_y, nut_t]], "designation": row,
                   "representation": "modeled", "profile": "print", "clearance": mm(*cl),
                   "length": mm(nut_t), "hole_depth": mm(nut_t + 2.0),
                   "hole_prefix": n.hole, "name": format!("{}{}", n.thread, 2 * i + 1)}),
        );
        step(
            "design.thread",
            json!({"target": n.studs, "points": [[x_of(i), stud_y, stud_t]], "designation": row,
                   "kind": "external", "stud_length": mm(nut_t + 4.0),
                   "chamfer": mm((0.5 * pitch).min(0.2 * major)),
                   "representation": "modeled", "profile": "print", "clearance": mm(*cl),
                   "name": format!("{}{}", n.thread, 2 * i + 2)}),
        );
    }
    Ok(steps)
}
