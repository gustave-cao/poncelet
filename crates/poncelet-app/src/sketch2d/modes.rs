//! Éditeur d'esquisse, revue doc 19, lot I1 (R-1701) : modes de construction des formes.
//!
//! Conception (français) :
//! - le mode se choisit dans une barre au bas du canevas, affichée dès qu'un outil en a
//!   plusieurs (« Tracer par : Deux coins | Centre et coin | Trois points… ») ; chaque
//!   bouton dit, en infobulle, les clics attendus ;
//! - la touche M passe au mode suivant, même au milieu d'une forme, tant qu'aucune valeur
//!   n'est tapée (les lettres vont aux champs dès qu'on y tape, R-111 : pour commencer un
//!   nom de paramètre par « m », Tab d'abord) ; la barre d'état rappelle la touche ;
//! - le dernier mode de chaque outil est retenu dans la session et dans l'espace de
//!   travail (préférences), clé [`MODES_KEY`].
//!
//! Module enfant de `sketch2d` : il complète `SketchEditor` sans alourdir le fichier
//! principal.

use super::*;
use gustave_sketch_tools::DrawMode;

/// Workspace key of the last construction mode of each tool (`rectangle=center;…`).
pub(super) const MODES_KEY: &str = "poncelet.sketch_modes";

/// Label of a construction mode (mode bar).
pub(super) fn mode_label(m: DrawMode) -> Msg {
    use DrawMode as M;
    match m {
        M::Point => Msg::ToolPoint,
        M::LineTwoPoints => Msg::SkModeLineTwoPoints,
        M::LineMidpoint => Msg::SkModeLineMidpoint,
        M::RectCorners => Msg::SkModeRectCorners,
        M::RectCenter => Msg::SkModeRectCenter,
        M::RectThreePoints => Msg::SkModeRectThreePoints,
        M::RectCenterThreePoints => Msg::SkModeRectCenterThreePoints,
        M::CircleCenter => Msg::SkModeCircleCenter,
        M::CircleTwoPoints => Msg::SkModeCircleTwoPoints,
        M::CircleThreePoints => Msg::SkModeCircleThreePoints,
        M::ArcCenter => Msg::SkModeArcCenter,
        M::ArcThreePoints => Msg::SkModeArcThreePoints,
        M::ArcTangent => Msg::SkModeArcTangent,
        M::PolygonInscribed => Msg::SkModePolygonInscribed,
        M::PolygonCircumscribed => Msg::SkModePolygonCircumscribed,
        M::PolygonEdge => Msg::SkModePolygonEdge,
        M::SlotCenters => Msg::SkModeSlotCenters,
        M::SlotOverall => Msg::SkModeSlotOverall,
        M::SlotArc => Msg::SkModeSlotArc,
    }
}

/// Icon of a construction mode (mode bar, lot K, K4, R-2156): the shape and the points
/// it is built from.
pub(super) fn mode_icon(m: DrawMode) -> gustave_widgets::Icon {
    use DrawMode as M;
    use gustave_widgets::Icon as I;
    match m {
        M::Point => I::Point,
        M::LineTwoPoints => I::LineTwoPoints,
        M::LineMidpoint => I::LineMidpoint,
        M::RectCorners => I::RectCorners,
        M::RectCenter => I::RectCenter,
        M::RectThreePoints => I::RectThreePoints,
        M::RectCenterThreePoints => I::RectCenterThreePoints,
        M::CircleCenter => I::CircleCenter,
        M::CircleTwoPoints => I::CircleTwoPoints,
        M::CircleThreePoints => I::CircleThreePoints,
        M::ArcCenter => I::ArcCenter,
        M::ArcThreePoints => I::ArcThreePoints,
        M::ArcTangent => I::ArcTangent,
        M::PolygonInscribed => I::PolygonInscribed,
        M::PolygonCircumscribed => I::PolygonCircumscribed,
        M::PolygonEdge => I::PolygonEdge,
        M::SlotCenters => I::SlotCenters,
        M::SlotOverall => I::SlotOverall,
        M::SlotArc => I::SlotArc,
    }
}

/// Icon of a constraint kind (constraint menu, lot K, K4, R-2157).
pub(super) fn constrain_icon(k: ConstrainKind) -> gustave_widgets::Icon {
    use gustave_widgets::Icon as I;
    match k {
        ConstrainKind::Horizontal => I::ConstrainHorizontal,
        ConstrainKind::Vertical => I::ConstrainVertical,
        ConstrainKind::Parallel => I::ConstrainParallel,
        ConstrainKind::Perpendicular => I::ConstrainPerpendicular,
        ConstrainKind::Equal => I::ConstrainEqual,
        ConstrainKind::Coincident => I::ConstrainCoincident,
        ConstrainKind::Tangent => I::ConstrainTangent,
        ConstrainKind::Midpoint => I::ConstrainMidpoint,
        ConstrainKind::Symmetric => I::ConstrainSymmetric,
        ConstrainKind::Fix => I::ConstrainFix,
    }
}

/// Status-bar hint of a construction mode: the clicks it expects.
pub(super) fn mode_hint(m: DrawMode) -> Msg {
    use DrawMode as M;
    match m {
        M::Point => Msg::HintPoint,
        M::LineTwoPoints => Msg::HintLine,
        M::LineMidpoint => Msg::HintLineMidpoint,
        M::RectCorners => Msg::HintRectangle,
        M::RectCenter => Msg::HintRectCenter,
        M::RectThreePoints => Msg::HintRectThreePoints,
        M::RectCenterThreePoints => Msg::HintRectCenterThreePoints,
        M::CircleCenter => Msg::HintCircle,
        M::CircleTwoPoints => Msg::HintCircleTwoPoints,
        M::CircleThreePoints => Msg::HintCircleThreePoints,
        M::ArcCenter => Msg::HintArc,
        M::ArcThreePoints => Msg::HintArc3,
        M::ArcTangent => Msg::HintArcTangent,
        M::PolygonInscribed => Msg::HintPolygon,
        M::PolygonCircumscribed => Msg::HintPolygonCircumscribed,
        M::PolygonEdge => Msg::HintPolygonEdge,
        M::SlotCenters => Msg::HintSlot,
        M::SlotOverall => Msg::HintSlotOverall,
        M::SlotArc => Msg::HintSlotArc,
    }
}

/// Parses the workspace value of [`MODES_KEY`]: `(tool, mode)` pairs, unknown ones
/// skipped (a preferences file of a later version).
pub(super) fn parse_modes(v: &str) -> Vec<(ToolKind, DrawMode)> {
    v.split(';')
        .filter_map(|pair| {
            let (tool, mode) = pair.split_once('=')?;
            let kind = ToolKind::from_id(tool.trim())?;
            Some((kind, DrawMode::from_id(kind, mode.trim())?))
        })
        .collect()
}

impl SketchEditor {
    /// Status-bar hint of the active tool in its current mode.
    pub(super) fn mode_aware_hint(&self) -> Msg {
        if self.sketcher.is_dragging() {
            return Msg::HintDragging;
        }
        match self.sketcher.tool_state() {
            Some(t) => mode_hint(t.mode()),
            None => tool_hint(None, false),
        }
    }

    /// `true` when the active tool has several construction modes.
    pub(super) fn has_modes(&self) -> bool {
        self.sketcher
            .tool_state()
            .is_some_and(|t| t.kind().modes().len() > 1)
    }

    /// Switches to the next construction mode of the active tool (key M). The fields of
    /// the step restart empty.
    pub(super) fn cycle_mode(&mut self) -> bool {
        let Some(next) = self.sketcher.tool_state().map(ToolState::next_mode) else {
            return false;
        };
        self.choose_mode(next)
    }

    /// Chooses the construction mode `mode` of the active tool (mode bar, key M).
    pub(super) fn choose_mode(&mut self, mode: DrawMode) -> bool {
        if !self.sketcher.set_mode(mode) {
            return false;
        }
        self.dyn_input = DynInput::default();
        true
    }

    /// Key M: next construction mode, unless a value is being typed. Returns `true` when
    /// the key was used (it then types nothing in the fields).
    pub(super) fn mode_key(&mut self, ui: &egui::Ui) -> bool {
        if !self.has_modes() || self.dyn_input.texts.iter().any(|t| !t.is_empty()) {
            return false;
        }
        let pressed = ui.input(|i| {
            i.key_pressed(Key::M) && !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command
        });
        pressed && self.cycle_mode()
    }

    /// Mode bar of the active tool, at the bottom of the canvas (only with several modes).
    pub(super) fn mode_bar(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let Some(t) = self.sketcher.tool_state() else {
            return;
        };
        let modes = t.kind().modes();
        if modes.len() < 2 {
            return;
        }
        let current = t.mode();
        let mut chosen = None;
        // À gauche de la colonne des notifications (lot J, J1, R-1910 : un toast cachait
        // « Tangent » au moment où il en parlait) : centrée dans la place qui reste, sinon
        // comme les autres barres du bas.
        let avail = rect.width() - TOAST_COLUMN_PX - 16.0;
        let (x, width) = if avail >= 320.0 {
            (rect.left() + 8.0 + avail / 2.0, avail - 16.0)
        } else {
            (rect.center().x, bottom_bar_width(rect))
        };
        egui::Area::new(egui::Id::unique("sk-mode-bar"))
            .order(egui::Order::Foreground)
            .constrain_to(rect)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(egui::pos2(x, rect.bottom() - 44.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.set_max_width(width);
                        ui.label(egui::RichText::new(Msg::SkModeLabel.text()).weak())
                            .on_hover_text(Msg::SkModeNext.text());
                        for m in modes {
                            if Button::new(mode_label(*m).text())
                                .icon(mode_icon(*m))
                                .selected(*m == current)
                                .tooltip(mode_hint(*m).text())
                                .height(24.0)
                                .show(ui)
                                .clicked()
                            {
                                chosen = Some(*m);
                            }
                        }
                        ui.label(egui::RichText::new("M").weak().small())
                            .on_hover_text(Msg::SkModeNext.text());
                    });
                });
            });
        if let Some(m) = chosen
            && self.choose_mode(m)
        {
            ui.ctx().request_repaint();
        }
    }

    /// Writes the last mode of each tool in the workspace state (preferences).
    pub fn save_modes(&self, workspace: &mut std::collections::BTreeMap<String, String>) {
        let v: Vec<String> = self
            .sketcher
            .modes()
            .iter()
            .map(|(k, m)| format!("{}={}", k.id(), m.id()))
            .collect();
        if v.is_empty() {
            workspace.remove(MODES_KEY);
        } else {
            workspace.insert(MODES_KEY.into(), v.join(";"));
        }
    }

    /// Restores the last mode of each tool from the workspace state.
    pub fn load_modes(&mut self, workspace: &std::collections::BTreeMap<String, String>) {
        if let Some(v) = workspace.get(MODES_KEY) {
            for (kind, mode) in parse_modes(v) {
                self.sketcher.remember_mode(kind, mode);
            }
        }
    }
}

#[cfg(test)]
mod tests_lot_k4 {
    use super::*;

    /// Lot K, K4 (R-2156, R-2157) : chaque mode d'un outil a sa propre icône, chaque
    /// contrainte aussi.
    #[test]
    fn modes_and_constraints_have_distinct_icons() {
        for kind in [
            ToolKind::Line,
            ToolKind::Rectangle,
            ToolKind::Circle,
            ToolKind::Arc,
            ToolKind::Polygon,
            ToolKind::Slot,
        ] {
            let icons: Vec<_> = kind.modes().iter().map(|m| mode_icon(*m)).collect();
            for (i, a) in icons.iter().enumerate() {
                assert!(!icons[i + 1..].contains(a), "{kind:?}: {icons:?}");
            }
        }
        let icons: Vec<_> = CONSTRAIN_KINDS
            .iter()
            .map(|(k, _)| constrain_icon(*k))
            .collect();
        for (i, a) in icons.iter().enumerate() {
            assert!(!icons[i + 1..].contains(a), "{icons:?}");
        }
    }
}
