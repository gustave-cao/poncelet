//! Replay of a snapshot and invariant checks (`poncelet-cli analyse`, ADR-0030 §3).
//!
//! Conception (français) : l'analyse ne fait confiance à rien de ce que l'application a
//! calculé ; elle repart des objets. Chaque constat porte un **code stable**
//! (`analyse.…`) — un programme (ou un agent) décide sur le code, jamais sur la phrase —,
//! une gravité et un texte français. Gravités : `anomalie` (un invariant est violé : c'est
//! un défaut du logiciel à corriger), `avertissement` (suspect, à regarder), `info`
//! (constat utile au diagnostic, par exemple une erreur reproduite à l'identique). Le
//! code de sortie de la CLI vaut 1 dès qu'il y a une anomalie.

use super::{Fingerprint, Snapshot, clear_shape_cache, fingerprint, object_faults};
use gustave_document::{Change, Document, ObjectState, Value};
use serde::Serialize;
use serde_json::Value as Json;

/// Stable codes of the findings.
pub mod codes {
    /// The document part cannot be rebuilt (duplicate names, schema too recent…).
    pub const DOCUMENT_INVALID: &str = "analyse.document_invalid";
    /// Undoing then redoing the recorded history does not give the document back.
    pub const HISTORY_INCONSISTENT: &str = "analyse.history_inconsistent";
    /// Two independent rebuilds give different prints.
    pub const REBUILD_NONDETERMINISTIC: &str = "analyse.rebuild_nondeterministic";
    /// The rebuild differs from what the application had computed.
    pub const REBUILD_DIFFERS: &str = "analyse.rebuild_differs_from_capture";
    /// A solid is not closed, not 2-manifold or badly oriented.
    pub const SOLID_INVALID: &str = "analyse.solid_invalid";
    /// A solid has a zero or negative volume.
    pub const VOLUME_NOT_POSITIVE: &str = "analyse.volume_not_positive";
    /// A solid has zero-area triangles.
    pub const DEGENERATE_FACES: &str = "analyse.degenerate_faces";
    /// A body's solid could not be read after the rebuild.
    pub const SOLID_UNREADABLE: &str = "analyse.solid_unreadable";
    /// A sketch did not converge, or its constraints are not met.
    pub const SKETCH_UNSOLVED: &str = "analyse.sketch_unsolved";
    /// A sketch is over-constrained (redundant or conflicting constraints).
    pub const SKETCH_OVER_CONSTRAINED: &str = "analyse.sketch_over_constrained";
    /// An object error of the capture comes back identical.
    pub const ERROR_REPRODUCED: &str = "analyse.error_reproduced";
    /// An object in error at the replay was fine at the capture.
    pub const ERROR_APPEARED: &str = "analyse.error_appeared";
    /// An object in error at the capture is fine at the replay (state not saved?).
    pub const ERROR_VANISHED: &str = "analyse.error_vanished";
    /// An object error carries no specific code (ADR-0021: `generic`).
    pub const ERROR_WITHOUT_CODE: &str = "analyse.error_without_code";
    /// The failed operation fails again with the same code.
    pub const FAILURE_REPRODUCED: &str = "analyse.failure_reproduced";
    /// The failed operation fails again, with another code.
    pub const FAILURE_DIFFERENT: &str = "analyse.failure_different_code";
    /// The failed operation succeeds at the replay.
    pub const FAILURE_NOT_REPRODUCED: &str = "analyse.failure_not_reproduced";
    /// The current operation (not failed) runs at the replay.
    pub const OPERATION_REPLAYED: &str = "analyse.operation_replayed";
    /// The snapshot was written by another version or platform.
    pub const OTHER_BUILD: &str = "analyse.other_build";
}

/// Severity of a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// An invariant is violated: a defect to fix.
    Anomaly,
    /// Suspicious.
    Warning,
    /// Useful to the diagnosis.
    Info,
}

impl Severity {
    /// French label.
    pub fn label(self) -> &'static str {
        match self {
            Severity::Anomaly => "ANOMALIE",
            Severity::Warning => "AVERTISSEMENT",
            Severity::Info => "INFO",
        }
    }
}

/// One finding.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    /// Severity.
    pub severity: Severity,
    /// Stable code ([`codes`]).
    pub code: &'static str,
    /// What was found (French).
    pub text: String,
    /// Details, one per line.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<String>,
}

/// A check that passed (the report lists them: a reader sees what was verified).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Passed {
    /// Check (French).
    pub text: String,
}

/// Result of the analysis.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    /// Header lines (version, document, context).
    pub header: Vec<String>,
    /// Checks that passed.
    pub passed: Vec<Passed>,
    /// Findings, most severe first.
    pub findings: Vec<Finding>,
    /// Print of the replay.
    pub replay: Fingerprint,
    /// Latest events of the black box (readable lines).
    pub trace: Vec<String>,
}

impl Report {
    /// Number of findings of a severity.
    pub fn count(&self, s: Severity) -> usize {
        self.findings.iter().filter(|f| f.severity == s).count()
    }

    /// `true` when a finding has this code.
    pub fn has(&self, code: &str) -> bool {
        self.findings.iter().any(|f| f.code == code)
    }

    /// Exit code of `poncelet-cli analyse`: 1 if any anomaly, else 0.
    pub fn exit_code(&self) -> u8 {
        u8::from(self.count(Severity::Anomaly) > 0)
    }

    /// Readable text report (French).
    pub fn text(&self) -> String {
        let mut s = String::new();
        for h in &self.header {
            s.push_str(h);
            s.push('\n');
        }
        s.push_str("\nVérifications réussies\n");
        if self.passed.is_empty() {
            s.push_str("  (aucune)\n");
        }
        for p in &self.passed {
            s.push_str(&format!("  [ok] {}\n", p.text));
        }
        s.push_str("\nConstats\n");
        if self.findings.is_empty() {
            s.push_str("  aucun : l'état rejoué est conforme.\n");
        }
        for f in &self.findings {
            s.push_str(&format!(
                "  {} {} — {}\n",
                f.severity.label(),
                f.code,
                f.text
            ));
            for d in &f.details {
                s.push_str(&format!("      {d}\n"));
            }
        }
        if !self.trace.is_empty() {
            s.push_str(&format!(
                "\nBoîte noire ({} derniers événements)\n",
                self.trace.len()
            ));
            for t in &self.trace {
                s.push_str(&format!("  {t}\n"));
            }
        }
        let (a, w) = (self.count(Severity::Anomaly), self.count(Severity::Warning));
        s.push_str(&format!(
            "\nVerdict : {a} anomalie{}, {w} avertissement{} — code de sortie {}\n",
            if a > 1 { "s" } else { "" },
            if w > 1 { "s" } else { "" },
            self.exit_code()
        ));
        s
    }
}

/// Number of trace events shown in the report.
pub const TRACE_SHOWN: usize = 25;
/// Largest residual of a solved sketch still counted as « constraints met ».
pub const SKETCH_RESIDUAL_TOLERANCE: f64 = 1e-6;

fn fault_text(f: &gustave_document::Fault) -> String {
    if f.params.is_empty() {
        format!("{} ({})", f.code, f.message)
    } else {
        format!(
            "{} {} ({})",
            f.code,
            serde_json::to_string(&f.params).unwrap_or_default(),
            f.message
        )
    }
}

/// Checks that `change` is consistent with the state it applies to (the recorded `old`
/// values are the current ones): a history whose steps were recorded against another
/// state applies without error but is wrong.
fn precondition(doc: &Document, change: &Change) -> Result<(), String> {
    let obj =
        |id: &gustave_document::ObjectId| doc.get(*id).ok_or_else(|| format!("objet {id} absent"));
    match change {
        Change::InsertObject { object, .. } => {
            if doc.get(object.id).is_some() {
                return Err(format!("« {} » existe déjà", object.name));
            }
        }
        Change::RemoveObject { object, .. } => {
            if obj(&object.id)? != object {
                return Err(format!(
                    "« {} » ne correspond pas à l'objet enregistré",
                    object.name
                ));
            }
        }
        Change::SetProperty { id, key, old, .. } => {
            let o = obj(id)?;
            if o.props.get(key) != old.as_ref() {
                return Err(format!(
                    "« {} ».{key} ne vaut pas la valeur enregistrée",
                    o.name
                ));
            }
        }
        Change::Rename { id, old, .. } => {
            let o = obj(id)?;
            if o.name != *old {
                return Err(format!("« {} » ne s'appelle pas « {old} »", o.name));
            }
        }
        Change::SetInputs { id, old, .. } => {
            let o = obj(id)?;
            if o.inputs != *old {
                return Err(format!("entrées de « {} » différentes", o.name));
            }
        }
        Change::SetSuppressed { id, .. } => {
            obj(id)?;
        }
        Change::SetRollback { old, .. } => {
            if doc.meta.rollback != *old {
                return Err("barre de reprise ailleurs".into());
            }
        }
        Change::MoveObject { id, from, .. } => {
            obj(id)?;
            if doc.objects().position(|o| o.id == *id) != Some(*from) {
                return Err("objet pas à la position enregistrée".into());
            }
        }
    }
    Ok(())
}

/// Applies `change` after checking its precondition.
fn apply_checked(doc: &mut Document, change: &Change) -> Result<(), String> {
    precondition(doc, change)?;
    doc.apply(change).map_err(|e| e.to_string())
}

/// Undoes every recorded step from the snapshot document, then redoes them, and the
/// redo stack forth and back: returns what went wrong.
fn check_history(snap: &Snapshot, current: &Document) -> Result<String, Vec<String>> {
    let mut doc = current.clone();
    let mut problems = Vec::new();
    let undo = &snap.history.undo;
    let redo = &snap.history.redo;
    'undo: for (k, rec) in undo.iter().enumerate().rev() {
        for c in rec.changes.iter().rev() {
            if let Err(e) = apply_checked(&mut doc, &c.inverse()) {
                problems.push(format!("défaire l'étape {} « {} » : {e}", k + 1, rec.label));
                break 'undo;
            }
        }
    }
    if problems.is_empty() {
        'redo: for (k, rec) in undo.iter().enumerate() {
            for c in &rec.changes {
                if let Err(e) = apply_checked(&mut doc, c) {
                    problems.push(format!("refaire l'étape {} « {} » : {e}", k + 1, rec.label));
                    break 'redo;
                }
            }
        }
        if problems.is_empty() && doc != *current {
            problems.push(
                "après avoir tout défait puis tout refait, le document diffère de l'état capturé"
                    .into(),
            );
        }
    }
    if problems.is_empty() {
        let mut fwd = current.clone();
        'fwd: for rec in redo.iter().rev() {
            for c in &rec.changes {
                if let Err(e) = apply_checked(&mut fwd, c) {
                    problems.push(format!("rétablir « {} » : {e}", rec.label));
                    break 'fwd;
                }
            }
        }
    }
    if problems.is_empty() {
        Ok(format!(
            "historique cohérent : {} étape{} défaite{} puis refaite{}, {} à rétablir",
            undo.len(),
            plural(undo.len()),
            plural(undo.len()),
            plural(undo.len()),
            redo.len()
        ))
    } else {
        Err(problems)
    }
}

fn plural(n: usize) -> &'static str {
    if n > 1 { "s" } else { "" }
}

fn sketch_findings(doc: &Document, out: &mut Vec<Finding>, passed: &mut Vec<Passed>) {
    let mut checked = 0;
    for o in doc.objects() {
        let Some(outputs) = doc.outputs(o.id) else {
            continue;
        };
        let Some(Value::Text(status)) = outputs.get("status_code") else {
            continue;
        };
        if !matches!(doc.state(o.id), ObjectState::Ok) {
            continue;
        }
        checked += 1;
        let converged = !matches!(outputs.get("converged"), Some(Value::Bool(false)));
        let residual = match outputs.get("max_residual") {
            Some(Value::Real(r)) => *r,
            _ => 0.0,
        };
        if !converged || !residual.is_finite() || residual > SKETCH_RESIDUAL_TOLERANCE {
            out.push(Finding {
                severity: Severity::Anomaly,
                code: codes::SKETCH_UNSOLVED,
                text: format!(
                    "esquisse « {} » : contraintes non respectées (convergée : {}, résidu {:e})",
                    o.name,
                    if converged { "oui" } else { "non" },
                    residual
                ),
                details: Vec::new(),
            });
        }
        let conflicting = |k: &str| match outputs.get(k) {
            Some(Value::Json(Json::Array(a))) => a.len(),
            _ => 0,
        };
        let (red, conf) = (conflicting("redundant"), conflicting("conflicting"));
        if red + conf > 0 || status == "over_constrained" {
            out.push(Finding {
                severity: Severity::Warning,
                code: codes::SKETCH_OVER_CONSTRAINED,
                text: format!(
                    "esquisse « {} » surcontrainte ({status}) : {red} contrainte(s) redondante(s), {conf} en conflit",
                    o.name
                ),
                details: Vec::new(),
            });
        }
    }
    if checked > 0 {
        passed.push(Passed {
            text: format!(
                "{checked} esquisse(s) examinée(s) (convergence, résidu des contraintes)"
            ),
        });
    }
}

/// Replays `snap` and checks its invariants (see the module documentation).
pub fn analyse(snap: &Snapshot) -> Report {
    let mut header = Vec::new();
    let mut passed = Vec::new();
    let mut findings = Vec::new();
    let commit = snap.app.commit.as_deref().unwrap_or("commit inconnu");
    header.push(format!(
        "Instantané Poncelet {} ({commit}, {}), capturé le {} — raison : {}",
        snap.app.version,
        snap.app.platform,
        super::time::readable(&snap.created),
        reason_text(&snap.reason)
    ));
    let ctx = &snap.context;
    let mut c = Vec::new();
    if let Some(d) = &ctx.document {
        c.push(format!("document {d}"));
    }
    if let Some(m) = &ctx.mode {
        c.push(format!("mode {m}"));
    }
    if let Some(t) = &ctx.tool {
        c.push(format!("outil {t}"));
    }
    if let Some(d) = &ctx.dialog {
        c.push(format!("dialogue {d}"));
    }
    if let Some(e) = &ctx.editing {
        c.push(format!("modifie {e}"));
    }
    if let Some(s) = &ctx.selection {
        c.push(format!("sélection {s}"));
    }
    if ctx.modified {
        c.push("modifications non enregistrées".into());
    }
    if !c.is_empty() {
        header.push(format!("Contexte : {}", c.join(", ")));
    }
    header.push(format!(
        "Document : {} objet(s), {} étape(s) annulable(s), {} à rétablir ; {} erreur(s) d'objet à la capture",
        snap.document.objects.len(),
        snap.history.undo.len(),
        snap.history.redo.len(),
        snap.errors.len()
    ));
    if let Some(f) = &snap.failure {
        header.push(format!(
            "Opération {} : {} {}",
            if f.fault.is_some() {
                "échouée"
            } else {
                "en cours"
            },
            f.op,
            super::shorten(&f.params.to_string(), 240)
        ));
        if let Some(fault) = &f.fault {
            header.push(format!("  erreur ({}) : {}", f.phase, fault_text(fault)));
        }
    }
    if snap.privacy.replacements > 0 {
        header.push(format!(
            "Confidentialité : {} texte(s) nettoyé(s) (dossier personnel, nom d'utilisateur, adresses)",
            snap.privacy.replacements
        ));
    }
    let here = super::AppInfo::current(&snap.app.name, env!("CARGO_PKG_VERSION"));
    if here.version != snap.app.version
        || here.platform != snap.app.platform
        || (here.commit.is_some() && snap.app.commit.is_some() && here.commit != snap.app.commit)
    {
        findings.push(Finding {
            severity: Severity::Info,
            code: codes::OTHER_BUILD,
            text: format!(
                "analysé avec Poncelet {} ({}, {}) : version ou plateforme différente de la capture",
                here.version,
                here.commit.as_deref().unwrap_or("commit inconnu"),
                here.platform
            ),
            details: Vec::new(),
        });
    }
    let same_build = !findings.iter().any(|f| f.code == codes::OTHER_BUILD);

    let trace: Vec<String> = snap
        .trace
        .iter()
        .rev()
        .take(TRACE_SHOWN)
        .rev()
        .map(super::TraceEvent::line)
        .collect();

    let current = match snap.document.document() {
        Ok(d) => d,
        Err(e) => {
            findings.push(Finding {
                severity: Severity::Anomaly,
                code: codes::DOCUMENT_INVALID,
                text: format!("le document de l'instantané ne se reconstruit pas : {e}"),
                details: Vec::new(),
            });
            return finish(header, passed, findings, Fingerprint::default(), trace);
        }
    };

    // 1. Historique d'annulation.
    match check_history(snap, &current) {
        Ok(t) => passed.push(Passed { text: t }),
        Err(problems) => findings.push(Finding {
            severity: Severity::Anomaly,
            code: codes::HISTORY_INCONSISTENT,
            text: "l'historique d'annulation ne redonne pas le document capturé".into(),
            details: problems,
        }),
    }

    // 2. Deux reconstructions indépendantes (cache des formes vidé avant chacune).
    let features = crate::features();
    clear_shape_cache();
    let mut first = current.clone();
    let fp1 = fingerprint(&mut first, &features);
    clear_shape_cache();
    let mut second = snap.document.document().unwrap_or_else(|_| current.clone());
    let fp2 = fingerprint(&mut second, &features);
    let diff = fp1.differences(&fp2);
    if diff.is_empty() {
        passed.push(Passed {
            text: format!(
                "reconstruction déterministe : deux reconstructions, même empreinte ({} corps, {} objets)",
                fp1.bodies.len(),
                fp1.objects.len()
            ),
        });
    } else {
        findings.push(Finding {
            severity: Severity::Anomaly,
            code: codes::REBUILD_NONDETERMINISTIC,
            text: "deux reconstructions du même document donnent des résultats différents".into(),
            details: diff,
        });
    }

    // 3. Comparaison avec ce que l'application avait calculé.
    if !snap.expected.objects.is_empty() || !snap.expected.bodies.is_empty() {
        let diff = snap.expected.differences(&fp1);
        if diff.is_empty() {
            passed.push(Passed {
                text: "le rejeu redonne exactement les corps et états calculés par l'application"
                    .into(),
            });
        } else {
            let renamed = snap.privacy.replacements > 0;
            findings.push(Finding {
                severity: if same_build && !renamed {
                    Severity::Anomaly
                } else {
                    Severity::Warning
                },
                code: codes::REBUILD_DIFFERS,
                text: format!(
                    "le rejeu diffère de l'état calculé par l'application{}",
                    if !same_build {
                        " (autre version ou plateforme)"
                    } else if renamed {
                        " (des textes ont été nettoyés pour la confidentialité)"
                    } else {
                        ""
                    }
                ),
                details: diff,
            });
        }
    }

    // 4. Invariants des solides.
    let mut solids_ok = 0;
    for (name, b) in &fp1.bodies {
        let mut bad = false;
        if !(b.closed && b.manifold && b.oriented) || !b.issues.is_empty() {
            bad = true;
            findings.push(Finding {
                severity: Severity::Anomaly,
                code: codes::SOLID_INVALID,
                text: format!(
                    "corps « {name} » ({}) invalide : fermé {}, variété {}, orienté {}",
                    b.feature,
                    yes(b.closed),
                    yes(b.manifold),
                    yes(b.oriented)
                ),
                details: b.issues.clone(),
            });
        }
        if !(b.volume.is_finite() && b.volume > 0.0) {
            bad = true;
            findings.push(Finding {
                severity: Severity::Anomaly,
                code: codes::VOLUME_NOT_POSITIVE,
                text: format!("corps « {name} » ({}) : volume {} mm³", b.feature, b.volume),
                details: Vec::new(),
            });
        }
        if b.degenerate > 0 {
            bad = true;
            findings.push(Finding {
                severity: Severity::Anomaly,
                code: codes::DEGENERATE_FACES,
                text: format!(
                    "corps « {name} » ({}) : {} triangle(s) dégénéré(s) sur {}",
                    b.feature, b.degenerate, b.triangles
                ),
                details: Vec::new(),
            });
        }
        if !bad {
            solids_ok += 1;
        }
    }
    for (name, why) in &fp1.unreadable {
        findings.push(Finding {
            severity: Severity::Anomaly,
            code: codes::SOLID_UNREADABLE,
            text: format!("corps « {name} » : solide illisible après reconstruction"),
            details: vec![why.clone()],
        });
    }
    if solids_ok > 0 {
        passed.push(Passed {
            text: format!(
                "{solids_ok} solide(s) fermé(s), variété(s), orienté(s), de volume positif, sans triangle dégénéré"
            ),
        });
    }

    // 5. Esquisses.
    sketch_findings(&first, &mut findings, &mut passed);

    // 6. Erreurs des objets : reproduites, apparues, disparues.
    let replayed = object_faults(&first);
    for f in &replayed {
        let before = snap.errors.iter().find(|e| e.name == f.name);
        let (severity, code, text) = match before {
            Some(b) if b.fault.code == f.fault.code => (
                Severity::Info,
                codes::ERROR_REPRODUCED,
                format!(
                    "« {} » ({}) : erreur reproduite à l'identique — {}",
                    f.name,
                    f.kind,
                    fault_text(&f.fault)
                ),
            ),
            Some(b) => (
                Severity::Anomaly,
                codes::ERROR_APPEARED,
                format!(
                    "« {} » ({}) : autre erreur au rejeu — capture {}, rejeu {}",
                    f.name,
                    f.kind,
                    b.fault.code,
                    fault_text(&f.fault)
                ),
            ),
            None if snap.expected.objects.is_empty() => (
                Severity::Info,
                codes::ERROR_REPRODUCED,
                format!(
                    "« {} » ({}) en erreur — {}",
                    f.name,
                    f.kind,
                    fault_text(&f.fault)
                ),
            ),
            None => (
                Severity::Anomaly,
                codes::ERROR_APPEARED,
                format!(
                    "« {} » ({}) : en erreur au rejeu, sans erreur à la capture — {}",
                    f.name,
                    f.kind,
                    fault_text(&f.fault)
                ),
            ),
        };
        findings.push(Finding {
            severity,
            code,
            text,
            details: Vec::new(),
        });
        if f.state == "error" && f.fault.code == gustave_document::codes::GENERIC {
            findings.push(Finding {
                severity: Severity::Warning,
                code: codes::ERROR_WITHOUT_CODE,
                text: format!(
                    "« {} » : erreur sans code stable (ADR-0021), l'interface ne peut pas l'expliquer",
                    f.name
                ),
                details: Vec::new(),
            });
        }
    }
    for e in &snap.errors {
        if !replayed.iter().any(|f| f.name == e.name) {
            findings.push(Finding {
                severity: Severity::Anomaly,
                code: codes::ERROR_VANISHED,
                text: format!(
                    "« {} » : en erreur à la capture ({}), sans erreur au rejeu — l'erreur dépend d'un état non enregistré",
                    e.name, e.fault.code
                ),
                details: Vec::new(),
            });
        }
    }

    // 7. Rejeu de l'opération échouée (ou en cours), à blanc.
    if let Some(f) = &snap.failure {
        let registry = crate::registry();
        let mut session = crate::session(first.clone(), "analyse");
        let outcome = registry.preview(&mut session, &f.op, f.params.clone());
        match (&f.fault, outcome) {
            (Some(expected), Err(e)) => {
                let got = e.fault();
                if got.code == expected.code {
                    findings.push(Finding {
                        severity: Severity::Info,
                        code: codes::FAILURE_REPRODUCED,
                        text: format!(
                            "{} échoue au rejeu avec le même code — {}",
                            f.op,
                            fault_text(&got)
                        ),
                        details: Vec::new(),
                    });
                } else {
                    findings.push(Finding {
                        severity: Severity::Anomaly,
                        code: codes::FAILURE_DIFFERENT,
                        text: format!(
                            "{} échoue au rejeu avec un autre code : capture {}, rejeu {}",
                            f.op,
                            expected.code,
                            fault_text(&got)
                        ),
                        details: Vec::new(),
                    });
                }
            }
            (Some(expected), Ok(_)) => findings.push(Finding {
                severity: Severity::Anomaly,
                code: codes::FAILURE_NOT_REPRODUCED,
                text: format!(
                    "{} réussit au rejeu alors qu'il avait échoué ({}) — l'échec dépend d'un état non enregistré",
                    f.op, expected.code
                ),
                details: Vec::new(),
            }),
            (None, Ok(_)) => passed.push(Passed {
                text: format!("l'opération en cours ({}) s'exécute à blanc au rejeu", f.op),
            }),
            (None, Err(e)) => findings.push(Finding {
                severity: Severity::Info,
                code: codes::OPERATION_REPLAYED,
                text: format!(
                    "l'opération en cours ({}) échoue à blanc au rejeu — {}",
                    f.op,
                    fault_text(&e.fault())
                ),
                details: Vec::new(),
            }),
        }
    }

    finish(header, passed, findings, fp1, trace)
}

fn yes(b: bool) -> &'static str {
    if b { "oui" } else { "non" }
}

fn reason_text(reason: &str) -> &str {
    match reason {
        "manual" => "capture demandée",
        "auto" => "échec d'opération (capture automatique)",
        "note" => "jointe à une note du bloc-notes",
        "cli" => "ligne de commande",
        other => other,
    }
}

fn finish(
    header: Vec<String>,
    passed: Vec<Passed>,
    mut findings: Vec<Finding>,
    replay: Fingerprint,
    trace: Vec<String>,
) -> Report {
    findings.sort_by_key(|f| f.severity);
    Report {
        header,
        passed,
        findings,
        replay,
        trace,
    }
}
