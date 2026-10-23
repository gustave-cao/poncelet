//! Thread operations: `design.thread`, `design.thread.check`, `design.thread.report`,
//! `design.thread.sizes`.
//!
//! Conception (français) : `design.thread` crée la fonction `design.thread` (voir
//! [`crate::thread_feature`]) après avoir vérifié qu'elle s'évalue (tout ou rien) ;
//! un diamètre qui ne convient pas est refusé avec les tailles candidates.
//! `design.thread.check` relit les filetages enregistrés (fonctions de filetage et
//! taraudages du perçage), les recontrôle et juge un appariement mâle / femelle.
//! `design.thread.report` donne, par famille, la révision, le statut, les sources et
//! le résultat des invariants de toutes les lignes (doc 16 §6). `design.thread.sizes`
//! liste les lignes d'une famille.

use crate::bodyops::HOLE_KIND;
use crate::feature_ops::{
    BodyOpCreated, add_checked, body_name, body_op_created, capture_face, selection_json,
    target_tip,
};
use crate::ops::{expr_value, fail, new_name, recompute, shape};
use crate::thread_feature::{THREAD_KIND, analyse_face};
use crate::threads::check::{FaceMeasure, Severity};
use crate::threads::invariants::row_violations;
use crate::threads::{
    FAMILIES, Family, Pairing, Source, Status, Thread, ThreadIssue, ThreadKind, check_thread,
    pairing, parse_designation, source, specs,
};
use gustave_api::{OpError, Registry, Risk, TypedOp};
use gustave_document::{Document, Object, ObjectState, Value};
use kernel_api::TopoId;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Deserialize, JsonSchema)]
struct ThreadParams {
    /// Feature name (generated when omitted: `Thread1`…).
    #[serde(default)]
    name: Option<String>,
    /// Body (or one of its features) to thread; default: the latest body.
    #[serde(default)]
    target: Option<String>,
    /// Cylindrical or conical face (persistent name, see design.face.list): a shaft
    /// (external thread) or a hole (internal thread).
    face: String,
    /// Designation as on drawings: `M10x1.25-6g`, `M8`, `1/4-20 UNC-2A`, `#10-32 UNF`,
    /// `G 1/2 A`, `R 1/2`, `Rc 3/4`, `Rp 1`, `1/2-14 NPT`, `PT 1/2`, `PF 1/4`… (or
    /// `standard` + `size`).
    #[serde(default)]
    designation: Option<String>,
    /// Family instead of a designation: `metric-coarse`, `metric-fine`, `unc`, `unf`,
    /// `unef`, `g`, `r`, `rc`, `rp`, `npt` (aliases accepted).
    #[serde(default)]
    standard: Option<String>,
    /// Size with `standard`: `M10`, `1/4`, `#10`, `1-1/2`…
    #[serde(default)]
    size: Option<String>,
    /// Pitch (mm) to pick a fine metric row: number or text such as `"1.25"`.
    #[serde(default)]
    pitch: Option<serde_json::Value>,
    /// Threads per inch to pick a Unified row (`20` for 1/4-20).
    #[serde(default)]
    tpi: Option<f64>,
    /// Tolerance class: `6g` / `6H` (metric), `2A` / `3A` / `2B` / `3B` (Unified), `A` /
    /// `B` (G external); default: the usual one.
    #[serde(default)]
    tolerance_class: Option<String>,
    /// `right` (default) or `left`.
    #[serde(default)]
    hand: Option<String>,
    /// Number of starts (default 1).
    #[serde(default)]
    starts: Option<u32>,
    /// `auto` (default: from the face), `internal` or `external`.
    #[serde(default)]
    kind: Option<String>,
    /// `full` (default: whole face), `length` (with `length`), `up_to` (with
    /// `up_to_face`) or `taper_useful` (useful length of ISO 7 / NPT `L2`; `L1 + L3`
    /// for an internal NPT).
    #[serde(default)]
    extent: Option<String>,
    /// Thread length: number (mm) or expression.
    #[serde(default)]
    length: Option<serde_json::Value>,
    /// Planar face where the thread stops (`extent` `up_to`).
    #[serde(default)]
    up_to_face: Option<String>,
    /// Distance from the free end of the face to the start of the thread.
    #[serde(default)]
    start_offset: Option<serde_json::Value>,
    /// Length of the runout (incomplete thread) at the end of the thread.
    #[serde(default)]
    runout: Option<serde_json::Value>,
    /// Entry chamfer (modelled threads starting at the end of the face).
    #[serde(default)]
    chamfer: Option<serde_json::Value>,
    /// `cosmetic` (default: attribute only) or `modeled` (helical groove cut in the
    /// solid).
    #[serde(default)]
    representation: Option<String>,
    /// Modelled profile: `basic` (default), `mean` (middle of the tolerance zone) or
    /// `print` (basic + `clearance`, for 3D printing).
    #[serde(default)]
    profile: Option<String>,
    /// Radial clearance of the `print` profile (default 0.1 mm).
    #[serde(default)]
    clearance: Option<serde_json::Value>,
    /// Taper threads on a cylinder: cut the 1:16 cone first.
    #[serde(default)]
    create_taper: bool,
    /// Start from the other end of the face.
    #[serde(default)]
    reverse: bool,
}

#[derive(Deserialize, JsonSchema)]
struct ThreadCheckParams {
    /// Thread or hole features to check; default: every recorded thread.
    #[serde(default)]
    features: Vec<String>,
    /// Pairing to judge: two entries, the external (male) thread first, the internal
    /// (female) one second; each is a feature name (thread or tapped hole) or a
    /// designation (`R 1/2`, `Rc 1/2`, `1/2-14 NPT`…).
    #[serde(default)]
    pair: Vec<String>,
}

/// Check of one recorded thread ([`thread_checks`]).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ThreadCheckEntry {
    /// Feature recording it.
    pub feature: String,
    /// Designation (empty when the feature is in error).
    pub designation: String,
    /// `internal` or `external`.
    pub kind: String,
    /// Findings (an `error` makes the part check fail).
    pub issues: Vec<ThreadIssue>,
}

#[derive(Serialize, JsonSchema)]
struct ThreadCheckResult {
    /// No error among the threads and in the pairing.
    ok: bool,
    /// Per recorded thread.
    threads: Vec<ThreadCheckEntry>,
    /// Verdict of `pair`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pairing: Option<Pairing>,
}

#[derive(Deserialize, JsonSchema)]
struct FamilyParam {
    /// Family (`metric-coarse`, `unc`, `g`, `npt`… or an alias); default: all.
    #[serde(default)]
    family: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct FamilyReport {
    /// Identifier.
    id: String,
    /// Title.
    title: String,
    /// Standards of the family.
    standard: String,
    /// Other names (JIS, GB, trade names).
    aliases: Vec<String>,
    /// Table revision.
    revision: u32,
    /// Lowest status of the table.
    status: Status,
    /// Compiled with the help of an AI agent.
    ai_assisted: bool,
    /// Sources (with URL and consultation date).
    sources: Vec<Source>,
    /// Number of rows.
    rows: usize,
    /// Rows per status.
    rows_by_status: BTreeMap<String, usize>,
    /// Rows with a remark (values not cross-checked…): `[row, remark]`.
    remarks: Vec<(String, String)>,
    /// Invariant violations (doc 16 §6.2); empty when every row is sound.
    violations: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct ThreadReport {
    /// Every row of every family satisfies the invariants.
    ok: bool,
    /// Per family.
    families: Vec<FamilyReport>,
    /// Where the geometric verification (§6.3: sections, three-wire measurement,
    /// virtual GO / NO-GO gauges, gauge plane stand-off) is run.
    geometric_verification: String,
}

/// A row of a thread family table ([`thread_sizes`]).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct SizeRow {
    /// Table row, usable as `designation` (`M10x1.5`, `1/4-20 UNC`, `G 1/2`).
    pub row: String,
    /// Designation of the row with its usual classes.
    pub designation: String,
    /// Size as written in designations.
    pub size: String,
    /// Major diameter (mm; at the gauge plane for taper threads).
    pub major_mm: f64,
    /// Pitch (mm).
    pub pitch_mm: f64,
    /// Threads per inch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tpi: Option<f64>,
    /// Usual tap drill (mm) and how it was obtained.
    pub tap_drill_mm: f64,
    /// Practice behind the tap drill.
    pub tap_drill_practice: String,
    /// Status of the row.
    pub status: Status,
    /// Limits of sizes per class (`6g`, `6H`, `2A`…; `external` / `internal` for
    /// families without classes), when the tables have them.
    pub limits: BTreeMap<String, crate::threads::Limits>,
}

/// Rows of a thread family ([`thread_sizes`]).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct SizesResult {
    /// Family.
    pub family: String,
    /// Family used for a tapping or an internal thread when this one is external only
    /// (`rp` for `r`: Rp, parallel, EN 10226-1; `rc` stays available).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal_default: Option<String>,
    /// One-sentence help for pipe-thread families (G, R, Rc, Rp, NPT).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    /// Rows, smallest first.
    pub rows: Vec<SizeRow>,
}

fn family_of(text: &str) -> Result<Family, OpError> {
    Family::parse(text).ok_or_else(|| {
        fail(format!(
            "unknown thread family `{text}` (metric-coarse, metric-fine, unc, unf, unef, g, \
             r, rc, rp, npt)"
        ))
    })
}

/// Threads recorded by a feature (thread or tapped hole) and its face measure.
fn recorded(doc: &Document, o: &Object) -> (Vec<Thread>, Option<FaceMeasure>) {
    let Some(out) = doc.outputs(o.id) else {
        return (Vec::new(), None);
    };
    let threads = match out.get("threads") {
        Some(Value::Json(j)) => serde_json::from_value(j.clone()).unwrap_or_default(),
        _ => Vec::new(),
    };
    let measure = match out.get("face_measure") {
        Some(Value::Json(j)) => serde_json::from_value(j.clone()).ok(),
        _ => None,
    };
    (threads, measure)
}

/// Checks of every thread recorded in `doc` (or of the named features): thread
/// features and tapped holes, from their outputs (the document is not recomputed —
/// cheap enough for an interface thread). A thread feature in error is reported with
/// the code `needs_repair` or `error`.
pub fn thread_checks(doc: &Document, only: &[String]) -> Result<Vec<ThreadCheckEntry>, String> {
    for n in only {
        if doc.objects().all(|o| &o.name != n) {
            return Err(format!("no feature `{n}`"));
        }
    }
    let mut out = Vec::new();
    for o in doc.objects() {
        if o.kind != THREAD_KIND && o.kind != HOLE_KIND {
            continue;
        }
        if !only.is_empty() && !only.contains(&o.name) {
            continue;
        }
        if doc.is_rolled_back(o.id) || o.suppressed {
            continue;
        }
        if let ObjectState::Error(m) | ObjectState::Blocked(m) = doc.state(o.id) {
            if o.kind == THREAD_KIND {
                out.push(ThreadCheckEntry {
                    feature: o.name.clone(),
                    designation: String::new(),
                    kind: String::new(),
                    issues: vec![ThreadIssue {
                        severity: Severity::Error,
                        code: if m.starts_with("needs repair:") {
                            "needs_repair"
                        } else {
                            "error"
                        },
                        message: m,
                    }],
                });
            }
            continue;
        }
        let (threads, measure) = recorded(doc, o);
        for t in threads {
            out.push(ThreadCheckEntry {
                feature: o.name.clone(),
                designation: t.designation.clone(),
                kind: if t.is_internal() {
                    "internal"
                } else {
                    "external"
                }
                .into(),
                issues: check_thread(&t, measure.as_ref()),
            });
        }
    }
    Ok(out)
}

/// A thread of `pair`: the first thread of a feature, or a designation.
fn pair_thread(doc: &Document, text: &str, internal: bool) -> Result<Thread, String> {
    if let Some(o) = doc.objects().find(|o| o.name == text) {
        return recorded(doc, o)
            .0
            .into_iter()
            .next()
            .ok_or_else(|| format!("`{text}` records no thread"));
    }
    // Côté femelle donné comme `R 1/2` : le taraudage ISO 7 par défaut (Rp), comme pour
    // un perçage taraudé.
    let d = if internal {
        crate::threads::internal_designation(text)?.0
    } else {
        parse_designation(text)?
    };
    let fam = d.spec.family;
    let internal = if fam.allows(internal) {
        internal
    } else {
        !internal
    };
    Thread::from_spec(
        d.spec,
        if internal {
            ThreadKind::Internal
        } else {
            ThreadKind::External
        },
        &d.class,
        d.hand,
        d.starts,
    )
}

/// Verdict of a male / female pairing: `external` and `internal` are feature names
/// (thread or tapped hole of `doc`, first recorded thread) or designations (`R 1/2`,
/// `Rc 1/2`, `1/2-14 NPT`…) — the `pair` of `design.thread.check`.
pub fn thread_pairing(doc: &Document, external: &str, internal: &str) -> Result<Pairing, String> {
    Ok(pairing(
        &pair_thread(doc, external, false)?,
        &pair_thread(doc, internal, true)?,
    ))
}

/// Rows of a thread family (or of all families): the data of `design.thread.sizes`,
/// for the designation lists of the applications.
pub fn thread_sizes(family: Option<&str>) -> Result<Vec<SizesResult>, String> {
    let list: Vec<Family> = match family {
        Some(f) => vec![family_of(f).map_err(|e| e.to_string())?],
        None => FAMILIES.to_vec(),
    };
    Ok(list.into_iter().map(family_sizes).collect())
}

fn num_or_text(v: &serde_json::Value, what: &str) -> Result<Value, OpError> {
    match v {
        serde_json::Value::Number(n) => {
            Ok(Value::Real(n.as_f64().ok_or_else(|| {
                fail(format!("`{what}`: invalid number"))
            })?))
        }
        serde_json::Value::String(t) => Ok(Value::Text(t.trim().to_string())),
        _ => Err(fail(format!("`{what}` must be a number"))),
    }
}

/// Registers the thread operations.
pub(crate) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.thread",
        "Thread a cylinder or a hole",
        "Creates a `design.thread` feature: a standard thread on a cylindrical or conical \
         face (persistent name), external on a shaft, internal in a hole — ISO metric \
         coarse / fine (6g / 6H), UNC / UNF / UNEF (2A / 2B, 3A / 3B), G (ISO 228-1, \
         class A / B), R / Rc / Rp (ISO 7-1) and NPT, JIS / GB names accepted. The face \
         diameter must match the size (major diameter for a shaft, tap drill / minor \
         diameter for a hole), otherwise the operation is refused with candidate sizes; \
         taper threads need a 1:16 cone (`create_taper` cuts it on a cylinder) and \
         report their gauge plane (`gauge_plane`: position, diameter, stand-off in \
         turns). Cosmetic by default (an attribute for drawings); `modeled` cuts the \
         helical groove (multi-start, left hand, runout, entry chamfer) with faces \
         `Thread1/flank[+]`, `flank[-]`, `crest`, `root`, `runout`. The thread starts at \
         the free end of the face (`reverse` for the other end).",
        Risk::Write,
        vec![
            (
                "M10 cosmetic thread on a shaft",
                json!({"face": "Revolve1/side", "designation": "M10x1.5-6g"}),
            ),
            (
                "Modelled 1/4-20 UNC, 12 mm with a runout",
                json!({"face": "Extrude1/side", "designation": "1/4-20 UNC-2A", "extent": "length", "length": "12 mm", "runout": "1.5 mm", "representation": "modeled"}),
            ),
            (
                "R 1/2 on a cylinder, cone created, useful length",
                json!({"face": "Extrude1/side", "designation": "R 1/2", "create_taper": true, "extent": "taper_useful"}),
            ),
            (
                "Internal G 1/2 in a hole",
                json!({"face": "Hole1/h0/wall", "designation": "G 1/2"}),
            ),
        ],
        |s, p: ThreadParams| -> Result<BodyOpCreated, OpError> {
            recompute(s);
            let tip = target_tip(s, p.target.as_deref(), "thread")?;
            let (_, sel) = capture_face(s, None, Some(tip), &p.face)?;
            let built = shape(s, tip)?;
            let ids = [sel.id.parse::<TopoId>().map_err(fail)?];
            analyse_face(&built, &ids).map_err(fail)?;
            let name = new_name(s, p.name.clone(), "Thread")?;
            let mut o = Object::new(THREAD_KIND, name.clone())
                .with("target", Value::Ref(tip))
                .with("face", selection_json(&[sel])?);
            if let Some(f) = &p.up_to_face {
                let (_, up) = capture_face(s, None, Some(tip), f)?;
                o = o.with("up_to_face", selection_json(&[up])?);
            }
            for (k, v) in [
                ("designation", &p.designation),
                ("standard", &p.standard),
                ("size", &p.size),
                ("tolerance_class", &p.tolerance_class),
                ("hand", &p.hand),
                ("kind", &p.kind),
                ("extent", &p.extent),
                ("representation", &p.representation),
                ("profile", &p.profile),
            ] {
                if let Some(v) = v {
                    o = o.with(k, Value::Text(v.trim().to_string()));
                }
            }
            if let Some(v) = &p.pitch {
                o = o.with("pitch", num_or_text(v, "pitch")?);
            }
            if let Some(v) = p.tpi {
                o = o.with("tpi", Value::Real(v));
            }
            if let Some(n) = p.starts {
                o = o.with("starts", Value::Int(i64::from(n)));
            }
            for (k, v) in [
                ("length", &p.length),
                ("start_offset", &p.start_offset),
                ("runout", &p.runout),
                ("chamfer", &p.chamfer),
                ("clearance", &p.clearance),
            ] {
                if let Some(v) = v {
                    o = o.with(k, expr_value(v, k, "mm")?);
                }
            }
            if p.create_taper {
                o = o.with("create_taper", Value::Bool(true));
            }
            if p.reverse {
                o = o.with("reverse", Value::Bool(true));
            }
            let id = add_checked(s, o, format!("Thread {}", body_name(s, tip)))?;
            Ok(body_op_created(s, id, "thread"))
        },
    ));

    r.register(TypedOp::new(
        "design.thread.check",
        "Check threads and pairings",
        "Re-checks the recorded threads (`design.thread` features and tapped holes): \
         face diameter and taper against the size, class, length of engagement, table \
         status; features needing repair are listed. With `pair` (external first, then \
         internal: feature names or designations) it judges the assembly: R into Rc \
         or Rp, G into G or Rp, NPT into NPT, metric into metric of the same pitch… \
         (R into G is refused; G into Rp is not pressure-tight).",
        Risk::Read,
        vec![
            ("Every thread", json!({})),
            (
                "Can R 1/2 go into G 1/2?",
                json!({"pair": ["R 1/2", "G 1/2"]}),
            ),
        ],
        |s, p: ThreadCheckParams| {
            recompute(s);
            let threads = thread_checks(&s.doc, &p.features).map_err(fail)?;
            let pairing = match p.pair.as_slice() {
                [] => None,
                [a, b] => Some(thread_pairing(&s.doc, a, b).map_err(fail)?),
                _ => return Err(fail("`pair` takes exactly two entries")),
            };
            let ok = threads
                .iter()
                .all(|t| t.issues.iter().all(|i| i.severity != Severity::Error))
                && pairing
                    .as_ref()
                    .is_none_or(|p| p.verdict != crate::threads::PairingVerdict::Error);
            Ok(ThreadCheckResult {
                ok,
                threads,
                pairing,
            })
        },
    ));

    r.register(TypedOp::new(
        "design.thread.report",
        "Conformity report of the thread tables",
        "Per thread family: standards, aliases, table revision and status (draft, \
         cross-checked, reviewed, physically validated), AI assistance, sources (URL, \
         date), rows per status, remarks on values that could not be cross-checked, and \
         the invariants checked on every row (doc 16 §6).",
        Risk::Read,
        vec![
            ("All families", json!({})),
            ("NPT", json!({"family": "npt"})),
        ],
        |_s, p: FamilyParam| {
            let list: Vec<Family> = match &p.family {
                Some(f) => vec![family_of(f)?],
                None => FAMILIES.to_vec(),
            };
            let mut families = Vec::new();
            for f in list {
                let t = f.table();
                let mut by = BTreeMap::new();
                let mut remarks = Vec::new();
                let mut violations = Vec::new();
                let mut rows = 0;
                for sp in specs(f) {
                    rows += 1;
                    *by.entry(sp.status.as_str().to_string()).or_insert(0) += 1;
                    if !sp.note.is_empty() {
                        remarks.push((sp.row_name(), sp.note.to_string()));
                    }
                    violations.extend(row_violations(sp));
                }
                families.push(FamilyReport {
                    id: f.id().into(),
                    title: f.title().into(),
                    standard: f.standard().into(),
                    aliases: f.aliases().iter().map(ToString::to_string).collect(),
                    revision: t.revision,
                    status: t.status,
                    ai_assisted: t.ai_assisted,
                    sources: t
                        .sources
                        .iter()
                        .filter_map(|id| source(id))
                        .copied()
                        .collect(),
                    rows,
                    rows_by_status: by,
                    remarks,
                    violations,
                });
            }
            Ok(ThreadReport {
                ok: families.iter().all(|f| f.violations.is_empty()),
                families,
                geometric_verification: "poncelet-core tests `thread_geometry` (one sample \
                                         per family, run in CI)"
                    .into(),
            })
        },
    ));

    r.register(TypedOp::new(
        "design.thread.sizes",
        "Thread sizes of a family",
        "Lists the rows of a thread family (or of all): designation, major diameter, \
         pitch, TPI, usual tap drill and how it was obtained, status of the row. Pipe \
         families carry a one-sentence `help`; `r` (external only) names its \
         `internal_default` (`rp`: a tapping given as `R 1/2` is Rp, parallel, \
         EN 10226-1; ask `Rc` for a tapered one).",
        Risk::Read,
        vec![("Metric coarse", json!({"family": "metric-coarse"}))],
        |_s, p: FamilyParam| thread_sizes(p.family.as_deref()).map_err(fail),
    ));
}

/// Rows of one family.
fn family_sizes(f: Family) -> SizesResult {
    let pipe = matches!(
        f,
        Family::G | Family::R | Family::Rc | Family::Rp | Family::Npt
    );
    SizesResult {
        family: f.id().into(),
        internal_default: (f == Family::R).then(|| Family::Rp.id().to_string()),
        help: pipe.then(|| crate::threads::PIPE_THREAD_HELP.to_string()),
        rows: specs(f)
            .map(|sp| SizeRow {
                row: sp.row_name(),
                designation: [false, true]
                    .iter()
                    .filter(|i| f.allows(**i))
                    .map(|i| {
                        sp.designation(*i, f.default_class(*i), crate::threads::Hand::Right, 1)
                    })
                    .fold(Vec::<String>::new(), |mut v, d| {
                        if !v.contains(&d) {
                            v.push(d);
                        }
                        v
                    })
                    .join(" / "),
                size: sp.size.clone(),
                major_mm: sp.major_mm,
                pitch_mm: sp.pitch_mm,
                tpi: sp.tpi,
                tap_drill_mm: sp.tap_drill_mm,
                tap_drill_practice: sp.tap_drill_practice.into(),
                status: sp.status,
                limits: [false, true]
                    .iter()
                    .filter(|i| f.allows(**i))
                    .flat_map(|i| {
                        f.classes(*i).iter().filter_map(move |c| {
                            let key = if c.is_empty() {
                                if *i { "internal" } else { "external" }.to_string()
                            } else {
                                (*c).to_string()
                            };
                            sp.limits(*i, c).ok().map(|l| (key, l))
                        })
                    })
                    .collect(),
            })
            .collect(),
    }
}
