//! Poncelet — the Gustave parametric 3D modeller (core logic, no UI).
//!
//! A part lives in a Gustave document next to its parameters and sketches:
//! - `sketch.sketch` objects (from `gustave-features`) hold constrained 2D profiles;
//! - `design.extrude` and `design.revolve` objects turn a sketch into a solid, either
//!   starting a new body (`operation = new`) or producing the next version of a target
//!   body (`join`, `cut`, `intersect`) — see [`feature`] for the properties;
//! - `design.import` objects hold a non-parametric body read from a STEP file (closed
//!   mesh stored in the document, faces named `<object>/imported[i]`);
//! - `design.fillet` and `design.chamfer` objects round or bevel edges of a target body,
//!   referenced by persistent names resolved at every recompute (see [`dressup`]); a
//!   lost reference puts the feature in the "needs repair" state.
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

mod body;
mod cache;
pub mod dressup;
mod dressup_ops;
pub mod feature;
mod import;
mod material;
mod ops;
mod profile;

pub use body::{
    Body, bodies, feature_shape, find_body, last_body_tip, parse_topo_id, splice_into_chain,
};
pub use cache::{BuiltShape, CacheStats, ShapeCache, key_from_text, key_to_text};
pub use dressup::{
    CHAMFER_KIND, ChamferFeature, EdgeSelection, FILLET_KIND, FilletFeature, SelectKind,
    is_dressup_kind,
};
pub use feature::{
    EXTRUDE_KIND, ExtrudeFeature, Operation, REVOLVE_KIND, RevolveFeature, SKETCH_KIND,
    is_design_kind,
};
pub use import::{IMPORT_KIND, ImportFeature, mesh_from_json, mesh_to_json};
pub use material::{DEFAULT_MATERIAL, MATERIALS, Material, base_to_g_cm3, g_cm3_to_base, material};
pub use ops::register_design_ops;
pub use profile::{
    Diagnosis, PROFILE_TOLERANCE, ProfileSummary, SNAP, SketchCurves, SketchPlane, build_profiles,
    diagnose, diagnose_curves, sketch_curves,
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
    f.register(ExtrudeFeature::default());
    f.register(RevolveFeature::default());
    f.register(ImportFeature::default());
    f.register(FilletFeature::default());
    f.register(ChamferFeature::default());
    f.add_insert_hook("poncelet.chain", splice_into_chain);
    f
}

/// Session on a document with the Poncelet features installed.
pub fn session(doc: gustave_document::Document, origin: &str) -> gustave_api::Session {
    let mut s = gustave_api::Session::new(doc, origin);
    s.features = features();
    s
}
