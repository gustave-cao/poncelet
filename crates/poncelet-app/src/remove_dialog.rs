//! Confirmation of a deletion (doc 17 E-50, ADR-0019): what deleting features or sketch
//! entities would do to the rest of the part, and the choice between « Delete and
//! rebuild » (default), « Delete the dependants too » and « Cancel ».
//!
//! Conception : supprimer est toujours possible. À l'ouverture, la boîte demande
//! `design.remove.impact` à blanc au fil de calcul (rien n'est modifié, l'interface ne
//! se fige pas : revue doc 19, R-205) : pour chaque objet touché, son sort dans les deux
//! modes (`rebuilt`, `reconnected`, `references_dropped`, `to_repair`, `disabled`,
//! `deleted`…) et pourquoi. Elle les montre côte à côte — « si je reconstruis » / « si je
//! supprime tout » —, rangés par sort, avec la raison courte (détail en infobulle). La
//! validation exécute `design.remove` dans le mode choisi : **une** étape d'annulation,
//! quel que soit le nombre d'objets supprimés, puis un toast résume ce qui a été
//! reconstruit et ce qui est à réparer. Entrée valide le choix par défaut une fois
//! l'impact connu (jamais quand il est en erreur ou en cours de calcul), Échap annule.

use egui::{Key, Modifiers};
use gustave_api::ExecOptions;
use gustave_shell::{DocumentHost, PreviewKind};
use gustave_widgets::controls::{self, Button};
use gustave_widgets::dialog::{Placement, dialog};
use gustave_widgets::{Icon, Msg};
use serde_json::{Value as Json, json};

/// What to delete: features (any objects) or entities of one sketch.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RemoveTarget {
    /// Objects to delete, by name.
    pub features: Vec<String>,
    /// Sketch whose entities are deleted.
    pub sketch: Option<String>,
    /// Entities of `sketch`.
    pub entities: Vec<u32>,
    /// Constraints and dimensions of `sketch` deleted in the same step (revue doc 19,
    /// R-121).
    pub constraints: Vec<u32>,
}

impl RemoveTarget {
    /// Deletion of whole objects.
    pub fn objects(features: Vec<String>) -> Self {
        Self {
            features,
            ..Self::default()
        }
    }

    /// Deletion of entities of a sketch.
    pub fn entities(sketch: &str, entities: Vec<u32>) -> Self {
        Self {
            sketch: Some(sketch.to_string()),
            entities,
            ..Self::default()
        }
    }

    /// Nothing to delete.
    pub fn is_empty(&self) -> bool {
        self.features.is_empty()
            && (self.sketch.is_none() || (self.entities.is_empty() && self.constraints.is_empty()))
    }

    /// Parameters of `design.remove` / `design.remove.impact`.
    pub fn params(&self) -> Json {
        let mut p = json!({});
        match self.features.as_slice() {
            [] => {}
            [one] => p["feature"] = json!(one),
            many => p["features"] = json!(many),
        }
        if let Some(s) = &self.sketch {
            p["sketch"] = json!(s);
            p["entities"] = json!(self.entities);
            if !self.constraints.is_empty() {
                p["constraints"] = json!(self.constraints);
            }
        }
        p
    }

    /// What is deleted, in words (« Fillet1 », « 2 éléments de Esquisse2 »).
    pub fn describe(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        match self.features.len() {
            0 => {}
            1..=3 => parts.push(self.features.join(", ")),
            n => parts.push(Msg::RemoveObjects.fmt(&[&n])),
        }
        if let Some(s) = &self.sketch {
            parts.push(Msg::RemoveEntities.fmt(&[&self.entities.len(), s]));
        }
        parts.join(" + ")
    }
}

/// Choice of the confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoveChoice {
    /// `design.remove`, mode `rebuild` (default).
    Rebuild,
    /// `design.remove`, mode `cascade`.
    Cascade,
    /// Nothing is deleted.
    Cancel,
}

/// Impact of the deletion: being computed on the worker, computed, or failed.
#[derive(Debug, Clone)]
enum Impact {
    /// Requested from the worker (`DocumentHost::request_preview`, request number).
    Pending(u64),
    /// `design.remove.impact` (both modes).
    Ready(Json),
    /// Why it could not be computed.
    Failed(String),
}

/// The open confirmation.
#[derive(Debug, Clone)]
pub struct RemoveDialog {
    /// What is deleted.
    pub target: RemoveTarget,
    impact: Impact,
}

/// Label of an outcome of `design.remove`.
fn outcome_label(outcome: &str) -> &'static str {
    match outcome {
        "rebuilt" => Msg::OutcomeRebuilt,
        "value_inlined" => Msg::OutcomeValueInlined,
        "reconnected" => Msg::OutcomeReconnected,
        "references_dropped" => Msg::OutcomeReferencesDropped,
        "to_repair" => Msg::OutcomeToRepair,
        "disabled" => Msg::OutcomeDisabled,
        _ => Msg::OutcomeDeleted,
    }
    .text()
}

/// The operation computing the impact.
const IMPACT_OP: &str = "design.remove.impact";

impl RemoveDialog {
    /// Opens the confirmation of deleting `target`: the impact (dry run, nothing changes)
    /// is computed on the worker (R-205: the interface does not freeze); read it with
    /// [`RemoveDialog::poll`].
    pub fn new(host: &mut DocumentHost, target: RemoveTarget) -> Self {
        let request = host.request_preview(IMPACT_OP, target.params(), PreviewKind::Interactive);
        Self {
            target,
            impact: Impact::Pending(request),
        }
    }

    /// Takes the impact once the worker computed it. Returns `true` when it arrived.
    pub fn poll(&mut self, host: &DocumentHost) -> bool {
        let Impact::Pending(request) = self.impact else {
            return false;
        };
        let Some(o) = host.preview_outcome() else {
            return false;
        };
        if o.request < request || o.op != IMPACT_OP {
            return false;
        }
        self.impact = match &o.result {
            Ok((r, _)) => Impact::Ready(r.result.clone()),
            Err(e) => Impact::Failed(gustave_shell::doc_view::op_error_text(e)),
        };
        true
    }

    /// Stops computing the impact (the dialog is closed).
    pub fn cancel(&self, host: &mut DocumentHost) {
        if matches!(self.impact, Impact::Pending(_)) {
            host.cancel_preview();
        }
    }

    /// `true` while the impact is being computed.
    pub fn is_computing(&self) -> bool {
        matches!(self.impact, Impact::Pending(_))
    }

    /// Impact of the deletion in `mode` (`rebuild` or `cascade`).
    pub fn report(&self, mode: &str) -> Option<&Json> {
        match &self.impact {
            Impact::Ready(j) => Some(&j[mode]),
            _ => None,
        }
    }

    /// Why the impact could not be computed.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn error(&self) -> Option<&str> {
        match &self.impact {
            Impact::Failed(e) => Some(e),
            _ => None,
        }
    }

    /// Objects deleted too in `cascade` mode, besides the target.
    pub fn cascade_extra(&self) -> Vec<String> {
        let Some(r) = self.report("cascade") else {
            return Vec::new();
        };
        r["removed"]
            .as_array()
            .map(|l| {
                l.iter()
                    .filter_map(Json::as_str)
                    .filter(|n| !self.target.features.iter().any(|f| f == n))
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Runs `design.remove` in the chosen mode (one undo step); its report (`None` for
    /// « Cancel »).
    pub fn apply(
        &self,
        host: &mut DocumentHost,
        choice: RemoveChoice,
    ) -> Result<Option<Json>, String> {
        let mode = match choice {
            RemoveChoice::Rebuild => "rebuild",
            RemoveChoice::Cascade => "cascade",
            RemoveChoice::Cancel => return Ok(None),
        };
        self.cancel(host);
        let mut params = self.target.params();
        params["mode"] = json!(mode);
        host.execute(
            "design.remove",
            params,
            ExecOptions {
                confirmed: true,
                ..ExecOptions::default()
            },
        )
        .map(|r| Some(r.result))
        .map_err(|e| gustave_shell::doc_view::op_error_text(&e))
    }

    /// Toast after the deletion (R-205): what was rebuilt, what needs repair.
    pub fn summary(&self, choice: RemoveChoice, report: &Json) -> String {
        let what = self.target.describe();
        let impacts: Vec<&str> = report["impacts"]
            .as_array()
            .map(|l| l.iter().filter_map(|i| i["outcome"].as_str()).collect())
            .unwrap_or_default();
        let count = |set: &[&str]| impacts.iter().filter(|o| set.contains(o)).count();
        match choice {
            RemoveChoice::Cascade => {
                let removed = report["removed"].as_array().map_or(0, Vec::len);
                Msg::RemoveDoneCascade.fmt(&[&what, &removed])
            }
            _ => Msg::RemoveDone.fmt(&[
                &what,
                &count(&[
                    "rebuilt",
                    "value_inlined",
                    "reconnected",
                    "references_dropped",
                ]),
                &count(&["to_repair"]),
                &count(&["disabled"]),
            ]),
        }
    }

    /// Draws the confirmation; returns the choice once made. Enter chooses « Delete and
    /// rebuild » only once the impact is known (R-205).
    pub fn show(&mut self, ctx: &egui::Context) -> Option<RemoveChoice> {
        let ready = self.report("rebuild").is_some();
        let (enter, esc) = ctx.input_mut(|i| {
            (
                ready && i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        if self.is_computing() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        let extra = self.cascade_extra();
        // R-1148 : avec des dépendantes à supprimer en plus, deux colonnes, chacune avec
        // son bouton ; sinon une seule colonne et un seul bouton.
        let two_columns = matches!(self.impact, Impact::Ready(_)) && !extra.is_empty();
        let rebuild_button = |ui: &mut egui::Ui| {
            Button::new(Msg::RemoveRebuild.text())
                .icon(Icon::Erase)
                .primary()
                .height(28.0)
                .tooltip(Msg::RemoveRebuildHint.text())
                .show(ui)
                .clicked()
        };
        let cascade_button = |ui: &mut egui::Ui| {
            Button::new(&Msg::RemoveCascade.fmt(&[&extra.len()]))
                .danger()
                .height(28.0)
                .tooltip(&Msg::RemoveCascadeHint.fmt(&[&extra.join(", ")]))
                .show(ui)
                .clicked()
        };
        let resp = dialog(ctx, "poncelet-remove", 640.0, Placement::Center, |ui| {
            let mut choice = None;
            ui.horizontal(|ui| {
                Icon::Erase.show(ui, 18.0, ui.visuals().text_color());
                controls::title(ui, &Msg::RemoveTitle.fmt(&[&self.target.describe()]));
            });
            ui.add_space(6.0);
            let palette = gustave_widgets::style::theme(ui.ctx()).palette;
            match &self.impact {
                Impact::Failed(e) => {
                    controls::colored(ui, Msg::RemoveImpactFailed.fmt(&[e]), palette.danger);
                }
                Impact::Pending(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        controls::muted(ui, Msg::RemoveComputing.text());
                    });
                }
                Impact::Ready(j) if two_columns => {
                    // Deux colonnes : ce que fait chaque mode, avec la raison courte, et le
                    // bouton de ce mode dessous. Texte aligné à gauche (une colonne
                    // « justifiée » étirait les espaces entre les mots).
                    let left = egui::Layout::top_down(egui::Align::Min);
                    ui.columns(2, |cols| {
                        cols[0].with_layout(left, |ui| {
                            controls::section_header(ui, Msg::RemoveColRebuild.text());
                            impact_list(ui, &j["rebuild"], "rebuild-impact", &[]);
                            ui.add_space(6.0);
                            if rebuild_button(ui) {
                                choice = Some(RemoveChoice::Rebuild);
                            }
                        });
                        cols[1].with_layout(left, |ui| {
                            controls::section_header(ui, Msg::RemoveColCascade.text());
                            impact_list(ui, &j["cascade"], "cascade-impact", &extra);
                            ui.add_space(6.0);
                            if cascade_button(ui) {
                                choice = Some(RemoveChoice::Cascade);
                            }
                        });
                    });
                }
                Impact::Ready(j) => {
                    controls::section_header(ui, Msg::RemoveColRebuild.text());
                    impact_list(ui, &j["rebuild"], "rebuild-impact", &[]);
                }
            }
            ui.add_space(10.0);
            // Boutons sur une ligne : Annuler à gauche, les deux suppressions à droite.
            ui.horizontal(|ui| {
                if Button::new(Msg::Cancel.text())
                    .ghost()
                    .height(28.0)
                    .show(ui)
                    .clicked()
                {
                    choice = Some(RemoveChoice::Cancel);
                }
                if !two_columns {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if rebuild_button(ui) {
                            choice = Some(RemoveChoice::Rebuild);
                        }
                    });
                }
            });
            controls::muted(
                ui,
                if ready {
                    Msg::RemoveKeys.text()
                } else {
                    Msg::RemoveKeysNoImpact.text()
                },
            );
            choice
        });
        resp.inner
            .or(enter.then_some(RemoveChoice::Rebuild))
            .or((esc || resp.should_close).then_some(RemoveChoice::Cancel))
    }
}

/// Reasons of an impact in the interface language, worded from the coded `reasons` of
/// the core (ADR-0021, R-402): never the English `detail`.
pub fn impact_reasons(impact: &Json) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in impact["reasons"].as_array().into_iter().flatten() {
        let Ok(f) = serde_json::from_value::<gustave_document::Fault>(r.clone()) else {
            continue;
        };
        let t = gustave_shell::doc_view::fault_text(&f);
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// Short reason of an impact (the first reason, cut at 90 characters).
fn short_reason(reason: &str) -> String {
    if reason.chars().count() > 90 {
        format!("{}…", reason.chars().take(90).collect::<String>())
    } else {
        reason.to_string()
    }
}

/// The affected objects of a report, grouped by what happens to them, each with its short
/// reason (the whole detail in a tooltip); `deleted` lists the objects deleted besides
/// the target (cascade).
fn impact_list(ui: &mut egui::Ui, report: &Json, salt: &str, deleted: &[String]) {
    let impacts: Vec<&Json> = report["impacts"]
        .as_array()
        .map(|l| {
            l.iter()
                .filter(|i| !deleted.iter().any(|d| i["name"].as_str() == Some(d)))
                .collect()
        })
        .unwrap_or_default();
    if impacts.is_empty() && deleted.is_empty() {
        controls::muted(ui, Msg::RemoveNoImpact.text());
        return;
    }
    let p = gustave_widgets::style::theme(ui.ctx()).palette;
    let groups: [(Msg, &[&str], gustave_design_tokens::Rgba); 4] = [
        (
            Msg::RemoveGroupRebuilt,
            &[
                "rebuilt",
                "value_inlined",
                "reconnected",
                "references_dropped",
            ],
            p.text,
        ),
        (Msg::RemoveGroupToRepair, &["to_repair"], p.warning),
        (Msg::RemoveGroupDisabled, &["disabled"], p.warning),
        (Msg::RemoveGroupDeleted, &["deleted"], p.danger),
    ];
    egui::ScrollArea::vertical()
        .id_salt(salt)
        .max_height(260.0)
        .show(ui, |ui| {
            if !deleted.is_empty() {
                ui.add_space(4.0);
                controls::label(ui, Msg::RemoveGroupDeleted.fmt(&[&deleted.len()]));
                for name in deleted {
                    controls::colored(ui, format!("• {name}"), p.danger);
                }
            }
            for (title, outcomes, color) in groups {
                let items: Vec<&&Json> = impacts
                    .iter()
                    .filter(|i| outcomes.contains(&i["outcome"].as_str().unwrap_or("")))
                    .collect();
                if items.is_empty() {
                    continue;
                }
                ui.add_space(4.0);
                controls::label(ui, title.fmt(&[&items.len()]));
                for i in items {
                    let name = i["name"].as_str().unwrap_or("?");
                    let outcome = outcome_label(i["outcome"].as_str().unwrap_or(""));
                    let r = controls::colored(ui, format!("• {name} — {outcome}"), color);
                    let reasons = impact_reasons(i);
                    if let Some(first) = reasons.first() {
                        r.on_hover_text(reasons.join("\n"));
                        controls::muted(ui, format!("   {}", short_reason(first)));
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_give_the_parameters_of_the_core() {
        assert_eq!(
            RemoveTarget::objects(vec!["Fillet1".into()]).params(),
            json!({"feature": "Fillet1"})
        );
        assert_eq!(
            RemoveTarget::objects(vec!["A".into(), "B".into()]).params(),
            json!({"features": ["A", "B"]})
        );
        assert_eq!(
            RemoveTarget::entities("Esquisse1", vec![3, 7]).params(),
            json!({"sketch": "Esquisse1", "entities": [3, 7]})
        );
        assert!(RemoveTarget::default().is_empty());
        assert!(RemoveTarget::entities("S", vec![]).is_empty());
    }

    /// Choice made by the dialog in one frame where Enter is pressed.
    fn choice_on_enter(d: &mut RemoveDialog) -> Option<RemoveChoice> {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..egui::RawInput::default()
        };
        let mut choice = None;
        let mut out = ctx.run_ui(input, |ui| choice = d.show(ui.ctx()));
        out.textures_delta.clear();
        choice
    }

    #[test]
    fn enter_deletes_only_once_the_impact_is_known() {
        // R-205 : impact en erreur ou en cours de calcul, Entrée ne supprime rien.
        let target = RemoveTarget::objects(vec!["Plate".into()]);
        let mut failed = RemoveDialog {
            target: target.clone(),
            impact: Impact::Failed("boom".into()),
        };
        assert_eq!(choice_on_enter(&mut failed), None);
        let mut pending = RemoveDialog {
            target: target.clone(),
            impact: Impact::Pending(1),
        };
        assert_eq!(choice_on_enter(&mut pending), None);
        let mut ready = RemoveDialog {
            target,
            impact: Impact::Ready(json!({"rebuild": {"impacts": []}, "cascade": {"removed": []}})),
        };
        assert_eq!(choice_on_enter(&mut ready), Some(RemoveChoice::Rebuild));
    }

    /// Texts painted by the dialog in one frame.
    fn painted(d: &mut RemoveDialog) -> Vec<String> {
        fn walk(shape: &egui::Shape, texts: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => texts.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, texts)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        let mut texts = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                d.show(ui.ctx());
            });
            out.textures_delta.clear();
            texts.clear();
            for c in &out.shapes {
                walk(&c.shape, &mut texts);
            }
        }
        texts
    }

    /// R-1148 : une colonne par mode proposé, chacune avec son bouton ; pas de colonne
    /// « Si je supprime tout » sans bouton.
    #[test]
    fn each_column_of_the_impact_has_its_button() {
        let has = |texts: &[String], t: &str| texts.iter().any(|s| s.contains(t));
        let mut alone = RemoveDialog {
            target: RemoveTarget::objects(vec!["Fillet1".into()]),
            impact: Impact::Ready(
                json!({"rebuild": {"impacts": []}, "cascade": {"removed": ["Fillet1"]}}),
            ),
        };
        let t = painted(&mut alone);
        assert!(has(&t, Msg::RemoveRebuild.text()), "{t:?}");
        assert!(!has(&t, Msg::RemoveColCascade.text()), "{t:?}");
        let mut with_dependants = RemoveDialog {
            target: RemoveTarget::objects(vec!["Plate_sketch".into()]),
            impact: Impact::Ready(json!({
                "rebuild": {"impacts": []},
                "cascade": {"removed": ["Plate_sketch", "Plate"]}
            })),
        };
        let t = painted(&mut with_dependants);
        for m in [
            Msg::RemoveColRebuild.text().to_string(),
            Msg::RemoveColCascade.text().to_string(),
            Msg::RemoveRebuild.text().to_string(),
            Msg::RemoveCascade.fmt(&[&1]),
        ] {
            assert!(has(&t, &m), "{m} in {t:?}");
        }
    }

    #[test]
    fn impact_of_deleting_the_plate_sketch() {
        let mut h = crate::model::tests_support::plate_with_fillet();
        let undo = h.doc().undo_labels().len();
        let mut d = RemoveDialog::new(&mut h, RemoveTarget::objects(vec!["Plate_sketch".into()]));
        // L'impact est calculé par le worker, sans bloquer l'interface (R-205).
        assert!(d.report("rebuild").is_none());
        h.wait_idle();
        assert!(d.poll(&h), "impact delivered");
        assert!(!d.is_computing());
        assert!(d.error().is_none(), "{:?}", d.error());
        let r = d.report("rebuild").expect("rebuild");
        assert!(
            r["impacts"].as_array().is_some_and(|l| !l.is_empty()),
            "{r}"
        );
        // Le calcul à blanc ne change rien.
        assert_eq!(h.doc().undo_labels().len(), undo);
        assert!(h.doc().by_name("Plate_sketch").is_some());
        // « Supprimer aussi les dépendantes » emporte la plaque.
        assert!(d.cascade_extra().contains(&"Plate".to_string()));
        let report = d
            .apply(&mut h, RemoveChoice::Cascade)
            .expect("cascade")
            .expect("report");
        assert!(h.doc().by_name("Plate").is_none());
        let toast = d.summary(RemoveChoice::Cascade, &report);
        assert!(toast.contains("Plate_sketch"), "{toast}");
        assert_eq!(h.doc().undo_labels().len(), undo + 1, "one undo step");
    }
}
