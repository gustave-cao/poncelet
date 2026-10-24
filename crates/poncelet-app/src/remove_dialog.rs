//! Confirmation of a deletion (doc 17 E-50, ADR-0019): what deleting features or sketch
//! entities would do to the rest of the part, and the choice between « Delete and
//! rebuild » (default), « Delete the dependants too » and « Cancel ».
//!
//! Conception : supprimer est toujours possible. À l'ouverture, la boîte calcule
//! `design.remove.impact` à blanc (rien n'est modifié) : pour chaque objet touché, son
//! sort dans les deux modes (`rebuilt`, `reconnected`, `references_dropped`,
//! `to_repair`, `disabled`, `deleted`…) et pourquoi. Elle les range par sort, en langage
//! métier ; la raison détaillée du cœur est en infobulle. La validation exécute
//! `design.remove` dans le mode choisi : **une** étape d'annulation, quel que soit le
//! nombre d'objets supprimés. Entrée valide le choix par défaut, Échap annule.

use egui::{Key, Modifiers};
use gustave_api::ExecOptions;
use gustave_shell::DocumentHost;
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

/// The open confirmation.
#[derive(Debug, Clone)]
pub struct RemoveDialog {
    /// What is deleted.
    pub target: RemoveTarget,
    /// `design.remove.impact` (both modes), or why it failed.
    impact: Result<Json, String>,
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

impl RemoveDialog {
    /// Opens the confirmation of deleting `target`: computes the impact (dry run, nothing
    /// changes).
    pub fn new(host: &mut DocumentHost, target: RemoveTarget) -> Self {
        let impact = host
            .execute(
                "design.remove.impact",
                target.params(),
                ExecOptions {
                    dry_run: true,
                    ..ExecOptions::default()
                },
            )
            .map(|r| r.result)
            .map_err(|e| e.to_string());
        Self { target, impact }
    }

    /// Impact of the deletion in `mode` (`rebuild` or `cascade`).
    pub fn report(&self, mode: &str) -> Option<&Json> {
        self.impact.as_ref().ok().map(|j| &j[mode])
    }

    /// Why the impact could not be computed.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn error(&self) -> Option<&str> {
        self.impact.as_ref().err().map(String::as_str)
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

    /// Runs `design.remove` in the chosen mode (one undo step).
    pub fn apply(&self, host: &mut DocumentHost, choice: RemoveChoice) -> Result<(), String> {
        let mode = match choice {
            RemoveChoice::Rebuild => "rebuild",
            RemoveChoice::Cascade => "cascade",
            RemoveChoice::Cancel => return Ok(()),
        };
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
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    /// Draws the confirmation; returns the choice once made.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<RemoveChoice> {
        let (enter, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        let extra = self.cascade_extra();
        let resp = dialog(ctx, "poncelet-remove", 480.0, Placement::Center, |ui| {
            let mut choice = None;
            ui.horizontal(|ui| {
                Icon::Erase.show(ui, 18.0, ui.visuals().text_color());
                controls::title(ui, &Msg::RemoveTitle.fmt(&[&self.target.describe()]));
            });
            ui.add_space(6.0);
            match (&self.impact, self.report("rebuild")) {
                (Err(e), _) => {
                    controls::colored(
                        ui,
                        Msg::RemoveImpactFailed.fmt(&[e]),
                        gustave_widgets::style::theme(ui.ctx()).palette.danger,
                    );
                }
                (Ok(_), Some(r)) => impact_list(ui, r),
                _ => {}
            }
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if Button::new(Msg::RemoveRebuild.text())
                    .icon(Icon::Erase)
                    .primary()
                    .height(28.0)
                    .tooltip(Msg::RemoveRebuildHint.text())
                    .show(ui)
                    .clicked()
                {
                    choice = Some(RemoveChoice::Rebuild);
                }
                if !extra.is_empty()
                    && Button::new(&Msg::RemoveCascade.fmt(&[&extra.len()]))
                        .danger()
                        .height(28.0)
                        .tooltip(&Msg::RemoveCascadeHint.fmt(&[&extra.join(", ")]))
                        .show(ui)
                        .clicked()
                {
                    choice = Some(RemoveChoice::Cascade);
                }
                if Button::new(Msg::Cancel.text())
                    .ghost()
                    .height(28.0)
                    .show(ui)
                    .clicked()
                {
                    choice = Some(RemoveChoice::Cancel);
                }
            });
            controls::muted(ui, Msg::RemoveKeys.text());
            choice
        });
        resp.inner
            .or(enter.then_some(RemoveChoice::Rebuild))
            .or((esc || resp.should_close).then_some(RemoveChoice::Cancel))
    }
}

/// The affected objects of a report, grouped by what happens to them.
fn impact_list(ui: &mut egui::Ui, report: &Json) {
    let impacts: Vec<&Json> = report["impacts"]
        .as_array()
        .map(|l| l.iter().collect())
        .unwrap_or_default();
    if impacts.is_empty() {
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
        .max_height(260.0)
        .show(ui, |ui| {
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
                    if let Some(d) = i["detail"].as_str().filter(|d| !d.is_empty()) {
                        r.on_hover_text(d);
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

    #[test]
    fn impact_of_deleting_the_plate_sketch() {
        let mut h = crate::model::tests_support::plate_with_fillet();
        let undo = h.doc().undo_labels().len();
        let d = RemoveDialog::new(&mut h, RemoveTarget::objects(vec!["Plate_sketch".into()]));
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
        d.apply(&mut h, RemoveChoice::Cascade).expect("cascade");
        assert!(h.doc().by_name("Plate").is_none());
        assert_eq!(h.doc().undo_labels().len(), undo + 1, "one undo step");
    }
}
