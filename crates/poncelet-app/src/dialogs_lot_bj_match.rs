//! Lot BJ, suite (doc 22 §3.6–3.8) : faire correspondre le modèle à SA pierre.
//!
//! Conception (français) :
//! - section repliée **« Avancé : ajuster à ma pierre »** des dialogues Pierre et
//!   Estimer : qualité de taille, forme du contour (épaules, extrémités, asymétrie),
//!   pavillon (principales, disposition, gradins, bombé), **mesures** au pied à coulisse
//!   et poids pesé (écart et confiance en direct). Chaque libellé porte une infobulle
//!   avec un **petit schéma** dessiné à partir des vraies formes du cœur (trois contours
//!   ou profils côte à côte : peu, défaut, beaucoup) ;
//! - fenêtre **« Ajuster sur une photo »** : la photo est chargée (PNG ou JPEG,
//!   réduite à 2000 px), l'échelle vient du carré noir de la mire (repéré
//!   automatiquement, `poncelet_core::jewelry::photo`) ou de deux clics sur une
//!   distance connue ; l'utilisateur clique 6 à 12 points sur le bord, Gustave ajuste le
//!   contour (`jewelry::fit`) et dessine le contour ajusté et chaque point coloré selon
//!   son écart ; « Appliquer » écrit les cotes dans le dialogue. La vue de profil ajuste
//!   de même couronne, pavillon et rondiste. L'état de la fenêtre vit dans la mémoire
//!   d'egui (pas dans les paramètres de l'opération) ;
//! - dialogues des opérations de comparaison : feuille 1:1, mire, gabarits 3D.

use super::{FormCx, combo, expr_bare, path_field, remove, set, text_of};
use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use gustave_widgets::Msg;
use gustave_widgets::controls;
use gustave_widgets::form_layout::{self, group_title};
use gustave_widgets::numfmt::number;
use poncelet_core::jewelry::cut::{Cut, Family};
use poncelet_core::jewelry::fit::{OutlineFit, ProfileFit, fit_outline, fit_profile, silhouette};
use poncelet_core::jewelry::gem::{GemSpec, outline_polygon};
use poncelet_core::jewelry::shape::{
    self, Confidence, PavilionStyle, Quality, has_ends, has_lame_outline, has_shoulders,
    planar_brilliant,
};
use serde_json::{Value as Json, json};
use std::sync::{Arc, Mutex};

/// A small drawing shown in the tooltip of a parameter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Schema {
    Shoulders,
    Ends,
    Asymmetry,
    PavilionMains,
    PavilionStyle,
    Bulge,
    Depth,
    Crown,
    Table,
    Quality,
    Weight,
}

pub(crate) fn stroke(ui: &Ui, w: f32) -> Stroke {
    let p = gustave_widgets::style::theme(ui.ctx()).palette;
    Stroke::new(w, Color32::from(p.text))
}

/// Draws `poly` (mm) fitted into `rect`, y up.
fn draw_poly(ui: &Ui, rect: Rect, poly: &[[f64; 2]], s: Stroke, closed: bool) {
    if poly.len() < 2 {
        return;
    }
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for q in poly {
        x0 = x0.min(q[0]);
        x1 = x1.max(q[0]);
        y0 = y0.min(q[1]);
        y1 = y1.max(q[1]);
    }
    let k = (f64::from(rect.width()) / (x1 - x0).max(1e-9))
        .min(f64::from(rect.height()) / (y1 - y0).max(1e-9))
        * 0.9;
    let c = rect.center();
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let mut pts: Vec<Pos2> = poly
        .iter()
        .map(|q| {
            pos2(
                c.x + ((q[0] - mx) * k) as f32,
                c.y - ((q[1] - my) * k) as f32,
            )
        })
        .collect();
    if closed {
        pts.push(pts[0]);
    }
    ui.painter().add(egui::Shape::line(pts, s));
}

/// Three small pictures side by side: low, default, high.
fn three(ui: &mut Ui, polys: [Vec<[f64; 2]>; 3], labels: [&str; 3], closed: bool) {
    ui.horizontal(|ui| {
        for (poly, label) in polys.iter().zip(labels) {
            ui.vertical(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(78.0, 54.0), Sense::hover());
                draw_poly(ui, rect, poly, stroke(ui, 1.3), closed);
                controls::muted(ui, label);
            });
        }
    });
}

fn oval(p: f64, q: f64, x0: f64) -> Vec<[f64; 2]> {
    shape::lame_outline(3.5, 2.5, p, q, q, x0)
}

fn side(spec: &GemSpec) -> Vec<[f64; 2]> {
    silhouette(spec, false).unwrap_or_default()
}

/// The tooltip drawing of a parameter.
pub(crate) fn draw_schema(ui: &mut Ui, schema: Schema) {
    let base = GemSpec::new(Cut::Oval, 7.0, Some(5.0));
    match schema {
        Schema::Shoulders => three(
            ui,
            [
                oval(1.7, 1.7, 0.0),
                oval(2.3, 2.3, 0.0),
                oval(3.2, 3.2, 0.0),
            ],
            ["1,7", "2,3", "3,2"],
            true,
        ),
        Schema::Ends => three(
            ui,
            [
                shape::lame_outline(3.5, 2.5, 2.3, 1.0, 1.0, 0.0),
                oval(2.3, 2.0, 0.0),
                oval(2.3, 3.5, 0.0),
            ],
            ["1", "2", "3,5"],
            true,
        ),
        Schema::Asymmetry => three(
            ui,
            [
                oval(2.2, 2.2, -0.3),
                oval(2.2, 2.2, 0.0),
                oval(2.2, 2.2, 0.3),
            ],
            ["−0,3", "0", "+0,3"],
            true,
        ),
        Schema::PavilionMains => {
            // Contour et principales vus de dessous : 4, 6 et 8 principales.
            ui.horizontal(|ui| {
                for n in [4usize, 6, 8] {
                    ui.vertical(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(78.0, 54.0), Sense::hover());
                        let o = oval(2.3, 2.3, 0.0);
                        draw_scaled(ui, rect, &o, &o, stroke(ui, 1.3));
                        for k in 0..n {
                            let t = 2.0 * std::f64::consts::PI * k as f64 / n as f64;
                            let end = [3.4 * t.cos(), 2.4 * t.sin()];
                            draw_scaled(ui, rect, &[[0.0, 0.0], end], &o, stroke(ui, 0.8));
                        }
                        controls::muted(ui, format!("{n}"));
                    });
                }
            });
        }
        Schema::PavilionStyle => {
            ui.horizontal(|ui| {
                let o = oval(2.3, 2.3, 0.0);
                ui.vertical(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(90.0, 60.0), Sense::hover());
                    draw_scaled(ui, rect, &o, &o, stroke(ui, 1.3));
                    for k in 0..8 {
                        let t = std::f64::consts::PI * k as f64 / 4.0;
                        let end = [3.4 * t.cos(), 2.4 * t.sin()];
                        draw_scaled(ui, rect, &[[0.0, 0.0], end], &o, stroke(ui, 0.8));
                    }
                    controls::muted(
                        ui,
                        Msg::PavilionBrilliant
                            .text()
                            .split(' ')
                            .next()
                            .unwrap_or(""),
                    );
                });
                ui.vertical(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(90.0, 60.0), Sense::hover());
                    draw_scaled(ui, rect, &o, &o, stroke(ui, 1.3));
                    for f in [0.7, 0.45, 0.2] {
                        let r: Vec<[f64; 2]> = o.iter().map(|q| [q[0] * f, q[1] * f]).collect();
                        draw_scaled(ui, rect, &r, &o, stroke(ui, 0.8));
                    }
                    controls::muted(ui, Msg::PavilionStep.text().split(' ').next().unwrap_or(""));
                });
            });
        }
        Schema::Bulge => {
            let mut b = base;
            b.shape.bulge_deg = Some(10.0);
            let mut c = base;
            c.shape.bulge_deg = Some(5.0);
            three(
                ui,
                [side(&base), side(&c), side(&b)],
                ["0°", "5°", "10°"],
                true,
            );
        }
        Schema::Depth | Schema::Crown | Schema::Table | Schema::Weight => {
            let (rect, _) = ui.allocate_exact_size(vec2(200.0, 90.0), Sense::hover());
            let sil = side(&base);
            draw_poly(ui, rect, &sil, stroke(ui, 1.3), true);
            let g = base.build().ok();
            if let Some(g) = g {
                let accent = Color32::from(gustave_widgets::style::theme(ui.ctx()).palette.accent);
                let s = Stroke::new(2.0, accent);
                let (top, bot, gt) = (g.top, g.bottom, g.girdle_top);
                let arrow = match schema {
                    Schema::Depth => vec![[3.9, top], [3.9, bot]],
                    Schema::Crown => vec![[3.9, top], [3.9, gt]],
                    Schema::Table => vec![[-1.5, top + 0.25], [1.5, top + 0.25]],
                    _ => vec![[-3.5, bot - 0.3], [3.5, bot - 0.3]],
                };
                draw_scaled(ui, rect, &arrow, &sil, s);
            }
        }
        Schema::Quality => {
            let com = base.with_quality(Quality::Commercial);
            ui.horizontal(|ui| {
                for (s, l) in [(base, Msg::QualityPrecision), (com, Msg::QualityCommercial)] {
                    ui.vertical(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(110.0, 70.0), Sense::hover());
                        // Les deux profils au même cadrage (celui du plus profond).
                        draw_scaled(ui, rect, &side(&s), &side(&com), stroke(ui, 1.3));
                        controls::muted(ui, l.text().split(' ').next().unwrap_or(""));
                    });
                }
            });
        }
    }
}

/// Draws `poly` in the frame that fits `frame` into `rect` (two drawings at the same
/// scale).
pub(crate) fn draw_scaled(ui: &Ui, rect: Rect, poly: &[[f64; 2]], frame: &[[f64; 2]], s: Stroke) {
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for q in frame.iter().chain(poly) {
        x0 = x0.min(q[0]);
        x1 = x1.max(q[0]);
        y0 = y0.min(q[1]);
        y1 = y1.max(q[1]);
    }
    let k = (f64::from(rect.width()) / (x1 - x0).max(1e-9))
        .min(f64::from(rect.height()) / (y1 - y0).max(1e-9))
        * 0.9;
    let c = rect.center();
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let mut pts: Vec<Pos2> = poly
        .iter()
        .map(|q| {
            pos2(
                c.x + ((q[0] - mx) * k) as f32,
                c.y - ((q[1] - my) * k) as f32,
            )
        })
        .collect();
    if poly.len() > 2 {
        pts.push(pts[0]);
    }
    ui.painter().add(egui::Shape::line(pts, s));
}

/// Label with a help tooltip (text and drawing).
pub(crate) fn help_label(ui: &mut Ui, label: Msg, tip: Msg, schema: Option<Schema>) {
    ui.add_space(2.0);
    controls::muted(ui, format!("{}  (?)", label.text())).on_hover_ui(|ui| {
        ui.set_max_width(320.0);
        controls::label(ui, tip.text());
        if let Some(s) = schema {
            ui.add_space(4.0);
            draw_schema(ui, s);
        }
    });
}

/// A value field with its help label.
#[allow(clippy::too_many_arguments)]
fn field(
    ui: &mut Ui,
    cx: &FormCx<'_>,
    op: &str,
    key: &str,
    label: Msg,
    tip: Msg,
    schema: Option<Schema>,
    params: &mut Json,
    auto: Option<String>,
) -> bool {
    help_label(ui, label, tip, schema);
    expr_bare(ui, cx.doc, op, key, label, params, auto.as_deref())
}

/// Number of a field (number or text).
fn num(params: &Json, key: &str) -> Option<f64> {
    match params.get(key) {
        Some(Json::Number(n)) => n.as_f64(),
        Some(Json::String(s)) => poncelet_core::jewelry::parse_number(s),
        _ => None,
    }
}

/// `true` when the fields describe a coloured stone (any material but the diamond).
pub(crate) fn coloured(params: &Json) -> bool {
    let m = text_of(params, "material");
    !m.is_empty() && m != poncelet_core::jewelry::stones::DEFAULT_STONE
}

/// Applies the advanced fields (quality, shape, measures) to a stone definition, as the
/// operation will.
pub(crate) fn apply_advanced(spec: &mut GemSpec, params: &Json) {
    if let Some(q) = Quality::parse(&text_of(params, "quality")) {
        *spec = spec.with_quality(q);
    } else if coloured(params) {
        // Pierre de couleur : proportions du commerce d'office, comme le cœur (A-11).
        *spec = spec.with_quality(Quality::Commercial);
    }
}

/// Shape and measure fields of the stone (after the proportions).
pub(crate) fn apply_shape(spec: &mut GemSpec, params: &Json) {
    let sh = &mut spec.shape;
    for (key, dst) in [
        ("shoulders", &mut sh.shoulders),
        ("ends", &mut sh.ends),
        ("asymmetry", &mut sh.asymmetry),
        ("bulge", &mut sh.bulge_deg),
        ("keel_pct", &mut sh.keel_pct),
    ] {
        if let Some(v) = num(params, key) {
            *dst = Some(v);
        }
    }
    if let Some(n) = num(params, "pavilion_mains") {
        sh.pavilion_mains = Some(n.round().clamp(0.0, 64.0) as u32);
    }
    if let Some(n) = num(params, "pavilion_rows") {
        sh.pavilion_rows = Some(n.round().clamp(0.0, 64.0) as u32);
    }
    if let Some(p) = PavilionStyle::parse(&text_of(params, "pavilion")) {
        sh.pavilion = Some(p);
    }
    let m = shape::Measures {
        depth: num(params, "depth"),
        crown_height: num(params, "crown_height"),
        table: num(params, "table_width"),
        carats: None,
    };
    if !m.is_empty() {
        let _ = shape::apply_measures(spec.cut, spec.width, &mut spec.proportions, &m);
    }
}

/// Memory id of a stone dialog's photo window.
fn photo_id(op: &str) -> egui::Id {
    egui::Id::unique(("poncelet.gem.photo", op))
}

/// Opens the photo window of the next stone dialog drawn (tree menu « Comparer à ma
/// pierre… »).
pub(crate) static OPEN_ADVANCED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// « Avancé : ajuster à ma pierre » section of the stone dialogs.
pub(crate) fn advanced_fields(
    ui: &mut Ui,
    op: &str,
    params: &mut Json,
    cx: &mut FormCx<'_>,
    spec: Option<&GemSpec>,
) -> bool {
    let cut = Cut::parse(&text_of(params, "cut")).unwrap_or(Cut::Round);
    let fold_key = ("gem-advanced", op);
    if OPEN_ADVANCED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::unique(("gustave.fold", fold_key)), true);
        });
        photo_state(ui.ctx(), op)
            .lock()
            .map(|mut s| s.open = true)
            .ok();
    }
    let mut changed = false;
    let r = form_layout::fold(ui, fold_key, Msg::GroupAdvanced.text(), false, |ui| {
        let mut c = false;
        controls::muted(ui, Msg::AdvancedHint.text());
        if controls::Button::new(Msg::ButtonFitPhoto.text())
            .tooltip(Msg::TipFitPhoto.text())
            .show(ui)
            .clicked()
            && let Ok(mut s) = photo_state(ui.ctx(), op).lock()
        {
            s.open = true;
        }
        help_label(
            ui,
            Msg::FieldQuality,
            Msg::TipQuality,
            Some(Schema::Quality),
        );
        let q = [
            ("precision", Msg::QualityPrecision.text()),
            ("commercial", Msg::QualityCommercial.text()),
        ];
        c |= super::combo_bare(
            ui,
            "gem-quality",
            params,
            "quality",
            &q,
            if coloured(params) {
                "commercial"
            } else {
                "precision"
            },
            Msg::ComboChoose,
        );
        if coloured(params) && text_of(params, "quality").is_empty() {
            controls::muted(ui, Msg::QualityColouredDefault.text());
        }
        let d = shape::defaults(cut);
        let current = spec.map(GemSpec::shape);
        let auto = |x: f64, digits: usize| Some(Msg::AutoValue.fmt(&[&number(x, digits)]));
        if has_shoulders(cut) {
            group_title(ui, Msg::GroupShape.text());
            c |= field(
                ui,
                cx,
                op,
                "shoulders",
                Msg::FieldShoulders,
                Msg::TipShoulders,
                Some(Schema::Shoulders),
                params,
                auto(d.shoulders, 2),
            );
            if has_ends(cut) {
                c |= field(
                    ui,
                    cx,
                    op,
                    "ends",
                    Msg::FieldEnds,
                    Msg::TipEnds,
                    Some(Schema::Ends),
                    params,
                    auto(d.ends, 2),
                );
            }
            if has_lame_outline(cut) {
                let a = current.map_or(d.asymmetry, |s| s.asymmetry);
                c |= field(
                    ui,
                    cx,
                    op,
                    "asymmetry",
                    Msg::FieldAsymmetry,
                    Msg::TipAsymmetry,
                    Some(Schema::Asymmetry),
                    params,
                    auto(a, 2),
                );
            }
        }
        if planar_brilliant(cut) {
            group_title(ui, Msg::GroupPavilion.text());
            help_label(
                ui,
                Msg::FieldPavilionStyle,
                Msg::TipPavilionStyle,
                Some(Schema::PavilionStyle),
            );
            let opts = [
                ("brilliant", Msg::PavilionBrilliant.text()),
                ("step", Msg::PavilionStep.text()),
            ];
            c |= super::combo_bare(
                ui,
                "gem-pavilion",
                params,
                "pavilion",
                &opts,
                "brilliant",
                Msg::ComboChoose,
            );
            if text_of(params, "pavilion") == "step" {
                c |= field(
                    ui,
                    cx,
                    op,
                    "pavilion_rows",
                    Msg::FieldPavilionRows,
                    Msg::TipPavilionStyle,
                    None,
                    params,
                    auto(f64::from(d.pavilion_rows), 0),
                );
            }
            c |= field(
                ui,
                cx,
                op,
                "pavilion_mains",
                Msg::FieldPavilionMains,
                Msg::TipPavilionMains,
                Some(Schema::PavilionMains),
                params,
                auto(f64::from(d.pavilion_mains), 0),
            );
            let b = current.map_or(d.bulge_deg, |s| s.bulge_deg);
            c |= field(
                ui,
                cx,
                op,
                "bulge",
                Msg::FieldBulge,
                Msg::TipBulge,
                Some(Schema::Bulge),
                params,
                auto(b, 1),
            );
        }
        // Doc 23, A-10 : quille des ovales, poires, navettes du commerce.
        if spec.is_some_and(|s| shape::has_keel(s.cut)) {
            let k = current.map_or(0.0, |s| s.keel_pct);
            c |= field(
                ui,
                cx,
                op,
                "keel_pct",
                Msg::FieldKeel,
                Msg::TipKeel,
                None,
                params,
                auto(k, 0),
            );
        }
        group_title(ui, Msg::GroupMeasures.text());
        controls::muted(ui, Msg::MeasuresHint.text());
        let dims = spec.and_then(|s| s.build().ok()).map(|g| g.dims);
        c |= field(
            ui,
            cx,
            op,
            "depth",
            Msg::FieldMeasuredDepth,
            Msg::TipMeasuredDepth,
            Some(Schema::Depth),
            params,
            dims.map(|d| Msg::AutoValue.fmt(&[&number(d.depth_mm, 2)])),
        );
        if cut.family() != Family::Briolette {
            c |= field(
                ui,
                cx,
                op,
                "crown_height",
                Msg::FieldMeasuredCrown,
                Msg::TipMeasuredCrown,
                Some(Schema::Crown),
                params,
                dims.map(|d| Msg::AutoValue.fmt(&[&number(d.crown_height_mm, 2)])),
            );
        }
        if matches!(cut.family(), Family::Brilliant | Family::Step) {
            c |= field(
                ui,
                cx,
                op,
                "table_width",
                Msg::FieldMeasuredTable,
                Msg::TipMeasuredTable,
                Some(Schema::Table),
                params,
                dims.map(|d| Msg::AutoValue.fmt(&[&number(d.table_mm, 2)])),
            );
        }
        c |= field(
            ui,
            cx,
            op,
            "carats_measured",
            Msg::FieldMeasuredCarats,
            Msg::TipMeasuredCarats,
            Some(Schema::Weight),
            params,
            None,
        );
        c
    });
    changed |= r.unwrap_or(false);
    if let Some(spec) = spec {
        changed |= photo_window(ui, op, params, spec);
    }
    changed
}

/// The weight check line of the live estimate (`None` without a weighed weight).
pub(crate) fn weight_line(carats_model: f64, params: &Json) -> Option<String> {
    let measured = num(params, "carats_measured").filter(|c| *c > 0.0)?;
    let w = shape::weight_check(carats_model, measured);
    let conf = match w.confidence {
        Confidence::Good => Msg::ConfidenceGood,
        Confidence::Fair => Msg::ConfidenceFair,
        Confidence::Poor => Msg::ConfidencePoor,
    };
    Some(Msg::WeightCheckLine.fmt(&[
        &number(carats_model, 3),
        &number(measured, 3),
        &format!(
            "{}{}",
            if w.deviation_pct >= 0.0 { "+" } else { "" },
            number(w.deviation_pct, 1)
        ),
        &conf.text(),
    ]))
}

// ---------------------------------------------------------------------------------
// Fenêtre « Ajuster sur une photo ».

/// Loaded photo.
pub(crate) struct Photo {
    texture: egui::TextureHandle,
    /// Size (px) of the (reduced) photo; every coordinate is in these pixels.
    size: [usize; 2],
    luma: Vec<u8>,
}

/// State of the photo window of a dialog.
#[derive(Default)]
pub(crate) struct PhotoState {
    pub(crate) open: bool,
    path: String,
    pub(crate) photo: Option<Photo>,
    error: Option<String>,
    pub(crate) side: bool,
    pub(crate) px_per_mm: Option<f64>,
    two_clicks: bool,
    calib: Vec<[f64; 2]>,
    known_mm: String,
    pub(crate) points: Vec<[f64; 2]>,
    pub(crate) fit_top: Option<OutlineFit>,
    pub(crate) fit_side: Option<ProfileFit>,
}

/// Shared state of the photo window of `op` (in egui's memory).
pub(crate) fn photo_state(ctx: &egui::Context, op: &str) -> Arc<Mutex<PhotoState>> {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(photo_id(op), || Arc::new(Mutex::new(PhotoState::default())))
            .clone()
    })
}

/// Name typed instead of a file to load the demonstration photo (a synthetic oval on
/// the target, with 10 points already clicked).
pub(crate) const DEMO_PHOTO: &str = "demo";

/// Largest side of a loaded photo (px).
const MAX_PHOTO_PX: u32 = 2000;

/// Loads a photo file into the state (reduced to 2000 px).
pub(crate) fn load_photo(ctx: &egui::Context, st: &mut PhotoState, path: &str) {
    st.error = None;
    match image::open(path.trim()) {
        Ok(img) => {
            let img = if img.width().max(img.height()) > MAX_PHOTO_PX {
                img.resize(
                    MAX_PHOTO_PX,
                    MAX_PHOTO_PX,
                    image::imageops::FilterType::Triangle,
                )
            } else {
                img
            };
            set_photo(ctx, st, img.to_rgba8());
        }
        Err(e) => st.error = Some(Msg::PhotoLoadFailed.fmt(&[&e.to_string()])),
    }
}

/// Puts an image in the state and tries the automatic scale.
pub(crate) fn set_photo(ctx: &egui::Context, st: &mut PhotoState, rgba: image::RgbaImage) {
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    let luma: Vec<u8> = rgba
        .pixels()
        .map(|p| {
            ((u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000) as u8
        })
        .collect();
    let color = egui::ColorImage::from_rgba_unmultiplied([w, h], rgba.as_raw());
    let texture = ctx.load_texture("poncelet-gem-photo", color, egui::TextureOptions::LINEAR);
    st.photo = Some(Photo {
        texture,
        size: [w, h],
        luma,
    });
    st.points.clear();
    st.calib.clear();
    st.fit_top = None;
    st.fit_side = None;
    auto_scale(st);
}

fn auto_scale(st: &mut PhotoState) {
    if let Some(p) = &st.photo {
        st.px_per_mm =
            poncelet_core::jewelry::photo::find_target_square(p.size[0], p.size[1], &p.luma)
                .map(|f| f.px_per_mm);
    }
}

/// Replaces the clicked points by the edge found on the photo (doc 23, A-12): from the
/// single point clicked inside the stone, else from the stone found on the photo.
pub(crate) fn detect_points(st: &mut PhotoState) -> bool {
    let Some(p) = &st.photo else {
        return false;
    };
    let (w, h) = (p.size[0], p.size[1]);
    let seed = match st.points.as_slice() {
        [one] => Some(*one),
        _ => poncelet_core::jewelry::photo::find_stone_seed(w, h, &p.luma),
    };
    let Some(seed) = seed else {
        return false;
    };
    match poncelet_core::jewelry::photo::detect_edge(w, h, &p.luma, seed, 36) {
        Some(e) => {
            st.points = e.points_px;
            st.error = None;
            true
        }
        None => false,
    }
}

/// Runs the fit of the clicked points.
pub(crate) fn run_fit(st: &mut PhotoState, spec: &GemSpec) {
    let Some(k) = st.px_per_mm else {
        return;
    };
    let mm: Vec<[f64; 2]> = st.points.iter().map(|p| [p[0] / k, -p[1] / k]).collect();
    if st.side {
        st.fit_side = fit_profile(spec, &mm, false);
    } else {
        st.fit_top = fit_outline(spec, &mm);
    }
}

/// Writes the fit into the dialog fields.
pub(crate) fn apply_fit(st: &PhotoState, params: &mut Json) -> bool {
    let r2 = |x: f64| (x * 100.0).round() / 100.0;
    if st.side {
        let Some(f) = &st.fit_side else { return false };
        for (k, v) in [
            ("crown_angle", f.crown_angle),
            ("pavilion_angle", f.pavilion_angle),
            ("crown_height_pct", f.crown_height_pct),
            ("pavilion_depth_pct", f.pavilion_depth_pct),
            ("girdle_pct", Some(f.girdle_pct)),
        ] {
            if let Some(v) = v {
                set(params, k, json!((v * 10.0).round() / 10.0));
            }
        }
        // Les mesures tapées l'emporteraient sur les angles ajustés.
        remove(params, "depth");
        remove(params, "crown_height");
        return true;
    }
    let Some(f) = &st.fit_top else { return false };
    set(params, "length", json!(format!("{} mm", r2(f.length))));
    set(params, "width", json!(format!("{} mm", r2(f.width))));
    for (k, v) in [
        ("shoulders", f.shoulders),
        ("ends", f.ends),
        ("asymmetry", f.asymmetry),
    ] {
        if let Some(v) = v {
            set(params, k, json!(r2(v)));
        }
    }
    remove(params, "carats");
    true
}

fn deviation_color(ui: &Ui, d: f64) -> Color32 {
    let p = gustave_widgets::style::theme(ui.ctx()).palette;
    Color32::from(if d.abs() < 0.05 {
        p.success
    } else if d.abs() < 0.15 {
        p.warning
    } else {
        p.danger
    })
}

/// The photo window (drawn while it is open). Returns `true` when the fields changed.
fn photo_window(ui: &mut Ui, op: &str, params: &mut Json, spec: &GemSpec) -> bool {
    let state = photo_state(ui.ctx(), op);
    let Ok(mut st) = state.lock() else {
        return false;
    };
    if !st.open {
        return false;
    }
    let mut changed = false;
    let mut open = true;
    let ctx = ui.ctx().clone();
    egui::Window::new(Msg::PhotoTitle.text())
        .id(photo_id(op).with("window"))
        .open(&mut open)
        .default_size(vec2(820.0, 640.0))
        .min_size(vec2(760.0, 720.0))
        .resizable(true)
        .show(&ctx, |ui| {
            changed |= photo_body(ui, &mut st, params, spec);
        });
    if !open {
        st.open = false;
    }
    changed
}

fn photo_body(ui: &mut Ui, st: &mut PhotoState, params: &mut Json, spec: &GemSpec) -> bool {
    let mut changed = false;
    controls::muted(ui, Msg::PhotoFile.text());
    controls::muted(ui, Msg::PhotoDemoHint.text());
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 100.0).max(160.0);
        controls::text_input(ui, &mut st.path, "~/photo-pierre.jpg", w);
        if controls::Button::new(Msg::PhotoLoad.text())
            .show(ui)
            .clicked()
        {
            let path = st.path.clone();
            if path.trim() == DEMO_PHOTO {
                // Photo de démonstration : essayer l'outil sans pierre (et captures).
                let (img, pts) = synthetic_photo();
                set_photo(ui.ctx(), st, img);
                st.points = pts;
            } else {
                load_photo(ui.ctx(), st, &path);
            }
        }
    });
    if let Some(e) = &st.error {
        let p = gustave_widgets::style::theme(ui.ctx()).palette;
        controls::colored(ui, e.clone(), p.danger);
    }
    ui.horizontal(|ui| {
        if controls::choice_item(ui, !st.side, Msg::PhotoViewTop.text()) && st.side {
            st.side = false;
            st.points.clear();
        }
        if controls::choice_item(ui, st.side, Msg::PhotoViewSide.text()) && !st.side {
            st.side = true;
            st.points.clear();
        }
    });
    group_title(ui, Msg::PhotoStepScale.text());
    ui.horizontal(|ui| {
        if controls::Button::new(Msg::PhotoAutoScale.text())
            .show(ui)
            .clicked()
        {
            auto_scale(st);
            if st.px_per_mm.is_none() {
                st.error = Some(Msg::PhotoNoTarget.text().to_string());
            }
        }
        if controls::Button::new(Msg::PhotoTwoClicks.text())
            .ghost()
            .show(ui)
            .clicked()
        {
            st.two_clicks = true;
            st.calib.clear();
        }
        if st.two_clicks {
            controls::muted(ui, Msg::PhotoKnownMm.text());
            controls::text_input(ui, &mut st.known_mm, "10", 60.0);
        }
    });
    match st.px_per_mm {
        Some(k) => {
            controls::label(ui, Msg::PhotoScaleIs.fmt(&[&number(k, 2)]));
        }
        None => {
            controls::muted(ui, Msg::PhotoNeedScale.text());
        }
    }
    controls::muted(
        ui,
        if st.side {
            Msg::PhotoStepPointsSide.text()
        } else {
            Msg::PhotoStepPoints.text()
        },
    );
    if !st.side {
        controls::muted(ui, Msg::PhotoDetectHint.text());
    }
    ui.horizontal(|ui| {
        // Doc 23, A-12 : le bord trouvé tout seul (un clic dans la pierre pour aider).
        if !st.side
            && controls::Button::new(Msg::PhotoDetect.text())
                .show(ui)
                .clicked()
        {
            if detect_points(st) {
                run_fit(st, spec);
            } else {
                st.error = Some(Msg::PhotoDetectFailed.text().to_string());
            }
        }
        if controls::Button::new(Msg::PhotoFit.text())
            .primary()
            .show(ui)
            .clicked()
        {
            run_fit(st, spec);
        }
        if controls::Button::new(Msg::PhotoClear.text())
            .ghost()
            .show(ui)
            .clicked()
        {
            st.points.clear();
            st.fit_top = None;
            st.fit_side = None;
        }
        let can_apply = if st.side {
            st.fit_side.is_some()
        } else {
            st.fit_top.is_some()
        };
        if can_apply
            && controls::Button::new(Msg::PhotoApply.text())
                .show(ui)
                .clicked()
        {
            changed |= apply_fit(st, params);
        }
    });
    let f = |x: f64| number(x, 3);
    if !st.side
        && let Some(fit) = &st.fit_top
    {
        controls::label(ui, Msg::PhotoResult.fmt(&[&f(fit.max_mm), &f(fit.mean_mm)]));
        controls::muted(
            ui,
            Msg::PhotoFitted.fmt(&[
                &number(fit.length, 2),
                &number(fit.width, 2),
                &fit.shoulders.map_or("—".into(), |v| number(v, 2)),
                &fit.asymmetry.map_or("—".into(), |v| number(v, 2)),
            ]),
        );
        // Doc 23, E-23 : l'incertitude de l'ajustement, et assez de points.
        if let Some(u) = &fit.uncertainty {
            controls::muted(
                ui,
                Msg::PhotoUncertainty.fmt(&[
                    &number(u.length_mm, 2),
                    &number(u.width_mm, 2),
                    &u.shoulders.map_or("—".into(), |v| number(v, 2)),
                ]),
            );
        }
        if fit.few_points {
            let warning = gustave_widgets::style::theme(ui.ctx()).palette.warning;
            controls::colored(ui, Msg::PhotoFewPoints.text(), warning);
        }
    }
    if st.side
        && let Some(fit) = &st.fit_side
    {
        controls::label(ui, Msg::PhotoResult.fmt(&[&f(fit.max_mm), &f(fit.mean_mm)]));
        controls::muted(
            ui,
            Msg::PhotoFittedSide.fmt(&[&number(fit.depth_mm, 2), &number(fit.crown_height_mm, 2)]),
        );
    }
    controls::muted(ui, Msg::PhotoLegend.text());
    photo_canvas(ui, st);
    changed
}

/// The photo with the clicks, the fitted outline and the coloured points.
fn photo_canvas(ui: &mut Ui, st: &mut PhotoState) {
    let Some(photo) = &st.photo else {
        return;
    };
    let [w, h] = photo.size;
    let avail = ui.available_size();
    let scale = (avail.x / w as f32)
        .min((avail.y.max(240.0)) / h as f32)
        .min(1.0);
    let size = Vec2::new(w as f32 * scale, h as f32 * scale);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(rect);
    painter.image(
        photo.texture.id(),
        rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    let to_screen = |p: [f64; 2]| {
        pos2(
            rect.min.x + p[0] as f32 * scale,
            rect.min.y + p[1] as f32 * scale,
        )
    };
    let to_px = |q: Pos2| {
        [
            f64::from((q.x - rect.min.x) / scale),
            f64::from((q.y - rect.min.y) / scale),
        ]
    };
    if resp.clicked()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let px = to_px(pos);
        if st.two_clicks {
            st.calib.push(px);
            if st.calib.len() == 2 {
                let d = ((st.calib[1][0] - st.calib[0][0]).powi(2)
                    + (st.calib[1][1] - st.calib[0][1]).powi(2))
                .sqrt();
                let mm = poncelet_core::jewelry::parse_number(&st.known_mm).unwrap_or(10.0);
                if mm > 0.0 && d > 1.0 {
                    st.px_per_mm = Some(d / mm);
                }
                st.two_clicks = false;
            }
        } else {
            st.points.push(px);
        }
    }
    if resp.secondary_clicked() {
        st.points.pop();
    }
    let accent = Color32::from(gustave_widgets::style::theme(ui.ctx()).palette.accent);
    for c in &st.calib {
        painter.circle_stroke(to_screen(*c), 5.0, Stroke::new(2.0, accent));
    }
    // Contour ajusté.
    if let Some(k) = st.px_per_mm {
        let outline: Option<&Vec<[f64; 2]>> = if st.side {
            st.fit_side.as_ref().map(|f| &f.outline)
        } else {
            st.fit_top.as_ref().map(|f| &f.outline)
        };
        if let Some(o) = outline {
            let mut pts: Vec<Pos2> = o.iter().map(|q| to_screen([q[0] * k, -q[1] * k])).collect();
            if let Some(&first) = pts.first() {
                pts.push(first);
            }
            painter.add(egui::Shape::line(
                pts,
                Stroke::new(1.5, Color32::from_rgb(40, 120, 255)),
            ));
        }
    }
    let residuals: Vec<f64> = if st.side {
        st.fit_side
            .as_ref()
            .map(|f| f.residuals.clone())
            .unwrap_or_default()
    } else {
        st.fit_top
            .as_ref()
            .map(|f| f.residuals.clone())
            .unwrap_or_default()
    };
    for (i, p) in st.points.iter().enumerate() {
        let c = match residuals.get(i) {
            Some(d) => deviation_color(ui, *d),
            None => Color32::from_rgb(255, 0, 200),
        };
        painter.circle_filled(to_screen(*p), 4.0, c);
        painter.circle_stroke(to_screen(*p), 4.0, Stroke::new(1.0, Color32::BLACK));
    }
}

// ---------------------------------------------------------------------------------
// Dialogues des opérations de comparaison.

fn default_path(params: &mut Json, name: &str) -> bool {
    if !text_of(params, "path").is_empty() {
        return false;
    }
    let dir = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    set(params, "path", json!(dir.join(name).display().to_string()));
    true
}

fn gem_choice(ui: &mut Ui, params: &mut Json, cx: &FormCx<'_>) -> Option<String> {
    let gems: Vec<String> = cx
        .doc
        .objects()
        .filter(|o| o.kind == poncelet_core::jewelry::GEM_KIND)
        .map(|o| o.name.clone())
        .collect();
    if gems.is_empty() {
        controls::muted(ui, Msg::NoGemYet.text());
        return None;
    }
    let opts: Vec<(&str, &str)> = gems.iter().map(|g| (g.as_str(), g.as_str())).collect();
    let last = gems.last().cloned().unwrap_or_default();
    combo(
        ui,
        "gem-print-gem",
        Msg::FieldGemRef,
        params,
        "gem",
        &opts,
        &last,
    );
    Some(text_of(params, "gem"))
}

/// « Comparer 1:1 » (`design.gem.print`).
pub(crate) fn print_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let mut changed = false;
    group_title(ui, Msg::GroupCompare.text());
    let Some(gem) = gem_choice(ui, params, cx) else {
        return false;
    };
    changed |= default_path(params, &format!("{gem}-1-1.pdf"));
    changed |= path_field(
        ui,
        params,
        Msg::FieldPrintFile,
        "pierre-1-1.pdf",
        None,
        &["pdf", "svg"],
        false,
    );
    controls::muted(ui, Msg::PrintSheetHint.text());
    sheet_preview(ui, "print", sheet_of(params, cx));
    changed
}

/// Paints a sheet (mm, y down) into `rect`.
pub(crate) fn paint_sheet(ui: &Ui, rect: Rect, sheet: &poncelet_core::jewelry::compare::Sheet) {
    use poncelet_core::jewelry::compare::{Item, Pen};
    let k = (rect.width() / sheet.size.0 as f32).min(rect.height() / sheet.size.1 as f32);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::WHITE);
    let at = |q: [f64; 2]| pos2(rect.min.x + q[0] as f32 * k, rect.min.y + q[1] as f32 * k);
    for item in &sheet.items {
        match item {
            Item::Line { pts, closed, pen } => {
                let (w, g) = match pen {
                    Pen::Thick => (0.25, 0),
                    Pen::Thin => (0.1, 0),
                    Pen::Hidden => (0.08, 115),
                    Pen::Grid => (0.08, 209),
                    Pen::Grid5 => (0.12, 166),
                };
                let mut v: Vec<Pos2> = pts.iter().map(|q| at(*q)).collect();
                if *closed && let Some(&f) = v.first() {
                    v.push(f);
                }
                painter.add(egui::Shape::line(
                    v,
                    Stroke::new((w * k).max(0.6), Color32::from_gray(g)),
                ));
            }
            Item::Fill(pts) => {
                painter.add(egui::Shape::convex_polygon(
                    pts.iter().map(|q| at(*q)).collect(),
                    Color32::BLACK,
                    Stroke::NONE,
                ));
            }
            Item::Text { at: a, size, text } => {
                painter.text(
                    at([a[0], a[1] - size]),
                    egui::Align2::LEFT_TOP,
                    text,
                    egui::FontId::proportional((*size as f32 * k * 1.25).max(5.0)),
                    Color32::BLACK,
                );
            }
        }
    }
}

/// The sheet of the stone named in the fields (`None` when it cannot be built).
fn sheet_of(params: &Json, cx: &FormCx<'_>) -> Option<poncelet_core::jewelry::compare::Sheet> {
    let o = cx.doc.by_name(&text_of(params, "gem"))?;
    let spec: GemSpec = match cx.doc.outputs(o.id)?.get("spec")? {
        gustave_document::Value::Json(j) => serde_json::from_value(j.clone()).ok()?,
        _ => return None,
    };
    let g = spec.build().ok()?;
    let fr = gustave_widgets::i18n::lang() != gustave_widgets::i18n::Lang::En;
    let info = spec.cut.info();
    let title = format!(
        "{} {} × {} mm",
        if fr { info.name_fr } else { info.name_en },
        number(spec.length, 2),
        number(spec.width, 2)
    );
    let lines = vec![format!(
        "{} {} mm",
        Msg::FieldMeasuredDepth.text(),
        number(g.dims.depth_mm, 2)
    )];
    Some(poncelet_core::jewelry::compare::stone_sheet(
        &g, &title, &lines, None, fr,
    ))
}

/// « Aperçu » toggle and window of a sheet.
fn sheet_preview(ui: &mut Ui, key: &str, sheet: Option<poncelet_core::jewelry::compare::Sheet>) {
    let id = egui::Id::unique(("poncelet.gem.sheet", key.to_string()));
    let mut open = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if controls::Button::new(Msg::SheetPreview.text())
        .ghost()
        .show(ui)
        .clicked()
    {
        open = !open;
    }
    if let (true, Some(sheet)) = (open, sheet) {
        let ctx = ui.ctx().clone();
        egui::Window::new(Msg::SheetPreview.text())
            .id(id.with("window"))
            .open(&mut open)
            .default_size(vec2(560.0, 800.0))
            .show(&ctx, |ui| {
                let w = ui.available_width().max(300.0);
                let h = w * 297.0 / 210.0;
                let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                paint_sheet(ui, rect, &sheet);
            });
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, open));
}

/// « Mire photo » (`design.gem.target`).
pub(crate) fn target_form(ui: &mut Ui, params: &mut Json, _cx: &mut FormCx<'_>) -> bool {
    let mut changed = default_path(params, "mire-photo-gustave.pdf");
    changed |= path_field(
        ui,
        params,
        Msg::FieldPrintFile,
        "mire.pdf",
        None,
        &["pdf", "svg"],
        false,
    );
    controls::muted(ui, Msg::PrintSheetHint.text());
    let fr = gustave_widgets::i18n::lang() != gustave_widgets::i18n::Lang::En;
    sheet_preview(
        ui,
        "target",
        Some(poncelet_core::jewelry::compare::photo_target(fr)),
    );
    changed
}

/// « Gabarits 3D » (`design.gem.print3d`).
pub(crate) fn print3d_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let mut changed = false;
    group_title(ui, Msg::GroupCompare.text());
    let Some(gem) = gem_choice(ui, params, cx) else {
        return false;
    };
    let kinds = [
        ("gauge", Msg::Print3dGauge.text()),
        ("stone", Msg::Print3dStone.text()),
        ("profile", Msg::Print3dProfile.text()),
    ];
    let before = text_of(params, "kind");
    changed |= combo(
        ui,
        "gem-print3d-kind",
        Msg::FieldPrint3dKind,
        params,
        "kind",
        &kinds,
        "gauge",
    );
    let kind = text_of(params, "kind");
    if kind != before && !before.is_empty() {
        remove(params, "path");
    }
    changed |= default_path(params, &format!("{gem}-{kind}.stl"));
    changed |= path_field(
        ui,
        params,
        Msg::FieldPrintFile,
        "gabarit.stl",
        None,
        &["stl"],
        false,
    );
    let auto = |x: f64| Some(Msg::AutoValue.fmt(&[&number(x, 2)]));
    if kind == "stone" {
        super::field_label(ui, Msg::FieldPrintScale.text());
        changed |= expr_bare(
            ui,
            cx.doc,
            "design.gem.print3d",
            "scale",
            Msg::FieldPrintScale,
            params,
            auto(1.0).as_deref(),
        );
    } else {
        super::field_label(ui, Msg::FieldPrintClearance.text());
        changed |= expr_bare(
            ui,
            cx.doc,
            "design.gem.print3d",
            "clearance",
            Msg::FieldPrintClearance,
            params,
            auto(0.1).as_deref(),
        );
    }
    controls::muted(ui, Msg::Print3dHint.text());
    changed
}

/// A synthetic photo for tests and captures: paper, mm grid, the 20 mm black square at
/// 18 px/mm and a dark oval stone 7.4 × 5.2 mm (shoulders 2.5), with 10 points clicked
/// on its edge (px).
pub(crate) fn synthetic_photo() -> (image::RgbaImage, Vec<[f64; 2]>) {
    let (w, h) = (1000u32, 600u32);
    let k = 18.0;
    let mut img = image::RgbaImage::from_pixel(w, h, image::Rgba([238, 236, 230, 255]));
    let mut stone = GemSpec::new(Cut::Oval, 7.4, Some(5.2));
    stone.shape.shoulders = Some(2.5);
    stone.shape.ends = Some(2.5);
    let outline = outline_polygon(&stone);
    let (cx, cy) = (700.0, 300.0);
    let inside = |x: f64, y: f64| {
        poncelet_core::jewelry::fit::signed_distance(&outline, [(x - cx) / k, -(y - cy) / k]) < 0.0
    };
    for y in 0..h {
        for x in 0..w {
            let (xf, yf) = (f64::from(x), f64::from(y));
            let mut c = [238u8, 236, 230];
            if x % 10 == 0 || y % 10 == 0 {
                c = if x % 50 == 0 || y % 50 == 0 {
                    [170, 170, 175]
                } else {
                    [205, 205, 208]
                };
            }
            if (60.0..420.0).contains(&xf) && (120.0..480.0).contains(&yf) {
                c = [15, 15, 15];
            }
            if inside(xf, yf) {
                // Pierre bleu sombre, avec un reflet sur la table.
                let r = ((xf - cx).powi(2) + (yf - cy).powi(2)).sqrt();
                c = if r < 12.0 {
                    [120, 150, 220]
                } else {
                    [30, 45, 110]
                };
            }
            img.put_pixel(x, y, image::Rgba([c[0], c[1], c[2], 255]));
        }
    }
    let n = outline.len();
    // Clics d'une main réelle : à ±0,03 mm du bord.
    let pts = (0..10)
        .map(|i| {
            let q = outline[(i * n / 10 + 5) % n];
            let l = (q[0] * q[0] + q[1] * q[1]).sqrt().max(1e-9);
            let e = 0.03 * (((i * 7) % 5) as f64 - 2.0) / 2.0;
            [
                cx + (q[0] + e * q[0] / l) * k,
                cy - (q[1] + e * q[1] / l) * k,
            ]
        })
        .collect();
    (img, pts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advanced_fields_reach_the_spec() {
        let mut spec = GemSpec::new(Cut::Oval, 7.0, Some(5.0));
        let p = json!({"quality": "commercial", "shoulders": "2,5", "pavilion": "step", "depth": "3,8 mm"});
        apply_advanced(&mut spec, &p);
        apply_shape(&mut spec, &p);
        assert_eq!(spec.quality, Quality::Commercial);
        assert_eq!(spec.shape.shoulders, Some(2.5));
        let g = spec.build().expect("gem");
        assert!((g.dims.depth_mm - 3.8).abs() < 1e-6, "{}", g.dims.depth_mm);
        assert!(weight_line(1.0, &json!({"carats_measured": 1.02})).is_some());
        assert!(weight_line(1.0, &json!({})).is_none());
    }

    #[test]
    fn a_synthetic_photo_is_calibrated_and_fitted() {
        let ctx = egui::Context::default();
        let mut st = PhotoState::default();
        let (img, pts) = synthetic_photo();
        set_photo(&ctx, &mut st, img);
        let k = st.px_per_mm.expect("target found");
        assert!((k - 18.0).abs() < 0.15, "{k}");
        st.points = pts;
        run_fit(&mut st, &GemSpec::new(Cut::Oval, 7.0, Some(5.0)));
        let fit = st.fit_top.as_ref().expect("fit");
        assert!(
            (fit.length - 7.4).abs() < 0.1 && (fit.width - 5.2).abs() < 0.1,
            "{fit:?}"
        );
        let mut params = json!({"cut": "oval"});
        assert!(apply_fit(&st, &mut params));
        let l = poncelet_core::jewelry::parse_number(&text_of(&params, "length")).expect("l");
        assert!((l - 7.4).abs() < 0.1, "{params}");
        // Doc 23, A-12 : le bord trouvé tout seul, sans clic, à 0,1 mm près.
        st.points.clear();
        assert!(detect_points(&mut st));
        assert!(st.points.len() >= 24, "{}", st.points.len());
        run_fit(&mut st, &GemSpec::new(Cut::Oval, 7.0, Some(5.0)));
        let fit = st.fit_top.as_ref().expect("fit");
        assert!(
            (fit.length - 7.4).abs() < 0.1 && (fit.width - 5.2).abs() < 0.1 && fit.max_mm < 0.15,
            "{fit:?}"
        );
    }
}
