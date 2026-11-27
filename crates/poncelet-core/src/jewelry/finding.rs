//! Findings (apprêts) of pendants and earrings (doc 23, A-15): a bail sized from the
//! chain, a pad with a pilot hole for an earring post soldered after casting.
//!
//! Conception (français) : une fonction `design.finding` (`type` = `bail` ou `post`),
//! corps à part ou fusionné avec `target`. Règles (PROVENANCE.md, « Apprêts ») :
//! - bélière : diamètre intérieur = partie la plus large de la chaîne (ou du fermoir),
//!   plus 1,5 à 2 mm (1,75 par défaut) ; fil de 1,0 mm par défaut (fil libre de 1,0 mm au
//!   moins chez Shapeways), alerte sous 0,8 mm. La boucle est dans le plan YZ (la
//!   chaîne passe le long de X), son pied au point `x`, `y`, `z`, noyé d'un demi-fil ;
//! - plot de tige : la tige (0,8 mm, calibre 20) se soude après la fonte (Cooksongold) ;
//!   le plot porte un trou d'amorce du diamètre de la tige, profond de 2 fois ce
//!   diamètre au plus (règle des trous d'amorce de Stuller), dans une paroi de 0,5 mm
//!   (paroi de décor mini de Stuller). Le plot part du point vers −Z (le dos) ;
//! - tige de coulée (`sprue`, doc 23, A-19) : pour qui coule lui-même. Une tige droite
//!   conique, de section 70 à 150 % de celle de l'attache (100 % par défaut), 1,1 fois
//!   plus large au bout qu'à l'attache (conicité d'une tige droite), partant du point
//!   `x`, `y`, `z` dans la direction `dx`, `dy`, `dz` (E. Bell, Ganoksin). Sa longueur
//!   (6 mm par défaut) est un choix [EST] : aucune source n'en donne. Les services de
//!   fonte refusent les tiges : à supprimer avant de leur envoyer le fichier.

use super::mesh::{Piece, prism, tube};
use super::setting::Alert;
use kernel_api::gustave_math::Point3;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

/// Kind of findings.
pub const FINDING_KIND: &str = "design.finding";
/// Room added to the widest part of the chain for a bail (mm; 1.5 to 2 mm).
pub const BAIL_ROOM: f64 = 1.75;
/// Default bail wire (mm).
pub const BAIL_WIRE: f64 = 1.0;
/// Thinnest bail wire (mm; supported wire of Shapeways and Cooksongold walls).
pub const BAIL_WIRE_MIN: f64 = 0.8;
/// Earring post diameter (mm; 20 gauge).
pub const POST_DIAMETER: f64 = 0.8;
/// Wall around the pilot hole of a post pad (mm).
pub const POST_WALL: f64 = 0.5;
/// Comfortable earring (g, each): heavier ones pull on the ear lobe.
pub const EARRING_COMFORT_G: f64 = 4.0;
/// Heavy earring (g, each).
pub const EARRING_HEAVY_G: f64 = 8.0;
/// Sprue section, % of the section of the attachment (Ganoksin: 70 to 150 %).
pub const SPRUE_SECTION_PCT: (f64, f64, f64) = (70.0, 100.0, 150.0);
/// Largest sprue diameter, fraction of the width of the face it joins (doc 24, F-13;
/// estimate: the sprue stays inside the face, the kernel keeps clear of its edges).
pub const SPRUE_FACE_MAX: f64 = 0.75;
/// Smallest sprue diameter accepted by a finding (mm).
pub const SPRUE_MIN_DIAMETER: f64 = 0.8;
/// Taper of a straight sprue: far end / attachment diameter (Ganoksin).
pub const SPRUE_TAPER: f64 = 1.1;
/// Default sprue length (mm, [EST]: no source gives one).
pub const SPRUE_LENGTH: f64 = 6.0;
/// Depth the sprue is sunk into the piece (mm, a join, not a size).
const SPRUE_SINK: f64 = 0.3;

/// Type of finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindingType {
    /// Pendant bail.
    Bail,
    /// Pad for an earring post.
    Post,
    /// Casting sprue (for casting yourself).
    Sprue,
}

impl FindingType {
    /// Parses `bail` / `post` (French « bélière », « tige », « plot »).
    pub fn parse(text: &str) -> Option<FindingType> {
        Some(match super::cut::normalise(text).as_str() {
            "bail" | "beliere" => FindingType::Bail,
            "post" | "tige" | "plot" | "earring" | "boucle" => FindingType::Post,
            "sprue" | "jet" | "tige_de_coulee" | "carotte" => FindingType::Sprue,
            _ => return None,
        })
    }

    /// Stable identifier.
    pub fn id(self) -> &'static str {
        match self {
            FindingType::Bail => "bail",
            FindingType::Post => "post",
            FindingType::Sprue => "sprue",
        }
    }
}

/// Dimensions of a finding, defaults filled in.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FindingDims {
    /// Type.
    pub kind: FindingType,
    /// Bail: inside diameter (mm). Post: pilot hole diameter (the post). Sprue:
    /// diameter at the attachment.
    pub inside: f64,
    /// Bail: wire diameter (mm). Post: pad diameter. Sprue: diameter at the far end.
    pub wire: f64,
    /// Post: pad height = pilot hole depth (mm); sprue: length; bail: 0.
    pub height: f64,
}

/// Fills the defaults: a bail from the widest part of the chain (`chain`, mm) or its
/// `inside` diameter, its `wire`; a post pad from the post diameter (`inside`).
pub fn dims(
    kind: FindingType,
    chain: Option<f64>,
    inside: Option<f64>,
    wire: Option<f64>,
) -> Result<FindingDims, (&'static str, String)> {
    let check = |k: &'static str, v: f64, lo: f64, hi: f64| {
        if v.is_finite() && (lo..=hi).contains(&v) {
            Ok(v)
        } else {
            Err((k, format!("`{k}` must be between {lo} and {hi} mm")))
        }
    };
    Ok(match kind {
        FindingType::Bail => {
            let inside = match (inside, chain) {
                (Some(i), _) => check("inside", i, 1.0, 30.0)?,
                (None, Some(c)) => check("chain", c, 0.3, 25.0)? + BAIL_ROOM,
                (None, None) => 2.0 + BAIL_ROOM,
            };
            FindingDims {
                kind,
                inside,
                wire: check("wire", wire.unwrap_or(BAIL_WIRE), 0.3, 6.0)?,
                height: 0.0,
            }
        }
        FindingType::Sprue => {
            let d = check("inside", inside.unwrap_or(2.5), SPRUE_MIN_DIAMETER, 8.0)?;
            FindingDims {
                kind,
                inside: d,
                wire: d * SPRUE_TAPER,
                height: check("length", wire.unwrap_or(SPRUE_LENGTH), 1.0, 40.0)?,
            }
        }
        FindingType::Post => {
            let d = check("inside", inside.unwrap_or(POST_DIAMETER), 0.5, 2.0)?;
            FindingDims {
                kind,
                inside: d,
                wire: d + 2.0 * POST_WALL,
                height: 2.0 * d,
            }
        }
    })
}

/// Alerts of a finding (`chain`: widest part of the chain, when known).
pub fn alerts(d: &FindingDims, chain: Option<f64>) -> Vec<Alert> {
    let mut out = Vec::new();
    let alert = |kind: &str, values: &[(&str, f64)], message: String| Alert {
        kind: kind.into(),
        values: values.iter().map(|(k, v)| ((*k).into(), *v)).collect(),
        message,
    };
    if d.kind == FindingType::Bail {
        if d.wire < BAIL_WIRE_MIN {
            out.push(alert(
                "bail_wire_thin",
                &[("wire_mm", d.wire), ("min_mm", BAIL_WIRE_MIN)],
                format!(
                    "a bail wire of {:.2} mm is under {BAIL_WIRE_MIN} mm: it will bend or not cast",
                    d.wire
                ),
            ));
        }
        if let Some(c) = chain
            && d.inside < c + 1.5
        {
            out.push(alert(
                "bail_tight",
                &[("inside_mm", d.inside), ("chain_mm", c)],
                format!(
                    "a bail of {:.2} mm inside for a chain of {c:.2} mm: leave 1.5 to 2 mm more \
                     (the clasp must pass)",
                    d.inside
                ),
            ));
        }
    }
    out
}

/// Sprue diameter at the attachment for a local thickness `t` of the piece (mm): the
/// attachment taken as a disc of that diameter, the sprue section `pct` % of it.
pub fn sprue_diameter(t: f64, pct: f64) -> f64 {
    t * (pct / 100.0).sqrt()
}

/// Pieces of a finding at `at` (world, mm): metal added, and removed (pilot hole).
/// `dir`: direction of a sprue (unit).
pub fn pieces(d: &FindingDims, at: [f64; 3], dir: [f64; 3]) -> (Piece, Option<Piece>) {
    match d.kind {
        FindingType::Sprue => {
            let l = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2])
                .sqrt()
                .max(1e-12);
            let u = [dir[0] / l, dir[1] / l, dir[2] / l];
            // Repère autour de l'axe.
            let a = if u[2].abs() < 0.9 {
                [0.0, 0.0, 1.0]
            } else {
                [1.0, 0.0, 0.0]
            };
            let cross = |p: [f64; 3], q: [f64; 3]| {
                [
                    p[1] * q[2] - p[2] * q[1],
                    p[2] * q[0] - p[0] * q[2],
                    p[0] * q[1] - p[1] * q[0],
                ]
            };
            let e1 = cross(u, a);
            let n1 = (e1[0] * e1[0] + e1[1] * e1[1] + e1[2] * e1[2]).sqrt();
            let e1 = [e1[0] / n1, e1[1] / n1, e1[2] / n1];
            let e2 = cross(u, e1);
            let ring_at = |s: f64, r: f64| -> Vec<Point3> {
                (0..32)
                    .map(|k| {
                        let a = TAU * (k as f64 + 0.5) / 32.0;
                        let (c, sn) = (a.cos() * r, a.sin() * r);
                        Point3::new(
                            at[0] + u[0] * s + e1[0] * c + e2[0] * sn,
                            at[1] + u[1] * s + e1[1] * c + e2[1] * sn,
                            at[2] + u[2] * s + e1[2] * c + e2[2] * sn,
                        )
                    })
                    .collect()
            };
            let piece = super::mesh::loft(
                &[
                    ring_at(-SPRUE_SINK, d.inside / 2.0),
                    ring_at(d.height, d.wire / 2.0),
                ],
                false,
            );
            (piece, None)
        }
        FindingType::Bail => {
            let rw = d.wire / 2.0;
            let r = d.inside / 2.0 + rw;
            // Pied noyé d'un demi-fil dans la pièce.
            let yc = at[1] + r - rw;
            let n = 48;
            let path: Vec<Point3> = (0..n)
                .map(|k| {
                    let a = TAU * k as f64 / n as f64;
                    Point3::new(at[0], yc - r * a.cos(), at[2] + r * a.sin())
                })
                .collect();
            (tube(&path, rw, 16, true, false), None)
        }
        FindingType::Post => {
            let circle = |rad: f64| -> Vec<[f64; 2]> {
                (0..32)
                    .map(|k| {
                        let a = TAU * (k as f64 + 0.5) / 32.0;
                        [at[0] + rad * a.cos(), at[1] + rad * a.sin()]
                    })
                    .collect()
            };
            // Plot du point vers le dos (−Z), noyé de 0,2 mm dans la pièce.
            let pad = prism(&circle(d.wire / 2.0), at[2] - d.height, at[2] + 0.2);
            let hole = prism(
                &circle(d.inside / 2.0),
                at[2] - d.height - 0.1,
                at[2] - 0.001,
            );
            (pad, Some(hole))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bail_is_sized_from_the_chain_and_a_post_pad_from_the_post() {
        let b = dims(FindingType::Bail, Some(2.5), None, None).expect("bail");
        assert!((b.inside - 4.25).abs() < 1e-9 && b.wire == BAIL_WIRE);
        assert!(alerts(&b, Some(2.5)).is_empty());
        let tight = dims(FindingType::Bail, None, Some(3.0), Some(0.6)).expect("tight");
        let kinds: Vec<String> = alerts(&tight, Some(2.5))
            .into_iter()
            .map(|a| a.kind)
            .collect();
        assert_eq!(kinds, ["bail_wire_thin", "bail_tight"]);
        let p = dims(FindingType::Post, None, None, None).expect("post");
        assert!((p.height - 1.6).abs() < 1e-9 && (p.wire - 1.8).abs() < 1e-9);
        let s = dims(FindingType::Sprue, None, Some(2.0), None).expect("sprue");
        assert!((s.wire - 2.2).abs() < 1e-9 && s.height == SPRUE_LENGTH);
        // Section de 100 % : même aire qu'un disque de l'épaisseur de l'attache.
        assert!((sprue_diameter(3.0, 100.0) - 3.0).abs() < 1e-12);
        assert!((sprue_diameter(3.0, 50.0) - 3.0 * 0.5f64.sqrt()).abs() < 1e-12);
        for d in [b, p, s] {
            let (add, cut) = pieces(&d, [0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
            assert!(
                add.mesh("F", 0)
                    .expect("mesh")
                    .edge_stats()
                    .is_closed_manifold()
            );
            if let Some(c) = cut {
                assert!(
                    c.mesh("H", 1)
                        .expect("hole")
                        .edge_stats()
                        .is_closed_manifold()
                );
            }
        }
        assert!(dims(FindingType::Bail, Some(-1.0), None, None).is_err());
    }
}
