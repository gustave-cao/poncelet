//! 2D sketch mode of Poncelet: every sketch of the document in the 2D canvas, with the
//! mouse sketching tools (point, polyline, rectangle, circle, arc), snapping, ghost
//! preview and live dragging of points.
//!
//! La vue n'est qu'un client du registre : le contrôleur [`Sketcher`] prévisualise chaque
//! tracé par `DocumentHost::preview` (aperçu à blanc, rien n'est appliqué ni écrit) et le
//! valide par `DocumentHost::execute` (`sketch.draw`, `sketch.drag_point`), une transaction
//! par entité ou par glisser.

use egui::Key;
use gustave_api::{ExecOptions, ExecResult, OpError};
use gustave_canvas2d::display::{Highlight, status_color};
use gustave_canvas2d::grid::grid_spacing;
use gustave_canvas2d::scene::Geom;
use gustave_canvas2d::view::PICK_TOLERANCE_PX;
use gustave_canvas2d::{
    ConstraintGlyph, ConstraintStatus, GlyphKind, Hit, RenderOptions, SketchScene, SketchView,
    SnapMarker, SnapMarkerKind, ToolOverlay, ViewOverlay, sketch_scenes,
};
use gustave_document::Document;
use gustave_math::Point2;
use gustave_shell::{DocumentHost, PreviewKind, Selection, ViewportContext};
use gustave_sketch::Constraint;
use gustave_sketch_tools::{
    FinishedPreview, Ghost, OpClient, PointRole, PreviewRequest, SketchContext, Sketcher, SnapKind,
    SnapSettings, ToolKind,
};
use gustave_widgets::Msg;
use gustave_widgets::toast::ToastKind;

/// [`OpClient`] over the shell's document host (origin `gui`, audit, undo).
pub struct HostClient<'a>(pub &'a mut DocumentHost);

impl OpClient for HostClient<'_> {
    fn doc(&self) -> &Document {
        self.0.doc()
    }

    fn execute(&mut self, op: &str, params: serde_json::Value) -> Result<ExecResult, OpError> {
        self.0.execute(op, params, ExecOptions::default())
    }

    fn preview(
        &mut self,
        op: &str,
        params: serde_json::Value,
    ) -> Result<(ExecResult, Document), OpError> {
        self.0.preview_interactive(op, params)
    }

    // Aperçus calculés par le worker de l'hôte (« le dernier gagne ») : le glisser et les
    // fantômes des outils ne bloquent jamais l'interface.
    fn request_preview(&mut self, op: &str, params: serde_json::Value) -> PreviewRequest {
        PreviewRequest::Pending(self.0.request_preview(op, params, PreviewKind::Interactive))
    }

    fn finished_preview(&self, since: u64) -> Option<FinishedPreview> {
        let o = self.0.preview_outcome()?;
        if o.request < since {
            return None;
        }
        let result = match &o.result {
            Ok((r, Some(doc))) => Ok((r.clone(), doc.clone())),
            Ok((_, None)) => Err(OpError::Failed("no resulting document".into())),
            Err(e) => Err(e.clone()),
        };
        Some(FinishedPreview {
            request: o.request,
            op: o.op.clone(),
            params: o.params.clone(),
            result,
        })
    }

    fn cancel_preview(&mut self) {
        self.0.cancel_preview();
    }

    fn submit(
        &mut self,
        op: &str,
        params: serde_json::Value,
    ) -> Option<Result<ExecResult, OpError>> {
        // Validation du glisser : file du worker, échec signalé par le shell.
        self.0.submit(op, params, ExecOptions::default());
        None
    }
}

/// Scripted tool session for documentation captures (`--show draw:<tool>:x,y;x,y;…`): every
/// position but the last is a click, the last one is where the cursor rests.
#[derive(Debug, Clone, PartialEq)]
struct Script {
    tool: ToolKind,
    points: Vec<Point2>,
}

impl Script {
    fn parse(spec: &str) -> Option<Script> {
        let rest = spec.strip_prefix("draw:")?;
        let (tool, pts) = rest.split_once(':')?;
        let tool = ToolKind::from_id(tool)?;
        let points = pts
            .split(';')
            .map(|p| {
                let (x, y) = p.split_once(',')?;
                Some(Point2::new(x.trim().parse().ok()?, y.trim().parse().ok()?))
            })
            .collect::<Option<Vec<_>>>()?;
        (!points.is_empty()).then_some(Script { tool, points })
    }
}

/// State of the 2D sketch editor.
#[derive(Default)]
pub struct SketchEditor {
    view: SketchView,
    cache: Option<(u64, Vec<SketchScene>)>,
    sketcher: Sketcher,
    /// Scenes of the ghost document, keyed by the previewed request.
    ghost_scenes: Option<(serde_json::Value, Vec<SketchScene>)>,
    script: Option<Script>,
    /// Cursor kept by a script (no real pointer in captures).
    scripted_cursor: Option<Point2>,
}

fn status_label(s: ConstraintStatus) -> String {
    match s {
        ConstraintStatus::Fully => Msg::FullyConstrained.text().into(),
        ConstraintStatus::Under(dof) => Msg::UnderConstrained.fmt(&[&dof]),
        ConstraintStatus::Over => Msg::OverConstrained.text().into(),
        ConstraintStatus::Error => Msg::StateError.text().into(),
    }
}

fn tool_hint(tool: Option<ToolKind>, dragging: bool) -> Msg {
    if dragging {
        return Msg::HintDragging;
    }
    match tool {
        None => Msg::HintSelect,
        Some(ToolKind::Point) => Msg::HintPoint,
        Some(ToolKind::Line) => Msg::HintLine,
        Some(ToolKind::Rectangle) => Msg::HintRectangle,
        Some(ToolKind::Circle) => Msg::HintCircle,
        Some(ToolKind::Arc) => Msg::HintArc,
    }
}

fn p2((x, y): (f64, f64)) -> Point2 {
    Point2::new(x, y)
}

/// Ghost prims and constraint glyphs of a preview, for the tool overlay.
fn ghost_overlay(ghost: &Ghost, scenes: &[SketchScene], o: &mut ToolOverlay) {
    let Some(scene) = scenes.iter().find(|s| s.name == ghost.sketch) else {
        return;
    };
    o.ghost = scene
        .prims
        .iter()
        .filter(|p| ghost.new_entities.contains(&p.entity))
        .cloned()
        .collect();
    let point = |id: u32| {
        scene.prims.iter().find_map(|p| match p.geom {
            Geom::Point(q) if p.entity == id => Some(q),
            _ => None,
        })
    };
    let line_mid = |id: u32| {
        scene.prims.iter().find_map(|p| match p.geom {
            Geom::Line(a, b) if p.entity == id => Some(a.midpoint(b)),
            _ => None,
        })
    };
    // Rectangles: show only the inferred constraints that tie the new entity to the
    // existing geometry and the alignment of single lines, not the internal ones.
    let single = o
        .ghost
        .iter()
        .filter(|p| matches!(p.geom, Geom::Line(..)))
        .count()
        <= 1;
    for (_, c) in &ghost.new_constraints {
        let glyph = match *c {
            Constraint::Horizontal { line } if single => {
                line_mid(line.0.0).map(|at| ConstraintGlyph {
                    at,
                    kind: GlyphKind::Horizontal,
                })
            }
            Constraint::Vertical { line } if single => {
                line_mid(line.0.0).map(|at| ConstraintGlyph {
                    at,
                    kind: GlyphKind::Vertical,
                })
            }
            Constraint::Coincident { a, b }
                if !(ghost.new_entities.contains(&a.0.0)
                    && ghost.new_entities.contains(&b.0.0)) =>
            {
                point(a.0.0).map(|at| ConstraintGlyph {
                    at,
                    kind: GlyphKind::Coincident,
                })
            }
            _ => None,
        };
        o.glyphs.extend(glyph);
    }
}

impl SketchEditor {
    /// Active sketch: the selected one, else the first one.
    fn active_sketch(scenes: &[SketchScene], selection: &Selection) -> Option<String> {
        selection
            .object
            .as_ref()
            .and_then(|id| scenes.iter().find(|s| s.object_id == *id))
            .or_else(|| scenes.first())
            .map(|s| s.name.clone())
    }

    fn snap_settings(&self, show_grid: bool, opts: &RenderOptions) -> SnapSettings {
        let scale = self.view.transform.scale.max(1e-12);
        SnapSettings {
            tolerance: PICK_TOLERANCE_PX as f64 * 1.4 / scale,
            grid: show_grid.then(|| grid_spacing(scale, opts.min_grid_px).minor),
            ..SnapSettings::default()
        }
    }

    fn sync_tool(&mut self, active: Option<&'static str>) {
        let wanted = active.and_then(ToolKind::from_id);
        if wanted != self.sketcher.tool() {
            self.sketcher.set_tool(wanted);
        }
    }

    /// Runs one click of the active tool and reports the outcome.
    fn tool_click(&mut self, cx: &mut ViewportContext<'_>, sk: &SketchContext, at: Point2) {
        let mut client = HostClient(cx.host);
        match self.sketcher.clicked(&mut client, sk, at) {
            Ok(ev) => {
                if let Some(name) = ev.created_sketch {
                    cx.toasts
                        .push(ToastKind::Info, Msg::SketchCreated.fmt(&[&name]));
                    if let Some(o) = cx.host.doc().by_name(&name) {
                        *cx.selection = Selection {
                            object: Some(o.id.to_string()),
                            entity: None,
                        };
                    }
                }
            }
            Err(e) => cx.toasts.push(ToastKind::Error, Msg::DrawFailed.fmt(&[&e])),
        }
    }
}

impl SketchEditor {
    /// Scripted tool session (`draw:<tool>:x,y;…`); returns `true` if `spec` is one.
    pub fn initial(&mut self, spec: &str) -> bool {
        match Script::parse(spec) {
            Some(s) => {
                self.script = Some(s);
                true
            }
            None => false,
        }
    }

    /// Draws the sketches and runs the sketching tools.
    pub fn show(&mut self, ui: &mut egui::Ui, cx: &mut ViewportContext<'_>) {
        if let Some(script) = &self.script {
            *cx.active_tool = Some(script.tool.id());
        }
        self.sync_tool(*cx.active_tool);
        // Aperçus terminés par le worker depuis l'image précédente.
        self.sketcher.poll(&HostClient(&mut *cx.host));
        if self.cache.as_ref().is_none_or(|(r, _)| *r != cx.revision) {
            let had = self.cache.as_ref().is_some_and(|(_, s)| !s.is_empty());
            let scenes = sketch_scenes(cx.host.doc());
            if !had && !scenes.is_empty() {
                self.view.request_fit();
            }
            self.cache = Some((cx.revision, scenes));
        }
        if cx.fit_requested {
            self.view.request_fit();
        }
        let opts = RenderOptions {
            grid: cx.prefs.show_grid,
            dimensions: cx.prefs.show_dimensions,
            ..RenderOptions::default()
        };

        // While dragging, the whole sketch is drawn from the live (dry-run) solution.
        let drag_scenes = self
            .sketcher
            .is_dragging()
            .then(|| self.ghost_scenes.as_ref().map(|g| g.1.clone()))
            .flatten();
        let base: Vec<SketchScene> = match drag_scenes {
            Some(s) => s,
            None => self.cache.as_ref().map(|c| c.1.clone()).unwrap_or_default(),
        };
        let frame = self.view.interact(ui, &base);
        let r = frame.response.clone();
        let sketch = Self::active_sketch(&base, cx.selection);
        let sk = SketchContext {
            sketch,
            snap: self.snap_settings(cx.prefs.show_grid, &opts),
        };
        let typing = ui.ctx().memory(|m| m.focused().is_some());
        let esc = !typing && ui.input(|i| i.key_pressed(Key::Escape));

        // Scripted session (documentation captures).
        if let Some(script) = self.script.take() {
            let (clicks, rest) = script.points.split_at(script.points.len() - 1);
            for at in clicks {
                self.tool_click(cx, &sk_for(cx, &sk), *at);
            }
            self.scripted_cursor = rest.first().copied();
        }
        let sk = sk_for(cx, &sk);

        if esc || r.secondary_clicked {
            if self.sketcher.finish() && self.sketcher.tool().is_none() {
                *cx.active_tool = None;
            }
            self.scripted_cursor = None;
        }
        // A scripted cursor wins until the real pointer moves.
        if ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
            self.scripted_cursor = None;
        }
        let cursor = self.scripted_cursor.or(r.cursor_world.map(p2));
        if self.sketcher.tool().is_some() {
            if r.hovered_ui {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            match cursor {
                Some(c) => self
                    .sketcher
                    .pointer_moved(&mut HostClient(cx.host), &sk, c),
                None => self.sketcher.pointer_left(),
            }
            // A click, or press-drag-release: the press counts as a click and the release as
            // the next one, but only while an entity is in progress (a point is not
            // duplicated on release).
            if let Some(at) = r.clicked.and(r.cursor_world).map(p2) {
                self.tool_click(cx, &sk, at);
            }
            if let Some((w, _)) = r.drag_started {
                self.tool_click(cx, &sk, p2(w));
            }
            if let Some(w) = r.drag_stopped
                && self.sketcher.tool_state().is_some_and(|t| !t.is_idle())
            {
                self.tool_click(cx, &sk, p2(w));
            }
        } else {
            if let Some((_, Some(hit))) = r.drag_started
                && let Some(scene) = base.get(hit.sketch)
            {
                let name = scene.name.clone();
                self.sketcher
                    .begin_drag(&HostClient(cx.host), &name, hit.entity);
            }
            if self.sketcher.is_dragging() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if let Some(c) = r.cursor_world.map(p2) {
                    self.sketcher
                        .pointer_moved(&mut HostClient(cx.host), &sk, c);
                }
                if r.drag_stopped.is_some()
                    && let Err(e) = self.sketcher.end_drag(&mut HostClient(cx.host))
                {
                    cx.toasts.push(ToastKind::Error, Msg::DragFailed.fmt(&[&e]));
                }
            }
            if let Some(click) = r.clicked {
                *cx.selection = match click {
                    Some(hit) => Selection {
                        object: Some(base[hit.sketch].object_id.clone()),
                        entity: Some(hit.entity),
                    },
                    None => Selection::default(),
                };
            }
        }

        // Ghost scenes (rebuilt only when the previewed request changes).
        match self.sketcher.ghost() {
            Some(g) => {
                if self
                    .ghost_scenes
                    .as_ref()
                    .is_none_or(|(k, _)| *k != g.params)
                {
                    self.ghost_scenes = Some((g.params.clone(), sketch_scenes(&g.doc)));
                }
            }
            None => self.ghost_scenes = None,
        }

        // Refresh the scene cache if an operation ran this frame.
        if self
            .cache
            .as_ref()
            .is_none_or(|(rev, _)| *rev != cx.host.revision())
        {
            self.cache = Some((cx.host.revision(), sketch_scenes(cx.host.doc())));
        }
        let scenes: Vec<SketchScene> = match (&self.ghost_scenes, self.sketcher.is_dragging()) {
            (Some((_, g)), true) => g.clone(),
            _ => self.cache.as_ref().map(|c| c.1.clone()).unwrap_or_default(),
        };

        // Tool overlay: ghost, inferred constraints, snap marker, guide.
        let mut tools = ToolOverlay::default();
        if let (Some(g), Some((_, gs))) = (self.sketcher.ghost(), &self.ghost_scenes)
            && g.op == "sketch.draw"
        {
            ghost_overlay(g, gs, &mut tools);
        }
        if let Some(h) = self.sketcher.hover() {
            tools.snap = match h.kind {
                SnapKind::Point { role, .. } => Some(SnapMarker {
                    at: h.at,
                    kind: match role {
                        PointRole::Endpoint => SnapMarkerKind::Endpoint,
                        PointRole::Center => SnapMarkerKind::Center,
                        PointRole::Free => SnapMarkerKind::Point,
                    },
                }),
                SnapKind::Grid => Some(SnapMarker {
                    at: h.at,
                    kind: SnapMarkerKind::Grid,
                }),
                SnapKind::Free => None,
            };
            if h.inference.is_some()
                && let Some(anchor) = self.sketcher.tool_state().and_then(|t| t.anchor())
            {
                tools.guide = Some((anchor, h.at));
            }
            if let Some(e) = self.sketcher.error() {
                tools.message = Some((h.at, e.to_string()));
            }
        }
        if let Some(t) = self.sketcher.tool_state() {
            tools.placed = t.placed().iter().map(|p| p.at).collect();
        }

        let selected_sketch = cx
            .selection
            .object
            .as_ref()
            .and_then(|id| scenes.iter().position(|s| s.object_id == *id));
        let selected = selected_sketch.and_then(|i| {
            cx.selection.entity.map(|e| Hit {
                sketch: i,
                entity: e,
            })
        });
        let chip_scene = selected_sketch.or((!scenes.is_empty()).then_some(0));
        let tool_active = self.sketcher.tool().is_some() || self.sketcher.is_dragging();
        // In selection mode, hovering a point explains that it can be dragged.
        let hovering_point = r.hovered.is_some_and(|h| {
            base.get(h.sketch).is_some_and(|s| {
                s.prims
                    .iter()
                    .any(|p| p.entity == h.entity && matches!(p.geom, Geom::Point(_)))
            })
        });
        let overlay = ViewOverlay {
            chip: chip_scene.map(|i| {
                let s = &scenes[i];
                (
                    format!("{} · {}", s.name, status_label(s.status)),
                    status_color(&cx.theme.viewport, s.status),
                )
            }),
            hint: Some(if tool_active || hovering_point {
                tool_hint(self.sketcher.tool(), self.sketcher.is_dragging())
                    .text()
                    .into()
            } else {
                Msg::ViewportHint.text().into()
            }),
            empty: (scenes.is_empty() && !tool_active).then(|| {
                (
                    Msg::ViewportEmpty.text().to_string(),
                    Msg::ViewportEmptyHint.text().to_string(),
                )
            }),
            coordinates: true,
        };
        let highlight = Highlight {
            hovered: None,
            selected,
            selected_sketch,
        };
        self.view.paint(
            ui, &frame, &scenes, cx.theme, &opts, highlight, &overlay, &tools,
        );
        if self.sketcher.is_dragging() || self.scripted_cursor.is_some() {
            ui.ctx().request_repaint();
        }
    }
}

/// The sketch context, updated with the selection (a sketch may have just been created).
fn sk_for(cx: &ViewportContext<'_>, sk: &SketchContext) -> SketchContext {
    let selected = cx
        .selection
        .object
        .as_ref()
        .and_then(|id| cx.host.doc().objects().find(|o| o.id.to_string() == *id))
        .filter(|o| o.kind == "sketch.sketch")
        .map(|o| o.name.clone());
    SketchContext {
        sketch: selected.or_else(|| sk.sketch.clone()),
        snap: sk.snap,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput, Rect, pos2, vec2};
    use gustave_shell::Preferences;
    use gustave_widgets::toast::Toasts;

    /// Headless harness: the workbench in an egui context without window, driven with
    /// synthetic pointer and keyboard events, on a real document host.
    struct Harness {
        ctx: egui::Context,
        wb: SketchEditor,
        host: DocumentHost,
        selection: Selection,
        tool: Option<&'static str>,
        toasts: Toasts,
        prefs: Preferences,
    }

    impl Harness {
        fn new(tool: Option<&'static str>) -> Harness {
            let ctx = egui::Context::default();
            gustave_widgets::style::install(&ctx, gustave_design_tokens::ThemeKind::Light);
            Harness {
                ctx,
                wb: SketchEditor::default(),
                host: crate::demo::new_host(Document::new("t")),
                selection: Selection::default(),
                tool,
                toasts: Toasts::default(),
                prefs: Preferences::default(),
            }
        }

        fn frame(&mut self, events: Vec<Event>) {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
                events,
                ..RawInput::default()
            };
            let theme = gustave_design_tokens::Theme::light();
            let Harness {
                ctx,
                wb,
                host,
                selection,
                tool,
                toasts,
                prefs,
            } = self;
            let mut out = ctx.run_ui(input, |ui| {
                egui::CentralPanel::no_frame().show(ui, |ui| {
                    let mut cx = ViewportContext {
                        revision: host.revision(),
                        theme: &theme,
                        prefs,
                        selection,
                        fit_requested: false,
                        active_tool: tool,
                        host,
                        toasts,
                        dialog: None,
                        requests: &mut Vec::new(),
                        commands: &[],
                    };
                    wb.show(ui, &mut cx);
                });
            });
            out.textures_delta.clear();
            // Aperçus et validations tournent sur le worker de l'hôte : on attend qu'il ait
            // fini, puis on relève l'aperçu comme le ferait l'image suivante.
            host.wait_idle();
            wb.sketcher.poll(&HostClient(host));
        }

        fn button(&mut self, at: egui::Pos2, button: PointerButton, pressed: bool) {
            self.frame(vec![Event::PointerButton {
                pos: at,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }

        fn click(&mut self, at: egui::Pos2, button: PointerButton) {
            self.frame(vec![Event::PointerMoved(at)]);
            self.button(at, button, true);
            self.button(at, button, false);
        }

        fn key(&mut self, key: Key) {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }

        fn sketch(&self) -> gustave_sketch::Sketch {
            gustave_sketch_tools::sketch_of(self.host.doc(), "Sketch1").expect("sketch")
        }

        fn screen(&self, x: f64, y: f64) -> egui::Pos2 {
            let p = self.wb.view.transform.to_screen(Point2::new(x, y));
            pos2(p.x, p.y)
        }
    }

    fn kinds(s: &gustave_sketch::Sketch) -> Vec<String> {
        s.constraints()
            .map(|(_, c)| c.kind_name().to_string())
            .collect()
    }

    #[test]
    fn mouse_draws_a_polyline_with_inferred_constraints_then_drags_a_point() {
        let mut h = Harness::new(Some("line"));
        h.frame(Vec::new());
        // First click creates the sketch and places the start.
        let a = h.screen(0.0, 0.0);
        h.click(a, PointerButton::Primary);
        assert_eq!(h.host.doc().undo_labels(), ["Create Sketch1"]);
        assert!(h.selection.object.is_some(), "new sketch selected");
        // Hovering 40 mm to the right, slightly off: ghost (dry run) of a horizontal line.
        let b = h.screen(40.0, 0.4);
        h.frame(vec![Event::PointerMoved(b)]);
        let ghost = h.wb.sketcher.ghost().expect("ghost preview");
        assert!(
            ghost
                .new_constraints
                .iter()
                .any(|(_, c)| matches!(c, Constraint::Horizontal { .. }))
        );
        assert_eq!(h.sketch().entities().count(), 0, "nothing applied yet");
        h.click(b, PointerButton::Primary);
        // Then up: vertical, chained (coincident) to the previous end.
        let c = h.screen(40.3, 25.0);
        h.click(c, PointerButton::Primary);
        // Right click ends the polyline; the tool stays active.
        h.click(c, PointerButton::Secondary);
        assert_eq!(h.tool, Some("line"));
        let s = h.sketch();
        assert_eq!(s.entities().count(), 6, "2 lines + 4 points");
        assert_eq!(kinds(&s), ["horizontal", "vertical", "coincident"]);
        assert_eq!(
            h.host.doc().undo_labels(),
            [
                "Create Sketch1",
                "Draw line (Sketch1)",
                "Draw line (Sketch1)"
            ]
        );
        // Esc with nothing in progress leaves the tool (back to selection).
        h.key(Key::Escape);
        assert_eq!(h.tool, None);

        // Drag the free end of the vertical line: live preview, one transaction on release.
        let end = h.screen(40.0, 25.0);
        let to = h.screen(55.0, 30.0);
        h.frame(vec![Event::PointerMoved(end)]);
        h.button(end, PointerButton::Primary, true);
        let mid = pos2((end.x + to.x) / 2.0, (end.y + to.y) / 2.0);
        h.frame(vec![Event::PointerMoved(mid)]);
        h.frame(vec![Event::PointerMoved(to)]);
        assert!(h.wb.sketcher.is_dragging());
        assert_eq!(
            h.host.doc().undo_labels().len(),
            3,
            "nothing applied while dragging"
        );
        h.button(to, PointerButton::Primary, false);
        assert!(!h.wb.sketcher.is_dragging());
        let labels = h.host.doc().undo_labels();
        assert_eq!(labels.len(), 4);
        assert!(labels[3].starts_with("Drag point"), "{labels:?}");
        // Constraints still hold: the vertical line moved as a whole to x ≈ 55.
        let s = h.sketch();
        let lines: Vec<_> = s
            .entities()
            .filter_map(|(id, _)| s.line(gustave_sketch::LineId(id)).ok())
            .collect();
        let (v0, v1) = lines[1];
        assert!((v0.x - v1.x).abs() < 1e-6, "still vertical");
        assert!(
            (v1.x - 55.0).abs() < 0.5 && (v1.y - 30.0).abs() < 0.5,
            "{v1:?}"
        );

        // Undo reverts the drag in one step.
        h.host.undo().expect("undo");
        let s = h.sketch();
        let (_, v1) = s
            .entities()
            .filter_map(|(id, _)| s.line(gustave_sketch::LineId(id)).ok())
            .nth(1)
            .expect("line");
        assert!((v1.x - 40.0).abs() < 1e-6 && (v1.y - 25.0).abs() < 1e-6);
    }

    #[test]
    fn scripted_session_shows_a_ghost() {
        let mut h = Harness::new(None);
        assert!(h.wb.initial("draw:rectangle:0,0;30,20"));
        h.frame(Vec::new());
        assert_eq!(h.tool, Some("rectangle"));
        h.frame(Vec::new());
        let g = h.wb.sketcher.ghost().expect("ghost");
        assert_eq!(g.op, "sketch.draw");
        assert_eq!(g.new_entities.len(), 12, "4 lines + 8 points");
        // Only the sketch creation is applied.
        assert_eq!(h.host.doc().undo_labels(), ["Create Sketch1"]);
    }

    #[test]
    fn script_parsing() {
        let s = Script::parse("draw:line:0,0;10, 5;20,5").expect("script");
        assert_eq!(s.tool, ToolKind::Line);
        assert_eq!(s.points.len(), 3);
        assert_eq!(s.points[1], Point2::new(10.0, 5.0));
        assert!(Script::parse("draw:spline:0,0").is_none());
        assert!(Script::parse("draw:line:0,a").is_none());
        assert!(Script::parse("palette").is_none());
    }
}
