//! American national pipe taper threads NPT (ASME B1.20.1).
//!
//! Conception (français) : saisis : diamètre extérieur du tube `D`, filets au pouce,
//! longueur d'engagement à la main `L1` (non reproductible par formule) et l'avant-trou
//! usuel. Calculé (pouces) : `p = 1/n`, `E0 = D − (0,05 D + 1,1) p` (diamètre sur
//! flancs au petit bout), `E1 = E0 + L1/16` (au plan de jauge), `L2 = (0,8 D + 6,8) p`
//! (filetage efficace), `L3 = 3 p` (2 p pour 8 filets au pouce : longueur de vissage à
//! la clé du taraudage), hauteur de filet `h = 0,8 p`, conicité 1:16 sur le diamètre.
//! Tolérance de jaugeage : ±1 tour (mâle et femelle).
//!
//! Diamètres : `major_mm` de la ligne est le **diamètre extérieur du tube** (`D`, 21,336
//! pour 1/2) ; le diamètre majeur au plan de jauge est `E1 + 0,8 p` (≈ 21,22 pour 1/2),
//! dans `TaperSpec::gauge_major_mm`, que la géométrie et les contrôles utilisent
//! (vérification du 2026-11-18 : écart de libellé, pas de valeur).

use super::family::{Family, Status, TableInfo, round_to};
use super::{TaperSpec, ThreadSpec};

/// Metadata of the NPT table.
///
/// Revision 2 (2026-11-26): 1/2-14 and 1-11.5 reviewed by a human.
/// Revision 3 (2026-11-26): every row reviewed by a human.
pub const TABLE: TableInfo = TableInfo {
    revision: 3,
    status: Status::Reviewed,
    ai_assisted: true,
    sources: &["wiki-npt", "ames-npt", "etb-npt", "md-npt", "ee-npt"],
};

const INCH: f64 = 25.4;

/// (size, pipe OD in, tpi, L1 in, tap drill in).
const ROWS: &[(&str, f64, f64, f64, Option<f64>)] = &[
    ("1/16", 0.3125, 27.0, 0.160, None),
    ("1/8", 0.405, 27.0, 0.1615, Some(0.339)),
    ("1/4", 0.540, 18.0, 0.2278, Some(0.4375)),
    ("3/8", 0.675, 18.0, 0.240, Some(0.578125)),
    ("1/2", 0.840, 14.0, 0.320, Some(0.71875)),
    ("3/4", 1.050, 14.0, 0.339, Some(0.921875)),
    ("1", 1.315, 11.5, 0.400, Some(1.15625)),
    ("1-1/4", 1.660, 11.5, 0.420, Some(1.5)),
    ("1-1/2", 1.900, 11.5, 0.420, Some(1.734375)),
    ("2", 2.375, 11.5, 0.436, Some(2.21875)),
    ("2-1/2", 2.875, 8.0, 0.682, Some(2.625)),
    ("3", 3.500, 8.0, 0.766, Some(3.25)),
    ("3-1/2", 4.000, 8.0, 0.821, Some(3.75)),
    ("4", 4.500, 8.0, 0.844, Some(4.25)),
    ("5", 5.563, 8.0, 0.937, Some(5.28125)),
    ("6", 6.625, 8.0, 0.958, Some(6.34375)),
    ("8", 8.625, 8.0, 1.063, None),
    ("10", 10.750, 8.0, 1.210, None),
    ("12", 12.750, 8.0, 1.360, None),
    ("14", 14.000, 8.0, 1.562, None),
    ("16", 16.000, 8.0, 1.812, None),
    ("18", 18.000, 8.0, 2.000, None),
    ("20", 20.000, 8.0, 2.125, None),
    ("24", 24.000, 8.0, 2.375, None),
];

/// Computed NPT dimensions in inch: (E0, E1, L2, L3).
pub(crate) fn dims_inch(d: f64, tpi: f64, l1: f64) -> (f64, f64, f64, f64) {
    let p = 1.0 / tpi;
    let e0 = d - (0.05 * d + 1.1) * p;
    let e1 = e0 + l1 / 16.0;
    let l2 = (0.8 * d + 6.8) * p;
    let l3 = if tpi <= 8.0 { 2.0 * p } else { 3.0 * p };
    (e0, e1, l2, l3)
}

/// Every NPT row.
pub(crate) fn specs() -> Vec<ThreadSpec> {
    ROWS.iter()
        .map(|&(size, d, tpi, l1, drill)| {
            let p = 1.0 / tpi;
            let (e0, e1, l2, l3) = dims_inch(d, tpi, l1);
            let taper = TaperSpec {
                ratio: 1.0 / 16.0,
                gauge_length_mm: l1 * INCH,
                gauge_tolerance_mm: p * INCH,
                internal_gauge_tolerance_mm: p * INCH,
                gauge_major_mm: (e1 + 0.8 * p) * INCH,
                gauge_pitch_mm: e1 * INCH,
                useful_length_mm: l2 * INCH,
                useful_length_min_mm: l2 * INCH,
                wrench_mm: l3 * INCH,
                small_end_pitch_mm: Some(e0 * INCH),
            };
            // Avant-trou sans valeur usuelle recoupée (1/16, au-delà de 6) : diamètre
            // intérieur au plan de jauge, au 0,1 mm inférieur (même logique que les
            // forets usuels des autres tailles).
            let (tap, practice) = match drill {
                Some(x) => (
                    x * INCH,
                    "usual straight drill (Wikipedia, Engineering ToolBox)",
                ),
                None => (
                    (((e1 - 0.8 * p) * INCH) * 10.0).floor() / 10.0,
                    "straight drill: minor diameter at the gauge plane, rounded down to 0.1 mm",
                ),
            };
            ThreadSpec {
                family: Family::Npt,
                size: size.to_string(),
                major_mm: d * INCH,
                pitch_mm: p * INCH,
                tpi: Some(tpi),
                coarse: false,
                tap_drill_mm: round_to(tap, 4),
                tap_drill_practice: practice,
                taper: Some(taper),
                custom: None,
                status: Status::CrossChecked,
                sources: vec!["wiki-npt", "ames-npt", "etb-npt"],
                note: "",
            }
        })
        .collect()
}
