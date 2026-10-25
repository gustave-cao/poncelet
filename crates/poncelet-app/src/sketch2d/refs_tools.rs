//! Éditeur d'esquisse, revue doc 19, lot 1b : esquisse active seule utilisable (R-103),
//! références de l'esquisse (origine, axes, arêtes de la face, R-102 / R-107), outils
//! Ajuster et Prolonger (R-109), bascule Construction (R-109), clavier capté par la saisie
//! dynamique (R-111), accrochage (grille non forcée, Alt pour suspendre, R-107).
//!
//! Module enfant de `sketch2d` : il complète `SketchEditor` sans alourdir le fichier
//! principal.

use super::*;
use gustave_canvas2d::transform::Bounds;
use poncelet_core::{Frame, SketchPlane};

/// Tool id of « Trim » (toolbar mode entry; handled by the sketch editor).
pub const TRIM_TOOL: &str = "trim";
/// Tool id of « Extend » (toolbar mode entry; handled by the sketch editor).
pub const EXTEND_TOOL: &str = "extend";

/// Frame of a sketch (its support, else the XY plane).
pub(super) fn frame_of(doc: &Document, name: &str) -> Option<Frame> {
    let o = doc.by_name(name)?;
    Some(
        poncelet_core::sketch_frame(doc, o.id).unwrap_or_else(|| Frame::base(SketchPlane::XY, 0.0)),
    )
}

/// Same sketch coordinates: same origin and axes (within a micrometre).
fn same_frame(a: &Frame, b: &Frame) -> bool {
    const TOL: f64 = 1e-6;
    (a.origin - b.origin).length() < TOL && (a.x - b.x).length() < TOL && (a.y - b.y).length() < TOL
}

/// Only the sketch being edited is usable (R-103): the sketches drawn in the same
/// coordinates stay visible, greyed and not pickable; the others (another plane) are
/// hidden — their local coordinates would overlap meaninglessly.
pub(super) fn decorate(doc: &Document, scenes: &mut [SketchScene], active: Option<&str>) {
    let Some(active) = active else {
        return;
    };
    let Some(fa) = frame_of(doc, active) else {
        return;
    };
    for s in scenes.iter_mut().filter(|s| s.name != active) {
        s.inactive = true;
        if !frame_of(doc, &s.name).is_some_and(|f| same_frame(&f, &fa)) {
            s.prims.clear();
            s.dims.clear();
            s.references.clear();
            s.axes.clear();
            s.bounds = Bounds::EMPTY;
        }
    }
}

impl SketchEditor {
    /// The workbench entered the sketch mode: the references of the edited sketch are
    /// brought up to date on the next frame (`design.sketch.references`, idempotent).
    pub fn on_enter(&mut self) {
        self.refs_pending = true;
    }

    /// Toggles construction mode (X, R-109).
    pub fn toggle_construction(&mut self) {
        let on = !self.sketcher.construction();
        self.sketcher.set_construction(on);
    }

    /// Toggles snapping to the grid (off by default: the grid shown is not forced, R-107).
    pub fn toggle_grid_snap(&mut self) {
        self.grid_snap = !self.grid_snap;
    }

    /// Construction mode of the drawing tools.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn construction(&self) -> bool {
        self.sketcher.construction()
    }

    /// `true` while a shape is in progress with dynamic input fields: printable keys
    /// and Tab go to the fields, not to the tool shortcuts of the shell (R-111).
    pub fn keyboard_captured(&self) -> bool {
        self.sketcher.tool_state().is_some_and(|t| !t.is_idle())
            && self.dyn_input.key.is_some()
            && !self.dyn_input.texts.is_empty()
    }

    /// Adds the missing references (origin, axes, edges of the support face) to the
    /// sketch being entered. Nothing is written when they are all there.
    pub(super) fn sync_references(&mut self, cx: &mut ViewportContext<'_>, sketch: Option<&str>) {
        if !std::mem::take(&mut self.refs_pending) {
            return;
        }
        let Some(name) = sketch else {
            return;
        };
        match cx.host.execute(
            "design.sketch.references",
            json!({ "sketch": name }),
            ExecOptions::default(),
        ) {
            Ok(_) => self.view.request_fit(),
            Err(e) => cx.toasts.push(
                ToastKind::Warning,
                gustave_shell::doc_view::op_failed("design.sketch.references", &e),
            ),
        }
    }

    /// Snapping settings: points, curves and inference within a pixel tolerance; the
    /// grid only when its snapping is on (shown ≠ snapped, R-107); Alt suspends every
    /// snap.
    pub(super) fn snap_for(&self, ui: &egui::Ui, opts: &RenderOptions) -> SnapSettings {
        let scale = self.view.transform.scale.max(1e-12);
        let free = ui.input(|i| i.modifiers.alt);
        SnapSettings {
            tolerance: PICK_TOLERANCE_PX as f64 * 1.4 / scale,
            grid: (self.grid_snap && !free).then(|| grid_spacing(scale, opts.min_grid_px).minor),
            points: !free,
            infer: !free,
            curves: !free,
        }
    }

    /// Trim or extend tool: a click on a curve cuts it between its neighbouring
    /// intersections (`sketch.trim`) or extends a line to the next curve
    /// (`sketch.extend`), one undo step.
    pub(super) fn trim_tool(
        &mut self,
        cx: &mut ViewportContext<'_>,
        base: &[SketchScene],
        r: &gustave_canvas2d::ViewResponse,
        extend: bool,
    ) {
        let (Some(Some(hit)), Some(at)) = (r.clicked, r.cursor_world) else {
            return;
        };
        let Some(scene) = base.get(hit.sketch).filter(|s| !s.inactive) else {
            return;
        };
        if scene.is_reference(hit.entity) {
            cx.toasts
                .push(ToastKind::Info, Msg::SkReferencesKept.text());
            return;
        }
        let op = if extend {
            "sketch.extend"
        } else {
            "sketch.trim"
        };
        let params = json!({"sketch": scene.name, "entity": hit.entity, "at": [at.0, at.1]});
        if let Err(e) = cx.host.execute(op, params, ExecOptions::default()) {
            // Verbe propre à l'outil et phrase rédigée depuis le code (R-1127).
            let msg = if extend {
                Msg::SkExtendFailed
            } else {
                Msg::SkTrimFailed
            };
            let text = gustave_shell::doc_view::op_error_text(&e);
            cx.toasts.push(ToastKind::Error, msg.fmt(&[&text]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(h: &mut DocumentHost, op: &str, p: serde_json::Value) {
        h.execute(op, p, ExecOptions::default())
            .unwrap_or_else(|e| panic!("{op}: {e}"));
    }

    /// R-103 : seule l'esquisse éditée est utilisable ; celles du même plan restent
    /// visibles en gris, celles d'un autre plan sont masquées.
    #[test]
    fn only_the_edited_sketch_is_usable() {
        let mut h = crate::demo::new_host(Document::new("t"));
        for (name, plane) in [("A", "XY"), ("B", "XY"), ("C", "XZ")] {
            run(
                &mut h,
                "design.sketch.create",
                json!({"name": name, "plane": plane}),
            );
            run(
                &mut h,
                "sketch.draw",
                json!({"sketch": name, "shape": {"line": {"start": [0, 0], "end": [10, 5]}}}),
            );
        }
        h.wait_idle();
        let mut scenes = sketch_scenes(h.doc());
        decorate(h.doc(), &mut scenes, Some("A"));
        let get = |n: &str| scenes.iter().find(|s| s.name == n).expect("scene");
        assert!(!get("A").inactive && !get("A").prims.is_empty());
        assert!(
            get("B").inactive && !get("B").prims.is_empty(),
            "same plane: greyed"
        );
        assert!(
            get("C").inactive && get("C").prims.is_empty(),
            "other plane: hidden"
        );
        // Without an edited sketch, nothing changes.
        let mut all = sketch_scenes(h.doc());
        decorate(h.doc(), &mut all, None);
        assert!(all.iter().all(|s| !s.inactive));
    }

    #[test]
    fn construction_and_grid_snap_toggles() {
        let mut ed = SketchEditor::default();
        assert!(!ed.construction() && !ed.grid_snap);
        ed.toggle_construction();
        ed.toggle_grid_snap();
        assert!(ed.construction() && ed.grid_snap);
        // Kept across tools.
        ed.sync_tool(Some("circle"));
        assert!(ed.construction());
        assert!(!ed.keyboard_captured(), "nothing in progress");
    }
}
