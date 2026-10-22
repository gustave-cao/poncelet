//! Poncelet's workbench: the 3D view of the bodies (default mode) and the 2D sketch
//! editor, the construction tree with its rollback bar, the repair assistant of the
//! properties panel, and the pre-fill of the design operations from the 3D selection.
//!
//! Modes (choix de conception) : la vue 3D montre les corps (maillages du cache de
//! formes du cœur) et les esquisses **sur leur plan** — une esquisse libre toujours,
//! une esquisse consommée par une fonction seulement quand elle est sélectionnée.
//! « Entrer » dans une esquisse (double-clic dans l'arbre, bouton « Modifier
//! l'esquisse », ou choix d'un outil de tracé) bascule dans l'éditeur 2D existant, le
//! plan de l'esquisse face à l'écran ; le bouton « Vue 3D » revient au modèle. La
//! sélection 3D (faces et arêtes, noms persistants `TopoId`) pré-remplit les opérations
//! `design.fillet` / `design.chamfer` (cible, `edges`, `faces`) et alimente le dialogue
//! ouvert : chaque clic met à jour ses paramètres et relance l'aperçu à blanc, dont le
//! résultat s'affiche en fantôme.

use crate::model::{
    BodyView, FeatureRow, MeshCache, RowState, bar_index, body_of_feature, body_views,
    feature_rows, ghost_bodies, part_views, rollback_params, sketch_lines,
};
use crate::present::PonceletPresenter;
use crate::sketch2d::SketchEditor;
use crate::tree::{FeatureTree, ParamRow};
use egui::{Align, Align2, FontId, Layout, Rect, UiBuilder, pos2, vec2};
use gustave_api::ExecOptions;
use gustave_design_tokens::typography;
use gustave_document::{Document, ObjectId};
use gustave_shell::doc_view::value_text;
use gustave_shell::{ObjectPresenter, Selection, ShellRequest, ViewportContext, Workbench};
use gustave_viewport::{
    CubeLabels, Element, Highlight, ItemStyle, Pick, Projection, Scene, SceneItem, StandardView,
    ViewStyle, Viewport3d,
};
use gustave_widgets::controls::{self, Button};
use gustave_widgets::toast::ToastKind;
use gustave_widgets::{Icon, Msg};
use serde_json::{Value as Json, json};

/// What the central area shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// 3D view of the part (default).
    #[default]
    Model,
    /// 2D sketch editor.
    Sketch,
}

/// Kind of a picked element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickedKind {
    /// A face.
    Face,
    /// An edge.
    Edge,
}

/// An element picked in the 3D view, by persistent name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picked {
    /// Body name.
    pub body: String,
    /// Face or edge.
    pub kind: PickedKind,
    /// Persistent name (`Plaque/end`, `Plaque/end & Plaque/side[2:5]`).
    pub name: String,
}

/// A step of a scripted 3D session (`--show 3d:…`, documentation captures).
#[derive(Debug, Clone, PartialEq)]
enum Cmd {
    View(StandardView),
    Ortho,
    Pick(String),
    Rollback(String),
    Sketch(String),
    Op(String, Json),
}

fn parse_script(spec: &str) -> Option<Vec<Cmd>> {
    let rest = spec.strip_prefix("3d:")?;
    rest.split(';')
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(|c| {
            let (k, v) = c.split_once('=').unwrap_or((c, ""));
            Some(match k {
                "view" => Cmd::View(StandardView::from_id(v)?),
                "ortho" => Cmd::Ortho,
                "pick" => Cmd::Pick(v.to_string()),
                "rollback" => Cmd::Rollback(v.to_string()),
                "sketch" => Cmd::Sketch(v.to_string()),
                "op" => match v.find('{') {
                    Some(i) => Cmd::Op(v[..i].to_string(), serde_json::from_str(&v[i..]).ok()?),
                    None => Cmd::Op(v.to_string(), json!({})),
                },
                _ => return None,
            })
        })
        .collect()
}

/// Poncelet's workbench.
#[derive(Default)]
pub struct PonceletWorkbench {
    mode: Mode,
    sketch: SketchEditor,
    view: Viewport3d,
    meshes: MeshCache,
    bodies: Option<(u64, Vec<BodyView>)>,
    /// Ghost of the open dialog's preview: (preview document address, bodies, replaced).
    ghost: Option<(usize, Vec<BodyView>, Vec<String>)>,
    picks: Vec<Picked>,
    tree: FeatureTree,
    /// `design.repair.list` of the selected feature: (revision, feature, result).
    repair: Option<(u64, ObjectId, Json)>,
    selection: Selection,
    script: Option<Vec<Cmd>>,
}

fn rgba(c: gustave_design_tokens::Rgba) -> [u8; 4] {
    [c.r, c.g, c.b, c.a]
}

// Accessors used by the headless sessions (tests).
#[cfg_attr(not(test), allow(dead_code))]
impl PonceletWorkbench {
    /// Elements picked in the 3D view.
    pub fn picks(&self) -> &[Picked] {
        &self.picks
    }

    /// The construction tree widget.
    pub fn tree(&self) -> &FeatureTree {
        &self.tree
    }

    /// The 3D viewport (camera, renderer).
    pub fn view(&self) -> &Viewport3d {
        &self.view
    }

    /// Bodies shown at the last frame.
    pub fn bodies(&self) -> &[BodyView] {
        self.bodies.as_ref().map(|b| b.1.as_slice()).unwrap_or(&[])
    }

    /// Ghost bodies shown at the last frame (dry run of the open dialog).
    pub fn ghosts(&self) -> &[BodyView] {
        self.ghost.as_ref().map(|g| g.1.as_slice()).unwrap_or(&[])
    }

    /// Bodies of the current document: the meshes computed by the host's worker, or (host
    /// without the Poncelet view builder) computed here.
    fn refresh_bodies(&mut self, host: &gustave_shell::DocumentHost) {
        let revision = host.revision();
        if self.bodies.as_ref().is_none_or(|(r, _)| *r != revision) {
            let bodies = match part_views(host.views()) {
                Some(v) => v.bodies.clone(),
                None => body_views(host.doc(), &mut self.meshes),
            };
            self.bodies = Some((revision, bodies));
        }
    }

    /// Parameters of a fillet/chamfer from the picks (first picked body only).
    fn pick_params(&self) -> Option<Json> {
        let body = &self.picks.first()?.body;
        let of = |k: PickedKind| -> Vec<&str> {
            self.picks
                .iter()
                .filter(|p| &p.body == body && p.kind == k)
                .map(|p| p.name.as_str())
                .collect()
        };
        Some(json!({"target": body, "edges": of(PickedKind::Edge), "faces": of(PickedKind::Face)}))
    }

    /// Finds an element by name in the shown bodies.
    fn find_element(&self, name: &str) -> Option<Picked> {
        self.bodies().iter().find_map(|b| {
            let kind = if b.mesh.face_index(name).is_some() {
                PickedKind::Face
            } else if b.mesh.edge_index(name).is_some() {
                PickedKind::Edge
            } else {
                return None;
            };
            Some(Picked {
                body: b.name.clone(),
                kind,
                name: name.to_string(),
            })
        })
    }

    fn select_body_tip(&self, cx: &mut ViewportContext<'_>, body: &str) {
        if let Some(b) = self.bodies().iter().find(|b| b.name == body) {
            *cx.selection = Selection {
                object: Some(b.tip.to_string()),
                entity: None,
            };
        }
    }

    /// Moves the rollback bar so that `k` rows of the tree stay above it.
    fn move_bar(&mut self, cx: &mut ViewportContext<'_>, k: usize) {
        let Some(params) = rollback_params(cx.host.doc(), k) else {
            return;
        };
        let rows = feature_rows(cx.host.doc());
        let label = match k.min(rows.len()) {
            k if k == rows.len() => Msg::RollForward.text().to_string(),
            0 => Msg::RollbackStart.text().to_string(),
            k => rows[k - 1].name.clone(),
        };
        match cx
            .host
            .execute("core.rollback.set", params, ExecOptions::default())
        {
            Ok(_) => cx
                .toasts
                .push(ToastKind::Info, Msg::RollbackApplied.fmt(&[&label])),
            Err(e) => cx.toasts.push(
                ToastKind::Error,
                Msg::OpFailed.fmt(&[&Msg::RollbackBar.text(), &e]),
            ),
        }
    }

    fn run_script(&mut self, cx: &mut ViewportContext<'_>, cmds: Vec<Cmd>) {
        // Document changes first, then the view.
        for c in &cmds {
            if let Cmd::Rollback(name) = c {
                let rows = feature_rows(cx.host.doc());
                let k = if name == "start" {
                    0
                } else {
                    rows.iter()
                        .position(|r| &r.name == name)
                        .map_or(rows.len(), |i| i + 1)
                };
                self.move_bar(cx, k);
            }
        }
        self.refresh_bodies(cx.host);
        for c in cmds {
            match c {
                Cmd::View(v) => self.view.set_view(v),
                Cmd::Ortho => self.view.camera.projection = Projection::Orthographic,
                Cmd::Pick(name) => {
                    if let Some(p) = self.find_element(&name) {
                        let body = p.body.clone();
                        self.picks.push(p);
                        self.select_body_tip(cx, &body);
                    } else {
                        cx.toasts.push(ToastKind::Warning, format!("`{name}` ?"));
                    }
                }
                Cmd::Sketch(name) => {
                    if let Some(o) = cx.host.doc().by_name(&name) {
                        *cx.selection = Selection {
                            object: Some(o.id.to_string()),
                            entity: None,
                        };
                    }
                }
                Cmd::Op(op, params) => cx.requests.push(ShellRequest::Invoke {
                    op,
                    params,
                    preview: true,
                }),
                Cmd::Rollback(_) => {}
            }
        }
        self.selection = cx.selection.clone();
    }

    fn cube_labels() -> CubeLabels {
        CubeLabels {
            front: Msg::CubeFront.text().into(),
            back: Msg::CubeBack.text().into(),
            left: Msg::CubeLeft.text().into(),
            right: Msg::CubeRight.text().into(),
            top: Msg::CubeTop.text().into(),
            bottom: Msg::CubeBottom.text().into(),
        }
    }

    /// Mode switch and view buttons (top-left of the central area).
    fn mode_buttons(&mut self, ui: &mut egui::Ui, rect: Rect, cx: &mut ViewportContext<'_>) {
        let bar = Rect::from_min_size(
            rect.min + vec2(10.0, 10.0),
            vec2((rect.width() - 140.0).max(100.0), 30.0),
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(bar)
                .layout(Layout::left_to_right(Align::Center)),
        );
        child.spacing_mut().item_spacing.x = 4.0;
        if Button::new(Msg::View3d.text())
            .icon(Icon::Body)
            .selected(self.mode == Mode::Model)
            .height(26.0)
            .show(&mut child)
            .clicked()
        {
            self.mode = Mode::Model;
            *cx.active_tool = None;
        }
        if Button::new(Msg::ViewSketch2d.text())
            .icon(Icon::Sketch)
            .selected(self.mode == Mode::Sketch)
            .height(26.0)
            .show(&mut child)
            .clicked()
        {
            self.mode = Mode::Sketch;
        }
        controls::vseparator(&mut child, 18.0);
        let ortho = self.view.camera.projection == Projection::Orthographic;
        if Button::new(if ortho {
            Msg::Orthographic.text()
        } else {
            Msg::Perspective.text()
        })
        .ghost()
        .height(26.0)
        .tooltip("5")
        .show(&mut child)
        .clicked()
        {
            self.view.toggle_projection();
        }
        if Button::new(Msg::ShowEdges.text())
            .ghost()
            .selected(self.view.options.edges)
            .height(26.0)
            .show(&mut child)
            .clicked()
        {
            self.view.options.edges = !self.view.options.edges;
        }
        for (v, label) in [
            (StandardView::Iso, "Iso"),
            (StandardView::Front, Msg::CubeFront.text()),
            (StandardView::Top, Msg::CubeTop.text()),
            (StandardView::Right, Msg::CubeRight.text()),
        ] {
            if Button::new(label)
                .ghost()
                .selected(self.view.camera.current_view() == Some(v))
                .height(26.0)
                .show(&mut child)
                .clicked()
            {
                self.view.set_view(v);
            }
        }
    }

    fn model_view(&mut self, ui: &mut egui::Ui, cx: &mut ViewportContext<'_>) {
        self.view.labels = Self::cube_labels();
        self.view.options.grid = cx.prefs.show_grid;
        self.refresh_bodies(cx.host);
        // Ghost of the open dialog's dry run (meshes computed by the worker with the
        // preview).
        match cx
            .dialog
            .and_then(|d| d.preview.map(|doc| (doc, d.preview_views)))
        {
            Some((doc, views)) => {
                let key = doc as *const Document as usize;
                if self.ghost.as_ref().is_none_or(|g| g.0 != key) {
                    let preview = match part_views(views) {
                        Some(v) => v.bodies.clone(),
                        None => body_views(doc, &mut self.meshes),
                    };
                    let (g, replaced) = ghost_bodies(self.bodies(), &preview);
                    self.ghost = Some((key, g, replaced));
                }
            }
            None => self.ghost = None,
        }
        let style = ViewStyle::from_theme(cx.theme);
        let mut scene = Scene::default();
        let replaced: &[String] = self.ghost.as_ref().map(|g| g.2.as_slice()).unwrap_or(&[]);
        for b in self.bodies() {
            let mut it = SceneItem::solid(b.name.clone(), b.mesh.clone());
            if replaced.contains(&b.name) {
                it.style = ItemStyle::Faded;
            }
            scene.items.push(it);
        }
        for b in self.ghosts() {
            scene.items.push(SceneItem::ghost(
                format!("ghost:{}", b.name),
                b.mesh.clone(),
            ));
        }
        let vp = &cx.theme.viewport;
        scene.lines = sketch_lines(
            cx.host.doc(),
            cx.selection.object.as_deref(),
            rgba(vp.under_constrained),
            rgba(vp.selection),
        );

        // Highlight: picks by name, hovered element, body of the selected feature.
        let mut hl = Highlight {
            hovered: self.view.hovered().map(|h| h.pick),
            ..Highlight::default()
        };
        for p in &self.picks {
            let Some(item) = scene.item_index(&p.body) else {
                continue;
            };
            let m = &scene.items[item].mesh;
            let element = match p.kind {
                PickedKind::Face => m.face_index(&p.name).map(Element::Face),
                PickedKind::Edge => m.edge_index(&p.name).map(Element::Edge),
            };
            if let Some(element) = element {
                hl.selected.push(Pick { item, element });
            }
        }
        if self.picks.is_empty()
            && let Some(id) = cx
                .selection
                .object
                .as_ref()
                .and_then(|s| s.parse::<ObjectId>().ok())
            && let Some(body) = body_of_feature(cx.host.doc(), id)
            && let Some(i) = scene.item_index(&body)
        {
            hl.selected_items.push(i);
        }
        if cx.fit_requested {
            self.view.request_fit();
        }
        let out = self.view.show(ui, &scene, &style, &hl);
        let rect = out.rect;

        // Clicks: pick faces and edges (Shift or Ctrl adds / removes).
        if let Some(click) = out.clicked {
            let add = out.modifiers.shift || out.modifiers.command;
            let picked = click.and_then(|h| {
                let it = scene.items.get(h.pick.item)?;
                let (kind, name) = match h.pick.element {
                    Element::Face(f) => (PickedKind::Face, it.mesh.face_name(f).to_string()),
                    Element::Edge(e) => (
                        PickedKind::Edge,
                        it.mesh.edges.get(e as usize)?.name.clone(),
                    ),
                };
                Some(Picked {
                    body: it.key.clone(),
                    kind,
                    name,
                })
            });
            match picked {
                Some(p) => {
                    let body = p.body.clone();
                    if add {
                        if let Some(i) = self.picks.iter().position(|q| *q == p) {
                            self.picks.remove(i);
                        } else {
                            self.picks.push(p);
                        }
                    } else {
                        self.picks = vec![p];
                    }
                    self.select_body_tip(cx, &body);
                    if let Some(d) = cx.dialog
                        && (d.op == "design.fillet" || d.op == "design.chamfer")
                        && let Some(params) = self.pick_params()
                    {
                        cx.requests.push(ShellRequest::UpdateDialog {
                            params,
                            preview: true,
                        });
                    }
                }
                None if !add => {
                    self.picks.clear();
                    *cx.selection = Selection::default();
                }
                None => {}
            }
        }

        // Overlays.
        self.mode_buttons(ui, rect, cx);
        let p = cx.theme.palette;
        let painter = ui.painter_at(rect);
        if !self.picks.is_empty() {
            let names: Vec<&str> = self.picks.iter().map(|p| p.name.as_str()).collect();
            let text = Msg::Picked3d.fmt(&[&self.picks.len(), &names.join(", ")]);
            let galley = painter.layout(
                text,
                FontId::proportional(typography::SMALL),
                p.text.to_egui(),
                (rect.width() - 160.0).max(100.0),
            );
            let at = pos2(rect.left() + 12.0, rect.top() + 50.0);
            let bg = Rect::from_min_size(at, galley.size()).expand(5.0);
            painter.rect_filled(bg, 4.0, p.bg_elevated.to_egui().gamma_multiply(0.92));
            painter.galley(at, galley, p.text.to_egui());
        }
        if scene.items.is_empty() && scene.lines.is_empty() {
            painter.text(
                rect.center() - vec2(0.0, 10.0),
                Align2::CENTER_CENTER,
                Msg::Viewport3dEmpty.text(),
                FontId::proportional(typography::HEADING),
                p.text_muted.to_egui(),
            );
            painter.text(
                rect.center() + vec2(0.0, 12.0),
                Align2::CENTER_CENTER,
                Msg::Viewport3dEmptyHint.text(),
                FontId::proportional(typography::SMALL),
                p.text_faint.to_egui(),
            );
        }
        painter.text(
            pos2(rect.center().x, rect.bottom() - 12.0),
            Align2::CENTER_BOTTOM,
            Msg::Hint3d.text(),
            FontId::proportional(typography::CAPTION),
            p.text_muted.to_egui(),
        );
    }

    /// Repair data of the selected feature (refreshed at every revision).
    fn refresh_repair(&mut self, cx: &mut ViewportContext<'_>, rows: &[FeatureRow]) {
        let sel = cx
            .selection
            .object
            .as_ref()
            .and_then(|s| s.parse::<ObjectId>().ok());
        let Some(row) = sel.and_then(|id| rows.iter().find(|r| r.id == id)) else {
            self.repair = None;
            return;
        };
        if !matches!(row.state, RowState::NeedsRepair(_)) {
            self.repair = None;
            return;
        }
        let rev = cx.host.revision();
        if self
            .repair
            .as_ref()
            .is_some_and(|(r, id, _)| *r == rev && *id == row.id)
        {
            return;
        }
        let list = cx
            .host
            .execute(
                "design.repair.list",
                json!({"feature": row.name}),
                ExecOptions::default(),
            )
            .map(|r| r.result)
            .unwrap_or(Json::Null);
        self.repair = Some((cx.host.revision(), row.id, list));
    }

    /// Repair data of the selected feature, if it needs repair.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn repair_list(&self) -> Option<&Json> {
        self.repair.as_ref().map(|r| &r.2)
    }
}

fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

/// `design.repair` parameters reconnecting reference `index` of `feature` to `id`.
pub fn repair_params(feature: &str, index: u64, kind: PickedKind, id: &str) -> Json {
    let key = match kind {
        PickedKind::Face => "face",
        PickedKind::Edge => "edge",
    };
    let mut p = json!({"feature": feature, "reference": index});
    p[key] = json!(id);
    p
}

impl Workbench for PonceletWorkbench {
    fn initial(&mut self, spec: &str) -> bool {
        if self.sketch.initial(spec) {
            self.mode = Mode::Sketch;
            return true;
        }
        match parse_script(spec) {
            Some(cmds) => {
                self.script = Some(cmds);
                true
            }
            None => false,
        }
    }

    fn viewport(&mut self, ui: &mut egui::Ui, cx: &mut ViewportContext<'_>) {
        if let Some(cmds) = self.script.take() {
            self.run_script(cx, cmds);
        }
        // Choosing a sketching tool enters the 2D sketch editor.
        if cx.active_tool.is_some() {
            self.mode = Mode::Sketch;
        }
        self.selection = cx.selection.clone();
        match self.mode {
            Mode::Sketch => {
                let rect = ui.available_rect_before_wrap();
                self.sketch.show(ui, cx);
                // Back to the 3D view (top-right corner, clear of the sketch overlays).
                let r = Rect::from_min_size(
                    pos2(rect.right() - 130.0, rect.top() + 10.0),
                    vec2(120.0, 30.0),
                );
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .max_rect(r)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                if Button::new(Msg::View3d.text())
                    .icon(Icon::Body)
                    .height(26.0)
                    .show(&mut child)
                    .clicked()
                {
                    self.mode = Mode::Model;
                    *cx.active_tool = None;
                }
            }
            Mode::Model => self.model_view(ui, cx),
        }
    }

    fn presenter(&self) -> &dyn ObjectPresenter {
        &PonceletPresenter
    }

    fn tree_panel(&mut self, ui: &mut egui::Ui, cx: &mut ViewportContext<'_>) -> bool {
        let doc = cx.host.doc();
        let params: Vec<ParamRow> = doc
            .objects()
            .filter(|o| o.kind == "core.parameter")
            .map(|o| ParamRow {
                id: o.id,
                name: o.name.clone(),
                value: doc
                    .outputs(o.id)
                    .and_then(|out| out.get("value"))
                    .map(value_text)
                    .unwrap_or_default(),
            })
            .collect();
        let rows = feature_rows(doc);
        let bar = bar_index(&rows);
        let selected = cx
            .selection
            .object
            .as_ref()
            .and_then(|s| s.parse::<ObjectId>().ok());
        if bar < rows.len() {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                controls::muted(ui, Msg::RollbackLabel.fmt(&[&(rows.len() - bar)]));
                if Button::new(Msg::RollForward.text())
                    .ghost()
                    .height(22.0)
                    .show(ui)
                    .clicked()
                {
                    self.move_bar(cx, rows.len());
                }
            });
        }
        let ev = self.tree.show(ui, cx.theme, &params, &rows, bar, selected);
        let select = |cx: &mut ViewportContext<'_>, id: ObjectId| {
            *cx.selection = Selection {
                object: Some(id.to_string()),
                entity: None,
            };
        };
        if let Some(id) = ev.clicked.or(ev.repair) {
            select(cx, id);
            self.picks.clear();
        }
        if let Some(id) = ev.double_clicked {
            select(cx, id);
            self.picks.clear();
            if cx
                .host
                .doc()
                .get(id)
                .is_some_and(|o| o.kind == "sketch.sketch")
            {
                self.mode = Mode::Sketch;
            }
        }
        if let Some(k) = ev.bar_to {
            self.move_bar(cx, k);
        }
        let rows = feature_rows(cx.host.doc());
        self.refresh_repair(cx, &rows);
        true
    }

    fn properties_extra(
        &mut self,
        ui: &mut egui::Ui,
        doc: &Document,
        selection: &Selection,
        requests: &mut Vec<ShellRequest>,
    ) {
        let Some(o) = gustave_shell::doc_view::selected_object(doc, selection) else {
            return;
        };
        if o.kind == "sketch.sketch" {
            ui.add_space(8.0);
            if Button::new(Msg::EditSketch.text())
                .icon(Icon::Sketch)
                .height(26.0)
                .show(ui)
                .clicked()
            {
                self.mode = Mode::Sketch;
            }
        }
        let Some((_, id, list)) = &self.repair else {
            return;
        };
        if *id != o.id {
            return;
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            Icon::Repair.show(ui, 16.0, ui.visuals().warn_fg_color);
            controls::section_header(ui, Msg::RepairTitle.text());
        });
        let lost = list["features"][0]["lost"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if lost.is_empty() {
            controls::muted(ui, Msg::RepairOk.text());
            return;
        }
        let feature = o.name.clone();
        for l in lost {
            let index = l["index"].as_u64().unwrap_or(0);
            let stored = l["id"].as_str().unwrap_or("?");
            ui.add_space(6.0);
            controls::label(ui, Msg::RepairLost.fmt(&[&index, &short(stored, 60)]));
            if let Some(reason) = l["reason"].as_str() {
                controls::muted(ui, reason);
            }
            let cands = l["candidates"].as_array().cloned().unwrap_or_default();
            for c in cands.iter().take(5) {
                let cid = c["id"].as_str().unwrap_or_default();
                let kind = if c["kind"] == "face" {
                    PickedKind::Face
                } else {
                    PickedKind::Edge
                };
                let label = Msg::RepairReconnect.fmt(&[&short(cid, 44)]);
                if Button::new(&label)
                    .ghost()
                    .height(24.0)
                    .tooltip(cid)
                    .show(ui)
                    .clicked()
                {
                    requests.push(ShellRequest::Execute {
                        op: "design.repair".into(),
                        params: repair_params(&feature, index, kind, cid),
                    });
                }
            }
            if let Some(p) = self.picks.first() {
                let label = Msg::RepairToSelection.fmt(&[&short(&p.name, 36)]);
                if Button::new(&label).height(24.0).show(ui).clicked() {
                    requests.push(ShellRequest::Execute {
                        op: "design.repair".into(),
                        params: repair_params(&feature, index, p.kind, &p.name),
                    });
                }
            } else if cands.is_empty() {
                controls::muted(ui, Msg::RepairNone.text());
            }
            if Button::new(Msg::RepairRemove.text())
                .danger()
                .height(24.0)
                .show(ui)
                .clicked()
            {
                requests.push(ShellRequest::Execute {
                    op: "design.repair".into(),
                    params: json!({"feature": feature, "reference": index, "remove": true}),
                });
            }
        }
    }

    fn prefill(&self, op: &str, params: &mut Json, doc: &Document) -> Result<(), String> {
        let selected = gustave_shell::doc_view::selected_object(doc, &self.selection);
        match op {
            "design.extrude" | "design.revolve" if params.get("profile").is_none() => {
                let sketch = selected
                    .filter(|o| o.kind == "sketch.sketch")
                    .map(|o| o.name.clone())
                    .or_else(|| {
                        // The last sketch that no feature uses yet.
                        doc.objects()
                            .filter(|o| o.kind == "sketch.sketch" && !o.suppressed)
                            .filter(|o| !crate::model::sketch_placement(doc, o.id).2)
                            .last()
                            .map(|o| o.name.clone())
                    });
                if let Some(s) = sketch {
                    params["profile"] = json!(s);
                }
            }
            "design.fillet" | "design.chamfer" => {
                if let Some(p) = self.pick_params() {
                    if let (Some(m), Some(extra)) = (params.as_object_mut(), p.as_object()) {
                        for (k, v) in extra {
                            m.insert(k.clone(), v.clone());
                        }
                    }
                } else if let Some(body) = selected.and_then(|o| body_of_feature(doc, o.id)) {
                    params["target"] = json!(body);
                }
            }
            "design.export" => {
                if params.get("path").is_none() {
                    let title = if doc.meta.title.is_empty() {
                        "piece".to_string()
                    } else {
                        doc.meta.title.clone()
                    };
                    params["path"] = json!(format!("{title}.step"));
                }
                if let Some(p) = self.picks.first() {
                    params["body"] = json!(p.body);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn dialog_docked(&self, op: &str) -> bool {
        // Design features: keep the 3D view usable (picks feed the dialog, ghost visible).
        op.starts_with("design.")
    }

    fn status(&self) -> Option<String> {
        self.view.renderer().map(|r| r.describe())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_parsed() {
        let s = parse_script(
            "3d:view=front; pick=Plaque/end;rollback=Plaque;ortho;op=design.fillet{\"radius\": 2}",
        )
        .expect("script");
        assert_eq!(
            s,
            [
                Cmd::View(StandardView::Front),
                Cmd::Pick("Plaque/end".into()),
                Cmd::Rollback("Plaque".into()),
                Cmd::Ortho,
                Cmd::Op("design.fillet".into(), json!({"radius": 2})),
            ]
        );
        assert!(parse_script("3d:view=sideways").is_none());
        assert!(parse_script("draw:line:0,0").is_none());
        let p = repair_params("Fillet1", 0, PickedKind::Face, "E/start");
        assert_eq!(
            p,
            json!({"feature": "Fillet1", "reference": 0, "face": "E/start"})
        );
    }
}
