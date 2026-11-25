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
use super::mesh::{Piece, cuboid, loft, offset, offset_any, prism, ring, scaled, sphere, tube};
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

    /// Mean slope of the crown near the girdle (radians from the girdle plane): the
    /// bezel angle of a faceted stone, nearly vertical at the foot of a cabochon.
    pub fn crown_slope(&self) -> f64 {
        let crown = self.crown();
        let half = 0.5 * self.width();
        if crown < 1e-6 || half < 1e-6 {
            return std::f64::consts::FRAC_PI_4;
        }
        let z = self.girdle_top + 0.3 * crown;
        let inset = (1.0 - self.scale_at(z)).max(1e-6) * half;
        (0.3 * crown).atan2(inset)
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

/// Clearance between the stone and the metal of a set (closed) setting (mm): the
/// metal touches the stone, this gap only keeps the boolean operations apart.
pub const SET_CLEARANCE: f64 = 0.05;
/// Smallest default prong diameter of a stone of 2 mm or more (mm): the casting detail
/// minimum (doc 24, F-19).
pub const PRONG_MIN: f64 = 0.5;
/// Smallest prong diameter of a mêlée stone, under [`MELEE_MAX`] (mm; Stuller: « Prongs
/// for the pinpoint setting must have a minimum prong diameter of 0.45mm »).
pub const PRONG_MIN_MELEE: f64 = 0.45;
/// Stones narrower than this are mêlée for the prong minimum (mm).
pub const MELEE_MAX: f64 = 2.0;

/// Smallest prong diameter for a stone `w` mm wide (doc 24, F-19).
pub fn prong_min(w: f64) -> f64 {
    if w < MELEE_MAX {
        PRONG_MIN_MELEE
    } else {
        PRONG_MIN
    }
}
/// Default bead diameter bounds (mm; Stuller: 0.4 to 0.5 mm whatever the stone).
pub const BEAD_MIN: f64 = 0.4;
/// See [`BEAD_MIN`].
pub const BEAD_MAX: f64 = 0.5;
/// Seat of an open (as cast) setting, % of the stone: 98 % for bezels, flush seats and
/// princess / baguette channels, 95 % for the channel of round stones (Stuller: rails
/// at 95 / 98 % of the girdle); 100 % for a tension setting, whose jaws are spread
/// instead. The setter opens the seat with a bur to the real stone.
pub fn default_seat_pct(style: Style, gem: &GemInfo) -> f64 {
    if style == Style::Tension {
        // Mâchoires écartées à l'état ouvert : pas de siège coulé réduit (doc 24, F-10).
        100.0
    } else if style == Style::Channel && gem.family != "step" && gem.corners.is_empty() {
        95.0
    } else {
        98.0
    }
}

/// Parameters of a setting; `None` takes the default derived from the stone.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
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
    /// Size of the seat in the open state, % of the stone (default 98, 95 for the
    /// channel of a round stone): the setter opens it with a bur to the real stone.
    pub seat_pct: Option<f64>,
    /// Bead diameter (bead setting, mm).
    pub bead_diameter: Option<f64>,
    /// Channel: how far the rails go past the ends of the stone (mm; default the
    /// wall). A row of stones shortens them so that neighbouring rails overlap without
    /// entering the next seat (doc 23, A-08).
    #[serde(default)]
    pub rail_ext: Option<f64>,
    /// Bead setting: places of the beads (`[x, y, dx, dy]` in the stone frame: start of
    /// the set bead and the direction it moves back along until it clears the crown);
    /// default: at the corners or the four diagonals. Shared beads of a row.
    #[serde(default)]
    pub beads: Option<Vec<[f64; 4]>>,
    /// Prong head: gallery rails (1 default, 2: a basket with an upper and a lower
    /// gallery, doc 23, A-09).
    #[serde(default)]
    pub galleries: Option<u32>,
    /// Shape of the light hole (default: the outline of the stone, reduced).
    #[serde(default)]
    pub hole_shape: Option<HoleShape>,
}

/// Parameters actually used (defaults filled in).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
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
    /// Seat size, % of the stone (100 when set; 95 to 98 open by default).
    pub seat_pct: f64,
    /// Channel: rails past the stone ends (mm; `None`: the wall).
    #[serde(default)]
    pub rail_ext: Option<f64>,
    /// Bead places given by a row (see [`SettingParams::beads`]).
    #[serde(default)]
    pub beads: Option<Vec<[f64; 4]>>,
    /// Gallery rails of a prong head (1 or 2).
    #[serde(default = "one")]
    pub galleries: u32,
    /// Shape of the light hole.
    #[serde(default)]
    pub hole_shape: HoleShape,
    /// Metal under the culet in the target body before the seat is cut (mm; set when
    /// the setting is built in a target).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<f64>,
}

fn one() -> u32 {
    1
}

/// Shape of the light hole (ajour) under a stone (doc 23, A-13).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HoleShape {
    /// The outline of the stone, reduced (default).
    #[default]
    Outline,
    /// A round hole.
    Round,
    /// A square hole.
    Square,
    /// A cone, wider towards the back (easier to clean and to cast).
    Cone,
}

impl HoleShape {
    /// Stable identifier.
    pub fn id(self) -> &'static str {
        match self {
            HoleShape::Outline => "outline",
            HoleShape::Round => "round",
            HoleShape::Square => "square",
            HoleShape::Cone => "cone",
        }
    }

    /// Parses `outline`, `round`, `square`, `cone` (French names accepted).
    pub fn parse(text: &str) -> Option<HoleShape> {
        Some(match super::cut::normalise(text).as_str() {
            "outline" | "contour" | "forme" => HoleShape::Outline,
            "round" | "rond" | "ronde" => HoleShape::Round,
            "square" | "carre" | "carree" => HoleShape::Square,
            "cone" | "conique" => HoleShape::Cone,
            _ => return None,
        })
    }
}

/// Half-angle of a conical light hole (degrees): wider towards the back.
pub const CONE_HOLE_DEG: f64 = 15.0;
/// Smallest light hole (mm, diameter; Formlabs and Cooksongold: 0.5 mm).
pub const LIGHT_HOLE_MIN: f64 = 0.5;

/// Smallest gap between two gallery rails of a basket (mm; Stuller: 0.4 mm between the
/// gallery rails).
pub const GALLERY_GAP_MIN: f64 = 0.4;

/// Geometry of a setting in the stone frame.
#[derive(Debug, Clone, Default)]
pub struct SettingGeometry {
    /// Pieces joined into the metal body (empty for settings in a target).
    pub add: Vec<Piece>,
    /// Pieces removed (the cutter first).
    pub cuts: Vec<Piece>,
    /// Pieces added after the removal (beads).
    pub extra: Vec<Piece>,
    /// Alerts (thin metal, prong too big for the stone, stone too high…).
    pub warnings: Vec<Alert>,
}

/// An alert about a setting: a stable `kind`, its values and an English sentence (the
/// interface words it in its language from the kind and the values: code
/// `setting.alert`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Alert {
    /// `prong_thin`, `prong_large`, `wall_thin`, `wire_thin`, `bead_size`, `hole_small`,
    /// `stone_high`, `stone_deep`, `bead_floating`, `bead_missing`, `gallery_close`.
    pub kind: String,
    /// Values of the alert (`prong_mm`, `min_mm`, `stone_mm`…).
    pub values: std::collections::BTreeMap<String, f64>,
    /// English sentence.
    pub message: String,
}

impl Alert {
    fn new(kind: &str, values: &[(&str, f64)], message: String) -> Self {
        Alert {
            kind: kind.into(),
            values: values.iter().map(|(k, v)| ((*k).into(), *v)).collect(),
            message,
        }
    }
}

/// Smallest thickness of an illusion plate or a halo frame (mm): the structural wall
/// of the standard casting preset (Stuller: walls 0.8 mm).
pub const ILLUSION_PLATE_MIN: f64 = 0.8;
/// Smallest prong or detail of a casting (mm; Stuller, Cooksongold).
pub const CAST_DETAIL_MIN: f64 = 0.5;
/// Smallest bezel wall (mm; Stuller: 0.45 mm for a bezel, structural walls 0.8 mm).
pub const BEZEL_WALL_MIN: f64 = 0.45;
/// Smallest gallery wire (mm, diameter; Stuller: 0.5 mm details).
pub const WIRE_MIN: f64 = 0.5;
/// Default smallest gallery wire diameter (mm): above the casting minimum.
pub const WIRE_DEFAULT_MIN: f64 = 0.6;
/// Smallest light hole or opening (mm; Stuller 0.4 mm, Cooksongold 0.5 mm).
pub const OPENING_MIN: f64 = 0.4;
/// A prong wider than this fraction of the stone hides it (doc 23, E-09).
pub const PRONG_MAX_FRACTION: f64 = 0.3;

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

/// Distance from the point (`r`, `z`) of a half section to the stone profile `prof`
/// (`(radius, z)` from culet to table).
fn profile_distance(prof: &[(f64, f64)], r: f64, z: f64) -> f64 {
    prof.windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            let (dx, dz) = (b.0 - a.0, b.1 - a.1);
            let l2 = dx * dx + dz * dz;
            let t = if l2 < 1e-18 {
                0.0
            } else {
                (((r - a.0) * dx + (z - a.1) * dz) / l2).clamp(0.0, 1.0)
            };
            (r - a.0 - t * dx).hypot(z - a.1 - t * dz)
        })
        .fold(f64::INFINITY, f64::min)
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
        prong_diameter: p
            .prong_diameter
            .unwrap_or(clamp(0.13 * w, prong_min(w), 1.3)),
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
            // Recouvrement du rondiste par chaque paroi : 2,5 % de la largeur de la pierre
            // par côté (doc 23, E-18 ; le 0,15 mm de Stuller vaut pour une griffe).
            Style::Channel => (0.025 * w).max(0.05),
            // Illusion : épaisseur de la plaque (doc 24, F-05, F-09).
            Style::Illusion => ILLUSION_PLATE_MIN,
            _ => clamp(0.1 * w, 0.4, 0.8).min(0.7 * gem.crown().max(0.6)),
        }),
        clearance: p.clearance.unwrap_or(if p.state == Some(State::Open) {
            0.0
        } else {
            SET_CLEARANCE
        }),
        hole_pct: p.hole_pct.unwrap_or(match style {
            Style::Bead | Style::Seat => 75.0,
            Style::Flush | Style::Illusion | Style::Channel => 60.0,
            Style::Bezel | Style::HalfBezel if gem.flat_back() => 60.0,
            _ => 0.0,
        }),
        openings: p.openings.unwrap_or(0),
        bead_diameter: p
            .bead_diameter
            // 0,5 mm : le haut de la plage publiée, au minimum des détails de fonte.
            .unwrap_or(BEAD_MAX),
        state: p.state.unwrap_or_default(),
        allowance: 0.0,
        splay: 0.0,
        seat_pct: 100.0,
        rail_ext: p.rail_ext,
        beads: p.beads.clone(),
        galleries: p.galleries.unwrap_or(1),
        hole_shape: p.hole_shape.unwrap_or_default(),
        floor: None,
    };
    let mut r = r;
    if r.state == State::Open {
        r.allowance = p.allowance.unwrap_or(OPEN_ALLOWANCE);
        r.splay = p.splay.unwrap_or(OPEN_SPLAY_DEG);
        r.seat_pct = p.seat_pct.unwrap_or(default_seat_pct(style, gem));
    }
    if let Some(k) = p.seat_pct
        && !(k.is_finite() && (80.0..=100.0).contains(&k))
    {
        return Err(ParamError {
            key: "seat_pct",
            message: "`seat_pct` must be between 80 and 100 % of the stone".into(),
        });
    }
    if !(r.bead_diameter.is_finite() && (0.2..=2.0).contains(&r.bead_diameter)) {
        return Err(ParamError {
            key: "bead_diameter",
            message: "`bead_diameter` must be between 0.2 and 2 mm".into(),
        });
    }
    if let Some(e) = r.rail_ext
        && !(e.is_finite() && (0.05..=5.0).contains(&e))
    {
        return Err(ParamError {
            key: "rail_ext",
            message: "`rail_ext` must be between 0.05 and 5 mm".into(),
        });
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
    if !(1..=2).contains(&r.galleries) {
        return Err(ParamError {
            key: "galleries",
            message: "a prong head has 1 or 2 gallery rails".into(),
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
    bearing: Option<f64>,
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
    if let Some(b) = bearing {
        // Encoche droite jusqu'à `b` au-dessus du rondiste, puis la forme de la
        // couronne : une griffe ouverte ne recouvre pas la pierre (doc 23, E-22).
        let zb = gem.girdle_top + b;
        levels.push([zb, top_scale]);
        let z_step = zb + FLAT_STEP;
        levels.push([z_step, gem.scale_at(z_step)]);
        for e in &gem.envelope {
            if e[0] > z_step + 1e-6 {
                levels.push(*e);
            }
        }
        let last = levels.last().map_or(0.5, |l| l[1]);
        levels.push([gem.top + above, last]);
    } else if follow_crown {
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
    // Niveaux à la même hauteur : on garde le plus large et l'on abaisse un peu le
    // précédent. Sans cela, sous une pierre à dos plat, le haut du trou de lumière et le
    // dos (échelle 1) sont à la même hauteur, le second est écarté et la fraise devient
    // un cône qui coupe la pierre (doc 23, E-01) : on obtient une portée plate.
    let mut kept: Vec<[f64; 2]> = Vec::new();
    for [z, s] in levels {
        match kept.last().copied() {
            Some([lz, ls]) if z <= lz + 1e-6 => {
                if s > ls + 1e-9 {
                    let floor = kept
                        .len()
                        .checked_sub(2)
                        .map_or(f64::NEG_INFINITY, |i| kept[i][0]);
                    let lowered = (z - FLAT_STEP).max(0.5 * (floor + z));
                    let n = kept.len();
                    kept[n - 1][0] = lowered;
                    kept.push([z, s]);
                }
            }
            _ => kept.push([z, s]),
        }
    }
    let rings: Vec<_> = kept
        .iter()
        .map(|&[z, s]| ring(&offset_any(&scaled(poly, s), c), z))
        .collect();
    loft(&rings, false)
}

/// Height of the flat bearing step of a seat under a flat-backed stone (mm).
const FLAT_STEP: f64 = 0.01;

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

/// Path of a gallery wire around a convex outline: the outline moved out by `d`, with
/// rounded corners of radius at least `r_min` (a wire of radius `r` folds on itself
/// where its path bends tighter than `r`: small trillions, marquises; doc 23, E-04).
/// Built as the inner parallel of the outline at `r - d` rounded by a circle of radius
/// `r`, then resampled to 72 points from `phase`.
fn wire_loop(poly: &[[f64; 2]], d: f64, r_min: f64, phase: f64) -> Vec<[f64; 2]> {
    let hull = convex_hull(poly);
    let r = d.max(r_min);
    let mut core = inner_parallel(&hull, r - d);
    if core.len() < 3 {
        // Contour trop étroit : le plus grand cœur possible, d'un rayon un peu moindre.
        let inr = (0..64)
            .map(|k| GemInfo::reach_of(&hull, dir(std::f64::consts::TAU * k as f64 / 64.0)))
            .fold(f64::INFINITY, f64::min);
        core = inner_parallel(&hull, 0.9 * inr);
        if core.len() < 3 {
            core = vec![[0.0, 0.0]];
        }
    }
    let rr = if core.len() < 3 { r.max(d + 1e-3) } else { r };
    // Somme de Minkowski du cœur convexe et d'un cercle de rayon `rr`.
    let n = core.len();
    let mut curve: Vec<[f64; 2]> = Vec::new();
    let normal = |a: [f64; 2], b: [f64; 2]| {
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let l = x.hypot(y).max(1e-12);
        y.atan2(x) - std::f64::consts::FRAC_PI_2 + 0.0 * l
    };
    if n == 1 {
        for k in 0..72 {
            let a = std::f64::consts::TAU * (k as f64 + phase.fract()) / 72.0;
            curve.push([core[0][0] + rr * a.cos(), core[0][1] + rr * a.sin()]);
        }
        return curve;
    }
    for i in 0..n {
        let (p, q, nx) = (core[(i + n - 1) % n], core[i], core[(i + 1) % n]);
        let a0 = normal(p, q);
        let mut a1 = normal(q, nx);
        while a1 < a0 {
            a1 += std::f64::consts::TAU;
        }
        let steps = (((a1 - a0) / 0.15).ceil() as usize).max(1);
        for k in 0..=steps {
            let a = a0 + (a1 - a0) * k as f64 / steps as f64;
            curve.push([q[0] + rr * a.cos(), q[1] + rr * a.sin()]);
        }
    }
    // Assez de points pour que les coins arrondis gardent leur rondeur (un grand
    // émeraude : 80 mm de tour).
    let per: f64 = (0..curve.len())
        .map(|i| {
            let (p, q) = (curve[i], curve[(i + 1) % curve.len()]);
            (q[0] - p[0]).hypot(q[1] - p[1])
        })
        .sum();
    let n = ((per / (0.6 * rr)).ceil() as usize).clamp(72, 400);
    resample(&curve, n, phase)
}

/// Inner parallel of a convex counter-clockwise polygon at distance `d` (the polygon
/// clipped by its edges moved inwards): empty when it vanishes.
fn inner_parallel(poly: &[[f64; 2]], d: f64) -> Vec<[f64; 2]> {
    if d <= 1e-9 {
        return poly.to_vec();
    }
    let n = poly.len();
    let mut out: Vec<[f64; 2]> = poly.to_vec();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let l = ex.hypot(ey);
        if l < 1e-12 {
            continue;
        }
        // Normale intérieure (contour dans le sens trigonométrique).
        let nrm = [-ey / l, ex / l];
        let off = nrm[0] * a[0] + nrm[1] * a[1] + d;
        let side = |p: [f64; 2]| nrm[0] * p[0] + nrm[1] * p[1] - off;
        let mut next = Vec::new();
        let m = out.len();
        for j in 0..m {
            let (p, q) = (out[j], out[(j + 1) % m]);
            let (sp, sq) = (side(p), side(q));
            if sp >= 0.0 {
                next.push(p);
            }
            if (sp >= 0.0) != (sq >= 0.0) {
                let t = sp / (sp - sq);
                next.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
            }
        }
        out = next;
        if out.len() < 3 {
            return Vec::new();
        }
    }
    let area: f64 = (0..out.len())
        .map(|i| {
            let (p, q) = (out[i], out[(i + 1) % out.len()]);
            p[0] * q[1] - q[0] * p[1]
        })
        .sum::<f64>()
        / 2.0;
    if area < 1e-6 {
        return Vec::new();
    }
    out
}

/// Closed curve resampled to `n` points evenly spaced along its length, from `phase`
/// (fraction of a step).
fn resample(curve: &[[f64; 2]], n: usize, phase: f64) -> Vec<[f64; 2]> {
    let m = curve.len();
    let seg: Vec<f64> = (0..m)
        .map(|i| {
            let (p, q) = (curve[i], curve[(i + 1) % m]);
            (q[0] - p[0]).hypot(q[1] - p[1])
        })
        .collect();
    let total: f64 = seg.iter().sum();
    if total < 1e-12 {
        return curve.to_vec();
    }
    let step = total / n as f64;
    let mut out = Vec::with_capacity(n);
    let (mut i, mut acc) = (0usize, 0.0);
    for k in 0..n {
        let target = step * (k as f64 + phase.fract());
        while i < m && acc + seg[i] < target {
            acc += seg[i];
            i += 1;
        }
        let i0 = i % m;
        let (p, q) = (curve[i0], curve[(i0 + 1) % m]);
        let t = if seg[i0] > 1e-12 {
            ((target - acc) / seg[i0]).clamp(0.0, 1.0)
        } else {
            0.0
        };
        out.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
    }
    out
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

/// Gallery wire diameter of a prong head of prongs of diameter `d` (mm).
pub fn wire_diameter(d: f64) -> f64 {
    (0.6 * d).max(WIRE_DEFAULT_MIN)
}

/// Alerts that depend only on the dimensions (doc 23, A-07): the setting dialog shows
/// them before the setting is built.
pub fn dimension_alerts(gem: &GemInfo, r: &Resolved) -> Vec<Alert> {
    let mut out = Vec::new();
    alerts(gem, r, &mut out);
    out
}

fn alerts(gem: &GemInfo, r: &Resolved, out: &mut Vec<Alert>) {
    let w = gem.width();
    if r.style == Style::Prong {
        let min = prong_min(w);
        if r.prong_diameter < min - 1e-9 {
            out.push(Alert::new(
                "prong_thin",
                &[("prong_mm", r.prong_diameter), ("min_mm", min)],
                format!(
                    "prongs of {:.2} mm are thinner than the {min} mm casting minimum",
                    r.prong_diameter
                ),
            ));
        }
        if r.prong_diameter > PRONG_MAX_FRACTION * w {
            out.push(Alert::new(
                "prong_large",
                &[("prong_mm", r.prong_diameter), ("stone_mm", w)],
                format!(
                    "prongs of {:.2} mm hide much of a {w:.2} mm stone (over {:.0} % of its \
                     width): fewer prongs, or a bead setting",
                    r.prong_diameter,
                    100.0 * PRONG_MAX_FRACTION
                ),
            ));
        }
        let wire = wire_diameter(r.prong_diameter);
        if wire < WIRE_MIN {
            out.push(Alert::new(
                "wire_thin",
                &[("wire_mm", wire), ("min_mm", WIRE_MIN)],
                format!("a gallery wire of {wire:.2} mm is under the {WIRE_MIN} mm minimum"),
            ));
        }
    }
    if !r.style.on_target() && r.style != Style::Prong && r.wall < BEZEL_WALL_MIN {
        out.push(Alert::new(
            "wall_thin",
            &[("wall_mm", r.wall), ("min_mm", BEZEL_WALL_MIN)],
            format!(
                "a {:.2} mm wall is thinner than the {BEZEL_WALL_MIN} mm casting minimum",
                r.wall
            ),
        ));
    }
    if r.style == Style::Bead && !(BEAD_MIN - 1e-9..=BEAD_MAX + 1e-9).contains(&r.bead_diameter) {
        out.push(Alert::new(
            "bead_size",
            &[("bead_mm", r.bead_diameter)],
            format!(
                "beads of {:.2} mm: bead settings use 0.4 to 0.5 mm beads",
                r.bead_diameter
            ),
        ));
    }
    let hole = r.hole_pct / 100.0 * w;
    if r.hole_pct > 0.0 && hole < LIGHT_HOLE_MIN {
        out.push(Alert::new(
            "hole_small",
            &[("hole_mm", hole), ("min_mm", LIGHT_HOLE_MIN)],
            format!(
                "a light hole of {hole:.2} mm is under the {LIGHT_HOLE_MIN} mm casting minimum"
            ),
        ));
    }
}

/// Point of a closed outline (counter-clockwise) at `x = x0` on the side of `sign · y`
/// (the farthest one), and the outward normal there.
fn side_point(outline: &[[f64; 2]], x0: f64, sign: f64) -> Option<([f64; 2], [f64; 2])> {
    let n = outline.len();
    let mut best: Option<([f64; 2], [f64; 2])> = None;
    for i in 0..n {
        let (p, q) = (outline[i], outline[(i + 1) % n]);
        if (p[0] - x0) * (q[0] - x0) > 0.0 || (q[0] - p[0]).abs() < 1e-12 {
            continue;
        }
        let t = (x0 - p[0]) / (q[0] - p[0]);
        let at = [x0, p[1] + t * (q[1] - p[1])];
        let d = [q[0] - p[0], q[1] - p[1]];
        let l = d[0].hypot(d[1]);
        let nrm = [d[1] / l, -d[0] / l];
        if best.is_none_or(|(b, _)| sign * at[1] > sign * b[1]) {
            best = Some((at, nrm));
        }
    }
    best.filter(|(at, _)| sign * at[1] > 0.0)
}

/// Builds the setting in the stone frame.
pub fn build(gem: &GemInfo, r: &Resolved) -> SettingGeometry {
    build_on(gem, r, None)
}

/// Height (stone frame, mm) of the top surface of the target body above a plan point
/// of the stone frame (`None`: no metal there).
pub type Surface<'a> = &'a dyn Fn([f64; 2]) -> Option<f64>;

/// Builds the setting in the stone frame; `surface` gives the top of the target body
/// (bead, flush and seat settings): the beads stand on it, and a stone that stands
/// out of the metal or sinks too deep is reported.
pub fn build_on(gem: &GemInfo, r: &Resolved, surface: Option<Surface<'_>>) -> SettingGeometry {
    build_variant(gem, r, surface, 0)
}

/// [`build_on`] with another tessellation of the tubes and wires (`variant` > 0): the
/// same shape within a few µm, tried when the kernel fails on a near-exact contact.
pub fn build_variant(
    gem: &GemInfo,
    r: &Resolved,
    surface: Option<Surface<'_>>,
    variant: u32,
) -> SettingGeometry {
    let mut g = SettingGeometry::default();
    let w = gem.width();
    // Autre découpage : la fraise bouge aussi de quelques µm.
    let c = r.clearance + 0.003 * variant as f64;
    let (gt, gb) = (gem.girdle_top, gem.girdle_bottom);
    let (crown, pav) = (gem.crown(), gem.pavilion());
    // Fils et griffes : contour convexe (le creux d'un cœur est comblé, un fil n'y
    // descend pas). Clos, demi-clos et sièges creusés suivent le vrai contour, creux
    // compris, par un décalage sans recoupement (doc 23, A-22).
    let hull = convex_hull(&gem.outline);
    let follows_cleft = matches!(
        r.style,
        Style::Bezel | Style::HalfBezel | Style::Bead | Style::Flush | Style::Seat
    );
    let outline = if follows_cleft { &gem.outline } else { &hull };
    let reach = |u: [f64; 2]| GemInfo::reach_of(outline, u);
    let v = variant as usize;
    let sides = [16, 17, 15, 18, 14][v % 5];
    let wire_sides = [10, 11, 9, 12, 13][v % 5];
    let phase = 0.37 + 0.17 * variant as f64;
    let open = r.state == State::Open;
    // Siège de l'état ouvert : plus petit que la pierre (95 à 98 %), repris à la fraise
    // par le sertisseur (doc 23, E-06). Serti : 100 %, au contact.
    let seat_poly = scaled(outline, r.seat_pct / 100.0);
    let seat_poly = &seat_poly;
    // État ouvert : la surépaisseur de reprise est sur les griffes et les parois.
    let a = r.allowance;
    // Fraise de l'état ouvert : le siège sous le rondiste et l'encoche (« bearing »)
    // droite jusqu'à `bearing` au-dessus du rondiste, rien au-dessus : le métal n'est pas
    // encore rabattu sur la couronne.
    let seat_only = |hole: f64, bearing: f64, below: f64| {
        cutter(
            gem,
            seat_poly,
            c,
            hole,
            false,
            1.0,
            gt + bearing - gem.top,
            below,
            None,
        )
    };
    alerts(gem, r, &mut g.warnings);
    // Ajour d'une autre forme que le contour (doc 23, A-13) : la fraise n'a plus de trou,
    // une pièce à part le creuse du dos jusque sous le rondiste.
    let hole_pct = if r.hole_shape == HoleShape::Outline {
        r.hole_pct
    } else {
        0.0
    };
    let hole_piece = |below: f64| -> Option<Piece> {
        if r.hole_shape == HoleShape::Outline || r.hole_pct <= 0.0 {
            return None;
        }
        let d = r.hole_pct / 100.0 * w;
        let (z0, z1) = (gem.bottom - below, gem.girdle_bottom - 0.01);
        let circle = |rad: f64| -> Vec<[f64; 2]> {
            (0..32)
                .map(|k| {
                    let a = std::f64::consts::TAU * (k as f64 + 0.5) / 32.0;
                    [rad * a.cos(), rad * a.sin()]
                })
                .collect()
        };
        Some(match r.hole_shape {
            HoleShape::Square => {
                let h = d / 2.0;
                prism(&[[-h, -h], [h, -h], [h, h], [-h, h]], z0, z1)
            }
            HoleShape::Cone => {
                let wide = d / 2.0 + (z1 - z0) * CONE_HOLE_DEG.to_radians().tan();
                loft(
                    &[ring(&circle(wide), z0), ring(&circle(d / 2.0), z1)],
                    false,
                )
            }
            _ => prism(&circle(d / 2.0), z0, z1),
        })
    };
    match r.style {
        Style::Prong => {
            // Variantes 5 à 8 (dernier recours) : griffe épaissie de 2 à 8 % (au plus
            // 0,04 mm sur une griffe de 0,45 mm) ; la navette de 1,5 × 0,75 mm n'a que
            // ce moyen de passer le noyau (doc 23, reste de la phase 1).
            let d = (r.prong_diameter + 2.0 * a)
                * if variant >= 5 {
                    1.0 + 0.02 * (variant - 4) as f64
                } else {
                    [1.0, 0.997, 1.004, 0.993, 1.007][variant as usize % 5]
                };
            // Fil plus fin que la griffe (pas de contact tangent entre les deux), mais d'au
            // moins 0,6 mm : au-dessus du minimum de fonte (doc 23, E-11).
            let rail_r = wire_diameter(d) / 2.0;
            // Dos plat (cabochon, rose) : le fil passe plus bas, sinon la griffe
            // rentre vers la pierre en un coude plus serré que son rayon et le tube se
            // recoupe (doc 23, E-04).
            let z_rail = if gem.flat_back() {
                gb - (1.2 * d + 0.6).max(0.6)
            } else {
                gb - 0.5 * pav.max(0.6)
            } + [0.0, 0.02, -0.02, 0.03, -0.03][variant as usize % 5];
            let rail_loop = wire_loop(
                &scaled(outline, gem.scale_at(z_rail)),
                0.25 + rail_r,
                1.6 * rail_r,
                phase,
            );
            // Dos plat : le fil haut passe sous la pierre ; le fil de base reste sous lui,
            // sinon la griffe le manque et il flotte (doc 24, F-08).
            let z_base = if gem.flat_back() {
                (gem.bottom - 0.4 - rail_r).min(z_rail - 2.0 * rail_r - GALLERY_GAP_MIN)
            } else {
                gem.bottom - 0.4 - rail_r
            };
            let base_loop = wire_loop(&scaled(outline, 0.45), rail_r, 1.6 * rail_r, phase + 0.21);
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
                    // Encoche sertie : 25 % de la griffe au plus (Stuller ; doc 23, E-18).
                    (false, false) => 0.25,
                };
                let rg = reach(u);
                let at = [
                    u[0] * rg + n[0] * dp * (0.5 - seat),
                    u[1] * rg + n[1] * dp * (0.5 - seat),
                ];
                let rr = GemInfo::reach_of(&rail_loop, u);
                let rb = GemInfo::reach_of(&base_loop, u);
                let tip = gt + tip_lift * crown - dp / 2.0;
                // L'axe de la griffe passe à côté de celui des fils (0,4 × leur rayon vers
                // l'extérieur) : deux tubes dont les axes se coupent font échouer la
                // réunion polyédrique (doc 23, E-04).
                let k = [0.4, 0.4, 0.55, 0.25, 0.7][variant as usize % 5];
                let (rr, rb) = (rr + k * rail_r, rb + k * rail_r);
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
            g.add.push(tube(
                &ring(&rail_loop, z_rail),
                rail_r,
                wire_sides,
                true,
                false,
            ));
            g.add.push(tube(
                &ring(&base_loop, z_base),
                rail_r,
                wire_sides,
                true,
                false,
            ));
            // Panier : une seconde galerie entre le fil haut et le fil de base, si les
            // fils gardent 0,4 mm entre eux (Stuller ; doc 23, A-09).
            if r.galleries >= 2 {
                let z_mid = 0.5 * (z_rail + z_base);
                let free = (z_rail - z_mid) - 2.0 * rail_r;
                if free >= GALLERY_GAP_MIN {
                    let s_rail = gem.scale_at(z_rail);
                    let s_mid = (0.5 * (s_rail + 0.45)).max(gem.scale_at(z_mid));
                    let mid_loop = wire_loop(
                        &scaled(outline, s_mid),
                        0.25 + rail_r,
                        1.6 * rail_r,
                        phase + 0.11,
                    );
                    g.add.push(tube(
                        &ring(&mid_loop, z_mid),
                        rail_r,
                        wire_sides,
                        true,
                        false,
                    ));
                } else {
                    g.warnings.push(Alert::new(
                        "gallery_close",
                        &[("gap_mm", free.max(0.0)), ("min_mm", GALLERY_GAP_MIN)],
                        format!(
                            "no room for a second gallery: the rails would be {:.2} mm apart \
                             (at least {GALLERY_GAP_MIN} mm)",
                            free.max(0.0)
                        ),
                    ));
                }
            }
            if open {
                g.cuts.push(cutter(
                    gem,
                    seat_poly,
                    c,
                    0.0,
                    false,
                    1.0,
                    2.0,
                    0.0,
                    Some(OPEN_BEARING_CROWN * crown),
                ));
            } else {
                g.cuts
                    .push(cutter(gem, seat_poly, c, 0.0, true, 1.0, 2.0, 0.0, None));
            }
        }
        Style::Bezel | Style::HalfBezel => {
            let z0 = gb - (0.6 * pav).max(0.8);
            // Pointe juste au-dessus du fond : elle y laisserait une peau mince. Le fond
            // descend et garde le minimum de détail sous la pointe (doc 24, F-09).
            let z0 =
                if !gem.flat_back() && (0.0..CAST_DETAIL_MIN + 0.1).contains(&(gem.bottom - z0)) {
                    gem.bottom - (CAST_DETAIL_MIN + 0.1)
                } else {
                    z0
                };
            let wall = r.wall + a;
            // Serti, la lèvre est couchée sur la couronne : sa hauteur est
            // `lip × sin(pente de la couronne)`, environ 35 % de la couronne d'un rond
            // (doc 23, E-13). Ouverte, elle est droite et garde toute sa hauteur.
            let z1 = if open {
                gt + r.lip + a
            } else {
                gt + (r.lip * gem.crown_slope().sin()).min(0.6 * crown.max(0.1))
            };
            if open {
                // Clos droit qui dépasse du rondiste, pas encore bruni.
                g.add.push(prism(&offset_any(outline, c + wall), z0, z1));
                g.cuts.push(cutter(
                    gem,
                    seat_poly,
                    c,
                    hole_pct,
                    false,
                    1.0,
                    2.0 + r.lip,
                    1.0 + gb - z0,
                    None,
                ));
                g.cuts.extend(hole_piece(1.0 + gb - z0));
            } else {
                // Clos bruni : le haut de la paroi est rabattu sur la couronne (son
                // contour suit celui de la couronne à cette hauteur).
                let s_top = gem.scale_at(z1.min(gem.top));
                g.add.push(loft(
                    &[
                        ring(&offset_any(outline, c + wall), z0),
                        ring(&offset_any(outline, c + wall), gt),
                        ring(&offset_any(&scaled(outline, s_top), c + wall), z1),
                    ],
                    false,
                ));
                g.cuts.push(cutter(
                    gem,
                    seat_poly,
                    c,
                    hole_pct,
                    true,
                    1.0,
                    2.0 + r.lip,
                    1.0 + gb - z0,
                    None,
                ));
                g.cuts.extend(hole_piece(1.0 + gb - z0));
            }
            if r.style == Style::HalfBezel {
                // Deux secteurs ôtés sur les grands côtés : les bouts de la paroi sont
                // coupés suivant le rayon, d'équerre avec elle (une coupe parallèle à
                // l'axe laissait des lames de 0,07 mm ; doc 24, F-09).
                let (l, big) = (gem.dims.length_mm, 2.0 * w + 10.0);
                for s in [1.0, -1.0] {
                    // Bouts de la coupe sur le contour, à ±30 % de la longueur, chacun
                    // coupé suivant la normale du contour en ce point.
                    let ends: Vec<([f64; 2], [f64; 2])> = [0.3 * l, -0.3 * l]
                        .iter()
                        .filter_map(|&x0| side_point(outline, x0, s))
                        .collect();
                    let poly = if let [(a, na), (b, nb)] = ends.as_slice() {
                        let d_in = 0.3 * w;
                        let mut poly = vec![
                            [a[0] - na[0] * d_in, a[1] - na[1] * d_in],
                            [a[0] + na[0] * big, a[1] + na[1] * big],
                            [b[0] + nb[0] * big, b[1] + nb[1] * big],
                            [b[0] - nb[0] * d_in, b[1] - nb[1] * d_in],
                        ];
                        let area: f64 = (0..4)
                            .map(|i| {
                                let (p, q) = (poly[i], poly[(i + 1) % 4]);
                                p[0] * q[1] - q[0] * p[1]
                            })
                            .sum();
                        if area < 0.0 {
                            poly.reverse();
                        }
                        poly
                    } else {
                        let (y0, y1) = if s > 0.0 {
                            (0.25 * w, big)
                        } else {
                            (-big, -0.25 * w)
                        };
                        vec![[-0.3 * l, y0], [0.3 * l, y0], [0.3 * l, y1], [-0.3 * l, y1]]
                    };
                    g.cuts.push(prism(&poly, gb, z1 + 1.0));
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
            // Étendue réelle du contour : le triangle n'est pas centré sur sa largeur
            // (sa base, le long de Y, mesure la longueur) ; doc 23, E-22.
            let half = |k: usize| outline.iter().map(|p| p[k].abs()).fold(0.0, f64::max);
            let (l, wd) = (2.0 * half(0), 2.0 * half(1));
            let ext = r.rail_ext.unwrap_or(r.wall) + a;
            // Rail ouvert : les parois sont écartées (rien au-dessus du rondiste), le
            // sertisseur les resserre sur la pierre.
            // Ouvert à moins de 100 % : les rails sont coulés à `seat_pct` du rondiste
            // (Stuller : 95 % pour des ronds, 98 % pour des pierres à pans), le
            // sertisseur y fraise la rainure (doc 24, F-10).
            let y_in = if open && r.seat_pct < 99.95 {
                r.seat_pct / 100.0 * wd / 2.0
            } else if open {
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
                g.cuts.push(seat_only(hole_pct, 0.05, 1.0 + r.wall));
                g.cuts.extend(hole_piece(1.0 + r.wall));
            } else {
                g.cuts.push(cutter(
                    gem,
                    seat_poly,
                    c,
                    hole_pct,
                    true,
                    1.0,
                    2.0,
                    1.0 + r.wall,
                    None,
                ));
                g.cuts.extend(hole_piece(1.0 + r.wall));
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
                .push(cutter(gem, seat_poly, c, 0.0, true, 1.0, 2.0, 0.0, None));
        }
        Style::Illusion => {
            // Plaque d'au moins 0,8 mm (paroi de structure, Stuller) : à 0,46 mm, celle
            // d'une pierre de 2 mm ou d'un halo ne coulait pas (doc 24, F-05, F-09).
            let z1 = gt + 0.35 * crown + a;
            // Dos plat : la pierre repose sur un rebord d'au moins le minimum de détail.
            let ledge = if gem.flat_back() {
                CAST_DETAIL_MIN + 0.1
            } else {
                0.2
            };
            let z0 = (gb - ledge).min(z1 - r.lip);
            g.add.push(prism(&offset(outline, c + r.wall + a), z0, z1));
            // Ouvert : le bord de la plaque est droit, pas encore rabattu sur la couronne.
            g.cuts.push(cutter(
                gem, seat_poly, c, hole_pct, !open, 1.0, 2.0, 1.0, None,
            ));
            g.cuts.extend(hole_piece(1.0));
        }
        Style::Bead | Style::Flush | Style::Seat => {
            // Massé : la lèvre brunie sur le rondiste n'existe qu'une fois serti.
            let top_scale = if r.style == Style::Flush && !open {
                0.97
            } else {
                1.0
            };
            // Trou de lumière : 3 mm sous la pointe, ou à travers le métal quand il en
            // resterait moins de 1 mm (doc 24, F-09 : peau de 0,43 mm sous un triangle).
            let below = match r.floor {
                Some(f) if f < 4.0 => (f + 0.5).max(3.0),
                _ => 3.0,
            };
            g.cuts.push(cutter(
                gem, seat_poly, c, hole_pct, false, top_scale, 3.0, below, None,
            ));
            g.cuts.extend(hole_piece(below));
            // Hauteur de la surface du métal au bord de la pierre (doc 23, E-03, A-03).
            let level = surface.and_then(|f| {
                let probes: Vec<f64> = (0..8)
                    .filter_map(|k| {
                        let u = dir(std::f64::consts::TAU * k as f64 / 8.0);
                        let rr = reach(u) + c + 0.5 * r.bead_diameter;
                        f([u[0] * rr, u[1] * rr])
                    })
                    .collect();
                (!probes.is_empty()).then(|| probes.iter().sum::<f64>() / probes.len() as f64)
            });
            if let Some(z_s) = level {
                // Le métal doit passer au-dessus du rondiste pour tenir la pierre.
                if z_s < gt + 0.05 {
                    g.warnings.push(Alert::new(
                        "stone_high",
                        &[("mm", gt - z_s)],
                        format!(
                            "the girdle stands {:.2} mm above the metal surface: the stone \
                             is not held (use « place in the metal »)",
                            gt - z_s
                        ),
                    ));
                } else if z_s > gem.top + 0.3 {
                    g.warnings.push(Alert::new(
                        "stone_deep",
                        &[("mm", z_s - gem.top)],
                        format!(
                            "the table is {:.2} mm below the metal surface: the stone is \
                             sunk too deep (use « place in the metal »)",
                            z_s - gem.top
                        ),
                    ));
                }
            }
            if r.style == Style::Bead {
                let rb = r.bead_diameter / 2.0;
                // Places des grains : (départ, direction de recul). Par défaut aux coins
                // (ou aux quatre diagonales) ; dans un rang, des grains partagés entre deux
                // pierres voisines, donnés par l'opération du rang (doc 23, A-08).
                let starts: Vec<([f64; 2], [f64; 2])> = match &r.beads {
                    Some(list) => list
                        .iter()
                        .map(|b| {
                            let d = {
                                let l = b[2].hypot(b[3]).max(1e-12);
                                [b[2] / l, b[3] / l]
                            };
                            let k = if open { 0.75 * rb } else { 0.0 };
                            ([b[0] + d[0] * k, b[1] + d[1] * k], d)
                        })
                        .collect(),
                    None => {
                        let n = if gem.corners.len() >= 3 {
                            gem.corners.len()
                        } else {
                            4
                        };
                        (0..n)
                            .map(|k| {
                                let u = if gem.corners.len() >= 3 {
                                    let a = gem.corners[k].at;
                                    let l = (a[0] * a[0] + a[1] * a[1]).sqrt().max(1e-12);
                                    [a[0] / l, a[1] / l]
                                } else {
                                    dir(std::f64::consts::FRAC_PI_4
                                        + std::f64::consts::FRAC_PI_2 * k as f64)
                                };
                                // Ouvert : le grain est levé à côté de la pierre, pas encore
                                // rabattu sur le rondiste. Serti : 70 % du grain visible
                                // (Stuller), poussé sur le bord de la pierre.
                                let rr = if open {
                                    reach(u) + c + rb
                                } else {
                                    reach(u) + c + 0.25 * rb
                                };
                                ([u[0] * rr, u[1] * rr], u)
                            })
                            .collect()
                    }
                };
                if starts.is_empty() {
                    // Doc 24, F-01 : un serti grain sans grain ne tient pas la pierre.
                    g.warnings.push(Alert::new(
                        "bead_missing",
                        &[],
                        "this bead setting has no bead: nothing holds the stone".into(),
                    ));
                }
                // Les grains sont posés sur la surface du métal à leur place, et non plus
                // à la hauteur de la table : un grain ne flotte plus et ne disparaît plus
                // (doc 23, E-03).
                let lift = if open { 0.2 * rb } else { -0.4 * rb };
                let need = rb + c.max(0.01);
                let clear = |p: [f64; 2], z: f64| {
                    let rho = p[0].hypot(p[1]);
                    if rho < 1e-9 {
                        return 0.0;
                    }
                    let u = [p[0] / rho, p[1] / rho];
                    let ru = reach(u);
                    let prof: Vec<(f64, f64)> =
                        gem.envelope.iter().map(|e| (ru * e[1], e[0])).collect();
                    profile_distance(&prof, rho, z)
                };
                for (k, (start, d)) in starts.into_iter().enumerate() {
                    let at_z = |p: [f64; 2]| {
                        surface.and_then(|f| f(p)).or(level).unwrap_or(gem.top) + lift
                    };
                    // Le grain recule tant qu'il touche la pierre : au contact de la
                    // couronne, sans y entrer (doc 23, phase 2 : aucune pierre dans le
                    // métal, serti ou ouvert).
                    let mut p = start;
                    // Grain au creux de trois pierres (pavé en quinconce) : il se lève.
                    let raise = d[0].hypot(d[1]) < 0.5;
                    let mut dz = 0.0;
                    for _ in 0..400 {
                        if clear(p, at_z(p) + dz) >= need {
                            break;
                        }
                        if raise {
                            dz += 0.005;
                        } else {
                            p = [p[0] + 0.005 * d[0], p[1] + 0.005 * d[1]];
                        }
                    }
                    let z = match surface.and_then(|f| f(p)).or(level) {
                        Some(z_s) => z_s + lift + dz,
                        None => {
                            g.warnings.push(Alert::new(
                                "bead_floating",
                                &[("index", (k + 1) as f64)],
                                format!(
                                    "bead {} does not touch the metal (no surface under it)",
                                    k + 1
                                ),
                            ));
                            gem.top + lift
                        }
                    };
                    g.extra.push(sphere(Point3::new(p[0], p[1], z), rb, 16));
                }
            }
        }
    }
    g
}

#[cfg(test)]
pub(crate) mod tests {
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
            // Le rail serti recouvre le rondiste (2,5 % par côté) : ses parois sont plus
            // larges que celles du rail ouvert, écartées de la pierre.
            if style != Style::Channel {
                assert!(volume(&go) > volume(&gs), "{style:?}");
            }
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
