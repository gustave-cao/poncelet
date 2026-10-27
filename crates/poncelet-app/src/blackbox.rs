//! Black box and state capture of Poncelet (lot K5, ADR-0030 §2).
//!
//! Conception (français) : la boîte noire garde en mémoire les derniers événements de la
//! session — opérations appliquées (avec leurs paramètres, lus dans l'étape d'annulation),
//! échecs (code ADR-0021 et paramètres), aperçus refusés, objets passés en erreur,
//! annulations, temps de reconstruction notables — et les recopie, nettoyés des données
//! personnelles, dans un fichier borné du dossier de configuration
//! (`poncelet/boite-noire.jsonl`, 256 Kio puis rotation sur un seul fichier ancien) :
//! après un plantage, la trace de la session reste lisible. Sans dossier de
//! configuration (tests, pilote de scénarios, captures d'écran), rien n'est écrit sur
//! le disque par la trace.
//!
//! « Capturer l'état » (Maj+F9, menu ☰) écrit un instantané autoportant
//! ([`poncelet_core::snapshot`]) dans `poncelet/instantanes/` ; la capture automatique
//! (préférence, active par défaut) en écrit un à chaque échec d'opération appliquée,
//! dans `poncelet/instantanes/auto/`, en ne gardant que les [`MAX_AUTO`] derniers.
//! Rien n'est jamais envoyé : l'interface le dit (toast, bloc-notes, préférences).

use gustave_api::{ExecResult, OpError};
use gustave_document::Fault;
use gustave_shell::DocumentHost;
use poncelet_core::snapshot::privacy::Privacy;
use poncelet_core::snapshot::{
    AppInfo, CaptureInput, Failure, Snapshot, SnapshotContext, TraceEvent, time,
};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, VecDeque};
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// Events kept in memory (and copied into a snapshot).
pub const MAX_EVENTS: usize = 400;
/// Size of the trace file before rotation (bytes).
pub const MAX_TRACE_BYTES: u64 = 256 * 1024;
/// Automatic snapshots kept.
pub const MAX_AUTO: usize = 10;
/// Audit entries copied into a snapshot.
pub const MAX_AUDIT: usize = 60;
/// Rebuild time (sum of the evaluation times) worth a trace event, in milliseconds.
pub const SLOW_REBUILD_MS: f64 = 50.0;
/// Workspace key of the automatic capture preference.
pub const AUTO_CAPTURE_KEY: &str = "poncelet.auto_capture";

/// Folder of Poncelet in the configuration folder of the suite.
pub fn config_dir() -> Option<PathBuf> {
    gustave_shell::prefs::Preferences::default_path()
        .and_then(|p| p.parent().map(|d| d.join("poncelet")))
}

/// What the workbench knows of the interface at a capture.
#[derive(Debug, Clone, Default)]
pub struct Situation {
    /// Tool-bar context.
    pub mode: Option<String>,
    /// Active tool.
    pub tool: Option<String>,
    /// Operation of the open dialog.
    pub dialog: Option<String>,
    /// Object edited by the dialog.
    pub editing: Option<String>,
    /// Selected object (name).
    pub selection: Option<String>,
}

/// The black box.
#[derive(Debug)]
pub struct BlackBox {
    events: VecDeque<TraceEvent>,
    /// Trace file (`None`: memory only).
    trace_file: Option<PathBuf>,
    /// Folder of the snapshots (`None`: a folder of the temporary directory).
    snapshot_dir: Option<PathBuf>,
    /// Capture at every failed operation.
    pub auto_capture: bool,
    revision: u64,
    undo_depth: usize,
    /// Successful operation waiting for its undo step (parameters).
    pending_ok: Option<String>,
    /// Failure reported by the worker, to capture at the next frame (host needed).
    pending_failure: Option<(String, Fault)>,
    /// Latest failure (apply or preview), for « Capturer l'état ».
    last_failure: Option<Failure>,
    /// Latest preview failure seen: (operation, code, parameters of the error).
    last_preview: Option<(String, String, String)>,
    /// Objects in error: name → code.
    known_errors: BTreeMap<String, String>,
    started: bool,
}

impl Default for BlackBox {
    fn default() -> Self {
        Self {
            events: VecDeque::new(),
            trace_file: None,
            snapshot_dir: None,
            auto_capture: true,
            revision: 0,
            undo_depth: 0,
            pending_ok: None,
            pending_failure: None,
            last_failure: None,
            last_preview: None,
            known_errors: BTreeMap::new(),
            started: false,
        }
    }
}

impl BlackBox {
    /// Black box writing its trace and snapshots under `dir` (`poncelet` folder of the
    /// configuration).
    pub fn with_dir(dir: &Path) -> BlackBox {
        BlackBox {
            trace_file: Some(dir.join("boite-noire.jsonl")),
            snapshot_dir: Some(dir.join("instantanes")),
            ..BlackBox::default()
        }
    }

    #[cfg(test)]
    /// Black box keeping its trace in memory, writing snapshots in `dir` (tests).
    pub fn with_snapshot_dir(dir: &Path) -> BlackBox {
        BlackBox {
            snapshot_dir: Some(dir.to_path_buf()),
            ..BlackBox::default()
        }
    }

    #[cfg(test)]
    /// Recent events, oldest first.
    pub fn events(&self) -> impl Iterator<Item = &TraceEvent> {
        self.events.iter()
    }

    /// `true` when the snapshots go to a chosen folder (configuration, tests): the
    /// automatic capture only writes there, never in the temporary directory.
    pub fn has_dir(&self) -> bool {
        self.snapshot_dir.is_some()
    }

    /// Folder where « Capturer l'état » writes.
    pub fn snapshot_dir(&self) -> PathBuf {
        self.snapshot_dir
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("poncelet-instantanes"))
    }

    /// Records an event (memory, and the trace file when there is one).
    pub fn push(&mut self, event: TraceEvent) {
        if let Some(path) = &self.trace_file {
            append_trace(path, &event);
        }
        self.events.push_back(event);
        while self.events.len() > MAX_EVENTS {
            self.events.pop_front();
        }
    }

    /// An operation finished on the worker ([`gustave_shell::Workbench::executed`]).
    pub fn executed(&mut self, op: &str, result: &Result<ExecResult, OpError>) {
        match result {
            Ok(r) => {
                match op {
                    "core.history.undo" => self.push(TraceEvent::now("undo")),
                    "core.history.redo" => self.push(TraceEvent::now("redo")),
                    _ => {
                        if let Some(prev) = self.pending_ok.replace(op.to_string()) {
                            // Opération sans étape d'annulation (lecture, export…).
                            self.push(TraceEvent::now("op").with_op(&prev, None));
                        }
                    }
                }
                for (object, fault) in &r.errors {
                    let mut e = TraceEvent::now("warning")
                        .with_op(op, None)
                        .with_fault(fault);
                    if let Some(Json::Object(d)) = e.detail.as_mut() {
                        d.insert("object".into(), Json::String(object.clone()));
                    }
                    self.push(e);
                }
            }
            Err(e) => {
                let fault = e.fault();
                self.push(
                    TraceEvent::now("op_failed")
                        .with_op(op, None)
                        .with_fault(&fault),
                );
                self.last_failure = Some(Failure {
                    op: op.into(),
                    params: Json::Null,
                    phase: "apply".into(),
                    fault: Some(fault.clone()),
                });
                self.pending_failure = Some((op.into(), fault));
            }
        }
    }

    /// Watches the document and the open dialog (each frame).
    pub fn observe(
        &mut self,
        host: &DocumentHost,
        dialog: Option<(&str, Option<&Fault>)>,
        version: &str,
    ) {
        if !self.started {
            self.started = true;
            self.revision = host.revision();
            self.undo_depth = host.doc().undo_depth();
            let mut e = TraceEvent::now("session");
            e.detail = Some(json!({
                "version": version,
                "commit": poncelet_core::snapshot::build_commit(),
                "platform": poncelet_core::snapshot::platform(),
            }));
            self.push(e);
        }
        if host.revision() != self.revision {
            self.revision = host.revision();
            let doc = host.doc();
            let depth = doc.undo_depth();
            if depth > self.undo_depth {
                if let Some(call) = doc.undo_records().last().and_then(|r| r.call.as_ref()) {
                    let mut e = TraceEvent::now("op").with_op(&call.op, Some(call.params.clone()));
                    if !call.created.is_empty() {
                        e.detail = Some(json!({"created": call.created}));
                    }
                    self.push(e);
                    if self.pending_ok.as_deref() == Some(call.op.as_str()) {
                        self.pending_ok = None;
                    }
                }
            }
            self.undo_depth = depth;
            if let Some(prev) = self.pending_ok.take() {
                self.push(TraceEvent::now("op").with_op(&prev, None));
            }
            // Objets passés en erreur (ou dont l'erreur a changé).
            let mut now = BTreeMap::new();
            for (_, name, fault) in host.errors() {
                if self.known_errors.get(&name) != Some(&fault.code) {
                    let mut e = TraceEvent::now("object_error").with_fault(&fault);
                    if let Some(Json::Object(d)) = e.detail.as_mut() {
                        d.insert("object".into(), Json::String(name.clone()));
                    }
                    self.push(e);
                }
                now.insert(name, fault.code);
            }
            self.known_errors = now;
            // Temps de reconstruction : somme des temps d'évaluation du modèle.
            let ms: f64 = doc
                .objects()
                .filter_map(|o| doc.outputs(o.id))
                .filter_map(|out| out.get("eval_ms"))
                .filter_map(|v| match v {
                    gustave_document::Value::Real(r) => Some(*r),
                    gustave_document::Value::Int(i) => Some(*i as f64),
                    _ => None,
                })
                .sum();
            if ms >= SLOW_REBUILD_MS {
                let mut e = TraceEvent::now("rebuild");
                e.ms = Some(ms);
                self.push(e);
            }
        }
        // Aperçu refusé par le dialogue ouvert.
        match dialog {
            Some((op, Some(fault))) => {
                let key = (
                    op.to_string(),
                    fault.code.clone(),
                    serde_json::to_string(&fault.params).unwrap_or_default(),
                );
                if self.last_preview.as_ref() != Some(&key) {
                    self.last_preview = Some(key);
                    self.push(
                        TraceEvent::now("preview_failed")
                            .with_op(op, None)
                            .with_fault(fault),
                    );
                    self.last_failure = Some(Failure {
                        op: op.into(),
                        params: Json::Null,
                        phase: "preview".into(),
                        fault: Some(fault.clone()),
                    });
                }
            }
            _ => self.last_preview = None,
        }
    }

    /// The failure reported since the last frame, if any (taken).
    pub fn take_pending_failure(&mut self) -> Option<(String, Fault)> {
        self.pending_failure.take()
    }

    /// Writes a snapshot of the current state; returns its path.
    pub fn capture(
        &mut self,
        reason: &str,
        host: &DocumentHost,
        situation: &Situation,
        preferences: BTreeMap<String, String>,
    ) -> Result<PathBuf, String> {
        let privacy = Privacy::from_env();
        let audit: Vec<Json> = {
            let all = host.audit();
            let skip = all.len().saturating_sub(MAX_AUDIT);
            all.into_iter()
                .skip(skip)
                .filter_map(|a| serde_json::to_value(a).ok())
                .collect()
        };
        // Paramètres de l'opération échouée : le dernier appel de cette opération dans
        // le journal de la session (aperçu ou application).
        let mut failure = self.last_failure.clone();
        if let Some(f) = failure.as_mut()
            && let Some(a) = audit
                .iter()
                .rev()
                .find(|a| a["op"].as_str() == Some(f.op.as_str()))
        {
            f.params = a["params"].clone();
        }
        // Dialogue ouvert sans échec : l'opération en cours, sans erreur.
        if failure.is_none()
            && let Some(op) = &situation.dialog
        {
            let params = audit
                .iter()
                .rev()
                .find(|a| a["op"].as_str() == Some(op.as_str()))
                .map(|a| a["params"].clone())
                .unwrap_or(Json::Null);
            if !params.is_null() {
                failure = Some(Failure {
                    op: op.clone(),
                    params,
                    phase: "preview".into(),
                    fault: None,
                });
            }
        }
        let document = host
            .path()
            .map(|p| p.display().to_string())
            .or_else(|| Some(host.display_name("Sans titre")));
        let context = SnapshotContext {
            document,
            mode: situation.mode.clone(),
            tool: situation.tool.clone(),
            dialog: situation.dialog.clone(),
            editing: situation.editing.clone(),
            selection: situation.selection.clone(),
            modified: host.is_modified(),
        };
        let mut capture = TraceEvent::now("capture");
        capture.detail = Some(json!({"reason": reason}));
        self.push(capture);
        let snap = Snapshot::capture(
            AppInfo::current("poncelet", env!("CARGO_PKG_VERSION")),
            host.doc(),
            &poncelet_core::features(),
            CaptureInput {
                reason: reason.into(),
                context,
                failure,
                audit,
                preferences,
                trace: self.events.iter().cloned().collect(),
            },
        );
        let dir = if reason == "auto" {
            self.snapshot_dir().join("auto")
        } else {
            self.snapshot_dir()
        };
        let path = unique_path(
            &dir,
            &format!("instantane-{}", time::file_stamp(time::unix_now())),
        );
        snap.write(&path, &privacy)?;
        if reason == "auto" {
            prune(&dir, MAX_AUTO);
        }
        Ok(path)
    }
}

/// `dir/stem.json`, or `dir/stem-2.json`… if taken.
fn unique_path(dir: &Path, stem: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}.json"));
    let mut k = 2;
    while p.exists() {
        p = dir.join(format!("{stem}-{k}.json"));
        k += 1;
    }
    p
}

/// Keeps the `keep` most recent snapshots of `dir` (names sort by date).
fn prune(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = rd
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension().is_some_and(|e| e == "json")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("instantane-"))
        })
        .collect();
    files.sort();
    let extra = files.len().saturating_sub(keep);
    for p in files.into_iter().take(extra) {
        let _ = std::fs::remove_file(p);
    }
}

/// Appends one event to the trace file (cleaned), rotating it past
/// [`MAX_TRACE_BYTES`]. Errors are ignored: the trace never disturbs the session.
fn append_trace(path: &Path, event: &TraceEvent) {
    let Ok(mut v) = serde_json::to_value(event) else {
        return;
    };
    Privacy::from_env().scrub_json(&mut v);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_TRACE_BYTES) {
        let _ = std::fs::rename(path, path.with_extension("1.jsonl"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{v}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_file_is_bounded_and_rotated() {
        let dir = tempfile_dir("trace");
        let path = dir.join("boite-noire.jsonl");
        let big = "x".repeat(4096);
        for _ in 0..80 {
            let mut e = TraceEvent::now("warning");
            e.detail = Some(json!({"message": big}));
            append_trace(&path, &e);
        }
        let len = std::fs::metadata(&path).expect("trace").len();
        assert!(len <= MAX_TRACE_BYTES + 8192, "{len}");
        assert!(path.with_extension("1.jsonl").exists(), "rotated");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn automatic_snapshots_are_pruned() {
        let dir = tempfile_dir("prune");
        for i in 0..14 {
            std::fs::write(dir.join(format!("instantane-2026010{i:02}.json")), "{}")
                .expect("write");
        }
        std::fs::write(dir.join("autre.json"), "{}").expect("write");
        prune(&dir, MAX_AUTO);
        let n = std::fs::read_dir(&dir).expect("dir").count();
        assert_eq!(n, MAX_AUTO + 1);
        assert!(
            !dir.join("instantane-202601000.json").exists(),
            "oldest removed"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    fn tempfile_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "poncelet-k5-{tag}-{}-{}",
            std::process::id(),
            time::unix_now()
        ));
        std::fs::create_dir_all(&d).expect("dir");
        d
    }
}
