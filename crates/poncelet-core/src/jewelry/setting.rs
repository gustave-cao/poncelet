//! Settings around a stone: prong heads, bezels, channel, tension, illusion plate,
//! bead, flush and plain seats.
//!
//! Conception (français, doc 22 §5) : un serti est construit **dans le repère de sa
//! pierre** (origine au centre du rondiste, table vers +Z) à partir de ce que la
//! fonction `design.gem` publie (contour du rondiste, hauteurs, coins, enveloppe), puis
//! posé avec elle. Il se compose :
//! - de pièces **ajoutées** (griffes, rails de galerie, parois, mâchoires…) réunies par
//!   le noyau ;
//! - de pièces **enlevées**, dont toujours la **fraise** (« cutter ») : la forme de la
//!   pierre agrandie du jeu, qui creuse le siège à l'angle du pavillon, éventuellement
//!   prolongée d'un trou de lumière sous la colette et d'une ouverture au-dessus du
//!   rondiste ;
//! - de pièces ajoutées **après** l'enlèvement (les grains d'un serti grain).
//!
//! Les sertis `bead`, `flush` et `seat` travaillent dans un corps existant (une plaque,
//! un corps de bague) : la fraise y est enlevée. Les autres forment un corps de métal à
//! part (ou fusionné avec une cible). Toutes les cotes ont une valeur par défaut tirée de
//! la pierre (doc 22 §5, sources dans `PROVENANCE.md`) et se modifient une à une.

use super::gem::{Corner, GemDims};
use super::mesh::{Piece, cuboid, loft, offset, prism, ring, scaled, sphere, tube};
use kernel_api::gustave_math::Point3;
use serde::{Deserialize, Serialize};

/// What a setting needs to know about its stone (published by `design.gem` as its
/// `gem` output).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GemInfo {
    /// Cut identifier.
    pub cut: String,
    /// Construction family (`brilliant`, `step`, `cabochon`, `briolette`, `rose`).
    pub family: String,
    /// Material identifier of the stone.
    pub material: String,
    /// Girdle outline in plan (mm, stone frame, counter-clockwise).
    pub outline: Vec<[f64; 2]>,
    /// Girdle top and bottom, table (top) and culet (bottom) heights (mm).
    pub girdle_top: f64,
    /// See `girdle_top`.
    pub girdle_bottom: f64,
    /// See `girdle_top`.
    pub top: f64,
    /// See `girdle_top`.
    pub bottom: f64,
    /// Corners and points (prong places).
    pub corners: Vec<Corner>,
    /// `(z, scale)` envelope from culet to table ([`super::gem::Gem::envelope`]).
    pub envelope: Vec<[f64; 2]>,
    /// Main dimensions.
    pub dims: GemDims,
    /// Stone → world transform (3 × 4 rows).
    pub transform: [[f64; 4]; 3],
}

impl GemInfo {
    fn width(&self) -> f64 {
        self.dims.width_mm.min(self.dims.length_mm)
    }

    fn crown(&self) -> f64 {
        (self.top - self.girdle_top).max(0.0)
    }

    fn pavilion(&self) -> f64 {
        (self.girdle_bottom - self.bottom).max(0.0)
    }

    fn flat_back(&self) -> bool {
        self.pavilion() < 0.05 * self.width()
    }

    /// Envelope scale at height `z` (linear between levels).
    fn scale_at(&self, z: f64) -> f64 {
        let e = &self.envelope;
        if e.is_empty() {
            return 1.0;
        }
        if z <= e[0][0] {
            return e[0][1];
        }
        for w in e.windows(2) {
            if z <= w[1][0] {
                let t = (z - w[0][0]) / (w[1][0] - w[0][0]).max(1e-12);
                return w[0][1] + (w[1][1] - w[0][1]) * t;
            }
        }
        e[e.len() - 1][1]
    }

    /// Distance from the centre to `poly` in plan direction `u`.
    fn reach_of(poly: &[[f64; 2]], u: [f64; 2]) -> f64 {
        let n = poly.len();
        let mut best: f64 = 0.0;
        for i in 0..n {
            let (p, q) = (poly[i], poly[(i + 1) % n]);
            let e = [q[0] - p[0], q[1] - p[1]];
            let den = u[0] * e[1] - u[1] * e[0];
            if den.abs() < 1e-15 {
                continue;
            }
            let t = (p[0] * e[1] - p[1] * e[0]) / den;
            let s = (p[0] * u[1] - p[1] * u[0]) / den;
            if t > 0.0 && (-1e-9..=1.0 + 1e-9).contains(&s) {
                best = best.max(t);
            }
        }
        best
    }
}

/// Kind of setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    /// Prong (claw) head with gallery rails; V prongs on points.
    Prong,
    /// Full bezel (closed collet).
    Bezel,
    /// Half bezel: the bezel open on the long sides.
    HalfBezel,
    /// Channel: two rails holding the girdle in a groove.
    Channel,
    /// Tension: two jaws pressing the girdle in notches.
    Tension,
    /// Illusion: a plate around a small stone.
    Illusion,
    /// Bead (grain): seat cut in a body and beads raised over the girdle.
    Bead,
    /// Flush (gypsy): stone sunk into a body, girdle under the surface.
    Flush,
    /// Seat only: the stone's housing cut into a body (pavilion angle, light hole).
    Seat,
}

/// Every setting style.
pub const STYLES: &[Style] = &[
    Style::Prong,
    Style::Bezel,
    Style::HalfBezel,
    Style::Channel,
    Style::Tension,
    Style::Illusion,
    Style::Bead,
    Style::Flush,
    Style::Seat,
];

impl Style {
    /// Stable identifier.
    pub fn id(self) -> &'static str {
        match self {
            Style::Prong => "prong",
            Style::Bezel => "bezel",
            Style::HalfBezel => "half_bezel",
            Style::Channel => "channel",
            Style::Tension => "tension",
            Style::Illusion => "illusion",
            Style::Bead => "bead",
            Style::Flush => "flush",
            Style::Seat => "seat",
        }
    }

    /// French name.
    pub fn name_fr(self) -> &'static str {
        match self {
            Style::Prong => "Chaton à griffes",
            Style::Bezel => "Serti clos",
            Style::HalfBezel => "Serti demi-clos",
            Style::Channel => "Serti rail",
            Style::Tension => "Serti tension",
            Style::Illusion => "Serti illusion",
            Style::Bead => "Serti grain",
            Style::Flush => "Serti massé (affleurant)",
            Style::Seat => "Logement de pierre",
        }
    }

    /// Looks a style up by identifier or French / English name (accents ignored).
    pub fn parse(text: &str) -> Option<Style> {
        let k = super::cut::normalise(text);
        let alias: &[(&str, Style)] = &[
            ("claw", Style::Prong),
            ("griffes", Style::Prong),
            ("chaton", Style::Prong),
            ("head", Style::Prong),
            ("clos", Style::Bezel),
            ("serti clos", Style::Bezel),
            ("collet", Style::Bezel),
            ("demi clos", Style::HalfBezel),
            ("rail", Style::Channel),
            ("serti rail", Style::Channel),
            ("grain", Style::Bead),
            ("pave", Style::Bead),
            ("gypsy", Style::Flush),
            ("masse", Style::Flush),
            ("logement", Style::Seat),
            ("cutter", Style::Seat),
            ("siege", Style::Seat),
        ];
        STYLES
            .iter()
            .copied()
            .find(|s| {
                [s.id(), s.name_fr(), s.name_en()]
                    .iter()
                    .any(|n| super::cut::normalise(n) == k)
            })
            .or_else(|| alias.iter().find(|(a, _)| *a == k).map(|(_, s)| *s))
    }

    /// English name.
    pub fn name_en(self) -> &'static str {
        match self {
            Style::Prong => "Prong head",
            Style::Bezel => "Bezel",
            Style::HalfBezel => "Half bezel",
            Style::Channel => "Channel",
            Style::Tension => "Tension",
            Style::Illusion => "Illusion",
            Style::Bead => "Bead (pavé)",
            Style::Flush => "Flush (gypsy)",
            Style::Seat => "Stone seat",
        }
    }

    /// `true` for styles that work in an existing body (`target` required).
    pub fn on_target(self) -> bool {
        matches!(self, Style::Bead | Style::Flush | Style::Seat)
    }
}

/// State of a setting: before the stone is set (as cast) or after (finished piece).
///
/// Conception (français, doc 22 §5.4, ADR-0040) : l'état est un **paramètre de la
/// fonction** `design.setting`, pas un mode d'affichage : il change la géométrie, donc le
/// fichier exporté (STL pour la fonte = état ouvert, le plus souvent). L'export peut
/// imposer un état à tous les sertis sans modifier le document (`setting_state`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Set (closed): prongs bent over the crown, bezel burnished, beads pushed over,
    /// rails closed, tension jaws on the girdle: the finished piece.
    #[default]
    Set,
    /// Open (before setting, as cast): straight or slightly splayed prongs left long,
    /// straight bezel standing above the girdle, beads raised, rails and tension jaws
    /// apart, clean-up allowance in place.
    Open,
}

impl State {
    /// Stable identifier (`set`, `open`).
    pub fn id(self) -> &'static str {
        match self {
            State::Set => "set",
            State::Open => "open",
        }
    }

    /// Looks a state up (`set`, `closed`, `serti`, `ferme`; `open`, `cast`, `ouvert`,
    /// `fonte`; accents ignored).
    pub fn parse(text: &str) -> Option<State> {
        Some(match super::cut::normalise(text).as_str() {
            "set" | "closed" | "close" | "serti" | "ferme" | "finished" | "fini" => State::Set,
            "open" | "opened" | "cast" | "ouvert" | "fonte" | "avant sertissage" => State::Open,
            _ => return None,
        })
    }
}

// Valeurs de l'état ouvert : sources et statut dans `PROVENANCE.md`, « Sertis ouverts ».
/// Default clean-up allowance of an open setting (mm): extra metal on prongs and walls,
/// removed when the casting is cleaned up and polished (production removes up to
/// 0.2 mm in all).
pub const OPEN_ALLOWANCE: f64 = 0.1;
/// Default outward splay of the prongs of an open head, beyond their set position
/// (degrees): the stone drops in between them.
pub const OPEN_SPLAY_DEG: f64 = 5.0;
/// Height of the tips of open (uncut) prongs above the table (mm).
pub const OPEN_PRONG_OVER_TABLE: f64 = 0.8;
/// Depth of the pre-modelled bearing in an open prong, fraction of its diameter (the
/// setter deepens it to 33–50 %; Stuller models at most 25 %).
pub const OPEN_SEAT: f64 = 0.22;
/// Height of the bearing notch of open prongs above the girdle, fraction of the crown.
pub const OPEN_BEARING_CROWN: f64 = 0.25;
/// Gap between the girdle and each open channel rail (mm).
pub const OPEN_CHANNEL_GAP: f64 = 0.05;
/// Clearance between the girdle and each open tension jaw (mm), beyond the setting
/// clearance: the band is spread just enough for the stone to pass.
pub const OPEN_TENSION_SPREAD: f64 = 0.05;

/// Parameters of a setting; `None` takes the default derived from the stone.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SettingParams {
    /// Number of prongs (prong head).
    pub prongs: Option<u32>,
    /// Prong diameter (mm).
    pub prong_diameter: Option<f64>,
    /// Wall thickness: bezel, channel rails, illusion plate (mm).
    pub wall: Option<f64>,
    /// Height of the bezel / rails above the girdle (mm).
    pub lip: Option<f64>,
    /// Clearance between stone and metal (mm).
    pub clearance: Option<f64>,
    /// Light hole under the culet, % of the stone width (0: none).
    pub hole_pct: Option<f64>,
    /// Openings (ajours) in a bezel wall below the girdle.
    pub openings: Option<u32>,
    /// Before (`open`) or after (`set`, default) setting the stone.
    pub state: Option<State>,
    /// Clean-up allowance of the open state (mm).
    pub allowance: Option<f64>,
    /// Outward splay of open prongs (degrees).
    pub splay: Option<f64>,
}

/// Parameters actually used (defaults filled in).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Resolved {
    /// Style identifier.
    pub style: Style,
    /// Prongs (prong head; 0 otherwise).
    pub prongs: u32,
    /// Of which V prongs on points.
    pub v_prongs: u32,
    /// Prong diameter (mm).
    pub prong_diameter: f64,
    /// Wall thickness (mm).
    pub wall: f64,
    /// Height above the girdle (mm).
    pub lip: f64,
    /// Clearance (mm).
    pub clearance: f64,
    /// Light hole, % of the width.
    pub hole_pct: f64,
    /// Openings in the wall.
    pub openings: u32,
    /// Bead diameter (bead setting, mm).
    pub bead_diameter: f64,
    /// State built.
    pub state: State,
    /// Clean-up allowance (open state; 0 when set).
    pub allowance: f64,
    /// Outward splay of open prongs (degrees; 0 when set).
    pub splay: f64,
}

/// Geometry of a setting in the stone frame.
#[derive(Debug, Clone, Default)]
pub struct SettingGeometry {
    /// Pieces joined into the metal body (empty for settings in a target).
    pub add: Vec<Piece>,
    /// Pieces removed (the cutter first).
    pub cuts: Vec<Piece>,
    /// Pieces added after the removal (beads).
    pub extra: Vec<Piece>,
    /// Casting warnings (thin metal…).
    pub warnings: Vec<String>,
}

/// Why a setting does not suit its stone (the setting then needs repair).
pub fn incompatibility(style: Style, gem: &GemInfo) -> Option<String> {
    if gem.family == "briolette" {
        return Some("a briolette is hung by a bail or a cap, it cannot be set in a seat".into());
    }
    if gem.flat_back()
        && matches!(
            style,
            Style::Bead | Style::Flush | Style::Channel | Style::Tension
        )
    {
        return Some(format!(
            "a {} setting needs a stone with a pavilion; `{}` has a flat back (use a bezel or prongs)",
            style.id(),
            gem.cut
        ));
    }
    if style == Style::Tension
        && !matches!(gem.material.as_str(), "diamond" | "corundum" | "moissanite")
    {
        return Some(format!(
            "a tension setting needs a hard stone (diamond, sapphire, ruby, moissanite), not `{}`",
            gem.material
        ));
    }
    None
}

/// Error of a setting parameter.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamError {
    /// Parameter at fault.
    pub key: &'static str,
    /// Explanation.
    pub message: String,
}

fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    x.max(lo).min(hi)
}

/// Fills the defaults from the stone and checks the values.
pub fn resolve(style: Style, gem: &GemInfo, p: &SettingParams) -> Result<Resolved, ParamError> {
    let w = gem.width();
    let pointed = gem.corners.iter().filter(|c| c.pointed).count() as u32;
    let corners = gem.corners.len() as u32;
    let prongs = p.prongs.unwrap_or(
        if corners >= 3 && gem.family != "step" && pointed == corners {
            // Taille à pointes seulement (triangle, princesse) : une griffe par pointe.
            corners
        } else if corners >= 4 {
            4
        } else if pointed > 0 {
            // Poire, cœur, navette : griffes en V aux pointes et griffes latérales.
            match gem.cut.as_str() {
                "heart" => 3,
                "marquise" => 6,
                _ => 5,
            }
        } else if w < 6.0 {
            4
        } else {
            6
        },
    );
    let r = Resolved {
        style,
        prongs: if style == Style::Prong { prongs } else { 0 },
        v_prongs: if style == Style::Prong {
            pointed.min(prongs)
        } else {
            0
        },
        prong_diameter: p.prong_diameter.unwrap_or(clamp(0.13 * w, 0.6, 1.3)),
        wall: p.wall.unwrap_or(match style {
            Style::Channel => {
                if w < 1.8 {
                    0.5
                } else if w <= 2.5 {
                    0.65
                } else {
                    0.8
                }
            }
            Style::Tension => clamp(0.35 * w, 2.0, 3.0),
            Style::Illusion => clamp(0.35 * w, 0.8, 3.0),
            _ => clamp(0.1 * w, 0.45, 1.0),
        }),
        lip: p.lip.unwrap_or(match style {
            Style::Channel => 0.15,
            _ => clamp(0.1 * w, 0.4, 0.8).min(0.7 * gem.crown().max(0.6)),
        }),
        clearance: p.clearance.unwrap_or(0.05),
        hole_pct: p.hole_pct.unwrap_or(match style {
            Style::Bead | Style::Seat => 75.0,
            Style::Flush | Style::Illusion | Style::Channel => 60.0,
            Style::Bezel | Style::HalfBezel if gem.flat_back() => 60.0,
            _ => 0.0,
        }),
        openings: p.openings.unwrap_or(0),
        bead_diameter: clamp(0.12 * w, 0.4, 0.7),
        state: p.state.unwrap_or_default(),
        allowance: 0.0,
        splay: 0.0,
    };
    let mut r = r;
    if r.state == State::Open {
        r.allowance = p.allowance.unwrap_or(OPEN_ALLOWANCE);
        r.splay = p.splay.unwrap_or(OPEN_SPLAY_DEG);
    }
    if !(r.allowance.is_finite() && (0.0..=0.5).contains(&r.allowance)) {
        return Err(ParamError {
            key: "allowance",
            message: "`allowance` must be between 0 and 0.5 mm".into(),
        });
    }
    if !(r.splay.is_finite() && (0.0..=20.0).contains(&r.splay)) {
        return Err(ParamError {
            key: "splay",
            message: "`splay` must be between 0 and 20 degrees".into(),
        });
    }
    let positive = |key: &'static str, x: f64, hi: f64| {
        if x.is_finite() && x > 0.0 && x <= hi {
            Ok(())
        } else {
            Err(ParamError {
                key,
                message: format!("`{key}` must be positive and at most {hi} mm (got {x})"),
            })
        }
    };
    positive("prong_diameter", r.prong_diameter, 5.0)?;
    positive("wall", r.wall, 10.0)?;
    positive("lip", r.lip, 10.0)?;
    if !(r.clearance.is_finite() && (0.0..=1.0).contains(&r.clearance)) {
        return Err(ParamError {
            key: "clearance",
            message: "`clearance` must be between 0 and 1 mm".into(),
        });
    }
    if !(r.hole_pct.is_finite() && (0.0..=95.0).contains(&r.hole_pct)) {
        return Err(ParamError {
            key: "hole_pct",
            message: "`hole_pct` must be between 0 and 95 %".into(),
        });
    }
    if style == Style::Prong && !(3..=12).contains(&r.prongs) {
        return Err(ParamError {
            key: "prongs",
            message: "a prong head has 3 to 12 prongs".into(),
        });
    }
    if r.openings > 12 {
        return Err(ParamError {
            key: "openings",
            message: "at most 12 openings".into(),
        });
    }
    Ok(r)
}

/// The cutter: the stone enlarged by the clearance, with an optional light hole
/// under the culet. Above the girdle it follows the crown (`follow_crown`: prongs and
/// lips keep their hold over the crown) or rises straight (`top_scale` of the
/// outline) for an opening.
#[allow(clippy::too_many_arguments)]
fn cutter(
    gem: &GemInfo,
    poly: &[[f64; 2]],
    c: f64,
    hole: f64,
    follow_crown: bool,
    top_scale: f64,
    above: f64,
    below: f64,
) -> Piece {
    let mut levels: Vec<[f64; 2]> = Vec::new();
    let s_hole = hole / 100.0;
    if s_hole > 0.0 {
        levels.push([gem.bottom - below, s_hole]);
        let mut z_meet = gem.girdle_bottom;
        for w in gem.envelope.windows(2) {
            if w[1][1] >= s_hole {
                let t = ((s_hole - w[0][1]) / (w[1][1] - w[0][1]).max(1e-12)).clamp(0.0, 1.0);
                z_meet = w[0][0] + (w[1][0] - w[0][0]) * t;
                break;
            }
        }
        levels.push([z_meet, s_hole]);
    } else {
        levels.push([gem.bottom - c, 0.02]);
    }
    for e in &gem.envelope {
        if e[0] > gem.girdle_top + 1e-9 {
            break;
        }
        if e[1] > s_hole {
            levels.push(*e);
        }
    }
    if follow_crown {
        for e in &gem.envelope {
            if e[0] > gem.girdle_top + 1e-9 {
                levels.push(*e);
            }
        }
        let last = levels.last().map_or(0.5, |l| l[1]);
        levels.push([gem.top + above, last]);
    } else {
        if top_scale < 1.0 {
            levels.push([gem.girdle_top + 0.05, top_scale]);
        }
        levels.push([gem.top + above, top_scale]);
    }
    let mut rings = Vec::new();
    let mut last_z = f64::NEG_INFINITY;
    for [z, s] in levels {
        if z <= last_z + 1e-6 {
            continue;
        }
        last_z = z;
        rings.push(ring(&offset(&scaled(poly, s), c), z));
    }
    loft(&rings, false)
}

/// Convex hull of a plan polygon (counter-clockwise).
fn convex_hull(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut p: Vec<[f64; 2]> = points.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let mut lower: Vec<[f64; 2]> = Vec::new();
    for &q in &p {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], q) <= 1e-12
        {
            lower.pop();
        }
        lower.push(q);
    }
    let mut upper: Vec<[f64; 2]> = Vec::new();
    for &q in p.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], q) <= 1e-12
        {
            upper.pop();
        }
        upper.push(q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Closed loop resampled to about 64 points and smoothed (rounded corners), so that
/// a wire following it does not fold on itself in the corners.
fn smooth(poly: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let n = poly.len();
    let per: f64 = (0..n)
        .map(|i| {
            let (p, q) = (poly[i], poly[(i + 1) % n]);
            (q[0] - p[0]).hypot(q[1] - p[1])
        })
        .sum();
    let step = per / 64.0;
    let mut dense = Vec::new();
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let k = (((q[0] - p[0]).hypot(q[1] - p[1])) / step).ceil().max(1.0) as usize;
        for j in 0..k {
            // Décalé d'un tiers de pas : pas de sommet du fil pile dans l'axe d'une
            // griffe (contact exact pour le noyau polyédrique).
            let t = (j as f64 + 0.37) / k as f64;
            dense.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
        }
    }
    // Assez de passes pour que le rayon des coins dépasse le diamètre du fil (sinon
    // le tube se replie sur lui-même dans les coins d'une princesse).
    for _ in 0..30 {
        let m = dense.len();
        dense = (0..m)
            .map(|i| {
                let (a, b, c) = (dense[(i + m - 1) % m], dense[i], dense[(i + 1) % m]);
                [
                    0.25 * a[0] + 0.5 * b[0] + 0.25 * c[0],
                    0.25 * a[1] + 0.5 * b[1] + 0.25 * c[1],
                ]
            })
            .collect();
    }
    dense
}

/// Plan unit vector at polar angle `a`.
fn dir(a: f64) -> [f64; 2] {
    [a.cos(), a.sin()]
}

/// Prong places: `(unit direction from the centre, outward normal, V prong)`.
fn prong_places(gem: &GemInfo, n: u32) -> Vec<([f64; 2], [f64; 2], bool)> {
    let unit = |v: [f64; 2]| {
        let l = (v[0] * v[0] + v[1] * v[1]).sqrt().max(1e-12);
        [v[0] / l, v[1] / l]
    };
    let mut out = Vec::new();
    let pointed: Vec<&Corner> = gem.corners.iter().filter(|c| c.pointed).collect();
    if !gem.corners.is_empty()
        && (pointed.len() == gem.corners.len() || gem.corners.len() as u32 == n)
    {
        for c in gem.corners.iter().take(n as usize) {
            out.push((unit(c.at), c.dir, c.pointed));
        }
    } else {
        for c in &pointed {
            out.push((unit(c.at), c.dir, true));
        }
    }
    let rest = n as usize - out.len().min(n as usize);
    if rest > 0 {
        // Griffes latérales réparties entre les pointes (ou régulièrement).
        let angles: Vec<f64> = match (pointed.len(), gem.cut.as_str()) {
            (1, "heart") => vec![125.0, -125.0],
            (1, _) => {
                let k = rest as f64;
                (0..rest)
                    .map(|i| 60.0 + (300.0 - 60.0) * (i as f64 + 0.5) / k)
                    .collect()
            }
            (2, _) => {
                let half = rest / 2;
                let mut v = Vec::new();
                for i in 0..half {
                    let a = 180.0 * (i as f64 + 0.5) / half as f64;
                    v.push(a);
                    v.push(-a);
                }
                v
            }
            _ => (0..rest)
                .map(|i| 360.0 * (i as f64 + 0.5) / rest as f64)
                .collect(),
        };
        for a in angles.into_iter().take(rest) {
            let u = dir(a.to_radians());
            out.push((u, u, false));
        }
    }
    out
}

/// Builds the setting in the stone frame.
pub fn build(gem: &GemInfo, r: &Resolved) -> SettingGeometry {
    let mut g = SettingGeometry::default();
    let w = gem.width();
    let c = r.clearance;
    let (gt, gb) = (gem.girdle_top, gem.girdle_bottom);
    let (crown, pav) = (gem.crown(), gem.pavilion());
    // Contour convexe (le creux d'un cœur est comblé) : décalages et fraise restent
    // sans recoupement ; le métal ne suit pas le creux.
    let hull = convex_hull(&gem.outline);
    let outline = &hull;
    let reach = |u: [f64; 2]| GemInfo::reach_of(outline, u);
    let sides = 16;
    let open = r.state == State::Open;
    // État ouvert : la surépaisseur de reprise est sur les griffes et les parois.
    let a = r.allowance;
    // Fraise de l'état ouvert : le siège sous le rondiste et l'encoche (« bearing »)
    // droite jusqu'à `bearing` au-dessus du rondiste, rien au-dessus : le métal n'est pas
    // encore rabattu sur la couronne.
    let seat_only = |hole: f64, bearing: f64, below: f64| {
        cutter(
            gem,
            outline,
            c,
            hole,
            false,
            1.0,
            gt + bearing - gem.top,
            below,
        )
    };
    if r.prong_diameter < 0.5 && r.style == Style::Prong {
        g.warnings.push(format!(
            "prongs of {:.2} mm are thinner than the 0.5 mm casting minimum",
            r.prong_diameter
        ));
    }
    if r.wall < 0.45 && !r.style.on_target() && r.style != Style::Prong {
        g.warnings.push(format!(
            "a {:.2} mm wall is thinner than the 0.45 mm casting minimum",
            r.wall
        ));
    }
    match r.style {
        Style::Prong => {
            let d = r.prong_diameter + 2.0 * a;
            // Fil nettement plus fin que la griffe : pas de contact tangent entre les deux.
            let rail_r = 0.3 * d;
            let z_rail = gb - 0.5 * pav.max(0.6);
            let rail_loop = smooth(&offset(
                &scaled(outline, gem.scale_at(z_rail)),
                0.25 + rail_r,
            ));
            let z_base = gem.bottom - 0.4 - rail_r;
            let base_loop = smooth(&offset(&scaled(outline, 0.45), rail_r));
            let tip_lift = if gem.family == "cabochon" || gem.family == "rose" {
                0.45
            } else {
                0.8
            };
            for (u, n, v) in prong_places(gem, r.prongs) {
                let dp = if v { 1.4 * d } else { d };
                // Griffe en V : encoche plus profonde, ouverte ou sertie.
                let seat = match (open, v) {
                    (_, true) => 0.45,
                    (true, false) => OPEN_SEAT,
                    (false, false) => 0.3,
                };
                let rg = reach(u);
                let at = [
                    u[0] * rg + n[0] * dp * (0.5 - seat),
                    u[1] * rg + n[1] * dp * (0.5 - seat),
                ];
                let rr = GemInfo::reach_of(&rail_loop, u);
                let rb = GemInfo::reach_of(&base_loop, u);
                let tip = gt + tip_lift * crown - dp / 2.0;
                let mut path = vec![
                    Point3::new(u[0] * rb, u[1] * rb, z_base - rail_r - 0.5 * dp),
                    Point3::new(u[0] * rr, u[1] * rr, z_rail),
                    Point3::new(at[0], at[1], gb - 0.15 * pav),
                ];
                if open {
                    // Griffe droite, laissée longue (au-dessus de la table) et
                    // légèrement évasée vers l'extérieur.
                    let z_top = gem.top + OPEN_PRONG_OVER_TABLE;
                    let out = (z_top - (gb - 0.15 * pav)) * r.splay.to_radians().tan();
                    path.push(Point3::new(at[0] + u[0] * out, at[1] + u[1] * out, z_top));
                } else {
                    // Griffe sertie : coupée à 80 % de la couronne et creusée par la
                    // fraise qui suit la couronne, son bout couvre le bord de la
                    // couronne. (Un bout recourbé vers la table fait échouer la
                    // soustraction du noyau polyédrique sur les griffes en V.)
                    path.push(Point3::new(at[0], at[1], tip.max(gt + 0.1)));
                }
                g.add.push(tube(&path, dp / 2.0, sides, false, true));
            }
            g.add
                .push(tube(&ring(&rail_loop, z_rail), rail_r, 10, true, false));
            g.add
                .push(tube(&ring(&base_loop, z_base), rail_r, 10, true, false));
            if open {
                g.cuts.push(seat_only(0.0, OPEN_BEARING_CROWN * crown, 0.0));
            } else {
                g.cuts
                    .push(cutter(gem, outline, c, 0.0, true, 1.0, 2.0, 0.0));
            }
        }
        Style::Bezel | Style::HalfBezel => {
            let z0 = gb - (0.6 * pav).max(0.8);
            let wall = r.wall + a;
            let z1 = gt + r.lip + a;
            if open {
                // Clos droit qui dépasse du rondiste, pas encore bruni.
                g.add.push(prism(&offset(outline, c + wall), z0, z1));
                g.cuts.push(cutter(
                    gem,
                    outline,
                    c,
                    r.hole_pct,
                    false,
                    1.0,
                    2.0 + r.lip,
                    1.0 + gb - z0,
                ));
            } else {
                // Clos bruni : le haut de la paroi est rabattu sur la couronne (son
                // contour suit celui de la couronne à cette hauteur).
                let s_top = gem.scale_at(z1.min(gem.top));
                g.add.push(loft(
                    &[
                        ring(&offset(outline, c + wall), z0),
                        ring(&offset(outline, c + wall), gt),
                        ring(&offset(&scaled(outline, s_top), c + wall), z1),
                    ],
                    false,
                ));
                g.cuts.push(cutter(
                    gem,
                    outline,
                    c,
                    r.hole_pct,
                    true,
                    1.0,
                    2.0 + r.lip,
                    1.0 + gb - z0,
                ));
            }
            if r.style == Style::HalfBezel {
                let (l, big) = (gem.dims.length_mm, 2.0 * w + 10.0);
                for s in [1.0, -1.0] {
                    let (y0, y1) = if s > 0.0 {
                        (0.25 * w, big)
                    } else {
                        (-big, -0.25 * w)
                    };
                    g.cuts
                        .push(cuboid([-0.3 * l, y0, gb], [0.3 * l, y1, z1 + 1.0]));
                }
            }
            if r.openings > 0 && gb - z0 > 0.5 {
                let zr = 0.5 * (z0 + gb);
                let rad = (0.3 * (gb - z0)).min(0.12 * w);
                for k in 0..r.openings {
                    let a = std::f64::consts::TAU * (k as f64 + 0.5) / r.openings as f64;
                    let u = dir(a);
                    let far = reach(u) + c + r.wall + 1.0;
                    let path = [
                        Point3::new(u[0] * 0.3 * far, u[1] * 0.3 * far, zr),
                        Point3::new(u[0] * far, u[1] * far, zr),
                    ];
                    g.cuts.push(tube(&path, rad, 12, false, false));
                }
            }
        }
        Style::Channel => {
            let (l, wd) = (gem.dims.length_mm, gem.dims.width_mm);
            let ext = r.wall + a;
            // Rail ouvert : les parois sont écartées (rien au-dessus du rondiste), le
            // sertisseur les resserre sur la pierre.
            let y_in = if open {
                wd / 2.0 + c + OPEN_CHANNEL_GAP
            } else {
                wd / 2.0 - r.lip
            };
            let y_out = y_in.max(wd / 2.0) + c + r.wall + a;
            let floor_top = gem.bottom - 0.3;
            let floor_bot = floor_top - r.wall;
            let top = gt + 0.5 * crown;
            for s in [1.0, -1.0] {
                let (y0, y1) = if s > 0.0 {
                    (y_in, y_out)
                } else {
                    (-y_out, -y_in)
                };
                g.add.push(cuboid(
                    [-l / 2.0 - ext, y0, floor_bot + 0.15],
                    [l / 2.0 + ext, y1, top],
                ));
            }
            g.add.push(cuboid(
                [-l / 2.0 - ext + 0.2, -y_out + 0.2, floor_bot],
                [l / 2.0 + ext - 0.2, y_out - 0.2, floor_top],
            ));
            if open {
                g.cuts.push(seat_only(r.hole_pct, 0.05, 1.0 + r.wall));
            } else {
                g.cuts.push(cutter(
                    gem,
                    outline,
                    c,
                    r.hole_pct,
                    true,
                    1.0,
                    2.0,
                    1.0 + r.wall,
                ));
            }
        }
        Style::Tension => {
            let l = gem.dims.length_mm;
            // Tension ouverte : chaque mâchoire est écartée au-delà du rondiste, comme
            // quand on ouvre l'anneau pour glisser la pierre ; la mâchoire garde sa
            // largeur (encoche de 0,3 mm comprise).
            let notch = 0.3;
            let jaw = r.wall + a;
            let inner = if open {
                l / 2.0 + c + OPEN_TENSION_SPREAD
            } else {
                l / 2.0 - notch
            };
            let half = (0.35 * w).max(1.0);
            let bridge_top = gem.bottom - 0.6;
            let bridge_bot = bridge_top - 0.6 * jaw;
            let top = gt + 0.4 * crown;
            let outer = inner + notch + jaw;
            for s in [1.0, -1.0] {
                let (x0, x1) = if s > 0.0 {
                    (inner, outer)
                } else {
                    (-outer, -inner)
                };
                g.add
                    .push(cuboid([x0, -half, bridge_bot + 0.2], [x1, half, top]));
            }
            g.add.push(cuboid(
                [-outer + 0.3, -half + 0.2, bridge_bot],
                [outer - 0.3, half - 0.2, bridge_top],
            ));
            g.cuts
                .push(cutter(gem, outline, c, 0.0, true, 1.0, 2.0, 0.0));
        }
        Style::Illusion => {
            let z0 = gb - 0.2;
            let z1 = gt + 0.35 * crown + a;
            g.add.push(prism(&offset(outline, c + r.wall + a), z0, z1));
            // Ouvert : le bord de la plaque est droit, pas encore rabattu sur la couronne.
            g.cuts
                .push(cutter(gem, outline, c, r.hole_pct, !open, 1.0, 2.0, 1.0));
        }
        Style::Bead | Style::Flush | Style::Seat => {
            // Massé : la lèvre brunie sur le rondiste n'existe qu'une fois serti.
            let top_scale = if r.style == Style::Flush && !open {
                0.97
            } else {
                1.0
            };
            g.cuts.push(cutter(
                gem, outline, c, r.hole_pct, false, top_scale, 3.0, 3.0,
            ));
            if r.style == Style::Bead {
                let rb = r.bead_diameter / 2.0;
                let n = if gem.corners.len() >= 3 {
                    gem.corners.len()
                } else {
                    4
                };
                for k in 0..n {
                    let u = if gem.corners.len() >= 3 {
                        let a = gem.corners[k].at;
                        let l = (a[0] * a[0] + a[1] * a[1]).sqrt().max(1e-12);
                        [a[0] / l, a[1] / l]
                    } else {
                        dir(std::f64::consts::FRAC_PI_4 + std::f64::consts::FRAC_PI_2 * k as f64)
                    };
                    // Ouvert : le grain est levé à côté de la pierre, pas encore rabattu
                    // sur le rondiste.
                    let (rr, z) = if open {
                        (reach(u) + c + rb, gem.top + 0.25 * rb)
                    } else {
                        (reach(u) + c + 0.25 * rb, gem.top - 0.25 * rb)
                    };
                    g.extra
                        .push(sphere(Point3::new(u[0] * rr, u[1] * rr, z), rb, 16));
                }
            }
        }
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jewelry::cut::Cut;
    use crate::jewelry::gem::GemSpec;

    pub(crate) fn info(cut: Cut, l: f64, w: Option<f64>) -> GemInfo {
        let gem = GemSpec::new(cut, l, w).build().expect("gem");
        GemInfo {
            cut: cut.id().into(),
            family: format!("{:?}", cut.family()).to_lowercase(),
            material: "diamond".into(),
            envelope: gem.envelope(),
            outline: gem.outline.clone(),
            girdle_top: gem.girdle_top,
            girdle_bottom: gem.girdle_bottom,
            top: gem.top,
            bottom: gem.bottom,
            corners: gem.corners.clone(),
            dims: gem.dims,
            transform: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
            ],
        }
    }

    #[test]
    fn envelope_contains_the_stone() {
        let gem = GemSpec::new(Cut::Emerald, 8.0, Some(6.0))
            .build()
            .expect("gem");
        let e = gem.envelope();
        for w in e.windows(2) {
            assert!(w[1][0] > w[0][0]);
        }
        for p in &gem.positions {
            let r = (p.x * p.x + p.y * p.y).sqrt();
            if r < 1e-9 {
                continue;
            }
            let reach = gem.reach(p.y.atan2(p.x));
            let s = info(Cut::Emerald, 8.0, Some(6.0)).scale_at(p.z);
            assert!(
                r / reach <= s + 1e-6,
                "vertex at z {} has scale {} > {}",
                p.z,
                r / reach,
                s
            );
        }
    }

    #[test]
    fn every_piece_is_closed() {
        for cut in [
            Cut::Round,
            Cut::Pear,
            Cut::Emerald,
            Cut::Princess,
            Cut::CabochonOval,
        ] {
            let gi = info(cut, 8.0, None);
            for &style in STYLES {
                if incompatibility(style, &gi).is_some() {
                    continue;
                }
                for state in [State::Set, State::Open] {
                    let p = SettingParams {
                        state: Some(state),
                        ..Default::default()
                    };
                    let r = resolve(style, &gi, &p).expect("resolve");
                    let g = build(&gi, &r);
                    for p in g.add.iter().chain(&g.cuts).chain(&g.extra) {
                        let m = p.mesh("S", 0).expect("mesh");
                        assert!(
                            m.edge_stats().is_closed_manifold(),
                            "{cut:?} {style:?} {state:?}"
                        );
                        assert!(m.volume() > 0.0, "{cut:?} {style:?} {state:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn open_settings_stand_taller_and_carry_their_allowance() {
        let round = info(Cut::Round, 6.5, None);
        let top = |g: &SettingGeometry| {
            g.add
                .iter()
                .flat_map(|p| p.positions.iter())
                .map(|p| p.z)
                .fold(f64::NEG_INFINITY, f64::max)
        };
        let volume = |g: &SettingGeometry| g.add.iter().map(Piece::volume).sum::<f64>();
        for style in [Style::Prong, Style::Bezel, Style::Channel, Style::Tension] {
            let set = resolve(style, &round, &SettingParams::default()).expect("set");
            let open = resolve(
                style,
                &round,
                &SettingParams {
                    state: Some(State::Open),
                    ..Default::default()
                },
            )
            .expect("open");
            assert_eq!(
                (set.state, set.allowance, set.splay),
                (State::Set, 0.0, 0.0)
            );
            assert_eq!(open.allowance, OPEN_ALLOWANCE);
            let (gs, go) = (build(&round, &set), build(&round, &open));
            assert!(volume(&go) > volume(&gs), "{style:?}");
            if style == Style::Prong {
                // Griffes ouvertes au-dessus de la table, griffes serties sous elle.
                assert!(top(&go) > round.top + 0.5, "{}", top(&go));
                assert!(top(&gs) < round.top, "{}", top(&gs));
            }
        }
        assert_eq!(State::parse("Ouvert"), Some(State::Open));
        assert_eq!(State::parse("serti"), Some(State::Set));
        assert!(
            resolve(
                Style::Prong,
                &round,
                &SettingParams {
                    state: Some(State::Open),
                    splay: Some(45.0),
                    ..Default::default()
                }
            )
            .is_err()
        );
    }

    #[test]
    fn defaults_follow_the_stone() {
        let round = info(Cut::Round, 6.5, None);
        let r = resolve(Style::Prong, &round, &SettingParams::default()).expect("r");
        assert_eq!(r.prongs, 6);
        assert!((r.prong_diameter - 0.845).abs() < 1e-9);
        let small = info(Cut::Round, 4.0, None);
        assert_eq!(
            resolve(Style::Prong, &small, &SettingParams::default())
                .expect("r")
                .prongs,
            4
        );
        let pear = info(Cut::Pear, 8.0, Some(5.0));
        let r = resolve(Style::Prong, &pear, &SettingParams::default()).expect("r");
        assert_eq!((r.prongs, r.v_prongs), (5, 1));
        let princess = info(Cut::Princess, 5.0, None);
        let r = resolve(Style::Prong, &princess, &SettingParams::default()).expect("r");
        assert_eq!((r.prongs, r.v_prongs), (4, 4));
        let emerald = info(Cut::Emerald, 7.0, Some(5.0));
        let r = resolve(Style::Prong, &emerald, &SettingParams::default()).expect("r");
        assert_eq!((r.prongs, r.v_prongs), (4, 0));
        assert!(
            resolve(
                Style::Prong,
                &round,
                &SettingParams {
                    prongs: Some(2),
                    ..Default::default()
                }
            )
            .is_err()
        );
    }

    #[test]
    fn incompatible_stones_are_named() {
        let cab = info(Cut::CabochonRound, 8.0, None);
        assert!(incompatibility(Style::Bead, &cab).is_some());
        assert!(incompatibility(Style::Bezel, &cab).is_none());
        let bri = info(Cut::Briolette, 12.0, None);
        assert!(incompatibility(Style::Prong, &bri).is_some());
        let mut q = info(Cut::Round, 6.0, None);
        q.material = "quartz".into();
        assert!(incompatibility(Style::Tension, &q).is_some());
        assert!(Style::parse("serti clos") == Some(Style::Bezel));
        assert!(Style::parse("Griffes") == Some(Style::Prong));
        assert!(Style::parse("half_bezel") == Some(Style::HalfBezel));
    }
}
