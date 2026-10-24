//! Stable error codes of Poncelet (ADR-0021).
//!
//! Conception (français) : mêmes règles que `gustave_document::codes` — format
//! `domaine.cas`, jamais renommé une fois publié ; on décide sur le code et les
//! paramètres d'un [`Fault`](gustave_document::Fault), jamais sur son message anglais.
//! Les paramètres de chaque code sont listés ici et dans l'ADR-0021 ; l'interface s'en
//! sert pour formuler son propre texte (R-402).

/// A persistent reference is lost: the feature is in the "needs repair" state.
/// Params: `feature`, `key` (property holding the reference, absent for `edges`),
/// `index`, `select` (`edge`, `face`, `vertex`, `datum`, `point`, `thread`), `id`
/// (stored name), `candidates` (current names, best first), `references` (every lost
/// reference, [`crate::dressup::LostReference`]).
pub const NEEDS_REPAIR: &str = "feature.needs_repair";
/// The body feature this one builds on is disabled and starts its body. Params:
/// `base`.
pub const BASE_DISABLED: &str = "feature.base_disabled";
/// The feature removes (or adds) no material: it has no effect. Params: `feature`,
/// `body` when known.
pub const NO_EFFECT: &str = "feature.no_effect";
/// A size (radius, distance, depth, density…) is zero or negative. Params: `key`.
pub const NOT_POSITIVE: &str = "value.not_positive";

/// Disabled by `design.remove`: it uses an object that is disabled. Params: `input`.
pub const INPUT_DISABLED: &str = "feature.input_disabled";
/// Disabled by `design.remove`: an input it needs was deleted. Params: `key` (its
/// property), `input` (name of the deleted object or sketch) when known.
pub const INPUT_DELETED: &str = "feature.input_deleted";
/// Disabled by `design.remove`: the body it modifies no longer exists.
pub const BODY_GONE: &str = "feature.body_gone";

/// The profile sketch is over-constrained. Params: `profile`.
pub const PROFILE_OVER_CONSTRAINED: &str = "profile.over_constrained";
/// The profile sketch does not make a valid region. Params: `profile`, `issues`
/// (list of `{code, params, message}`, codes `profile.*` below).
pub const PROFILE_INVALID_REGION: &str = "profile.invalid_region";
/// Issue: the sketch has no profile geometry (only points or construction).
pub const PROFILE_EMPTY: &str = "profile.empty";
/// Issue: no closed loop at all.
pub const PROFILE_NO_LOOP: &str = "profile.no_loop";
/// Issue: an open end. Params: `at` (`[x, y]` mm, sketch plane), `entity`, `kind`.
pub const PROFILE_OPEN: &str = "profile.open";
/// Issue: more than two curve ends meet. Params: `at`, `entities`.
pub const PROFILE_BRANCHING: &str = "profile.branching";
/// Issue: a curve of zero length. Params: `entity`, `kind`.
pub const PROFILE_ZERO_LENGTH: &str = "profile.zero_length";
/// Issue: curves that form no closed loop. Params: `entities`.
pub const PROFILE_NOT_CLOSED: &str = "profile.not_closed";
/// Issue: two closed contours cross or overlap. Params: `loops` (two lists of entity
/// ids).
pub const PROFILE_CROSSING: &str = "profile.crossing";
/// Issue: a loop the kernel refuses (self-intersecting, degenerate…).
pub const PROFILE_INVALID_LOOP: &str = "profile.invalid_loop";
/// Issue: a sketch entity cannot be turned into a curve. Params: `entity`.
pub const PROFILE_BAD_ENTITY: &str = "profile.bad_entity";
/// The mates of an assembly cannot all be satisfied (refused). Params: `mates`
/// (descriptions of the unsatisfied mates).
pub const MATES_OVER_CONSTRAINED: &str = "assembly.mates_over_constrained";
/// The part file to insert in an assembly does not exist. Params: `path`.
pub const PART_NOT_FOUND: &str = "assembly.part_not_found";
/// The revolution axis does not lie in the sketch plane. Params: `profile`.
pub const REVOLVE_AXIS_OFF_PLANE: &str = "revolve.axis_off_plane";
