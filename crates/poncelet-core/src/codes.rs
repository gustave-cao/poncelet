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
/// The shell wall is too thick for the part: the shell would fail or remove no
/// material. Params: `feature`, `body`, `thickness_mm`, and `max_mm` (largest wall that
/// works, rounded down) when it could be found (revue doc 19, lot J2, PIE4-2).
pub const SHELL_TOO_THICK: &str = "shell.too_thick";
/// A size (radius, distance, depth, density…) is zero or negative. Params: `key`.
pub const NOT_POSITIVE: &str = "value.not_positive";
/// A signed size (extrusion distance, revolution angle, pattern spacing) is zero.
/// Params: `key` (review doc 19, R-1127).
pub const ZERO_VALUE: &str = "value.zero";

/// Disabled by `design.remove`: it uses an object that is disabled. Params: `input`.
pub const INPUT_DISABLED: &str = "feature.input_disabled";
/// Disabled by `design.remove`: an input it needs was deleted. Params: `key` (its
/// property), `input` (name of the deleted object or sketch) when known.
pub const INPUT_DELETED: &str = "feature.input_deleted";
/// Disabled by `design.remove`: the body it modifies no longer exists.
pub const BODY_GONE: &str = "feature.body_gone";

/// A boolean failed between volumes that only touch (along an edge or at a point).
/// Params: `operation`, `body` (revue R-806).
pub const KERNEL_BODIES_TOUCHING: &str = "kernel.bodies_touching";
/// A hole placed from a sketch finds no point by its rule. Params: `sketch`, `rule`
/// (`isolated`, `centers`, `isolated_and_centers`, `all`, `ids`) (revue R-804).
pub const HOLE_NO_POINTS: &str = "hole.no_points";
/// The counterbore or countersink is not wider than the hole. Params: `recess`
/// (`counterbore`, `countersink`), `recess_mm`, `hole_mm` (revue doc 19, lot H2, R-1554).
pub const HOLE_RECESS_TOO_SMALL: &str = "hole.recess_too_small";
/// The counterbore or countersink is as deep as the hole or deeper. Params: `recess`,
/// `recess_depth_mm`, `hole_depth_mm` (revue doc 19, lot H2, R-1554).
pub const HOLE_RECESS_TOO_DEEP: &str = "hole.recess_too_deep";
// Lot K3 du doc 19 (perçage aux modificateurs cumulables, ADR-0028).
/// The threaded length of a tapped hole does not fit below its entry. Params:
/// `thread_mm` (asked), `max_mm` (hole depth minus entry depth), `entry_mm`.
pub const HOLE_THREAD_TOO_LONG: &str = "hole.thread_too_long";
/// A hole « up to a face » cannot reach its face. Params: `issue` (`behind`: the face is
/// not below the start face, `parallel_axis`: the face is parallel to the hole axis,
/// `not_parallel`: several holes would get different depths).
pub const HOLE_UP_TO_FACE: &str = "hole.up_to_face";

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
/// (English descriptions of the unsatisfied mates), `mate_names` (their names).
pub const MATES_OVER_CONSTRAINED: &str = "assembly.mates_over_constrained";
/// The part file to insert in an assembly does not exist. Params: `path`.
pub const PART_NOT_FOUND: &str = "assembly.part_not_found";
/// The revolution axis does not lie in the sketch plane. Params: `profile`.
pub const REVOLVE_AXIS_OFF_PLANE: &str = "revolve.axis_off_plane";
/// A curved face where a planar one is needed (sketch support, plane, hole face…).
/// Params: `face` (stored name).
pub const FACE_NOT_PLANAR: &str = "face.not_planar";
/// A boolean with a target body leaves no material (a cut removing the whole body…).
/// Params: `operation` (`new`, `join`, `cut`, `intersect`), `body`.
pub const KERNEL_EMPTY_RESULT: &str = "kernel.empty_result";
/// The kernel failed to compute a boolean with a target body (volumes touching only
/// along an edge or at a point…). Params: `operation`, `body`.
pub const KERNEL_BOOLEAN_FAILED: &str = "kernel.boolean_failed";
/// The kernel could not build a dress-up or body feature (fillet radius too large for
/// the edges, shell thickness crossing walls…). Params: `operation` (`fillet`,
/// `chamfer`, `shell`, `hole`), `body`, `reason` (`invalid_parameter`, `degenerate`,
/// `unsupported`, `invalid_shape`, `empty_result`, `other`).
pub const KERNEL_FEATURE_FAILED: &str = "kernel.feature_failed";

// --- Revue doc 19, lot 9 (nouvelles fonctions : mesure, régions, balayage, lissage).

/// `design.measure`: the element is not a body, face, edge or vertex of the part.
/// Params: `element` (the text given).
pub const MEASURE_UNKNOWN_ELEMENT: &str = "measure.unknown_element";
/// Unknown `contours` value of an extrusion or revolution (`all` or `closed`
/// expected), or a `regions` value that is not a list of names. Params: `key`
/// (`contours` or `regions`), `value`.
pub const PROFILE_UNKNOWN_CONTOURS: &str = "profile.unknown_contours";
/// A region chosen by an extrusion or revolution no longer exists in its sketch (a
/// crossing appeared or disappeared). Params: `profile`, `region`, `candidates`
/// (names of the current regions).
pub const PROFILE_REGION_LOST: &str = "profile.region_lost";
/// Issue: the sketch curves cross or branch, but they bound closed regions: choose
/// them with `regions`. Params: `regions` (names), `count`.
pub const PROFILE_REGIONS_AVAILABLE: &str = "profile.regions_available";
/// The edge chosen as revolution axis is not straight. Params: `edge`.
pub const REVOLVE_AXIS_NOT_STRAIGHT: &str = "revolve.axis_not_straight";
/// The path of a sweep is not one chain of lines and arcs. Params: `path`, `reason`
/// (`empty`, `branching`, `disconnected`, `same_sketch`).
pub const SWEEP_PATH_INVALID: &str = "sweep.path_invalid";
/// The path of a sweep has a corner (two curves not tangent). Params: `path`, `at`
/// (`[x, y]` mm, path sketch), `entities`.
pub const SWEEP_NOT_TANGENT: &str = "sweep.not_tangent";
/// A loft section is unusable. Params: `reason` (`count`: fewer than two sections,
/// param `count`; `several_loops`; `holes`), `section` (sketch name) when relevant.
pub const LOFT_SECTION_INVALID: &str = "loft.section_invalid";

// --- Notes de suppression (`design.remove`, champ `reasons` de chaque impact) : ce qui
// arrive à un objet quand on en supprime un autre. Ce ne sont pas des erreurs ; elles
// portent un code pour que l'interface rédige son propre texte (R-402).

/// Its `target` builds on another body now. Params: `to`, `deleted`.
pub const REMOVE_REBUILDS_ON: &str = "remove.rebuilds_on";
/// A reference refers to another body now. Params: `key`, `to`, `deleted`.
pub const REMOVE_REFERS_TO: &str = "remove.refers_to";
/// The feature starts its own body now. Params: `deleted` when known.
pub const REMOVE_NEW_BODY: &str = "remove.new_body";
/// A selection lost the deleted elements and keeps the others. Params: `key`, `count`.
pub const REMOVE_REFERENCES_DROPPED: &str = "remove.references_dropped";
/// A deleted input was dropped from the inputs.
pub const REMOVE_INPUT_DROPPED: &str = "remove.input_dropped";
/// An expression got the current value of a deleted object. Params: `key`, `value`,
/// `input`.
pub const REMOVE_VALUE_INLINED: &str = "remove.value_inlined";
/// Entities of a sketch were deleted. Params: `count`.
pub const REMOVE_ENTITIES_DELETED: &str = "remove.entities_deleted";
/// Positions taken from deleted sketch points were dropped. Params: `sketch`, `count`.
pub const REMOVE_POSITIONS_LOST: &str = "remove.positions_lost";
/// The profile keeps its closed contours, its open curves are ignored. Params:
/// `profile`.
pub const REMOVE_CLOSED_CONTOURS: &str = "remove.closed_contours";
/// Lost references were reconnected (or dropped) automatically. Params:
/// `reconnected`, `dropped` (counts).
pub const REMOVE_AUTO_REPAIRED: &str = "remove.auto_repaired";

// --- Revue doc 19, vague de contrôle, lot B (esquisse).

/// Issue: a curve connected to nothing (both ends free, crossing nothing), reported
/// before the regions it does not bound (R-1122). Params: `entity`, `kind`, `ends`
/// (two `[x, y]` mm, sketch plane), `at` (its first end).
pub const PROFILE_FREE_CURVE: &str = "profile.free_curve";

// --- Revue doc 19, lot H1 (fichiers illisibles ou non pris en charge, R-1505).

/// `design.import`: the format is not one of STEP, STL, OBJ, 3MF, glTF. Params:
/// `path`, `format` (extension or `format` given).
pub const IMPORT_UNKNOWN_FORMAT: &str = "import.unknown_format";
/// `design.import`: the file cannot be read. Params: `path`, `format` (`step`, `stl`,
/// `obj`, `3mf`, `gltf`), `reason` (`missing`: no such file; `read`: the system refuses
/// to read it; `invalid`: its content is not valid for the format), `detail` (English
/// reader message).
pub const IMPORT_UNREADABLE: &str = "import.unreadable";
/// `design.import`: the file was read but holds no closed solid. Params: `path`,
/// `format`, `skipped` (English reasons, at most five).
pub const IMPORT_NO_SOLID: &str = "import.no_solid";
/// `design.import` in an assembly: the file must be inserted as a component
/// (`design.occurrence.insert` accepts STEP and mesh files, R-1506). Params: `path`.
pub const IMPORT_IN_ASSEMBLY: &str = "import.in_assembly";
/// `design.occurrence.insert`: the file is not a readable Gustave document. Params:
/// `path`, `detail` (English reader message).
pub const PART_UNREADABLE: &str = "assembly.part_unreadable";
/// `design.occurrence.insert`: the file is an assembly (sub-assemblies are not supported
/// yet). Params: `path`.
pub const SUBASSEMBLY: &str = "assembly.subassembly";
/// `design.occurrence.insert`: the part has no valid body to insert. Params: `path`,
/// `detail`.
pub const PART_UNUSABLE: &str = "assembly.part_unusable";

// --- Revue doc 19, lot E (perçage et filetage).

/// A point given to `design.thread` cannot be drilled and tapped (R-1202). Params:
/// `point` (as given), `reason`: `unknown` (not a sketch point, vertex, construction
/// point or coordinates), `no_face` (on no planar face of the body), `modeled` (a
/// tapped hole carries a cosmetic thread only).
pub const THREAD_POINT_REFUSED: &str = "thread.point_refused";

// --- Revue doc 19, lot H3 (avant la 0.1 alpha : modélisation de pièce).

/// An extrusion up to the body (`through_all`, `up_to_next`) meets none of it in its
/// direction (sketch on a plane beside the part, direction away from it, R-1602).
/// Params: `extent` (`through_all`, `up_to_next`), `body`, `direction` (`normal`,
/// `reverse`: the direction that failed).
pub const EXTENT_MISSES_BODY: &str = "extent.misses_body";

// --- Lot I4 du doc 19 (filetage mâle ou femelle, modélisé par défaut, ADR-0025).

/// A taper thread on a face of another taper (or a parallel thread on a cone), refused
/// unless `keep_cone` (fit the thread to the modelled cone, warning `cone_kept`) or
/// `create_taper` (cut the cone on a cylinder) is set (R-1855). Params: `feature`,
/// `designation`, `issue` (`taper`: the cone has another taper; `no_cone`: the face is
/// a cylinder; `parallel`: a parallel thread on a cone), `face_taper`,
/// `expected_taper` (taper on the diameter, `0.0625` for 1:16).
pub const THREAD_CONE_MISMATCH: &str = "thread.cone_mismatch";
/// The diameter of a hole does not suit the thread and is not adapted (R-1854).
/// Params: `designation`, `kind` (`hole`: a hole face too wide for a modelled thread;
/// `drill`: the drill diameter typed for the holes made at points; `face`: the face
/// chosen when the thread is created, lot J3, FIL4-5 — also `internal`, a boolean),
/// `issue` (`too_small`, `too_large`), `diameter_mm` (the diameter found),
/// `expected_mm` (the tap drill of the size, or the nominal diameter of a shaft), `fix`
/// (`sizing`: tick « Bring the face to size »; `drill`: clear the drill diameter;
/// `designation`: choose another size, a taper thread is not brought to size).
pub const THREAD_SIZE_MISMATCH: &str = "thread.size_mismatch";

// --- Lot J3 du doc 19 (corrections de la vague 4, perçage et filetage).

/// The foot of a threaded stud lies off its planar face: over a hole or beyond an edge
/// (lot J3, FIL4-1). Params: `feature`, `at` (`centre`: stud at the centre of the face;
/// `point`: stud at a point), `diameter_mm` (stud diameter).
pub const THREAD_STUD_OFF_FACE: &str = "thread.stud_off_face";

// --- Lot K2 du doc 19 (filetages : gorges de dégagement, longueurs, chanfreins, jeu
// d'impression, ADR-0027).

/// The radial clearance of the 3D printing profile leaves no thread (lot K2). Params:
/// `designation`, `clearance_mm` (the clearance asked), `max_mm` (the largest clearance
/// of this size, see `threads::relief::max_print_clearance`), `pitch_mm`.
pub const THREAD_CLEARANCE_TOO_LARGE: &str = "thread.clearance_too_large";
/// The thread (with its relief groove) is longer than its face or stud (lot K2).
/// Params: `feature`, `kind` (`face`, `stud`), `length_mm` (threaded length asked),
/// `offset_mm` (start offset), `relief_mm` (width of the relief groove, 0 without),
/// `room_mm` (length of the face or stud available for the thread and its groove).
pub const THREAD_TOO_LONG: &str = "thread.too_long";
/// A relief groove that cannot be cut (lot K2). Params: `feature`, `issue` (`taper`: a
/// taper thread takes no groove; `diameter`: the groove diameter is not below the face
/// of a shaft / above the face of a hole — `face_mm`, `diameter_mm`, `internal`;
/// `too_narrow`: the width is smaller than the flank and the fillet — `width_mm`,
/// `min_mm`; `negative`: a negative value — `key`).
pub const THREAD_RELIEF_INVALID: &str = "thread.relief_invalid";
/// An entry chamfer that cannot be cut (lot K2). Params: `feature`, `issue`
/// (`not_free`: the thread starts at an end of the face that touches other matter;
/// `too_large`: the chamfer is longer than the face or deeper than the radius —
/// `chamfer_mm`, `max_mm`; `negative`: a negative chamfer).
pub const THREAD_CHAMFER_INVALID: &str = "thread.chamfer_invalid";

// --- Lot L2 du doc 19 (vissage en assemblage, ADR-0033).

/// A screw (helical) mate has no pitch: none given and its references carry no thread
/// (lot L2). No params.
pub const SCREW_PITCH_MISSING: &str = "assembly.screw_pitch_missing";
/// A standard fastener cannot be generated from the Cuvier tables (lot L2). Params:
/// `family` (`iso4762`, `iso4017`, `iso4032`, `iso7089`), `size`, `length_mm` (0
/// without length), `issue` (`family`: unknown family; `size`: unknown size —
/// `available`, the sizes of the table; `length`: length missing or out of range;
/// `geometry`: the generator failed — `detail`).
pub const FASTENER_UNKNOWN: &str = "assembly.fastener_unknown";
/// The hole to screw into cannot be found on the occurrence (lot L2). Params:
/// `occurrence`, `hole` (feature name asked, empty when none), `index` (hole number
/// asked, from 1; 0 for every hole), `available` (hole features of the part, each
/// `{hole, count}`).
pub const FASTEN_NO_HOLE: &str = "assembly.fasten_no_hole";
/// No standard screw size suits the hole (lot L2): a plain hole narrower than the
/// smallest size of the tables. Params: `diameter_mm`.
pub const FASTEN_NO_SIZE: &str = "assembly.fasten_no_size";
/// Warning of `design.fasten`: the screw goes deeper than the blind hole (lot L2).
/// Params: `occurrence` (the screw), `length_mm` (screw length), `room_mm` (length
/// available from the seat to the bottom of the bore), `hole`.
pub const SCREW_TOO_LONG: &str = "assembly.screw_too_long";
/// Warning of `design.fasten`: the screw does not engage enough thread (lot L2).
/// Params: `occurrence`, `engagement_mm` (threaded length the screw reaches, 0 when it
/// does not reach the thread), `min_mm` (minimum engagement: 1 × d in a tapped hole,
/// the nut height for a bolt), `hole`.
pub const SCREW_TOO_SHORT: &str = "assembly.screw_too_short";
/// Warning of `design.fasten`: a nut was asked on a hole that does not open on the
/// other side, or that is tapped (lot L2): the screw is placed without nut. Params:
/// `hole`.
pub const NUT_NEEDS_THROUGH: &str = "assembly.nut_needs_through";
/// Warning of `design.fasten`: a socket or hexagon head sits on a countersink (no
/// countersunk screw in the tables yet): the head is placed on the face (lot L2).
/// Params: `hole`.
pub const COUNTERSINK_HEAD: &str = "assembly.countersink_head";
// --- Lot L1 du doc 19 (éléments enregistrés, ADR-0032).

/// An element of the same name already exists in the library folder (lot L1).
/// Params: `name`, `path` (package folder). Choose another name or replace it
/// (`overwrite`).
pub const ELEMENT_EXISTS: &str = "element.exists";
/// An element package cannot be read (lot L1). Params: `path`, `reason` (`missing`:
/// folder or file absent; `invalid`: unreadable manifest or model, damaged geometry;
/// `format`: not an element, or a newer format), `detail` (English text of the reader).
pub const ELEMENT_UNREADABLE: &str = "element.unreadable";
/// The body to save has no valid solid (absent, in error, invalid) (lot L1). Params:
/// `body`.
pub const ELEMENT_NO_BODY: &str = "element.no_body";
/// The part to remove of an element is the body saved itself (lot L1). Params: `body`.
pub const ELEMENT_SAME_BODY: &str = "element.same_body";
/// The anchor asked is not one of the element (lot L1). Params: `anchor`, `anchors`
/// (names of the element's anchors).
pub const ELEMENT_ANCHOR_UNKNOWN: &str = "element.anchor_unknown";
/// The references of a construction plane do not define a plane (lot M1, ADR-0034).
/// Params: `feature`, `method` (`three_points`, `angle`, `tangent`, `edge_point`,
/// `midplane`, `normal_to_curve`), `reason` (`aligned`: three aligned points; `on_line`:
/// point on the edge or axis; `on_axis`: reference point on the axis of the round face
/// or arc; `curved_edge`: the edge is not straight; `not_parallel`: hinge not parallel
/// to the starting plane; `not_round_face`: face neither cylindrical nor conical, with
/// `face`; `not_round_curve`: sketch line instead of an arc or circle; `not_a_curve`:
/// sketch point instead of a curve; `zero_length`: curve without length; `ratio`:
/// `ratio` outside 0..1, with `key`).
pub const PLANE_INVALID_REFERENCE: &str = "plane.invalid_reference";
// --- Lot L3 du doc 19 (éléments enregistrés, suite : gabarits, repères, gestion, partage).

/// An anchor rule of a template no longer finds its face, edge or vertex on the shape
/// rebuilt with the given parameters, or an anchor asked when saving is not on the body
/// (lot L3). Params: `anchor`, `detail` (English text).
pub const ELEMENT_ANCHOR_LOST: &str = "element.anchor_lost";
/// Two anchors of an element have the same name (lot L3). Params: `anchor`.
pub const ELEMENT_ANCHOR_DUPLICATE: &str = "element.anchor_duplicate";
/// The parameter named is not exposed by the template (or, when saving, is not a
/// parameter the saved bodies depend on) (lot L3). Params: `parameter`, `parameters`
/// (the names available).
pub const ELEMENT_PARAM_UNKNOWN: &str = "element.param_unknown";
/// The value of a template parameter is refused (lot L3). Params: `parameter`, `reason`
/// (`unit`: wrong dimension; `range`: outside `min`/`max`), `unit`, `min`, `max`.
pub const ELEMENT_PARAM_INVALID: &str = "element.param_invalid";
/// A template cannot be rebuilt with the given parameters (one of its features fails)
/// (lot L3). Params: `element`, `detail` (English text of the failing feature).
pub const ELEMENT_TEMPLATE_FAILED: &str = "element.template_failed";
/// The licence chosen to share an element is not a valid SPDX expression (lot L3).
/// Params: `license`, `detail`.
pub const ELEMENT_LICENSE_INVALID: &str = "element.license_invalid";
/// A signing key cannot be read (lot L3). Params: `path`, `detail`.
pub const ELEMENT_KEY_INVALID: &str = "element.key_invalid";
/// A shared package (`.cuvpkg` archive) is refused when installed: damaged, files that
/// do not match their hashes, bad or untrusted signature, not an element (lot L3).
/// Params: `path`, `reason` (`archive`, `integrity`, `signature`, `unsigned`,
/// `not_element`), `detail`.
pub const ELEMENT_PACKAGE_REJECTED: &str = "element.package_rejected";
/// A component that may not leave the user's computer would be shared (licence that
/// forbids redistribution, `redistributable = false`; doc 05 §3, ADR-0021). Params:
/// `license`, `packages` (ids).
pub const LIBRARY_NOT_REDISTRIBUTABLE: &str = "library.not_redistributable";

// Bijouterie (doc 22, ADR-0040).
/// A stone definition is impossible (size, proportion out of range). Params: `key`.
pub const GEM_INVALID: &str = "gem.invalid";
/// Unknown cut name. Params: `cut`.
pub const GEM_UNKNOWN_CUT: &str = "gem.unknown_cut";
/// Unknown setting style. Params: `style`.
pub const SETTING_UNKNOWN_STYLE: &str = "setting.unknown_style";
/// A setting dimension is impossible. Params: `key`.
pub const SETTING_INVALID: &str = "setting.invalid";
/// A bead, flush or seat setting has no body to be cut into. Params: `style`.
pub const SETTING_NEEDS_TARGET: &str = "setting.needs_target";
/// A ring definition is impossible (unknown size, system or profile, width or
/// thickness out of range). Params: `key`.
pub const RING_INVALID: &str = "ring.invalid";
/// An alert about a setting (doc 23, A-07), worded by the interface. Params: `kind`
/// (`prong_thin`, `prong_large`, `wall_thin`, `wire_thin`, `bead_size`, `hole_small`,
/// `stone_high`, `stone_deep`, `bead_floating`) and its values (`prong_mm`, `min_mm`…).
pub const SETTING_ALERT: &str = "setting.alert";
/// The kernel could not build the volumes of a setting (doc 23, E-31). Params:
/// `style`, `state`, `detail` (the kernel message).
pub const SETTING_BUILD_FAILED: &str = "setting.build_failed";
/// A problem found by the casting check (doc 23, A-01). Params: `kind` and values.
pub const CASTING_ISSUE: &str = "casting.issue";
/// A casting export refused: the casting check found an error (params `errors`, `kind`
/// and the issue's `body`, `feature`, `detail`, `other`, values), or a body of an
/// assembly is not closed or has a separate shell (`body`, `shells`, `closed`).
pub const CASTING_BLOCKED: &str = "casting.blocked";
/// A row of stones cannot be laid out (doc 23, A-08). Params: `key`.
pub const ROW_INVALID: &str = "row.invalid";
/// A value of a jewellery tool is out of range (doc 24, F-17). Params: `key`, and
/// `min`, `max` when the range is known.
pub const JEWEL_INVALID: &str = "jewel.invalid";
/// A jewellery tool needs one metal body and the part has none or several (doc 24,
/// F-17). Params: `tool` (`print`, `sprue`), `count`.
pub const JEWEL_BODY_NEEDED: &str = "jewel.body_needed";
/// « Place in the metal » cannot place the stone (doc 24, F-17). Params: `reason`
/// (`flipped`, `how`, `no_target`, `no_surface`), `target`.
pub const PLACE_INVALID: &str = "place.invalid";
/// A finding cannot be built (doc 24, F-17). Params: `key`.
pub const FINDING_INVALID: &str = "finding.invalid";
/// A resized ring would make the stones of its row overlap (doc 24, F-14). Params:
/// `pairs`, `size`.
pub const RESIZE_ROW_OVERLAP: &str = "ring.resize_overlap";
