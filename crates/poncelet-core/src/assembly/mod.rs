//! Simple assemblies: parts inserted by reference, placed occurrences, mates, a
//! positioning solver and interference detection (Poncelet V1, see ADR-0018).
//!
//! Conception (français) : un assemblage n'est pas un nouveau type de fichier mais un
//! document Gustave ordinaire qui contient trois sortes d'objets :
//! - `design.component` — une pièce insérée par référence (chemin du fichier) avec sa
//!   copie figée (voir [`component`]) ;
//! - `design.occurrence` — une instance placée d'un composant (`placement`, `fixed`,
//!   `hidden`) ; plusieurs occurrences peuvent partager un composant ;
//! - `design.mate` — une liaison entre deux occurrences (fixe, pivot, glissière,
//!   rotule, plan sur plan, coaxiale) par références persistantes (voir [`mate`]).
//!
//! Les placements sont des propriétés : les opérations (`design.mate`,
//! `design.occurrence.move` / `drag`, `design.component.reload`,
//! `design.assembly.solve`) résolvent les liaisons ([`solver`], déterministe au bit
//! près) et écrivent les nouveaux placements dans la même étape d'annulation. Le
//! recalcul, lui, ne résout pas : chaque liaison publie son résidu (`satisfied`), et
//! [`assembly_status`] analyse l'ensemble (ddl restants, liaisons redondantes ou en
//! conflit, références à réparer, appariements de filetages refusés). Sauvegarde,
//! chargement, diff, fusion et annulation sont ceux du document.

pub mod analysis;
pub mod component;
pub mod fasten;
pub mod fastener;
pub mod interference;
pub mod mate;
pub(crate) mod ops;
pub mod pose;
pub mod solver;

pub use analysis::{
    AssemblyStatus, DocProblem, DocSolution, MateStatus, OccurrenceStatus, assembly_status,
    doc_problem, solve_document,
};
pub use component::{
    COMPONENT_KIND, ComponentBody, ComponentData, ComponentFeature, EXCHANGE_EXTENSIONS, MATE_KIND,
    MissingPart, OCCURRENCE_KIND, OccurrenceFeature, PartDatum, PartHole, PartThread, StandardPart,
    component_data, component_of, is_assembly_kind, is_exchange_file, is_fixed,
    is_standard_component, load_part_document, missing_parts, occurrence_pose, occurrences,
    snapshot_document, snapshot_part, world_bbox,
};
pub use interference::{
    CONTACT_TOLERANCE, Interference, InterferenceOptions, InterferenceReport, interferences,
};
pub use mate::{
    CHARACTERISTIC_LENGTH, MateFeature, ResolvedEntity, face_primitive, resolve_entity,
};
pub use pose::Pose;
pub use solver::{MateKind, Primitive};
