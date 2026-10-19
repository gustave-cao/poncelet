//! Construction tree of Poncelet: parameters, then features in document order, the
//! rollback bar between two rows, a state icon per feature (ok, error, needs repair,
//! suppressed) and a repair button on features that need repair.
//!
//! La barre se glisse à la souris : pendant le glisser, les lignes qui passeraient sous
//! la barre sont grisées ; au relâchement, l'arbre rend la nouvelle position (nombre de
//! lignes au-dessus) et le plan de travail exécute **une** opération `core.batch`.

use crate::model::{FeatureRow, RowState};
use egui::{Align2, Color32, CursorIcon, FontId, Rect, Sense, Stroke, Ui, pos2, vec2};
use gustave_design_tokens::{Theme, typography};
use gustave_document::ObjectId;
use gustave_widgets::{Icon, Msg};

/// Height of a row (points).
pub const ROW_H: f32 = 24.0;
/// Height of the rollback bar (points).
pub const BAR_H: f32 = 12.0;

/// What happened in the tree this frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TreeEvents {
    /// A row was clicked.
    pub clicked: Option<ObjectId>,
    /// A row was double-clicked (edit a sketch…).
    pub double_clicked: Option<ObjectId>,
    /// The bar was dropped so that this many rows stay above it.
    pub bar_to: Option<usize>,
    /// The repair button of a row was clicked.
    pub repair: Option<ObjectId>,
}

/// A parameter line (name, value).
#[derive(Debug, Clone, PartialEq)]
pub struct ParamRow {
    /// Object id.
    pub id: ObjectId,
    /// Name.
    pub name: String,
    /// Evaluated value.
    pub value: String,
}

/// State of the tree widget (drag of the bar).
#[derive(Debug, Clone, Default)]
pub struct FeatureTree {
    dragging: Option<usize>,
    /// Rectangle of the bar at the last frame (tests, scripted sessions).
    pub last_bar: Option<Rect>,
    /// Top of the feature rows at the last frame.
    pub rows_top: Option<f32>,
}

/// Gap (0..=n) nearest to the height `y`, rows starting at `top` (bar excluded).
pub fn gap_at(top: f32, n: usize, y: f32) -> usize {
    (((y - top) / ROW_H).round().max(0.0) as usize).min(n)
}

fn icon_of(kind: &str) -> Icon {
    match kind {
        "sketch.sketch" => Icon::Sketch,
        "design.extrude" => Icon::Extrude,
        "design.revolve" => Icon::Revolve,
        "design.fillet" => Icon::Fillet,
        "design.chamfer" => Icon::Chamfer,
        "design.import" => Icon::Import,
        _ => Icon::Object,
    }
}

fn state_icon(state: &RowState, theme: &Theme) -> Option<(Icon, Color32, String)> {
    let p = theme.palette;
    match state {
        RowState::Ok => None,
        RowState::Dirty => Some((
            Icon::StateDirty,
            p.text_muted.to_egui(),
            Msg::StateDirty.text().into(),
        )),
        RowState::Error(m) => Some((Icon::StateError, p.danger.to_egui(), m.clone())),
        RowState::NeedsRepair(m) => Some((Icon::Warning, p.warning.to_egui(), m.clone())),
        RowState::Blocked(m) => Some((Icon::StateBlocked, p.warning.to_egui(), m.clone())),
        RowState::Suppressed => Some((
            Icon::StateSuppressed,
            p.text_muted.to_egui(),
            Msg::StateSuppressed.text().into(),
        )),
    }
}

impl FeatureTree {
    /// Draws the tree. `bar` is the current number of rows above the bar.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        theme: &Theme,
        params: &[ParamRow],
        rows: &[FeatureRow],
        bar: usize,
        selected: Option<ObjectId>,
    ) -> TreeEvents {
        let mut ev = TreeEvents::default();
        let p = theme.palette;
        let text = p.text.to_egui();
        let muted = p.text_muted.to_egui();
        let font = FontId::proportional(typography::BODY);
        let small = FontId::proportional(typography::SMALL);
        egui::ScrollArea::vertical()
            .id_salt("poncelet-tree")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let w = ui.available_width();
                let header = |ui: &mut Ui, label: &str| {
                    let (r, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
                    ui.painter().text(
                        pos2(r.left() + 10.0, r.center().y),
                        Align2::LEFT_CENTER,
                        label.to_uppercase(),
                        small.clone(),
                        muted,
                    );
                };
                let row_bg = |ui: &Ui, r: Rect, hovered: bool, sel: bool| {
                    if sel {
                        ui.painter()
                            .rect_filled(r, 3.0, p.accent.to_egui().gamma_multiply(0.18));
                    } else if hovered {
                        ui.painter().rect_filled(r, 3.0, p.bg_hover.to_egui());
                    }
                };
                if !params.is_empty() {
                    header(ui, Msg::Parameters.text());
                    for pr in params {
                        let (r, resp) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::click());
                        row_bg(ui, r, resp.hovered(), selected == Some(pr.id));
                        Icon::Parameter.paint(
                            ui.painter(),
                            Rect::from_center_size(
                                pos2(r.left() + 18.0, r.center().y),
                                vec2(16.0, 16.0),
                            ),
                            muted,
                        );
                        ui.painter().text(
                            pos2(r.left() + 32.0, r.center().y),
                            Align2::LEFT_CENTER,
                            &pr.name,
                            font.clone(),
                            text,
                        );
                        ui.painter().text(
                            pos2(r.right() - 8.0, r.center().y),
                            Align2::RIGHT_CENTER,
                            &pr.value,
                            FontId::monospace(typography::SMALL),
                            muted,
                        );
                        if resp.clicked() {
                            ev.clicked = Some(pr.id);
                        }
                    }
                    ui.add_space(6.0);
                }
                header(ui, Msg::Features.text());
                let top = ui.cursor().top();
                self.rows_top = Some(top);
                // While dragging, rows below the dragged gap are previewed as rolled back.
                let shown_bar = self.dragging.unwrap_or(bar);
                for (i, row) in rows.iter().enumerate() {
                    if i == shown_bar {
                        self.bar(ui, theme, w, bar, rows.len(), top, &mut ev);
                    }
                    let (r, resp) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::click());
                    let below = i >= shown_bar;
                    row_bg(ui, r, resp.hovered(), selected == Some(row.id));
                    let ink = if below || row.state == RowState::Suppressed {
                        muted.gamma_multiply(0.75)
                    } else {
                        text
                    };
                    icon_of(&row.kind).paint(
                        ui.painter(),
                        Rect::from_center_size(
                            pos2(r.left() + 18.0, r.center().y),
                            vec2(16.0, 16.0),
                        ),
                        if below {
                            muted.gamma_multiply(0.6)
                        } else {
                            muted
                        },
                    );
                    ui.painter().text(
                        pos2(r.left() + 32.0, r.center().y),
                        Align2::LEFT_CENTER,
                        &row.name,
                        font.clone(),
                        ink,
                    );
                    let mut right = r.right() - 8.0;
                    if let Some((icon, color, tip)) = state_icon(&row.state, theme)
                        && !(row.rolled_back && row.state == RowState::Suppressed)
                    {
                        let ir = Rect::from_center_size(
                            pos2(right - 7.0, r.center().y),
                            vec2(14.0, 14.0),
                        );
                        icon.paint(ui.painter(), ir, color);
                        ui.interact(ir, ui.scope_id().with(("state", i)), Sense::hover())
                            .on_hover_text(tip);
                        right -= 20.0;
                    }
                    if row.rolled_back {
                        ui.painter().text(
                            pos2(right, r.center().y),
                            Align2::RIGHT_CENTER,
                            Msg::RolledBack.text(),
                            small.clone(),
                            muted,
                        );
                    }
                    if matches!(row.state, RowState::NeedsRepair(_)) {
                        let br = Rect::from_center_size(
                            pos2(right - 9.0, r.center().y),
                            vec2(18.0, 18.0),
                        );
                        let b = ui.interact(br, ui.scope_id().with(("repair", i)), Sense::click());
                        if b.hovered() {
                            ui.painter().rect_filled(br, 3.0, p.bg_hover.to_egui());
                        }
                        Icon::Repair.paint(ui.painter(), br.shrink(2.0), p.warning.to_egui());
                        if b.on_hover_text(Msg::Repair.text()).clicked() {
                            ev.repair = Some(row.id);
                        }
                    }
                    if resp.double_clicked() {
                        ev.double_clicked = Some(row.id);
                    } else if resp.clicked() {
                        ev.clicked = Some(row.id);
                    }
                }
                if shown_bar >= rows.len() {
                    self.bar(ui, theme, w, bar, rows.len(), top, &mut ev);
                }
            });
        ev
    }

    #[allow(clippy::too_many_arguments)]
    fn bar(
        &mut self,
        ui: &mut Ui,
        theme: &Theme,
        w: f32,
        current: usize,
        n: usize,
        top: f32,
        ev: &mut TreeEvents,
    ) {
        let p = theme.palette;
        let (r, _) = ui.allocate_exact_size(vec2(w, BAR_H), Sense::hover());
        self.last_bar = Some(r);
        let resp = ui
            .interact(
                r.expand2(vec2(0.0, 3.0)),
                ui.scope_id().with("rollback-bar"),
                Sense::drag(),
            )
            .on_hover_text(Msg::RollbackHint.text());
        let active = resp.hovered() || resp.dragged();
        if active {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        let color = if active {
            p.accent.to_egui()
        } else {
            p.accent.to_egui().gamma_multiply(0.75)
        };
        let y = r.center().y;
        ui.painter().line_segment(
            [pos2(r.left() + 8.0, y), pos2(r.right() - 8.0, y)],
            Stroke::new(3.0, color),
        );
        // Handle.
        let h = Rect::from_center_size(pos2(r.left() + 14.0, y), vec2(12.0, 10.0));
        ui.painter().rect_filled(h, 2.0, color);
        ui.painter().text(
            pos2(r.right() - 10.0, y - 1.0),
            Align2::RIGHT_BOTTOM,
            Msg::RollbackBar.text(),
            FontId::proportional(typography::SMALL - 1.0),
            p.text_muted.to_egui(),
        );
        if resp.dragged()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            // Rows are ROW_H high; the bar itself sits in a gap, ignore its height.
            self.dragging = Some(gap_at(top, n, pos.y - BAR_H * 0.5));
            ui.ctx().request_repaint();
        }
        if resp.drag_stopped() {
            if let Some(k) = self.dragging.take()
                && k != current
            {
                ev.bar_to = Some(k);
            }
            self.dragging = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps_follow_the_pointer() {
        assert_eq!(gap_at(100.0, 5, 90.0), 0);
        assert_eq!(gap_at(100.0, 5, 100.0 + ROW_H * 0.4), 0);
        assert_eq!(gap_at(100.0, 5, 100.0 + ROW_H * 0.6), 1);
        assert_eq!(gap_at(100.0, 5, 100.0 + ROW_H * 2.4), 2);
        assert_eq!(gap_at(100.0, 5, 10_000.0), 5);
    }
}
