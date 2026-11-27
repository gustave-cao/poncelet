//! Poncelet — the Gustave parametric 3D modeller (core logic, no UI).
//!
//! A part lives in a Gustave document next to its parameters and sketches:
//! - `sketch.sketch` objects (from `gustave-features`) hold constrained 2D profiles;
//! - `design.extrude` and `design.revolve` objects turn a sketch into a solid, either
//!   starting a new body (`operation = new`) or producing the next version of a target
//!   body (`join`, `cut`, `intersect`) — see [`feature`] for the properties;
//! - `design.import` objects hold a non-parametric body read from a STEP file (closed
//!   mesh stored in the document, faces named `<object>/imported[i]`);
//! - `design.element` objects insert a saved element (a reusable body frozen in the
//!   document, with an optional part to remove and anchors), see [`element`];
//! - `design.fillet` and `design.chamfer` objects round or bevel edges of a target body,
//!   referenced by persistent names resolved at every recompute (see [`dressup`]); a
//!   lost reference puts the feature in the "needs repair" state;
//! - `design.shell`, `design.hole`, `design.pattern` and `design.mirror` objects hollow,
//!   drill, repeat or mirror a target body (see [`bodyops`]);
//! - `design.plane`, `design.axis` and `design.point` objects are construction geometry
//!   (see [`datum`]); sketches can be placed on a construction plane or on a planar face
//!   (see [`placement`]).
//! - `design.component`, `design.occurrence` and `design.mate` objects make a simple
//!   assembly: parts inserted by reference, placed occurrences and mates solved by a
//!   deterministic positioning solver, with interference detection (see [`assembly`]).
//!
//! Recompute converts the solved sketch geometry into kernel profiles whose segment tags
//! are the sketch entity ids, so persistent face names such as `Extrude1/side[2:5]` do
//! not change when a dimension changes. Solids are built by the polyhedral backend
//! (`kernel-mesh`) and kept in a [`ShapeCache`]; feature outputs carry volume, area,
//! mass, bounding box, face names, the evaluation time (`eval_ms`, rebuild profiler)
//! and the `shape_key` of the cached solid.
//!
//! Every user-facing function is a `design.*` operation registered by
//! [`register_design_ops`] (see [`registry`]).

pub mod assembly;
pub mod auto_op;
mod body;
pub mod bodyops;
mod cache;
pub mod codes;
pub mod datum;
// Constructeur de plans complet (lot M1, ADR-0034).
pub mod datum_plane;
mod datum_plane_ops;
pub mod dressup;
mod dressup_ops;
// Éléments enregistrés : bibliothèque de corps réutilisables (lot L1, ADR-0032).
pub mod element;
pub mod feature;
mod feature_ops;
pub mod hole_model;
pub mod hole_std;
// Bijouterie : pierres, estimations d'achat, sertis (doc 22, ADR-0040).
mod import;
pub mod jewelry;
mod material;
pub mod measure;
mod ops;
pub mod placement;
mod profile;
pub mod rebuild;
pub mod regions;
mod revolve_axis;
mod sketch_ops;
pub mod sketch_place;
pub mod sketch_refs;
// Instantanés d'état et analyse (lot K5, ADR-0030).
pub mod snapshot;
pub mod sweep;
pub mod thread_calibration;
pub mod thread_feature;
pub mod thread_multi;
mod thread_ops;
pub mod thread_stud;
pub mod threads;

pub use body::{
    Body, HIDDEN_KEY, bodies, feature_shape, find_body, is_hidden, last_body_tip, parse_topo_id,
    splice_into_chain,
};
pub use bodyops::{
    BodyOpFeature, HOLE_KIND, MIRROR_KIND, PATTERN_KIND, SHELL_KIND, is_body_op_kind,
};
pub use cache::{BuiltShape, CacheStats, ShapeCache, key_from_text, key_to_text};
pub use datum::DatumFeature;
pub use datum_plane_ops::{plane_params, point_json as plane_point_json};
pub use dressup::{
    CHAMFER_KIND, ChamferFeature, EdgeSelection, FILLET_KIND, FilletFeature, SelectKind,
    is_dressup_kind,
};
pub use dressup_ops::{FeatureRepair, RepairList, repair_list};
pub use feature::{
    EXTRUDE_KIND, ExtrudeFeature, Operation, REVOLVE_KIND, RevolveFeature, SKETCH_KIND,
    always_modifies, is_design_kind,
};
pub use import::{IMPORT_KIND, ImportFeature, mesh_from_json, mesh_to_json};
pub use material::{DEFAULT_MATERIAL, MATERIALS, Material, base_to_g_cm3, g_cm3_to_base, material};
pub use ops::cosmetic_threads;
pub use ops::register_design_ops;
pub use placement::{AXIS_KIND, Frame, PLANE_KIND, POINT_KIND, is_datum_kind, sketch_frame};
pub use profile::{
    Diagnosis, PROFILE_TOLERANCE, ProfileSummary, SNAP, SketchCurves, SketchPlane, build_profiles,
    diagnose, diagnose_curves, sketch_curves,
};
pub use rebuild::{DISABLED_REASON, Impact, Outcome, RemoveMode, RemoveReport};
pub use sketch_ops::{FrameInfo, SupportInfo};
pub use sketch_place::{
    PlacedSketchFeature, PointRole, PointRule, SketchPoint, display_frame, has_placement,
    parse_point_ref, sketch_points,
};
pub use thread_feature::{
    FaceGeom, SIZING_LOOP, THREAD_KIND, analyse_face, designation_candidates, face_tolerance,
    suggest_for_face,
};
pub use thread_ops::{
    SizeRow, SizesResult, ThreadCheckEntry, thread_checks, thread_mating, thread_of,
    thread_pairing, thread_sizes,
};

/// Re-export of the kernel interface used in the public API.
pub use kernel_api;

/// Operation registry: Gustave core + built-in features (sketches) + `design.*`.
pub fn registry() -> gustave_api::Registry {
    let mut r = gustave_features::full_registry();
    register_design_ops(&mut r);
    r
}

/// Feature registry: built-in features + Poncelet design features (using the global
/// [`ShapeCache`], which the `design.*` operations read), and the insertion hook that
/// splices a feature inserted above the rollback bar into its body chain
/// ([`splice_into_chain`]).
pub fn features() -> gustave_document::FeatureRegistry {
    let mut f = gustave_features::full_features();
    // Esquisses avec support propre (plan, plan de construction ou face d'un corps).
    f.register(PlacedSketchFeature::default());
    f.register(ExtrudeFeature::default());
    f.register(RevolveFeature::default());
    f.register(ImportFeature::default());
    f.register(element::ElementFeature::default());
    f.register(jewelry::GemFeature::default());
    f.register(jewelry::SettingFeature::default());
    f.register(jewelry::RingFeature::default());
    f.register(jewelry::FindingFeature::default());
    f.register(FilletFeature::default());
    f.register(ChamferFeature::default());
    for kind in [
        SHELL_KIND,
        HOLE_KIND,
        PATTERN_KIND,
        MIRROR_KIND,
        thread_feature::THREAD_KIND,
        // Revue doc 19, lot 9 : balayage et lissage.
        sweep::SWEEP_KIND,
        sweep::LOFT_KIND,
    ] {
        f.register(BodyOpFeature::global(kind));
    }
    f.register(DatumFeature::plane());
    f.register(DatumFeature::axis());
    f.register(DatumFeature::point());
    f.register(assembly::ComponentFeature);
    f.register(assembly::OccurrenceFeature);
    f.register(assembly::MateFeature);
    f.add_insert_hook("poncelet.chain", splice_into_chain);
    f
}

/// Session on a document with the Poncelet features installed.
pub fn session(doc: gustave_document::Document, origin: &str) -> gustave_api::Session {
    let mut s = gustave_api::Session::new(doc, origin);
    s.features = features();
    s
}
