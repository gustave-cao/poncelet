//! Construction tree of Poncelet: parameters, then features in document order, the
//! rollback bar between two rows, a state icon per feature (ok, error, needs repair,
//! suppressed) and a repair button on features that need repair.
//!
//! La barre se glisse à la souris : pendant le glisser, les lignes qui passeraient sous
//! la barre sont grisées ; au relâchement, l'arbre rend la nouvelle position (nombre de
//! lignes au-dessus) et le plan de travail exécute **une** opération `core.rollback.set`.
//!
//! La barre se prend sur toute la largeur de l'arbre et sur une hauteur confortable ; un
//! glisser commencé tout près d'elle, même sur une ligne voisine, la déplace (R-211). Son
//! libellé est dans l'infobulle (il ne chevauche plus la dernière ligne).
//!
//! Une ligne se glisse aussi : un trait d'insertion suit le pointeur et, au relâchement,
//! le plan de travail exécute `core.object.move`. Les emplacements interdits par une
//! dépendance sont marqués pendant le glisser (trait rouge, raison en infobulle) ; y
//! lâcher la ligne ne lance rien et dit pourquoi (R-211). Menu contextuel : modifier
//! (dialogue de la fonction, R-210), renommer (en place), supprimer (boîte d'impact de
//! `design.remove`, E-50), désactiver / réactiver, masquer / afficher, placer la barre de
//! reprise. La touche Suppr ouvre la suppression de la ligne sélectionnée.
//!
//! Assemblage (revue doc 19, R-706) : les objets d'assemblage ne sont pas des fonctions.
//! Ils ont leurs propres groupes au-dessus des fonctions : « Composants » (chaque pièce
//! insérée, ses occurrences en retrait dessous, icônes distinctes) puis « Liaisons ». La
//! barre de reprise reste dans le groupe des fonctions (sa position est traduite entre
//! la liste affichée et la liste complète du document) ; « Placer la barre ici » reste
//! au menu contextuel des lignes d'assemblage.

use crate::model::{FeatureRow, RowState};
use egui::{Align2, Color32, CursorIcon, FontId, Key, Rect, Sense, Stroke, Ui, pos2, vec2};
use gustave_design_tokens::{Theme, typography};
use gustave_document::ObjectId;
use gustave_widgets::controls;
use gustave_widgets::{Icon, Msg};
use poncelet_core::assembly::{COMPONENT_KIND, MATE_KIND, OCCURRENCE_KIND, is_assembly_kind};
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
    /// A row was dropped where a dependency forbids it: why (nothing is moved).
    pub blocked: Option<String>,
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
    /// Edit the feature in its dialog, pre-filled, with a preview (E-43).
    Edit,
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
    /// Open the part file of a component or an occurrence (revue doc 19, R-701).
    OpenPart,
    /// Move an occurrence by a translation / rotation typed in a dialog.
    MoveOccurrence,
    /// Save the body of this feature as a reusable element (lot L1).
    SaveElement,
    /// Open the setting dialog around this stone (lot BJ).
    SetGem,
    /// Lot BJ : faire correspondre la pierre à la vraie (dialogue, section Avancé).
    CompareGem,
    /// Lot BJ : feuille 1:1 de la pierre.
    PrintGem,
    /// Lot BJ : gabarits 3D de la pierre.
    Print3dGem,
    /// Open the export dialog on the body of this metal piece, in STL (lot BJ: casting).
    ExportCasting,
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
    /// The bar is dragged from a press on a neighbouring row, close to the bar (R-211).
    bar_from_row: bool,
    /// The document is an assembly: its groups are shown even when empty (« Composants »
    /// of a new assembly, reste de R-1132).
    pub assembly: bool,
}

/// Distance to the bar's centre line (points) under which a press drags the bar rather
/// than the row under the pointer (R-211).
pub const BAR_GRAB: f32 = 9.0;

/// Gap (0..=n) nearest to the height `y`, rows starting at `top` (bar excluded).
pub fn gap_at(top: f32, n: usize, y: f32) -> usize {
    (((y - top) / ROW_H).round().max(0.0) as usize).min(n)
}

/// Icon of a tree row: its kind, refined by its variant (lot K, K4, R-2155: an
/// extrusion that cuts shows « Enlèvement », a circular pattern its own icon).
pub(crate) fn row_icon(row: &FeatureRow) -> Icon {
    match (row.kind.as_str(), row.variant.as_deref()) {
        ("design.extrude", Some("cut")) => Icon::Cut,
        ("design.pattern", Some("circular")) => Icon::PatternCircular,
        (kind, _) => icon_of(kind),
    }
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
        // Composant (la pièce insérée) et occurrence (une instance placée) : icônes
        // distinctes (R-706).
        "design.component" => Icon::Component,
        "design.occurrence" => Icon::Body,
        "design.mate" => Icon::Mate,
        "design.sweep" => Icon::Sweep,
        "design.loft" => Icon::Loft,
        "design.element" => Icon::ElementInsert,
        "design.gem" => Icon::Gem,
        "design.setting" => Icon::GemSetting,
        "design.ring" => Icon::Ring,
        "design.check" => Icon::Verify,
        "design.interference" => Icon::Interference,
        "design.measure" => Icon::Measure,
        _ => Icon::Object,
    }
}

/// Label of an object kind (row tooltips).
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "sketch.sketch" => Msg::ModeSketch,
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
        // Revue doc 19, vague de contrôle, lot C (R-1127) : plus de « design.sweep ».
        "design.sweep" => Msg::ToolSweep,
        "design.loft" => Msg::ToolLoft,
        "design.element" => Msg::KindElement,
        "design.gem" => Msg::KindGem,
        "design.setting" => Msg::KindGemSetting,
        "design.ring" => Msg::KindRing,
        "design.check" => Msg::ToolCheck,
        "design.interference" => Msg::ToolInterference,
        "design.measure" => Msg::ToolMeasure,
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
        RowState::Bypassed(names) => Some((
            Icon::Warning,
            p.warning.to_egui(),
            Msg::StateBypassed.fmt(&[names]),
        )),
    }
}

impl FeatureTree {
    /// Draws the tree. `bar` is the current number of rows above the bar; `blocked(from,
    /// gap)` says why the row `from` may not be dropped in the gap `gap` (a dependency),
    /// `None` when it may.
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
        blocked: &dyn Fn(usize, usize) -> Option<String>,
    ) -> TreeEvents {
        let mut ev = TreeEvents::default();
        // Assemblage (R-706) : les objets d'assemblage ont leurs groupes ; la liste des
        // fonctions et la position de la barre portent sur les autres objets.
        let all = rows;
        let feat_rows: Vec<FeatureRow> = all
            .iter()
            .filter(|r| !is_assembly_kind(&r.kind))
            .cloned()
            .collect();
        let has_asm = self.assembly || feat_rows.len() != all.len();
        let rows: &[FeatureRow] = if has_asm { &feat_rows } else { all };
        let bar = if has_asm { shown_bar_of(all, bar) } else { bar };
        self.taken = params
            .iter()
            .map(|p| p.name.clone())
            .chain(all.iter().map(|r| r.name.clone()))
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
                        // Nom accessible : celui du paramètre (pilote, lecteur d'écran ;
                        // revue doc 19, lot F, P-7).
                        resp.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::TreeItem,
                                true,
                                selected == Some(pr.id),
                                &pr.name,
                            )
                        });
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
                if has_asm {
                    self.assembly_groups(ui, theme, all, selected, hidden, &mut ev);
                    if rows.is_empty() {
                        return;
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
                    // Nom accessible : le nom de l'objet, pas son type (revue doc 19,
                    // lot F, P-7 / P-12) ; l'infobulle garde le type et l'état.
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::TreeItem,
                            true,
                            selected == Some(row.id),
                            &row.name,
                        )
                    });
                    let below = i >= shown_bar;
                    row_bg(ui, r, resp.hovered(), selected == Some(row.id));
                    let ink = if below || row.state == RowState::Suppressed {
                        muted.gamma_multiply(0.75)
                    } else {
                        text
                    };
                    row_icon(row).paint(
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
                        // Nom accessible « Masquer Plaque » : le lecteur d'écran sait
                        // quel objet (revue doc 19, lot H1, ENV3-13).
                        let name = format!("{tip} {}", row.name);
                        b.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, &name)
                        });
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
                    // Un glisser commencé tout près de la barre la déplace (R-211).
                    if resp.drag_started() {
                        let origin = ui.input(|inp| inp.pointer.press_origin());
                        let near_bar = match (origin, self.last_bar) {
                            (Some(o), Some(b)) => (o.y - b.center().y).abs() <= BAR_GRAB,
                            _ => false,
                        };
                        if near_bar {
                            self.bar_from_row = true;
                        } else {
                            self.row_drag = Some((i, i));
                        }
                    }
                    if self.bar_from_row {
                        if resp.dragged()
                            && let Some(pos) = resp.interact_pointer_pos()
                        {
                            self.dragging = Some(gap_at(top, rows.len(), pos.y - BAR_H * 0.5));
                            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
                            ui.ctx().request_repaint();
                        }
                        if resp.drag_stopped() {
                            self.bar_from_row = false;
                            if let Some(k) = self.dragging.take()
                                && k != bar
                            {
                                ev.bar_to = Some(k);
                            }
                        }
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
                        let forbidden =
                            move_target(rows, from, gap).is_some() && blocked(from, gap).is_some();
                        ui.ctx().set_cursor_icon(if forbidden {
                            CursorIcon::NotAllowed
                        } else {
                            CursorIcon::Grabbing
                        });
                        ui.ctx().request_repaint();
                    }
                    if resp.drag_stopped()
                        && let Some((from, gap)) = self.row_drag.take()
                        && let Some(m) = move_target(rows, from, gap)
                    {
                        match blocked(from, gap) {
                            Some(why) => ev.blocked = Some(why),
                            None => ev.moved = Some(m),
                        }
                    }
                    self.context_menu(ui, &resp, row, hidden.contains(&row.id), &mut ev);
                    self.row_rects.push((row.id, r));
                }
                // Trait d'insertion pendant le glisser d'une ligne ; rouge, avec la raison,
                // là où une dépendance interdit de la poser (R-211).
                if let Some((from, gap)) = self.row_drag
                    && move_target(rows, from, gap).is_some()
                {
                    let mut y = top + gap as f32 * ROW_H;
                    if gap > bar {
                        y += BAR_H;
                    }
                    let why = blocked(from, gap);
                    let color = if why.is_some() { p.danger } else { p.accent };
                    ui.painter().line_segment(
                        [
                            pos2(ui.max_rect().left() + 6.0, y),
                            pos2(ui.max_rect().left() + w - 6.0, y),
                        ],
                        Stroke::new(2.0, color.to_egui()),
                    );
                    if let Some(why) = why {
                        egui::Tooltip::always_open(
                            ui.ctx().clone(),
                            ui.layer_id(),
                            ui.scope_id().with("move-blocked"),
                            egui::PopupAnchor::Pointer,
                        )
                        .show(|ui| {
                            ui.label(why);
                        });
                    }
                }
                // Suppr : supprimer la ligne sélectionnée (hors saisie).
                let typing = ui.ctx().text_edit_focused();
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
                    && let Some(r) = selected.and_then(|s| all.iter().find(|r| r.id == s))
                {
                    self.renaming = Some((r.id, r.name.clone()));
                }
                if shown_bar >= rows.len() {
                    self.bar(ui, theme, w, bar, rows.len(), top, &mut ev);
                }
            });
        if has_asm {
            ev.bar_to = ev.bar_to.map(|k| full_bar_of(all, rows, k));
        }
        ev
    }

    /// Groups of an assembly (R-706): « Composants » with the occurrences of each
    /// component indented below it, then « Liaisons ».
    fn assembly_groups(
        &mut self,
        ui: &mut Ui,
        theme: &Theme,
        all: &[FeatureRow],
        selected: Option<ObjectId>,
        hidden: &HashSet<ObjectId>,
        ev: &mut TreeEvents,
    ) {
        let comps: Vec<&FeatureRow> = all.iter().filter(|r| r.kind == COMPONENT_KIND).collect();
        let occs: Vec<&FeatureRow> = all.iter().filter(|r| r.kind == OCCURRENCE_KIND).collect();
        let mates: Vec<&FeatureRow> = all.iter().filter(|r| r.kind == MATE_KIND).collect();
        if self.assembly && comps.is_empty() && occs.is_empty() {
            // Assemblage vide : le groupe reste, avec ce qu'il faut faire (R-1132).
            group_header(ui, theme, Msg::TreeComponents.text());
            let w = ui.available_width();
            let (r, _) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::hover());
            ui.painter().text(
                pos2(r.left() + 18.0, r.center().y),
                Align2::LEFT_CENTER,
                Msg::TreeNoComponent.text(),
                FontId::proportional(typography::SMALL),
                theme.palette.text_muted.to_egui(),
            );
        }
        if !comps.is_empty() || !occs.is_empty() {
            group_header(ui, theme, Msg::TreeComponents.text());
            for c in &comps {
                self.assembly_row(ui, theme, c, 0, selected, hidden, ev);
                for o in occs.iter().filter(|o| o.parent == Some(c.id)) {
                    self.assembly_row(ui, theme, o, 1, selected, hidden, ev);
                }
            }
            // Occurrences dont le composant est introuvable.
            for o in occs
                .iter()
                .filter(|o| o.parent.is_none_or(|p| !comps.iter().any(|c| c.id == p)))
            {
                self.assembly_row(ui, theme, o, 0, selected, hidden, ev);
            }
        }
        if !mates.is_empty() {
            ui.add_space(6.0);
            group_header(ui, theme, Msg::TreeMates.text());
            for m in &mates {
                self.assembly_row(ui, theme, m, 0, selected, hidden, ev);
            }
        }
    }

    /// One row of an assembly group (`indent` levels to the right).
    #[allow(clippy::too_many_arguments)]
    fn assembly_row(
        &mut self,
        ui: &mut Ui,
        theme: &Theme,
        row: &FeatureRow,
        indent: usize,
        selected: Option<ObjectId>,
        hidden: &HashSet<ObjectId>,
        ev: &mut TreeEvents,
    ) {
        let p = theme.palette;
        let w = ui.available_width();
        let (r, resp) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::click());
        resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::TreeItem,
                true,
                selected == Some(row.id),
                &row.name,
            )
        });
        if selected == Some(row.id) {
            ui.painter()
                .rect_filled(r, 3.0, p.accent.to_egui().gamma_multiply(0.18));
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 3.0, p.bg_hover.to_egui());
        }
        let muted = p.text_muted.to_egui();
        let dim = row.rolled_back || row.state == RowState::Suppressed;
        let ink = if dim {
            muted.gamma_multiply(0.75)
        } else {
            p.text.to_egui()
        };
        let x = r.left() + 18.0 + 18.0 * indent as f32;
        row_icon(row).paint(
            ui.painter(),
            Rect::from_center_size(pos2(x, r.center().y), vec2(16.0, 16.0)),
            muted,
        );
        if self.renaming.as_ref().is_some_and(|(id, _)| *id == row.id) {
            self.rename_field(ui, r, row.id, &row.name, ev);
        } else {
            ui.painter().text(
                pos2(x + 14.0, r.center().y),
                Align2::LEFT_CENTER,
                &row.name,
                FontId::proportional(typography::BODY),
                ink,
            );
        }
        let mut right = r.right() - 8.0;
        if hideable(&row.kind) {
            let is_hidden = hidden.contains(&row.id);
            let er = Rect::from_center_size(pos2(right - 8.0, r.center().y), vec2(16.0, 16.0));
            let b = ui.interact(er, ui.scope_id().with(("asm-eye", row.id)), Sense::click());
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
            let name = format!("{tip} {}", row.name);
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            if b.on_hover_text(tip).clicked() {
                ev.action = Some((row.id, TreeAction::ToggleHidden));
            }
            right -= 22.0;
        }
        if let Some((icon, color, tip)) = state_icon(&row.state, theme) {
            let ir = Rect::from_center_size(pos2(right - 7.0, r.center().y), vec2(14.0, 14.0));
            icon.paint(ui.painter(), ir, color);
            ui.interact(
                ir,
                ui.scope_id().with(("asm-state", row.id)),
                Sense::hover(),
            )
            .on_hover_text(tip);
            right -= 20.0;
        }
        if row.rolled_back {
            ui.painter().text(
                pos2(right, r.center().y),
                Align2::RIGHT_CENTER,
                Msg::RolledBack.text(),
                FontId::proportional(typography::SMALL),
                muted,
            );
        }
        let tip = row_tooltip(row);
        let resp = if tip.is_empty() {
            resp
        } else {
            resp.on_hover_text(tip)
        };
        if resp.double_clicked() {
            ev.double_clicked = Some(row.id);
        } else if resp.clicked() {
            ev.clicked = Some(row.id);
        }
        self.context_menu(ui, &resp, row, hidden.contains(&row.id), ev);
        self.row_rects.push((row.id, r));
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
        let taken = typed != current && self.taken.contains(&typed);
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
            // Nom entier sélectionné à l'ouverture (F2, menu, double-clic) : la frappe le
            // remplace (revue doc 19, lot H1, ENV3-14 : « Extrusion1Plaque »).
            use egui::text::{CCursor, CCursorRange};
            let mut state = egui::TextEdit::load_state(ui.ctx(), resp.id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(0),
                CCursor::new(buf.chars().count()),
            )));
            state.store(ui.ctx(), resp.id);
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
        // R-1141 : le clic droit sélectionne la ligne (Propriétés, surbrillance) : on voit
        // sur quoi agira le menu.
        if resp.secondary_clicked() {
            ev.clicked = Some(row.id);
        }
        controls::context_menu(ui, resp, |ui| {
            // « Modifier… » en tête (R-210) : le double-clic n'est plus à deviner.
            if crate::edit::editable(&row.kind)
                && controls::menu_item(ui, None, Msg::TreeEdit.text(), None, true).clicked()
            {
                ev.action = Some((row.id, TreeAction::Edit));
            }
            // Assemblage (R-701) : ouvrir la pièce d'un composant ou d'une occurrence ;
            // déplacer une occurrence par des valeurs saisies.
            if matches!(row.kind.as_str(), COMPONENT_KIND | OCCURRENCE_KIND)
                && controls::menu_item(ui, Some(Icon::Open), Msg::OpenPart.text(), None, true)
                    .clicked()
            {
                ev.action = Some((row.id, TreeAction::OpenPart));
            }
            if row.kind == OCCURRENCE_KIND
                && controls::menu_item(
                    ui,
                    Some(Icon::Move),
                    Msg::MoveOccurrenceBy.text(),
                    None,
                    true,
                )
                .clicked()
            {
                ev.action = Some((row.id, TreeAction::MoveOccurrence));
            }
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
            // Lot L1 : un corps se garde comme élément réutilisable.
            if poncelet_core::is_design_kind(&row.kind)
                && controls::menu_item(
                    ui,
                    Some(Icon::ElementSave),
                    Msg::MenuSaveElement.text(),
                    None,
                    true,
                )
                .clicked()
            {
                ev.action = Some((row.id, TreeAction::SaveElement));
            }
            // Lot BJ : sertir une pierre, exporter le métal d'un bijou pour la fonte.
            if row.kind == poncelet_core::jewelry::GEM_KIND
                && controls::menu_item(
                    ui,
                    Some(Icon::GemSetting),
                    Msg::MenuSetGem.text(),
                    None,
                    true,
                )
                .clicked()
            {
                ev.action = Some((row.id, TreeAction::SetGem));
            }
            if row.kind == poncelet_core::jewelry::GEM_KIND {
                for (icon, msg, act) in [
                    (
                        Icon::GemEstimate,
                        Msg::MenuCompareGem,
                        TreeAction::CompareGem,
                    ),
                    (Icon::Measure, Msg::MenuPrintGem, TreeAction::PrintGem),
                    (
                        Icon::ThreadPrint3d,
                        Msg::MenuPrint3dGem,
                        TreeAction::Print3dGem,
                    ),
                ] {
                    if controls::menu_item(ui, Some(icon), msg.text(), None, true).clicked() {
                        ev.action = Some((row.id, act));
                    }
                }
            }
            if matches!(
                row.kind.as_str(),
                poncelet_core::jewelry::RING_KIND | poncelet_core::jewelry::SETTING_KIND
            ) && controls::menu_item(
                ui,
                Some(Icon::Export),
                Msg::MenuExportCasting.text(),
                None,
                true,
            )
            .clicked()
            {
                ev.action = Some((row.id, TreeAction::ExportCasting));
            }
            // La barre de reprise ne concerne que les fonctions (R-1141).
            if offers_roll_here(&row.kind)
                && controls::menu_item(ui, None, Msg::TreeRollHere.text(), None, true).clicked()
            {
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
        // Prise sur toute la largeur et ±BAR_GRAB autour du trait (R-211).
        let resp = ui
            .interact(
                r.expand2(vec2(0.0, BAR_GRAB - BAR_H * 0.5)),
                ui.scope_id().with("rollback-bar"),
                Sense::drag(),
            )
            .on_hover_text(format!(
                "{} — {}",
                Msg::RollbackBar.text(),
                Msg::RollbackHint.text()
            ));
        let active = resp.hovered() || resp.dragged() || self.bar_from_row;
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

/// Title of a group of the tree (upper case, muted).
fn group_header(ui: &mut Ui, theme: &Theme, label: &str) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
    ui.painter().text(
        pos2(r.left() + 10.0, r.center().y),
        Align2::LEFT_CENTER,
        label.to_uppercase(),
        FontId::proportional(typography::SMALL),
        theme.palette.text_muted.to_egui(),
    );
}

/// Position of the bar among the non-assembly rows of `all` (R-706): the number of
/// such rows above it.
pub fn shown_bar_of(all: &[FeatureRow], bar: usize) -> usize {
    all.iter()
        .take(bar)
        .filter(|r| !is_assembly_kind(&r.kind))
        .count()
}

/// Position in `all` of the bar dropped at `k` among the shown rows `shown`: right
/// above the `k`-th shown row, or at the end.
pub fn full_bar_of(all: &[FeatureRow], shown: &[FeatureRow], k: usize) -> usize {
    shown
        .get(k)
        .and_then(|r| all.iter().position(|a| a.id == r.id))
        .unwrap_or(all.len())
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

/// Whether the context menu of a row offers « Move the rollback bar here »: features
/// only, not the components, occurrences and mates of an assembly (R-1141).
pub fn offers_roll_here(kind: &str) -> bool {
    !is_assembly_kind(kind)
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
