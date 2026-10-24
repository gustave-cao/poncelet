//! « Mesurer » (revue doc 19, R-901): non-modal measuring tool of the 3D view.
//!
//! Conception (français) : l'outil ne change pas le document. Tant qu'il est actif, les
//! clics de la vue choisissent un puis deux éléments (un troisième clic recommence) ; la
//! mesure (`poncelet_core::measure::measure_shapes`, la même que l'opération en lecture
//! `design.measure`) porte sur les formes déjà calculées des corps affichés. Le résultat
//! s'affiche dans un petit panneau de la vue et, pour deux éléments, comme une cote
//! temporaire entre les deux points les plus proches. Mémoïsé par (éléments, clés de
//! forme) : aucun calcul tant que rien ne change.

use crate::model::BodyView;
use crate::workbench::{Picked, PickedKind};
use egui::{Align2, FontId, Rect, pos2, vec2};
use gustave_design_tokens::typography;
use gustave_viewport::{SceneLine, Vec3, ViewFrame};
use gustave_widgets::controls::Button;
use gustave_widgets::{Msg, numfmt};
use poncelet_core::measure::{ElementArg, ElementMeasure, MeasureParams, MeasureResult};
use std::sync::Arc;

/// Memo key: the measured elements and the shape keys of the bodies.
type MemoKey = (Vec<(String, String)>, Vec<u64>);

/// State of the measuring tool.
#[derive(Default)]
pub struct MeasureTool {
    /// The tool is active.
    pub on: bool,
    memo: Option<(MemoKey, Result<MeasureResult, String>)>,
}

/// Elements of the picks that can be measured (faces, edges, vertices, bodies), at most
/// the last two.
fn measurable(picks: &[Picked]) -> Vec<&Picked> {
    let v: Vec<&Picked> = picks
        .iter()
        .filter(|p| {
            matches!(
                p.kind,
                PickedKind::Face | PickedKind::Edge | PickedKind::Vertex | PickedKind::Body
            )
        })
        .collect();
    let n = v.len();
    v[n.saturating_sub(2)..].to_vec()
}

fn arg(p: &Picked) -> ElementArg {
    ElementArg::Name(match p.kind {
        PickedKind::Body => p.body.clone(),
        _ => p.name.clone(),
    })
}

impl MeasureTool {
    /// Last measure computed (tests, scripted sessions).
    pub fn last(&self) -> Option<&Result<MeasureResult, String>> {
        self.memo.as_ref().map(|(_, r)| r)
    }

    /// Turns the tool on or off.
    pub fn toggle(&mut self) {
        self.on = !self.on;
        self.memo = None;
    }

    /// Picks after a click while the tool is active: the first two elements are kept, a
    /// third click starts a new measure; clicking a picked element removes it.
    pub fn click(picks: &mut Vec<Picked>, p: Picked) {
        if let Some(i) = picks.iter().position(|q| *q == p) {
            picks.remove(i);
        } else if picks.len() >= 2 {
            *picks = vec![p];
        } else {
            picks.push(p);
        }
    }

    /// Measure of the picks (`None`: nothing to measure).
    pub fn result(
        &mut self,
        picks: &[Picked],
        bodies: &[BodyView],
    ) -> Option<&Result<MeasureResult, String>> {
        let els = measurable(picks);
        if els.is_empty() {
            self.memo = None;
            return None;
        }
        let key: MemoKey = (
            els.iter()
                .map(|p| (p.body.clone(), p.name.clone()))
                .collect(),
            bodies.iter().map(|b| b.key).collect(),
        );
        if self.memo.as_ref().is_none_or(|(k, _)| *k != key) {
            let shapes: Vec<(String, Arc<poncelet_core::BuiltShape>)> = bodies
                .iter()
                .filter_map(|b| {
                    poncelet_core::ShapeCache::global()
                        .get(b.tip, b.key)
                        .map(|s| (b.name.clone(), s))
                })
                .collect();
            let params = MeasureParams {
                a: arg(els[0]),
                b: els.get(1).map(|p| arg(p)),
                body_a: Some(els[0].body.clone()),
                body_b: els.get(1).map(|p| p.body.clone()),
            };
            let r = poncelet_core::measure::measure_shapes(&shapes, &params)
                .map_err(|f| gustave_widgets::messages::fault_text(&f.code, &f.params, &f.message));
            self.memo = Some((key, r));
        }
        self.memo.as_ref().map(|(_, r)| r)
    }

    /// Temporary dimension of a two-element measure: the segment between the closest
    /// points and small ticks at its ends (drawn over the solids).
    pub fn lines(r: &MeasureResult, color: [u8; 4]) -> Vec<SceneLine> {
        let Some([a, b]) = r.points else {
            return Vec::new();
        };
        let (a, b) = (Vec3::new(a[0], a[1], a[2]), Vec3::new(b[0], b[1], b[2]));
        vec![SceneLine {
            points: vec![a, b],
            color,
            on_top: true,
        }]
    }

    /// Draws the result: value at the middle of the temporary dimension and the panel.
    /// Returns `true` when the panel's close button was clicked.
    pub fn paint(
        ui: &mut egui::Ui,
        rect: Rect,
        frame: &ViewFrame,
        result: Option<&Result<MeasureResult, String>>,
    ) -> bool {
        let theme = gustave_widgets::style::theme(ui.ctx());
        let p = theme.palette;
        let painter = ui.painter_at(rect);
        let mut lines: Vec<String> = Vec::new();
        let mut error = false;
        match result {
            None => lines.push(Msg::MeasureHint.text().to_string()),
            Some(Err(e)) => {
                error = true;
                lines.push(e.clone());
            }
            Some(Ok(r)) => {
                lines.extend(element_lines(&r.a));
                if let Some(b) = &r.b {
                    lines.extend(element_lines(b));
                    lines.extend(pair_lines(r));
                }
                // Valeur au milieu de la cote temporaire, et ses extrémités.
                if let (Some([a, b]), Some(d)) = (r.points, r.distance_mm) {
                    let va = Vec3::new(a[0], a[1], a[2]);
                    let vb = Vec3::new(b[0], b[1], b[2]);
                    let to_screen = |v: Vec3| {
                        frame
                            .project(v)
                            .map(|s| pos2(rect.left() + s.x as f32, rect.top() + s.y as f32))
                    };
                    for v in [va, vb] {
                        if let Some(s) = to_screen(v) {
                            painter.circle_filled(s, 3.5, p.accent.to_egui());
                        }
                    }
                    if let Some(m) = to_screen(va.lerp(vb, 0.5)) {
                        let galley = painter.layout_no_wrap(
                            numfmt::length(d, 3),
                            FontId::proportional(typography::SMALL),
                            p.text.to_egui(),
                        );
                        let at = m + vec2(8.0, -8.0 - galley.size().y);
                        let bg = Rect::from_min_size(at, galley.size()).expand(4.0);
                        painter.rect_filled(bg, 4.0, p.bg_elevated.to_egui());
                        painter.rect_stroke(
                            bg,
                            4.0,
                            egui::Stroke::new(1.0, p.accent.to_egui()),
                            egui::StrokeKind::Inside,
                        );
                        painter.galley(at, galley, p.text.to_egui());
                    }
                }
            }
        }
        // Panneau : en haut à droite, sous le cube de vue.
        let width = 280.0;
        let mut y = rect.top() + 150.0;
        let x = rect.right() - width - 12.0;
        let font = FontId::proportional(typography::SMALL);
        let title = painter.layout_no_wrap(
            Msg::MeasureTitle.text().to_string(),
            FontId::proportional(typography::BODY),
            p.text.to_egui(),
        );
        let galleys: Vec<_> = lines
            .iter()
            .map(|l| {
                painter.layout(
                    l.clone(),
                    font.clone(),
                    if error {
                        p.danger.to_egui()
                    } else {
                        p.text.to_egui()
                    },
                    width - 16.0,
                )
            })
            .collect();
        let height = 30.0 + galleys.iter().map(|g| g.size().y + 3.0).sum::<f32>() + 8.0;
        let panel = Rect::from_min_size(pos2(x, y), vec2(width, height));
        painter.rect_filled(panel, 6.0, p.bg_elevated.to_egui().gamma_multiply(0.96));
        painter.rect_stroke(
            panel,
            6.0,
            egui::Stroke::new(1.0, p.border.to_egui()),
            egui::StrokeKind::Inside,
        );
        painter.galley(pos2(x + 8.0, y + 6.0), title, p.text.to_egui());
        y += 30.0;
        for g in galleys {
            let h = g.size().y;
            painter.galley(pos2(x + 8.0, y), g, p.text.to_egui());
            y += h + 3.0;
        }
        let close = Rect::from_min_size(
            pos2(panel.right() - 28.0, panel.top() + 4.0),
            vec2(24.0, 22.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(close));
        let clicked = Button::new("×")
            .ghost()
            .height(22.0)
            .show(&mut child)
            .on_hover_text(Msg::MeasureClose.text())
            .clicked();
        let _ = Align2::LEFT_TOP;
        clicked
    }
}

fn kind_label(e: &ElementMeasure) -> &'static str {
    match (e.kind.as_str(), e.shape.as_str()) {
        ("edge", "line") => Msg::MeasureEdgeLine.text(),
        ("edge", "circle") => Msg::MeasureEdgeCircle.text(),
        ("edge", "arc") => Msg::MeasureEdgeArc.text(),
        ("edge", _) => Msg::MeasureEdge.text(),
        ("face", "plane") => Msg::MeasureFacePlane.text(),
        ("face", "cylinder") => Msg::MeasureFaceCylinder.text(),
        ("face", "cone") => Msg::MeasureFaceCone.text(),
        ("face", _) => Msg::MeasureFace.text(),
        ("body", _) => Msg::MeasureBody.text(),
        ("vertex", _) => Msg::MeasureVertex.text(),
        _ => Msg::MeasurePoint.text(),
    }
}

fn area(v: f64) -> String {
    format!("{} mm²", numfmt::number(v, 2))
}

/// Lines of the panel describing one element.
pub fn element_lines(e: &ElementMeasure) -> Vec<String> {
    let mut out = Vec::new();
    let label = if e.kind == "body" {
        format!("{} {}", kind_label(e), e.name)
    } else if e.body.is_empty() {
        kind_label(e).to_string()
    } else {
        format!("{} ({})", kind_label(e), e.body)
    };
    out.push(label);
    if let Some(pos) = e.position {
        out.push(Msg::MeasurePosition.fmt(&[&numfmt::point(&pos, 3)]));
    }
    if let (Some(r), Some(d)) = (e.radius_mm, e.diameter_mm) {
        out.push(Msg::MeasureRadius.fmt(&[&numfmt::length(r, 3), &numfmt::length(d, 3)]));
    }
    if let Some(l) = e.length_mm {
        out.push(Msg::MeasureLength.fmt(&[&numfmt::length(l, 3)]));
    }
    if let Some(a) = e.area_mm2 {
        out.push(Msg::MeasureArea.fmt(&[&area(a)]));
    }
    if let Some(v) = e.volume_mm3 {
        out.push(Msg::MeasureVolume.fmt(&[&format!("{} mm³", numfmt::number(v, 1))]));
    }
    out
}

/// Lines of the panel for the relation between two elements.
pub fn pair_lines(r: &MeasureResult) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(d) = r.distance_mm {
        out.push(Msg::MeasureDistance.fmt(&[&numfmt::length(d, 3)]));
    }
    if let Some([dx, dy, dz]) = r.delta {
        out.push(Msg::MeasureDelta.fmt(&[
            &numfmt::number(dx, 3),
            &numfmt::number(dy, 3),
            &numfmt::number(dz, 3),
        ]));
    }
    if let Some(a) = r.angle_deg {
        out.push(Msg::MeasureAngle.fmt(&[&format!("{} °", numfmt::number(a, 2))]));
    }
    if let Some(c) = r.center_distance_mm {
        out.push(Msg::MeasureCenters.fmt(&[&numfmt::length(c, 3)]));
    }
    out
}
