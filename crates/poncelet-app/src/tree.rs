//! Construction tree of Poncelet: parameters, then features in document order, the
//! rollback bar between two rows, a state icon per feature (ok, error, needs repair,
//! suppressed) and a repair button on features that need repair.
//!
//! La barre se glisse à la souris : pendant le glisser, les lignes qui passeraient sous
//! la barre sont grisées ; au relâchement, l'arbre rend la nouvelle position (nombre de
//! lignes au-dessus) et le plan de travail exécute **une** opération `core.rollback.set`.
//!
//! Une ligne se glisse aussi : un trait d'insertion suit le pointeur et, au relâchement,
//! le plan de travail exécute `core.object.move` (refus du cœur affiché si une dépendance
//! l'interdit). Menu contextuel : renommer (en place), supprimer (`design.delete`, avec
//! le choix du raccordement), désactiver / réactiver, masquer / afficher (géométrie de
//! construction et esquisses), placer la barre de reprise. La touche Suppr ouvre la
//! suppression de la ligne sélectionnée.

use crate::model::{FeatureRow, RowState};
use egui::{Align2, Color32, CursorIcon, FontId, Key, Rect, Sense, Stroke, Ui, pos2, vec2};
use gustave_design_tokens::{Theme, typography};
use gustave_document::ObjectId;
use gustave_widgets::controls;
use gustave_widgets::{Icon, Msg};
use std::collections::HashSet;

/// Height of a row (points).
pub const ROW_H: f32 = 28.0;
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
    /// A row was dropped at a new place: (object, before this object, or after this one
    /// when dropped at the end).
    pub moved: Option<(ObjectId, MoveTo)>,
    /// An action chosen in the context menu of a row (or the Delete key).
    pub action: Option<(ObjectId, TreeAction)>,
}

/// Where a dragged row goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveTo {
    /// Right before this object.
    Before(ObjectId),
    /// Right after this object (end of the tree).
    After(ObjectId),
}

/// Action of the context menu of a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeAction {
    /// Rename to this name.
    Rename(String),
    /// Delete (opens the deletion dialog).
    Delete,
    /// Suppress (`true`) or unsuppress.
    Suppress(bool),
    /// Show / hide in the 3D view.
    ToggleHidden,
    /// Edit the sketch in the 2D editor.
    EditSketch,
    /// Choose another support for the sketch in the 3D view (`design.sketch.place`).
    ChangeSupport,
    /// Put the rollback bar right below this row.
    RollHere,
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
    /// Row being dragged and the gap it would be dropped in.
    row_drag: Option<(usize, usize)>,
    /// Row being renamed and its edit buffer.
    renaming: Option<(ObjectId, String)>,
    /// Names shown in the tree at this frame (features and parameters): a rename to one
    /// of them is refused in the field (R-316).
    taken: Vec<String>,
    /// Rectangle of the bar at the last frame (tests, scripted sessions).
    pub last_bar: Option<Rect>,
    /// Top of the feature rows at the last frame.
    pub rows_top: Option<f32>,
    /// Rectangles of the feature rows at the last frame (tests, scripted sessions).
    pub row_rects: Vec<(ObjectId, Rect)>,
    /// Suppr is left to the 2D sketch editor (it deletes the selected sketch entities,
    /// not the sketch).
    pub ignore_delete: bool,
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
        "design.plane" => Icon::Plane,
        "design.axis" => Icon::Axis,
        "design.point" => Icon::DatumPoint,
        "design.shell" => Icon::Shell,
        "design.hole" => Icon::Hole,
        "design.pattern" => Icon::Pattern,
        "design.mirror" => Icon::Mirror,
        "design.thread" => Icon::Thread,
        "design.component" | "design.occurrence" => Icon::Component,
        "design.mate" => Icon::Mate,
        _ => Icon::Object,
    }
}

/// Label of an object kind (row tooltips).
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "sketch.sketch" => Msg::ToolSketch,
        "design.extrude" => Msg::ToolExtrude,
        "design.revolve" => Msg::ToolRevolve,
        "design.fillet" => Msg::ToolFillet,
        "design.chamfer" => Msg::ToolChamfer,
        "design.import" => Msg::ToolImportStep,
        "design.plane" => Msg::ToolPlane,
        "design.axis" => Msg::ToolAxis,
        "design.point" => Msg::ToolDatumPoint,
        "design.shell" => Msg::ToolShell,
        "design.hole" => Msg::ToolHole,
        "design.pattern" => Msg::ToolPattern,
        "design.mirror" => Msg::ToolMirror,
        "design.thread" => Msg::ToolThread,
        "design.component" => Msg::KindComponent,
        "design.occurrence" => Msg::KindOccurrence,
        "design.mate" => Msg::ToolMate,
        _ => return "",
    }
    .text()
}

/// Kinds that can be hidden in the 3D view (persistent `hidden` property): construction
/// geometry, sketches, assembly occurrences and bodies (any of their features hides the
/// whole body).
pub fn hideable(kind: &str) -> bool {
    matches!(
        kind,
        "design.plane" | "design.axis" | "design.point" | "sketch.sketch" | "design.occurrence"
    ) || poncelet_core::is_design_kind(kind)
}

/// Tooltip of a row: kind, recorded threads, state message.
fn row_tooltip(row: &FeatureRow) -> String {
    let mut t = kind_label(&row.kind).to_string();
    if let Some(d) = &row.detail {
        if !t.is_empty() {
            t.push_str(" · ");
        }
        t.push_str(d);
    }
    t
}

fn state_icon(state: &RowState, theme: &Theme) -> Option<(Icon, Color32, String)> {
    let p = theme.palette;
    match state {
        RowState::Ok | RowState::RolledBack => None,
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
        RowState::Disabled(reason) => Some((
            Icon::StateSuppressed,
            p.warning.to_egui(),
            Msg::StateDisabled.fmt(&[reason]),
        )),
    }
}

impl FeatureTree {
    /// Draws the tree. `bar` is the current number of rows above the bar.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        theme: &Theme,
        params: &[ParamRow],
        rows: &[FeatureRow],
        bar: usize,
        selected: Option<ObjectId>,
        hidden: &HashSet<ObjectId>,
    ) -> TreeEvents {
        let mut ev = TreeEvents::default();
        self.taken = params
            .iter()
            .map(|p| p.name.clone())
            .chain(rows.iter().map(|r| r.name.clone()))
            .collect();
        let p = theme.palette;
        let text = p.text.to_egui();
        let muted = p.text_muted.to_egui();
        let font = FontId::proportional(typography::BODY);
        let small = FontId::proportional(typography::SMALL);
        egui::ScrollArea::vertical()
            .id_salt("poncelet-tree")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Lignes jointives : les calculs de position (barre, glisser) en dépendent.
                ui.spacing_mut().item_spacing.y = 0.0;
                self.row_rects.clear();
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
                    let (r, resp) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::click_and_drag());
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
                    let renaming = self.renaming.as_ref().is_some_and(|(id, _)| *id == row.id);
                    if renaming {
                        self.rename_field(ui, r, row.id, &row.name, &mut ev);
                    } else {
                        ui.painter().text(
                            pos2(r.left() + 32.0, r.center().y),
                            Align2::LEFT_CENTER,
                            &row.name,
                            font.clone(),
                            ink,
                        );
                    }
                    let mut right = r.right() - 8.0;
                    if hideable(&row.kind) {
                        let is_hidden = hidden.contains(&row.id);
                        let er = Rect::from_center_size(
                            pos2(right - 8.0, r.center().y),
                            vec2(16.0, 16.0),
                        );
                        let b = ui.interact(er, ui.scope_id().with(("eye", i)), Sense::click());
                        if b.hovered() || is_hidden || resp.hovered() {
                            let icon = if is_hidden {
                                Icon::Hidden
                            } else {
                                Icon::Visible
                            };
                            icon.paint(ui.painter(), er.shrink(1.0), muted);
                        }
                        let tip = if is_hidden {
                            Msg::TreeShow.text()
                        } else {
                            Msg::TreeHide.text()
                        };
                        if b.on_hover_text(tip).clicked() {
                            ev.action = Some((row.id, TreeAction::ToggleHidden));
                        }
                        right -= 22.0;
                    }
                    if let Some((icon, color, tip)) = state_icon(&row.state, theme) {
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
                    let tip = row_tooltip(row);
                    let resp = if tip.is_empty() || self.row_drag.is_some() {
                        resp
                    } else {
                        resp.on_hover_text(tip)
                    };
                    if resp.double_clicked() {
                        ev.double_clicked = Some(row.id);
                    } else if resp.clicked() {
                        ev.clicked = Some(row.id);
                    }
                    // Glisser-déposer d'une ligne.
                    if resp.drag_started() {
                        self.row_drag = Some((i, i));
                    }
                    if resp.dragged()
                        && let Some(pos) = resp.interact_pointer_pos()
                        && let Some((from, _)) = self.row_drag
                    {
                        let mut y = pos.y;
                        if self.last_bar.is_some_and(|b| y > b.center().y) {
                            y -= BAR_H;
                        }
                        let gap = gap_at(top, rows.len(), y);
                        self.row_drag = Some((from, gap));
                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                        ui.ctx().request_repaint();
                    }
                    if resp.drag_stopped()
                        && let Some((from, gap)) = self.row_drag.take()
                    {
                        ev.moved = move_target(rows, from, gap);
                    }
                    self.context_menu(ui, &resp, row, hidden.contains(&row.id), &mut ev);
                    self.row_rects.push((row.id, r));
                }
                // Trait d'insertion pendant le glisser d'une ligne.
                if let Some((from, gap)) = self.row_drag
                    && move_target(rows, from, gap).is_some()
                {
                    let mut y = top + gap as f32 * ROW_H;
                    if gap > bar {
                        y += BAR_H;
                    }
                    ui.painter().line_segment(
                        [
                            pos2(ui.max_rect().left() + 6.0, y),
                            pos2(ui.max_rect().left() + w - 6.0, y),
                        ],
                        Stroke::new(2.0, p.accent.to_egui()),
                    );
                }
                // Suppr : supprimer la ligne sélectionnée (hors saisie).
                let typing = ui.ctx().memory(|m| m.focused().is_some());
                if !typing
                    && self.renaming.is_none()
                    && !self.ignore_delete
                    && ui.input(|i| i.key_pressed(Key::Delete))
                    && let Some(sel) = selected.filter(|s| rows.iter().any(|r| r.id == *s))
                {
                    ev.action = Some((sel, TreeAction::Delete));
                }
                // F2 : renommer la ligne sélectionnée.
                if !typing
                    && ui.input(|i| i.key_pressed(Key::F2))
                    && let Some(r) = selected.and_then(|s| rows.iter().find(|r| r.id == s))
                {
                    self.renaming = Some((r.id, r.name.clone()));
                }
                if shown_bar >= rows.len() {
                    self.bar(ui, theme, w, bar, rows.len(), top, &mut ev);
                }
            });
        ev
    }

    /// In-place rename of a row.
    fn rename_field(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        id: ObjectId,
        current: &str,
        ev: &mut TreeEvents,
    ) {
        let Some((_, buf)) = self.renaming.as_mut() else {
            return;
        };
        // Nom déjà pris : le champ reste ouvert, bordé de rouge, avec la raison (R-316).
        let typed = buf.trim().to_string();
        let taken = typed != current && self.taken.iter().any(|n| *n == typed);
        if taken {
            let danger = gustave_widgets::style::theme(ui.ctx())
                .palette
                .danger
                .to_egui();
            ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::new(1.5, danger);
            ui.visuals_mut().widgets.hovered.bg_stroke = egui::Stroke::new(1.5, danger);
            ui.visuals_mut().selection.stroke = egui::Stroke::new(1.5, danger);
        }
        let edit_rect = Rect::from_min_max(
            pos2(r.left() + 28.0, r.top() + 1.0),
            r.right_bottom() - vec2(30.0, 1.0),
        );
        let resp = ui.put(
            edit_rect,
            egui::TextEdit::singleline(buf).id(ui.scope_id().with(("rename", id))),
        );
        if taken {
            resp.clone().on_hover_text(Msg::NameTaken.text());
            let danger = gustave_widgets::style::theme(ui.ctx())
                .palette
                .danger
                .to_egui();
            ui.painter().text(
                pos2(edit_rect.left(), edit_rect.bottom() + 2.0),
                Align2::LEFT_TOP,
                Msg::NameTaken.text(),
                FontId::proportional(typography::SMALL),
                danger,
            );
        }
        if !resp.has_focus() && !resp.lost_focus() {
            resp.request_focus();
        }
        let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if escape {
            self.renaming = None;
        } else if taken && (enter || resp.lost_focus()) {
            // Refusé : la saisie est gardée, le champ reprend le focus.
            resp.request_focus();
        } else if enter || resp.lost_focus() {
            let name = buf.trim().to_string();
            self.renaming = None;
            if !name.is_empty() {
                ev.action = Some((id, TreeAction::Rename(name)));
            }
        }
    }

    /// Text of the rename field, while a row is being renamed (tests).
    #[cfg(test)]
    pub fn renaming_text(&self) -> Option<&str> {
        self.renaming.as_ref().map(|(_, t)| t.as_str())
    }

    /// Starts the in-place rename of a row (tests, context menu).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn start_rename(&mut self, id: ObjectId, name: &str) {
        self.renaming = Some((id, name.to_string()));
    }

    fn context_menu(
        &mut self,
        ui: &Ui,
        resp: &egui::Response,
        row: &FeatureRow,
        is_hidden: bool,
        ev: &mut TreeEvents,
    ) {
        controls::context_menu(ui, resp, |ui| {
            if row.kind == "sketch.sketch"
                && controls::menu_item(
                    ui,
                    Some(Icon::Sketch),
                    Msg::TreeEditSketch.text(),
                    None,
                    true,
                )
                .clicked()
            {
                ev.action = Some((row.id, TreeAction::EditSketch));
            }
            if row.kind == "sketch.sketch"
                && controls::menu_item(ui, Some(Icon::Plane), Msg::ChangeSupport.text(), None, true)
                    .clicked()
            {
                ev.action = Some((row.id, TreeAction::ChangeSupport));
            }
            if controls::menu_item(ui, None, Msg::TreeRename.text(), Some("F2"), true).clicked() {
                self.renaming = Some((row.id, row.name.clone()));
            }
            let suppressed = matches!(row.state, RowState::Suppressed | RowState::Disabled(_));
            let label = if suppressed {
                Msg::TreeUnsuppress.text()
            } else {
                Msg::TreeSuppress.text()
            };
            if controls::menu_item(ui, Some(Icon::StateSuppressed), label, None, true).clicked() {
                ev.action = Some((row.id, TreeAction::Suppress(!suppressed)));
            }
            let (eye, eye_label) = if is_hidden {
                (Icon::Visible, Msg::TreeShow.text())
            } else {
                (Icon::Hidden, Msg::TreeHide.text())
            };
            if hideable(&row.kind)
                && controls::menu_item(ui, Some(eye), eye_label, None, true).clicked()
            {
                ev.action = Some((row.id, TreeAction::ToggleHidden));
            }
            if controls::menu_item(ui, None, Msg::TreeRollHere.text(), None, true).clicked() {
                ev.action = Some((row.id, TreeAction::RollHere));
            }
            controls::separator(ui);
            if controls::menu_item(
                ui,
                Some(Icon::Erase),
                Msg::TreeDelete.text(),
                Some("Suppr"),
                true,
            )
            .clicked()
            {
                ev.action = Some((row.id, TreeAction::Delete));
            }
        });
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

/// Target of the row `from` dropped in the gap `gap` (`None` when it does not move).
pub fn move_target(rows: &[FeatureRow], from: usize, gap: usize) -> Option<(ObjectId, MoveTo)> {
    if gap == from || gap == from + 1 || from >= rows.len() {
        return None;
    }
    let id = rows[from].id;
    match rows.get(gap) {
        Some(r) => Some((id, MoveTo::Before(r.id))),
        None => rows.last().map(|r| (id, MoveTo::After(r.id))),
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
