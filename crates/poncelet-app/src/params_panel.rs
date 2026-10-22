//! Parameter table of Poncelet (tab « Paramètres » of the tree panel): every
//! `core.parameter` with its name, expression, unit, evaluated value and error, editable
//! in place.
//!
//! Chaque modification est **une** opération, donc une étape d'annulation : expression
//! ou unité → `core.parameter.set`, nom → `core.object.rename`, ajout →
//! `core.parameter.set` d'un nom libre, suppression → dialogue de `core.object.delete`
//! (confirmation, refus nommant les objets qui utilisent le paramètre).

use egui::Ui;
use gustave_document::{Document, EvalContext, ObjectId, ObjectState, Value};
use gustave_shell::doc_view::value_text;
use gustave_widgets::Msg;
use gustave_widgets::controls::{self, Button};
use gustave_widgets::expr_field::{ExprField, ParsedInput};
use serde_json::{Value as Json, json};

/// A parameter as listed in the table.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamEntry {
    /// Object id.
    pub id: ObjectId,
    /// Name.
    pub name: String,
    /// Expression (source text).
    pub expression: String,
    /// Expected unit (empty: none).
    pub unit: String,
    /// Evaluated value.
    pub value: String,
    /// Error of the parameter, if any.
    pub error: Option<String>,
    /// Number of objects using it.
    pub users: usize,
}

/// Parameters of a document, in document order.
pub fn param_entries(doc: &Document) -> Vec<ParamEntry> {
    doc.objects()
        .filter(|o| o.kind == "core.parameter")
        .map(|o| ParamEntry {
            id: o.id,
            name: o.name.clone(),
            expression: match o.props.get("value") {
                Some(Value::Expr(e)) | Some(Value::Text(e)) => e.clone(),
                Some(v) => value_text(v),
                None => String::new(),
            },
            unit: match o.props.get("unit") {
                Some(Value::Text(u)) => u.clone(),
                _ => String::new(),
            },
            value: doc
                .outputs(o.id)
                .and_then(|out| out.get("value"))
                .map(value_text)
                .unwrap_or_default(),
            error: match doc.state(o.id) {
                ObjectState::Error(m) | ObjectState::Blocked(m) => Some(m),
                _ => None,
            },
            users: doc.dependants(o.id).len(),
        })
        .collect()
}

/// An edit of the table, turned into an operation by the workbench.
#[derive(Debug, Clone, PartialEq)]
pub enum ParamEdit {
    /// `core.parameter.set` (expression and unit).
    Set {
        /// Parameter name.
        name: String,
        /// Expression.
        value: String,
        /// Unit (`None`: none).
        unit: Option<String>,
    },
    /// `core.object.rename`.
    Rename {
        /// Current name.
        from: String,
        /// New name.
        to: String,
    },
    /// Delete (confirmation dialog).
    Delete(String),
}

impl ParamEdit {
    /// Operation and parameters of the edit.
    pub fn request(&self) -> (&'static str, Json) {
        match self {
            ParamEdit::Set { name, value, unit } => (
                "core.parameter.set",
                match unit {
                    Some(u) => json!({"name": name, "value": value, "unit": u}),
                    None => json!({"name": name, "value": value}),
                },
            ),
            ParamEdit::Rename { from, to } => {
                ("core.object.rename", json!({"object": from, "name": to}))
            }
            ParamEdit::Delete(name) => ("core.object.delete", json!({"object": name})),
        }
    }
}

/// A free parameter name (`p1`, `p2`…).
pub fn free_name(doc: &Document) -> String {
    (1..)
        .map(|i| format!("p{i}"))
        .find(|n| doc.by_name(n).is_none())
        .unwrap_or_else(|| "p".into())
}

/// State of the table (name edit buffers).
#[derive(Debug, Clone, Default)]
pub struct ParamTable {
    names: std::collections::HashMap<ObjectId, String>,
    units: std::collections::HashMap<ObjectId, String>,
}

impl ParamTable {
    /// Draws the table; returns the edits made this frame.
    pub fn show(&mut self, ui: &mut Ui, doc: &Document) -> Vec<ParamEdit> {
        let mut edits = Vec::new();
        let entries = param_entries(doc);
        egui::ScrollArea::vertical()
            .id_salt("poncelet-params")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                if entries.is_empty() {
                    controls::muted(ui, Msg::ParamEmpty.text());
                }
                for e in &entries {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(8, 0))
                        .show(ui, |ui| {
                            ui.push_id(e.id, |ui| self.entry(ui, doc, e, &mut edits));
                        });
                    ui.add_space(2.0);
                }
                ui.add_space(4.0);
                if Button::new(Msg::ParamAdd.text())
                    .icon(gustave_widgets::Icon::Plus)
                    .height(26.0)
                    .show(ui)
                    .clicked()
                {
                    edits.push(ParamEdit::Set {
                        name: free_name(doc),
                        value: "10 mm".into(),
                        unit: Some("mm".into()),
                    });
                }
            });
        edits
    }

    fn entry(&mut self, ui: &mut Ui, doc: &Document, e: &ParamEntry, edits: &mut Vec<ParamEdit>) {
        controls::card(ui, |ui| {
            ui.horizontal(|ui| {
                let name = self.names.entry(e.id).or_insert_with(|| e.name.clone());
                if !ui.memory(|m| m.has_focus(ui.scope_id().with("name"))) && *name != e.name {
                    // Renommé ailleurs (annulation…) : on suit le document.
                    *name = e.name.clone();
                }
                let w = (ui.available_width() - 100.0).max(60.0);
                let r = ui.add(
                    egui::TextEdit::singleline(name)
                        .id(ui.scope_id().with("name"))
                        .desired_width(w)
                        .hint_text(Msg::ParamName.text()),
                );
                if r.lost_focus() && name.trim() != e.name && !name.trim().is_empty() {
                    edits.push(ParamEdit::Rename {
                        from: e.name.clone(),
                        to: name.trim().to_string(),
                    });
                }
                let unit = self.units.entry(e.id).or_insert_with(|| e.unit.clone());
                if !ui.memory(|m| m.has_focus(ui.scope_id().with("unit"))) && *unit != e.unit {
                    *unit = e.unit.clone();
                }
                let r = ui
                    .add(
                        egui::TextEdit::singleline(unit)
                            .id(ui.scope_id().with("unit"))
                            .desired_width(40.0)
                            .hint_text(Msg::ParamUnit.text()),
                    )
                    .on_hover_text(Msg::ParamUnit.text());
                if r.lost_focus() && unit.trim() != e.unit {
                    let u = unit.trim();
                    edits.push(ParamEdit::Set {
                        name: e.name.clone(),
                        value: e.expression.clone(),
                        unit: (!u.is_empty()).then(|| u.to_string()),
                    });
                }
                if Button::new("×")
                    .ghost()
                    .height(22.0)
                    .tooltip(Msg::ParamDelete.text())
                    .show(ui)
                    .clicked()
                {
                    edits.push(ParamEdit::Delete(e.name.clone()));
                }
            });
            let eval = |p: &ParsedInput| -> Result<String, String> {
                let text = match p {
                    ParsedInput::Number(n) => return Ok(format!("{n}")),
                    ParsedInput::Quantity(q) => return Ok(q.to_string()),
                    ParsedInput::Expression(e) => e.clone(),
                    _ => return Err(String::new()),
                };
                EvalContext::evaluate_in(doc, &text).map(|q| q.to_string())
            };
            let r = ExprField::new(("param", e.id), &e.expression)
                .evaluator(&eval)
                .hide_value()
                .show(ui);
            if let Some(v) = r.committed {
                edits.push(ParamEdit::Set {
                    name: e.name.clone(),
                    value: v,
                    unit: (!e.unit.is_empty()).then(|| e.unit.clone()),
                });
            }
            ui.horizontal_wrapped(|ui| {
                match &e.error {
                    Some(m) => {
                        controls::colored(
                            ui,
                            m,
                            gustave_widgets::style::theme(ui.ctx()).palette.danger,
                        );
                    }
                    None => {
                        controls::mono(ui, format!("= {}", e.value));
                    }
                }
                if e.users > 0 {
                    controls::muted(ui, Msg::ParamUsedBy.fmt(&[&e.users]));
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_and_requests() {
        let h = crate::demo::demo_host();
        let e = param_entries(h.doc());
        let hauteur = e.iter().find(|p| p.name == "hauteur").expect("hauteur");
        assert_eq!(hauteur.expression, "largeur / 2");
        assert_eq!(hauteur.unit, "mm");
        assert!(hauteur.value.contains("40"), "{}", hauteur.value);
        assert!(hauteur.users >= 1);
        assert!(hauteur.error.is_none());
        assert_eq!(free_name(h.doc()), "p1");
        let (op, p) = ParamEdit::Set {
            name: "a".into(),
            value: "2 mm".into(),
            unit: None,
        }
        .request();
        assert_eq!(
            (op, p),
            ("core.parameter.set", json!({"name": "a", "value": "2 mm"}))
        );
        assert_eq!(
            ParamEdit::Delete("a".into()).request().0,
            "core.object.delete"
        );
    }
}
