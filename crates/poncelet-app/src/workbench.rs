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
//!
//! Visibilité : masquer un corps, une esquisse ou un objet de construction exécute
//! `design.visibility.set` (propriété `hidden` enregistrée dans le document, une étape
//! d'annulation) ; la vue et l'arbre relisent cette propriété à chaque révision.
//! Filetages : les plans de jauge des filetages coniques sont dessinés comme des repères
//! (cercle du diamètre de jauge), les faces filetées sont nommées dans la sélection et
//! l'infobulle, et le panneau de propriétés liste les contrôles (`thread_check`) et les
//! désignations candidates d'un filetage « à réparer » (correction rapide par
//! `core.property.set`).

use crate::datums::{
    DatumKind, DatumScale, DatumShape, DatumView, datum_lines, datum_views, pick_datum, plane_item,
};
use crate::dialogs::{FormCx, PickEvent, ThreadFace};
use crate::model::{
    AssemblyView, BodyView, FeatureRow, MeshCache, RowState, SketchPoint3, assembly_rows,
    bar_index, body_of_feature, body_views, face_role_label, feature_rows, gauge_lines,
    ghost_bodies, hidden_bodies, hidden_ids, occurrence_of_key, part_views, readable_element,
    readable_list, recorded_threads, rollback_params, sketch_face_support, sketch_lines,
    sketch_placement, sketch_points_3d, thread_faces, visibility_params,
};
use crate::params_panel::ParamTable;
use crate::present::PonceletPresenter;
use crate::remove_dialog::{RemoveDialog, RemoveTarget};
use crate::sketch2d::SketchEditor;
use crate::tree::{FeatureTree, MoveTo, ParamRow, TreeAction};
use egui::{Align, Align2, FontId, Layout, Rect, UiBuilder, pos2, vec2};
use gustave_api::ExecOptions;
use gustave_design_tokens::typography;
use gustave_document::{Document, ObjectId};
use gustave_shell::doc_view::value_text;
use gustave_shell::{
    EditDialog, FileOperation, NewDocument, ObjectPresenter, PreviewKind, Selection, ShellRequest,
    ViewportContext, Workbench,
};
use gustave_viewport::widget::{VIEW_KEYS, ViewKey, view_key_text};
use gustave_viewport::{
    BoxSelection, CubeLabels, Element, Highlight, ItemStyle, Navigation, Pick, PickFilter, PickHit,
    Projection, Scene, SceneItem, SceneLine, StandardView, Vec3, ViewFrame, ViewStyle, Viewport3d,
    pick_in_rect,
};
use gustave_widgets::controls::{self, Button};
use gustave_widgets::toast::ToastKind;
use gustave_widgets::{Icon, Msg};
use serde_json::{Value as Json, json};
use std::collections::{HashMap, HashSet};

/// Tool-bar command leaving the sketch for the 3D part (doc 17 E-13); the sketch mode
/// may send it too (`ShellRequest::Command`).
pub const FINISH_SKETCH: &str = "ui.sketch.finish";

/// Tool-bar command showing the parameter table (doc 17 E-22).
pub const SHOW_PARAMETERS: &str = "ui.parameters.show";

/// Tool-bar command (Del) deleting the selection with its impact dialog (doc 17 E-50).
pub const DELETE: &str = "ui.delete";
/// Workbench command: open the part file of the selected component or occurrence in a
/// new window (revue doc 19, R-701).
pub const OPEN_PART: &str = "poncelet.part.open";

/// Tool-bar command « New sketch » (doc 17 E-10): on the selected planar face or plane,
/// else after choosing the support in the 3D view.
pub const NEW_SKETCH: &str = "ui.sketch.new";

/// Command delivered after « New part » (revue doc 19, R-601): 3D part context.
pub const NEW_PART: &str = "ui.new.part";

/// Command delivered after « New assembly » (R-601): the empty document opens in the
/// assembly context (insertion, mates).
pub const NEW_ASSEMBLY: &str = "ui.new.assembly";

/// Workspace key of the 3D projection (R-606).
const PROJECTION_KEY: &str = "poncelet.projection";

/// Height kept free at the top of the 3D view for the view bar when framing (revue
/// doc 19, vague de contrôle, R-1111).
const VIEW_BAR_INSET: f32 = 80.0;
/// Tool-bar command (X) toggling construction geometry for the sketch tools (revue doc
/// 19, R-109).
pub const CONSTRUCTION: &str = "ui.sketch.construction";

/// Tool-bar command toggling snapping to the grid in the sketch (off by default: the
/// grid shown is not forced, revue doc 19, R-107).
pub const GRID_SNAP: &str = "ui.sketch.grid_snap";

/// Tool-bar command turning the « Measure » tool on or off (revue doc 19, R-901).
pub const MEASURE: &str = "ui.measure";

/// Command replacing « Import » in an assembly (revue doc 19, lot H1, R-1506): the file
/// is inserted as a component (`design.occurrence.insert` accepts STEP and mesh files),
/// never imported as a feature outside the components.
pub const IMPORT_IN_ASSEMBLY: &str = "poncelet.assembly.import";

/// What the support chosen in the 3D view is for (doc 17 E-10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SupportChoice {
    /// A new sketch (`design.sketch.create`).
    New,
    /// Another support for this sketch (`design.sketch.place`).
    Place(String),
}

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
    /// A construction plane.
    Plane,
    /// A construction axis.
    Axis,
    /// A construction point.
    Point,
    /// A whole body (selection filter « Bodies »).
    Body,
    /// A named vertex of a body (selection filter « Vertices », R-904).
    Vertex,
    /// A point of a sketch (`body` holds the sketch name, `name` the reference
    /// `<sketch>/P<id>`), pickable when a dialog asks for points (doc 17 E-15).
    SketchPoint,
}

/// Selection filter of the 3D view (doc 17 E-31): what clicks and rectangles take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelFilter {
    /// Faces and edges (construction objects are always pickable).
    #[default]
    All,
    /// Faces only.
    Faces,
    /// Edges only.
    Edges,
    /// Whole bodies.
    Bodies,
    /// Named vertices (revue doc 19, R-904).
    Vertices,
}

impl SelFilter {
    /// Every filter, in the order of the overlay.
    pub const ALL: [SelFilter; 5] = [
        SelFilter::All,
        SelFilter::Faces,
        SelFilter::Edges,
        SelFilter::Vertices,
        SelFilter::Bodies,
    ];

    /// Label of the overlay.
    pub fn label(self) -> Msg {
        match self {
            SelFilter::All => Msg::FilterAll,
            SelFilter::Faces => Msg::FilterFaces,
            SelFilter::Edges => Msg::FilterEdges,
            SelFilter::Bodies => Msg::FilterBodies,
            SelFilter::Vertices => Msg::FilterVertices,
        }
    }

    /// Ray-cast filter of the viewport.
    pub fn pick_filter(self) -> PickFilter {
        match self {
            SelFilter::All => PickFilter::default(),
            SelFilter::Faces => PickFilter::faces_only(),
            SelFilter::Edges => PickFilter::edges_only(),
            SelFilter::Vertices => PickFilter::vertices_only(),
            SelFilter::Bodies => PickFilter::bodies_only(),
        }
    }
}

impl PickedKind {
    /// Kind of a picked construction object.
    pub fn of_datum(k: DatumKind) -> PickedKind {
        match k {
            DatumKind::Plane => PickedKind::Plane,
            DatumKind::Axis => PickedKind::Axis,
            DatumKind::Point => PickedKind::Point,
        }
    }

    /// `true` for construction objects.
    pub fn is_datum(self) -> bool {
        matches!(
            self,
            PickedKind::Plane | PickedKind::Axis | PickedKind::Point
        )
    }
}

/// An element picked in the 3D view, by persistent name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picked {
    /// Body name (empty for construction objects).
    pub body: String,
    /// Face, edge or construction object.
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
    /// Execute an operation before showing the view (documentation captures).
    Exec(String, Json),
    /// Show the parameter tab of the tree panel.
    Params,
    /// Open the wide parameter table.
    Table,
    /// Hide an object in the 3D view.
    Hide(String),
    /// Edit a sketch in the 2D sketch mode (`edit=Name` or `edit=Name:entity`, the entity
    /// selected).
    Edit(String, Option<u32>),
    /// Wait for the support of a new sketch (E-10).
    Support,
    /// Open the deletion dialog of an object, with its impact (E-50).
    Remove(String),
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
                "exec" => {
                    let i = v.find('{')?;
                    Cmd::Exec(v[..i].to_string(), serde_json::from_str(&v[i..]).ok()?)
                }
                "params" => Cmd::Params,
                "table" => Cmd::Table,
                "hide" => Cmd::Hide(v.to_string()),
                "edit" => match v.split_once(':') {
                    Some((n, e)) => Cmd::Edit(n.to_string(), Some(e.parse().ok()?)),
                    None => Cmd::Edit(v.to_string(), None),
                },
                "support" => Cmd::Support,
                "remove" => Cmd::Remove(v.to_string()),
                _ => return None,
            })
        })
        .collect()
}

/// Poncelet's workbench.
#[derive(Default)]
pub struct PonceletWorkbench {
    mode: Mode,
    /// The sketch mode was shown at the previous frame (entering it brings the
    /// references of the sketch up to date, revue doc 19, R-102).
    was_sketch: bool,
    /// Operation of the dialog open at the previous frame (R-501: opening an extrusion
    /// or a revolution in a view along an axis turns the view to isometric).
    dialog_seen: Option<String>,
    /// An extrusion or a revolution closed at this revision: once its bodies are shown,
    /// the view is framed again if they leave it (revue doc 19, vague de contrôle,
    /// R-1111).
    refit_after: Option<u64>,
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
    /// Construction objects of the current document: (revision, views).
    datums: Option<(u64, Vec<DatumView>)>,
    /// Objects hidden in the 3D view (persistent `hidden` property: construction
    /// geometry, sketches, every feature of a hidden body) and the hidden bodies, read at
    /// revision `.0`.
    hidden: (u64, HashSet<ObjectId>, HashSet<String>),
    /// Faces carrying a thread → designation, at revision `.0` (selection labels).
    thread_faces: (u64, HashMap<String, String>),
    /// Measured face of the thread dialog: (face, shape key) → measurement.
    thread_face: Option<((String, u64), Result<ThreadFace, String>)>,
    /// Face measurements of the thread dialog: (face, shape key) → measurement.
    face_memo: HashMap<(String, u64), Result<ThreadFace, String>>,
    /// Male / female choice of the pairing section of the check dialog.
    pair: [String; 2],
    /// Requests of the dedicated dialogs, sent at the next frame.
    pending: Vec<ShellRequest>,
    /// Field of the open dedicated dialog receiving the 3D clicks: (operation, field).
    active_field: Option<(String, Option<String>)>,
    /// Draft parameters of the open dedicated dialog, as drawn at the last frame.
    dialog_draft: Option<(String, Json)>,
    /// Construction object under the cursor.
    hovered_datum: Option<ObjectId>,
    /// Graphical repair: (feature, reference key, reference index) waiting for a click.
    repair_pick: Option<(String, Option<String>, u64)>,
    /// Candidates of the references being repaired, highlighted in the 3D view.
    repair_highlight: Vec<String>,
    /// The tree's repair button was clicked: arm the 3D pick of the first lost reference.
    arm_repair: bool,
    /// The tree panel shows the parameter table.
    params_tab: bool,
    /// Parameter table.
    params: ParamTable,
    /// Folder of the document (part files listed by the insertion dialog).
    doc_dir: Option<std::path::PathBuf>,
    /// File of the document, if saved (name of an export, R-604), made absolute (R-1138).
    doc_path: Option<std::path::PathBuf>,
    /// Path of the document as the host gives it (absolute form recomputed on change).
    doc_path_raw: Option<std::path::PathBuf>,
    /// Folder of the last file chosen (preferences), for an export of an unsaved
    /// document (R-604).
    last_dir: Option<std::path::PathBuf>,
    /// Document created by « New assembly » (R-601): shown in the assembly context while
    /// it has no occurrence yet.
    assembly_doc: Option<String>,
    /// « Move » mode: a primary drag on a free occurrence drags it.
    move_mode: bool,
    /// Interferences of the assembly not drawn.
    hide_interferences: bool,
    /// Occurrence being dragged.
    drag: Option<OccurrenceDrag>,
    /// Document revision seen at the last frame (caches of the properties panel).
    revision: u64,
    /// Suggested constraints of the selected sketch.
    suggestions: crate::properties::SketchSuggestions,
    /// Selection filter of the 3D view.
    filter: SelFilter,
    /// The document is an assembly (tool-bar context).
    is_assembly: bool,
    /// Object edited by the open dialog (E-43), seen at the last viewport frame.
    editing: Option<String>,
    /// Highlight of the 3D view at the last frame (revue doc 19, R-1103).
    last_highlight: Highlight,
    /// Edge on which the kernel refused the fillet or chamfer of the open dialog
    /// (persistent name, `edge` parameter of the preview error; revue doc 19, lot F,
    /// R-1145): drawn in red, offered for removal in the dialog.
    failing_edge: Option<String>,
    /// Face of the dialog's `faces` list bounded by the failing edge, with all its edges:
    /// « Remove this edge » replaces the face by its other edges (R-1145).
    failing_face: Option<(String, Vec<String>)>,
    /// 3D view of the last frame as the scenario driver reads it (revue doc 19, P-16):
    /// highlighted elements (persistent names, whole bodies by name) and the element under
    /// the cursor with its point. Kept only when windows are not spawned (scripted
    /// sessions, tests).
    script_view: (Vec<String>, Option<(String, [f64; 3])>),
    /// Holes of the dialog preview that break through the part (revue doc 19, lot H2,
    /// R-1559).
    through_holes: usize,
    /// Confirmation of a deletion with its impact (E-50).
    remove: Option<RemoveDialog>,
    /// The 3D view waits for the click choosing a sketch support (E-10).
    support_choice: Option<SupportChoice>,
    /// Base planes XY, XZ, YZ shown while choosing a sketch support.
    base_planes: Vec<DatumView>,
    /// Points of the sketches (E-15) at revision `.0`, with the sketches drawn in 3D
    /// (not used by a feature).
    sketch_pts: (u64, Vec<SketchPoint3>, HashSet<String>),
    /// Sketch point under the cursor (reference `<sketch>/P<id>`).
    hovered_sketch_point: Option<String>,
    /// Drawing tool chosen without a targeted sketch (R-013): given back once the new
    /// sketch is created on the chosen support.
    pending_tool: Option<&'static str>,
    /// « Ouvrir la pièce » starts a new Poncelet window (off in scripted sessions and
    /// tests, which only record the path).
    spawn_windows: bool,
    /// Part files opened by « Ouvrir la pièce » (tests, scripted sessions).
    opened_parts: Vec<std::path::PathBuf>,
    /// Assembly state of the last frame (dedicated dialogs of the assembly).
    assembly: Option<std::sync::Arc<AssemblyView>>,
    /// Problems of the assembly for the status bar (R-705): (object id, text).
    problems: Vec<(String, String)>,
    /// « Measure » tool (R-901).
    measure: crate::measure_tool::MeasureTool,
    /// Regions of a profile picked in the view (R-902).
    regions: crate::region_pick::RegionPicker,
    /// Selection rectangles take only the visible elements (R-904).
    visible_only: bool,
    /// Bloc-notes (F9), capture de l'état (Maj+F9) et boîte noire (lot K5, ADR-0030).
    diagnostics: crate::diagnostics::Diagnostics,
}

/// An action of the context menu of the 3D view (R-210).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewAction {
    /// Edit the selected feature in its dialog (E-43).
    Edit(String),
    /// Open the dialog of an operation, pre-filled from the picks.
    Invoke(&'static str),
    /// New sketch on the picked planar face or plane.
    NewSketch,
    /// Hide the body of the picks.
    HideBody(String),
    /// Open the part of an occurrence in a new window (R-701).
    OpenPart(ObjectId),
    /// Move an occurrence by typed values (`design.occurrence.move`, R-701).
    MoveOccurrence(String),
    /// Delete the selection (impact dialog, E-50).
    Delete,
    /// Save the body as a reusable element (lot L1).
    SaveElement(String),
    /// Clear the picks and the selection.
    Clear,
}

/// Parameters of a fillet / chamfer dialog with the picked edges and faces of `picked`
/// (`{target, edges, faces}`) added to the draft `draft` (R-207); `None` when nothing
/// changes (no edge or face picked, all already listed, or another body than the one the
/// dialog already works on).
pub fn merge_dressup(draft: Json, picked: &Json) -> Option<Json> {
    let list = |j: &Json, k: &str| -> Vec<Json> { j[k].as_array().cloned().unwrap_or_default() };
    let (new_edges, new_faces) = (list(picked, "edges"), list(picked, "faces"));
    if new_edges.is_empty() && new_faces.is_empty() {
        return None;
    }
    let mut params = if draft.is_object() { draft } else { json!({}) };
    let (mut edges, mut faces) = (list(&params, "edges"), list(&params, "faces"));
    let target = params["target"].as_str().unwrap_or("");
    if !target.is_empty()
        && Some(target) != picked["target"].as_str()
        && !(edges.is_empty() && faces.is_empty())
    {
        return None;
    }
    let before = (edges.len(), faces.len(), target.to_string());
    for e in new_edges {
        if !edges.contains(&e) {
            edges.push(e);
        }
    }
    for f in new_faces {
        if !faces.contains(&f) {
            faces.push(f);
        }
    }
    let target = picked["target"].clone();
    if (
        edges.len(),
        faces.len(),
        target.as_str().unwrap_or("").to_string(),
    ) == before
    {
        return None;
    }
    params["target"] = target;
    params["edges"] = json!(edges);
    params["faces"] = json!(faces);
    Some(params)
}

/// « Sélection : n entités » section of the properties panel in the sketch editor
/// (R-209).
fn multi_selection_section(
    ui: &mut egui::Ui,
    doc: &Document,
    sketch: &str,
    entities: &[u32],
    dims: usize,
) {
    let (title, detail) = selection_summary(doc, sketch, entities, dims);
    ui.add_space(8.0);
    controls::section_header(ui, &title);
    controls::muted(ui, detail);
}

/// Title and detail of a multiple selection in a sketch (R-209): « Sélection : 4
/// entités », « 2 lignes, 1 cercle, 1 point », with the plural agreement.
pub fn selection_summary(
    doc: &Document,
    sketch: &str,
    entities: &[u32],
    dims: usize,
) -> (String, String) {
    use gustave_sketch::{EntityId, EntityKind};
    let sk = doc
        .by_name(sketch)
        .and_then(|o| gustave_shell::doc_view::object_sketch(doc, o));
    let mut counts = [0usize; 4];
    for e in entities {
        match sk
            .as_ref()
            .and_then(|s| s.entity(EntityId(*e)))
            .map(|e| &e.kind)
        {
            Some(EntityKind::Point { .. }) => counts[0] += 1,
            Some(EntityKind::Line { .. }) => counts[1] += 1,
            Some(EntityKind::Circle { .. }) => counts[2] += 1,
            Some(EntityKind::Arc { .. }) => counts[3] += 1,
            None => {}
        }
    }
    let plural = |k: usize, one: Msg, many: Msg| match k {
        1 => one.text().to_string(),
        k => many.fmt(&[&k]),
    };
    let parts: Vec<String> = [
        (counts[1], Msg::SelLineOne, Msg::SelLineMany),
        (counts[2], Msg::SelCircleOne, Msg::SelCircleMany),
        (counts[3], Msg::SelArcOne, Msg::SelArcMany),
        (counts[0], Msg::SelPointOne, Msg::SelPointMany),
        (dims, Msg::SelDimOne, Msg::SelDimMany),
    ]
    .into_iter()
    .filter(|(k, _, _)| *k > 0)
    .map(|(k, one, many)| plural(k, one, many))
    .collect();
    (
        plural(entities.len() + dims, Msg::SelectionOne, Msg::SelectionMany),
        parts.join(", "),
    )
}

/// Operation of an occurrence drag in the 3D view.
const DRAG_OP: &str = "design.occurrence.drag";

/// A drag of an occurrence in the 3D view (`design.occurrence.drag`, previewed on the
/// worker at every move — the last request wins — and executed once on release).
///
/// Revue doc 19, R-709 : seule la dernière requête **réussie** est exécutée au
/// relâchement ; l'erreur de la dernière requête (liaison qui bloque…) s'affiche près du
/// curseur, et la vue garde la dernière position réussie.
#[derive(Debug, Clone)]
struct OccurrenceDrag {
    /// Occurrence.
    occurrence: String,
    /// Grabbed point (world).
    grab: Vec3,
    /// Normal of the drag plane (towards the eye at the press).
    normal: Vec3,
    /// Last requested parameters.
    last: Option<Json>,
    /// Number of the first preview request of this drag (older outcomes belong to an
    /// earlier drag).
    first_request: Option<u64>,
    /// Last parameters whose preview succeeded, with the bodies it computed.
    last_ok: Option<(u64, Json, Vec<BodyView>)>,
    /// Why the newest preview failed (shown near the cursor).
    error: Option<String>,
}

/// Plane in which the grabbed point of an occurrence can move (R-703): perpendicular to
/// its only rotation axis (a pivot turns like a knob under the cursor), or the plane of
/// its two free translations (plane on plane). `None`: the plane facing the eye — also
/// when the plane of motion is seen almost edge-on (`back`: towards the eye).
fn drag_plane_normal(o: &poncelet_core::assembly::OccurrenceStatus, back: Vec3) -> Option<Vec3> {
    let v = |a: &[f64; 3]| Vec3::new(a[0], a[1], a[2]);
    let n = match (
        o.rotation_axes.as_slice(),
        o.translation_directions.as_slice(),
    ) {
        ([axis], []) => v(axis),
        ([] | [_], [a, b]) => v(a).cross(v(b)),
        _ => return None,
    }
    .normalized()?;
    // Plan vu par la tranche : la projection du curseur y serait instable.
    let n = if n.dot(back) < 0.0 { n * -1.0 } else { n };
    (n.dot(back) > 0.25).then_some(n)
}

impl OccurrenceDrag {
    fn new(occurrence: String, grab: Vec3, normal: Vec3) -> OccurrenceDrag {
        OccurrenceDrag {
            occurrence,
            grab,
            normal,
            last: None,
            first_request: None,
            last_ok: None,
            error: None,
        }
    }

    /// Takes the newest preview outcome of the worker into account.
    fn absorb(&mut self, o: &gustave_shell::PreviewOutcome) {
        let Some(first) = self.first_request else {
            return;
        };
        if o.op != DRAG_OP || o.request < first {
            return;
        }
        match &o.result {
            Ok(_) => {
                if self.last_ok.as_ref().is_none_or(|(n, _, _)| o.request > *n)
                    && let Some(v) = part_views(o.views.as_ref())
                {
                    self.last_ok = Some((o.request, o.params.clone(), v.bodies.clone()));
                }
                self.error = None;
            }
            Err(gustave_api::OpError::Cancelled(_)) => {}
            Err(e) => {
                self.error = Some(
                    Msg::OccurrenceDragBlocked.fmt(&[&gustave_shell::doc_view::op_error_text(e)]),
                );
            }
        }
    }

    /// Parameters to execute on release: those of the last successful preview.
    fn release_params(&self) -> Option<Json> {
        self.last_ok.as_ref().map(|(_, p, _)| p.clone())
    }
}

/// Readable name of a highlighted or hovered element: `<body> · <persistent name>` (the
/// body alone for a whole item), for the scenario driver (P-16).
fn pick_label(scene: &Scene, p: &Pick) -> Option<String> {
    let it = scene.items.get(p.item)?;
    let name = match p.element {
        Element::Face(f) => it.mesh.face_name(f).to_string(),
        Element::Edge(e) => it.mesh.edges.get(e as usize)?.name.clone(),
        Element::Vertex(v) => it.mesh.vertices.get(v as usize)?.name.clone(),
    };
    Some(if name.is_empty() {
        it.key.clone()
    } else {
        format!("{} · {name}", it.key)
    })
}

fn rgba(c: gustave_design_tokens::Rgba) -> [u8; 4] {
    [c.r, c.g, c.b, c.a]
}

impl PonceletWorkbench {
    /// Readable state of the workbench for the scenario driver (`--script`): mode, 3D
    /// picks, field of the open dialog receiving the clicks, sketch editor state.
    pub fn script_state(&self) -> Vec<String> {
        let mut out = vec![format!(
            "workbench.mode: {:?}{}",
            self.mode,
            if self.is_assembly { " (assembly)" } else { "" }
        )];
        let picks: Vec<String> = self
            .picks
            .iter()
            .map(|p| format!("{:?} {}", p.kind, p.name))
            .collect();
        out.push(format!("workbench.picks: [{}]", picks.join("; ")));
        out.push(format!("workbench.selection_filter: {:?}", self.filter));
        if let Some((op, field)) = &self.active_field {
            out.push(format!("workbench.active_field: {op} {field:?}"));
        }
        if self.move_mode {
            out.push("workbench.move_mode: true".into());
        }
        // Arête en cause d'un congé ou d'un chanfrein refusé, tracée en rouge (R-1145,
        // pilote P-16).
        if let Some(e) = &self.failing_edge {
            out.push(format!("workbench.failing_edge: {e}"));
        }
        // Surlignage et survol de la vue 3D (P-16).
        if self.mode != Mode::Sketch {
            let (highlighted, hover) = &self.script_view;
            out.push(format!(
                "viewport.highlighted: [{}]",
                highlighted.join("; ")
            ));
            out.push(match hover {
                Some((name, p)) => format!(
                    "viewport.hover_point: {name} at [{:.3}, {:.3}, {:.3}]",
                    p[0], p[1], p[2]
                ),
                None => "viewport.hover_point: none".into(),
            });
        }
        if self.mode == Mode::Sketch {
            out.extend(self.sketch.script_state());
        }
        out
    }
}

// Accessors used by the headless sessions (tests).
#[cfg_attr(not(test), allow(dead_code))]
impl PonceletWorkbench {
    /// Current mode (3D model or 2D sketch).
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Changes the selection filter of the 3D view.
    pub fn set_filter(&mut self, f: SelFilter) {
        self.filter = f;
    }

    /// Elements picked in the 3D view.
    pub fn picks(&self) -> &[Picked] {
        &self.picks
    }

    /// Replaces the 3D picks (session tests).
    #[cfg(test)]
    pub(crate) fn set_picks(&mut self, picks: Vec<Picked>) {
        self.picks = picks;
    }

    /// Names retained by the open dialog (`None` without a dialog): the picks it did not
    /// take are not highlighted while it is open (lot J2 du doc 19, PIE4-3). Its first
    /// frame, before its parameters are known, retains nothing.
    fn retained_by_dialog(&self, dialog_open: bool) -> Option<HashSet<String>> {
        if !dialog_open {
            return None;
        }
        let mut out = HashSet::new();
        if let Some((_, params)) = &self.dialog_draft {
            dialog_texts(params, &mut out);
        }
        Some(out)
    }

    /// Picks highlighted as selected in the view now: all of them, or, while a dialog is
    /// open, those its parameters retain (lot J2 du doc 19, PIE4-3).
    pub fn shown_picks(&self, dialog_open: bool) -> Vec<&Picked> {
        let retained = self.retained_by_dialog(dialog_open);
        self.picks
            .iter()
            .filter(|p| {
                retained.as_ref().is_none_or(|r| {
                    r.contains(if p.kind == PickedKind::Body {
                        &p.body
                    } else {
                        &p.name
                    })
                })
            })
            .collect()
    }

    /// The construction tree widget.
    pub fn tree(&self) -> &FeatureTree {
        &self.tree
    }

    /// The construction tree widget (scripted sessions).
    pub fn tree_mut(&mut self) -> &mut FeatureTree {
        &mut self.tree
    }

    /// Shows the parameter table instead of the tree.
    pub fn show_parameters(&mut self, on: bool) {
        self.params_tab = on;
    }

    /// « Move » mode of the assembly (a drag on a free occurrence moves it).
    pub fn set_move_mode(&mut self, on: bool) {
        self.move_mode = on;
    }

    /// Part files opened by « Ouvrir la pièce » (R-701).
    pub fn opened_parts(&self) -> &[std::path::PathBuf] {
        &self.opened_parts
    }

    /// The 3D viewport (camera, renderer).
    pub fn view(&self) -> &Viewport3d {
        &self.view
    }

    /// The 3D viewport, mutable (tests: set a view before an action).
    #[cfg(test)]
    pub fn view_mut(&mut self) -> &mut Viewport3d {
        &mut self.view
    }

    /// Name of the construction plane (base planes included while choosing a support)
    /// picked at `(sx, sy)` in the last frame of the 3D view, with the body under the
    /// cursor at `body_depth` along the ray (tests of R-016).
    #[cfg(test)]
    pub fn datum_at(&mut self, sx: f64, sy: f64, body_depth: Option<f64>) -> Option<String> {
        let mut datums = self.visible_datums();
        if self.support_choice.is_some() {
            datums.extend(self.base_planes());
        }
        let frame = self.view.last_frame()?;
        let id = pick_datum(&datums, &self.datum_scale(), frame, sx, sy, body_depth)?;
        datums.into_iter().find(|d| d.id == id).map(|d| d.name)
    }

    /// Bodies shown at the last frame.
    pub fn bodies(&self) -> &[BodyView] {
        self.bodies.as_ref().map(|b| b.1.as_slice()).unwrap_or(&[])
    }

    /// Ghost bodies shown at the last frame (dry run of the open dialog).
    pub fn ghosts(&self) -> &[BodyView] {
        self.ghost.as_ref().map(|g| g.1.as_slice()).unwrap_or(&[])
    }

    /// After an extrusion or a revolution (revue doc 19, vague de contrôle, R-1111): once
    /// the new bodies are computed, frames the view again when one of them leaves it or
    /// passes under the view bar (the iso framing of the sketch exit was made for the
    /// flat sketch).
    fn refit_if_bodies_leave_the_view(&mut self, host: &gustave_shell::DocumentHost) {
        let Some(rev) = self.refit_after else {
            return;
        };
        if host.is_busy() || self.view.in_transition() || host.revision() <= rev {
            return;
        }
        let now = host.revision();
        if self.bodies.as_ref().is_some_and(|(r, _)| *r == now) {
            self.refit_after = None;
            let Some(rect) = self.view.last_rect() else {
                return;
            };
            // Barre de vue en haut, marges ailleurs.
            let inner = egui::Rect::from_min_max(
                rect.min + egui::vec2(8.0, VIEW_BAR_INSET),
                rect.max - egui::vec2(8.0, 8.0),
            );
            let outside = self.bodies().iter().any(|b| {
                let bb = b.mesh.bounds();
                (0..8).any(|i| {
                    let p = gustave_viewport::math::Vec3::new(
                        if i & 1 == 0 { bb.min.x } else { bb.max.x },
                        if i & 2 == 0 { bb.min.y } else { bb.max.y },
                        if i & 4 == 0 { bb.min.z } else { bb.max.z },
                    );
                    self.view.screen_pos(p).is_none_or(|s| !inner.contains(s))
                })
            });
            if outside {
                self.view.request_fit();
            }
        }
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

    /// Construction objects of the current document.
    pub fn datums(&self) -> &[DatumView] {
        self.datums.as_ref().map(|d| d.1.as_slice()).unwrap_or(&[])
    }

    /// Objects hidden in the 3D view (persistent `hidden` property).
    pub fn hidden(&self) -> &HashSet<ObjectId> {
        &self.hidden.1
    }

    /// Hover and selection highlighted in the 3D view at the last frame (R-1103).
    pub fn last_highlight(&self) -> &Highlight {
        &self.last_highlight
    }

    /// Edge on which the fillet or chamfer of the open dialog fails, drawn in red
    /// (revue doc 19, lot F, R-1145).
    pub fn failing_edge(&self) -> Option<&str> {
        self.failing_edge.as_deref()
    }

    /// Last measure of the thread dialog's face (diameter, inside / outside, taper).
    pub fn thread_face_measure(&self) -> Option<&Result<ThreadFace, String>> {
        self.thread_face.as_ref().map(|m| &m.1)
    }

    /// Field of the open dialog receiving the 3D clicks.
    pub fn active_field(&self) -> Option<&str> {
        self.active_field.as_ref().and_then(|a| a.1.as_deref())
    }

    /// Region of a sketch under the cursor while the open dialog takes a profile (Lot I,
    /// I2, R-1752): `(sketch, region)`.
    #[cfg(test)]
    pub fn profile_hover(&self) -> Option<&(ObjectId, String)> {
        self.regions.profile_hover.as_ref()
    }

    /// Makes `field` of the dialog `op` the field receiving the 3D clicks (tests).
    #[cfg(test)]
    pub fn set_active_field(&mut self, op: &str, field: Option<&str>) {
        self.active_field = Some((op.to_string(), field.map(String::from)));
    }

    /// Shows or hides an object in the 3D view: `design.visibility.set` (saved in the
    /// document, one undo step), sent at the next frame.
    pub fn toggle_hidden(&mut self, doc: &Document, id: ObjectId) {
        let Some(o) = doc.get(id) else { return };
        let hide = !self.hidden.1.contains(&id);
        self.pending.push(ShellRequest::Execute {
            op: "design.visibility.set".into(),
            params: visibility_params(&o.name, hide),
        });
    }

    fn refresh_datums(&mut self, host: &gustave_shell::DocumentHost) {
        let revision = host.revision();
        if self.datums.as_ref().is_none_or(|(r, _)| *r != revision) {
            self.datums = Some((revision, datum_views(host.doc())));
        }
    }

    /// Points of the visible sketches, recomputed at every revision (E-15).
    fn refresh_sketch_points(&mut self, host: &gustave_shell::DocumentHost) {
        let revision = host.revision();
        if self.sketch_pts.0 != revision || revision == 0 {
            let doc = host.doc();
            let points = sketch_points_3d(doc, &self.hidden.1);
            let drawn = doc
                .objects()
                .filter(|o| o.kind == poncelet_core::SKETCH_KIND)
                .filter(|o| !sketch_placement(doc, o.id).1)
                .map(|o| o.name.clone())
                .collect();
            self.sketch_pts = (revision, points, drawn);
        }
    }

    /// Sketch whose regions (field « Regions », R-902) or axis line (field « Axis » of a
    /// revolution, R-903) the open dialog picks.
    fn region_target(&self, cx: &ViewportContext<'_>) -> Option<crate::region_pick::PickTarget> {
        let d = cx.dialog?;
        let (op, field) = self.active_field.as_ref()?;
        if *op != d.op {
            return None;
        }
        let params = match &self.dialog_draft {
            Some((o, p)) if o == op => p.clone(),
            _ => json!({}),
        };
        crate::region_pick::target(cx.host.doc(), op, field.as_deref(), &params)
    }

    /// Profile of the open dialog when it takes one (Lot I, I2, R-1752, R-1753): the
    /// sketch chosen as profile (hatched), and whether a click in the view picks a
    /// profile region now (the active field waits for no face or plane).
    fn profile_pick(&self, cx: &ViewportContext<'_>) -> Option<(Option<ObjectId>, bool)> {
        let d = cx.dialog?;
        let field = match &self.active_field {
            Some((op, f)) if *op == d.op => f.as_deref(),
            _ => None,
        };
        // Lot J2 du doc 19 (PIE4-6) : un clic sur une esquisse ajoute une section au
        // lissage (comme le choix d'un profil, R-1752).
        if d.op == crate::region_pick::LOFT_OP {
            return Some((None, matches!(field, None | Some("sections"))));
        }
        if !crate::region_pick::REGION_OPS.contains(&d.op) {
            return None;
        }
        let profile = self
            .dialog_draft
            .as_ref()
            .filter(|(o, _)| *o == d.op)
            .and_then(|(_, p)| p.get("profile").and_then(Json::as_str))
            .and_then(|n| cx.host.doc().by_name(n))
            .map(|o| o.id);
        Some((profile, crate::region_pick::takes_profile(d.op, field)))
    }

    /// Sketches whose regions a click can pick as profile (R-1752): those drawn in the
    /// view (free or selected, not hidden) and the current profile.
    fn profile_candidates(&self, cx: &ViewportContext<'_>) -> Vec<ObjectId> {
        let doc = cx.host.doc();
        let selected = cx
            .selection
            .object
            .as_ref()
            .and_then(|s| s.parse::<ObjectId>().ok());
        let profile = self
            .dialog_draft
            .as_ref()
            .and_then(|(_, p)| p.get("profile").and_then(Json::as_str))
            .map(String::from);
        doc.objects()
            .filter(|o| o.kind == poncelet_core::SKETCH_KIND && !o.suppressed)
            .filter(|o| !self.hidden.1.contains(&o.id))
            .filter(|o| {
                !sketch_placement(doc, o.id).1
                    || selected == Some(o.id)
                    || profile.as_deref() == Some(o.name.as_str())
            })
            .map(|o| o.id)
            .collect()
    }

    /// Click on the region `region` of `sketch` (with `regions` regions) while the open
    /// dialog takes a profile (R-1752): the sketch becomes the profile, or the region is
    /// added / removed. The click is used even when nothing changes (a single region
    /// already chosen): the face under the sketch is not picked.
    fn click_profile(
        &mut self,
        cx: &mut ViewportContext<'_>,
        sketch: ObjectId,
        region: &str,
        regions: usize,
    ) {
        let Some(d) = cx.dialog else {
            return;
        };
        let Some(name) = cx.host.doc().get(sketch).map(|o| o.name.clone()) else {
            return;
        };
        let op = d.op.to_string();
        let mut params = match &self.dialog_draft {
            Some((o, p)) if *o == op => p.clone(),
            _ => json!({}),
        };
        if op == crate::region_pick::LOFT_OP {
            crate::region_pick::toggle_section(&mut params, &name);
            self.dialog_draft = Some((op, params.clone()));
            cx.requests.push(ShellRequest::UpdateDialog {
                params,
                preview: true,
            });
            return;
        }
        if !crate::region_pick::apply_profile_click(
            cx.host.doc(),
            &mut params,
            &name,
            region,
            regions,
        ) {
            return;
        }
        if regions >= 2 {
            self.active_field = Some((op.clone(), Some("regions".into())));
        }
        self.dialog_draft = Some((op, params.clone()));
        cx.requests.push(ShellRequest::UpdateDialog {
            params,
            preview: true,
        });
    }

    /// Adds the region `name` to the open dialog's regions or removes it.
    fn toggle_region(
        &mut self,
        cx: &mut ViewportContext<'_>,
        t: crate::region_pick::PickTarget,
        name: &str,
    ) -> bool {
        let Some(d) = cx.dialog else {
            return false;
        };
        let op = d.op.to_string();
        let mut params = match &self.dialog_draft {
            Some((o, p)) if *o == op => p.clone(),
            _ => json!({}),
        };
        crate::region_pick::apply(t, &mut params, name);
        self.dialog_draft = Some((op, params.clone()));
        cx.requests.push(ShellRequest::UpdateDialog {
            params,
            preview: true,
        });
        true
    }

    /// The open dialog's active field takes sketch points (hole positions, points of a
    /// plane or an axis, coordinates of a point).
    fn wants_sketch_points(&self, cx: &ViewportContext<'_>) -> bool {
        let Some(d) = cx.dialog else {
            return false;
        };
        match &self.active_field {
            Some((op, Some(f))) if *op == d.op => matches!(
                (op.as_str(), f.as_str()),
                ("design.hole", "face" | "positions" | "points")
                    | ("design.thread", "face" | "faces" | "points")
                    | ("design.plane" | "design.axis", "points")
                    | ("design.plane", "point")
                    | ("design.point", "xyz")
            ),
            _ => false,
        }
    }

    /// Sketch points offered in the 3D view: every point when a dialog asks for them,
    /// else those of the sketches drawn (free or selected) for the hover.
    fn sketch_point_candidates(
        &self,
        cx: &ViewportContext<'_>,
        wanted: bool,
    ) -> Vec<&SketchPoint3> {
        let selected = cx
            .selection
            .object
            .as_ref()
            .and_then(|s| s.parse::<ObjectId>().ok())
            .and_then(|id| cx.host.doc().get(id))
            .map(|o| o.name.clone());
        // Un perçage, ou un filetage à des points (R-1202), ne propose pas les points des
        // profils déjà consommés (coins d'une extrusion…) : esquisses libres, sélectionnée
        // ou déjà choisie seulement.
        let hole = wanted
            && self
                .active_field
                .as_ref()
                .is_some_and(|(op, _)| op == "design.hole" || op == "design.thread");
        let chosen: Option<String> = self.dialog_draft.as_ref().and_then(|(_, p)| {
            p.get("sketch")
                .and_then(Json::as_str)
                .map(String::from)
                .or_else(|| {
                    p.get("points")
                        .and_then(Json::as_array)
                        .and_then(|l| l.first())
                        .and_then(Json::as_str)
                        .and_then(|n| n.rsplit_once("/P"))
                        .map(|(s, _)| s.to_string())
                })
        });
        self.sketch_pts
            .1
            .iter()
            .filter(|p| {
                (wanted && !hole)
                    || self.sketch_pts.2.contains(&p.sketch)
                    || selected.as_ref() == Some(&p.sketch)
                    || (hole && chosen.as_ref() == Some(&p.sketch))
            })
            .collect()
    }

    /// Hidden objects and bodies, and thread faces, of the current document.
    fn refresh_hidden(&mut self, host: &gustave_shell::DocumentHost) {
        let revision = host.revision();
        if self.hidden.0 != revision || revision == 0 {
            self.hidden = (revision, hidden_ids(host.doc()), hidden_bodies(host.doc()));
            self.thread_faces = (revision, thread_faces(host.doc()));
        }
    }

    /// Measures the face of the thread dialog on the cached solid of its body (axis,
    /// diameter, taper, inside / outside), memoised by face name and shape key.
    ///
    /// In an edit dialog the face is measured on the solid the edited thread starts from
    /// (revue doc 19, R-1101): once brought to size, the chosen face is no longer in the
    /// final solid.
    fn measure_thread_face(
        &mut self,
        params: &Json,
        doc: &Document,
    ) -> Option<Result<ThreadFace, String>> {
        // Face stockée en liste d'un élément par le cœur, ou nom simple (R-1101).
        let face = match params.get("face") {
            Some(Json::String(s)) => s.clone(),
            _ => crate::dialogs::single_listed_name(params, "face")?,
        };
        let target = params.get("target").and_then(Json::as_str).unwrap_or("");
        let (memo, r) = self.measure_named(&face, target, doc)?;
        self.thread_face = Some((memo, r.clone()));
        Some(r)
    }

    /// Measurements of the other faces of the thread dialog (`faces`, R-1203), in order.
    fn measure_thread_faces(
        &mut self,
        params: &Json,
        doc: &Document,
    ) -> Vec<(String, Result<ThreadFace, String>)> {
        let target = params
            .get("target")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        crate::dialogs::thread_extra_faces(params)
            .into_iter()
            .filter_map(|f| {
                let (_, r) = self.measure_named(&f, &target, doc)?;
                Some((f, r))
            })
            .collect()
    }

    /// Measures the face `face` (body `target` if given), memoised by face name and shape
    /// key.
    fn measure_named(
        &mut self,
        face: &str,
        target: &str,
        doc: &Document,
    ) -> Option<((String, u64), Result<ThreadFace, String>)> {
        let (tip, key) = match self.editing.as_deref().and_then(|e| input_shape_of(doc, e)) {
            Some(input) => input,
            None => {
                let body = self
                    .bodies()
                    .iter()
                    .find(|b| {
                        b.mesh.face_index(face).is_some()
                            && (target.is_empty() || b.name == target || b.tip_name == target)
                    })
                    .or_else(|| {
                        self.bodies()
                            .iter()
                            .find(|b| b.mesh.face_index(face).is_some())
                    })?;
                (body.tip, body.key)
            }
        };
        let memo = (face.to_string(), key);
        if let Some(r) = self.face_memo.get(&memo) {
            return Some((memo, r.clone()));
        }
        let shape = poncelet_core::ShapeCache::global().get(tip, key)?;
        let r = match poncelet_core::parse_topo_id(face) {
            Ok(id) => poncelet_core::analyse_face(&shape, &[id]).map(|g| ThreadFace::from_geom(&g)),
            Err(e) => Err(e),
        };
        if self.face_memo.len() > 256 {
            self.face_memo.clear();
        }
        self.face_memo.insert(memo.clone(), r.clone());
        Some((memo, r))
    }

    /// Selection label of a picked element: its name, and the role of a thread face.
    fn pick_label(&self, p: &Picked) -> String {
        let name = match p.kind {
            PickedKind::Body => p.name.clone(),
            _ => readable_element(&p.name),
        };
        match face_role_label(&p.name, &self.thread_faces.1) {
            Some(role) if p.kind == PickedKind::Face => format!("{name} ({role})"),
            _ => name,
        }
    }

    /// Visible construction objects.
    fn visible_datums(&self) -> Vec<DatumView> {
        self.datums()
            .iter()
            .filter(|d| !self.hidden.1.contains(&d.id))
            .cloned()
            .collect()
    }

    /// Scale of the construction geometry (bounds of the shown bodies).
    fn datum_scale(&self) -> DatumScale {
        let mut b = gustave_viewport::Bounds3::EMPTY;
        for body in self.bodies() {
            b = b.union(&body.mesh.bounds());
        }
        DatumScale::from_bounds(&b)
    }

    /// Parameters of a fillet/chamfer from the picks (first picked body only).
    fn pick_params(&self) -> Option<Json> {
        let body = &self.picks.iter().find(|p| !p.kind.is_datum())?.body;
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

    /// Selects, in the tree and the properties, what a pick designates (R-202): the
    /// feature that created the picked face or edge — the one Del would delete —, else
    /// the tip of its body.
    fn select_pick(&self, cx: &mut ViewportContext<'_>, p: &Picked) {
        let doc = cx.host.doc();
        let feature = match p.kind {
            PickedKind::Face | PickedKind::Edge => creator_of_element(doc, &p.name)
                .and_then(|f| doc.by_name(&f))
                .map(|o| o.id),
            _ => None,
        };
        let id = feature.or_else(|| {
            self.bodies()
                .iter()
                .find(|b| b.name == p.body)
                .map(|b| b.tip)
        });
        if let Some(id) = id {
            *cx.selection = Selection {
                object: Some(id.to_string()),
                entity: None,
            };
        }
    }

    /// Drops what the new revision of the document made stale (R-201): picks whose face,
    /// edge, body or construction object no longer exists (undo, fillet consuming its
    /// edges, repair…), a selected object or sketch entity that vanished.
    fn revalidate_selection(&mut self, cx: &mut ViewportContext<'_>) {
        self.refresh_bodies(cx.host);
        self.refresh_datums(cx.host);
        let doc = cx.host.doc();
        let bodies: &[BodyView] = self.bodies.as_ref().map(|b| b.1.as_slice()).unwrap_or(&[]);
        let datums: &[DatumView] = self.datums.as_ref().map(|d| d.1.as_slice()).unwrap_or(&[]);
        let body = |name: &str| bodies.iter().find(|b| b.name == name);
        self.picks.retain(|p| match p.kind {
            PickedKind::Face => body(&p.body).is_some_and(|b| b.mesh.face_index(&p.name).is_some()),
            PickedKind::Edge => body(&p.body).is_some_and(|b| b.mesh.edge_index(&p.name).is_some()),
            PickedKind::Vertex => {
                body(&p.body).is_some_and(|b| b.mesh.vertex_index(&p.name).is_some())
            }
            PickedKind::Body => body(&p.body).is_some(),
            PickedKind::Plane | PickedKind::Axis | PickedKind::Point => {
                datums.iter().any(|d| d.name == p.name)
            }
            PickedKind::SketchPoint => doc.by_name(&p.body).is_some(),
        });
        match gustave_shell::doc_view::selected_object(doc, cx.selection) {
            None if cx.selection.object.is_some() => *cx.selection = Selection::default(),
            Some(o) => {
                if let Some(e) = cx.selection.entity {
                    let alive = gustave_shell::doc_view::object_sketch(doc, o)
                        .is_some_and(|sk| sk.entity(gustave_sketch::EntityId(e)).is_some());
                    if !alive {
                        cx.selection.entity = None;
                    }
                }
            }
            None => {}
        }
    }

    /// Moves the rollback bar so that `k` rows of the tree stay above it.
    fn move_bar(&mut self, cx: &mut ViewportContext<'_>, k: usize) {
        let Some(params) = rollback_params(cx.host.doc(), k) else {
            return;
        };
        let rows = feature_rows(cx.host.doc());
        let label = match k.min(rows.len()) {
            k if k == rows.len() => Msg::RollbackEndOfTree.text().to_string(),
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
                Msg::OpFailed.fmt(&[
                    &Msg::RollbackBar.text(),
                    &gustave_shell::doc_view::op_error_text(&e),
                ]),
            ),
        }
    }

    fn run_script(&mut self, cx: &mut ViewportContext<'_>, cmds: Vec<Cmd>) {
        // Document changes first, then the view.
        for c in &cmds {
            let (op, params) = match c {
                Cmd::Exec(op, params) => (op.as_str(), params.clone()),
                Cmd::Hide(name) => ("design.visibility.set", visibility_params(name, true)),
                _ => continue,
            };
            if let Err(e) = cx.host.execute(op, params, ExecOptions::default()) {
                cx.toasts
                    .push(ToastKind::Error, gustave_shell::doc_view::op_failed(op, &e));
            }
        }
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
                        self.select_pick(cx, &p);
                        self.picks.push(p);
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
                Cmd::Edit(name, entity) => {
                    if let Some(o) = cx.host.doc().by_name(&name) {
                        *cx.selection = Selection {
                            object: Some(o.id.to_string()),
                            entity,
                        };
                        self.mode = Mode::Sketch;
                    }
                }
                Cmd::Op(op, params) => cx.requests.push(ShellRequest::Invoke {
                    op,
                    params,
                    preview: true,
                }),
                Cmd::Params => self.params_tab = true,
                Cmd::Table => self.params.window = true,
                Cmd::Support => self.support_choice = Some(SupportChoice::New),
                Cmd::Remove(name) => self.open_remove(cx, RemoveTarget::objects(vec![name])),
                Cmd::Hide(_) => {}
                Cmd::Rollback(_) | Cmd::Exec(..) => {}
            }
        }
        self.selection = cx.selection.clone();
    }

    /// Sends a 3D pick to the active field of the open dedicated dialog. Returns `true`
    /// when the dialog took it.
    fn route_pick(&mut self, cx: &mut ViewportContext<'_>, ev: &PickEvent) -> bool {
        let Some(d) = cx.dialog else {
            return false;
        };
        let Some((op, Some(field))) = self.active_field.clone() else {
            return false;
        };
        if op != d.op {
            return false;
        }
        let mut params = match &self.dialog_draft {
            Some((o, p)) if *o == op => p.clone(),
            _ => json!({}),
        };
        // Liaison (R-702) : une arête, une face hors occurrence ou une face de
        // l'occurrence déjà choisie de l'autre côté est refusée dès le clic ; le clic est
        // consommé (il ne part pas dans la sélection 3D) et la raison s'affiche.
        if op == "design.mate"
            && let Some(why) = crate::dialogs::mate_pick_refusal(&field, ev, &params)
        {
            cx.toasts.push(ToastKind::Warning, why);
            return true;
        }
        // Visser (lot L2) : seule la paroi d'un trou d'une pièce percée est acceptée.
        if op == "design.fasten"
            && let Some(why) = crate::dialogs::lot_l2::fasten_pick_refusal(cx.doc(), &field, ev)
        {
            cx.toasts.push(ToastKind::Warning, why);
            return true;
        }
        // Modification (R-1101) : une face produite par la fonction modifiée elle-même (la
        // face mise aux cotes d'un filetage) désigne sa face d'entrée, celle qui est
        // enregistrée ; elle ne devient jamais sa propre référence.
        if let Some(edited) = d.editing
            && feature_of_element(cx.doc(), &ev.picked.name).as_deref() == Some(edited)
        {
            let stored = cx
                .doc()
                .by_name(edited)
                .and_then(|o| crate::edit::prefill_of(cx.doc(), o).get(&field).cloned())
                .filter(|v| !v.is_null());
            if let Some(v) = stored
                && params.get(&field) != Some(&v)
            {
                params[field.as_str()] = v;
                self.dialog_draft = Some((op.clone(), params.clone()));
                cx.requests.push(ShellRequest::UpdateDialog {
                    params,
                    preview: true,
                });
            }
            return true;
        }
        if !crate::dialogs::apply_pick(&op, &field, ev, &mut params) {
            return false;
        }
        // Un point d'esquisse choisi dans un perçage : les clics suivants en ajoutent.
        if op == "design.hole" && ev.picked.kind == PickedKind::SketchPoint {
            self.active_field = Some((op.clone(), Some("points".into())));
        } else if op == "design.hole" && field == "face" {
            self.active_field = Some((op.clone(), Some("positions".into())));
        }
        // Filetage (R-1202, R-1203) : la liste qui a reçu le clic devient la liste active
        // (une face va dans « Faces », un point dans « Points ») ; les clics suivants
        // ajoutent ou retirent.
        if op == "design.thread" && ev.picked.kind != PickedKind::Face && field != "points" {
            self.active_field = Some((op.clone(), Some("points".into())));
        } else if op == "design.thread" && field == "face" && d.editing.is_none() {
            self.active_field = Some((op.clone(), Some("faces".into())));
        }
        // Première entité d'une liaison choisie : le clic suivant donne la seconde.
        if op == "design.mate" && field == "first" {
            self.active_field = Some((op.clone(), Some("second".into())));
        }
        self.dialog_draft = Some((op.clone(), params.clone()));
        cx.requests.push(ShellRequest::UpdateDialog {
            params,
            preview: true,
        });
        true
    }

    /// Graphical repair: a click on an edge or a face reconnects the reference waiting
    /// for it ([`Self::repair_pick`]). Returns `true` when the click was used.
    fn repair_click(&mut self, cx: &mut ViewportContext<'_>, p: &Picked) -> bool {
        let Some((feature, key, index)) = self.repair_pick.clone() else {
            return false;
        };
        if !matches!(
            p.kind,
            PickedKind::Face | PickedKind::Edge | PickedKind::Vertex
        ) {
            return false;
        }
        cx.requests.push(ShellRequest::Execute {
            op: "design.repair".into(),
            params: repair_params(&feature, key.as_deref(), index, p.kind, &p.name),
        });
        self.repair_pick = None;
        self.repair_highlight.clear();
        true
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

    /// Drag of a free occurrence in « Move » mode: the grabbed point follows the pointer
    /// on the plane facing the eye; every move previews `design.occurrence.drag` on the
    /// worker (the last request wins), the release executes it (one undo step).
    fn drag_occurrence(
        &mut self,
        cx: &mut ViewportContext<'_>,
        out: &gustave_viewport::ViewportOutput,
        hovered: Option<String>,
        local: impl Fn(egui::Pos2) -> (f64, f64),
    ) {
        const OP: &str = DRAG_OP;
        if self.view.grab
            && self.drag.is_none()
            && out.response.drag_started()
            && !out.modifiers.shift
            && let (Some(occ), Some(h)) = (hovered, self.view.hovered())
        {
            if cx
                .host
                .doc()
                .by_name(&occ)
                .is_some_and(poncelet_core::assembly::is_fixed)
            {
                cx.toasts
                    .push(ToastKind::Warning, Msg::OccurrenceIsFixed.fmt(&[&occ]));
            } else {
                let normal = self
                    .assembly
                    .as_ref()
                    .and_then(|a| a.status.occurrences.iter().find(|o| o.name == occ))
                    .and_then(|o| drag_plane_normal(o, out.frame.back))
                    .unwrap_or(out.frame.back);
                self.drag = Some(OccurrenceDrag::new(occ, h.point, normal));
            }
        }
        let Some(d) = self.drag.as_mut() else {
            return;
        };
        if out.response.dragged()
            && let Some(p) = out.response.interact_pointer_pos()
        {
            let (sx, sy) = local(p);
            let ray = out.frame.ray(sx, sy);
            if let Some(t) = ray.hit_plane(d.grab, d.normal) {
                let q = ray.at(t);
                let r = |v: f64| (v * 1000.0).round() / 1000.0;
                let params = json!({
                    "occurrence": d.occurrence,
                    "grab": [d.grab.x, d.grab.y, d.grab.z],
                    "target": [r(q.x), r(q.y), r(q.z)],
                });
                if d.last.as_ref() != Some(&params) {
                    let n = cx
                        .host
                        .request_preview(OP, params.clone(), PreviewKind::Interactive);
                    d.first_request.get_or_insert(n);
                    d.last = Some(params);
                }
            }
        }
        if out.response.drag_stopped() || !out.response.dragged() && !out.response.drag_started() {
            // Dernier aperçu arrivé entre-temps, puis seule la dernière requête réussie
            // est exécutée (R-709) : jamais une requête en échec.
            if let Some(o) = cx.host.preview_outcome().cloned() {
                d.absorb(&o);
            }
            cx.host.cancel_preview();
            if let Some(params) = d.release_params() {
                cx.requests.push(ShellRequest::Execute {
                    op: OP.into(),
                    params,
                });
            } else if let Some(e) = d.error.take() {
                cx.toasts.push(ToastKind::Warning, e);
            }
            self.drag = None;
        }
    }

    /// Mode switch and view buttons (top-left of the central area).
    fn mode_buttons(&mut self, ui: &mut egui::Ui, rect: Rect, cx: &mut ViewportContext<'_>) {
        // Barre limitée à gauche du cube de vue (R-506).
        let bar = Rect::from_min_size(
            rect.min + vec2(10.0, 10.0),
            vec2(
                (rect.width() - gustave_viewport::widget::CUBE_MARGIN - 10.0).max(100.0),
                30.0,
            ),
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
            && self.mode == Mode::Sketch
        {
            // Même sortie que « Terminer l'esquisse » : l'éditeur est remis à zéro (R-120).
            self.finish_sketch(cx.active_tool);
        }
        if Button::new(Msg::ViewSketch2d.text())
            .icon(Icon::Sketch)
            .selected(self.mode == Mode::Sketch)
            .height(26.0)
            .show(&mut child)
            .clicked()
            && self.mode != Mode::Sketch
        {
            self.enter_sketch(cx, None);
        }
        controls::vseparator(&mut child, 18.0);
        // Vues (R-506) : Iso à portée de clic, toutes les vues standard et la projection
        // dans un menu, chacune avec sa touche.
        let key_tip = |label: &str, v: StandardView| match view_key_text(v) {
            Some(k) => format!("{label} ({k})"),
            None => label.to_string(),
        };
        if Button::new("Iso")
            .ghost()
            .selected(self.view.camera.current_view() == Some(StandardView::Iso))
            .height(26.0)
            .tooltip(&key_tip(Msg::ViewIsoLong.text(), StandardView::Iso))
            .show(&mut child)
            .clicked()
        {
            self.view.set_view(StandardView::Iso);
        }
        let views = Button::new(Msg::ViewsMenu.text())
            .icon(Icon::ChevronDown)
            .ghost()
            .height(26.0)
            .tooltip(Msg::ViewsMenuHint.text())
            .show(&mut child);
        let mut pick_view = None;
        let mut projection = None;
        let current = self.view.camera.current_view();
        let ortho = self.view.camera.projection == Projection::Orthographic;
        controls::popup_menu(&child, &views, 230.0, |ui| {
            controls::menu_section(ui, Msg::ViewsMenu.text());
            for v in [
                StandardView::Iso,
                StandardView::Front,
                StandardView::Back,
                StandardView::Right,
                StandardView::Left,
                StandardView::Top,
                StandardView::Bottom,
            ] {
                let icon = (current == Some(v)).then_some(Icon::Check);
                let key = view_key_text(v);
                if controls::menu_item(ui, icon, Self::view_label(v), key.as_deref(), true)
                    .clicked()
                {
                    pick_view = Some(v);
                }
            }
            controls::separator(ui);
            for (is_ortho, label) in [
                (false, Msg::Perspective.text()),
                (true, Msg::Orthographic.text()),
            ] {
                let icon = (ortho == is_ortho).then_some(Icon::Check);
                if controls::menu_item(ui, icon, label, Some("5"), true).clicked() {
                    projection = Some(is_ortho);
                }
            }
        });
        if let Some(v) = pick_view {
            self.view.set_view(v);
        }
        if let Some(o) = projection {
            self.view.camera.projection = if o {
                Projection::Orthographic
            } else {
                Projection::Perspective
            };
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
        // Assemblage : déplacer une occurrence, afficher les interférences.
        if part_views(cx.host.views()).is_some_and(|v| v.assembly.is_some()) {
            controls::vseparator(&mut child, 18.0);
            if Button::new(Msg::MoveOccurrence.text())
                .icon(Icon::Move)
                .ghost()
                .selected(self.move_mode)
                .height(26.0)
                .tooltip(Msg::MoveOccurrenceHint.text())
                .show(&mut child)
                .clicked()
            {
                self.move_mode = !self.move_mode;
            }
            if Button::new(Msg::ShowInterferences.text())
                .ghost()
                .selected(!self.hide_interferences)
                .height(26.0)
                .show(&mut child)
                .clicked()
            {
                self.hide_interferences = !self.hide_interferences;
            }
        }
    }

    /// Label of a standard view in the views menu (« Vue de face »…).
    fn view_label(v: StandardView) -> &'static str {
        match v {
            StandardView::Iso => Msg::ViewIsoLong.text(),
            StandardView::Front => Msg::ViewFrontLong.text(),
            StandardView::Back => Msg::ViewBackLong.text(),
            StandardView::Right => Msg::ViewRightLong.text(),
            StandardView::Left => Msg::ViewLeftLong.text(),
            StandardView::Top => Msg::ViewTopLong.text(),
            StandardView::Bottom => Msg::ViewBottomLong.text(),
        }
    }

    /// Picks of a selection rectangle (doc 17 E-31): window or crossing, by the filter;
    /// Shift or Ctrl adds to the current picks. The open dialog receives them like clicks.
    fn box_select(
        &mut self,
        cx: &mut ViewportContext<'_>,
        scene: &Scene,
        frame: &ViewFrame,
        b: BoxSelection,
    ) {
        let filter = PickFilter {
            visible_only: self.visible_only,
            ..self.filter.pick_filter()
        };
        let found = pick_in_rect(scene, frame, b.rect, b.mode, filter);
        let real = |key: &str| {
            !key.starts_with("ghost:")
                && !key.starts_with("interference:")
                && !key.starts_with("casting:")
        };
        let mut picked: Vec<Picked> = Vec::new();
        if self.filter == SelFilter::Bodies {
            for &i in &found.items {
                let it = &scene.items[i];
                if real(&it.key) {
                    picked.push(Picked {
                        body: it.key.clone(),
                        kind: PickedKind::Body,
                        name: it.key.clone(),
                    });
                }
            }
        } else {
            for p in &found.elements {
                let it = &scene.items[p.item];
                if !real(&it.key) {
                    continue;
                }
                let (kind, name) = match p.element {
                    Element::Face(f) => (PickedKind::Face, it.mesh.face_name(f).to_string()),
                    Element::Edge(e) => match it.mesh.edges.get(e as usize) {
                        Some(edge) => (PickedKind::Edge, edge.name.clone()),
                        None => continue,
                    },
                    Element::Vertex(v) => match it.mesh.vertices.get(v as usize) {
                        Some(vx) => (PickedKind::Vertex, vx.name.clone()),
                        None => continue,
                    },
                };
                picked.push(Picked {
                    body: it.key.clone(),
                    kind,
                    name,
                });
            }
        }
        // Champ actif d'un dialogue dédié : chaque élément y entre comme un clic.
        if cx.dialog.is_some() && self.active_field.as_ref().is_some_and(|a| a.1.is_some()) {
            let mut used = false;
            for p in &picked {
                let ev = PickEvent {
                    picked: p.clone(),
                    point: None,
                    face_uv: None,
                    support: None,
                };
                used |= self.route_pick(cx, &ev);
            }
            if used {
                self.picks.clear();
                return;
            }
        }
        let add = b.modifiers.shift || b.modifiers.command;
        if !add {
            self.picks.clear();
        }
        for p in picked {
            if !self.picks.contains(&p) {
                self.picks.push(p);
            }
        }
        if let Some(p) = self.picks.first().cloned() {
            self.select_pick(cx, &p);
        } else if !add {
            *cx.selection = Selection::default();
        }
        self.feed_dressup_dialog(cx);
    }

    /// The open fillet / chamfer dialog takes the picked edges and faces
    /// (multi-selection), added to its lists (R-207): a click on nothing useful (a body,
    /// a plane) changes nothing, and the edges already listed stay — also when editing.
    fn feed_dressup_dialog(&mut self, cx: &mut ViewportContext<'_>) {
        let Some(d) = cx.dialog else { return };
        if d.op != "design.fillet" && d.op != "design.chamfer" {
            return;
        }
        let Some(picked) = self.pick_params() else {
            return;
        };
        if let Some(params) = merge_dressup(self.dialog_draft_of(d.op), &picked) {
            self.dialog_draft = Some((d.op.to_string(), params.clone()));
            cx.requests.push(ShellRequest::UpdateDialog {
                params,
                preview: true,
            });
        }
    }

    /// Draft parameters of the open dialog `op`, as drawn at the last frame.
    fn dialog_draft_of(&self, op: &str) -> Json {
        match &self.dialog_draft {
            Some((o, p)) if o == op => p.clone(),
            _ => json!({}),
        }
    }

    /// Selection filter overlay (Tout / Faces / Arêtes / Corps).
    fn filter_bar(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let bar = Rect::from_min_size(rect.min + vec2(10.0, 46.0), vec2(520.0, 26.0));
        // Fond de la barre de filtre : le filtre actif se lit d'un coup d'œil (R-514).
        let p = gustave_widgets::style::theme(ui.ctx()).palette;
        ui.painter().rect_filled(
            Rect::from_min_size(bar.min - vec2(4.0, 0.0), vec2(480.0, 26.0)),
            6.0,
            p.bg_elevated.to_egui().gamma_multiply(0.9),
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(bar)
                .layout(Layout::left_to_right(Align::Center)),
        );
        child.spacing_mut().item_spacing.x = 2.0;
        controls::muted(&mut child, Msg::FilterLabel.text());
        for f in SelFilter::ALL {
            if Button::new(f.label().text())
                .ghost()
                .selected(self.filter == f)
                .height(22.0)
                .show(&mut child)
                .clicked()
            {
                self.filter = f;
                self.picks.retain(|p| match f {
                    SelFilter::All => p.kind != PickedKind::Body,
                    SelFilter::Faces => p.kind == PickedKind::Face || p.kind.is_datum(),
                    SelFilter::Edges => p.kind == PickedKind::Edge || p.kind.is_datum(),
                    SelFilter::Bodies => p.kind == PickedKind::Body || p.kind.is_datum(),
                    SelFilter::Vertices => p.kind == PickedKind::Vertex || p.kind.is_datum(),
                });
            }
        }
        // « Visibles seulement » (R-904) : rectangles sans les éléments cachés.
        controls::muted(&mut child, "·");
        if Button::new(Msg::FilterVisibleOnly.text())
            .ghost()
            .selected(self.visible_only)
            .height(22.0)
            .show(&mut child)
            .on_hover_text(Msg::FilterVisibleOnlyHint.text())
            .clicked()
        {
            self.visible_only = !self.visible_only;
        }
    }

    /// Turns the « visible only » option of the selection rectangles on or off.
    pub fn set_visible_only(&mut self, on: bool) {
        self.visible_only = on;
    }

    /// The « Measure » tool is active (R-901).
    pub fn measuring(&self) -> bool {
        self.measure.on
    }

    /// Last measure of the « Measure » tool.
    pub fn measure_result(&self) -> Option<&Result<poncelet_core::measure::MeasureResult, String>> {
        self.measure.last()
    }

    fn model_view(&mut self, ui: &mut egui::Ui, cx: &mut ViewportContext<'_>) {
        self.view.labels = Self::cube_labels();
        self.view.options.grid = cx.prefs.show_grid;
        // Navigation (préférence, doc 17 E-32) et filtre de sélection (E-31).
        self.view.navigation = Navigation::from_id(&cx.prefs.navigation).unwrap_or_default();
        self.view.filter = self.filter.pick_filter();
        self.view.filter.visible_only = self.visible_only;
        // Liaison (R-702) : seules les faces servent ; une arête proche (celle d'une pièce
        // dessinée en arêtes) ne doit pas prendre le clic destiné à la face.
        if cx.dialog.as_ref().is_some_and(|d| d.op == "design.mate") {
            self.view.filter.edges = false;
            self.view.filter.faces = true;
        }
        self.refresh_bodies(cx.host);
        self.refresh_hidden(cx.host);
        // R-1138 : chemin absolu du document (ouvert par un chemin relatif au dossier de
        // lancement), calculé quand le chemin change ; les chemins préremplis en découlent.
        if self.doc_path_raw.as_deref() != cx.host.path() {
            self.doc_path_raw = cx.host.path().map(std::path::Path::to_path_buf);
            self.doc_path = self.doc_path_raw.as_deref().map(absolute_path);
        }
        self.doc_dir = self
            .doc_path
            .as_deref()
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
            .or_else(|| std::env::current_dir().ok());
        self.last_dir = cx.prefs.last_dir.clone();
        let assembly: Option<std::sync::Arc<AssemblyView>> =
            part_views(cx.host.views()).and_then(|v| v.assembly.clone());
        // Glisser d'une occurrence : les corps viennent de l'aperçu à blanc du worker
        // (« le dernier gagne »), sinon de l'état courant.
        // R-709 : la dernière position réussie reste affichée quand un aperçu échoue.
        if let Some(d) = self.drag.as_mut()
            && let Some(o) = cx.host.preview_outcome()
        {
            d.absorb(o);
        }
        let dragged: Option<Vec<BodyView>> = self
            .drag
            .as_ref()
            .and_then(|d| d.last_ok.as_ref().map(|(_, _, b)| b.clone()));
        let shown: Vec<BodyView> = dragged.unwrap_or_else(|| self.bodies().to_vec());
        // Interférences en surbrillance : corps concernés translucides (ombrés, lisibles
        // dans tous les thèmes : revue doc 19, lot H1, R-1504 ; en arêtes seules, ils
        // disparaissaient en thème sombre), volumes communs en couleur d'erreur.
        let clashing: Vec<String> = match &assembly {
            Some(a) if !self.hide_interferences && self.drag.is_none() => a
                .interferences
                .iter()
                .filter(|i| !i.threaded)
                .flat_map(|i| {
                    [
                        format!("{}/{}", i.a, i.body_a),
                        format!("{}/{}", i.b, i.body_b),
                    ]
                })
                .collect(),
            _ => Vec::new(),
        };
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
        for b in &shown {
            if self.hidden.2.contains(&b.name) {
                continue;
            }
            let mut it = SceneItem::solid(b.name.clone(), b.mesh.clone());
            if replaced.contains(&b.name) {
                it.style = ItemStyle::Faded;
            } else if clashing.contains(&b.name) {
                it.style = ItemStyle::Translucent;
            }
            scene.items.push(it);
        }
        if let Some(a) = assembly.as_ref().filter(|_| !clashing.is_empty()) {
            for (i, m) in a.meshes.iter().enumerate() {
                let mut it = SceneItem::solid(format!("interference:{i}"), m.clone());
                it.pickable = false;
                it.color = Some(rgba(cx.theme.palette.danger));
                scene.items.push(it);
            }
        }
        // Doc 23, A-01 : endroits fautifs du contrôle avant la fonte, tant que son
        // dialogue est ouvert (boule rouge : erreur ; orange : à vérifier).
        let marking = cx
            .dialog
            .is_some_and(|d| d.op == "design.casting.check" || d.op == "design.print.advice");
        if !marking {
            // Dialogue fermé : ses marqueurs ne reparaissent pas au suivant (doc 24, F-29).
            crate::dialogs::lot_bj_cast::clear_markers();
        }
        if marking {
            for (i, (at, error)) in crate::dialogs::lot_bj_cast::shown_markers()
                .into_iter()
                .enumerate()
            {
                let Ok(m) = poncelet_core::jewelry::mesh::sphere(
                    poncelet_core::kernel_api::gustave_math::Point3::new(at[0], at[1], at[2]),
                    0.3,
                    12,
                )
                .mesh("casting", 0) else {
                    continue;
                };
                let mut it = SceneItem::solid(
                    format!("casting:{i}"),
                    std::sync::Arc::new(crate::model::view_mesh_of(&m)),
                );
                it.pickable = false;
                it.color = Some(rgba(if error {
                    cx.theme.palette.danger
                } else {
                    cx.theme.palette.warning
                }));
                scene.items.push(it);
            }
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
            &self.hidden.1,
        );
        // Plans de jauge des filetages coniques (ceux de l'aperçu quand un dialogue de
        // filetage est ouvert).
        let gauge_doc = cx
            .dialog
            .filter(|d| d.op == "design.thread")
            .and_then(|d| d.preview)
            .unwrap_or(cx.host.doc());
        scene.lines.extend(gauge_lines(
            gauge_doc,
            &self.hidden.1,
            rgba(vp.construction),
        ));
        // Filetages cosmétiques visibles (R-516) : anneaux au pas et diamètre de fond.
        let replaced: Vec<String> = self.ghost.as_ref().map(|g| g.2.clone()).unwrap_or_default();
        let shown_meshes = crate::model::thread_ring_meshes(&scene.items, &replaced);
        scene.lines.extend(crate::model::cosmetic_thread_lines(
            gauge_doc,
            &shown_meshes,
            rgba(cx.theme.palette.text_muted),
        ));

        // Géométrie de construction : plans translucides, axes, points.
        self.refresh_datums(cx.host);
        self.refresh_sketch_points(cx.host);
        let mut datums = self.visible_datums();
        // Choix du support d'une esquisse (E-10) : les plans de base sont montrés et
        // cliquables, comme des plans de construction.
        if self.support_choice.is_some() {
            datums.extend(self.base_planes());
        }
        let dscale = self.datum_scale();
        let selected_obj = cx
            .selection
            .object
            .as_ref()
            .and_then(|s| s.parse::<ObjectId>().ok());
        // Lot J2 du doc 19 (PIE4-3) : une fonction ouverte montre sa propre sélection.
        let shown = self.shown_picks(cx.dialog.is_some());
        for d in &datums {
            let picked = shown.iter().any(|p| p.kind.is_datum() && p.name == d.name);
            let color = if picked || selected_obj == Some(d.id) {
                rgba(vp.selection)
            } else if self.hovered_datum == Some(d.id) {
                rgba(vp.hover)
            } else {
                rgba(vp.construction)
            };
            if let DatumShape::Plane(f) = d.shape {
                scene.items.push(plane_item(d, &f, &dscale, color));
            }
            let on_top = color != rgba(vp.construction);
            scene.lines.extend(datum_lines(d, &dscale, color, on_top));
        }

        // Highlight: picks by name, hovered element, body of the selected feature.
        // Région d'esquisse survolée par une fonction qui prend un profil (Lot I, I2,
        // R-1752) : la face dessous n'est pas pré-sélectionnée.
        let mut hl = Highlight {
            hovered: self
                .view
                .hovered()
                .map(|h| h.pick)
                .filter(|_| self.regions.profile_hover.is_none()),
            ..Highlight::default()
        };
        // Fonction ouverte (PIE4-3) : seuls les éléments repris par son dialogue restent
        // en évidence, rayés s'ils sont modifiés, unis s'ils servent de référence ; une
        // face préselectionnée dont le dialogue a tiré son profil (esquisse posée dessus)
        // n'est plus peinte par-dessus les hachures du profil.
        for p in self.shown_picks(cx.dialog.is_some()) {
            let Some(item) = scene.item_index(&p.body) else {
                continue;
            };
            let m = &scene.items[item].mesh;
            let element = match p.kind {
                PickedKind::Face => m.face_index(&p.name).map(Element::Face),
                PickedKind::Edge => m.edge_index(&p.name).map(Element::Edge),
                PickedKind::Vertex => m.vertex_index(&p.name).map(Element::Vertex),
                PickedKind::Body => {
                    hl.selected_items.push(item);
                    None
                }
                _ => None,
            };
            if let Some(element) = element {
                hl.selected.push(Pick { item, element });
            }
        }
        // Éléments retenus par le dialogue ouvert (arêtes d'un chanfrein prises au
        // rectangle, face d'un filetage…) : surlignés tant qu'ils sont dans ses listes
        // (revue doc 19, R-1103), même quand la sélection 3D a été vidée.
        if cx.dialog.is_some()
            && let Some((_, params)) = &self.dialog_draft
        {
            for name in dialog_element_names(params) {
                for (item, it) in scene.items.iter().enumerate() {
                    let element = it
                        .mesh
                        .edge_index(name)
                        .map(Element::Edge)
                        .or_else(|| it.mesh.face_index(name).map(Element::Face));
                    if let Some(element) = element {
                        let p = Pick { item, element };
                        if !hl.selected.contains(&p) {
                            hl.selected.push(p);
                        }
                    }
                }
            }
        }
        // Lot I, I2 (R-1753) : faces que la fonction ouverte va modifier, rayées.
        if let Some(d) = cx.dialog
            && let Some((op, params)) = &self.dialog_draft
            && *op == d.op
        {
            for name in crate::dialogs::lot_i2::modified_faces(op, params) {
                for (item, it) in scene.items.iter().enumerate() {
                    if !it.pickable {
                        continue;
                    }
                    if let Some(f) = it.mesh.face_index(name) {
                        hl.hatched.push(Pick {
                            item,
                            element: Element::Face(f),
                        });
                    }
                }
            }
        }
        for name in &self.repair_highlight {
            for (item, it) in scene.items.iter().enumerate() {
                if let Some(f) = it.mesh.face_index(name) {
                    hl.selected.push(Pick {
                        item,
                        element: Element::Face(f),
                    });
                } else if let Some(e) = it.mesh.edge_index(name) {
                    hl.selected.push(Pick {
                        item,
                        element: Element::Edge(e),
                    });
                }
            }
        }
        // Arête en cause d'un congé ou d'un chanfrein refusé (R-1145) : tracée en rouge
        // par-dessus le solide, et retirée du surlignage de sélection.
        self.failing_edge = cx.dialog.and_then(failing_edge_of).map(String::from);
        self.failing_face = None;
        self.through_holes = cx.dialog.map_or(0, |d| {
            crate::dialogs::lot_h2::through_holes(d.preview, d.editing, cx.host.doc())
        });
        if let Some(name) = &self.failing_edge {
            let faces: Vec<String> = self
                .dialog_draft
                .as_ref()
                .and_then(|(_, p)| p.get("faces"))
                .and_then(Json::as_array)
                .map(|l| {
                    l.iter()
                        .filter_map(Json::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            self.failing_face = edge_faces(name)
                .into_iter()
                .find(|f| faces.iter().any(|g| g == f))
                .map(|face| {
                    let edges = scene
                        .items
                        .iter()
                        .filter(|it| it.pickable && it.mesh.edge_index(name).is_some())
                        .flat_map(|it| it.mesh.edges.iter())
                        .filter(|e| edge_faces(&e.name).contains(&face))
                        .map(|e| e.name.clone())
                        .collect();
                    (face, edges)
                });
            let red = rgba(cx.theme.palette.danger);
            for (item, it) in scene.items.iter().enumerate() {
                let Some(e) = it.mesh.edge_index(name).filter(|_| it.pickable) else {
                    continue;
                };
                hl.selected.retain(|p| {
                    *p != Pick {
                        item,
                        element: Element::Edge(e),
                    }
                });
                let points = it.mesh.edges[e as usize]
                    .points
                    .iter()
                    .map(|p| Vec3::from_f32(*p))
                    .collect();
                scene.lines.push(SceneLine {
                    points,
                    color: red,
                    on_top: true,
                });
            }
        }
        if self.picks.is_empty()
            && let Some(id) = selected_obj
            && let Some(body) = body_of_feature(cx.host.doc(), id)
            && let Some(i) = scene.item_index(&body)
        {
            hl.selected_items.push(i);
        }
        if cx.fit_requested {
            self.view.request_fit();
        }
        // Mode « Déplacer » : un glisser sur une occurrence la déplace au lieu d'orbiter.
        let hovered_occ = self
            .view
            .hovered()
            .and_then(|h| scene.items.get(h.pick.item))
            .and_then(|it| occurrence_of_key(cx.host.doc(), &it.key))
            .map(String::from);
        self.view.grab = self.move_mode && (self.drag.is_some() || hovered_occ.is_some());
        // Mesure (R-901) : cote temporaire entre les deux points les plus proches.
        let measured = if self.measure.on {
            let bodies = self.bodies().to_vec();
            self.measure.result(&self.picks, &bodies).cloned()
        } else {
            None
        };
        if let Some(Ok(r)) = &measured {
            scene.lines.extend(crate::measure_tool::MeasureTool::lines(
                r,
                rgba(cx.theme.palette.accent),
            ));
        }
        // Régions d'un profil (R-902) : depuis le lot I2 (R-1752, R-1753), elles passent par
        // le choix de profil ci-dessous ; reste ici l'axe d'une révolution (R-903).
        let region_target = self
            .region_target(cx)
            .filter(|t| matches!(t, crate::region_pick::PickTarget::AxisLine(_)));
        let profile_pick = self.profile_pick(cx);
        if let Some((profile, _)) = &profile_pick {
            let params = self
                .dialog_draft
                .as_ref()
                .map(|(_, p)| p.clone())
                .unwrap_or_default();
            // Sections d'un lissage (PIE4-6) : chacune quadrillée comme un profil choisi.
            if cx
                .dialog
                .is_some_and(|d| d.op == crate::region_pick::LOFT_OP)
            {
                for name in crate::region_pick::sections(&params) {
                    let Some(id) = cx.host.doc().by_name(&name).map(|o| o.id) else {
                        continue;
                    };
                    scene.lines.extend(self.regions.section_lines(
                        cx.host.doc(),
                        id,
                        rgba(cx.theme.palette.success),
                    ));
                }
            }
            // Lot J2 du doc 19 (PIE4-3) : profil choisi quadrillé dans la couleur de
            // réussite (verte), jamais orange : il se distingue d'une face sélectionnée
            // (aplat orange) et d'une face modifiée (rayures orange).
            scene.lines.extend(self.regions.profile_lines(
                cx.host.doc(),
                *profile,
                &params,
                rgba(cx.theme.palette.success),
                rgba(vp.hover),
            ));
        } else {
            self.regions.profile_hover = None;
        }
        if let Some(sk) = region_target {
            let params = self
                .dialog_draft
                .as_ref()
                .map(|(_, p)| p.clone())
                .unwrap_or_default();
            scene.lines.extend(self.regions.lines(
                cx.host.doc(),
                sk,
                &params,
                rgba(cx.theme.palette.success),
                rgba(cx.theme.palette.accent),
            ));
        } else {
            self.regions.hover = None;
        }
        // Barre de vue en haut : le cadrage se fait dessous (R-1111).
        self.view.fit_top_inset = VIEW_BAR_INSET;
        let out = self.view.show(ui, &scene, &style, &hl);
        if !self.spawn_windows {
            let highlighted = hl
                .selected_items
                .iter()
                .filter_map(|i| scene.items.get(*i).map(|it| it.key.clone()))
                .chain(hl.selected.iter().filter_map(|p| pick_label(&scene, p)))
                .collect();
            let hover = self.view.hovered().and_then(|h| {
                let name = pick_label(&scene, &h.pick)?;
                Some((name, [h.point.x, h.point.y, h.point.z]))
            });
            self.script_view = (highlighted, hover);
        }
        self.last_highlight = hl;
        let rect = out.rect;
        let local = |p: egui::Pos2| (f64::from(p.x - rect.left()), f64::from(p.y - rect.top()));
        self.drag_occurrence(cx, &out, hovered_occ, local);

        // Échap abandonne la reconnexion graphique ou le choix d'un support en cours (et
        // ne vide alors pas la sélection).
        let busy_with_esc = self.repair_pick.is_some() || self.support_choice.is_some();
        if self.repair_pick.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.repair_pick = None;
            self.repair_highlight.clear();
        }
        if self.support_choice.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.support_choice = None;
        }

        // Survol de la géométrie de construction.
        let hovered = out.response.hover_pos().and_then(|p| {
            let (sx, sy) = local(p);
            pick_datum(
                &datums,
                &dscale,
                &out.frame,
                sx,
                sy,
                self.view.hovered().map(|h| h.t),
            )
        });
        if hovered != self.hovered_datum {
            self.hovered_datum = hovered;
            ui.ctx().request_repaint();
        }
        if let Some(sk) = region_target {
            let hover = out.response.hover_pos().and_then(|p| {
                let (sx, sy) = local(p);
                self.regions.at(cx.host.doc(), sk, &out.frame, sx, sy)
            });
            if hover != self.regions.hover {
                self.regions.hover = hover;
                ui.ctx().request_repaint();
            }
        }
        // Lot I, I2 (R-1752) : région d'une esquisse dessinée sous le curseur, avant la
        // face qu'elle recouvre.
        let takes_profile = profile_pick.as_ref().is_some_and(|(_, on)| *on);
        if takes_profile {
            let candidates = self.profile_candidates(cx);
            let hover = out.response.hover_pos().and_then(|p| {
                let (sx, sy) = local(p);
                // Masquage par le solide : la face touchée (une arête survolée n'est pas
                // un obstacle, elle borde souvent la région).
                let solid =
                    gustave_viewport::pick::pick_face(&scene, &out.frame, sx, sy).map(|h| h.t);
                self.regions
                    .profile_at(cx.host.doc(), &candidates, &out.frame, sx, sy, solid)
                    .map(|(sk, name, _)| (sk, name))
            });
            if hover != self.regions.profile_hover {
                self.regions.profile_hover = hover;
                ui.ctx().request_repaint();
            }
        } else {
            self.regions.profile_hover = None;
        }
        let profile_clicked = takes_profile && out.clicked.is_some() && {
            let candidates = self.profile_candidates(cx);
            let at = out.response.interact_pointer_pos().map(local);
            at.and_then(|(sx, sy)| {
                let solid =
                    gustave_viewport::pick::pick_face(&scene, &out.frame, sx, sy).map(|h| h.t);
                self.regions
                    .profile_at(cx.host.doc(), &candidates, &out.frame, sx, sy, solid)
            })
            .map(|(sk, name, n)| self.click_profile(cx, sk, &name, n))
            .is_some()
        };
        // Un clic sur une région du profil l'ajoute au champ « Régions » ou l'en retire.
        let region_clicked = profile_clicked
            || out.clicked.is_some()
                && region_target.is_some_and(|sk| {
                    let at = out.response.interact_pointer_pos().map(local);
                    at.and_then(|(sx, sy)| self.regions.at(cx.host.doc(), sk, &out.frame, sx, sy))
                        .is_some_and(|name| self.toggle_region(cx, sk, &name))
                });
        let wants_points = self.wants_sketch_points(cx);
        let hovered_point = out.response.hover_pos().and_then(|p| {
            let (sx, sy) = local(p);
            nearest_sketch_point(
                &self.sketch_point_candidates(cx, wants_points),
                &out.frame,
                sx,
                sy,
            )
            .map(|sp| sp.name.clone())
        });
        if hovered_point != self.hovered_sketch_point {
            self.hovered_sketch_point = hovered_point;
            ui.ctx().request_repaint();
        }

        // Clicks: pick faces, edges and construction objects (Shift or Ctrl adds /
        // removes).
        if let Some(click) = out.clicked.filter(|_| !region_clicked) {
            let add = out.modifiers.shift || out.modifiers.command;
            let pointer = out.response.interact_pointer_pos().map(local);
            let datum = pointer.and_then(|(sx, sy)| {
                pick_datum(&datums, &dscale, &out.frame, sx, sy, click.map(|h| h.t))
            });
            let mut event = None;
            let sketch_point = match (pointer, self.wants_sketch_points(cx)) {
                (Some((sx, sy)), true) => nearest_sketch_point(
                    &self.sketch_point_candidates(cx, true),
                    &out.frame,
                    sx,
                    sy,
                )
                .cloned(),
                _ => None,
            };
            let picked = if let Some(sp) = sketch_point {
                let p = Picked {
                    body: sp.sketch.clone(),
                    kind: PickedKind::SketchPoint,
                    name: sp.name.clone(),
                };
                event = Some(PickEvent {
                    picked: p.clone(),
                    point: Some([sp.position.x, sp.position.y, sp.position.z]),
                    face_uv: None,
                    support: sketch_face_support(cx.host.doc(), &sp.sketch),
                });
                Some(p)
            } else if let Some(id) = datum {
                datums.iter().find(|d| d.id == id).map(|d| Picked {
                    body: String::new(),
                    kind: PickedKind::of_datum(d.shape.kind()),
                    name: d.name.clone(),
                })
            } else {
                click.and_then(|h| {
                    let (p, face_uv) = self.element_pick(&scene, &h)?;
                    event = Some(PickEvent {
                        picked: p.clone(),
                        point: Some([h.point.x, h.point.y, h.point.z]),
                        face_uv,
                        support: None,
                    });
                    Some(p)
                })
            };
            match picked {
                Some(p) => {
                    let ev = event.unwrap_or_else(|| PickEvent {
                        picked: p.clone(),
                        point: None,
                        face_uv: None,
                        support: None,
                    });
                    if let Some(choice) = self.support_choice.clone() {
                        // Choix du support d'une esquisse : face plane ou plan cliqué.
                        let support = match p.kind {
                            PickedKind::Face => Some(json!({"face": p.name, "body": p.body})),
                            PickedKind::Plane => Some(json!({"plane": p.name})),
                            _ => None,
                        };
                        match support {
                            Some(s) => {
                                self.use_support(cx, choice, s);
                            }
                            None => cx.toasts.push(ToastKind::Info, Msg::SupportPickHint.text()),
                        }
                    } else if self.repair_click(cx, &p) {
                        // Reconnexion graphique : le clic sert la réparation.
                    } else if self.route_pick(cx, &ev) {
                        // Le champ actif du dialogue dédié a reçu le clic (sa valeur
                        // s'affiche dans le dialogue) : il ne reste pas sélectionné.
                        self.picks.clear();
                    } else {
                        if self.measure.on && !p.kind.is_datum() {
                            crate::measure_tool::MeasureTool::click(&mut self.picks, p.clone());
                        } else if add {
                            if let Some(i) = self.picks.iter().position(|q| *q == p) {
                                self.picks.remove(i);
                            } else {
                                self.picks.push(p.clone());
                            }
                        } else {
                            self.picks = vec![p.clone()];
                        }
                        if p.kind.is_datum() {
                            if let Some(id) = datum {
                                *cx.selection = Selection {
                                    object: Some(id.to_string()),
                                    entity: None,
                                };
                            }
                        } else {
                            self.select_pick(cx, &p);
                        }
                        self.feed_dressup_dialog(cx);
                    }
                }
                None if self.support_choice.is_some() => {
                    cx.toasts.push(ToastKind::Info, Msg::SupportPickHint.text());
                }
                None if !add => {
                    self.picks.clear();
                    *cx.selection = Selection::default();
                }
                None => {}
            }
        }
        // Rectangle de sélection relâché (fenêtre ou capture).
        if let Some(b) = out.boxed {
            self.box_select(cx, &scene, &out.frame, b);
        }
        // Échap sans dialogue ouvert : vide la sélection 3D et celle de l'arbre (R-202),
        // sinon le corps de la fonction sélectionnée resterait surligné.
        if cx.dialog.is_none()
            && !busy_with_esc
            && (!self.picks.is_empty() || cx.selection.object.is_some())
            && !ui.ctx().text_edit_focused()
            && ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.picks.clear();
            *cx.selection = Selection::default();
        }
        // Clic droit (R-210) : l'élément sous le pointeur devient la sélection s'il n'en
        // fait pas partie, puis un menu propose les actions applicables.
        if out.response.secondary_clicked() && !busy_with_esc {
            let hovered = self
                .view
                .hovered()
                .and_then(|h| self.element_pick(&scene, &h).map(|(p, _)| p));
            if let Some(p) = hovered
                && !self.picks.contains(&p)
            {
                self.select_pick(cx, &p);
                self.picks = vec![p];
            }
        }
        let actions = if busy_with_esc {
            Vec::new()
        } else {
            self.view_actions(cx.host.doc(), cx.selection)
        };
        let mut chosen = None;
        if !actions.is_empty() {
            controls::context_menu(ui, &out.response, |ui| {
                for (i, (icon, label, action)) in actions.iter().enumerate() {
                    if i > 0 && matches!(action, ViewAction::Delete | ViewAction::Clear) {
                        controls::separator(ui);
                    }
                    if controls::menu_item(ui, *icon, label, None, true).clicked() {
                        chosen = Some(i);
                    }
                }
            });
        }
        if let Some(i) = chosen {
            let action = actions[i].2.clone();
            self.run_view_action(cx, action);
        }

        // Points d'esquisse (E-15) : tous quand un dialogue les demande, sinon celui
        // qui est survolé.
        self.paint_sketch_points(ui, rect, &out.frame, cx, wants_points);
        self.paint_vertices(ui, rect, &out.frame, &scene, cx);
        if self.measure.on {
            let close =
                crate::measure_tool::MeasureTool::paint(ui, rect, &out.frame, measured.as_ref());
            // Échap sans élément choisi, ou le bouton du panneau : l'outil se ferme.
            let esc = cx.dialog.is_none()
                && self.picks.is_empty()
                && !ui.ctx().text_edit_focused()
                && ui.input(|i| i.key_pressed(egui::Key::Escape));
            if close || esc {
                self.measure.toggle();
            }
        }

        // Overlays.
        self.mode_buttons(ui, rect, cx);
        self.filter_bar(ui, rect);
        self.support_banner(ui, rect, cx);
        let p = cx.theme.palette;
        let painter = ui.painter_at(rect);
        // Infobulle : nom persistant de la face survolée et rôle d'une face filetée.
        if let Some(h) = self.view.hovered()
            && let Element::Face(f) = h.pick.element
            && let Some(it) = scene.items.get(h.pick.item)
            && !it.key.starts_with("ghost:")
        {
            let name = it.mesh.face_name(f).to_string();
            if let Some(role) = face_role_label(&name, &self.thread_faces.1) {
                out.response
                    .clone()
                    .on_hover_text_at_pointer(format!("{name}\n{role}"));
            } else if let Some(occ) = occurrence_of_key(cx.host.doc(), &it.key) {
                // Assemblage (R-702) : nom de l'occurrence survolée et de sa face.
                out.response
                    .clone()
                    .on_hover_text_at_pointer(format!("{occ} · {name}"));
            }
        }
        if !self.picks.is_empty() {
            // Noms lisibles ; plusieurs arêtes (ou faces) d'un corps : « 4 arêtes de Plaque ».
            let names = if self.picks.len() > 2
                && self
                    .picks
                    .iter()
                    .all(|p| matches!(p.kind, PickedKind::Face | PickedKind::Edge))
            {
                let items: Vec<(bool, String, String)> = self
                    .picks
                    .iter()
                    .map(|p| (p.kind == PickedKind::Edge, p.body.clone(), p.name.clone()))
                    .collect();
                readable_list(&items)
            } else {
                let labels: Vec<String> = self.picks.iter().map(|p| self.pick_label(p)).collect();
                labels.join(", ")
            };
            let text = Msg::Picked3d.fmt(&[&self.picks.len(), &names]);
            let galley = painter.layout(
                text,
                FontId::proportional(typography::SMALL),
                p.text.to_egui(),
                (rect.width() - 160.0).max(100.0),
            );
            let at = pos2(rect.left() + 12.0, rect.top() + 84.0);
            let bg = Rect::from_min_size(at, galley.size()).expand(5.0);
            painter.rect_filled(bg, 4.0, p.bg_elevated.to_egui().gamma_multiply(0.92));
            painter.galley(at, galley, p.text.to_egui());
        }
        if scene.items.is_empty() && scene.lines.is_empty() {
            // Message selon le mode (R-1132) : en assemblage, une pièce à insérer ; en
            // pièce, un conseil réalisable depuis le ruban.
            let (empty, hint) = if self.is_assembly {
                (Msg::ViewportNoPart, Msg::ViewportNoPartHint)
            } else {
                (Msg::Viewport3dEmpty, Msg::Viewport3dEmptyHint)
            };
            painter.text(
                rect.center() - vec2(0.0, 10.0),
                Align2::CENTER_CENTER,
                empty.text(),
                FontId::proportional(typography::HEADING),
                p.text_muted.to_egui(),
            );
            painter.text(
                rect.center() + vec2(0.0, 12.0),
                Align2::CENTER_CENTER,
                hint.text(),
                FontId::proportional(typography::SMALL),
                p.text_faint.to_egui(),
            );
        }
        // Encadré de la tâche en cours (R-514), mesuré d'abord : le bandeau d'état de
        // l'assemblage s'empile au-dessus, sans être recouvert (R-1151).
        let task = self
            .task_hint(cx.dialog.as_ref().map(|d| d.op))
            .map(|task| {
                let galley = painter.layout(
                    task,
                    FontId::proportional(typography::SMALL),
                    p.text.to_egui(),
                    (rect.width() - 40.0).max(100.0),
                );
                let at = pos2(
                    rect.center().x - galley.size().x / 2.0,
                    rect.bottom() - 16.0 - galley.size().y,
                );
                let bg = Rect::from_min_size(at, galley.size()).expand2(vec2(10.0, 5.0));
                (galley, at, bg)
            });
        if let Some(a) = &assembly {
            // R-705 : rouge pour un problème (interférence, liaison en conflit…), orange
            // pour des degrés de liberté restants (état normal en cours de travail).
            let color = match a.severity() {
                crate::model::AssemblySeverity::Problem => p.danger.to_egui(),
                crate::model::AssemblySeverity::Free => p.warning.to_egui(),
                crate::model::AssemblySeverity::Done => p.text_muted.to_egui(),
            };
            // À droite du trièdre (lot J2 du doc 19, ENV4-14) : le X restait caché.
            let left = assembly_banner_left(rect);
            let galley = painter.layout(
                a.summary(),
                FontId::proportional(typography::SMALL),
                color,
                (rect.right() - left - 12.0).max(100.0),
            );
            let bottom = assembly_banner_bottom(rect, task.as_ref().map(|t| t.2));
            let at = pos2(left, bottom - galley.size().y);
            let bg = Rect::from_min_size(at, galley.size()).expand(5.0);
            painter.rect_filled(bg, 4.0, p.bg_elevated.to_egui().gamma_multiply(0.92));
            painter.galley(at, galley, color);
        }
        // Glisser d'occurrence bloqué (R-709) : la raison près du curseur.
        if let Some(e) = self.drag.as_ref().and_then(|d| d.error.as_deref())
            && let Some(at) = out
                .response
                .interact_pointer_pos()
                .or(out.response.hover_pos())
        {
            let galley = painter.layout(
                e.to_string(),
                FontId::proportional(typography::SMALL),
                p.danger.to_egui(),
                320.0,
            );
            let at = at + vec2(18.0, 18.0);
            let bg = Rect::from_min_size(at, galley.size()).expand(5.0);
            painter.rect_filled(bg, 4.0, p.bg_elevated.to_egui());
            painter.galley(at, galley, p.danger.to_egui());
        }
        // Aide du bas : la tâche en cours d'abord (R-514), sinon la navigation.
        let nav = match self.view.navigation {
            _ if self.move_mode => Msg::MoveOccurrenceHint.text(),
            Navigation::Middle => Msg::Hint3d.text(),
            Navigation::Right => Msg::NavigationRight.text(),
            Navigation::Left => Msg::NavigationLeft.text(),
        };
        match task {
            Some((galley, at, bg)) => {
                painter.rect_filled(bg, 6.0, p.bg_elevated.to_egui().gamma_multiply(0.95));
                painter.rect_stroke(
                    bg,
                    6.0,
                    egui::Stroke::new(1.0, p.accent.to_egui()),
                    egui::StrokeKind::Inside,
                );
                painter.galley(at, galley, p.text.to_egui());
            }
            None => {
                painter.text(
                    pos2(rect.center().x, rect.bottom() - 12.0),
                    Align2::CENTER_BOTTOM,
                    nav,
                    FontId::proportional(typography::CAPTION),
                    p.text_muted.to_egui(),
                );
            }
        }
    }

    /// What the 3D view expects now, in one sentence (revue doc 19, R-514): the support
    /// of a sketch, the elements a dialog field waits for, what the picked elements allow;
    /// `None` when nothing is going on (the navigation help is shown instead).
    pub fn task_hint(&self, dialog_op: Option<&str>) -> Option<String> {
        if self.move_mode {
            return None;
        }
        if self.support_choice.is_some() {
            return Some(Msg::TaskSupport.text().to_string());
        }
        if let Some(d) = dialog_op {
            let field = self
                .active_field
                .as_ref()
                .filter(|(op, _)| op.as_str() == d)
                .and_then(|(_, f)| f.clone())
                .unwrap_or_default();
            let msg = match field.as_str() {
                f if f.contains("edge") => Msg::TaskPickEdges,
                f if f.contains("face") => Msg::TaskPickFaces,
                f if f.contains("point") => Msg::TaskPickPoints,
                f if f.contains("axis") || f.contains("plane") => Msg::TaskPickReference,
                "" => Msg::TaskDialog,
                _ => Msg::TaskPickInView,
            };
            return Some(msg.text().to_string());
        }
        if self.picks.is_empty() {
            return None;
        }
        let edges = self
            .picks
            .iter()
            .filter(|p| p.kind == PickedKind::Edge)
            .count();
        let faces = self
            .picks
            .iter()
            .filter(|p| p.kind == PickedKind::Face)
            .count();
        let n = self.picks.len();
        Some(if edges == n {
            Msg::TaskEdgesPicked.fmt(&[&n])
        } else if faces == n {
            Msg::TaskFacesPicked.fmt(&[&n])
        } else {
            Msg::TaskMixedPicked.fmt(&[&n])
        })
    }

    /// Draws the sketch points over the 3D view: discs (the dialog's chosen points in
    /// the selection colour) when a dialog asks for points, a ring and the readable name
    /// on the hovered one.
    fn paint_sketch_points(
        &self,
        ui: &egui::Ui,
        rect: Rect,
        frame: &gustave_viewport::ViewFrame,
        cx: &ViewportContext<'_>,
        wanted: bool,
    ) {
        let vp = &cx.theme.viewport;
        let painter = ui.painter_at(rect);
        let chosen: Vec<String> = match &self.dialog_draft {
            Some((_, params)) => params
                .get("points")
                .and_then(Json::as_array)
                .map(|l| {
                    l.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default(),
            None => Vec::new(),
        };
        let to_screen = |q: Vec3| {
            frame
                .project(q)
                .map(|s| pos2(rect.left() + s.x as f32, rect.top() + s.y as f32))
        };
        for sp in self.sketch_point_candidates(cx, wanted) {
            let hovered = self.hovered_sketch_point.as_deref() == Some(sp.name.as_str());
            if !wanted && !hovered {
                continue;
            }
            let Some(at) = to_screen(sp.position) else {
                continue;
            };
            let picked = chosen.contains(&sp.name);
            let fill = if picked {
                vp.selection
            } else if sp.construction {
                vp.construction
            } else {
                vp.under_constrained
            };
            painter.circle_filled(at, if picked { 5.0 } else { 3.5 }, fill.to_egui());
            painter.circle_stroke(
                at,
                if picked { 5.0 } else { 3.5 },
                egui::Stroke::new(1.0, cx.theme.palette.bg_surface.to_egui()),
            );
            if hovered {
                painter.circle_stroke(at, 8.0, egui::Stroke::new(2.0, vp.hover.to_egui()));
                let text = readable_element(&sp.name);
                let galley = painter.layout_no_wrap(
                    text,
                    FontId::proportional(typography::SMALL),
                    cx.theme.palette.text.to_egui(),
                );
                let pos = at + vec2(10.0, -10.0 - galley.size().y);
                let bg = Rect::from_min_size(pos, galley.size()).expand(3.0);
                painter.rect_filled(bg, 3.0, cx.theme.palette.bg_elevated.to_egui());
                painter.galley(pos, galley, cx.theme.palette.text.to_egui());
            }
        }
    }

    /// Named vertices (R-904): the hovered and the picked ones are drawn as dots (the
    /// renderers draw faces and edges only).
    fn paint_vertices(
        &self,
        ui: &egui::Ui,
        rect: Rect,
        frame: &gustave_viewport::ViewFrame,
        scene: &Scene,
        cx: &ViewportContext<'_>,
    ) {
        let vp = &cx.theme.viewport;
        let painter = ui.painter_at(rect);
        let mut dots: Vec<(Vec3, bool)> = Vec::new();
        if let Some(h) = self.view.hovered()
            && let Element::Vertex(v) = h.pick.element
            && let Some(vx) = scene
                .items
                .get(h.pick.item)
                .and_then(|it| it.mesh.vertices.get(v as usize))
        {
            dots.push((Vec3::from_f32(vx.point), false));
        }
        for p in self.picks.iter().filter(|p| p.kind == PickedKind::Vertex) {
            if let Some(vx) = scene.item_index(&p.body).and_then(|i| {
                scene.items[i]
                    .mesh
                    .vertices
                    .iter()
                    .find(|v| v.name == p.name)
            }) {
                dots.push((Vec3::from_f32(vx.point), true));
            }
        }
        for (q, picked) in dots {
            let Some(s) = frame.project(q) else { continue };
            let at = pos2(rect.left() + s.x as f32, rect.top() + s.y as f32);
            let color = if picked { vp.selection } else { vp.hover };
            painter.circle_filled(at, 4.5, color.to_egui());
            painter.circle_stroke(
                at,
                4.5,
                egui::Stroke::new(1.0, cx.theme.palette.bg_surface.to_egui()),
            );
        }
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
            self.repair_pick = None;
            self.repair_highlight.clear();
            return;
        };
        if !matches!(row.state, RowState::NeedsRepair(_)) {
            self.repair = None;
            self.repair_pick = None;
            self.repair_highlight.clear();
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
        // Liste calculée par le worker avec les vues de l'état courant.
        let Some(all) = part_views(cx.host.views()).and_then(|v| v.repair.as_ref()) else {
            return;
        };
        let entry = all["features"]
            .as_array()
            .and_then(|l| l.iter().find(|f| f["feature"] == row.name.as_str()))
            .cloned()
            .unwrap_or(Json::Null);
        self.repair = Some((rev, row.id, json!({"features": [entry]})));
        if std::mem::take(&mut self.arm_repair) {
            let lost = &self
                .repair
                .as_ref()
                .map(|r| r.2.clone())
                .unwrap_or_default()["features"][0]["lost"][0];
            if lost.is_object() {
                self.start_repair_pick(&row.name, lost);
            }
        }
    }

    /// Waits for a 3D click reconnecting the lost reference `lost` of `feature`; its
    /// candidates are highlighted.
    fn start_repair_pick(&mut self, feature: &str, lost: &Json) {
        let key = lost["key"]
            .as_str()
            .filter(|k| !k.is_empty())
            .map(String::from);
        let index = lost["index"].as_u64().unwrap_or(0);
        self.repair_pick = Some((feature.to_string(), key, index));
        self.repair_highlight = lost["candidates"]
            .as_array()
            .map(|c| {
                c.iter()
                    .filter_map(|c| c["id"].as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
    }

    /// Reference waiting for a 3D click (graphical repair).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn repair_pick(&self) -> Option<&(String, Option<String>, u64)> {
        self.repair_pick.as_ref()
    }

    /// Candidates highlighted in the 3D view.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn repair_highlight(&self) -> &[String] {
        &self.repair_highlight
    }

    /// Repair data of the selected feature, if it needs repair.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn repair_list(&self) -> Option<&Json> {
        self.repair.as_ref().map(|r| &r.2)
    }
}

impl PonceletWorkbench {
    /// « Ouvrir la pièce » (R-701): starts a new Poncelet window on the part file of the
    /// component or occurrence `id` (the assembly stays open in this one). A missing
    /// file is reported in plain words.
    fn open_part(&mut self, cx: &mut ViewportContext<'_>, id: ObjectId) {
        let doc = cx.host.doc();
        let Some(stored) = crate::model::part_path(doc, id) else {
            return;
        };
        let path = crate::model::resolve_part_path(&stored, self.doc_dir.as_deref());
        if !path.is_file() {
            cx.toasts
                .push(ToastKind::Warning, Msg::PartFileMissing.fmt(&[&stored]));
            return;
        }
        self.opened_parts.push(path.clone());
        // Nom du fichier seul, chemin complet au survol (R-1133).
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let opened = Msg::PartOpened.fmt(&[&name]);
        let full = Some(path.display().to_string());
        if !self.spawn_windows {
            cx.toasts.push_detailed(ToastKind::Info, opened, full);
            return;
        }
        // Lot M2 du doc 19 : la pièce s'ouvre dans un onglet de la même fenêtre (avant :
        // un nouveau processus Poncelet).
        let _ = (opened, full);
        cx.requests.push(ShellRequest::OpenTab(path));
    }

    /// « Ouvrir la pièce » opens the part in a tab (the interactive application) instead
    /// of only recording the path (scripted sessions, tests). Tabs of an interactive
    /// session name new objects in French, as the first one (R-1130).
    pub fn spawning_windows(mut self, on: bool) -> PonceletWorkbench {
        self.spawn_windows = on;
        self
    }

    /// Notepad and black box of the session (lot K5): the user's own, read from the
    /// configuration folder, in an interactive session.
    pub fn with_diagnostics(mut self, d: crate::diagnostics::Diagnostics) -> PonceletWorkbench {
        self.diagnostics = d;
        self
    }

    #[cfg(test)]
    /// Notepad and black box (tests).
    pub fn diagnostics(&self) -> &crate::diagnostics::Diagnostics {
        &self.diagnostics
    }

    #[cfg(test)]
    /// Notepad and black box, mutable (tests).
    pub fn diagnostics_mut(&mut self) -> &mut crate::diagnostics::Diagnostics {
        &mut self.diagnostics
    }
}

/// Properties of an assembly object: « fixed » box and remaining degrees of freedom of
/// an occurrence, reload of the part of an occurrence or a component.
fn assembly_properties(
    ui: &mut egui::Ui,
    doc: &Document,
    o: &gustave_document::Object,
    requests: &mut Vec<ShellRequest>,
) {
    use poncelet_core::assembly::{COMPONENT_KIND, OCCURRENCE_KIND, is_fixed};
    if o.kind != OCCURRENCE_KIND && o.kind != COMPONENT_KIND {
        return;
    }
    ui.add_space(6.0);
    // Pièce de l'occurrence ou du composant (R-701) : chemin, ouverture, déplacement.
    if let Some(path) = crate::model::part_path(doc, o.id) {
        controls::muted(ui, Msg::FieldPartFile.text());
        controls::mono(ui, &path).on_hover_text(&path);
        ui.horizontal_wrapped(|ui| {
            if Button::new(Msg::OpenPart.text())
                .icon(Icon::Open)
                .height(24.0)
                .show(ui)
                .clicked()
            {
                requests.push(ShellRequest::Command(OPEN_PART));
            }
            if o.kind == OCCURRENCE_KIND
                && Button::new(Msg::MoveOccurrenceBy.text())
                    .icon(Icon::Move)
                    .ghost()
                    .height(24.0)
                    .show(ui)
                    .clicked()
            {
                requests.push(ShellRequest::Invoke {
                    op: "design.occurrence.move".into(),
                    params: json!({"occurrence": o.name}),
                    preview: true,
                });
            }
        });
        ui.add_space(4.0);
    }
    if o.kind == OCCURRENCE_KIND {
        let mut fixed = is_fixed(o);
        if controls::checkbox(ui, &mut fixed, Msg::FieldFixed.text()).changed() {
            requests.push(ShellRequest::Execute {
                op: "design.occurrence.fix".into(),
                params: json!({"occurrences": [o.name], "fixed": fixed}),
            });
        }
    }
    let component = match o.props.get("component") {
        Some(gustave_document::Value::Ref(c)) => doc.get(*c),
        _ => Some(o),
    };
    // Visserie (lot L2) : générée depuis les tables, aucun fichier à recharger.
    let component = component
        .filter(|c| !poncelet_core::assembly::is_standard_component(c))
        .map(|c| c.name.clone());
    if let Some(c) = component
        && Button::new(Msg::AssemblyReload.text())
            .icon(Icon::Import)
            .height(24.0)
            .show(ui)
            .clicked()
    {
        requests.push(ShellRequest::Execute {
            op: "design.component.reload".into(),
            params: json!({"component": c}),
        });
    }
}

/// Feature that created a face or an edge, from its persistent name (`Plaque/end` →
/// `Plaque`; an edge `A/x & A/y` belongs to `A` when both faces do).
pub fn feature_of_element(doc: &Document, name: &str) -> Option<String> {
    let mut owner: Option<&str> = None;
    for part in name.split(" & ") {
        let f = part.trim().split('/').next()?;
        match owner {
            Some(o) if o != f => return None,
            _ => owner = Some(f),
        }
    }
    owner.filter(|f| doc.by_name(f).is_some()).map(String::from)
}

/// Feature that **created** a face or an edge (revue doc 19, lot H3, R-1612): the
/// faces an operation keeps from its input are named under it (`Extrusion2/in0(…)` for a
/// side of the box an extruded cut went through) — the generator of the name is the
/// feature that made them (`Extrusion1`), not the last one that touched them. An edge
/// belongs to a feature when both its faces do.
pub fn creator_of_element(doc: &Document, name: &str) -> Option<String> {
    let mut faces = edge_faces(name);
    if faces.is_empty() {
        faces.push(name.split(" #").next().unwrap_or(name).trim().to_string());
    }
    let mut owner: Option<String> = None;
    for face in &faces {
        let f = match poncelet_core::parse_topo_id(face) {
            Ok(id) => id.root().feature.clone(),
            Err(_) => face.split('/').next()?.to_string(),
        };
        match &owner {
            Some(o) if *o != f => return None,
            _ => owner = Some(f),
        }
    }
    owner.filter(|f| doc.by_name(f).is_some())
}

/// Names of faces and edges held by the parameters of a dialog (strings with a `/`,
/// alone or in lists), for their persistent highlight (revue doc 19, R-1103).
/// The two faces an edge named `A & B` (optionally ` #n`) lies between.
/// Only the top-level ` & ` counts: face names may themselves hold brackets with ` & `
/// (`Conge1/fillet[A & B] & Plaque/end`).
pub(crate) fn edge_faces(edge: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0i32, 0usize);
    let bytes = edge.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'[' => depth += 1,
            b']' => depth -= 1,
            b' ' if depth == 0 && edge[i..].starts_with(" & ") => {
                parts.push(edge[start..i].trim().to_string());
                start = i + 3;
                i += 3;
                continue;
            }
            b' ' if depth == 0 && edge[i..].starts_with(" #") => break,
            _ => {}
        }
        i += 1;
    }
    if parts.is_empty() {
        return Vec::new();
    }
    parts.push(edge[start..i].trim().to_string());
    parts
}

/// Failing edge of the fillet or chamfer of the open dialog: `edge` parameter of its
/// preview error (revue doc 19, lot F, R-1145).
fn failing_edge_of<'a>(d: gustave_shell::DialogState<'a>) -> Option<&'a str> {
    if !matches!(d.op, "design.fillet" | "design.chamfer") {
        return None;
    }
    d.preview_fault?.params.get("edge").and_then(Json::as_str)
}

/// Every text of the parameters of a dialog (names of faces, edges, bodies, planes…),
/// at any depth.
fn dialog_texts(params: &Json, out: &mut HashSet<String>) {
    match params {
        Json::String(s) => {
            out.insert(s.clone());
        }
        Json::Array(items) => items.iter().for_each(|v| dialog_texts(v, out)),
        Json::Object(m) => m.values().for_each(|v| dialog_texts(v, out)),
        _ => {}
    }
}

fn dialog_element_names(params: &Json) -> Vec<&str> {
    let mut out = Vec::new();
    let Some(m) = params.as_object() else {
        return out;
    };
    for v in m.values() {
        match v {
            Json::String(s) if s.contains('/') => out.push(s.as_str()),
            Json::Array(items) => out.extend(
                items
                    .iter()
                    .filter_map(Json::as_str)
                    .filter(|s| s.contains('/')),
            ),
            _ => {}
        }
    }
    out
}

/// Cached solid the feature `edited` builds on: the feature before it in its body
/// (revue doc 19, R-1101), as `(feature id, shape key)`.
fn input_shape_of(doc: &Document, edited: &str) -> Option<(ObjectId, u64)> {
    let body = poncelet_core::bodies(doc)
        .into_iter()
        .find(|b| b.features.iter().any(|f| f == edited))?;
    let pos = body.features.iter().position(|f| f == edited)?;
    let input = doc.by_name(body.features.get(pos.checked_sub(1)?)?)?;
    let key = match doc.outputs(input.id)?.get("shape_key")? {
        gustave_document::Value::Text(k) => poncelet_core::key_from_text(k)?,
        _ => return None,
    };
    Some((input.id, key))
}

/// Coordinates of `point` in the canonical frame of the planar face `face` of `mesh`
/// (the frame of `design.hole` positions and of sketches placed on the face).
pub fn face_uv(mesh: &gustave_viewport::ViewMesh, face: u32, point: Vec3) -> Option<[f64; 2]> {
    use poncelet_core::kernel_api::gustave_math as gm;
    let n = face_normal(mesh, face)?;
    let f = poncelet_core::Frame::canonical(
        gm::Point3::new(point.x, point.y, point.z),
        gm::Vec3::new(n.x, n.y, n.z),
    )?;
    let d = gm::Point3::new(point.x, point.y, point.z) - f.origin;
    Some([d.dot(f.x), d.dot(f.y)])
}

/// Outward normal of a face of a display mesh (area-weighted triangle normals).
pub fn face_normal(mesh: &gustave_viewport::ViewMesh, face: u32) -> Option<Vec3> {
    let mut acc = Vec3::ZERO;
    for (t, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        if mesh.tri_faces.get(t) != Some(&face) {
            continue;
        }
        let p = |i: u32| Vec3::from_f32(mesh.positions[i as usize]);
        let (a, b, c) = (p(tri[0]), p(tri[1]), p(tri[2]));
        acc += (b - a).cross(c - a);
    }
    acc.normalized()
}

fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

/// Thread section of the properties panel: recorded threads, gauge plane of a taper
/// thread and the findings of `thread_check`.
fn thread_properties(ui: &mut egui::Ui, doc: &Document, o: &gustave_document::Object) {
    let threads = recorded_threads(doc, o.id);
    if threads.is_empty() {
        return;
    }
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        Icon::Thread.show(ui, 16.0, ui.visuals().text_color());
        controls::section_header(ui, Msg::ThreadSection.text());
    });
    for t in &threads {
        if let Some(d) = t["designation"].as_str() {
            controls::mono(ui, d);
        }
    }
    let out = |k: &str| match doc.outputs(o.id).and_then(|out| out.get(k)) {
        Some(gustave_document::Value::Json(j)) => Some(j.clone()),
        _ => None,
    };
    if let Some(g) = out("gauge_plane") {
        let f = |k: &str| {
            g[k].as_f64()
                .map_or("?".to_string(), |v| gustave_widgets::numfmt::fixed(v, 3))
        };
        let turns = g["standoff_turns"].as_f64().map_or("?".to_string(), |v| {
            let t = gustave_widgets::numfmt::fixed(v, 2);
            if v >= 0.0 { format!("+{t}") } else { t }
        });
        controls::muted(
            ui,
            Msg::ThreadGaugePlane.fmt(&[
                &f("distance_from_start_mm"),
                &f("gauge_diameter_mm"),
                &turns,
            ]),
        );
    }
    let issues = out("thread_check")
        .and_then(|j| j.as_array().cloned())
        .unwrap_or_default();
    if o.kind == poncelet_core::THREAD_KIND {
        controls::label(ui, Msg::ThreadChecks.text());
        if issues.is_empty() {
            controls::muted(ui, Msg::ThreadNoIssue.text());
        }
        let p = gustave_widgets::style::theme(ui.ctx()).palette;
        for i in issues {
            let color = match i["severity"].as_str() {
                Some("error") => p.danger,
                Some("warning") => p.warning,
                _ => p.text_muted,
            };
            controls::colored(
                ui,
                format!("• {}", crate::thread_texts::issue_text_json(&i)),
                color,
            );
        }
    }
}

/// Sends the edits of the parameter table: one operation each (deletion through its
/// confirmation dialog).
fn push_param_edits(cx: &mut ViewportContext<'_>, edits: Vec<crate::params_panel::ParamEdit>) {
    use crate::params_panel::ParamEdit;
    for e in edits {
        let (op, params) = e.request();
        if let ParamEdit::Reveal(object) = &e {
            // Utilisateur cliqué dans la table : il est sélectionné (arbre, propriétés).
            if let Some(o) = cx.host.doc().by_name(object) {
                *cx.selection = Selection {
                    object: Some(o.id.to_string()),
                    entity: None,
                };
            }
        } else if matches!(e, ParamEdit::Delete { .. }) {
            cx.requests.push(ShellRequest::Invoke {
                op: op.into(),
                params,
                preview: true,
            });
        } else {
            cx.requests.push(ShellRequest::Execute {
                op: op.into(),
                params,
            });
        }
    }
}

/// Why the tree row `from` may not be dropped in the gap `gap` (R-211): it would come
/// before a feature it uses, or after one that uses it (parameters are global and do not
/// count). `uses` are the direct dependencies of the row's object
/// ([`Document::dependency_map`]).
pub fn move_blocked(
    doc: &Document,
    uses: &[ObjectId],
    rows: &[FeatureRow],
    from: usize,
    gap: usize,
) -> Option<String> {
    let row = rows.get(from)?;
    let pos = |o: ObjectId| rows.iter().position(|r| r.id == o);
    for d in uses {
        if let Some(i) = pos(*d)
            && i != from
            && i >= gap
        {
            return Some(Msg::MoveBlockedUses.fmt(&[&row.name, &rows[i].name]));
        }
    }
    for u in doc.dependants(row.id) {
        if let Some(j) = pos(u)
            && j != from
            && j < gap
        {
            return Some(Msg::MoveBlockedUsedBy.fmt(&[&row.name, &rows[j].name]));
        }
    }
    None
}

/// Tolerance of the sketch point pick, in pixels.
const SKETCH_POINT_TOLERANCE_PX: f64 = 9.0;

/// The sketch point nearest to the screen position `(sx, sy)` within the tolerance.
fn nearest_sketch_point<'a>(
    points: &[&'a SketchPoint3],
    frame: &gustave_viewport::ViewFrame,
    sx: f64,
    sy: f64,
) -> Option<&'a SketchPoint3> {
    let mut best: Option<(f64, &SketchPoint3)> = None;
    for p in points {
        let Some(q) = frame.project(p.position) else {
            continue;
        };
        let d = (q.x - sx).hypot(q.y - sy);
        if d <= SKETCH_POINT_TOLERANCE_PX && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, p));
        }
    }
    best.map(|b| b.1)
}

/// `design.repair` parameters reconnecting reference `index` (of the property `key`, if
/// the feature has several) of `feature` to `id`.
pub fn repair_params(
    feature: &str,
    key: Option<&str>,
    index: u64,
    kind: PickedKind,
    id: &str,
) -> Json {
    let kind_key = match kind {
        PickedKind::Face | PickedKind::Plane | PickedKind::Body => "face",
        PickedKind::Edge | PickedKind::Axis => "edge",
        PickedKind::Point | PickedKind::SketchPoint | PickedKind::Vertex => "vertex",
    };
    let mut p = json!({"feature": feature, "reference": index});
    p[kind_key] = json!(id);
    if let Some(k) = key {
        p["key"] = json!(k);
    }
    p
}

impl PonceletWorkbench {
    /// What Del deletes in the 3D view (E-50): the features whose faces, or the
    /// construction objects, are picked (several at once), else the selected object.
    pub fn delete_target(&self, doc: &Document, selection: &Selection) -> RemoveTarget {
        let mut names: Vec<String> = Vec::new();
        for p in &self.picks {
            let found: Vec<String> = match p.kind {
                PickedKind::Plane | PickedKind::Axis | PickedKind::Point => vec![p.name.clone()],
                PickedKind::Face | PickedKind::Edge => {
                    creator_of_element(doc, &p.name).into_iter().collect()
                }
                // Un corps entier (filtre « Corps », R-206) : toutes ses fonctions ; une
                // occurrence d'assemblage : l'occurrence.
                PickedKind::Body => match poncelet_core::find_body(doc, &p.body) {
                    Ok(b) => b.features,
                    Err(_) => occurrence_of_key(doc, &p.body)
                        .map(String::from)
                        .into_iter()
                        .collect(),
                },
                PickedKind::SketchPoint | PickedKind::Vertex => Vec::new(),
            };
            for n in found {
                if !names.contains(&n) {
                    names.push(n);
                }
            }
        }
        if !names.is_empty() {
            return RemoveTarget::objects(names);
        }
        match gustave_shell::doc_view::selected_object(doc, selection) {
            // Entité d'esquisse sélectionnée (propriétés) : l'entité, pas l'esquisse (R-204).
            Some(o) if o.kind == poncelet_core::SKETCH_KIND && selection.entity.is_some() => {
                RemoveTarget::entities(&o.name, selection.entity.into_iter().collect())
            }
            Some(o) if o.kind != "core.parameter" => RemoveTarget::objects(vec![o.name.clone()]),
            _ => RemoveTarget::default(),
        }
    }

    /// Support of a new sketch from the selection: a picked planar face, a picked or
    /// selected construction plane.
    fn selected_support(&self, doc: &Document) -> Option<Json> {
        if let Some(f) = self.picks.iter().find(|p| p.kind == PickedKind::Face) {
            return Some(json!({"face": f.name, "body": f.body}));
        }
        if let Some(p) = self.picks.iter().find(|p| p.kind == PickedKind::Plane) {
            return Some(json!({"plane": p.name}));
        }
        gustave_shell::doc_view::selected_object(doc, &self.selection)
            .filter(|o| o.kind == poncelet_core::PLANE_KIND)
            .map(|o| json!({"plane": o.name}))
    }

    /// « New sketch » (E-10): directly on the selected planar face or plane, else the 3D
    /// view waits for the support (base planes shown, planar faces clickable).
    fn new_sketch(&mut self, cx: &mut ViewportContext<'_>) {
        self.mode = Mode::Model;
        *cx.active_tool = None;
        match self.selected_support(cx.host.doc()) {
            Some(s) if self.use_support(cx, SupportChoice::New, s.clone()) => {}
            _ => {
                self.picks.clear();
                self.support_choice = Some(SupportChoice::New);
            }
        }
    }

    /// Sketch explicitly targeted by the selection (the sketch itself, or one of its
    /// entities), if any.
    fn targeted_sketch(doc: &Document, selection: &Selection) -> Option<String> {
        gustave_shell::doc_view::selected_object(doc, selection)
            .filter(|o| o.kind == "sketch.sketch")
            .map(|o| o.name.clone())
    }

    /// « 2D sketch » or a drawing tool (R-013): edits the targeted sketch; without one,
    /// starts a new sketch (support choice) instead of drawing in some sketch of the
    /// document. `tool` is the drawing tool to give back once the sketch exists.
    fn enter_sketch(&mut self, cx: &mut ViewportContext<'_>, tool: Option<&'static str>) {
        if Self::targeted_sketch(cx.host.doc(), cx.selection).is_some() {
            self.mode = Mode::Sketch;
            *cx.active_tool = tool;
            return;
        }
        self.new_sketch(cx);
        if self.mode == Mode::Sketch {
            *cx.active_tool = tool;
        } else {
            self.pending_tool = tool;
        }
    }

    /// Starts choosing another support for the sketch `name` (`design.sketch.place`).
    pub fn change_support(&mut self, name: &str) {
        self.mode = Mode::Model;
        self.picks.clear();
        self.support_choice = Some(SupportChoice::Place(name.to_string()));
    }

    /// Support being chosen in the 3D view, if any.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn support_choice(&self) -> Option<&SupportChoice> {
        self.support_choice.as_ref()
    }

    /// Uses `support` (`plane` or `face` + `body`) for `choice`: checked by
    /// `design.sketch.support` (a curved face is refused with the reason), then the
    /// sketch is created and opened in the sketch editor — or moved. The 3D view turns
    /// normal to the sketch. Returns `true` when done.
    fn use_support(
        &mut self,
        cx: &mut ViewportContext<'_>,
        choice: SupportChoice,
        support: Json,
    ) -> bool {
        let probe = cx.host.execute(
            "design.sketch.support",
            support.clone(),
            ExecOptions {
                dry_run: true,
                ..ExecOptions::default()
            },
        );
        let info = match probe {
            Ok(r) if r.result["valid"].as_bool() == Some(true) => r.result,
            Ok(r) => {
                // Raison rédigée à partir du code (R-402), jamais le message anglais.
                let why = gustave_widgets::messages::fault_text(
                    r.result["code"].as_str().unwrap_or("generic"),
                    &Default::default(),
                    r.result["message"].as_str().unwrap_or(""),
                );
                cx.toasts
                    .push(ToastKind::Warning, Msg::SketchSupportInvalid.fmt(&[&why]));
                return false;
            }
            Err(e) => {
                cx.toasts.push(
                    ToastKind::Warning,
                    Msg::SketchSupportInvalid.fmt(&[&gustave_shell::doc_view::op_error_text(&e)]),
                );
                return false;
            }
        };
        // Support nommé en mots (« Face d'extrémité de Plaque »), jamais `Plaque/end`
        // (R-405).
        let label = crate::model::readable_element(
            support["face"]
                .as_str()
                .or(support["plane"].as_str())
                .unwrap_or(""),
        );
        let (op, params) = match &choice {
            SupportChoice::New => {
                // Arêtes de la face, origine et axes ajoutés à la création, même étape
                // d'annulation (R-102).
                let mut p = support;
                p["references"] = json!(true);
                ("design.sketch.create", p)
            }
            SupportChoice::Place(sketch) => {
                let mut p = support;
                p["sketch"] = json!(sketch);
                ("design.sketch.place", p)
            }
        };
        match cx.host.execute(op, params, ExecOptions::default()) {
            Ok(r) => {
                self.support_choice = None;
                self.picks.clear();
                if let Some(n) = info["frame"]["normal"].as_array() {
                    let f = |i: usize| n.get(i).and_then(Json::as_f64).unwrap_or(0.0);
                    self.view.camera.look_from(Vec3::new(f(0), f(1), f(2)));
                }
                let name = r.result["name"].as_str().unwrap_or("").to_string();
                if let Some(o) = cx.host.doc().by_name(&name) {
                    *cx.selection = Selection {
                        object: Some(o.id.to_string()),
                        entity: None,
                    };
                }
                let msg = match choice {
                    SupportChoice::New => {
                        // Nouvelle esquisse : on y entre, outil Ligne prêt (E-10/E-13) ; l'outil
                        // de tracé qui a lancé la création reprend (R-013).
                        self.mode = Mode::Sketch;
                        *cx.active_tool = Some(self.pending_tool.take().unwrap_or("line"));
                        Msg::SketchCreatedOn.fmt(&[&name, &label])
                    }
                    SupportChoice::Place(_) => Msg::SketchPlacedOn.fmt(&[&name, &label]),
                };
                cx.toasts.push(ToastKind::Success, msg);
                true
            }
            Err(e) => {
                cx.toasts
                    .push(ToastKind::Error, gustave_shell::doc_view::op_failed(op, &e));
                false
            }
        }
    }

    /// Base planes XY, XZ, YZ as construction planes (support choice).
    fn base_planes(&mut self) -> Vec<DatumView> {
        if self.base_planes.is_empty() {
            use poncelet_core::SketchPlane;
            self.base_planes = [
                ("XY", SketchPlane::XY),
                ("XZ", SketchPlane::XZ),
                ("YZ", SketchPlane::YZ),
            ]
            .into_iter()
            .map(|(name, plane)| DatumView {
                id: ObjectId::new(),
                name: name.to_string(),
                shape: DatumShape::Plane(poncelet_core::Frame::base(plane, 0.0)),
            })
            .collect();
        }
        self.base_planes.clone()
    }

    /// Banner of the support choice: what to click, the base planes, Cancel.
    fn support_banner(&mut self, ui: &mut egui::Ui, rect: Rect, cx: &mut ViewportContext<'_>) {
        let Some(choice) = self.support_choice.clone() else {
            return;
        };
        let w = (rect.width() - 40.0).clamp(200.0, 640.0);
        let bar = Rect::from_min_size(
            pos2(rect.center().x - w / 2.0, rect.top() + 84.0),
            vec2(w, 64.0),
        );
        let p = cx.theme.palette;
        ui.painter()
            .rect_filled(bar, 6.0, p.bg_elevated.to_egui().gamma_multiply(0.95));
        ui.painter().rect_stroke(
            bar,
            6.0,
            egui::Stroke::new(1.0, p.accent.to_egui()),
            egui::StrokeKind::Inside,
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(bar.shrink(8.0))
                .layout(Layout::top_down(Align::Center)),
        );
        let title = match &choice {
            SupportChoice::New => Msg::SketchSupportTitle.text().to_string(),
            SupportChoice::Place(s) => Msg::SketchSupportPlace.fmt(&[s]),
        };
        controls::label(&mut child, title);
        let mut chosen = None;
        let mut cancel = false;
        child.horizontal(|ui| {
            controls::muted(ui, Msg::SketchSupportHint.text());
            // Boutons encadrés : ils ne se confondent pas avec le texte (R-514).
            for plane in ["XY", "XZ", "YZ"] {
                if Button::new(&Msg::SketchSupportBase.fmt(&[&plane]))
                    .height(22.0)
                    .show(ui)
                    .clicked()
                {
                    chosen = Some(plane);
                }
            }
            if Button::new(Msg::Cancel.text())
                .height(22.0)
                .show(ui)
                .clicked()
            {
                cancel = true;
            }
        });
        if let Some(plane) = chosen {
            self.use_support(cx, choice, json!({"plane": plane}));
        } else if cancel {
            self.support_choice = None;
        }
    }

    /// Opens the impact dialog of a deletion (nothing to delete: a toast says so).
    fn open_remove(&mut self, cx: &mut ViewportContext<'_>, target: RemoveTarget) {
        if target.is_empty() {
            cx.toasts.push(ToastKind::Info, Msg::RemoveNothing.text());
            return;
        }
        // La sélection suit ce qui est supprimé (R-205) : les propriétés montrent l'objet
        // de la boîte, pas une autre fonction.
        let first = target.features.first().or(target.sketch.as_ref());
        if let Some(o) = first.and_then(|n| cx.host.doc().by_name(n)) {
            let entity = match &target.sketch {
                Some(_) if target.features.is_empty() && target.entities.len() == 1 => {
                    target.entities.first().copied()
                }
                _ => None,
            };
            *cx.selection = Selection {
                object: Some(o.id.to_string()),
                entity,
            };
        }
        self.remove = Some(RemoveDialog::new(cx.host, target));
    }

    /// The open deletion dialog (tests).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn remove_dialog(&self) -> Option<&RemoveDialog> {
        self.remove.as_ref()
    }

    /// The element of a 3D hit as a pick (a whole body with the « Bodies » filter), with
    /// the face coordinates of the hit point.
    fn element_pick(&self, scene: &Scene, h: &PickHit) -> Option<(Picked, Option<[f64; 2]>)> {
        let it = scene.items.get(h.pick.item)?;
        if it.key.starts_with("ghost:")
            || it.key.starts_with("interference:")
            || it.key.starts_with("casting:")
        {
            return None;
        }
        let (kind, name) = match h.pick.element {
            _ if self.filter == SelFilter::Bodies => (PickedKind::Body, it.key.clone()),
            Element::Face(f) => (PickedKind::Face, it.mesh.face_name(f).to_string()),
            Element::Edge(e) => (
                PickedKind::Edge,
                it.mesh.edges.get(e as usize)?.name.clone(),
            ),
            Element::Vertex(v) => (
                PickedKind::Vertex,
                it.mesh.vertices.get(v as usize)?.name.clone(),
            ),
        };
        let face_uv = match h.pick.element {
            Element::Face(f) => face_uv(&it.mesh, f, h.point),
            _ => None,
        };
        Some((
            Picked {
                body: it.key.clone(),
                kind,
                name,
            },
            face_uv,
        ))
    }

    /// Actions of the context menu of the 3D view (R-210) for the current picks and
    /// selection, with the same predicates as [`Workbench::prefill`].
    pub fn view_actions(
        &self,
        doc: &Document,
        selection: &Selection,
    ) -> Vec<(Option<Icon>, String, ViewAction)> {
        let mut out: Vec<(Option<Icon>, String, ViewAction)> = Vec::new();
        if let Some(o) = gustave_shell::doc_view::selected_object(doc, selection)
            && crate::edit::editable(&o.kind)
        {
            out.push((
                None,
                format!("{}…", Msg::EditTitle.fmt(&[&o.name])),
                ViewAction::Edit(o.name.clone()),
            ));
        }
        // Occurrence d'assemblage sélectionnée ou survolée (lot 7, R-701) : ouvrir sa
        // pièce, la déplacer ; les outils de la pièce ne s'appliquent pas à ses faces.
        let occurrence = gustave_shell::doc_view::selected_object(doc, selection)
            .filter(|o| o.kind == poncelet_core::assembly::OCCURRENCE_KIND)
            .or_else(|| {
                self.picks.iter().find_map(|p| {
                    crate::model::occurrence_of_key(doc, &p.body).and_then(|n| doc.by_name(n))
                })
            });
        if let Some(o) = occurrence {
            out.push((
                Some(Icon::Open),
                Msg::OpenPart.text().into(),
                ViewAction::OpenPart(o.id),
            ));
            out.push((
                Some(Icon::Move),
                Msg::MoveOccurrenceBy.text().into(),
                ViewAction::MoveOccurrence(o.name.clone()),
            ));
        }
        let count = |k: PickedKind| {
            self.picks
                .iter()
                .filter(|p| p.kind == k && crate::model::occurrence_of_key(doc, &p.body).is_none())
                .count()
        };
        let (faces, edges) = (count(PickedKind::Face), count(PickedKind::Edge));
        if faces + edges > 0 {
            out.push((
                Some(Icon::Fillet),
                Msg::ToolFillet.text().into(),
                ViewAction::Invoke("design.fillet"),
            ));
            out.push((
                Some(Icon::Chamfer),
                Msg::ToolChamfer.text().into(),
                ViewAction::Invoke("design.chamfer"),
            ));
        }
        if faces == 1 && edges == 0 || count(PickedKind::Plane) == 1 && self.picks.len() == 1 {
            out.push((
                Some(Icon::Sketch),
                Msg::MenuSketchOnFace.text().into(),
                ViewAction::NewSketch,
            ));
        }
        if faces == 1 && edges == 0 {
            for (icon, label, op) in [
                (Icon::Hole, Msg::ToolHole, "design.hole"),
                (Icon::Thread, Msg::ToolThread, "design.thread"),
            ] {
                out.push((Some(icon), label.text().into(), ViewAction::Invoke(op)));
            }
        }
        if faces > 0 && edges == 0 {
            out.push((
                Some(Icon::Shell),
                Msg::ToolShell.text().into(),
                ViewAction::Invoke("design.shell"),
            ));
        }
        let body = self
            .picks
            .iter()
            .find(|p| {
                matches!(
                    p.kind,
                    PickedKind::Face | PickedKind::Edge | PickedKind::Body
                )
            })
            .and_then(|p| poncelet_core::find_body(doc, &p.body).ok());
        if let Some(b) = body {
            out.push((
                Some(Icon::ElementSave),
                Msg::MenuSaveElement.text().into(),
                ViewAction::SaveElement(b.name.clone()),
            ));
            out.push((
                Some(Icon::Hidden),
                Msg::MenuHideBody.text().into(),
                ViewAction::HideBody(b.name),
            ));
        }
        if !self.delete_target(doc, selection).is_empty() {
            out.push((
                Some(Icon::Erase),
                Msg::TreeDelete.text().into(),
                ViewAction::Delete,
            ));
        }
        if !self.picks.is_empty() || selection.object.is_some() {
            out.push((
                None,
                Msg::MenuClearSelection.text().into(),
                ViewAction::Clear,
            ));
        }
        out
    }

    /// Runs an action of the context menu of the 3D view.
    fn run_view_action(&mut self, cx: &mut ViewportContext<'_>, action: ViewAction) {
        match action {
            ViewAction::Edit(name) => cx.requests.push(ShellRequest::Edit(name)),
            ViewAction::Invoke(op) => cx.requests.push(ShellRequest::Invoke {
                op: op.into(),
                params: json!({}),
                preview: true,
            }),
            ViewAction::NewSketch => self.new_sketch(cx),
            ViewAction::HideBody(name) => cx.requests.push(ShellRequest::Execute {
                op: "design.visibility.set".into(),
                params: visibility_params(&name, true),
            }),
            ViewAction::OpenPart(id) => self.open_part(cx, id),
            ViewAction::SaveElement(body) => cx.requests.push(ShellRequest::Invoke {
                op: "design.element.save".into(),
                params: json!({"body": body}),
                preview: false,
            }),
            ViewAction::MoveOccurrence(name) => cx.requests.push(ShellRequest::Invoke {
                op: "design.occurrence.move".into(),
                params: json!({"occurrence": name}),
                preview: true,
            }),
            ViewAction::Delete => {
                let target = self.delete_target(cx.host.doc(), cx.selection);
                self.open_remove(cx, target);
            }
            ViewAction::Clear => {
                self.picks.clear();
                *cx.selection = Selection::default();
            }
        }
    }

    /// `true` while the 2D sketch editor is shown (hook for the contextual toolbar: its
    /// « Terminer l'esquisse » button calls [`PonceletWorkbench::finish_sketch`]).
    /// The 2D sketch editor (tests).
    #[cfg(test)]
    pub fn sketch_editor(&self) -> &SketchEditor {
        &self.sketch
    }

    /// Shows or hides the interferences of an assembly, as the view-bar button (tests).
    #[cfg(test)]
    pub fn set_hide_interferences(&mut self, hide: bool) {
        self.hide_interferences = hide;
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn in_sketch(&self) -> bool {
        self.mode == Mode::Sketch
    }

    /// Finishes the sketch being edited (E-13): drops what is in progress (shape,
    /// dimension, 2D selection), leaves the sketching tool and goes back to the 3D view.
    /// The shapes are already in the document (one undo step each): nothing is applied
    /// here.
    pub fn finish_sketch(&mut self, active_tool: &mut Option<&'static str>) {
        self.sketch.reset();
        *active_tool = None;
        // Retour en 3D (revue doc 19, R-501) : la vue normale au plan de l'esquisse ne
        // montre ni l'esquisse (confondue avec les axes de la grille) ni, ensuite, la
        // profondeur d'une extrusion ; vue isométrique cadrée sur tout (esquisses
        // comprises).
        if self.mode == Mode::Sketch {
            self.view.set_view(StandardView::Iso);
        }
        self.mode = Mode::Model;
    }

    /// A new document replaced the previous one (R-601): back to the 3D view, nothing
    /// picked; `assembly` opens it in the assembly context.
    fn new_document(&mut self, cx: &mut ViewportContext<'_>, assembly: bool) {
        self.finish_sketch(cx.active_tool);
        self.picks.clear();
        self.support_choice = None;
        self.pending_tool = None;
        self.remove = None;
        self.drag = None;
        self.active_field = None;
        self.move_mode = false;
        self.assembly_doc = assembly.then(|| cx.host.doc().meta.id.to_string());
    }

    /// Folder proposed for an export (R-604): the document's, else the last folder used,
    /// else the home folder.
    fn export_dir(&self) -> std::path::PathBuf {
        self.doc_path
            .as_deref()
            .and_then(std::path::Path::parent)
            .filter(|d| !d.as_os_str().is_empty())
            .map(std::path::Path::to_path_buf)
            .or_else(|| self.last_dir.clone().filter(|d| d.is_dir()))
            .or_else(gustave_shell::file_dialog::home_dir)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default()
    }

    /// [`Self::finish_sketch`] from the viewport, warning when the sketch stays
    /// over-constrained (revue doc 19, R-105): the extra constraints stay highlighted.
    fn finish_sketch_warned(&mut self, cx: &mut ViewportContext<'_>) {
        if let Some(name) = self.sketch.current_sketch()
            && let Some(scene) = gustave_canvas2d::sketch_scenes(cx.host.doc())
                .into_iter()
                .find(|s| s.name == name)
            && scene.status == gustave_canvas2d::ConstraintStatus::Over
        {
            let extra = scene.faulty.len().max(1);
            cx.toasts.push(
                ToastKind::Warning,
                Msg::SkFinishOverConstrained.fmt(&[&scene.name, &extra]),
            );
        }
        self.finish_sketch(cx.active_tool);
    }
}

impl Workbench for PonceletWorkbench {
    // Forme en cours avec saisie dynamique : les lettres vont aux champs (R-111).
    fn keyboard_captured(&self) -> bool {
        self.mode == Mode::Sketch && self.sketch.keyboard_captured()
    }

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
        cx.requests.append(&mut self.pending);
        // Lot K5 : bloc-notes, capture de l'état, boîte noire (avant les vues : Échap).
        let mode = self.toolbar_context();
        self.diagnostics.frame(&ui.ctx().clone(), cx, mode);
        // Dialogue fermé : son champ actif, son brouillon et la mesure de la face filetée
        // ne valent plus (R-307) ; la prochaine ouverture repart de son préremplissage.
        if cx.dialog.is_none() {
            self.active_field = None;
            self.dialog_draft = None;
            self.thread_face = None;
        }
        // Commandes de la barre d'outils (doc 17 E-13) : « Terminer l'esquisse ».
        for c in cx.commands {
            match *c {
                FINISH_SKETCH => self.finish_sketch_warned(cx),
                crate::sketch2d::CONSTRAIN_COMMAND => self.sketch.request_constrain(),
                SHOW_PARAMETERS => self.params.window = true,
                // En esquisse, Supprimer vise les entités choisies (éditeur d'esquisse).
                DELETE if self.mode == Mode::Sketch => self.sketch.request_delete(),
                DELETE => {
                    let target = self.delete_target(cx.host.doc(), cx.selection);
                    self.open_remove(cx, target);
                }
                NEW_SKETCH => self.new_sketch(cx),
                NEW_PART => self.new_document(cx, false),
                NEW_ASSEMBLY => self.new_document(cx, true),
                // Pièce d'étalonnage des filetages (lot I4 du doc 19, R-1857) : construite
                // dans le nouveau document, une étape d'annulation.
                crate::dialogs::lot_i4::NEW_THREAD_CALIBRATION => {
                    self.new_document(cx, false);
                    let size = crate::dialogs::lot_i4::take_calibration_size();
                    if let Some(params) = crate::dialogs::lot_i4::calibration_batch(&size) {
                        cx.requests.push(ShellRequest::Execute {
                            op: "core.batch".into(),
                            params,
                        });
                    }
                }
                OPEN_PART => {
                    if let Some(id) = cx
                        .selection
                        .object
                        .as_ref()
                        .and_then(|s| s.parse::<ObjectId>().ok())
                    {
                        self.open_part(cx, id);
                    }
                }
                CONSTRUCTION => self.sketch.toggle_construction(),
                GRID_SNAP => self.sketch.toggle_grid_snap(),
                MEASURE => self.measure.toggle(),
                IMPORT_IN_ASSEMBLY => {
                    cx.toasts
                        .push(ToastKind::Info, Msg::ImportAsComponent.text().to_string());
                    cx.requests.push(gustave_shell::ShellRequest::Invoke {
                        op: "design.occurrence.insert".into(),
                        params: json!({}),
                        preview: false,
                    });
                }
                _ => {}
            }
        }
        // Édition d'une esquisse : l'aval (extrusions, congés…) n'est pas recalculé à
        // chaque trait, il garde son état d'avant ; « Terminer l'esquisse » le rattrape
        // (revue doc 19, R-115 ; coût d'un clic, R-808).
        let deferred = (self.mode == Mode::Sketch)
            .then(|| self.sketch.current_sketch())
            .flatten()
            .and_then(|n| cx.host.doc().by_name(n))
            .map(|o| o.id);
        cx.host.defer_dependants(deferred);
        // Suppression demandée par le mode esquisse (entités d'une esquisse utilisée).
        if let Some(target) = self.sketch.take_remove_request() {
            self.open_remove(cx, target);
        }
        // Boîte d'impact de la suppression (E-50), avant les vues : elle prend Entrée et
        // Échap.
        if let Some(d) = self.remove.as_mut() {
            d.poll(cx.host);
        }
        if let Some(d) = self.remove.as_mut()
            && let Some(choice) = d.show(ui.ctx())
        {
            let d = self.remove.take().expect("open");
            match d.apply(cx.host, choice) {
                Err(e) => cx
                    .toasts
                    .push(ToastKind::Error, Msg::RemoveFailed.fmt(&[&e])),
                Ok(None) => d.cancel(cx.host),
                Ok(Some(report)) => {
                    self.picks.clear();
                    *cx.selection = Selection::default();
                    cx.toasts
                        .push(ToastKind::Success, d.summary(choice, &report));
                }
            }
        }
        // Nouvelle révision (annulation, validation, réparation…) : la sélection est
        // revalidée (R-201).
        if cx.host.revision() != self.revision {
            self.revalidate_selection(cx);
        }
        self.revision = cx.host.revision();
        self.editing = cx.dialog.as_ref().and_then(|d| d.editing).map(String::from);
        // Extrusion / révolution ouverte dans une vue alignée sur un axe (normale au
        // profil) : profondeur et sens invisibles, la vue passe en isométrique (R-501).
        let op = cx.dialog.as_ref().map(|d| d.op.to_string());
        if op != self.dialog_seen
            && matches!(op.as_deref(), Some("design.extrude" | "design.revolve"))
            && self
                .view
                .camera
                .current_view()
                .is_some_and(|v| v != StandardView::Iso)
        {
            self.view.set_view(StandardView::Iso);
        }
        // Révision tant que le dialogue est ouvert : le recadrage attend une révision
        // plus récente (validation), qu'elle arrive avant ou après la fermeture.
        // Aussi l'import et l'insertion d'une pièce (revue doc 19, lot H1, ENV3-10 : la
        // 2ᵉ occurrence, posée à côté, sortait du cadre).
        if matches!(
            op.as_deref(),
            Some(
                "design.extrude" | "design.revolve" | "design.import" | "design.occurrence.insert"
            )
        ) {
            self.refit_after = Some(cx.host.revision());
        } else if op.is_some() {
            self.refit_after = None;
        }
        self.dialog_seen = op;
        self.assembly = part_views(cx.host.views()).and_then(|v| v.assembly.clone());
        self.is_assembly = self.assembly.is_some()
            || self
                .assembly_doc
                .as_ref()
                .is_some_and(|id| *id == cx.host.doc().meta.id.to_string());
        self.problems = match &self.assembly {
            Some(a) => crate::model::assembly_problems(cx.host.doc(), a),
            None => Vec::new(),
        };
        self.refresh_bodies(cx.host);
        self.refresh_hidden(cx.host);
        self.refit_if_bodies_leave_the_view(cx.host);
        // Choosing a sketching tool enters the 2D sketch editor — of the targeted sketch,
        // else of a new one (support choice, R-013).
        if self.support_choice.is_none() {
            self.pending_tool = None;
        }
        if self.mode == Mode::Model && cx.active_tool.is_some() {
            let tool = cx.active_tool.take();
            self.enter_sketch(cx, tool);
        }
        self.selection = cx.selection.clone();
        // Dialogue `design.*` ouvert pendant l'esquisse : il attend des clics en 3D (R-120).
        if self.mode == Mode::Sketch
            && cx
                .dialog
                .as_ref()
                .is_some_and(|d| d.op.starts_with("design."))
        {
            self.finish_sketch(cx.active_tool);
        }
        if self.mode == Mode::Sketch && !self.was_sketch {
            self.sketch.on_enter();
        }
        self.was_sketch = self.mode == Mode::Sketch;
        match self.mode {
            Mode::Sketch => {
                // La pièce en arrière-plan de l'esquisse (revue doc 19, lot H3, R-1605).
                let part = self
                    .bodies()
                    .iter()
                    .filter(|b| !self.hidden.2.contains(&b.name))
                    .map(|b| b.mesh.clone())
                    .collect();
                let revision = self.bodies.as_ref().map_or(0, |b| b.0);
                self.sketch.set_part(revision, part);
                // « Terminer l'esquisse » (E-13) : bouton de la barre contextuelle
                // (Ctrl+Entrée) seulement ; Entrée / Échap n'en sortent plus (R-1502).
                self.sketch.show(ui, cx);
            }
            Mode::Model => self.model_view(ui, cx),
        }
        // Table des paramètres en grand (doc 17 E-22).
        let list = part_views(cx.host.views()).and_then(|v| v.parameters.clone());
        let edits = self
            .params
            .show_window(ui.ctx(), cx.host.doc(), list.as_deref());
        push_param_edits(cx, edits);
    }

    fn presenter(&self) -> &dyn ObjectPresenter {
        &PonceletPresenter
    }

    // Aide des raccourcis (R-503) : touches de la vue 3D depuis la table du viewport,
    // navigation selon la préférence.
    fn view_shortcuts(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = VIEW_KEYS
            .iter()
            .map(|(k, ctrl, a)| {
                let label = match a {
                    ViewKey::View(v) => Self::view_label(*v).to_string(),
                    ViewKey::ToggleProjection => Msg::ProjectionToggle.text().to_string(),
                };
                let name = gustave_widgets::i18n::key_name(*k);
                let keys = if *ctrl {
                    format!("Ctrl+{name}")
                } else {
                    name.to_string()
                };
                (label, keys)
            })
            .collect();
        let (orbit, pan) = match self.view.navigation {
            Navigation::Middle => (Msg::MouseMiddleDrag, Msg::MouseShiftMiddleDrag),
            Navigation::Right => (Msg::MouseRightDrag, Msg::MouseShiftRightDrag),
            Navigation::Left => (Msg::MouseLeftDrag, Msg::MouseShiftLeftDrag),
        };
        out.push((Msg::NavOrbit.text().into(), orbit.text().into()));
        out.push((Msg::NavPan.text().into(), pan.text().into()));
        out.push((Msg::NavZoom.text().into(), Msg::MouseWheel.text().into()));
        out
    }

    // Lot J, J1 (R-1912) : M fait défiler les modes de tracé de l'outil d'esquisse.
    fn extra_shortcuts(&self) -> Vec<(String, String, String)> {
        let mut lines = vec![(
            Msg::ModeSketch.text().to_string(),
            Msg::SkModeShortcut.text().to_string(),
            "M".to_string(),
        )];
        lines.extend(crate::diagnostics::Diagnostics::shortcut_lines());
        lines
    }

    fn menu_entries(&self) -> Vec<gustave_shell::MenuEntry> {
        crate::diagnostics::Diagnostics::menu_entries()
    }

    fn executed(
        &mut self,
        op: &str,
        result: &Result<gustave_api::ExecResult, gustave_api::OpError>,
    ) {
        self.diagnostics.executed(op, result);
    }

    // Lot M2 du doc 19 : plusieurs documents en onglets. Un onglet neuf a son plan de
    // travail et son hôte (travailleur, historique) ; le bloc-notes et la boîte noire
    // suivent l'onglet affiché.
    fn new_tab(&self) -> Option<(Self, gustave_shell::DocumentHost)> {
        let host = crate::demo::new_host(gustave_document::Document::new(""));
        let host = if self.spawn_windows {
            host.with_default_names(crate::default_names::default_name_prefix)
        } else {
            host
        };
        Some((
            PonceletWorkbench::default().spawning_windows(self.spawn_windows),
            host,
        ))
    }

    fn transfer_session(&mut self, to: &mut Self) {
        std::mem::swap(&mut self.diagnostics, &mut to.diagnostics);
    }

    fn context_label(&self, context: &str) -> Option<String> {
        Some(
            match context {
                "part" => Msg::ModePart,
                "sketch" => Msg::ModeSketch,
                "assembly" => Msg::ModeAssembly,
                _ => return None,
            }
            .text()
            .to_string(),
        )
    }

    fn action_hint(&self, id: &str) -> Option<String> {
        // « Vérifier » contrôle l'assemblage en mode assemblage (reste de R-1129).
        let assembly = self.toolbar_context() == Some("assembly");
        // Importer, en assemblage : insère le fichier comme composant (lot H1, R-1506).
        if id == "design.import" && assembly {
            return Some(Msg::TipImportAssembly.text().to_string());
        }
        (id == "design.check" && assembly).then(|| Msg::TipCheckAssembly.text().to_string())
    }

    fn toolbar_context(&self) -> Option<&'static str> {
        Some(match self.mode {
            Mode::Sketch => "sketch",
            Mode::Model if self.is_assembly => "assembly",
            Mode::Model => "part",
        })
    }

    fn mode_label(&self) -> Option<Msg> {
        Some(match self.toolbar_context() {
            Some("sketch") => Msg::ModeSketch,
            Some("assembly") => Msg::ModeAssembly,
            _ => Msg::ModePart,
        })
    }

    fn edit_dialog(&self, object: &str, doc: &Document) -> Option<EditDialog> {
        crate::edit::edit_dialog(doc, object)
    }

    fn new_documents(&self) -> Vec<NewDocument> {
        vec![
            NewDocument {
                label: Msg::NewPart,
                icon: Icon::New,
                command: Some(NEW_PART),
                mode: Some(Msg::ModePart),
            },
            NewDocument {
                label: Msg::NewAssembly,
                icon: Icon::Component,
                command: Some(NEW_ASSEMBLY),
                mode: Some(Msg::ModeAssembly),
            },
        ]
    }

    fn file_operations(&self) -> Vec<FileOperation> {
        vec![
            FileOperation {
                label: Msg::MenuImport,
                icon: Icon::Import,
                op: "design.import",
            },
            FileOperation {
                label: Msg::MenuExport,
                icon: Icon::Export,
                op: "design.export",
            },
        ]
    }

    fn save_workspace(&self, workspace: &mut std::collections::BTreeMap<String, String>) {
        let projection = match self.view.camera.projection {
            Projection::Orthographic => "orthographic",
            Projection::Perspective => "perspective",
        };
        workspace.insert(PROJECTION_KEY.into(), projection.into());
        // Dernier mode de construction de chaque outil d'esquisse (lot I1, R-1701).
        self.sketch.save_modes(workspace);
        crate::dialogs::lot_i4::save_preference(workspace);
        self.diagnostics.save_workspace(workspace);
    }

    fn load_workspace(&mut self, workspace: &std::collections::BTreeMap<String, String>) {
        match workspace.get(PROJECTION_KEY).map(String::as_str) {
            Some("orthographic") => self.view.camera.projection = Projection::Orthographic,
            Some("perspective") => self.view.camera.projection = Projection::Perspective,
            _ => {}
        }
        self.sketch.load_modes(workspace);
        crate::dialogs::lot_i4::load_preference(workspace);
        self.diagnostics.load_workspace(workspace);
    }

    fn preferences_ui(&mut self, ui: &mut egui::Ui) -> bool {
        let threads = crate::dialogs::lot_i4::preferences_ui(ui);
        let diagnostics = self.diagnostics.preferences_ui(ui);
        threads || diagnostics
    }

    fn result_presenter(&self) -> Option<gustave_shell::ResultPresenter> {
        Some(crate::result_text::result_text)
    }

    fn missing_check(&self) -> Option<gustave_shell::MissingCheck> {
        // Lot J2 du doc 19 (ENV4-3) : formulaire incomplet dit sans rouge.
        Some(crate::dialogs::lot_j2::missing)
    }

    fn result_toasts(
        &self,
        result: &gustave_api::ExecResult,
    ) -> Option<Vec<gustave_shell::ResultToast>> {
        if result.op == "design.export" {
            return Some(crate::export_dialog::export_toasts(&result.result));
        }
        // Doc 24, F-12 : le résultat rédigé des opérations de bijouterie qui modifient la
        // pièce (ce qui ne suit pas une mise à taille, l'écart réel d'un rang…).
        if let Some(t) = crate::result_text::write_toasts(&result.op, &result.result) {
            return Some(t);
        }
        // Lot L1 : élément enregistré (et où), mis à jour.
        let project = crate::dialogs::lot_l1::project_dir(self.doc_path.as_deref());
        if let Some(t) =
            crate::dialogs::lot_l1::toasts(&result.op, &result.result, project.as_deref())
        {
            return Some(t);
        }
        // Opération « Automatique » (lot K1) : ce qu'elle a fait, fusion ou nouveau corps.
        crate::present::auto_toasts(&result.result)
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
        // Onglets : arbre de construction / table des paramètres.
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            if controls::choice(ui, !self.params_tab, Msg::TabTree.text()).clicked() {
                self.params_tab = false;
            }
            if controls::choice(ui, self.params_tab, Msg::TabParameters.text()).clicked() {
                self.params_tab = true;
            }
        });
        if self.params_tab {
            let list = part_views(cx.host.views()).and_then(|v| v.parameters.clone());
            let edits = self.params.show(ui, cx.host.doc(), list.as_deref());
            push_param_edits(cx, edits);
            return true;
        }
        let mut rows = feature_rows(doc);
        if let Some(a) = part_views(cx.host.views()).and_then(|v| v.assembly.as_ref()) {
            assembly_rows(&mut rows, a);
        }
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
        self.refresh_hidden(cx.host);
        // Suppr passe par la barre contextuelle (commande `ui.delete`, boîte d'impact) ;
        // en esquisse, par l'éditeur d'esquisse.
        self.tree.ignore_delete = true;
        let deps = std::cell::OnceCell::new();
        let doc = cx.host.doc();
        // L'arbre compte les lignes de son groupe des fonctions : les objets d'assemblage
        // (groupes « Composants » et « Liaisons », R-706) en sont exclus (R-211).
        let feat_rows: Vec<FeatureRow> = rows
            .iter()
            .filter(|r| !poncelet_core::assembly::is_assembly_kind(&r.kind))
            .cloned()
            .collect();
        let blocked = |from: usize, gap: usize| {
            let map = deps.get_or_init(|| doc.dependency_map());
            let uses = feat_rows.get(from).and_then(|r| map.get(&r.id));
            move_blocked(
                doc,
                uses.map_or(&[][..], Vec::as_slice),
                &feat_rows,
                from,
                gap,
            )
        };
        self.tree.assembly = self.is_assembly;
        let ev = self.tree.show(
            ui,
            cx.theme,
            &params,
            &rows,
            bar,
            selected,
            &self.hidden.1,
            &blocked,
        );
        if let Some(why) = &ev.blocked {
            cx.toasts.push(ToastKind::Warning, why.clone());
        }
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
        if ev.repair.is_some() {
            self.arm_repair = true;
            self.repair = None;
        }
        if let Some(id) = ev.double_clicked {
            select(cx, id);
            self.picks.clear();
            match cx.host.doc().get(id) {
                Some(o) if o.kind == "sketch.sketch" => self.mode = Mode::Sketch,
                // Composant ou occurrence (R-701) : ouvrir la pièce.
                Some(o)
                    if o.kind == poncelet_core::assembly::OCCURRENCE_KIND
                        || o.kind == poncelet_core::assembly::COMPONENT_KIND =>
                {
                    self.open_part(cx, id);
                }
                // Double-clic sur une fonction : son dialogue, pré-rempli, avec aperçu (E-43).
                Some(o) if crate::edit::editable(&o.kind) => {
                    cx.requests.push(ShellRequest::Edit(o.name.clone()));
                }
                _ => {}
            }
        }
        if let Some(k) = ev.bar_to {
            self.move_bar(cx, k);
        }
        let name_of = |cx: &ViewportContext<'_>, id: ObjectId| {
            cx.host
                .doc()
                .get(id)
                .map(|o| o.name.clone())
                .unwrap_or_default()
        };
        if let Some((id, to)) = ev.moved {
            let object = name_of(cx, id);
            let params = match to {
                MoveTo::Before(b) => json!({"object": object, "before": name_of(cx, b)}),
                MoveTo::After(a) => json!({"object": object, "after": name_of(cx, a)}),
            };
            cx.requests.push(ShellRequest::Execute {
                op: "core.object.move".into(),
                params,
            });
        }
        if let Some((id, action)) = ev.action {
            let name = name_of(cx, id);
            match action {
                TreeAction::Rename(to) => cx.requests.push(ShellRequest::Execute {
                    op: "core.object.rename".into(),
                    params: json!({"object": name, "name": to}),
                }),
                TreeAction::Delete => {
                    select(cx, id);
                    self.picks.clear();
                    self.open_remove(cx, RemoveTarget::objects(vec![name]));
                }
                TreeAction::Suppress(on) => cx.requests.push(ShellRequest::Execute {
                    op: "core.object.suppress".into(),
                    params: json!({"object": name, "suppressed": on}),
                }),
                TreeAction::ToggleHidden => {
                    let hide = !self.hidden.1.contains(&id);
                    cx.requests.push(ShellRequest::Execute {
                        op: "design.visibility.set".into(),
                        params: visibility_params(&name, hide),
                    });
                }
                TreeAction::EditSketch => {
                    select(cx, id);
                    self.mode = Mode::Sketch;
                }
                TreeAction::Edit => {
                    select(cx, id);
                    self.picks.clear();
                    cx.requests.push(ShellRequest::Edit(name));
                }
                TreeAction::ChangeSupport => {
                    select(cx, id);
                    self.change_support(&name);
                }
                TreeAction::RollHere => {
                    if let Some(i) = rows.iter().position(|r| r.id == id) {
                        self.move_bar(cx, i + 1);
                    }
                }
                TreeAction::OpenPart => self.open_part(cx, id),
                // Lot BJ : sertir la pierre ; exporter le métal du bijou pour la fonte.
                TreeAction::SetGem => {
                    select(cx, id);
                    cx.requests.push(ShellRequest::Invoke {
                        op: "design.setting".into(),
                        params: json!({"gem": name}),
                        preview: true,
                    });
                }
                TreeAction::CompareGem => {
                    select(cx, id);
                    crate::dialogs::lot_bj_match::OPEN_ADVANCED
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                    cx.requests.push(ShellRequest::Edit(name));
                }
                TreeAction::PrintGem | TreeAction::Print3dGem => {
                    select(cx, id);
                    let (op, file) = if action == TreeAction::PrintGem {
                        ("design.gem.print", format!("{name}-1-1.pdf"))
                    } else {
                        ("design.gem.print3d", format!("{name}-gauge.stl"))
                    };
                    let path = self.export_dir().join(file);
                    cx.requests.push(ShellRequest::Invoke {
                        op: op.into(),
                        params: json!({"gem": name, "path": path.display().to_string()}),
                        preview: true,
                    });
                }
                TreeAction::ExportCasting => {
                    select(cx, id);
                    let body = poncelet_core::find_body(cx.host.doc(), &name)
                        .map(|b| b.name)
                        .unwrap_or(name);
                    let stem =
                        crate::export_dialog::export_stem(cx.host.doc(), self.doc_path.as_deref());
                    let path = self.export_dir().join(format!("{stem}-{body}.stl"));
                    cx.requests.push(ShellRequest::Invoke {
                        op: "design.export".into(),
                        params: json!({"body": body, "format": "stl",
                                       "path": path.display().to_string(),
                                       "setting_state": "open", "exclude_stones": true, "for_casting": true}),
                        preview: false,
                    });
                }
                TreeAction::SaveElement => {
                    select(cx, id);
                    let body = poncelet_core::find_body(cx.host.doc(), &name)
                        .map(|b| b.name)
                        .unwrap_or(name);
                    cx.requests.push(ShellRequest::Invoke {
                        op: "design.element.save".into(),
                        params: json!({"body": body}),
                        preview: false,
                    });
                }
                TreeAction::MoveOccurrence => {
                    select(cx, id);
                    cx.requests.push(ShellRequest::Invoke {
                        op: "design.occurrence.move".into(),
                        params: json!({"occurrence": name}),
                        preview: true,
                    });
                }
            }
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
        // Sélection multiple en esquisse (R-209) : combien d'entités, de quels types.
        if self.mode == Mode::Sketch
            && let Some((sketch, entities, dims)) = self.sketch.selection()
            && entities.len() + dims.len() > 1
        {
            multi_selection_section(ui, doc, &sketch, &entities, dims.len());
        }
        // « Modifier… » (R-210) : le dialogue de la fonction, prérempli, avec aperçu.
        if crate::edit::editable(&o.kind) {
            ui.add_space(8.0);
            if Button::new(Msg::TreeEdit.text())
                .height(26.0)
                .tooltip(Msg::EditFeatureHint.text())
                .show(ui)
                .clicked()
            {
                requests.push(ShellRequest::Edit(o.name.clone()));
            }
        }
        // Lot L1 : élément inséré, sa version et « Mettre à jour depuis la bibliothèque ».
        crate::dialogs::lot_l1::element_properties(ui, doc, o, requests);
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
            if Button::new(Msg::ChangeSupport.text())
                .icon(Icon::Plane)
                .ghost()
                .height(26.0)
                .tooltip(Msg::ChangeSupportHint.text())
                .show(ui)
                .clicked()
            {
                self.change_support(&o.name);
            }
            let list = self.suggestions.get(doc, o, self.revision).to_vec();
            crate::properties::sketch_section(ui, doc, o, &list, requests);
            // Contraintes en trop et contraintes de l'entité sélectionnée (revue doc 19,
            // R-104, R-105).
            crate::constraint_list::faulty_section(ui, doc, o, requests);
            // Symbole de contrainte sélectionné dans le canevas (vague de contrôle,
            // R-1120) : sa section, retirable.
            if self.mode == Mode::Sketch
                && let Some((sketch, entities, dims)) = self.sketch.selection()
                && sketch == o.name
                && entities.is_empty()
                && let [c] = dims[..]
                && gustave_sketch_tools::sketch_of(doc, &o.name)
                    .and_then(|s| {
                        s.constraint(gustave_sketch::ConstraintId(c))
                            .map(|c| c.value().is_none())
                    })
                    .unwrap_or(false)
            {
                crate::constraint_list::constraint_section(ui, doc, o, c, requests);
            }
            if let Some(entity) = selection.entity {
                crate::constraint_list::entity_section(ui, doc, o, entity, requests);
            }
        }
        // Matériau et propriétés physiques du corps de la fonction sélectionnée.
        if let Some(body) = crate::model::body_of_feature(doc, o.id) {
            let view = self
                .bodies()
                .iter()
                .find(|b| b.name == body && b.unit_mass.is_some());
            crate::properties::material_section(ui, doc, &body, view, requests);
        }
        // Case « masqué » : propriété `hidden` du document (corps entier pour une
        // fonction de corps).
        if crate::tree::hideable(&o.kind) {
            ui.add_space(6.0);
            let mut hidden = self.hidden.1.contains(&o.id);
            if controls::checkbox(ui, &mut hidden, Msg::FieldHidden.text()).changed() {
                requests.push(ShellRequest::Execute {
                    op: "design.visibility.set".into(),
                    params: visibility_params(&o.name, hidden),
                });
            }
        }
        thread_properties(ui, doc, o);
        assembly_properties(ui, doc, o, requests);
        let Some((_, id, list)) = self.repair.clone() else {
            return;
        };
        if id != o.id {
            return;
        }
        // Filetage dont la taille ne convient plus : désignations candidates.
        let designations: Vec<String> = list["features"][0]["designations"]
            .as_array()
            .map(|l| {
                l.iter()
                    .filter_map(|d| d.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        if !designations.is_empty() {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                Icon::Repair.show(ui, 16.0, ui.visuals().warn_fg_color);
                controls::section_header(ui, Msg::RepairTitle.text());
            });
            controls::muted(ui, Msg::ThreadRepairHint.text());
            for d in designations.iter().take(6) {
                if Button::new(&Msg::ThreadUse.fmt(&[d]))
                    .height(24.0)
                    .show(ui)
                    .clicked()
                {
                    requests.push(ShellRequest::Execute {
                        op: "core.property.set".into(),
                        params: json!({"object": o.name, "key": "designation", "value": d}),
                    });
                }
            }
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
            if designations.is_empty() {
                controls::muted(ui, Msg::RepairOk.text());
            }
            return;
        }
        controls::muted(ui, Msg::RepairStillLost.fmt(&[&lost.len()]));
        controls::muted(ui, Msg::RepairCandidatesHint.text());
        let feature = o.name.clone();
        for l in lost {
            let index = l["index"].as_u64().unwrap_or(0);
            let key = l["key"]
                .as_str()
                .filter(|k| !k.is_empty())
                .map(String::from);
            let stored = l["id"].as_str().unwrap_or("?");
            ui.add_space(6.0);
            // Noms lisibles, numérotés depuis 1 ; le nom persistant reste en infobulle
            // (R-405). La raison anglaise du nommage topologique n'est pas affichée en
            // français (R-402).
            controls::label(
                ui,
                Msg::RepairLost.fmt(&[
                    &(index + 1),
                    &short(&crate::model::readable_element(stored), 80),
                ]),
            )
            .on_hover_text(stored);
            if let Some(k) = &key {
                let field = crate::present::field_label(k).map_or_else(
                    || Msg::RepairKeyUnknown.text().to_string(),
                    |m| m.text().to_string(),
                );
                controls::muted(ui, Msg::RepairKey.fmt(&[&field]));
            }
            if gustave_widgets::i18n::lang() == gustave_widgets::Lang::En
                && let Some(reason) = l["reason"].as_str()
            {
                controls::muted(ui, reason);
            }
            let waiting = self
                .repair_pick
                .as_ref()
                .is_some_and(|(f, k, i)| *f == feature && *k == key && *i == index);
            if waiting {
                controls::colored(
                    ui,
                    Msg::RepairPickActive.fmt(&[&index]),
                    gustave_widgets::style::theme(ui.ctx()).palette.accent,
                );
            }
            if Button::new(Msg::RepairPickStart.text())
                .icon(Icon::Pointer)
                .selected(waiting)
                .height(24.0)
                .show(ui)
                .clicked()
            {
                if waiting {
                    self.repair_pick = None;
                    self.repair_highlight.clear();
                } else {
                    self.start_repair_pick(&feature, &l);
                }
            }
            let cands = l["candidates"].as_array().cloned().unwrap_or_default();
            for c in cands.iter().take(5) {
                let cid = c["id"].as_str().unwrap_or_default();
                let kind = match c["kind"].as_str() {
                    Some("face") => PickedKind::Face,
                    Some("vertex") => PickedKind::Point,
                    _ => PickedKind::Edge,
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
                        params: repair_params(&feature, key.as_deref(), index, kind, cid),
                    });
                    self.repair_pick = None;
                    self.repair_highlight.clear();
                }
            }
            if let Some(p) = self
                .picks
                .iter()
                .find(|p| matches!(p.kind, PickedKind::Face | PickedKind::Edge))
            {
                let label = Msg::RepairToSelection.fmt(&[&short(&p.name, 36)]);
                if Button::new(&label).height(24.0).show(ui).clicked() {
                    requests.push(ShellRequest::Execute {
                        op: "design.repair".into(),
                        params: repair_params(&feature, key.as_deref(), index, p.kind, &p.name),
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
                let mut params = json!({"feature": feature, "reference": index, "remove": true});
                if let Some(k) = &key {
                    params["key"] = json!(k);
                }
                requests.push(ShellRequest::Execute {
                    op: "design.repair".into(),
                    params,
                });
            }
        }
    }

    fn prefill(&self, op: &str, params: &mut Json, doc: &Document) -> Result<(), String> {
        let selected = gustave_shell::doc_view::selected_object(doc, &self.selection);
        match op {
            // R-1136 : la première occurrence est fixée par défaut (la valeur par défaut
            // des cases du dialogue générique est « non »).
            "design.occurrence.insert" => {
                if params.get("fixed").is_none_or(Json::is_null) {
                    params["fixed"] = json!(poncelet_core::assembly::occurrences(doc).is_empty());
                }
            }
            // Liaison : type par défaut, puis les faces d'occurrences déjà sélectionnées.
            "design.mate" => {
                if params.get("mate").is_none() {
                    params["mate"] = json!("planar");
                }
                let faces: Vec<Json> = self
                    .picks
                    .iter()
                    .filter(|p| p.kind == PickedKind::Face)
                    .filter_map(|p| {
                        occurrence_of_key(doc, &p.body)
                            .map(|occ| json!({"occurrence": occ, "face": p.name}))
                    })
                    .take(2)
                    .collect();
                for (key, side) in ["first", "second"].iter().zip(faces) {
                    if params.get(*key).is_none() {
                        params[*key] = side;
                    }
                }
            }
            // R-1147 : balayage — l'esquisse sélectionnée va au profil si elle borne une
            // région (contour fermé), à la trajectoire sinon ; l'autre champ reprend la
            // dernière esquisse libre du bon genre.
            "design.sweep" => {
                let closed = |o: &gustave_document::Object| {
                    poncelet_core::regions::sketch_arrangement(doc, o.id)
                        .is_some_and(|a| !a.regions().is_empty())
                };
                if let Some(o) = selected.filter(|o| o.kind == "sketch.sketch") {
                    let key = if closed(o) { "profile" } else { "path" };
                    if params.get(key).is_none() {
                        params[key] = json!(o.name);
                    }
                }
                for (key, other, want_closed) in
                    [("profile", "path", true), ("path", "profile", false)]
                {
                    if params.get(key).is_some() {
                        continue;
                    }
                    let taken = params.get(other).and_then(Json::as_str).unwrap_or("");
                    let found = doc
                        .objects()
                        .filter(|o| o.kind == "sketch.sketch" && !o.suppressed)
                        .filter(|o| o.name != taken)
                        .filter(|o| !crate::model::sketch_placement(doc, o.id).1)
                        .filter(|o| closed(o) == want_closed)
                        .last()
                        .map(|o| o.name.clone());
                    if let Some(n) = found {
                        params[key] = json!(n);
                    }
                }
            }
            "design.extrude" | "design.revolve" if params.get("profile").is_none() => {
                let sketch = selected
                    .filter(|o| o.kind == "sketch.sketch")
                    .map(|o| o.name.clone())
                    .or_else(|| {
                        // The last sketch that no feature uses yet.
                        doc.objects()
                            .filter(|o| o.kind == "sketch.sketch" && !o.suppressed)
                            .filter(|o| !crate::model::sketch_placement(doc, o.id).1)
                            .last()
                            .map(|o| o.name.clone())
                    });
                // Enlèvement / ajout / intersection (R-001) : la cible est le corps qui
                // porte la face d'esquisse.
                // Esquisse posée sur une face (R-318) : l'opération « Automatique » (lot
                // K1, valeur par défaut de la liste) fusionne avec ce corps — et avec tout
                // autre corps touché — sans la forcer à « Ajouter ».
                let combines = params
                    .get("operation")
                    .and_then(Json::as_str)
                    .is_some_and(|o| o != "new" && o != "auto");
                if combines
                    && params.get("target").is_none()
                    && let Some((_, body)) = sketch
                        .as_deref()
                        .and_then(|s| crate::model::sketch_face_support(doc, s))
                {
                    params["target"] = json!(body);
                }
                let supported = sketch
                    .as_deref()
                    .is_some_and(|s| crate::dialogs::sketch_has_support(doc, s));
                if let Some(s) = sketch {
                    params["profile"] = json!(s);
                }
                // Plan d'esquisse depuis la sélection 3D : plan de construction ou face —
                // seulement pour une esquisse sans support propre (R-322).
                if op == "design.extrude" && !supported {
                    if let Some(p) = self.picks.iter().find(|p| p.kind == PickedKind::Plane) {
                        params["plane"] = json!(p.name);
                    } else if let Some(f) = self.picks.iter().find(|p| p.kind == PickedKind::Face) {
                        params["face"] = json!(f.name);
                        params["body"] = json!(f.body);
                    }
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
            "design.delete" if params.get("feature").is_none() => {
                if let Some(o) = selected {
                    params["feature"] = json!(o.name);
                }
            }
            "design.thread" => {
                // Toutes les faces et tous les points sélectionnés (R-1202, R-1203).
                let faces: Vec<&Picked> = self
                    .picks
                    .iter()
                    .filter(|p| p.kind == PickedKind::Face)
                    .collect();
                if let Some(f) = faces.first() {
                    params["face"] = json!(f.name);
                    params["target"] = json!(f.body);
                    if faces.len() > 1 {
                        params["faces"] = json!(
                            faces[1..]
                                .iter()
                                .map(|p| p.name.clone())
                                .collect::<Vec<_>>()
                        );
                        if faces.iter().any(|p| p.body != f.body) {
                            params["target"] = Json::Null;
                        }
                    }
                } else if let Some(body) = selected.and_then(|o| body_of_feature(doc, o.id)) {
                    params["target"] = json!(body);
                }
                let points: Vec<Json> = self
                    .picks
                    .iter()
                    .filter_map(crate::dialogs::thread_point_of_pick)
                    .collect();
                if !points.is_empty() {
                    params["points"] = json!(points);
                } else if faces.is_empty()
                    && let Some(sk) = selected.filter(|o| o.kind == poncelet_core::SKETCH_KIND)
                {
                    // Esquisse de points sélectionnée (lot J3, ENV4-13) : ses points isolés,
                    // sur le corps qui porte l'esquisse.
                    let isolated: Vec<Json> =
                        poncelet_core::sketch_place::sketch_points(doc, sk.id)
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|p| {
                                !p.construction
                                    && p.roles == [poncelet_core::sketch_place::PointRole::Isolated]
                            })
                            .map(|p| json!(p.name))
                            .collect();
                    if !isolated.is_empty() {
                        params["points"] = json!(isolated);
                        if let Some((_, body)) = crate::model::sketch_face_support(doc, &sk.name) {
                            params["target"] = json!(body);
                        }
                    }
                }
            }
            "design.shell" | "design.hole" | "design.pattern" | "design.mirror"
            | "design.plane" | "design.axis" => {
                let face = self.picks.iter().find(|p| p.kind == PickedKind::Face);
                let body = face
                    .map(|p| p.body.clone())
                    .or_else(|| selected.and_then(|o| body_of_feature(doc, o.id)));
                if let Some(b) = &body
                    && op != "design.plane"
                    && op != "design.axis"
                {
                    params["target"] = json!(b);
                }
                let faces: Vec<&str> = self
                    .picks
                    .iter()
                    .filter(|p| p.kind == PickedKind::Face)
                    .map(|p| p.name.as_str())
                    .collect();
                let plane = self.picks.iter().find(|p| p.kind == PickedKind::Plane);
                let axis = self.picks.iter().find(|p| p.kind == PickedKind::Axis);
                match op {
                    "design.shell" => params["faces"] = json!(faces),
                    "design.hole" => {
                        if let Some(f) = face {
                            params["face"] = json!(f.name);
                        }
                    }
                    "design.mirror" => {
                        seed_from_selection(params, selected);
                        if let Some(p) = plane {
                            params["plane"] = json!(p.name);
                        } else if let Some(f) = face {
                            params["face"] = json!(f.name);
                        }
                    }
                    "design.pattern" => {
                        seed_from_selection(params, selected);
                        if let Some(a) = axis {
                            params["direction"] = json!(a.name);
                        }
                        if params.get("count").is_none() {
                            params["count"] = json!(3);
                        }
                    }
                    "design.plane" => {
                        if let Some(p) = plane {
                            params["base"] = json!(p.name);
                        } else if let Some(f) = face {
                            params["face"] = json!(f.name);
                            params["body"] = json!(f.body);
                        }
                    }
                    "design.axis" => {
                        if let Some(e) = self.picks.iter().find(|p| p.kind == PickedKind::Edge) {
                            params["method"] = json!("edge");
                            params["edge"] = json!(e.name);
                            params["body"] = json!(e.body);
                        }
                    }
                    _ => {}
                }
            }
            // Lot L1 : poser l'élément sur la face déjà choisie ; enregistrer le corps
            // sélectionné.
            "design.element" => {
                if params.get("face").is_none()
                    && params.get("plane").is_none()
                    && let Some(f) = self.picks.iter().find(|p| p.kind == PickedKind::Face)
                {
                    params["face"] = json!(f.name);
                    params["body"] = json!(f.body);
                }
            }
            "design.element.save" => {
                if params.get("body").is_none()
                    && let Some(b) = self
                        .picks
                        .iter()
                        .find(|p| !p.body.is_empty())
                        .and_then(|p| poncelet_core::find_body(doc, &p.body).ok())
                        .or_else(|| {
                            selected.and_then(|o| poncelet_core::find_body(doc, &o.name).ok())
                        })
                {
                    params["body"] = json!(b.name);
                }
            }
            // Lot BJ : le serti s'ouvre sur la pierre sélectionnée.
            "design.setting" => {
                if params.get("gem").is_none()
                    && let Some(o) = selected.filter(|o| o.kind == poncelet_core::jewelry::GEM_KIND)
                {
                    params["gem"] = json!(o.name);
                }
            }
            "design.export" => {
                // Nom et dossier du document, chemin absolu (R-604).
                if params.get("path").is_none() {
                    let stem = crate::export_dialog::export_stem(doc, self.doc_path.as_deref());
                    let path = self.export_dir().join(format!("{stem}.step"));
                    params["path"] = json!(path.display().to_string());
                }
                if params.get("body").is_none()
                    && let Some(p) = self.picks.iter().find(|p| !p.body.is_empty())
                {
                    params["body"] = json!(p.body);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn dialog_form(
        &mut self,
        ui: &mut egui::Ui,
        op: &str,
        params: &mut Json,
        doc: &Document,
    ) -> Option<bool> {
        if !crate::dialogs::DEDICATED.contains(&op) {
            return None;
        }
        // Champ actif par défaut à l'ouverture d'un dialogue.
        if self.active_field.as_ref().is_none_or(|(o, _)| o != op) {
            self.active_field = Some((
                op.to_string(),
                crate::dialogs::default_active(op, params).map(String::from),
            ));
        }
        let datums = datum_views(doc);
        let (thread_face, thread_faces) = if op == "design.thread" {
            (
                self.measure_thread_face(params, doc),
                self.measure_thread_faces(params, doc),
            )
        } else {
            (None, Vec::new())
        };
        let mut active = self.active_field.as_ref().and_then(|a| a.1.clone());
        let mut pair = std::mem::take(&mut self.pair);
        let mut pending = std::mem::take(&mut self.pending);
        let project = crate::dialogs::lot_l1::project_dir(self.doc_path.as_deref());
        let mut cx = FormCx {
            doc,
            datums: &datums,
            picks: &self.picks,
            active: &mut active,
            thread_face,
            thread_faces,
            pair: &mut pair,
            requests: &mut pending,
            dir: self.doc_dir.as_deref(),
            editing: self.editing.as_deref(),
            assembly: self.assembly.as_deref(),
            failing_edge: self.failing_edge.as_deref(),
            through_holes: self.through_holes,
            project: project.as_deref(),
            failing_face: self
                .failing_face
                .as_ref()
                .map(|(f, e)| (f.as_str(), e.as_slice())),
        };
        let r = crate::dialogs::form(ui, op, params, &mut cx);
        self.pair = pair;
        self.pending = pending;
        self.active_field = Some((op.to_string(), active));
        self.dialog_draft = Some((op.to_string(), params.clone()));
        r
    }

    fn dialog_docked(&self, op: &str) -> bool {
        // Design features: keep the 3D view usable (picks feed the dialog, ghost visible).
        op.starts_with("design.")
    }

    fn modal_open(&self) -> bool {
        // Boîte de suppression : modale pour le shell (raccourcis, Ctrl+Z, R-305).
        self.remove.is_some()
    }

    fn status(&self) -> Option<String> {
        self.view.renderer().map(|r| r.describe())
    }

    fn command_for_operation(&self, op: &str) -> Option<&'static str> {
        // Une seule suppression interactive (R-204) : boîte d'impact de `design.remove`.
        // `design.delete` et `core.object.delete` restent aux scripts.
        if op == "design.import" && self.is_assembly {
            return Some(IMPORT_IN_ASSEMBLY);
        }
        matches!(op, "design.delete" | "core.object.delete" | "design.remove").then_some(DELETE)
    }

    fn problems(&self) -> Vec<(String, String)> {
        self.problems.clone()
    }
}

/// Feature selected in the tree as the seed of a pattern or a mirror (R-319): the
/// dialog repeats it, not the whole body.
/// Left edge of the assembly status banner in the 3D view `rect`: right of the axis
/// triad drawn in the bottom-left corner (lot J2 du doc 19, ENV4-14 : the banner hid the
/// X of the triad).
pub fn assembly_banner_left(rect: Rect) -> f32 {
    rect.left() + gustave_viewport::widget::TRIAD_CLEARANCE
}

/// Bottom of the assembly status banner in the 3D view `rect`: above the box of the
/// current task when there is one (revue doc 19, R-1151), else near the bottom edge.
pub fn assembly_banner_bottom(rect: Rect, task_box: Option<Rect>) -> f32 {
    task_box.map_or(rect.bottom() - 30.0, |bg| {
        bg.top().min(rect.bottom() - 30.0) - 10.0
    })
}

/// Absolute form of a document path (revue doc 19, R-1138): resolved when the file
/// exists, else joined to the current folder.
pub fn absolute_path(p: &std::path::Path) -> std::path::PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| {
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            std::env::current_dir().map_or_else(|_| p.to_path_buf(), |d| d.join(p))
        }
    })
}

fn seed_from_selection(params: &mut Json, selected: Option<&gustave_document::Object>) {
    if params
        .get("seeds")
        .is_none_or(|v| v.as_array().is_none_or(Vec::is_empty))
        && let Some(o) = selected.filter(|o| crate::dialogs::is_seed_kind(&o.kind))
    {
        params["seeds"] = json!([o.name]);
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
        assert_eq!(
            parse_script("3d:exec=design.point{\"x\": 1};params;hide=P1").expect("script"),
            [
                Cmd::Exec("design.point".into(), json!({"x": 1})),
                Cmd::Params,
                Cmd::Hide("P1".into()),
            ]
        );
        assert!(parse_script("3d:view=sideways").is_none());
        assert!(parse_script("draw:line:0,0").is_none());
        let p = repair_params("Fillet1", None, 0, PickedKind::Face, "E/start");
        assert_eq!(
            p,
            json!({"feature": "Fillet1", "reference": 0, "face": "E/start"})
        );
    }
}

/// Revue doc 19, lot 7 (R-709): an occurrence drag executes only its last successful
/// preview and keeps the reason of a failed one.
#[cfg(test)]
mod lot7_tests {
    use super::*;
    use gustave_shell::PreviewOutcome;

    fn outcome(request: u64, x: f64, ok: bool) -> PreviewOutcome {
        let params = json!({"occurrence": "Support2", "grab": [0, 0, 0], "target": [x, 0, 0]});
        let result = if ok {
            Ok((
                gustave_api::ExecResult {
                    op: DRAG_OP.into(),
                    result: json!({}),
                    changes: Vec::new(),
                    dry_run: true,
                    errors: Vec::new(),
                    created: Vec::new(),
                },
                None,
            ))
        } else {
            Err(gustave_api::OpError::failed(
                gustave_document::Fault::new(
                    "assembly.mates_over_constrained",
                    "blocked by Pivot1",
                )
                .with("mate_names", json!(["Pivot1"])),
            ))
        };
        let views: gustave_shell::Views = std::sync::Arc::new(crate::model::PartViews::default());
        PreviewOutcome {
            request,
            op: DRAG_OP.into(),
            params,
            base_revision: 1,
            result,
            views: Some(views),
        }
    }

    /// R-703: a pivot is dragged in the plane perpendicular to its axis, a plane-on-plane
    /// occurrence in its plane, anything else in the plane facing the eye.
    #[test]
    fn the_drag_plane_follows_the_degrees_of_freedom() {
        let status =
            |rot: Vec<[f64; 3]>, tr: Vec<[f64; 3]>| poncelet_core::assembly::OccurrenceStatus {
                name: "A".into(),
                component: "a".into(),
                fixed: false,
                hidden: false,
                state: "ok".into(),
                message: None,
                dof: rot.len() + tr.len(),
                rotations: rot.len(),
                translations: tr.len(),
                rotation_axes: rot,
                translation_directions: tr,
            };
        let iso = Vec3::new(1.0, -1.0, 1.0).normalized().expect("unit");
        let pivot = status(vec![[0.0, 0.0, 1.0]], Vec::new());
        assert_eq!(drag_plane_normal(&pivot, iso), Some(Vec3::Z));
        let planar = status(
            vec![[0.0, 0.0, 1.0]],
            vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        );
        assert_eq!(drag_plane_normal(&planar, iso), Some(Vec3::Z));
        // Vu par la tranche : plan face à l'œil.
        assert_eq!(drag_plane_normal(&pivot, Vec3::new(0.0, -1.0, 0.0)), None);
        let free = status(
            vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        );
        assert_eq!(drag_plane_normal(&free, iso), None);
    }

    #[test]
    fn a_drag_releases_its_last_successful_preview_only() {
        let mut d = OccurrenceDrag::new("Support2".into(), Vec3::ZERO, Vec3::Z);
        // Aperçu d'un glisser précédent : ignoré.
        d.first_request = Some(10);
        d.absorb(&outcome(9, 1.0, true));
        assert!(d.release_params().is_none());
        d.absorb(&outcome(10, 2.0, true));
        assert_eq!(d.release_params().expect("ok")["target"][0], 2.0);
        // La requête suivante échoue : la raison est gardée, la position réussie aussi.
        d.absorb(&outcome(11, 3.0, false));
        assert!(
            d.error.as_deref().is_some_and(|e| e.contains("Pivot1")),
            "{:?}",
            d.error
        );
        assert_eq!(d.release_params().expect("ok")["target"][0], 2.0);
        // Une requête réussie efface l'erreur.
        d.absorb(&outcome(12, 4.0, true));
        assert!(d.error.is_none());
        assert_eq!(d.release_params().expect("ok")["target"][0], 4.0);
    }
}
