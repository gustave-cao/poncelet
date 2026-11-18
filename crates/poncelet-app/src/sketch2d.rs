//! 2D sketch mode of Poncelet: every sketch of the document in the 2D canvas, with the
//! mouse sketching tools (point, polyline, rectangle, circle, arc), dynamic input of
//! lengths and angles, the smart dimension tool, multiple and box selection, snapping,
//! ghost preview and live dragging of points.
//!
//! La vue n'est qu'un client du registre : le contrôleur [`Sketcher`] prévisualise chaque
//! tracé par `DocumentHost::preview` (aperçu à blanc, rien n'est appliqué ni écrit) et le
//! valide par `DocumentHost::execute` (`sketch.draw`, `sketch.drag_point`,
//! `sketch.dimension`, `sketch.constrain`, `sketch.delete`…), une transaction par entité,
//! par cote ou par glisser.
//!
//! Exigences couvertes (doc 17) :
//! - E-13 : chaque forme est créée dès qu'elle est complète (une étape d'annulation) ;
//!   « Terminer l'esquisse » (bouton, Ctrl+Entrée) ramène à la vue 3D ; Entrée et Échap
//!   sans rien en cours ne quittent pas l'esquisse (revue doc 19, lot H1, R-1502) ;
//! - E-11 : champs de saisie dynamique près du curseur (longueur et angle d'une ligne,
//!   largeur et hauteur d'un rectangle, diamètre d'un cercle, rayon puis ouverture d'un
//!   arc) ; Tab passe au champ suivant, Entrée valide, une valeur tapée verrouille la forme
//!   et devient une cote pilotante (nombre, quantité, expression ou nom de paramètre) ;
//! - E-12 : outil Cote (`dimension`) : choix des entités, fantôme qui suit le curseur,
//!   pose par un clic, champ de valeur ; une cote qui sur-contraindrait est proposée en
//!   cote de référence ; double-clic sur une cote : modification en place ; glisser son
//!   texte : déplacement ;
//! - E-31/E-32 en 2D : Maj/Ctrl+clic, sélection par fenêtre (gauche → droite) ou par
//!   capture (droite → gauche), contraintes et cotation de la sélection, Suppr ;
//! - E-14 : couleurs de degrés de liberté conservées, suggestions repliées dans le
//!   panneau de propriétés.

use egui::Key;
use gustave_api::{ExecOptions, ExecResult, OpError};
use gustave_canvas2d::display::{Highlight, dimension_layout, status_color};
use gustave_canvas2d::grid::grid_spacing;
use gustave_canvas2d::scene::Geom;
use gustave_canvas2d::transform::ScreenPt;
use gustave_canvas2d::view::{DIMENSION_PICK_TOLERANCE_PX, PICK_TOLERANCE_PX};
use gustave_canvas2d::{
    ConstraintGlyph, ConstraintStatus, DimHit, GlyphKind, Hit, RenderOptions, SketchScene,
    SketchView, SnapMarker, SnapMarkerKind, ToolOverlay, ViewOverlay, box_select, sketch_scenes,
};
use gustave_document::{Document, EvalContext, Value};
use gustave_math::Point2;
use gustave_shell::{DocumentHost, PreviewKind, Selection, ViewportContext};
use gustave_sketch::{Constraint, ConstraintId};
use gustave_sketch_tools::ops::{DimensionKind, infer_dimension};
use gustave_sketch_tools::{
    ConstrainKind, ConstrainParams, DeleteParams, DimTool, DimensionParams, DrawMode,
    FinishedPreview, Ghost, InputField, OpClient, PointRole, PreviewRequest, SetDrivenParams,
    SketchContext, Sketcher, SnapKind, SnapSettings, ToolKind, ToolState, Typed, TypedValue,
    constraint_candidates, constraints_for, dim_source, sketch_of,
};
use gustave_units::Dimension;
use gustave_widgets::expr_field::ParsedInput;
use gustave_widgets::toast::ToastKind;
use gustave_widgets::value_field::ValueField;
use gustave_widgets::{Button, Msg};
use serde_json::json;

/// Tool id of the smart dimension tool (toolbar mode entry).
pub const DIMENSION_TOOL: &str = "dimension";

mod dim_refs;
mod modes;
mod refs_tools;
mod underlay;
pub use refs_tools::{EXTEND_TOOL, TRIM_TOOL};

/// Tool-bar command « Contrainte » (revue doc 19, R-106): applies the constraint bar to
/// the 2D selection, or says what to select.
pub const CONSTRAIN_COMMAND: &str = "ui.sketch.constrain";

/// Minimal cursor travel (pixels) between the last pick and the click that places a
/// dimension: a click right where an entity was picked never places the dimension of the
/// first entity (revue doc 19, R-101).
const PLACE_MIN_TRAVEL_PX: f32 = 6.0;

/// Gap (pixels) between a drawn shape and the dimensions typed while drawing it (revue
/// doc 19, vague de contrôle, R-1118).
const TYPED_DIM_GAP_PX: f64 = 30.0;

/// Margins (pixels, horizontal and vertical) kept between a typed dimension and the edge
/// of the canvas: room for its label (revue doc 19, lot F, R-1118).
const TYPED_DIM_MARGIN_PX: (f32, f32) = (60.0, 30.0);

/// Room kept free on the right of the canvas for the notifications (at most 360 px wide,
/// plus their margin).
const TOAST_COLUMN_PX: f32 = 384.0;

/// Maximal width of the bars centred at the bottom of the canvas (selection, kind of
/// dimension): clear of the notification column when the canvas is wide enough (revue
/// doc 19, vague de contrôle, R-1124: a toast covered the end of the kind bar).
fn bottom_bar_width(rect: egui::Rect) -> f32 {
    let clear = rect.width() - 2.0 * TOAST_COLUMN_PX;
    if clear >= 360.0 {
        clear
    } else {
        rect.width() - 40.0
    }
}

/// Width of a dynamic input field: 112 px for a number, at least 120 px and as wide as
/// the text for an expression or a parameter name (revue doc 19, vague de contrôle,
/// R-1124: « hauteur/4 » was cut).
fn dyn_field_width(text: &str) -> f32 {
    let t = text.trim();
    let number = t
        .trim_start_matches(['-', '+'])
        .chars()
        .all(|c| c.is_ascii_digit() || c == ',' || c == '.' || c == ' ');
    if number {
        112.0
    } else {
        (t.chars().count() as f32 * 7.5 + 48.0).clamp(120.0, 240.0)
    }
}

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
            Ok((_, None)) => Err(OpError::failed("no resulting document")),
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

/// Scripted tool session for documentation captures
/// (`--show draw:<tool>:x,y;x,y;…[:v1|v2]`): every position but the last is a click, the
/// last one is where the cursor rests; the optional values are typed in the dynamic input
/// fields of the step in progress.
#[derive(Debug, Clone, PartialEq)]
struct Script {
    tool: ToolKind,
    /// Construction mode (`draw:rectangle@center:…`, revue doc 19, lot I1).
    mode: Option<DrawMode>,
    points: Vec<Point2>,
    values: Vec<String>,
}

impl Script {
    fn parse(spec: &str) -> Option<Script> {
        let rest = spec.strip_prefix("draw:")?;
        let (tool, rest) = rest.split_once(':')?;
        let (pts, values) = match rest.split_once(':') {
            Some((p, v)) => (p, v.split('|').map(|s| s.trim().to_string()).collect()),
            None => (rest, Vec::new()),
        };
        let (tool, mode) = match tool.split_once('@') {
            Some((t, m)) => {
                let kind = ToolKind::from_id(t)?;
                (kind, Some(DrawMode::from_id(kind, m)?))
            }
            None => (ToolKind::from_id(tool)?, None),
        };
        let points = pts
            .split(';')
            .map(|p| {
                let (x, y) = p.split_once(',')?;
                Some(Point2::new(x.trim().parse().ok()?, y.trim().parse().ok()?))
            })
            .collect::<Option<Vec<_>>>()?;
        (!points.is_empty()).then_some(Script {
            tool,
            mode,
            points,
            values,
        })
    }
}

/// Dynamic input fields of the shape in progress (E-11).
#[derive(Debug, Default)]
struct DynInput {
    /// Step the texts belong to (tool, clicks, last placed point).
    key: Option<String>,
    /// Text of each field of [`ToolState::input_fields`].
    texts: Vec<String>,
    /// Field to focus on this frame, with the text cursor at the end.
    focus: Option<usize>,
    /// The field focused by [`DynInput::focus`] gets its whole text selected (reached by
    /// Tab: the next keystroke replaces the value, lot J, J1, R-1901).
    select_all: bool,
    /// Screen position of the fields while one is being typed in (they stop following
    /// the cursor so that they can be clicked).
    pinned: Option<egui::Pos2>,
    /// « Create a parameter from this value » asked in a field: (field, name, value).
    create: Option<(usize, String, String)>,
    /// Field that had the keyboard focus at the previous frame (egui drops the focus of
    /// a text field on Esc before the editor sees the key, R-114).
    focus_last: Option<usize>,
}

/// What the value editor of a dimension edits.
#[derive(Debug, Clone, PartialEq)]
enum EditTarget {
    /// A dimension being created by the dimension tool.
    New(DimensionParams),
    /// An existing dimension (double click).
    Existing { constraint: u32, driven: bool },
}

/// In-place value editor of a dimension (E-12).
#[derive(Debug, Clone, PartialEq)]
struct DimEditor {
    sketch: String,
    target: EditTarget,
    /// Position of the editor (world).
    at: Point2,
    text: String,
    angular: bool,
    /// The driving dimension was refused because it over-constrains: offer a reference.
    over: bool,
    error: Option<String>,
    /// Focus the text on the next frame.
    focus: bool,
    /// « Create a parameter from this value » was asked: (name, value).
    create: Option<(String, String)>,
    /// « Reference dimension » box (revue doc 19, R-116).
    reference: bool,
    /// Text when the editor opened (Enter without change closes it).
    initial: String,
    /// Focus the text on the next frame, cursor at the end (a dimension name was
    /// inserted, revue doc 19, lot I1).
    focus_end: bool,
    /// Name of the edited dimension (other dimensions use it), and the name it had.
    name: String,
    initial_name: String,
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
    dyn_input: DynInput,
    dim_tool: DimTool,
    /// Last `sketch.dimension` preview requested by the dimension tool.
    dim_preview: Option<serde_json::Value>,
    editor: Option<DimEditor>,
    /// Selected entities (the first one is mirrored in the shell selection).
    sel: Vec<Hit>,
    /// Selected dimensions.
    sel_dims: Vec<DimHit>,
    /// Shell selection last written by the editor (an outside change resets `sel`).
    written: Option<Selection>,
    /// A box selection is being dragged from this point (world).
    boxing: Option<Point2>,
    /// A dimension text is being dragged: the dimension and the cursor (world).
    dim_drag: Option<(DimHit, Option<Point2>)>,
    /// The "how to leave the sketch" toast was shown in this sketch session (R-1502).
    finish_hinted: bool,
    /// Deletion of entities of a sketch used by features, confirmed by the impact
    /// dialog of the workbench (E-50).
    remove_request: Option<crate::remove_dialog::RemoveTarget>,
    /// Sketch being edited (kept while the selection moves to another object).
    current: Option<String>,
    /// Deletion of the selection asked from outside the editor (R-204).
    delete_requested: bool,
    /// Constraints offered by the floating bar for `(revision, sketch, entities)`.
    #[allow(clippy::type_complexity)]
    bar_kinds: Option<((u64, String, Vec<u32>), Vec<(ConstrainKind, Msg)>)>,
    /// Revue doc 19, lot 1b : références à mettre à jour à l'entrée dans l'esquisse.
    refs_pending: bool,
    /// La pièce en arrière-plan de l'esquisse (revue doc 19, lot H3, R-1605).
    underlay: underlay::Underlay,
    /// Accrochage à la grille (désactivé par défaut : grille affichée ≠ accrochée).
    grid_snap: bool,
    /// Un dialogue d'opération était ouvert à l'image précédente (son Échap ne compte pas
    /// pour l'esquisse, R-114).
    dialog_last: bool,
    /// The dimension tool was active on the previous frame (entering it takes the
    /// selection, revue doc 19 R-101).
    was_dim_mode: bool,
    /// Where the last entity was picked by the dimension tool (world).
    last_pick: Option<Point2>,
    /// Context menu of a dimension or constraint symbol (right click): what and where.
    dim_menu: Option<(DimHit, egui::Pos2)>,
    /// Constraint symbols hidden (revue doc 19, R-104).
    hide_glyphs: bool,
    /// Coincidence symbols hidden (vague de contrôle, R-1123).
    hide_coincident: bool,
    /// The constraint menu of the selection is open (tool-bar « Contrainte », R-106).
    constrain_menu: bool,
    /// Document revision when the constraint menu opened: any later change (a constraint
    /// applied from the selection bar, an undo) closes it (revue doc 19, lot H1, ESQ3-14).
    constrain_menu_rev: u64,
    /// « Contrainte » was asked from the tool bar (opens the menu, or explains).
    constrain_request: bool,
    /// Rows of the constraint menu for `(revision, sketch, entities)`: kind, label and why
    /// it is unavailable.
    #[allow(clippy::type_complexity)]
    constrain_rows: Option<(
        (u64, String, Vec<u32>),
        Vec<(ConstrainKind, Msg, Option<String>)>,
    )>,
    /// Names given by a click on a dimension while typing a value, not declared yet:
    /// (sketch, constraint, name) (revue doc 19, lot I1, R-1702).
    pending_refs: Vec<(String, u32, String)>,
    /// Values of the dimension names of the sketch being typed in.
    locals: dim_refs::Locals,
}

/// Extra panning button of the sketch view for the 3D navigation preference `nav`
/// (R-510): the orbit button when it is the right one; the middle button always pans,
/// the left one stays for drawing.
pub fn sketch_pan_button(nav: &str) -> Option<egui::PointerButton> {
    match gustave_viewport::Navigation::from_id(nav) {
        Some(gustave_viewport::Navigation::Right) => Some(egui::PointerButton::Secondary),
        _ => None,
    }
}

fn status_label(s: ConstraintStatus) -> String {
    match s {
        ConstraintStatus::Fully => Msg::FullyConstrained.text().into(),
        ConstraintStatus::Under(dof) => Msg::UnderConstrained.fmt(&[&dof]),
        ConstraintStatus::Over => Msg::OverConstrained.text().into(),
        ConstraintStatus::Error => Msg::StateError.text().into(),
    }
}

/// Text and colour of the status chip of a sketch: « Vide » in grey while it holds only
/// its references (origin, axes, projected edges; revue doc 19, vague de contrôle,
/// R-1110), else its constraint state.
fn status_chip(
    s: &SketchScene,
    theme: &gustave_design_tokens::Theme,
) -> (String, gustave_design_tokens::Rgba) {
    if s.prims.iter().all(|p| s.is_reference(p.entity)) {
        return (
            format!("{} · {}", s.name, Msg::SketchEmpty.text()),
            theme.palette.text_muted,
        );
    }
    (
        format!("{} · {}", s.name, status_label(s.status)),
        status_color(&theme.viewport, s.status),
    )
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
        Some(ToolKind::Arc3) => Msg::HintArc3,
        Some(ToolKind::Polygon) => Msg::HintPolygon,
        Some(ToolKind::Slot) => Msg::HintSlot,
    }
}

fn field_label(f: InputField) -> Msg {
    match f {
        InputField::Length => Msg::SkFieldLength,
        InputField::Angle => Msg::SkFieldAngle,
        InputField::Width => Msg::SkFieldWidth,
        InputField::Height => Msg::SkFieldHeight,
        InputField::Diameter => Msg::SkFieldDiameter,
        InputField::Radius => Msg::SkFieldRadius,
        InputField::Sweep => Msg::SkFieldSweep,
        InputField::Sides => Msg::SkFieldSides,
        InputField::SlotWidth => Msg::SkFieldSlotWidth,
    }
}

/// Constraint kinds offered for a selection, with their labels.
const CONSTRAIN_KINDS: [(ConstrainKind, Msg); 10] = [
    (ConstrainKind::Horizontal, Msg::SkConstrainHorizontal),
    (ConstrainKind::Vertical, Msg::SkConstrainVertical),
    (ConstrainKind::Parallel, Msg::SkConstrainParallel),
    (ConstrainKind::Perpendicular, Msg::SkConstrainPerpendicular),
    (ConstrainKind::Equal, Msg::SkConstrainEqual),
    (ConstrainKind::Coincident, Msg::SkConstrainCoincident),
    (ConstrainKind::Tangent, Msg::SkConstrainTangent),
    (ConstrainKind::Midpoint, Msg::SkConstrainMidpoint),
    (ConstrainKind::Symmetric, Msg::SkConstrainSymmetric),
    (ConstrainKind::Fix, Msg::SkConstrainFix),
];

fn p2((x, y): (f64, f64)) -> Point2 {
    Point2::new(x, y)
}

/// Size of every curve of a sketch: line length, circle and arc radius.
fn curve_sizes(s: &gustave_sketch::Sketch) -> Vec<(gustave_sketch::EntityId, f64)> {
    use gustave_sketch::EntityKind;
    s.entities()
        .filter_map(|(id, e)| {
            let size = match e.kind {
                EntityKind::Line { start, end } => {
                    let (a, b) = (s.point(start).ok()?, s.point(end).ok()?);
                    (a.x - b.x).hypot(a.y - b.y)
                }
                EntityKind::Circle { radius, .. } => s.param(radius).ok()?,
                EntityKind::Arc { center, start, .. } => {
                    let (c, a) = (s.point(center).ok()?, s.point(start).ok()?);
                    (a.x - c.x).hypot(a.y - c.y)
                }
                EntityKind::Point { .. } => return None,
            };
            Some((id, size))
        })
        .collect()
}

/// Redundant and conflicting constraints of a solve.
fn over_set(r: &gustave_sketch::SolveReport) -> usize {
    match &r.status {
        gustave_sketch::SketchStatus::OverConstrained {
            redundant,
            conflicting,
        } => redundant.len() + conflicting.len(),
        _ => 0,
    }
}

/// Dry run of the constraint `kind` on `entities` (revue doc 19, R-015): `true` when it
/// would apply cleanly — the sketch still solves, no constraint becomes redundant or
/// conflicting, no curve collapses (a horizontal line made vertical becomes a point).
/// The floating bar offers only those constraints.
fn constraint_applies(s: &gustave_sketch::Sketch, kind: ConstrainKind, entities: &[u32]) -> bool {
    constraint_verdict(s, kind, entities) == ConstrainVerdict::Applies
}

/// Outcome of the dry run of a constraint kind on a selection (revue doc 19, vague de
/// contrôle, R-1114: the menu gives the real reason a kind is unavailable).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConstrainVerdict {
    /// Applies cleanly.
    Applies,
    /// The selection does not fit the kind.
    WrongSelection,
    /// Every constraint it would add is already there.
    Present,
    /// It would make existing constraints redundant.
    Redundant,
    /// It contradicts existing constraints (no solution).
    Conflicting,
    /// It would collapse a curve to a point.
    Collapses,
}

/// Dry run of `kind` on `entities`: the selection is checked first, then duplicates,
/// then the solve.
fn constraint_verdict(
    s: &gustave_sketch::Sketch,
    kind: ConstrainKind,
    entities: &[u32],
) -> ConstrainVerdict {
    match constraint_candidates(s, kind, entities) {
        Ok(list) if !list.is_empty() => {}
        _ => return ConstrainVerdict::WrongSelection,
    }
    let Ok(list) = constraints_for(s, kind, entities) else {
        return ConstrainVerdict::Present;
    };
    let mut before = s.clone();
    let before_report = before.solve();
    let mut after = before.clone();
    for c in list {
        // La sélection convient : un refus du croquis (horizontale rendue verticale…)
        // vient des contraintes déjà là.
        match after.add_constraint(c) {
            Ok(_) => {}
            Err(gustave_sketch::SketchError::Degenerate(_)) => {
                return ConstrainVerdict::Collapses;
            }
            Err(_) => return ConstrainVerdict::Conflicting,
        }
    }
    let report = after.solve();
    let conflicting = |r: &gustave_sketch::SolveReport| match &r.status {
        gustave_sketch::SketchStatus::OverConstrained { conflicting, .. } => conflicting.len(),
        _ => 0,
    };
    if !report.converged || conflicting(&report) > conflicting(&before_report) {
        return ConstrainVerdict::Conflicting;
    }
    if over_set(&report) > over_set(&before_report) {
        return ConstrainVerdict::Redundant;
    }
    let sizes = curve_sizes(&before);
    let collapsed = curve_sizes(&after)
        .iter()
        .any(|(id, size)| *size <= 1e-6 && sizes.iter().any(|(i, prev)| i == id && *prev > 1e-6));
    if collapsed {
        ConstrainVerdict::Collapses
    } else {
        ConstrainVerdict::Applies
    }
}

fn pos(p: ScreenPt) -> egui::Pos2 {
    egui::pos2(p.x, p.y)
}

/// Evaluates a value typed in a field or in the dimension editor: plain numbers are read
/// in mm (degrees for angles); quantities, expressions and parameter names are evaluated
/// against the document. The source kept is the driving expression of the dimension.
fn eval_typed(
    doc: &Document,
    locals: &dim_refs::Locals,
    text: &str,
    angular: bool,
) -> Result<TypedValue, String> {
    use gustave_document::{Fault, codes};
    use gustave_shell::doc_view::fault_text;
    let src = dim_source(text, angular);
    // Messages rédigés à partir des codes (revue doc 19, R-402) : jamais « {dimension} ? »
    // ni la valeur nue.
    // Noms des cotes de l'esquisse d'abord (lot I1, ADR-0024), puis le document.
    let q = EvalContext::evaluate_detailed_with(doc, &src, &|n| locals.get(n).copied())
        .map_err(|e| fault_text(&gustave_document::expr_fault(&e)))?;
    let expected = if angular {
        Dimension::ANGLE
    } else {
        Dimension::LENGTH
    };
    if q.dimension() != expected && !q.dimension().is_none() {
        let f = Fault::new(
            codes::SKETCH_DIMENSION_UNITS,
            format!("expected {expected}"),
        )
        .with("expected", expected.to_string())
        .with("got", q.dimension().to_string());
        return Err(fault_text(&f));
    }
    let v = q.base_value();
    if !v.is_finite() {
        return Err(fault_text(&Fault::new(
            codes::SKETCH_NON_FINITE,
            "non-finite value",
        )));
    }
    if !angular && v <= 0.0 {
        let f =
            Fault::new(codes::SKETCH_INVALID_VALUE, format!("invalid value {v}")).with("value", v);
        return Err(fault_text(&f));
    }
    Ok(TypedValue::new(v, src))
}

/// Value line of a value field of the sketch (dynamic input, dimension editor): the
/// evaluated length or angle, or why it does not evaluate.
fn typed_preview(
    doc: &Document,
    locals: &dim_refs::Locals,
    p: &ParsedInput,
    angular: bool,
) -> Result<String, String> {
    let text = match p {
        ParsedInput::Number(n) => format!("{n}"),
        ParsedInput::Quantity(q) => q.to_string(),
        ParsedInput::Expression(e) => e.clone(),
        _ => return Err(String::new()),
    };
    eval_typed(doc, locals, &text, angular).map(|v| short(v.value, angular))
}

/// Line under the value field of the dimension editor (R-1106): the computed value of an
/// expression or a parameter, or why the text is refused (`true`).
fn field_line(
    doc: &Document,
    locals: &dim_refs::Locals,
    text: &str,
    angular: bool,
) -> Option<(String, bool)> {
    let text = text.trim();
    let parsed = gustave_widgets::expr_field::classify(text);
    match &parsed {
        ParsedInput::Empty => None,
        ParsedInput::Invalid(m) => Some((Msg::ExprInvalid.fmt(&[m]), true)),
        ParsedInput::Expression(_) => match typed_preview(doc, locals, &parsed, angular) {
            Ok(v) if v.trim() != text => Some((
                format!("= {}", gustave_widgets::numfmt::localize(&v)),
                false,
            )),
            Ok(_) => None,
            Err(e) if e.is_empty() => None,
            Err(e) => Some((e, true)),
        },
        _ => None,
    }
}

/// Line under the field of the value editor: the computed value, or why the value is
/// refused — a cycle of dimensions first, from the preview on (lot J, J1, R-1906: the
/// same check as the validation, so that the message does not change after a refusal).
fn editor_line(
    doc: &Document,
    locals: &dim_refs::Locals,
    pending: &[(u32, String)],
    ed: &DimEditor,
) -> Option<(String, bool)> {
    if ed.over {
        return None;
    }
    if let EditTarget::Existing { constraint, .. } = ed.target
        && let Some(names) = dim_refs::cycle_names(doc, &ed.sketch, constraint, &ed.text, pending)
    {
        let f = gustave_document::Fault::new(
            gustave_document::codes::SKETCH_DIMENSION_CYCLE,
            "circular definition between dimensions",
        )
        .with("names", names);
        return Some((gustave_shell::doc_view::fault_text(&f), true));
    }
    field_line(doc, locals, &ed.text, ed.angular)
}

/// Value of a field measured from the cursor (shown greyed until a value is typed).
fn live_value(t: &ToolState, f: InputField, at: Point2) -> Option<f64> {
    use DrawMode as M;
    let p = t.placed();
    let (first, last) = (p.first()?.at, p.last()?.at);
    // Valeurs mesurées selon le mode de construction (revue doc 19, lot I1) : le centre
    // donne la moitié de la forme, le 3ᵉ point d'un rectangle sa hauteur.
    match (f, t.mode()) {
        (InputField::Length, M::LineMidpoint) => return Some(2.0 * last.distance(at)),
        (InputField::Length, M::RectCenterThreePoints) => {
            let u = (p.get(1)?.at - first).normalized()?;
            return Some(2.0 * (at - first).dot(gustave_math::Vec2::new(-u.y, u.x)).abs());
        }
        // Centre et 2 points, étape 1 : la hauteur vaut deux fois la distance au centre.
        (InputField::Height, M::RectCenterThreePoints) => return Some(2.0 * first.distance(at)),
        (InputField::Height, M::RectThreePoints) => {
            let d = p.get(1)?.at - first;
            let v = at - first;
            return Some((v.x * d.y - v.y * d.x).abs() / d.length().max(1e-12));
        }
        (InputField::Width, M::RectCenter) => return Some(2.0 * (at.x - first.x).abs()),
        (InputField::Height, M::RectCenter) => return Some(2.0 * (at.y - first.y).abs()),
        (InputField::Diameter, M::CircleTwoPoints) => return Some(first.distance(at)),
        (InputField::SlotWidth, M::SlotArc) => {
            let r = first.distance(p.get(1)?.at);
            return Some(2.0 * (first.distance(at) - r).abs());
        }
        _ => {}
    }
    Some(match f {
        InputField::Length => last.distance(at),
        InputField::Angle => (at.y - last.y).atan2(at.x - last.x),
        InputField::Width => (at.x - first.x).abs(),
        InputField::Height => (at.y - first.y).abs(),
        InputField::Diameter => 2.0 * first.distance(at),
        InputField::Radius => first.distance(at),
        InputField::Sweep => {
            let start = p.get(1)?.at;
            let a0 = (start.y - first.y).atan2(start.x - first.x);
            let a1 = (at.y - first.y).atan2(at.x - first.x);
            (a1 - a0).rem_euclid(std::f64::consts::TAU)
        }
        // Côtés : la valeur par défaut ou la dernière tapée, en texte d'aide (R-1116).
        InputField::Sides => f64::from(t.sides()),
        InputField::SlotWidth => {
            let d = p.get(1)?.at - first;
            let v = at - first;
            2.0 * (v.x * d.y - v.y * d.x).abs() / d.length().max(1e-12)
        }
    })
}

fn short(v: f64, angular: bool) -> String {
    let t = gustave_canvas2d::scene::value_text(v, angular);
    t.trim_end_matches(" mm")
        .trim_end_matches("\u{a0}mm")
        .to_string()
}

/// Ghost prims and constraint glyphs of a preview, for the tool overlay.
fn ghost_overlay(ghost: &Ghost, scenes: &[SketchScene], o: &mut ToolOverlay) {
    let Some(scene) = scenes.iter().find(|s| s.name == ghost.sketch) else {
        return;
    };
    if ghost.op == "sketch.dimension" {
        let ids: Vec<u32> = ghost.new_constraints.iter().map(|(id, _)| *id).collect();
        o.ghost_dims = scene
            .dims
            .iter()
            .filter(|d| ids.contains(&d.constraint))
            .cloned()
            .collect();
        return;
    }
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
    // Les cotes tapées apparaissent déjà sur le fantôme.
    let ids: Vec<u32> = ghost.new_constraints.iter().map(|(id, _)| *id).collect();
    o.ghost_dims = scene
        .dims
        .iter()
        .filter(|d| ids.contains(&d.constraint))
        .cloned()
        .collect();
}

impl SketchEditor {
    /// Active sketch: the selected one, else the one being edited (revue doc 19, R-013:
    /// never « the first sketch of the document », which may be a profile consumed by a
    /// feature; without either, the first click creates a new sketch).
    fn active_sketch(
        scenes: &[SketchScene],
        selection: &Selection,
        current: Option<&str>,
    ) -> Option<String> {
        selection
            .object
            .as_ref()
            .and_then(|id| scenes.iter().find(|s| s.object_id == *id))
            .or_else(|| scenes.iter().find(|s| Some(s.name.as_str()) == current))
            .map(|s| s.name.clone())
    }

    fn sync_tool(&mut self, active: Option<&'static str>) {
        let wanted = active.and_then(ToolKind::from_id);
        if wanted != self.sketcher.tool() {
            self.sketcher.set_tool(wanted);
        }
    }

    /// Runs one click of the active tool and reports the outcome.
    fn tool_click(&mut self, cx: &mut ViewportContext<'_>, sk: &SketchContext, at: Point2) {
        let tangent_start = self
            .sketcher
            .tool_state()
            .is_some_and(|t| t.mode().needs_curve_end() && t.is_idle());
        let mut client = HostClient(cx.host);
        let r = self.sketcher.clicked(&mut client, sk, at);
        // Arc tangent (lot I1) : un premier clic hors d'un bout de courbe est refusé.
        if tangent_start && r.is_ok() && self.sketcher.tool_state().is_some_and(ToolState::is_idle)
        {
            cx.toasts.push(
                ToastKind::Info,
                Msg::HintArcTangentRefused.text().to_string(),
            );
        }
        self.report_click(cx, r);
    }

    fn report_click(
        &mut self,
        cx: &mut ViewportContext<'_>,
        r: Result<gustave_sketch_tools::ClickEvent, gustave_document::Fault>,
    ) {
        match r {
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
            Err(e) => cx.toasts.push(
                ToastKind::Error,
                Msg::DrawFailed.fmt(&[&gustave_shell::doc_view::fault_text(&e)]),
            ),
        }
    }

    /// Enter or Esc with nothing in progress (revue doc 19, lot H1, R-1502): the sketch
    /// stays open; once per sketch session, a toast tells how to leave it.
    fn finish_hint(&mut self, cx: &mut ViewportContext<'_>) {
        if !std::mem::replace(&mut self.finish_hinted, true) {
            cx.toasts.push(ToastKind::Info, Msg::SkFinishHint.text());
        }
    }

    /// Deletion waiting for the impact dialog of the workbench (entities of a sketch that
    /// features use: deleting them rebuilds those features, E-50).
    pub fn take_remove_request(&mut self) -> Option<crate::remove_dialog::RemoveTarget> {
        self.remove_request.take()
    }

    /// Deletes the selected entities and dimensions at the next frame, as the Del key
    /// does (tool bar, palette, properties: one deletion path, R-204).
    pub fn request_delete(&mut self) {
        self.delete_requested = true;
    }

    /// Selected entities and dimensions of one sketch: (sketch name, entity ids,
    /// constraint ids) — properties panel (R-209).
    pub fn selection(&self) -> Option<(String, Vec<u32>, Vec<u32>)> {
        let scenes = self.cache.as_ref().map(|c| c.1.as_slice()).unwrap_or(&[]);
        self.selection_in(scenes)
    }

    /// Keeps the selection on its sketch when the scenes are rebuilt (R-201): entries
    /// follow their sketch by object id (not by position) and those whose entity or
    /// dimension vanished (undo, deletion…) are dropped.
    fn remap_selection(&mut self, old: &[SketchScene], new: &[SketchScene]) {
        let moved = |i: usize| -> Option<usize> {
            let id = &old.get(i)?.object_id;
            new.iter().position(|s| s.object_id == *id)
        };
        self.sel = self
            .sel
            .iter()
            .filter_map(|h| {
                let j = moved(h.sketch)?;
                (new[j].prims.iter().any(|p| p.entity == h.entity)
                    || new[j].axes.iter().any(|a| a.entity == h.entity))
                .then_some(Hit {
                    sketch: j,
                    entity: h.entity,
                })
            })
            .collect();
        self.sel_dims = self
            .sel_dims
            .iter()
            .filter_map(|d| {
                let j = moved(d.sketch)?;
                new[j]
                    .dims
                    .iter()
                    .any(|a| a.constraint == d.constraint)
                    .then_some(DimHit {
                        sketch: j,
                        constraint: d.constraint,
                    })
            })
            .collect();
    }

    /// Forgets everything in progress (shape, dimension, selection) — when leaving the
    /// sketch mode.
    pub fn reset(&mut self) {
        self.sketcher.set_tool(None);
        self.sketcher.clear_preview();
        self.dim_tool.clear();
        self.dim_preview = None;
        self.editor = None;
        self.dyn_input = DynInput::default();
        self.sel.clear();
        self.sel_dims.clear();
        self.boxing = None;
        self.dim_drag = None;
        self.finish_hinted = false;
        self.current = None;
        self.was_dim_mode = false;
        self.last_pick = None;
        self.dim_menu = None;
        self.constrain_menu = false;
        self.constrain_request = false;
    }

    /// The tool-bar command « Contrainte » (revue doc 19, R-106): opens the constraint
    /// menu of the 2D selection, or explains what to select.
    pub fn request_constrain(&mut self) {
        self.constrain_request = true;
    }

    /// Sketch being edited, if any.
    pub fn current_sketch(&self) -> Option<&str> {
        self.current.as_deref()
    }

    /// Entering the dimension tool takes the selected entities (at most two, of one
    /// sketch) as its first picks (revue doc 19, R-101).
    fn take_selection_as_picks(&mut self, cx: &mut ViewportContext<'_>, scenes: &[SketchScene]) {
        let Some((name, ents, _)) = self.selection_in(scenes) else {
            return;
        };
        if ents.is_empty() {
            return;
        }
        let Some(s) = sketch_of(cx.host.doc(), &name) else {
            return;
        };
        self.dim_tool.clear();
        for e in ents.iter().take(2) {
            self.dim_tool.pick(&name, &s, *e);
        }
        self.last_pick = None;
        self.clear_selection(cx, scenes);
    }

    /// Mirrors the selection in the shell selection: the entity when it is alone, else
    /// the sketch (the properties panel then sums the selection up by kind, R-209).
    fn write_selection(&mut self, cx: &mut ViewportContext<'_>, scenes: &[SketchScene]) {
        let sketch = self
            .sel
            .first()
            .map(|h| h.sketch)
            .or(self.sel_dims.first().map(|d| d.sketch));
        let object = sketch
            .and_then(|i| scenes.get(i))
            .map(|s| s.object_id.clone())
            .or_else(|| cx.selection.object.clone());
        *cx.selection = Selection {
            object,
            entity: match self.sel.as_slice() {
                [one] => Some(one.entity),
                _ => None,
            },
        };
        self.written = Some(cx.selection.clone());
    }

    fn clear_selection(&mut self, cx: &mut ViewportContext<'_>, scenes: &[SketchScene]) {
        self.sel.clear();
        self.sel_dims.clear();
        self.write_selection(cx, scenes);
    }

    /// Selected entities and dimensions of one sketch (the sketch of the first item).
    fn selection_in(&self, scenes: &[SketchScene]) -> Option<(String, Vec<u32>, Vec<u32>)> {
        let i = self
            .sel
            .first()
            .map(|h| h.sketch)
            .or(self.sel_dims.first().map(|d| d.sketch))?;
        let name = scenes.get(i)?.name.clone();
        let ents = self
            .sel
            .iter()
            .filter(|h| h.sketch == i)
            .map(|h| h.entity)
            .collect();
        let dims = self
            .sel_dims
            .iter()
            .filter(|d| d.sketch == i)
            .map(|d| d.constraint)
            .collect();
        Some((name, ents, dims))
    }

    fn delete_selection(&mut self, cx: &mut ViewportContext<'_>, scenes: &[SketchScene]) {
        let Some((sketch, mut entities, constraints)) = self.selection_in(scenes) else {
            return;
        };
        // Références (origine, axes, arêtes de la pièce) : jamais supprimées (R-102).
        if let Some(scene) = scenes.iter().find(|s| s.name == sketch) {
            let before = entities.len();
            entities.retain(|e| !scene.is_reference(*e));
            if before > 0 && entities.is_empty() && constraints.is_empty() {
                cx.toasts
                    .push(ToastKind::Info, Msg::SkReferencesKept.text());
                return;
            }
        }
        // Esquisse utilisée par des fonctions : la suppression passe par la boîte
        // d'impact (« Supprimer et reconstruire », E-50).
        let doc = cx.host.doc();
        let used = doc
            .by_name(&sketch)
            .is_some_and(|o| !doc.dependants(o.id).is_empty());
        if used && !entities.is_empty() {
            // Les contraintes et cotes sélectionnées partent avec les entités (R-121).
            let mut target = crate::remove_dialog::RemoveTarget::entities(&sketch, entities);
            target.constraints = constraints;
            self.remove_request = Some(target);
            self.clear_selection(cx, scenes);
            return;
        }
        let p = DeleteParams {
            sketch,
            entities,
            constraints,
        };
        match cx
            .host
            .execute("sketch.delete", p.to_json(), ExecOptions::default())
        {
            Ok(res) => {
                Self::report_unlinked(cx, &res.result);
                self.clear_selection(cx, scenes);
            }
            Err(e) => cx
                .toasts
                .push(ToastKind::Error, Msg::SkDeleteFailed.fmt(&[&e])),
        }
    }

    /// Opens the value editor of an existing dimension.
    fn edit_dimension(&mut self, doc: &Document, scenes: &[SketchScene], d: DimHit) {
        let Some(scene) = scenes.get(d.sketch) else {
            return;
        };
        let Some(s) = sketch_of(doc, &scene.name) else {
            return;
        };
        let Some(c) = s.constraint(ConstraintId(d.constraint)) else {
            return;
        };
        // Symbole d'une contrainte géométrique : rien à modifier (revue doc 19, R-104).
        if c.value().is_none() {
            return;
        }
        let angular = c.is_angular();
        let driven = s.is_driven(ConstraintId(d.constraint));
        let name = doc
            .by_name(&scene.name)
            .and_then(|o| gustave_features::sketch_refs::dimension_name(o, d.constraint))
            .unwrap_or_default();
        let text = match doc
            .by_name(&scene.name)
            .and_then(|o| o.props.get(&format!("dim_{}", d.constraint)))
        {
            // Angle littéral affiché avec « ° » (R-406) ; relu tel quel par l'analyseur.
            // Nombres dans la langue de l'interface, comme sur le canevas (R-1126).
            Some(Value::Expr(src)) if !driven => {
                gustave_widgets::numfmt::localize(&gustave_shell::doc_view::degree_sign(src))
            }
            _ => s
                .measure(c)
                .map(|v| gustave_canvas2d::scene::value_text(v, angular))
                .unwrap_or_default(),
        };
        let at = scene
            .dims
            .iter()
            .find(|a| a.constraint == d.constraint)
            .map(|a| match a.offset {
                Some((dx, dy)) => Point2::new(a.anchor.x + dx, a.anchor.y + dy),
                None => self
                    .view
                    .transform
                    .to_world(dimension_layout(a, &self.view.transform).text_pos),
            })
            .unwrap_or(Point2::new(0.0, 0.0));
        self.editor = Some(DimEditor {
            sketch: scene.name.clone(),
            target: EditTarget::Existing {
                constraint: d.constraint,
                driven,
            },
            at,
            initial: text.clone(),
            text,
            angular,
            over: false,
            error: None,
            focus: true,
            create: None,
            reference: driven,
            focus_end: false,
            initial_name: name.clone(),
            name,
        });
    }

    /// « Create a parameter from this value » in the dimension editor (doc 17 E-21): an
    /// existing driving dimension whose value is unchanged is linked by
    /// `core.parameter.create_from` (the parameter takes its expression, the dimension
    /// becomes the parameter name: one undo step); otherwise the parameter is created
    /// with the typed value and the editor takes its name, validated with Enter.
    fn create_dimension_parameter(
        &mut self,
        cx: &mut ViewportContext<'_>,
        name: String,
        value: String,
    ) {
        let Some(ed) = self.editor.clone() else {
            return;
        };
        let stored = match &ed.target {
            EditTarget::Existing {
                constraint,
                driven: false,
            } => cx
                .host
                .doc()
                .by_name(&ed.sketch)
                .and_then(|o| o.props.get(&format!("dim_{constraint}")))
                .map(|v| (*constraint, v.clone())),
            _ => None,
        };
        let unchanged = |v: &Value| match v {
            Value::Expr(src) => src.trim() == ed.text.trim() || *src == value,
            _ => false,
        };
        let (op, params) = match stored {
            Some((c, v)) if unchanged(&v) => (
                "core.parameter.create_from",
                json!({"object": ed.sketch, "key": format!("dim_{c}"), "name": name}),
            ),
            _ => ("core.parameter.set", json!({"name": name, "value": value})),
        };
        match cx.host.execute(op, params, ExecOptions::default()) {
            Ok(_) if op == "core.parameter.create_from" => {
                self.editor = None;
                self.sketcher.clear_preview();
            }
            Ok(_) => {
                if let Some(ed) = &mut self.editor {
                    ed.text = name;
                    ed.focus = true;
                }
            }
            Err(e) => {
                if let Some(ed) = &mut self.editor {
                    ed.error = Some(gustave_shell::doc_view::op_error_text(&e));
                }
            }
        }
    }

    /// Validates the value editor (`driven`: create a reference dimension instead).
    fn commit_editor(&mut self, cx: &mut ViewportContext<'_>, driven: bool) {
        let Some(ed) = self.editor.clone() else {
            return;
        };
        let text = ed.text.trim().to_string();
        let unchanged = text == ed.initial.trim();
        // Cote d'une seule entité (longueur, rayon, diamètre, longueur d'arc) : 0 la réduit
        // à un point ; refusée comme une valeur négative (revue doc 19, lot H1, ESQ3-4).
        // Une distance entre deux entités peut rester nulle.
        if let EditTarget::New(p) = &ed.target
            && p.entities.len() == 1
            && !(driven || ed.reference)
            && !text.is_empty()
            && !unchanged
            && let Err(msg) = eval_typed(cx.host.doc(), &self.locals, &text, ed.angular)
        {
            if let Some(ed) = &mut self.editor {
                ed.error = Some(msg);
                ed.focus = true;
            }
            return;
        }
        let main = match &ed.target {
            EditTarget::New(p) => {
                // Case « cote de référence » cochée : cote mesurée (revue doc 19, R-116).
                let driven = driven || ed.reference;
                let mut p = p.clone();
                p.driven = driven;
                // Texte inchangé : la mesure exacte, pas sa valeur arrondie (R-1126).
                p.value = (!driven && !text.is_empty() && !unchanged).then(|| text.clone());
                Some(("sketch.dimension", p.to_json()))
            }
            // Rien de changé : Entrée referme simplement l'éditeur.
            EditTarget::Existing { driven, .. } if unchanged && *driven == ed.reference => None,
            // Bascule pilotante ↔ référence (R-116) : une seule étape d'annulation.
            EditTarget::Existing { constraint, driven } if *driven != ed.reference => Some((
                "sketch.set_driven",
                serde_json::to_value(SetDrivenParams {
                    sketch: ed.sketch.clone(),
                    constraint: *constraint,
                    driven: ed.reference,
                    value: (!ed.reference && !text.is_empty() && !unchanged).then(|| text.clone()),
                })
                .unwrap_or_default(),
            )),
            // Cote de référence restée de référence : sa valeur est mesurée.
            EditTarget::Existing { driven: true, .. } => None,
            EditTarget::Existing { constraint, .. } => Some((
                "sketch.set_dimension",
                json!({"sketch": ed.sketch, "constraint": constraint,
                       "value": dim_source(&text, ed.angular)}),
            )),
        };
        // Lot I1 (R-1702) : noms des cotes cliquées pendant la saisie et nouveau nom de la
        // cote éditée, dans la même étape d'annulation que la valeur (`core.batch`).
        let mut steps = Vec::new();
        if main.is_some() {
            steps.extend(self.name_steps(&ed.sketch, &text));
        }
        let new_name = ed.name.trim();
        if let EditTarget::Existing { constraint, .. } = ed.target
            && !new_name.is_empty()
            && new_name != ed.initial_name
        {
            steps.push(json!({"op": "sketch.name_dimension",
                "params": {"sketch": ed.sketch, "constraint": constraint, "name": new_name}}));
        }
        let op = main.as_ref().map_or("sketch.name_dimension", |(op, _)| *op);
        if let Some((op, params)) = main {
            steps.push(json!({"op": op, "params": params}));
        }
        let (exec_op, params) = match steps.len() {
            0 => {
                self.editor = None;
                return;
            }
            1 => {
                let mut st = steps.remove(0);
                let op = match st.get("op").and_then(serde_json::Value::as_str) {
                    Some(o) => o.to_string(),
                    None => return,
                };
                (op, st["params"].take())
            }
            // Étape d'annulation nommée par l'opération principale (« Modifier une cote »).
            _ => (
                "core.batch".to_string(),
                json!({
                    "label": gustave_widgets::i18n::operation_title(op).unwrap_or(op),
                    "steps": steps,
                }),
            ),
        };
        match cx.host.execute(&exec_op, params, ExecOptions::default()) {
            Ok(_) => {
                self.editor = None;
                self.dim_tool.clear();
                self.dim_preview = None;
                self.sketcher.clear_preview();
            }
            Err(e) => {
                let over = e.is(gustave_api::codes::SKETCH_OVER_CONSTRAINED);
                let msg = if over && op == "sketch.set_driven" {
                    Msg::SkDimReferenceRefused.text().to_string()
                } else {
                    gustave_shell::doc_view::op_error_text(&e)
                };
                if let Some(ed) = &mut self.editor {
                    ed.over = matches!(ed.target, EditTarget::New(_)) && over && !ed.reference;
                    ed.error = (!ed.over).then_some(msg);
                    ed.focus = true;
                }
            }
        }
    }

    /// Draws the value editor; returns `(validate, create driven, cancel)`. « Create a
    /// parameter from this value » is recorded in [`DimEditor::create`].
    fn editor_ui(&mut self, ui: &mut egui::Ui, doc: &Document) -> (bool, bool, bool) {
        let pending = self
            .editor
            .as_ref()
            .map(|e| self.pending_of(&e.sketch))
            .unwrap_or_default();
        let locals = &self.locals;
        let Some(ed) = &mut self.editor else {
            return (false, false, false);
        };
        let at = pos(self.view.transform.to_screen(ed.at));
        let id = egui::Id::unique("sk-dim-editor");
        let infos = crate::dialogs::param_infos(doc);
        let (mut ok, mut driven, mut cancel) = (false, false, false);
        // Bulle tenue dans le canevas (R-1106) : jamais par-dessus la barre d'outils.
        let canvas = ui.max_rect();
        egui::Area::new(id.with("area"))
            .order(egui::Order::Foreground)
            .fixed_pos(at + egui::vec2(-60.0, -16.0))
            .constrain_to(canvas)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    // Largeur fixe de la bulle : le message (erreur, sur-contrainte) passe à
                    // la ligne sur cette largeur au lieu d'un caractère par ligne (R-113).
                    ui.set_min_width(300.0);
                    ui.set_max_width(320.0);
                    // Libellé et champ sur une rangée ; la valeur calculée ou l'erreur du
                    // champ passent sous la rangée, à la largeur de la bulle (R-1106) :
                    // dans la rangée, le message n'avait plus de largeur et s'écrivait un
                    // caractère par ligne.
                    let angular = ed.angular;
                    ui.horizontal(|ui| {
                        ui.label(Msg::SkDimValue.text());
                        let eval = |p: &ParsedInput| typed_preview(doc, locals, p, angular);
                        // Champ de valeur commun (E-20/E-21) : complétion des paramètres,
                        // `fx`, valeur calculée, création d'un paramètre.
                        let r = ValueField::new("sk-dim-editor", &ed.text)
                            .params(&infos)
                            .evaluator(&eval)
                            .width(190.0)
                            .hide_value()
                            .invalid(ed.error.is_some())
                            .create_parameter(Msg::SkDimParamBase.text())
                            .show(ui);
                        // Nom accessible : le libellé, pas la valeur (pilote P-17).
                        let _ = r.response.clone().accessible_name(Msg::SkDimValue.text());
                        if std::mem::take(&mut ed.focus_end) {
                            // Nom de cote inséré (lot I1) : curseur en fin de texte.
                            r.response.request_focus();
                            let id = ValueField::edit_id("sk-dim-editor");
                            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), id) {
                                let end = egui::text::CCursor::new(r.text.chars().count());
                                st.cursor
                                    .set_char_range(Some(egui::text::CCursorRange::one(end)));
                                st.store(ui.ctx(), id);
                            }
                        } else if std::mem::take(&mut ed.focus) {
                            r.response.request_focus();
                            // Valeur préremplie sélectionnée : la frappe la remplace (R-112).
                            let id = ValueField::edit_id("sk-dim-editor");
                            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), id) {
                                let all = egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(0),
                                    egui::text::CCursor::new(r.text.chars().count()),
                                );
                                st.cursor.set_char_range(Some(all));
                                st.store(ui.ctx(), id);
                            }
                        }
                        if r.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            ok = true;
                        }
                        if r.text != ed.text {
                            ed.error = None;
                            // Taper une valeur dans une cote de référence la rend pilotante.
                            if matches!(ed.target, EditTarget::Existing { driven: true, .. }) {
                                ed.reference = false;
                            }
                        }
                        ed.text = r.text;
                        if let Some(c) = r.create_parameter {
                            ed.create = Some((c.name, dim_source(&c.value, angular)));
                        }
                    });
                    // Une seule erreur à la fois : celle du champ (« abc » n'est pas un
                    // paramètre connu) dit mieux pourquoi que l'échec de la validation.
                    let line = editor_line(doc, locals, &pending, ed);
                    let field_refused = line.as_ref().is_some_and(|(_, refused)| *refused);
                    if let Some((text, refused)) = line {
                        let p = gustave_widgets::style::theme(ui.ctx()).palette;
                        let color = if refused { p.danger } else { p.text_muted }.to_egui();
                        ui.add(
                            egui::Label::new(egui::RichText::new(text).small().color(color)).wrap(),
                        );
                    }
                    // Nom de la cote, repris par les autres cotes (lot I1, R-1702) : champ
                    // libre, vide tant que la cote n'en a pas.
                    if matches!(ed.target, EditTarget::Existing { .. }) {
                        ui.horizontal(|ui| {
                            ui.label(Msg::SkDimName.text())
                                .on_hover_text(Msg::SkDimNameHint.text());
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut ed.name)
                                    .id(egui::Id::unique("sk-dim-name"))
                                    .desired_width(120.0),
                            );
                            let _ = r.clone().accessible_name(Msg::SkDimName.text());
                            if r.changed() {
                                ed.error = None;
                            }
                            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                ok = true;
                            }
                        });
                    }
                    // Bascule pilotante ↔ référence (revue doc 19, R-116).
                    if gustave_widgets::controls::checkbox(
                        ui,
                        &mut ed.reference,
                        Msg::SkDimReference.text(),
                    )
                    .changed()
                    {
                        ed.error = None;
                        ed.over = false;
                        // Le focus revient au champ : Entrée valide encore (R-1107).
                        ed.focus = true;
                    }
                    if ed.over {
                        ui.label(
                            egui::RichText::new(Msg::SkDimOver.text())
                                .color(ui.visuals().warn_fg_color),
                        );
                        ui.horizontal(|ui| {
                            driven = Button::new(Msg::SkDimCreateDriven.text())
                                .primary()
                                .height(24.0)
                                .show(ui)
                                .clicked();
                            cancel = Button::new(Msg::Cancel.text())
                                .height(24.0)
                                .show(ui)
                                .clicked();
                        });
                    } else if let Some(e) = ed.error.as_ref().filter(|_| !field_refused) {
                        ui.label(
                            egui::RichText::new(Msg::SkDimFailed.fmt(&[e]))
                                .small()
                                .color(ui.visuals().error_fg_color),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new(Msg::SkDimValueHintRef.text())
                                .small()
                                .weak(),
                        );
                    }
                });
            });
        // Entrée lue au niveau de la bulle (R-1107) : après un clic sur la case « Cote de
        // référence », le focus n'est plus dans le champ, Entrée valide quand même.
        let field = ValueField::edit_id("sk-dim-editor");
        if !ok
            && !ui.ctx().memory(|m| m.has_focus(field))
            && !ui
                .ctx()
                .memory(|m| m.has_focus(egui::Id::unique("sk-dim-name")))
            && ui.input(|i| i.key_pressed(Key::Enter))
        {
            ok = true;
        }
        // Cote refusée (sur-contrainte) : Entrée crée la cote de référence proposée.
        let over = ed.over;
        (ok && !over, driven || (ok && over), cancel)
    }

    /// Dynamic input fields near the cursor while a shape is in progress (E-11).
    /// Returns `true` when Enter was pressed in a field (validate the step).
    fn dyn_input_ui(&mut self, ui: &mut egui::Ui, doc: &Document, cursor: Option<Point2>) -> bool {
        let Some(t) = self.sketcher.tool_state().cloned() else {
            self.dyn_input = DynInput::default();
            return false;
        };
        let fields = t.input_fields();
        let Some(cursor) = cursor.or(self.sketcher.last_cursor()) else {
            return false;
        };
        if fields.is_empty() {
            self.dyn_input.key = None;
            self.dyn_input.focus_last = None;
            // Plus de champ (forme validée) : les textes de l'étape passée ne comptent
            // plus (touche M, noms de cotes en attente, lot I1).
            self.dyn_input.texts.clear();
            return false;
        }
        let key = format!(
            "{:?}:{:?}:{}:{:?}",
            t.kind(),
            t.mode(),
            t.placed().len(),
            t.placed()
                .last()
                .map(|p| (p.at.x.to_bits(), p.at.y.to_bits()))
        );
        if self.dyn_input.key.as_deref() != Some(key.as_str()) {
            let focus = self
                .dyn_input
                .focus
                .filter(|_| self.dyn_input.key.is_none());
            self.dyn_input = DynInput {
                key: Some(key),
                texts: vec![String::new(); fields.len()],
                focus,
                select_all: false,
                pinned: None,
                create: None,
                focus_last: None,
            };
        }
        let ids: Vec<egui::Id> = (0..fields.len())
            .map(|i| ValueField::edit_id(("sk-dyn-field", i)))
            .collect();
        let focused = ids
            .iter()
            .position(|id| ui.ctx().memory(|m| m.has_focus(*id)));
        self.dyn_input.focus_last = focused;
        // Tab / Maj+Tab : champ suivant / précédent (le champ garde le focus clavier),
        // texte sélectionné ; un champ seul reboucle sur lui-même (lot J, J1, R-1901 : « 40
        // Tab 10 » donnait 4010).
        if let Some(i) = focused {
            let (tab, back) = ui.input(|inp| {
                (
                    inp.key_pressed(Key::Tab) && !inp.modifiers.shift,
                    inp.key_pressed(Key::Tab) && inp.modifiers.shift,
                )
            });
            let n = fields.len();
            if tab {
                self.dyn_input.focus = Some((i + 1) % n);
                self.dyn_input.select_all = true;
            } else if back {
                self.dyn_input.focus = Some((i + n - 1) % n);
                self.dyn_input.select_all = true;
            }
        }
        // Au-dessus à droite du curseur (les cotes fantômes sont dessous et à droite de la
        // forme) ; figés dès qu'une valeur est tapée, pour pouvoir les cliquer.
        let active = focused.is_some() || self.dyn_input.texts.iter().any(|t| !t.is_empty());
        // Du côté du curseur opposé à la forme (les cotes fantômes longent la forme), et
        // jamais sous la barre du haut (« Terminer l'esquisse », pastille d'état).
        let at = pos(self.view.transform.to_screen(cursor));
        let origin = t.placed().first().map_or(cursor, |p| p.at);
        let right = cursor.x >= origin.x;
        let rect = ui.max_rect();
        let below = cursor.y < origin.y || at.y < rect.top() + 110.0;
        let below = below && at.y < rect.bottom() - 110.0;
        let follow = at
            + egui::vec2(
                if right { 18.0 } else { -18.0 },
                if below { 22.0 } else { -14.0 },
            );
        let pivot = egui::Align2([
            if right {
                egui::Align::Min
            } else {
                egui::Align::Max
            },
            if below {
                egui::Align::Min
            } else {
                egui::Align::Max
            },
        ]);
        let anchor = if active {
            *self.dyn_input.pinned.get_or_insert(follow)
        } else {
            self.dyn_input.pinned = None;
            follow
        };
        let (_, invalid) = self.typed_values(doc, fields);
        let reason = invalid.iter().flatten().next().cloned();
        let infos = crate::dialogs::param_infos(doc);
        let mut enter = false;
        let mut create = None;
        let focus = self.dyn_input.focus.take();
        let select_all = std::mem::take(&mut self.dyn_input.select_all);
        egui::Area::new(egui::Id::unique("sk-dyn-area"))
            .order(egui::Order::Foreground)
            // Gardée dans le canevas (vague de contrôle, R-1124).
            .constrain_to(rect)
            .pivot(pivot)
            .fixed_pos(anchor)
            .interactable(true)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (i, f) in fields.iter().enumerate() {
                            let label = field_label(*f).text();
                            ui.label(label);
                            let angular = f.is_angular();
                            let live = live_value(&t, *f, cursor)
                                .map(|v| short(v, angular))
                                .unwrap_or_default();
                            let eval =
                                |p: &ParsedInput| typed_preview(doc, &self.locals, p, angular);
                            // Champ de valeur commun (doc 17 E-20) : unité, expression,
                            // nom de paramètre complété, marque `fx`, « Créer un
                            // paramètre depuis cette valeur » (E-21).
                            let r = ValueField::new(("sk-dyn-field", i), &self.dyn_input.texts[i])
                                .params(&infos)
                                .evaluator(&eval)
                                .hint(&live)
                                .width(dyn_field_width(&self.dyn_input.texts[i]))
                                .hide_value()
                                .lock_focus(true)
                                .empty_completions(false)
                                .invalid(invalid[i].is_some())
                                .create_parameter(label)
                                .show(ui);
                            if focus == Some(i) {
                                r.response.request_focus();
                                let len = r.text.chars().count();
                                let mut st = egui::TextEdit::load_state(ui.ctx(), ids[i])
                                    .unwrap_or_default();
                                let c = egui::text::CCursor::new(len);
                                let range = if select_all {
                                    egui::text::CCursorRange::two(egui::text::CCursor::new(0), c)
                                } else {
                                    egui::text::CCursorRange::one(c)
                                };
                                st.cursor.set_char_range(Some(range));
                                st.store(ui.ctx(), ids[i]);
                            }
                            if r.response.lost_focus()
                                && ui.input(|inp| inp.key_pressed(Key::Enter))
                            {
                                enter = true;
                            }
                            if let Some(c) = r.create_parameter {
                                create = Some((i, angular, c));
                            }
                            self.dyn_input.texts[i] = r.text;
                        }
                    });
                    match &reason {
                        // Raison du refus sous les champs (R-009).
                        Some(why) => {
                            let red = gustave_widgets::style::theme(ui.ctx()).palette.danger;
                            ui.label(
                                egui::RichText::new(Msg::SkDynInvalid.fmt(&[why]))
                                    .small()
                                    .color(red.to_egui()),
                            );
                        }
                        None => {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} · {}",
                                    Msg::SkDynHint.text(),
                                    Msg::SkDimPickHint.text()
                                ))
                                .small()
                                .weak(),
                            );
                        }
                    }
                });
            });
        if let Some((i, angular, c)) = create {
            self.dyn_input.create = Some((i, c.name, dim_source(&c.value, angular)));
        }
        // Le fantôme est recalculé par l'appelant (`Sketcher::refresh`).
        let (typed, invalid) = self.typed_values(doc, fields);
        self.sketcher.set_typed(typed);
        // Entrée refusée tant qu'un champ tapé est invalide (R-009) : sinon l'étape serait
        // validée à la position du curseur, sans la valeur tapée. Le champ garde le focus.
        if enter && let Some(i) = invalid.iter().position(Option::is_some) {
            self.dyn_input.focus = Some(i);
            return false;
        }
        enter
    }

    /// Values of the fields that evaluate, and why the others do not.
    fn typed_values(&self, doc: &Document, fields: &[InputField]) -> (Typed, Vec<Option<String>>) {
        let mut typed = Typed::default();
        let mut invalid = vec![None; fields.len()];
        for (i, f) in fields.iter().enumerate() {
            let text = self.dyn_input.texts.get(i).map(|t| t.trim()).unwrap_or("");
            if text.is_empty() {
                continue;
            }
            // Nombre de côtés d'un polygone : un entier, sans unité.
            if f.is_count() {
                match text.parse::<u32>() {
                    Ok(n) if (3..=64).contains(&n) => {
                        typed.set(*f, Some(TypedValue::new(f64::from(n), text)));
                    }
                    _ => invalid[i] = Some(text.to_string()),
                }
                continue;
            }
            match eval_typed(doc, &self.locals, text, f.is_angular()) {
                Ok(v) => typed.set(*f, Some(v)),
                Err(e) => invalid[i] = Some(if e.is_empty() { text.to_string() } else { e }),
            }
        }
        (typed, invalid)
    }

    /// Keyboard entry into the dynamic input fields when none has the focus: Tab focuses
    /// the second one (the first one has the implicit focus of typing), its text selected;
    /// typing starts the first one with what is typed — a number, a
    /// parameter name, a parenthesis (revue doc 19, R-111: the letters are not tool
    /// shortcuts while a shape is in progress, see [`SketchEditor::keyboard_captured`]).
    fn dyn_keyboard(&mut self, ui: &egui::Ui) {
        if self.dyn_input.key.is_none() || self.dyn_input.texts.is_empty() {
            return;
        }
        let in_progress = self.sketcher.tool_state().is_some_and(|t| !t.is_idle());
        let (tab, text) = ui.input(|i| {
            let text = i.events.iter().find_map(|e| match e {
                egui::Event::Text(t)
                    if t.starts_with(|c: char| {
                        // Virgule décimale française en tête aussi (`,5`, lot J, J1, R-1905).
                        c.is_ascii_digit()
                            || matches!(c, '.' | ',' | '-' | '+')
                            || in_progress && (c.is_alphabetic() || c == '(' || c == '_')
                    }) =>
                {
                    Some(t.clone())
                }
                _ => None,
            });
            (i.key_pressed(Key::Tab), text)
        });
        if tab {
            // Pas de navigation egui vers un autre widget (le bouton ☰) : le champ d'abord.
            ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Tab));
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        if let Some(t) = text {
            self.dyn_input.texts[0] = t;
            self.dyn_input.focus = Some(0);
        } else if tab {
            // Le premier champ a le focus implicite de la frappe directe : le premier Tab va
            // déjà au deuxième (lot J, J1, R-1901), ou reprend le seul champ, texte
            // sélectionné. Même règle que dans les dialogues de la pièce.
            self.dyn_input.focus = Some(1 % self.dyn_input.texts.len());
            self.dyn_input.select_all = true;
        }
    }
}

impl SketchEditor {
    /// Readable state of the editor for the scenario driver (`--script`): active tool,
    /// dynamic input fields, selection, dimension editor.
    pub fn script_state(&self) -> Vec<String> {
        let mut out = Vec::new();
        let tool = self.sketcher.tool_state();
        out.push(format!(
            "sketch.tool: {}",
            tool.map_or("none".to_string(), |t| format!("{:?}", t.kind()))
        ));
        if let Some(t) = tool {
            out.push(format!("sketch.mode: {}", t.mode().id()));
            let fields: Vec<String> = t
                .input_fields()
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let text = self.dyn_input.texts.get(i).map_or("", String::as_str);
                    format!("{f:?}={text:?}")
                })
                .collect();
            if !fields.is_empty() {
                out.push(format!("sketch.dynamic_input: {}", fields.join(", ")));
            }
        }
        // Un symbole de contrainte sélectionné (R-1120) est rangé avec les cotes dans
        // `sel_dims` : compté à part, d'après les annotations de cote de la scène (revue
        // doc 19, P-20).
        let scenes = self.cache.as_ref().map(|c| c.1.as_slice()).unwrap_or(&[]);
        let dimensions = self
            .sel_dims
            .iter()
            .filter(|d| {
                scenes
                    .get(d.sketch)
                    .is_some_and(|s| s.dims.iter().any(|a| a.constraint == d.constraint))
            })
            .count();
        out.push(format!(
            "sketch.selected: {} entities, {dimensions} dimensions, {} constraints",
            self.sel.len(),
            self.sel_dims.len() - dimensions
        ));
        if let Some(ed) = &self.editor {
            out.push(format!(
                "sketch.dimension_editor: text={:?} error={:?} reference={} over={}",
                ed.text, ed.error, ed.reference, ed.over
            ));
        }
        if !self.dim_tool.picks().is_empty() {
            out.push(format!(
                "sketch.dimension_tool: picks={:?} kind={:?}",
                self.dim_tool.picks(),
                self.dim_tool.forced()
            ));
        }
        if let Some((d, _)) = self.dim_menu {
            out.push(format!("sketch.dimension_menu: {}", d.constraint));
        }
        out.push(format!(
            "sketch.constraint_symbols: {}",
            if self.hide_glyphs { "hidden" } else { "shown" }
        ));
        out
    }
}

impl SketchEditor {
    /// Screen position of the sketch point `(x, y)` in the 2D view (tests).
    #[cfg(test)]
    pub fn screen_of(&self, x: f64, y: f64) -> egui::Pos2 {
        let p = self.view.transform.to_screen(Point2::new(x, y));
        egui::pos2(p.x, p.y)
    }

    /// Scripted tool session (`draw:<tool>:x,y;…[:v1|v2]`); returns `true` if `spec` is
    /// one.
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
        let dim_mode = *cx.active_tool == Some(DIMENSION_TOOL);
        // Ajuster / Prolonger (R-109) : outils de l'éditeur, pas du `Sketcher`.
        let trim_mode = match *cx.active_tool {
            Some(TRIM_TOOL) => Some(false),
            Some(EXTEND_TOOL) => Some(true),
            _ => None,
        };
        self.sync_tool(*cx.active_tool);
        if let Some(m) = self.script.as_ref().and_then(|s| s.mode) {
            self.choose_mode(m);
        }
        if !dim_mode {
            if !self.dim_tool.picks().is_empty() || self.dim_preview.is_some() {
                self.dim_tool.clear();
                self.dim_preview = None;
                self.sketcher.clear_preview();
            }
            if matches!(
                self.editor,
                Some(DimEditor {
                    target: EditTarget::New(_),
                    ..
                })
            ) {
                self.editor = None;
            }
        }
        // Aperçus terminés par le worker depuis l'image précédente.
        self.sketcher.poll(&HostClient(&mut *cx.host));
        if self.cache.as_ref().is_none_or(|(r, _)| *r != cx.revision) {
            let had = self.cache.as_ref().is_some_and(|(_, s)| !s.is_empty());
            let scenes = sketch_scenes(cx.host.doc());
            if !had && !scenes.is_empty() {
                self.view.request_fit();
            }
            if let Some((_, old)) = self.cache.take() {
                let before = (self.sel.len(), self.sel_dims.len());
                self.remap_selection(&old, &scenes);
                if (self.sel.len(), self.sel_dims.len()) != before {
                    self.write_selection(cx, &scenes);
                }
            }
            self.cache = Some((cx.revision, scenes));
        }
        if cx.fit_requested {
            self.view.request_fit();
        }
        let opts = RenderOptions {
            grid: cx.prefs.show_grid,
            dimensions: cx.prefs.show_dimensions,
            constraints: !self.hide_glyphs,
            ..RenderOptions::default()
        };

        // While dragging, the whole sketch is drawn from the live (dry-run) solution.
        let drag_scenes = self
            .sketcher
            .is_dragging()
            .then(|| self.ghost_scenes.as_ref().map(|g| g.1.clone()))
            .flatten();
        let mut base: Vec<SketchScene> = match drag_scenes {
            Some(s) => s,
            None => self.cache.as_ref().map(|c| c.1.clone()).unwrap_or_default(),
        };
        // Sélection changée ailleurs (arbre, propriétés) : la sélection multiple suit.
        if self.written.as_ref() != Some(&*cx.selection) {
            let sketch = cx
                .selection
                .object
                .as_ref()
                .and_then(|id| base.iter().position(|s| s.object_id == *id));
            self.sel = match (sketch, cx.selection.entity) {
                (Some(i), Some(e)) => vec![Hit {
                    sketch: i,
                    entity: e,
                }],
                _ => Vec::new(),
            };
            self.sel_dims.clear();
            self.written = Some(cx.selection.clone());
        }
        // Pointage de l'outil Cote (revue doc 19, R-101) : tolérance plus large, entités
        // prioritaires sur les cotes ; symboles des contraintes pointables (R-104).
        self.view.entities_first = dim_mode;
        self.view.tolerance = if dim_mode {
            DIMENSION_PICK_TOLERANCE_PX
        } else {
            PICK_TOLERANCE_PX
        };
        self.view.glyphs = !self.hide_glyphs;
        let sketch = Self::active_sketch(&base, cx.selection, self.current.as_deref());
        self.current.clone_from(&sketch);
        // Noms des cotes utilisables dans la valeur tapée (revue doc 19, lot I1, R-1702).
        let typed_in = match &self.editor {
            Some(ed) => Some(ed.sketch.clone()),
            None if self.dyn_input.key.is_some() => sketch.clone(),
            None => None,
        };
        self.locals = typed_in
            .map(|n| dim_refs::sketch_locals(cx.host.doc(), &n, &self.pending_of(&n)))
            .unwrap_or_default();
        // Références de l'esquisse éditée (R-102) ; seule elle est utilisable (R-103).
        self.sync_references(cx, sketch.as_deref());
        refs_tools::decorate(cx.host.doc(), &mut base, sketch.as_deref());
        self.append_underlay(cx.host.doc(), &mut base, sketch.as_deref());
        self.filter_glyphs(&mut base);
        // Entrer dans l'outil Cote reprend la sélection comme premiers choix.
        if dim_mode && !self.was_dim_mode {
            self.take_selection_as_picks(cx, &base);
        }
        self.was_dim_mode = dim_mode;
        // Préférence de navigation (R-510) : le bouton d'orbite de la vue 3D fait le
        // panoramique en esquisse (le bouton gauche reste au tracé).
        self.view.pan_button = sketch_pan_button(&cx.prefs.navigation);
        let frame = self.view.interact(ui, &base);
        let mut r = frame.response.clone();
        let sk = SketchContext {
            sketch,
            snap: self.snap_for(ui, &opts),
        };
        // Cotes tapées pendant le tracé : à 30 px de la forme quel que soit le zoom
        // (vague de contrôle, R-1118).
        self.sketcher
            .set_dimension_gap(Some(TYPED_DIM_GAP_PX / self.view.transform.scale));
        // … du côté du curseur, et jamais coupées par le bord du canevas : la zone visible,
        // moins la place d'une étiquette, borne leur position (revue doc 19, lot F, R-1118).
        let inner = frame
            .rect
            .shrink2(egui::vec2(TYPED_DIM_MARGIN_PX.0, TYPED_DIM_MARGIN_PX.1));
        let corner = |p: egui::Pos2| self.view.transform.to_world(ScreenPt::new(p.x, p.y));
        let (a, b) = (corner(inner.left_top()), corner(inner.right_bottom()));
        self.sketcher.set_dimension_frame(
            r.cursor_world.map(|(x, y)| [x, y]),
            (inner.width() > 0.0 && inner.height() > 0.0)
                .then(|| [a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)]),
        );
        let typing = ui.ctx().text_edit_focused();
        // Échap de l'image où un dialogue se ferme : pour le dialogue seulement (R-114).
        let dialog_closing = self.dialog_last || cx.dialog.is_some();
        self.dialog_last = cx.dialog.is_some();
        let (esc, enter, delete) = if typing {
            (false, false, false)
        } else {
            ui.input(|i| {
                (
                    i.key_pressed(Key::Escape),
                    i.key_pressed(Key::Enter),
                    i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                )
            })
        };
        let delete = delete || std::mem::take(&mut self.delete_requested);
        let mut esc = esc && !dialog_closing;
        // Champ dynamique qui avait le focus (pris ci-dessous par Échap) : un clic sur
        // une cote y insère son nom (lot I1).
        let dyn_focus = self.dyn_input.focus_last;
        // Échap dans un champ de saisie dynamique : le vider (il garde le focus), sans
        // abandonner la forme (R-114) ; dans un champ vide, Échap abandonne la forme
        // (vague de contrôle, R-1117 : il en fallait un troisième).
        if let Some(i) = self.dyn_input.focus_last.take().filter(|_| esc)
            && self.dyn_input.texts.get(i).is_some_and(|t| !t.is_empty())
        {
            self.dyn_input.texts[i].clear();
            self.dyn_input.focus = Some(i);
            esc = false;
        }
        // M : mode de construction suivant (lot I1), sinon frappe dans les champs.
        if !typing && !self.mode_key(ui) {
            self.dyn_keyboard(ui);
        }

        // Scripted session (documentation captures).
        let mut script_values = None;
        if let Some(script) = self.script.take() {
            let (clicks, rest) = script.points.split_at(script.points.len() - 1);
            for at in clicks {
                self.tool_click(cx, &sk_for(cx, &sk), *at);
            }
            self.scripted_cursor = rest.first().copied();
            script_values = Some(script.values);
        }
        let sk = sk_for(cx, &sk);

        // Échap ferme d'abord un menu ouvert ; clic droit sur une cote ou un symbole : son
        // menu (revue doc 19, R-104, R-116).
        let menu_open = self.dim_menu.is_some() || self.constrain_menu;
        if esc && menu_open {
            self.dim_menu = None;
            self.constrain_menu = false;
        } else if r.secondary_clicked
            && let Some(d) = r.hovered_dim
            && self.sketcher.tool().is_none()
            && self.editor.is_none()
        {
            let at = ui.input(|i| i.pointer.interact_pos()).unwrap_or_default();
            self.dim_menu = Some((d, at));
        // Échap en cascade : valeur en cours, cote ou forme en cours, outil, sélection.
        // Il ne quitte jamais l'esquisse (revue doc 19, lot H1, R-1502) : seul « Terminer
        // l'esquisse » (bouton, Ctrl+Entrée) en sort, comme dans les modeleurs courants.
        // L'outil part avant la sélection : celle faite avant l'outil (arbre, clic) reste
        // pour Suppr ou une contrainte.
        } else if esc || r.secondary_clicked {
            if self.editor.take().is_some() {
                self.sketcher.clear_preview();
                self.dim_preview = None;
            } else if dim_mode {
                if self.dim_tool.picks().is_empty() {
                    if esc {
                        *cx.active_tool = None;
                    }
                } else {
                    self.dim_tool.clear();
                }
                self.dim_preview = None;
                self.sketcher.clear_preview();
            } else if trim_mode.is_some() {
                if esc {
                    *cx.active_tool = None;
                }
            } else if self.sketcher.tool().is_some() || self.sketcher.is_dragging() {
                if self.sketcher.finish() && self.sketcher.tool().is_none() {
                    *cx.active_tool = None;
                }
                self.dyn_input = DynInput::default();
            } else if esc && (!self.sel.is_empty() || !self.sel_dims.is_empty()) {
                self.clear_selection(cx, &base);
            } else if esc {
                self.finish_hint(cx);
            }
            self.scripted_cursor = None;
        }
        // Entrée hors saisie : termine la polyligne en cours ; sinon rien (R-1502 : une
        // Entrée de trop après une cote ne quitte plus l'esquisse), avec un rappel.
        if enter && self.editor.is_none() {
            match self.sketcher.tool_state() {
                Some(t) if !t.is_idle() => {
                    if t.kind() == ToolKind::Line {
                        self.sketcher.finish();
                    }
                }
                _ if self.sketcher.is_dragging() || !self.dim_tool.picks().is_empty() => {}
                _ => self.finish_hint(cx),
            }
        }
        if delete && self.editor.is_none() && self.sketcher.tool().is_none() && !dim_mode {
            self.delete_selection(cx, &base);
        }
        // A scripted cursor wins until the real pointer moves.
        if ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
            self.scripted_cursor = None;
        }
        let cursor = self.scripted_cursor.or(r.cursor_world.map(p2));
        // Clic sur une cote pendant la saisie d'une valeur : son nom va dans le champ
        // (revue doc 19, lot I1, R-1702) ; le clic ne sert à rien d'autre.
        let typing_value = self.editor.is_some()
            || dyn_focus.is_some()
            || self.dyn_input.texts.iter().any(|t| !t.is_empty());
        // Pendant un tracé, un clic sur le texte d'une cote insère toujours son nom, même
        // sans saisie préalable (lot J, J1, R-1903) : il ne place jamais de point.
        let on_text = |d: DimHit| {
            let shape_fields = self.sketcher.tool().is_some()
                && self.dyn_input.key.is_some()
                && !self.dyn_input.texts.is_empty();
            shape_fields
                && ui.input(|i| i.pointer.interact_pos()).is_some_and(|at| {
                    dim_refs::on_dimension_text(&base, &self.view.transform, d, at)
                })
        };
        if let Some(d) = r.clicked_dim
            && (typing_value || on_text(d))
            && self.reference_click(ui.ctx(), cx, &base, d, dyn_focus)
        {
            r.clicked = None;
            r.clicked_dim = None;
            r.drag_started = None;
            r.double_clicked = false;
        }
        // A click in the view closes the value editor (cancel).
        let editor_open = self.editor.is_some();
        if editor_open && (r.clicked.is_some() || r.drag_started.is_some()) {
            self.editor = None;
            self.dim_preview = None;
            self.sketcher.clear_preview();
        }
        let double_dim = (r.double_clicked && !editor_open)
            .then_some(r.hovered_dim)
            .flatten();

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
        } else if dim_mode {
            self.dimension_tool(cx, &base, &r, cursor, editor_open);
        } else if let Some(extend) = trim_mode {
            self.trim_tool(cx, &base, &r, extend);
        } else {
            self.selection_mode(cx, &base, &r, &sk, double_dim, editor_open);
        }
        if let Some(d) = double_dim
            && self.editor.is_none()
            && self.sketcher.tool().is_none()
        {
            self.edit_dimension(cx.host.doc(), &base, d);
        }

        self.sync_pending_refs();
        // Saisie dynamique (après les clics : l'étape affichée est l'étape courante).
        if let Some(values) = script_values {
            // Valeurs tapées par un script de capture : remplies dans les champs.
            let _ = self.dyn_input_ui(ui, cx.host.doc(), cursor);
            for (i, v) in values.into_iter().enumerate() {
                if let Some(t) = self.dyn_input.texts.get_mut(i) {
                    *t = v;
                }
            }
        }
        let validate = self.dyn_input_ui(ui, cx.host.doc(), cursor);
        if self.sketcher.tool().is_some() {
            self.sketcher.refresh(&mut HostClient(cx.host), &sk);
            if validate {
                let r = self.sketcher.validate(&mut HostClient(cx.host), &sk);
                self.report_click(cx, r);
            }
        }
        if let Some((i, name, value)) = self.dyn_input.create.take() {
            // Paramètre créé depuis un champ de saisie dynamique : le champ prend son nom.
            match cx.host.execute(
                "core.parameter.set",
                json!({"name": name, "value": value}),
                ExecOptions::default(),
            ) {
                Ok(_) => {
                    if let Some(t) = self.dyn_input.texts.get_mut(i) {
                        *t = name;
                        self.dyn_input.focus = Some(i);
                    }
                }
                Err(e) => cx.toasts.push(
                    ToastKind::Error,
                    gustave_shell::doc_view::op_failed("core.parameter.set", &e),
                ),
            }
        }
        // Éditeur de valeur d'une cote.
        let (ok, driven, cancel) = self.editor_ui(ui, cx.host.doc());
        if let Some((name, value)) = self.editor.as_mut().and_then(|e| e.create.take()) {
            self.create_dimension_parameter(cx, name, value);
        }
        if ok || driven {
            self.commit_editor(cx, driven);
        } else if cancel {
            self.editor = None;
            self.dim_preview = None;
            self.sketcher.clear_preview();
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
        let mut scenes: Vec<SketchScene> = match (&self.ghost_scenes, self.sketcher.is_dragging()) {
            (Some((_, g)), true) => g.clone(),
            _ => self.cache.as_ref().map(|c| c.1.clone()).unwrap_or_default(),
        };
        refs_tools::decorate(cx.host.doc(), &mut scenes, self.current.as_deref());
        let current = self.current.clone();
        self.append_underlay(cx.host.doc(), &mut scenes, current.as_deref());
        self.filter_glyphs(&mut scenes);
        // Texte de cote en cours de déplacement : suit le curseur.
        if let Some((d, Some(at))) = self.dim_drag
            && let Some(a) = scenes
                .get_mut(d.sketch)
                .and_then(|s| s.dims.iter_mut().find(|a| a.constraint == d.constraint))
        {
            a.offset = Some((at.x - a.anchor.x, at.y - a.anchor.y));
        }

        let tools = self.tool_overlay(&scenes, &r);
        let selected_sketch = cx
            .selection
            .object
            .as_ref()
            .and_then(|id| scenes.iter().position(|s| s.object_id == *id));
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
        let hint = if let Some(extend) = trim_mode {
            if extend {
                Msg::SkHintExtend
            } else {
                Msg::SkHintTrim
            }
        } else if dim_mode {
            let ready = self
                .dim_tool
                .sketch()
                .and_then(|n| sketch_of(cx.host.doc(), n))
                .is_some_and(|s| self.dim_tool.ready(&s));
            match self.dim_tool.picks().len() {
                _ if self.editor.is_some() => Msg::SkDimValueHint,
                0 => Msg::SkHintDim0,
                1 if !ready => Msg::SkHintDimPoint,
                1 => Msg::SkHintDimOne,
                _ => Msg::SkHintDimTwoPlace,
            }
        } else if tool_active || hovering_point || !self.sel.is_empty() {
            self.mode_aware_hint()
        } else {
            Msg::ViewportHint
        };
        let overlay = ViewOverlay {
            chip: chip_scene.map(|i| status_chip(&scenes[i], cx.theme)),
            // Mode construction rappelé devant la consigne de l'outil (R-109).
            hint: Some({
                let mut h = if tool_active && self.sketcher.construction() {
                    format!("{} · {}", Msg::SkConstructionMode.text(), hint.text())
                } else {
                    hint.text().to_string()
                };
                // Rappel de la touche des modes (lot I1, R-1701).
                if tool_active && !self.sketcher.is_dragging() && self.has_modes() {
                    h = format!("{h} · {}", Msg::SkModeNext.text());
                }
                h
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
            selected: self.sel.first().copied(),
            selected_sketch,
            also_selected: self.sel.iter().skip(1).copied().collect(),
            hovered_dim: None,
            selected_dims: self.sel_dims.clone(),
            // Outil Cote : l'entité qu'un clic choisirait est franchement marquée (R-101).
            strong_hover: dim_mode,
        };
        self.view.paint(
            ui, &frame, &scenes, cx.theme, &opts, highlight, &overlay, &tools,
        );
        // Barre d'actions de la sélection (contraintes, cote, suppression).
        if !dim_mode && self.sketcher.tool().is_none() && !self.sketcher.is_dragging() {
            self.selection_bar(ui, cx, frame.rect, &scenes);
        }
        // Revue doc 19, lot 1a : type de cote, menus, symboles des contraintes.
        if dim_mode && self.editor.is_none() {
            self.kind_bar(ui, cx, frame.rect);
        }
        // Lot I1 (R-1701) : modes de construction de l'outil actif.
        if self.sketcher.tool().is_some() && !self.sketcher.is_dragging() {
            self.mode_bar(ui, frame.rect);
        }
        self.glyph_toggle(ui, frame.rect);
        self.dim_menu_ui(ui, cx, &scenes);
        if std::mem::take(&mut self.constrain_request) {
            let has_entities = self
                .selection_in(&scenes)
                .is_some_and(|(_, ents, _)| !ents.is_empty());
            if has_entities {
                self.constrain_menu = true;
                self.constrain_menu_rev = cx.revision;
            } else {
                cx.toasts.push(
                    ToastKind::Info,
                    Msg::SkConstrainNeedSelection.text().to_string(),
                );
            }
        }
        self.constrain_menu_ui(ui, cx, frame.rect, &scenes);
        if self.sketcher.is_dragging() || self.dim_drag.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if dim_mode && r.hovered_ui && r.hovered.is_none() && r.hovered_dim.is_none() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if self.sketcher.is_dragging()
            || self.scripted_cursor.is_some()
            || self.boxing.is_some()
            || self.dim_drag.is_some()
        {
            ui.ctx().request_repaint();
        }
    }

    /// Smart dimension tool: picks, ghost, placement, value editor.
    fn dimension_tool(
        &mut self,
        cx: &mut ViewportContext<'_>,
        base: &[SketchScene],
        r: &gustave_canvas2d::ViewResponse,
        cursor: Option<Point2>,
        editor_open: bool,
    ) {
        if editor_open {
            return;
        }
        let model = |doc: &Document, name: &str| sketch_of(doc, name);
        // Le curseur a quitté l'endroit du dernier choix : un clic sur place ne pose
        // jamais la cote de la première entité (revue doc 19, R-101).
        let moved = match (self.last_pick, cursor) {
            (Some(a), Some(c)) => {
                let t = &self.view.transform;
                let (a, c) = (t.to_screen(a), t.to_screen(c));
                (a.x - c.x).hypot(a.y - c.y) >= PLACE_MIN_TRAVEL_PX
            }
            _ => true,
        };
        // Deux entités choisies et fantôme affiché : le clic suivant pose la cote, même
        // sur une entité ou une cote (comme SolidWorks) ; Échap seul recommence
        // (revue doc 19, vague de contrôle, R-1109).
        let complete = self.dim_tool.picks().len() == 2 && self.dim_preview.is_some();
        if let Some(click) = r.clicked {
            match (click, r.clicked_dim) {
                (_, _) if complete && !moved => {}
                (Some(_), _) | (None, Some(_)) if complete => {
                    if self.place_dimension(cx, cursor) {
                        return;
                    }
                }
                // Les entités priment sur les cotes ; une cote ne s'édite qu'au double-clic.
                (Some(hit), _) => {
                    if let Some(scene) = base.get(hit.sketch)
                        && let Some(s) = model(cx.host.doc(), &scene.name)
                    {
                        self.dim_tool.pick(&scene.name, &s, hit.entity);
                        self.last_pick = cursor;
                        self.dim_preview = None;
                        self.sketcher.clear_preview();
                    }
                }
                (None, Some(_)) => {}
                (None, None) if self.dim_preview.is_none() || !moved => {}
                (None, None) => {
                    if self.place_dimension(cx, cursor) {
                        return;
                    }
                }
            }
        }
        // Fantôme : la cote (de référence, pour ne jamais échouer) suit le curseur.
        let s = self.dim_tool.sketch().and_then(|n| model(cx.host.doc(), n));
        match (s, cursor) {
            (Some(s), Some(c)) => match self.dim_tool.request(&s, c, None, true) {
                Some(p) => {
                    let j = p.to_json();
                    if self.dim_preview.as_ref() != Some(&j) {
                        self.sketcher.preview_op(
                            &mut HostClient(cx.host),
                            "sketch.dimension",
                            j.clone(),
                            &p.sketch,
                        );
                        self.dim_preview = Some(j);
                    }
                }
                None => {
                    if self.dim_preview.take().is_some() {
                        self.sketcher.clear_preview();
                    }
                }
            },
            _ => {
                if self.dim_preview.take().is_some() {
                    self.sketcher.clear_preview();
                }
            }
        }
    }

    /// Places the dimension of the picks at `cursor`: opens the value editor with the
    /// current measure. Returns `true` when the editor opened.
    fn place_dimension(&mut self, cx: &mut ViewportContext<'_>, cursor: Option<Point2>) -> bool {
        let s = self
            .dim_tool
            .sketch()
            .and_then(|n| sketch_of(cx.host.doc(), n));
        let (Some(s), Some(c)) = (s, cursor) else {
            return false;
        };
        let Some(p) = self.dim_tool.request(&s, c, None, false) else {
            return false;
        };
        let measured = infer_dimension(&s, &p.entities, p.kind)
            .ok()
            .and_then(|k| s.measure(&k).map(|v| (v, k.is_angular())));
        let (text, angular) = match measured {
            // Même texte que le canevas (R-1126) ; validé sans changement, la cote prend
            // la mesure exacte.
            Some((v, a)) => (gustave_canvas2d::scene::value_text(v, a), a),
            None => (String::new(), false),
        };
        self.editor = Some(DimEditor {
            sketch: p.sketch.clone(),
            target: EditTarget::New(p),
            at: c,
            initial: text.clone(),
            text,
            angular,
            over: false,
            error: None,
            focus: true,
            create: None,
            reference: false,
            focus_end: false,
            name: String::new(),
            initial_name: String::new(),
        });
        true
    }

    /// Selection mode: (multiple) selection, box selection, dragging points and dimension
    /// texts.
    fn selection_mode(
        &mut self,
        cx: &mut ViewportContext<'_>,
        base: &[SketchScene],
        r: &gustave_canvas2d::ViewResponse,
        sk: &SketchContext,
        double_dim: Option<DimHit>,
        editor_open: bool,
    ) {
        let add = r.modifiers.shift || r.modifiers.command || r.modifiers.ctrl;
        if let Some((start, hit)) = r.drag_started
            && !editor_open
        {
            match (hit, r.drag_start_dim, r.drag_start_entity) {
                (Some(hit), _, _) => {
                    if let Some(scene) = base.get(hit.sketch) {
                        let name = scene.name.clone();
                        self.sketcher
                            .begin_drag(&HostClient(cx.host), &name, hit.entity);
                    }
                }
                (None, Some(d), _) => self.dim_drag = Some((d, None)),
                (None, None, None) => self.boxing = Some(p2(start)),
                // Référence (axe, arête projetée) : jamais glissée ; la sélection par
                // fenêtre part de là (R-1108 : les axes traversent toute la vue).
                (None, None, Some(hit))
                    if base
                        .get(hit.sketch)
                        .is_some_and(|s| s.is_reference(hit.entity)) =>
                {
                    self.boxing = Some(p2(start));
                }
                // Ligne, cercle ou arc saisi hors de ses points : glissé entier (R-108).
                (None, None, Some(hit)) => {
                    if let Some(scene) = base.get(hit.sketch) {
                        let name = scene.name.clone();
                        self.sketcher.begin_drag_entity(
                            &HostClient(cx.host),
                            &name,
                            hit.entity,
                            p2(start),
                        );
                    }
                }
            }
        }
        if self.sketcher.is_dragging() {
            if let Some(c) = r.cursor_world.map(p2) {
                self.sketcher.pointer_moved(&mut HostClient(cx.host), sk, c);
            }
            if r.drag_stopped.is_some()
                && let Err(e) = self.sketcher.end_drag(&mut HostClient(cx.host))
            {
                cx.toasts.push(
                    ToastKind::Error,
                    Msg::DragFailed.fmt(&[&gustave_shell::doc_view::fault_text(&e)]),
                );
            }
        }
        if let Some((d, _)) = self.dim_drag {
            self.dim_drag = Some((d, r.cursor_world.map(p2)));
            if let Some(w) = r.drag_stopped {
                self.dim_drag = None;
                if let Some(scene) = base.get(d.sketch) {
                    let params = json!({"sketch": scene.name, "constraint": d.constraint,
                                        "at": [w.0, w.1]});
                    if let Err(e) =
                        cx.host
                            .execute("sketch.dimension.place", params, ExecOptions::default())
                    {
                        cx.toasts.push(
                            ToastKind::Error,
                            Msg::DragFailed.fmt(&[&gustave_shell::doc_view::op_error_text(&e)]),
                        );
                    }
                }
            }
        }
        if let (Some(a), Some(w)) = (self.boxing, r.drag_stopped) {
            self.boxing = None;
            self.box_select(cx, base, a, p2(w), add);
        }
        if self.boxing.is_some()
            && !r.dragging
            && r.drag_started.is_none()
            && r.drag_stopped.is_none()
        {
            self.boxing = None;
        }
        if double_dim.is_some() || editor_open {
            return;
        }
        if let Some(d) = r.clicked_dim {
            if add {
                match self.sel_dims.iter().position(|x| *x == d) {
                    Some(i) => {
                        self.sel_dims.remove(i);
                    }
                    None => self.sel_dims.push(d),
                }
            } else {
                self.sel.clear();
                self.sel_dims = vec![d];
            }
            self.write_selection(cx, base);
        } else if let Some(click) = r.clicked {
            match click {
                Some(hit) if add => {
                    match self.sel.iter().position(|x| *x == hit) {
                        Some(i) => {
                            self.sel.remove(i);
                        }
                        None => self.sel.push(hit),
                    }
                    self.write_selection(cx, base);
                }
                Some(hit) => {
                    self.sel = vec![hit];
                    self.sel_dims.clear();
                    self.write_selection(cx, base);
                }
                None if add => {}
                None => {
                    self.sel.clear();
                    self.sel_dims.clear();
                    *cx.selection = Selection::default();
                    self.written = Some(cx.selection.clone());
                }
            }
        }
    }

    /// Box selection in the active sketch (window left to right, crossing right to left).
    fn box_select(
        &mut self,
        cx: &mut ViewportContext<'_>,
        scenes: &[SketchScene],
        a: Point2,
        b: Point2,
        add: bool,
    ) {
        let i = cx
            .selection
            .object
            .as_ref()
            .and_then(|id| scenes.iter().position(|s| s.object_id == *id))
            .or((!scenes.is_empty()).then_some(0));
        let Some(i) = i else {
            return;
        };
        let hits: Vec<Hit> = box_select(&scenes[i], a, b)
            .into_iter()
            .map(|entity| Hit { sketch: i, entity })
            .collect();
        if !add {
            self.sel.clear();
            self.sel_dims.clear();
        }
        for h in hits {
            if !self.sel.contains(&h) {
                self.sel.push(h);
            }
        }
        if self.sel.is_empty() && self.sel_dims.is_empty() {
            *cx.selection = Selection {
                object: Some(scenes[i].object_id.clone()),
                entity: None,
            };
            self.written = Some(cx.selection.clone());
        } else {
            self.write_selection(cx, scenes);
        }
    }

    /// Tool overlay: ghost, inferred constraints, snap marker, guide, picks, selection
    /// box.
    fn tool_overlay(
        &self,
        scenes: &[SketchScene],
        r: &gustave_canvas2d::ViewResponse,
    ) -> ToolOverlay {
        let mut tools = ToolOverlay::default();
        if let (Some(g), Some((_, gs))) = (self.sketcher.ghost(), &self.ghost_scenes)
            && (g.op == "sketch.draw" || g.op == "sketch.dimension")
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
                SnapKind::Midpoint { .. } => Some(SnapMarker {
                    at: h.at,
                    kind: SnapMarkerKind::Midpoint,
                }),
                SnapKind::Quadrant { .. } => Some(SnapMarker {
                    at: h.at,
                    kind: SnapMarkerKind::Quadrant,
                }),
                SnapKind::Intersection { .. } => Some(SnapMarker {
                    at: h.at,
                    kind: SnapMarkerKind::Intersection,
                }),
                SnapKind::OnCurve { .. } => Some(SnapMarker {
                    at: h.at,
                    kind: SnapMarkerKind::OnCurve,
                }),
                // Coin de la pièce en arrière-plan (R-1605) : position seule.
                SnapKind::Guide => Some(SnapMarker {
                    at: h.at,
                    kind: SnapMarkerKind::Point,
                }),
                SnapKind::Free | SnapKind::Aligned { .. } => None,
            };
            if h.inference.is_some()
                && let Some(anchor) = self.sketcher.tool_state().and_then(|t| t.anchor())
            {
                tools.guide = Some((anchor, h.at));
            } else if let SnapKind::Aligned { from, .. } = h.kind {
                // Alignement sur un point survolé (R-1113) : pointillé depuis ce point.
                tools.guide = Some((from, h.at));
            }
            if let Some(e) = self.sketcher.error() {
                tools.message = Some((h.at, gustave_shell::doc_view::fault_text(e)));
            }
        }
        if let Some(t) = self.sketcher.tool_state() {
            tools.placed = t.placed().iter().map(|p| p.at).collect();
            // Rectangle 3 points, premier côté : il suit la longueur et l'angle tapés
            // (lot J, J1, R-1908).
            if let Some((a, b)) = self
                .sketcher
                .hover()
                .and_then(|h| t.pending_side(h, self.sketcher.typed()))
            {
                tools.ghost.push(gustave_canvas2d::scene::Prim {
                    entity: u32::MAX,
                    geom: Geom::Line(a, b),
                    construction: false,
                });
            }
        }
        if let Some(scene) = self
            .dim_tool
            .sketch()
            .and_then(|n| scenes.iter().find(|s| s.name == n))
        {
            tools.picked = scene
                .prims
                .iter()
                .filter(|p| self.dim_tool.picks().contains(&p.entity))
                .cloned()
                .collect();
        }
        if let (Some(a), Some((_, b))) = (self.boxing, r.drag_box) {
            tools.selection_box = Some((a, p2(b)));
        }
        tools
    }

    /// Floating bar of the actions available for the selection (E-31/E-32 in 2D).
    fn selection_bar(
        &mut self,
        ui: &mut egui::Ui,
        cx: &mut ViewportContext<'_>,
        rect: egui::Rect,
        scenes: &[SketchScene],
    ) {
        let Some((name, ents, dims)) = self.selection_in(scenes) else {
            return;
        };
        let Some(s) = sketch_of(cx.host.doc(), &name) else {
            return;
        };
        let kinds: Vec<(ConstrainKind, Msg)> = if ents.is_empty() {
            Vec::new()
        } else {
            // Essai à blanc de chaque contrainte, mis en cache par révision et sélection.
            let key = (cx.revision, name.clone(), ents.clone());
            match &self.bar_kinds {
                Some((k, kinds)) if *k == key => kinds.clone(),
                _ => {
                    let kinds: Vec<(ConstrainKind, Msg)> = CONSTRAIN_KINDS
                        .iter()
                        .copied()
                        .filter(|(k, _)| constraint_applies(&s, *k, &ents))
                        .collect();
                    self.bar_kinds = Some((key, kinds.clone()));
                    kinds
                }
            }
        };
        let can_dim = !ents.is_empty() && infer_dimension(&s, &ents, DimensionKind::Auto).is_ok();
        let mut action: Option<Action> = None;
        egui::Area::new(egui::Id::unique("sk-selection-bar"))
            .order(egui::Order::Foreground)
            // Gardée dans le canevas (vague de contrôle, R-1124).
            .constrain_to(rect)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(egui::pos2(rect.center().x, rect.bottom() - 44.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.set_max_width(bottom_bar_width(rect));
                        ui.label(
                            egui::RichText::new(
                                Msg::SkSelection.fmt(&[&(ents.len() + dims.len())]),
                            )
                            .weak(),
                        );
                        for (k, label) in &kinds {
                            if Button::new(label.text())
                                .icon(modes::constrain_icon(*k))
                                .height(24.0)
                                .show(ui)
                                .clicked()
                            {
                                action = Some(Action::Constrain(*k));
                            }
                        }
                        if can_dim
                            && Button::new(Msg::SkDimensionSelection.text())
                                .icon(gustave_widgets::Icon::Dimension)
                                .height(24.0)
                                .show(ui)
                                .clicked()
                        {
                            action = Some(Action::Dimension);
                        }
                        if Button::new(Msg::SkDeleteSelection.text())
                            .icon(gustave_widgets::Icon::Erase)
                            .height(24.0)
                            .show(ui)
                            .clicked()
                        {
                            action = Some(Action::Delete);
                        }
                    });
                });
            });
        match action {
            Some(Action::Constrain(kind)) => {
                let p = ConstrainParams {
                    sketch: name,
                    kind,
                    entities: ents,
                };
                if let Err(e) =
                    cx.host
                        .execute("sketch.constrain", p.to_json(), ExecOptions::default())
                {
                    cx.toasts
                        .push(ToastKind::Error, Msg::SkConstrainFailed.fmt(&[&e]));
                }
            }
            // L'outil Cote reprend la sélection en y entrant (R-101).
            Some(Action::Dimension) => *cx.active_tool = Some(DIMENSION_TOOL),
            Some(Action::Delete) => self.delete_selection(cx, scenes),
            None => {}
        }
    }
}

// --- Revue doc 19, lot 1a : choix du type de cote (R-110), menu d'une cote ou d'un
// --- symbole (R-104, R-116), symboles des contraintes (R-104), bouton « Contrainte » (R-106).

/// Label of a dimension kind in the kind bar.
fn kind_label(k: DimensionKind) -> Msg {
    match k {
        DimensionKind::Auto => Msg::SkDimKindAuto,
        DimensionKind::Distance => Msg::SkDimKindDistance,
        DimensionKind::Horizontal => Msg::SkDimKindHorizontal,
        DimensionKind::Vertical => Msg::SkDimKindVertical,
        DimensionKind::Angle => Msg::SkDimKindAngle,
        DimensionKind::Radius => Msg::SkDimKindRadius,
        DimensionKind::Diameter => Msg::SkDimKindDiameter,
        DimensionKind::MinDistance => Msg::SkDimKindMin,
        DimensionKind::MaxDistance => Msg::SkDimKindMax,
        DimensionKind::ArcLength => Msg::SkDimKindArcLength,
    }
}

/// Selection a constraint kind expects (constraint menu).
fn expected_selection(k: ConstrainKind) -> Msg {
    match k {
        ConstrainKind::Horizontal | ConstrainKind::Vertical => Msg::SkExpectLines,
        ConstrainKind::Parallel | ConstrainKind::Perpendicular => Msg::SkExpectTwoLines,
        ConstrainKind::Equal => Msg::SkExpectEqual,
        ConstrainKind::Coincident => Msg::SkExpectCoincident,
        ConstrainKind::Tangent => Msg::SkExpectTangent,
        ConstrainKind::Midpoint => Msg::SkExpectMidpoint,
        ConstrainKind::Symmetric => Msg::SkExpectSymmetric,
        ConstrainKind::Fix => Msg::SkExpectFix,
    }
}

/// Rows of the constraint menu: every kind, with the reason it is unavailable.
fn constrain_rows(
    s: &gustave_sketch::Sketch,
    entities: &[u32],
) -> Vec<(ConstrainKind, Msg, Option<String>)> {
    CONSTRAIN_KINDS
        .iter()
        .map(|(k, label)| {
            // La sélection est testée avant l'essai à blanc (R-1114).
            let reason = match constraint_verdict(s, *k, entities) {
                ConstrainVerdict::Applies => None,
                ConstrainVerdict::WrongSelection => {
                    Some(Msg::SkConstrainExpects.fmt(&[&expected_selection(*k).text()]))
                }
                ConstrainVerdict::Present => Some(Msg::SkConstrainPresent.text().to_string()),
                ConstrainVerdict::Redundant => Some(Msg::SkConstrainRedundant.text().to_string()),
                ConstrainVerdict::Conflicting => {
                    Some(Msg::SkConstrainConflicting.text().to_string())
                }
                ConstrainVerdict::Collapses => Some(Msg::SkConstrainCollapses.text().to_string()),
            };
            (*k, *label, reason)
        })
        .collect()
}

/// What the context menu of a dimension asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DimMenuChoice {
    Edit,
    ToggleDriven,
    Delete,
}

impl SketchEditor {
    /// Kind bar of the dimension tool (revue doc 19, R-110): « from the cursor » or one of
    /// the kinds the picks allow.
    fn kind_bar(&mut self, ui: &mut egui::Ui, cx: &mut ViewportContext<'_>, rect: egui::Rect) {
        let Some(name) = self.dim_tool.sketch().map(str::to_string) else {
            return;
        };
        let Some(s) = sketch_of(cx.host.doc(), &name) else {
            return;
        };
        if !self.dim_tool.ready(&s) {
            return;
        }
        let kinds = self.dim_tool.kinds(&s);
        if kinds.len() < 2 {
            return;
        }
        let current = self.dim_tool.forced();
        let mut chosen: Option<Option<DimensionKind>> = None;
        egui::Area::new(egui::Id::unique("sk-dim-kind-bar"))
            .order(egui::Order::Foreground)
            // Gardée dans le canevas (vague de contrôle, R-1124).
            .constrain_to(rect)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(egui::pos2(rect.center().x, rect.bottom() - 44.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.set_max_width(bottom_bar_width(rect));
                        ui.label(egui::RichText::new(Msg::SkDimKindLabel.text()).weak());
                        if Button::new(Msg::SkDimKindAuto.text())
                            .selected(current.is_none())
                            .tooltip(Msg::SkDimKindAutoHint.text())
                            .height(24.0)
                            .show(ui)
                            .clicked()
                        {
                            chosen = Some(None);
                        }
                        for k in &kinds {
                            if Button::new(kind_label(*k).text())
                                .selected(current == Some(*k))
                                .height(24.0)
                                .show(ui)
                                .clicked()
                            {
                                chosen = Some(Some(*k));
                            }
                        }
                    });
                });
            });
        if let Some(k) = chosen {
            self.dim_tool.set_kind(&s, k);
            ui.ctx().request_repaint();
        }
    }

    /// Button showing or hiding the constraint symbols (revue doc 19, R-104).
    fn glyph_toggle(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        egui::Area::new(egui::Id::unique("sk-glyph-toggle"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(rect.right_top() + egui::vec2(-12.0, 12.0))
            .show(ui.ctx(), |ui| {
                if Button::new(Msg::SkShowConstraints.text())
                    .icon(gustave_widgets::Icon::Constraint)
                    .selected(!self.hide_glyphs)
                    .tooltip(Msg::SkShowConstraintsHint.text())
                    .height(24.0)
                    .show(ui)
                    .clicked()
                {
                    self.hide_glyphs = !self.hide_glyphs;
                }
                // Coïncidences masquables (vague de contrôle, R-1123) : les plus nombreuses
                // sur une forme composée.
                if !self.hide_glyphs
                    && Button::new(Msg::SkShowCoincidences.text())
                        .selected(!self.hide_coincident)
                        .tooltip(Msg::SkShowCoincidencesHint.text())
                        .height(22.0)
                        .show(ui)
                        .clicked()
                {
                    self.hide_coincident = !self.hide_coincident;
                }
            });
    }

    /// Removes the coincidence symbols when they are hidden (R-1123).
    fn filter_glyphs(&self, scenes: &mut [SketchScene]) {
        if self.hide_coincident {
            for s in scenes {
                s.glyphs
                    .retain(|g| g.symbol != gustave_canvas2d::ConstraintSymbol::Coincident);
            }
        }
    }

    /// Context menu of a dimension or a constraint symbol (right click): edit, switch
    /// driving ↔ reference (R-116), delete (R-104).
    fn dim_menu_ui(
        &mut self,
        ui: &mut egui::Ui,
        cx: &mut ViewportContext<'_>,
        scenes: &[SketchScene],
    ) {
        let Some((d, at)) = self.dim_menu else {
            return;
        };
        let model = scenes
            .get(d.sketch)
            .and_then(|scene| Some((scene.name.clone(), sketch_of(cx.host.doc(), &scene.name)?)));
        let Some((name, s)) = model else {
            self.dim_menu = None;
            return;
        };
        let Some(c) = s.constraint(ConstraintId(d.constraint)) else {
            self.dim_menu = None;
            return;
        };
        let dimensional = c.value().is_some();
        let driven = s.is_driven(ConstraintId(d.constraint));
        let mut choice = None;
        let area = egui::Area::new(egui::Id::unique("sk-dim-menu"))
            .order(egui::Order::Foreground)
            // Gardée dans le canevas (vague de contrôle, R-1124).
            .constrain_to(ui.max_rect())
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(200.0);
                    ui.vertical(|ui| {
                        let mut item = |ui: &mut egui::Ui, label: Msg, c: DimMenuChoice| {
                            if Button::new(label.text())
                                .ghost()
                                .height(24.0)
                                .show(ui)
                                .clicked()
                            {
                                choice = Some(c);
                            }
                        };
                        if dimensional {
                            item(ui, Msg::SkDimMenuEdit, DimMenuChoice::Edit);
                            let toggle = if driven {
                                Msg::SkDimMenuMakeDriving
                            } else {
                                Msg::SkDimMenuMakeReference
                            };
                            item(ui, toggle, DimMenuChoice::ToggleDriven);
                        }
                        item(ui, Msg::SkDimMenuDelete, DimMenuChoice::Delete);
                    });
                });
            });
        let outside = ui.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer();
        if choice.is_some() || outside {
            self.dim_menu = None;
        }
        match choice {
            Some(DimMenuChoice::Edit) => self.edit_dimension(cx.host.doc(), scenes, d),
            Some(DimMenuChoice::ToggleDriven) => {
                let p = SetDrivenParams {
                    sketch: name,
                    constraint: d.constraint,
                    driven: !driven,
                    value: None,
                };
                let params = serde_json::to_value(p).unwrap_or_default();
                if let Err(e) = cx
                    .host
                    .execute("sketch.set_driven", params, ExecOptions::default())
                {
                    let msg = if e.is(gustave_api::codes::SKETCH_OVER_CONSTRAINED) {
                        Msg::SkDimReferenceRefused.text().to_string()
                    } else {
                        Msg::SkDimFailed.fmt(&[&e])
                    };
                    cx.toasts.push(ToastKind::Error, msg);
                }
            }
            Some(DimMenuChoice::Delete) => {
                let p = DeleteParams {
                    sketch: name,
                    entities: Vec::new(),
                    constraints: vec![d.constraint],
                };
                match cx
                    .host
                    .execute("sketch.delete", p.to_json(), ExecOptions::default())
                {
                    Ok(res) => {
                        Self::report_unlinked(cx, &res.result);
                        self.sel_dims.retain(|x| *x != d);
                    }
                    Err(e) => cx
                        .toasts
                        .push(ToastKind::Error, Msg::SkDeleteFailed.fmt(&[&e])),
                }
            }
            None => {}
        }
    }

    /// Constraint menu of the selection (tool-bar « Contrainte », revue doc 19, R-106):
    /// every kind, the unavailable ones disabled with the selection they expect.
    fn constrain_menu_ui(
        &mut self,
        ui: &mut egui::Ui,
        cx: &mut ViewportContext<'_>,
        rect: egui::Rect,
        scenes: &[SketchScene],
    ) {
        if !self.constrain_menu {
            return;
        }
        // Menu resté ouvert après une contrainte posée par la barre de sélection : il
        // masquait les clics suivants (ESQ3-14).
        if cx.revision != self.constrain_menu_rev {
            self.constrain_menu = false;
            return;
        }
        let sel = self
            .selection_in(scenes)
            .filter(|(_, ents, _)| !ents.is_empty());
        let Some((name, ents, _)) = sel else {
            self.constrain_menu = false;
            return;
        };
        let key = (cx.revision, name.clone(), ents.clone());
        let rows = match &self.constrain_rows {
            Some((k, rows)) if *k == key => rows.clone(),
            _ => {
                let Some(s) = sketch_of(cx.host.doc(), &name) else {
                    self.constrain_menu = false;
                    return;
                };
                let rows = constrain_rows(&s, &ents);
                self.constrain_rows = Some((key, rows.clone()));
                rows
            }
        };
        let (mut apply, mut close) = (None, false);
        egui::Area::new(egui::Id::unique("sk-constrain-menu"))
            .order(egui::Order::Foreground)
            // Gardée dans le canevas (vague de contrôle, R-1124).
            .constrain_to(rect)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(egui::pos2(rect.center().x, rect.bottom() - 90.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(egui::RichText::new(Msg::SkConstrainMenuTitle.text()).strong());
                    egui::Grid::new("sk-constrain-grid")
                        .num_columns(2)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            for (k, label, reason) in &rows {
                                if Button::new(label.text())
                                    .icon(modes::constrain_icon(*k))
                                    .enabled(reason.is_none())
                                    .min_width(120.0)
                                    .height(24.0)
                                    .show(ui)
                                    .clicked()
                                {
                                    apply = Some(*k);
                                }
                                ui.label(
                                    egui::RichText::new(reason.as_deref().unwrap_or(""))
                                        .small()
                                        .weak(),
                                );
                                ui.end_row();
                            }
                        });
                    // « Fermer » à droite, comme le pied des dialogues (lot K, K4, R-2162) :
                    // rien n'est à annuler tant qu'aucune contrainte n'est posée.
                    let w = ui.min_rect().width();
                    ui.allocate_ui_with_layout(
                        egui::vec2(w, 24.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            close = Button::new(Msg::Close.text())
                                .ghost()
                                .height(24.0)
                                .show(ui)
                                .clicked();
                        },
                    );
                });
            });
        if let Some(kind) = apply {
            let p = ConstrainParams {
                sketch: name,
                kind,
                entities: ents,
            };
            match cx
                .host
                .execute("sketch.constrain", p.to_json(), ExecOptions::default())
            {
                Ok(_) => self.constrain_menu = false,
                Err(e) => cx
                    .toasts
                    .push(ToastKind::Error, Msg::SkConstrainFailed.fmt(&[&e])),
            }
        } else if close {
            self.constrain_menu = false;
        }
    }
}

/// Action of the selection bar.
#[derive(Debug, Clone, Copy)]
enum Action {
    Constrain(ConstrainKind),
    Dimension,
    Delete,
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
        /// Keyboard modifiers held during the next frames.
        mods: Modifiers,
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
                mods: Modifiers::NONE,
            }
        }

        fn frame(&mut self, events: Vec<Event>) {
            let mut all = vec![Event::ModifiersChanged(self.mods)];
            all.extend(events);
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
                events: all,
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
                mods: _,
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
                modifiers: self.mods,
            }]);
        }

        fn text(&mut self, t: &str) {
            self.frame(vec![Event::Text(t.to_string())]);
        }

        /// Press at `a`, move to `b` in two steps, release.
        fn drag(&mut self, a: egui::Pos2, b: egui::Pos2) {
            self.frame(vec![Event::PointerMoved(a)]);
            self.button(a, PointerButton::Primary, true);
            let mid = pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            self.frame(vec![Event::PointerMoved(mid)]);
            self.frame(vec![Event::PointerMoved(b)]);
            self.button(b, PointerButton::Primary, false);
        }

        fn exec(&mut self, op: &str, params: serde_json::Value) -> serde_json::Value {
            self.host
                .execute(op, params, ExecOptions::default())
                .unwrap_or_else(|e| panic!("{op}: {e}"))
                .result
        }

        fn sketch_named(&self, name: &str) -> gustave_sketch::Sketch {
            gustave_sketch_tools::sketch_of(self.host.doc(), name).expect("sketch")
        }

        /// Screen position of the text of a dimension.
        fn dim_label(&self, constraint: u32) -> egui::Pos2 {
            let scenes = sketch_scenes(self.host.doc());
            let d = scenes
                .iter()
                .flat_map(|s| s.dims.iter())
                .find(|d| d.constraint == constraint)
                .expect("dimension");
            pos(dimension_layout(d, &self.wb.view.transform).text_pos)
        }

        fn undo_count(&self) -> usize {
            self.host.doc().undo_labels().len()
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

    // Tests de la revue doc 19, lot 1a (fichier propre au lot).
    mod lot1a {
        include!("sketch2d_lot1a_tests.rs");
    }

    // Tests de la vague de contrôle, lot A (éditeur de cote ; fichier propre au lot).
    mod vague_a {
        include!("sketch2d_vagueA_tests.rs");
    }
    // Tests de la revue doc 19, vague de contrôle, lot B (fichier propre au lot).
    mod vague_b {
        include!("sketch2d_vagueB_tests.rs");
    }
    // Tests de la revue doc 19, lot H1 (fichier propre au lot).
    mod lot_h1 {
        include!("sketch2d_lotH1_tests.rs");
    }
    // Tests de la revue doc 19, lot H3 (fichier propre au lot).
    mod lot_h3 {
        include!("sketch2d_lotH3_tests.rs");
    }
    // Tests de la revue doc 19, lot I1 (fichier propre au lot).
    mod lot_i1 {
        include!("sketch2d_lotI1_tests.rs");
    }
    // Tests du lot J, J1 (corrections de la vague 4 ; fichier propre au lot).
    mod lot_j1 {
        include!("sketch2d_lotJ1_tests.rs");
    }

    fn kinds(s: &gustave_sketch::Sketch) -> Vec<String> {
        s.constraints()
            .map(|(_, c)| c.kind_name().to_string())
            .collect()
    }

    #[test]
    fn mouse_draws_a_polyline_with_inferred_constraints_then_drags_a_point() {
        let mut h = Harness::new(Some("line"));
        // Positions exactes attendues : accrochage à la grille activé (désactivé par défaut).
        h.wb.toggle_grid_snap();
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

    fn line_len(s: &gustave_sketch::Sketch, id: u32) -> f64 {
        let (a, b) = s
            .line(gustave_sketch::LineId(gustave_sketch::EntityId(id)))
            .expect("line");
        a.distance(b)
    }

    fn rect_size(s: &gustave_sketch::Sketch) -> (f64, f64) {
        let (mut lo, mut hi) = (
            Point2::new(f64::MAX, f64::MAX),
            Point2::new(f64::MIN, f64::MIN),
        );
        for (id, _) in s.entities() {
            if let Ok(p) = s.point(gustave_sketch::PointId(id)) {
                lo = Point2::new(lo.x.min(p.x), lo.y.min(p.y));
                hi = Point2::new(hi.x.max(p.x), hi.y.max(p.y));
            }
        }
        (hi.x - lo.x, hi.y - lo.y)
    }

    fn dim_props(h: &Harness, sketch: &str) -> Vec<(String, String)> {
        let o = h.host.doc().by_name(sketch).expect("sketch");
        o.props
            .iter()
            .filter(|(k, _)| k.starts_with("dim_"))
            .map(|(k, v)| {
                let v = match v {
                    Value::Expr(e) => e.clone(),
                    other => format!("{other:?}"),
                };
                (k.clone(), v)
            })
            .collect()
    }

    /// Draws a 40 × 20 rectangle by typing its size in the dynamic input fields.
    fn typed_rectangle() -> Harness {
        let mut h = Harness::new(Some("rectangle"));
        h.frame(Vec::new());
        let a = h.screen(0.0, 0.0);
        h.click(a, PointerButton::Primary);
        assert_eq!(h.host.doc().undo_labels(), ["Create Sketch1"]);
        // Cursor somewhere up right: the fields follow it with the live size.
        h.frame(vec![Event::PointerMoved(h.screen(30.0, 15.0))]);
        assert_eq!(
            h.wb.sketcher.tool_state().expect("tool").input_fields(),
            [InputField::Width, InputField::Height]
        );
        // Typing a number starts the first field; Tab goes to the next one.
        h.text("40");
        assert_eq!(h.wb.dyn_input.texts, ["40", ""]);
        h.key(Key::Tab);
        h.text("20");
        assert_eq!(h.wb.dyn_input.texts, ["40", "20"]);
        // The ghost already has the typed size.
        let g = h.wb.sketcher.ghost().expect("ghost");
        let gs = gustave_sketch_tools::sketch_of(&g.doc, "Sketch1").expect("ghost sketch");
        let (w, hh) = rect_size(&gs);
        assert!(
            (w - 40.0).abs() < 1e-6 && (hh - 20.0).abs() < 1e-6,
            "{w} × {hh}"
        );
        assert_eq!(h.sketch().entities().count(), 0, "nothing applied yet");
        // Enter validates: one undo step, driving dimensions.
        h.key(Key::Enter);
        h
    }

    #[test]
    fn typed_rectangle_becomes_driving_dimensions_in_one_step() {
        let h = typed_rectangle();
        assert_eq!(
            h.host.doc().undo_labels(),
            ["Create Sketch1", "Draw rectangle (Sketch1)"]
        );
        let (w, hh) = rect_size(&h.sketch());
        assert!(
            (w - 40.0).abs() < 1e-6 && (hh - 20.0).abs() < 1e-6,
            "{w} × {hh}"
        );
        let dims: Vec<String> = dim_props(&h, "Sketch1")
            .into_iter()
            .map(|(_, v)| v)
            .collect();
        assert_eq!(dims, ["40 mm", "20 mm"]);
        // The tool stays active, the fields are reset for the next rectangle.
        assert_eq!(h.tool, Some("rectangle"));
        assert!(h.wb.sketcher.typed().is_empty());
    }

    #[test]
    fn typed_sessions_are_deterministic() {
        let a = typed_rectangle();
        let b = typed_rectangle();
        let sketch = |h: &Harness| h.host.doc().by_name("Sketch1").expect("s").props.clone();
        assert_eq!(sketch(&a), sketch(&b));
    }

    #[test]
    fn editing_a_dimension_in_place_moves_the_geometry_in_one_step() {
        let mut h = typed_rectangle();
        h.tool = None;
        h.frame(Vec::new());
        let (key, _) = dim_props(&h, "Sketch1")[0].clone();
        let id: u32 = key.trim_start_matches("dim_").parse().expect("id");
        // Double click on the width text: in-place editor with the driving expression.
        let at = h.dim_label(id);
        h.click(at, PointerButton::Primary);
        h.click(at, PointerButton::Primary);
        let ed = h.wb.editor.as_ref().expect("editor");
        // Texte localisé (espace insécable avant l'unité, R-1126).
        assert_eq!(ed.text.replace('\u{a0}', " "), "40 mm");
        let before = h.undo_count();
        h.wb.editor.as_mut().expect("editor").text = "55".into();
        h.frame(Vec::new());
        h.key(Key::Enter);
        assert!(h.wb.editor.is_none());
        assert_eq!(h.undo_count(), before + 1, "one undo step");
        let (w, hh) = rect_size(&h.sketch());
        assert!(
            (w - 55.0).abs() < 1e-6 && (hh - 20.0).abs() < 1e-6,
            "{w} × {hh}"
        );
        assert_eq!(dim_props(&h, "Sketch1")[0].1, "55 mm");
        h.host.undo().expect("undo");
        let (w, _) = rect_size(&h.sketch());
        assert!((w - 40.0).abs() < 1e-6);
    }

    #[test]
    fn dimension_tool_links_a_line_to_a_parameter() {
        let mut h = Harness::new(Some(DIMENSION_TOOL));
        h.exec(
            "core.parameter.set",
            json!({"name": "Longueur", "value": "30 mm"}),
        );
        h.exec("sketch.create", json!({"name": "S"}));
        let d = h.exec(
            "sketch.draw",
            json!({"sketch": "S", "shape": {"line": {"start": [0, 0], "end": [25, 10]}}}),
        );
        let line = d["entities"][0].as_u64().expect("line") as u32;
        h.frame(Vec::new());
        h.frame(Vec::new());
        // Pick the line, then click in empty space below it: value editor.
        h.click(h.screen(12.5, 5.0), PointerButton::Primary);
        assert_eq!(h.wb.dim_tool.picks(), [line]);
        h.frame(vec![Event::PointerMoved(h.screen(28.0, -3.0))]);
        h.frame(Vec::new());
        let g = h.wb.sketcher.ghost().expect("ghost dimension");
        assert_eq!(g.op, "sketch.dimension");
        h.click(h.screen(28.0, -3.0), PointerButton::Primary);
        let ed = h.wb.editor.as_ref().expect("editor");
        assert!(
            ed.text.replace('\u{a0}', " ").ends_with(" mm"),
            "{}",
            ed.text
        );
        h.wb.editor.as_mut().expect("editor").text = "Longueur".into();
        h.frame(Vec::new());
        let before = h.undo_count();
        h.key(Key::Enter);
        assert!(h.wb.editor.is_none(), "{:?}", h.wb.editor);
        assert_eq!(h.undo_count(), before + 1);
        assert!((line_len(&h.sketch_named("S"), line) - 30.0).abs() < 1e-6);
        // The parameter changes: the line follows.
        h.exec(
            "core.parameter.set",
            json!({"name": "Longueur", "value": "45 mm"}),
        );
        assert!((line_len(&h.sketch_named("S"), line) - 45.0).abs() < 1e-6);
        // Esc leaves the tool; Esc again keeps the sketch open and says how to leave it
        // (R-1502).
        h.key(Key::Escape);
        assert_eq!(h.tool, None);
        h.key(Key::Escape);
        assert!(
            h.toasts
                .items()
                .iter()
                .any(|t| t.text == Msg::SkFinishHint.text())
        );
    }

    #[test]
    fn over_constraining_dimension_is_offered_as_a_reference() {
        let mut h = typed_rectangle();
        h.tool = Some(DIMENSION_TOOL);
        h.frame(Vec::new());
        // The top line: its length is already fixed by the width and the H/V constraints.
        h.click(h.screen(20.0, 20.0), PointerButton::Primary);
        assert_eq!(h.wb.dim_tool.picks().len(), 1);
        h.frame(vec![Event::PointerMoved(h.screen(20.0, 30.0))]);
        h.click(h.screen(20.0, 30.0), PointerButton::Primary);
        assert!(h.wb.editor.is_some());
        let before = h.undo_count();
        h.frame(Vec::new());
        h.key(Key::Enter);
        let ed = h.wb.editor.as_ref().expect("still open");
        assert!(ed.over, "{ed:?}");
        assert_eq!(h.undo_count(), before, "nothing applied");
        // Enter again: reference (driven) dimension.
        h.wb.editor.as_mut().expect("editor").focus = true;
        h.frame(Vec::new());
        h.key(Key::Enter);
        assert!(h.wb.editor.is_none());
        assert_eq!(h.undo_count(), before + 1);
        let s = h.sketch();
        assert_eq!(s.driven().len(), 1);
    }

    #[test]
    fn box_selection_window_crossing_and_multiple_delete() {
        let mut h = Harness::new(None);
        h.exec("sketch.create", json!({"name": "S"}));
        let r = h.exec(
            "sketch.draw",
            json!({"sketch": "S", "shape": {"rectangle": {"corner": [0, 0], "opposite": [40, 20]}}}),
        );
        let c = h.exec(
            "sketch.draw",
            json!({"sketch": "S", "shape": {"circle": {"center": [70, 10], "radius": 5}}}),
        );
        let lines: Vec<u32> = r["entities"].as_array().expect("ids")[..4]
            .iter()
            .map(|v| v.as_u64().expect("id") as u32)
            .collect();
        let circle = c["entities"][0].as_u64().expect("circle") as u32;
        h.frame(Vec::new());
        h.frame(Vec::new());
        // Window (left to right) around the rectangle only.
        h.drag(h.screen(-5.0, 25.0), h.screen(45.0, -5.0));
        let sel: Vec<u32> = h.wb.sel.iter().map(|x| x.entity).collect();
        assert!(lines.iter().all(|l| sel.contains(l)), "{sel:?}");
        assert!(!sel.contains(&circle));
        // Crossing (right to left) touching the circle and the rectangle's right side.
        h.drag(h.screen(68.0, 30.0), h.screen(38.0, 12.0));
        let sel: Vec<u32> = h.wb.sel.iter().map(|x| x.entity).collect();
        assert!(sel.contains(&circle), "{sel:?}");
        assert!(sel.contains(&lines[1]), "right side touched: {sel:?}");
        assert!(!sel.contains(&lines[3]), "left side not touched: {sel:?}");
        // Shift+click adds the left side.
        h.mods = Modifiers::SHIFT;
        h.click(h.screen(0.0, 10.0), PointerButton::Primary);
        h.mods = Modifiers::NONE;
        assert!(h.wb.sel.iter().any(|x| x.entity == lines[3]));
        // Delete: one undo step for everything selected.
        let before = h.undo_count();
        h.key(Key::Delete);
        assert_eq!(h.undo_count(), before + 1);
        let s = h.sketch_named("S");
        assert!(s.entity(gustave_sketch::EntityId(circle)).is_none());
        assert!(s.entity(gustave_sketch::EntityId(lines[1])).is_none());
        assert!(s.entity(gustave_sketch::EntityId(lines[0])).is_some());
        assert!(h.wb.sel.is_empty());
    }

    #[test]
    fn enter_with_nothing_in_progress_keeps_the_sketch_and_hints_once() {
        let mut h = Harness::new(Some("line"));
        h.frame(Vec::new());
        h.click(h.screen(0.0, 0.0), PointerButton::Primary);
        // A polyline in progress: Enter ends it, the sketch stays open.
        h.key(Key::Enter);
        assert!(h.wb.sketcher.tool_state().is_some_and(|t| t.is_idle()));
        let hint = |h: &Harness| {
            h.toasts
                .items()
                .iter()
                .filter(|t| t.text == Msg::SkFinishHint.text())
                .count()
        };
        assert_eq!(hint(&h), 0);
        // Nothing in progress: Enter tells how to leave (once), it does not leave (R-1502).
        h.key(Key::Enter);
        h.key(Key::Enter);
        assert_eq!(hint(&h), 1);
    }

    #[test]
    fn typed_script_values_fill_the_fields() {
        let s = Script::parse("draw:rectangle:0,0;35,18:40|20").expect("script");
        assert_eq!(s.values, ["40", "20"]);
        let mut h = Harness::new(None);
        assert!(h.wb.initial("draw:rectangle:0,0;35,18:40|20"));
        h.frame(Vec::new());
        h.frame(Vec::new());
        assert_eq!(h.wb.dyn_input.texts, ["40", "20"]);
        let g = h.wb.sketcher.ghost().expect("ghost");
        let gs = gustave_sketch_tools::sketch_of(&g.doc, "Sketch1").expect("ghost sketch");
        let (w, hh) = rect_size(&gs);
        assert!(
            (w - 40.0).abs() < 1e-6 && (hh - 20.0).abs() < 1e-6,
            "{w} × {hh}"
        );
    }

    // ------------------------------------------------------------ lot 0a (doc 19)

    #[test]
    fn enter_is_refused_while_a_typed_field_is_invalid() {
        // R-009 : Entrée avec un champ invalide ne trace pas à la position du curseur.
        let mut h = Harness::new(Some("rectangle"));
        h.frame(Vec::new());
        let a = h.screen(0.0, 0.0);
        h.click(a, PointerButton::Primary);
        h.frame(vec![Event::PointerMoved(h.screen(30.0, 15.0))]);
        h.text("40");
        h.key(Key::Tab);
        h.text("zz");
        assert_eq!(h.wb.dyn_input.texts, ["40", "zz"]);
        let steps = h.host.doc().undo_labels().len();
        h.key(Key::Enter);
        h.frame(Vec::new());
        assert_eq!(h.host.doc().undo_labels().len(), steps, "nothing drawn");
        assert_eq!(h.wb.dyn_input.texts, ["40", "zz"], "typed values kept");
        // Corrigé, Entrée valide avec les valeurs tapées.
        h.key(Key::Backspace);
        h.key(Key::Backspace);
        h.text("20");
        assert_eq!(h.wb.dyn_input.texts, ["40", "20"]);
        h.key(Key::Enter);
        assert_eq!(h.host.doc().undo_labels().len(), steps + 1);
        let (w, hh) = rect_size(&h.sketch());
        assert!(
            (w - 40.0).abs() < 1e-6 && (hh - 20.0).abs() < 1e-6,
            "{w} × {hh}"
        );
    }

    #[test]
    fn constraint_bar_offers_only_constraints_that_apply_cleanly() {
        // R-015 : essai à blanc des contraintes proposées par la barre flottante.
        use gustave_sketch::{Constraint as C, Sketch};
        let mut s = Sketch::new();
        let l1 = s.add_line_xy(Point2::new(-25.0, 30.0), Point2::new(25.0, 30.0));
        let l2 = s.add_line_xy(Point2::new(-25.0, 0.0), Point2::new(25.0, 0.0));
        let l3 = s.add_line_xy(Point2::new(40.0, 0.0), Point2::new(50.0, 20.0));
        s.add_constraint(C::Horizontal { line: l1 }).expect("h1");
        s.add_constraint(C::Horizontal { line: l2 }).expect("h2");
        let _ = s.solve();
        let id = |l: gustave_sketch::LineId| l.0.0;
        // Ligne déjà horizontale : « Vertical » la réduirait à un point.
        assert!(!constraint_applies(&s, ConstrainKind::Vertical, &[id(l1)]));
        // Deux horizontales : « Parallèle » serait redondante.
        assert!(!constraint_applies(
            &s,
            ConstrainKind::Parallel,
            &[id(l1), id(l2)]
        ));
        // Ligne libre : « Vertical », « Horizontal » et « Parallèle » s'appliquent.
        assert!(constraint_applies(&s, ConstrainKind::Vertical, &[id(l3)]));
        assert!(constraint_applies(&s, ConstrainKind::Horizontal, &[id(l3)]));
        assert!(constraint_applies(
            &s,
            ConstrainKind::Parallel,
            &[id(l1), id(l3)]
        ));
    }
}
