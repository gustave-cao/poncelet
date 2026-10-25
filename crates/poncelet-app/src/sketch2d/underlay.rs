//! Revue doc 19, lot H3, R-1605 : la pièce en arrière-plan de l'esquisse.
//!
//! Esquisser sur un plan de construction (au-dessus d'une pièce, par exemple) se faisait
//! « à l'aveugle » : la vue 2D ne montrait que l'esquisse. Les arêtes des corps visibles
//! sont maintenant projetées sur le plan de l'esquisse et dessinées comme une esquisse
//! inactive (grisées, non pointables) ; leurs extrémités, et le centre des arêtes
//! fermées (trous, bossages), accrochent le curseur des outils de tracé, sans contrainte
//! (`SnapKind::Guide`) : le tracé reste libre de la pièce, qui peut changer.
//!
//! Conception (français) : la scène d'arrière-plan est ajoutée **à la fin** de la liste
//! des scènes, après `refs_tools::decorate` : les indices des scènes (sélection, pointage)
//! ne bougent pas. Elle est recalculée seulement quand les corps (révision) ou l'esquisse
//! éditée changent.

use super::*;
use gustave_canvas2d::scene::Prim;
use gustave_canvas2d::transform::Bounds;
use gustave_viewport::ViewMesh;
use poncelet_core::Frame;
use std::sync::Arc;

/// Name of the background scene (never a sketch name: those are not empty).
pub(super) const UNDERLAY_NAME: &str = "";

/// Shorter projected segments are dropped (edges seen end-on).
const MIN_SEGMENT: f64 = 1e-6;

/// Bodies drawn behind the sketch, and the scene built from them.
#[derive(Default)]
pub(super) struct Underlay {
    /// Bodies revision and their display meshes (visible bodies only).
    source: (u64, Vec<Arc<ViewMesh>>),
    /// Built scene and snap points, for (bodies revision, edited sketch, frame origin).
    pub(super) built: Option<((u64, String), SketchScene, Vec<Point2>)>,
}

/// Coordinates of `p` in the sketch frame.
fn project(frame: &Frame, p: [f32; 3]) -> Point2 {
    let d = gustave_math::Point3::new(p[0] as f64, p[1] as f64, p[2] as f64) - frame.origin;
    Point2::new(d.dot(frame.x), d.dot(frame.y))
}

/// The background scene of `meshes` seen in `frame`, and its snap points (end points of
/// the open edges, centre of the closed ones), without duplicates.
pub(super) fn build(meshes: &[Arc<ViewMesh>], frame: &Frame) -> (SketchScene, Vec<Point2>) {
    let mut prims = Vec::new();
    let mut bounds = Bounds::EMPTY;
    let mut points: Vec<Point2> = Vec::new();
    let offer = |p: Point2, points: &mut Vec<Point2>| {
        if !points.iter().any(|q| q.distance(p) <= MIN_SEGMENT) {
            points.push(p);
        }
    };
    for mesh in meshes {
        for e in &mesh.edges {
            let pts: Vec<Point2> = e.points.iter().map(|p| project(frame, *p)).collect();
            for w in pts.windows(2) {
                if w[0].distance(w[1]) <= MIN_SEGMENT {
                    continue;
                }
                bounds.add(w[0]);
                bounds.add(w[1]);
                prims.push(Prim {
                    entity: prims.len() as u32,
                    geom: Geom::Line(w[0], w[1]),
                    construction: false,
                });
            }
            let (Some(first), Some(last)) = (pts.first(), pts.last()) else {
                continue;
            };
            let closed = e.points.len() > 2 && e.points.first() == e.points.last();
            if closed {
                // Le dernier point répète le premier.
                let n = (pts.len() - 1) as f64;
                let (sx, sy) = pts[..pts.len() - 1]
                    .iter()
                    .fold((0.0, 0.0), |(x, y), p| (x + p.x, y + p.y));
                offer(Point2::new(sx / n, sy / n), &mut points);
            } else {
                offer(*first, &mut points);
                offer(*last, &mut points);
            }
        }
    }
    let scene = SketchScene {
        object_id: String::new(),
        name: UNDERLAY_NAME.to_string(),
        prims,
        dims: Vec::new(),
        status: ConstraintStatus::Fully,
        freedom: Default::default(),
        bounds,
        references: Default::default(),
        axes: Vec::new(),
        inactive: true,
        glyphs: Vec::new(),
        faulty: Vec::new(),
    };
    (scene, points)
}

impl SketchEditor {
    /// Bodies to draw behind the sketch (R-1605): their revision and display meshes.
    /// Hidden bodies are left out by the caller.
    pub fn set_part(&mut self, revision: u64, meshes: Vec<Arc<ViewMesh>>) {
        if self.underlay.source.0 != revision || self.underlay.source.1.len() != meshes.len() {
            self.underlay.source = (revision, meshes);
            self.underlay.built = None;
        }
    }

    /// Appends the background scene of the edited sketch `active` to `scenes` (last, so
    /// that the indices of the sketches do not move) and gives its points to the snapping
    /// of the drawing tools.
    pub(super) fn append_underlay(
        &mut self,
        doc: &Document,
        scenes: &mut Vec<SketchScene>,
        active: Option<&str>,
    ) {
        let Some(active) = active else {
            if self.underlay.built.take().is_some() {
                self.sketcher.set_guides(Vec::new());
            }
            return;
        };
        let key = (self.underlay.source.0, active.to_string());
        if self
            .underlay
            .built
            .as_ref()
            .is_none_or(|(k, _, _)| *k != key)
        {
            let Some(frame) = refs_tools::frame_of(doc, active) else {
                return;
            };
            let (scene, points) = build(&self.underlay.source.1, &frame);
            self.underlay.built = Some((key, scene, points.clone()));
            self.sketcher.set_guides(points);
        }
        if let Some((_, scene, _)) = &self.underlay.built
            && !scene.prims.is_empty()
        {
            scenes.push(scene.clone());
        }
    }
}
