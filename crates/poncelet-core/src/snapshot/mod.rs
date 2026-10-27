//! State snapshots for bug analysis (ADR-0030).
//!
//! Conception (français) : un **instantané** est un fichier JSON autoportant qui fige
//! l'état de Poncelet à un instant, même échoué : le document (objets et métadonnées),
//! les piles d'annulation et de rétablissement (chaque étape avec ses changements et
//! l'appel d'opération qui l'a produite), l'opération en cours ou échouée avec ses
//! paramètres et son erreur structurée (code ADR-0021), les erreurs des objets, le
//! journal des appels de la session, les préférences utiles, la version, le commit et la
//! plateforme, la trace récente de la « boîte noire » et l'**empreinte** des corps
//! calculés par l'application. Le recalcul étant déterministe bit à bit, l'instantané
//! suffit à rejouer l'état ailleurs : [`analyse::analyse`] reconstruit le document deux
//! fois, compare les empreintes entre elles et à celles de la capture, vérifie les
//! invariants (solides fermés, volumes positifs, pas de triangles dégénérés, esquisses
//! résolues, historique cohérent) et rejoue l'opération échouée.
//!
//! Confidentialité (§4 de l'ADR) : [`Snapshot::to_json`] retire le dossier personnel, le
//! nom d'utilisateur et les adresses électroniques ([`privacy`]). Rien n'est jamais
//! envoyé : l'instantané est un fichier local.

pub mod analyse;
pub mod privacy;
pub mod time;

use crate::body::bodies;
use crate::cache::ShapeCache;
use gustave_document::{
    Document, Fault, FeatureRegistry, Metadata, Object, ObjectState, TransactionRecord, Value,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::BTreeMap;

/// Value of the `format` field of a snapshot file.
pub const FORMAT: &str = "poncelet-snapshot";
/// Current version of the snapshot format.
pub const VERSION: u32 = 1;
/// Usual extension of a snapshot file (it is JSON).
pub const EXTENSION: &str = "json";

/// Commit of the build (`PONCELET_COMMIT` at build time, else `git rev-parse`), if known.
pub fn build_commit() -> Option<&'static str> {
    option_env!("PONCELET_BUILD_COMMIT").filter(|c| !c.is_empty())
}

/// Platform of the running binary: `linux-x86_64`, `windows-x86_64`…
pub fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// Who wrote the snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppInfo {
    /// Application (`poncelet`).
    pub name: String,
    /// Version (`0.1.0-alpha.1`).
    pub version: String,
    /// Commit of the build, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// Platform (`linux-x86_64`).
    pub platform: String,
}

impl AppInfo {
    /// This build of `name` at `version`.
    pub fn current(name: &str, version: &str) -> AppInfo {
        AppInfo {
            name: name.into(),
            version: version.into(),
            commit: build_commit().map(String::from),
            platform: platform(),
        }
    }
}

/// Interface state at the capture (all optional: the command line has none).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SnapshotContext {
    /// Document file (home folder written `~`) or display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
    /// Context of the tool bar (`part`, `sketch`, `assembly`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Active interactive tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// Operation of the open dialog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialog: Option<String>,
    /// Object edited by the open dialog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editing: Option<String>,
    /// Selected object.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<String>,
    /// The document had unsaved changes.
    #[serde(default)]
    pub modified: bool,
}

/// The failed (or current) operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Failure {
    /// Operation id.
    pub op: String,
    /// Its parameters, as given.
    #[serde(default)]
    pub params: Json,
    /// `preview` (dry run of a dialog) or `apply`.
    pub phase: String,
    /// The structured error (`None`: the operation was current, not failed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fault: Option<Fault>,
}

/// An object in error or blocked at the capture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectFault {
    /// Object name.
    pub name: String,
    /// Object kind.
    pub kind: String,
    /// `error` or `blocked`.
    pub state: String,
    /// The structured error.
    pub fault: Fault,
}

/// One event of the black box (ADR-0030 §2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceEvent {
    /// When (ISO 8601 UTC).
    pub at: String,
    /// `op` (applied), `op_failed`, `preview_failed`, `undo`, `redo`, `object_error`,
    /// `warning`, `rebuild`, `open`, `capture`, `note`, `session`.
    pub kind: String,
    /// Operation id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    /// Parameters of the operation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Json>,
    /// Error code (ADR-0021).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Anything else (error parameters, object name, message…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Json>,
    /// Duration (rebuild time) in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<f64>,
}

impl TraceEvent {
    /// Event of `kind`, now.
    pub fn now(kind: &str) -> TraceEvent {
        TraceEvent {
            at: time::iso_utc_now(),
            kind: kind.into(),
            op: None,
            params: None,
            code: None,
            detail: None,
            ms: None,
        }
    }

    /// With an operation.
    pub fn with_op(mut self, op: &str, params: Option<Json>) -> TraceEvent {
        self.op = Some(op.into());
        self.params = params;
        self
    }

    /// With the code and parameters of an error.
    pub fn with_fault(mut self, fault: &Fault) -> TraceEvent {
        self.code = Some(fault.code.clone());
        let mut detail = serde_json::Map::new();
        if !fault.params.is_empty() {
            detail.insert(
                "params".into(),
                serde_json::to_value(&fault.params).unwrap_or_default(),
            );
        }
        detail.insert("message".into(), Json::String(fault.message.clone()));
        self.detail = Some(Json::Object(detail));
        self
    }

    /// One readable line (analysis report, export).
    pub fn line(&self) -> String {
        let mut s = format!("{} {}", time::readable(&self.at), self.kind);
        if let Some(op) = &self.op {
            s.push_str(&format!(" {op}"));
        }
        if let Some(code) = &self.code {
            s.push_str(&format!(" [{code}]"));
        }
        if let Some(ms) = self.ms {
            s.push_str(&format!(" {ms:.0} ms"));
        }
        if let Some(p) = &self.params {
            let t = p.to_string();
            if t != "{}" && t != "null" {
                s.push_str(&format!(" {}", shorten(&t, 160)));
            }
        }
        if let Some(d) = &self.detail {
            let t = match d {
                Json::Object(m) if m.len() == 1 && m.contains_key("message") => {
                    m["message"].as_str().unwrap_or_default().to_string()
                }
                other => other.to_string(),
            };
            s.push_str(&format!(" — {}", shorten(&t, 200)));
        }
        s
    }
}

/// `text` cut to `max` characters (with `…`).
pub fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max).collect();
        s.push('…');
        s
    }
}

/// Document part of a snapshot: metadata and objects (as in a `.gustaveproj`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentPart {
    /// Metadata (rollback bar included).
    pub meta: Metadata,
    /// Objects, in document order.
    pub objects: Vec<Object>,
}

impl DocumentPart {
    /// The objects and metadata of `doc`.
    pub fn of(doc: &Document) -> DocumentPart {
        DocumentPart {
            meta: doc.meta.clone(),
            objects: doc.objects().cloned().collect(),
        }
    }

    /// A fresh document (not recomputed, no history).
    pub fn document(&self) -> Result<Document, String> {
        Document::from_parts(self.meta.clone(), self.objects.clone()).map_err(|e| e.to_string())
    }
}

/// Undo and redo stacks (each: oldest first, the top of the stack last).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct History {
    /// Undo stack.
    #[serde(default)]
    pub undo: Vec<TransactionRecord>,
    /// Redo stack.
    #[serde(default)]
    pub redo: Vec<TransactionRecord>,
}

impl History {
    /// The stacks of `doc`.
    pub fn of(doc: &Document) -> History {
        History {
            undo: doc.undo_records().cloned().collect(),
            redo: doc.redo_records().cloned().collect(),
        }
    }
}

/// Print of a body: what two rebuilds of the same document must give bit for bit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyPrint {
    /// Tip feature of the body.
    pub feature: String,
    /// FNV-1a hash (hexadecimal) of the vertices (bits of the coordinates), triangles,
    /// face ids and face names of the solid.
    pub mesh: String,
    /// Number of triangles.
    pub triangles: usize,
    /// Number of degenerate triangles (zero area).
    pub degenerate: usize,
    /// Volume (mm³).
    pub volume: f64,
    /// Area (mm²).
    pub area: f64,
    /// Closed boundary.
    pub closed: bool,
    /// 2-manifold boundary.
    pub manifold: bool,
    /// Consistent orientation.
    pub oriented: bool,
    /// Problems reported by the kernel.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<String>,
}

/// Print of a recomputed document: the bodies and the state of every object.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Fingerprint {
    /// Body name → print.
    #[serde(default)]
    pub bodies: BTreeMap<String, BodyPrint>,
    /// Object name → state and hash of its outputs (`ok 1f2e…`, `error feature.x`).
    #[serde(default)]
    pub objects: BTreeMap<String, String>,
    /// Body name → why its solid could not be read (evicted and failed again…).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unreadable: BTreeMap<String, String>,
}

impl Fingerprint {
    /// Names (bodies and objects) whose print differs between `self` and `other`.
    pub fn differences(&self, other: &Fingerprint) -> Vec<String> {
        let mut out = Vec::new();
        fn keys<T>(a: &BTreeMap<String, T>, b: &BTreeMap<String, T>) -> Vec<String> {
            let mut k: Vec<String> = a.keys().chain(b.keys()).cloned().collect();
            k.sort();
            k.dedup();
            k
        }
        for k in keys(&self.bodies, &other.bodies) {
            match (self.bodies.get(&k), other.bodies.get(&k)) {
                (Some(a), Some(b)) if a.mesh == b.mesh => {}
                (Some(a), Some(b)) => out.push(format!(
                    "corps « {k} » : maillage {} ≠ {} (volume {} / {})",
                    a.mesh, b.mesh, a.volume, b.volume
                )),
                (Some(_), None) => out.push(format!("corps « {k} » absent de la seconde")),
                (None, Some(_)) => out.push(format!("corps « {k} » absent de la première")),
                (None, None) => {}
            }
        }
        for k in keys(&self.objects, &other.objects) {
            let (a, b) = (self.objects.get(&k), other.objects.get(&k));
            if a != b {
                out.push(format!(
                    "objet « {k} » : {} ≠ {}",
                    a.map_or("absent", String::as_str),
                    b.map_or("absent", String::as_str)
                ));
            }
        }
        out
    }
}

/// 64-bit FNV-1a, for prints (stable across platforms and versions, unlike
/// `DefaultHasher`).
#[derive(Debug, Clone, Copy)]
pub struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv {
    /// Feeds bytes.
    pub fn bytes(&mut self, b: &[u8]) {
        for x in b {
            self.0 ^= u64::from(*x);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }

    /// Feeds a `u64` (little endian).
    pub fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }

    /// The hash, as 16 hexadecimal digits.
    pub fn hex(&self) -> String {
        format!("{:016x}", self.0)
    }
}

/// Keys of the outputs that change from one run to the next (timings): left out of the
/// prints.
fn volatile_output(key: &str) -> bool {
    key.ends_with("_ms")
}

fn state_text(doc: &Document, o: &Object) -> String {
    if o.suppressed {
        return "suppressed".into();
    }
    if doc.is_rolled_back(o.id) {
        return "rolled_back".into();
    }
    match doc.state(o.id) {
        ObjectState::Dirty => "dirty".into(),
        ObjectState::Error(f) => format!("error {}", f.code),
        ObjectState::Blocked(f) => format!("blocked {}", f.code),
        ObjectState::Ok => {
            let mut h = Fnv::default();
            if let Some(out) = doc.outputs(o.id) {
                let mut keys: Vec<&String> = out.keys().filter(|k| !volatile_output(k)).collect();
                keys.sort();
                for k in keys {
                    h.bytes(k.as_bytes());
                    h.bytes(&[0]);
                    let v: &Value = &out[k.as_str()];
                    h.bytes(serde_json::to_string(v).unwrap_or_default().as_bytes());
                    h.bytes(&[0]);
                }
            }
            format!("ok {}", h.hex())
        }
    }
}

/// Recomputes `doc` and prints it (bodies and object states). Uses the global shape
/// cache: clear it first ([`ShapeCache::clear`]) for an independent rebuild.
pub fn fingerprint(doc: &mut Document, features: &FeatureRegistry) -> Fingerprint {
    doc.recompute(features);
    let mut fp = Fingerprint::default();
    for o in doc.objects() {
        fp.objects.insert(o.name.clone(), state_text(doc, o));
    }
    for b in bodies(doc) {
        let Some(id) = b.tip_id() else { continue };
        if !matches!(doc.state(id), ObjectState::Ok) {
            continue; // l'erreur figure dans `objects`
        }
        let shape = match crate::body::feature_shape(doc, features, id) {
            Ok(s) => s,
            Err(e) => {
                fp.unreadable.insert(b.name.clone(), e);
                continue;
            }
        };
        let mesh = shape.solid.mesh();
        let mut h = Fnv::default();
        h.u64(mesh.positions.len() as u64);
        for p in &mesh.positions {
            h.u64(p.x.to_bits());
            h.u64(p.y.to_bits());
            h.u64(p.z.to_bits());
        }
        h.u64(mesh.triangles.len() as u64);
        for t in &mesh.triangles {
            for i in t {
                h.u64(u64::from(*i));
            }
        }
        for f in &mesh.face_ids {
            h.u64(u64::from(*f));
        }
        for name in &mesh.faces {
            h.bytes(name.to_string().as_bytes());
            h.bytes(&[0]);
        }
        let degenerate = mesh
            .normals
            .iter()
            .filter(|n| n.x == 0.0 && n.y == 0.0 && n.z == 0.0)
            .count();
        let v = &shape.validity;
        fp.bodies.insert(
            b.name.clone(),
            BodyPrint {
                feature: b.tip.clone(),
                mesh: h.hex(),
                triangles: mesh.triangles.len(),
                degenerate,
                volume: shape.unit_mass.volume,
                area: shape.unit_mass.area,
                closed: v.closed,
                manifold: v.manifold,
                oriented: v.oriented,
                issues: v.issues.clone(),
            },
        );
    }
    fp
}

/// Objects in error or blocked in a recomputed document.
pub fn object_faults(doc: &Document) -> Vec<ObjectFault> {
    doc.objects()
        .filter_map(|o| {
            let (state, f) = match doc.state(o.id) {
                ObjectState::Error(f) => ("error", f),
                ObjectState::Blocked(f) => ("blocked", f),
                _ => return None,
            };
            Some(ObjectFault {
                name: o.name.clone(),
                kind: o.kind.clone(),
                state: state.into(),
                fault: f,
            })
        })
        .collect()
}

/// What a snapshot records about the privacy cleaning.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PrivacyNote {
    /// Number of texts changed (home folder, user name, addresses).
    #[serde(default)]
    pub replacements: usize,
}

/// A snapshot file (ADR-0030).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// Always [`FORMAT`].
    pub format: String,
    /// Format version ([`VERSION`]).
    pub version: u32,
    /// When (ISO 8601 UTC).
    pub created: String,
    /// Why: `manual`, `auto` (operation failure), `note` (attached to a note), `cli`.
    pub reason: String,
    /// Who wrote it.
    pub app: AppInfo,
    /// Interface state.
    #[serde(default)]
    pub context: SnapshotContext,
    /// The document.
    pub document: DocumentPart,
    /// Undo / redo stacks.
    #[serde(default)]
    pub history: History,
    /// The failed or current operation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<Failure>,
    /// Objects in error or blocked at the capture.
    #[serde(default)]
    pub errors: Vec<ObjectFault>,
    /// Print of the bodies and objects as the application had computed them.
    #[serde(default)]
    pub expected: Fingerprint,
    /// Latest calls of the session (operation, parameters, outcome), oldest first.
    #[serde(default)]
    pub audit: Vec<Json>,
    /// Preferences that change the behaviour (navigation, developer mode…).
    #[serde(default)]
    pub preferences: BTreeMap<String, String>,
    /// Black box: recent events, oldest first.
    #[serde(default)]
    pub trace: Vec<TraceEvent>,
    /// Privacy cleaning.
    #[serde(default)]
    pub privacy: PrivacyNote,
}

/// Everything a snapshot is made of, besides the document.
#[derive(Debug, Clone, Default)]
pub struct CaptureInput {
    /// Why (`manual`, `auto`, `note`, `cli`).
    pub reason: String,
    /// Interface state.
    pub context: SnapshotContext,
    /// Failed or current operation.
    pub failure: Option<Failure>,
    /// Audit entries (JSON), oldest first.
    pub audit: Vec<Json>,
    /// Preferences.
    pub preferences: BTreeMap<String, String>,
    /// Black box.
    pub trace: Vec<TraceEvent>,
}

impl Snapshot {
    /// Captures `doc` (recomputing a copy and printing its bodies with `features`).
    pub fn capture(
        app: AppInfo,
        doc: &Document,
        features: &FeatureRegistry,
        input: CaptureInput,
    ) -> Snapshot {
        let mut copy = doc.clone();
        // L'esquisse en cours d'édition diffère l'aval (R-115) : l'empreinte porte sur
        // le document complet, comme le rejeu.
        copy.defer_dependants(None);
        let expected = fingerprint(&mut copy, features);
        Snapshot {
            format: FORMAT.into(),
            version: VERSION,
            created: time::iso_utc_now(),
            reason: input.reason,
            app,
            context: input.context,
            document: DocumentPart::of(doc),
            history: History::of(doc),
            failure: input.failure,
            errors: object_faults(&copy),
            expected,
            audit: input.audit,
            preferences: input.preferences,
            trace: input.trace,
            privacy: PrivacyNote::default(),
        }
    }

    /// Pretty JSON text, cleaned of personal data ([`privacy::Privacy`]); the number of
    /// replacements is written in `privacy.replacements`.
    pub fn to_json(&self, privacy: &privacy::Privacy) -> Result<String, String> {
        let mut v = serde_json::to_value(self).map_err(|e| e.to_string())?;
        let n = privacy.scrub_json(&mut v);
        if let Some(p) = v.get_mut("privacy") {
            *p = serde_json::json!({"replacements": self.privacy.replacements + n});
        }
        serde_json::to_string_pretty(&v).map_err(|e| e.to_string())
    }

    /// Reads a snapshot (checks the format and the version).
    pub fn from_json(text: &str) -> Result<Snapshot, String> {
        let v: Json = serde_json::from_str(text).map_err(|e| format!("JSON illisible : {e}"))?;
        if v.get("format").and_then(Json::as_str) != Some(FORMAT) {
            return Err(format!("ce fichier n'est pas un instantané ({FORMAT})"));
        }
        let version = v.get("version").and_then(Json::as_u64).unwrap_or(0);
        if version == 0 || version > u64::from(VERSION) {
            return Err(format!(
                "version d'instantané {version} non prise en charge (au plus {VERSION})"
            ));
        }
        serde_json::from_value(v).map_err(|e| format!("instantané incomplet : {e}"))
    }

    /// Writes the cleaned JSON to `path` (atomically: temporary file, then rename).
    pub fn write(&self, path: &std::path::Path, privacy: &privacy::Privacy) -> Result<(), String> {
        let text = self.to_json(privacy)?;
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    /// Reads a snapshot file.
    pub fn read(path: &std::path::Path) -> Result<Snapshot, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        Self::from_json(&text)
    }
}

/// Clears the global shape cache (independent rebuilds of the analysis).
pub fn clear_shape_cache() {
    ShapeCache::global().clear();
}
