//! Parameter table of Poncelet (doc 17 E-22): every `core.parameter` with its name,
//! expression, evaluated value and unit, comment and the objects that use it, editable
//! in place — as a compact list in the « Paramètres » tab of the tree panel and as a
//! real table in a wide window (tool-bar button « Paramètres »).
//!
//! Chaque modification est **une** opération, donc une étape d'annulation : expression
//! ou unité → `core.parameter.set`, nom → `core.object.rename` (les expressions qui le
//! citent sont réécrites par le cœur), commentaire → `core.property.set` (clé
//! `comment`), ajout → `core.parameter.set` d'un nom libre, suppression → dialogue de
//! `core.object.delete`. Les erreurs sont dites en clair avant d'envoyer quoi que ce
//! soit : nom invalide ou déjà pris, expression incorrecte, suppression d'un paramètre
//! encore utilisé (avec la liste des utilisateurs).
//!
//! « Utilisé par » vient de [`parameter_users`], une seule fonction facile à remplacer
//! par une requête du cœur (chantier C) : index inverse des dépendances du document,
//! complété par les expressions qui citent le nom.

use egui::Ui;
use gustave_document::{Document, EvalContext, ObjectId, ObjectState, Value};
use gustave_shell::doc_view::value_text;
use gustave_widgets::Msg;
use gustave_widgets::controls::{self, Button};
use gustave_widgets::expr_field::ParsedInput;
use gustave_widgets::value_field::{ParamInfo, ValueField, identifiers};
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
    /// Comment.
    pub comment: String,
    /// Names of the objects using it.
    pub users: Vec<String>,
}

/// Objects that use the parameter `id`, by name, in document order: the document's
/// reverse dependency index, plus every object whose expressions name the parameter.
///
/// Point d'accroche du chantier C : à remplacer par une requête du cœur quand elle
/// existera (même signature).
pub fn parameter_users(doc: &Document, id: ObjectId) -> Vec<String> {
    let Some(p) = doc.get(id) else {
        return Vec::new();
    };
    let deps = doc.dependants(id);
    doc.objects()
        .filter(|o| o.id != id)
        .filter(|o| {
            deps.contains(&o.id)
                || o.props.values().any(|v| match v {
                    Value::Expr(e) => identifiers(e).contains(&p.name.as_str()),
                    _ => false,
                })
        })
        .map(|o| o.name.clone())
        .collect()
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
            comment: match o.props.get("comment") {
                Some(Value::Text(c)) => c.clone(),
                _ => String::new(),
            },
            users: parameter_users(doc, o.id),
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
    /// Comment (`core.property.set`, key `comment`; empty: removed).
    Comment {
        /// Parameter name.
        name: String,
        /// Comment text.
        text: String,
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
            ParamEdit::Comment { name, text } if text.trim().is_empty() => (
                "core.property.remove",
                json!({"object": name, "key": "comment"}),
            ),
            ParamEdit::Comment { name, text } => (
                "core.property.set",
                json!({"object": name, "key": "comment", "value": {"text": text.trim()}}),
            ),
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

/// Why `to` cannot rename the parameter `from` (clear message), if it cannot.
pub fn rename_error(doc: &Document, from: &str, to: &str) -> Option<String> {
    let to = to.trim();
    let mut chars = to.chars();
    let valid = chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_');
    if !valid {
        return Some(Msg::ParamNameInvalid.text().to_string());
    }
    if to != from && doc.by_name(to).is_some() {
        return Some(Msg::ParamNameTaken.fmt(&[&to]));
    }
    None
}

/// Why the expression is wrong (clear message), if it is.
pub fn expression_error(doc: &Document, text: &str) -> Option<String> {
    if text.trim().is_empty() {
        return Some(Msg::ParamExprError.fmt(&[&"—"]));
    }
    EvalContext::evaluate_in(doc, text)
        .err()
        .map(|e| Msg::ParamExprError.fmt(&[&e]))
}

/// State of the table (edit buffers and pending errors).
#[derive(Debug, Clone, Default)]
pub struct ParamTable {
    names: std::collections::HashMap<ObjectId, String>,
    units: std::collections::HashMap<ObjectId, String>,
    comments: std::collections::HashMap<ObjectId, String>,
    /// Last refused edit of a row (clear message).
    errors: std::collections::HashMap<ObjectId, String>,
    /// The wide table window is open.
    pub window: bool,
}

const COL_NAME: f32 = 120.0;
const COL_EXPR: f32 = 210.0;
const COL_COMMENT: f32 = 170.0;

/// Where a row is drawn (the widget ids of the list and of the table differ).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum View {
    List,
    Table,
}

impl ParamTable {
    /// Draws the compact list (tree panel tab); returns the edits made this frame.
    pub fn show(&mut self, ui: &mut Ui, doc: &Document) -> Vec<ParamEdit> {
        let mut edits = Vec::new();
        let entries = param_entries(doc);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            if Button::new(Msg::ParamTableTitle.text())
                .icon(gustave_widgets::Icon::Parameter)
                .ghost()
                .height(24.0)
                .tooltip(Msg::TipParams.text())
                .show(ui)
                .clicked()
            {
                self.window = true;
            }
        });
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
                        .show(ui, |ui| self.card(ui, doc, e, &mut edits));
                    ui.add_space(2.0);
                }
                ui.add_space(4.0);
                if Button::new(Msg::ParamAdd.text())
                    .icon(gustave_widgets::Icon::Plus)
                    .height(26.0)
                    .show(ui)
                    .clicked()
                {
                    edits.push(add(doc));
                }
            });
        edits
    }

    /// Draws the wide table window when open (doc 17 E-22); returns the edits.
    pub fn show_window(&mut self, ctx: &egui::Context, doc: &Document) -> Vec<ParamEdit> {
        let mut edits = Vec::new();
        if !self.window {
            return edits;
        }
        let mut open = true;
        let entries = param_entries(doc);
        egui::Window::new(Msg::ParamTableTitle.text())
            .id(egui::Id::unique("poncelet-param-table"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(900.0)
            .default_pos(ctx.content_rect().center() - egui::vec2(450.0, 220.0))
            .show(ctx, |ui| {
                let p = gustave_widgets::style::theme(ui.ctx()).palette;
                let header = |ui: &mut Ui, text: &str| {
                    ui.label(
                        egui::RichText::new(text)
                            .strong()
                            .color(p.text_muted.to_egui()),
                    );
                };
                egui::ScrollArea::vertical()
                    .id_salt("poncelet-param-table-rows")
                    .max_height(420.0)
                    .show(ui, |ui| {
                        egui::Grid::new("poncelet-param-grid")
                            .num_columns(7)
                            .striped(true)
                            .spacing([10.0, 6.0])
                            .show(ui, |ui| {
                                header(ui, Msg::ParamColName.text());
                                header(ui, Msg::ParamColExpr.text());
                                header(ui, Msg::ParamColValue.text());
                                header(ui, Msg::ParamUnit.text());
                                header(ui, Msg::ParamColComment.text());
                                header(ui, Msg::ParamColUsedBy.text());
                                ui.label("");
                                ui.end_row();
                                for e in &entries {
                                    self.row(ui, doc, e, &mut edits);
                                }
                            });
                        if entries.is_empty() {
                            controls::muted(ui, Msg::ParamEmpty.text());
                        }
                    });
                controls::separator(ui);
                if Button::new(Msg::ParamAdd.text())
                    .icon(gustave_widgets::Icon::Plus)
                    .height(26.0)
                    .show(ui)
                    .clicked()
                {
                    edits.push(add(doc));
                }
            });
        if !open {
            self.window = false;
        }
        edits
    }

    /// Name field with validation; returns the rename edit when accepted.
    fn name_field(
        &mut self,
        ui: &mut Ui,
        doc: &Document,
        e: &ParamEntry,
        w: f32,
        view: View,
    ) -> Option<ParamEdit> {
        let id = egui::Id::unique(("param-name", view, e.id));
        let name = self.names.entry(e.id).or_insert_with(|| e.name.clone());
        if !ui.memory(|m| m.has_focus(id)) && *name != e.name {
            // Renommé ailleurs (annulation…) : on suit le document.
            *name = e.name.clone();
        }
        let r = ui.add_sized(
            [w, 22.0],
            egui::TextEdit::singleline(name)
                .id(id)
                .desired_width(w)
                .font(egui::FontId::monospace(
                    gustave_design_tokens::typography::MONO,
                ))
                .hint_text(Msg::ParamName.text()),
        );
        if r.lost_focus() && name.trim() != e.name {
            let to = name.trim().to_string();
            match rename_error(doc, &e.name, &to) {
                Some(err) => {
                    self.errors.insert(e.id, err);
                    *name = e.name.clone();
                }
                None => {
                    self.errors.remove(&e.id);
                    return Some(ParamEdit::Rename {
                        from: e.name.clone(),
                        to,
                    });
                }
            }
        }
        None
    }

    /// Expression field (completion of the other parameters); returns the edit.
    fn expr_field(
        &mut self,
        ui: &mut Ui,
        doc: &Document,
        e: &ParamEntry,
        w: f32,
        view: View,
    ) -> Option<ParamEdit> {
        let others: Vec<ParamInfo> = param_entries(doc)
            .into_iter()
            .filter(|p| p.id != e.id)
            .map(|p| ParamInfo {
                name: p.name,
                value: p.value,
            })
            .collect();
        let eval = |p: &ParsedInput| -> Result<String, String> {
            let text = match p {
                ParsedInput::Number(n) => return Ok(format!("{n}")),
                ParsedInput::Quantity(q) => return Ok(q.to_string()),
                ParsedInput::Expression(e) => e.clone(),
                _ => return Err(String::new()),
            };
            EvalContext::evaluate_in(doc, &text).map(|q| q.to_string())
        };
        let mut field = ValueField::new(("param", view, e.id), &e.expression)
            .params(&others)
            .evaluator(&eval)
            .width(w);
        if view == View::Table {
            field = field.hide_value();
        }
        let v = field.show(ui).committed?;
        if v.trim() == e.expression {
            return None;
        }
        match expression_error(doc, &v) {
            Some(err) => {
                self.errors.insert(e.id, err);
                None
            }
            None => {
                self.errors.remove(&e.id);
                Some(ParamEdit::Set {
                    name: e.name.clone(),
                    value: v.trim().to_string(),
                    unit: (!e.unit.is_empty()).then(|| e.unit.clone()),
                })
            }
        }
    }

    fn comment_field(&mut self, ui: &mut Ui, e: &ParamEntry, w: f32) -> Option<ParamEdit> {
        let id = egui::Id::unique(("param-comment", e.id));
        let text = self
            .comments
            .entry(e.id)
            .or_insert_with(|| e.comment.clone());
        if !ui.memory(|m| m.has_focus(id)) && *text != e.comment {
            *text = e.comment.clone();
        }
        let r = ui.add_sized(
            [w, 22.0],
            egui::TextEdit::singleline(text)
                .id(id)
                .desired_width(w)
                .hint_text(Msg::ParamColComment.text()),
        );
        (r.lost_focus() && text.trim() != e.comment).then(|| ParamEdit::Comment {
            name: e.name.clone(),
            text: text.trim().to_string(),
        })
    }

    fn unit_field(&mut self, ui: &mut Ui, e: &ParamEntry, view: View) -> Option<ParamEdit> {
        let id = egui::Id::unique(("param-unit", view, e.id));
        let unit = self.units.entry(e.id).or_insert_with(|| e.unit.clone());
        if !ui.memory(|m| m.has_focus(id)) && *unit != e.unit {
            *unit = e.unit.clone();
        }
        let r = ui
            .add_sized(
                [44.0, 22.0],
                egui::TextEdit::singleline(unit)
                    .id(id)
                    .desired_width(44.0)
                    .hint_text(Msg::ParamUnit.text()),
            )
            .on_hover_text(Msg::ParamUnit.text());
        (r.lost_focus() && unit.trim() != e.unit).then(|| {
            let u = unit.trim();
            ParamEdit::Set {
                name: e.name.clone(),
                value: e.expression.clone(),
                unit: (!u.is_empty()).then(|| u.to_string()),
            }
        })
    }

    /// Delete button: refused with the list of users while the parameter is used.
    fn delete_button(&mut self, ui: &mut Ui, e: &ParamEntry, view: View) -> Option<ParamEdit> {
        let used = !e.users.is_empty();
        let tip = if used {
            Msg::ParamDeleteUsed.fmt(&[&e.name, &e.users.join(", ")])
        } else {
            Msg::ParamDelete.text().to_string()
        };
        let clicked = ui
            .push_id(("param-delete", view, e.id), |ui| {
                Button::new("×")
                    .ghost()
                    .height(22.0)
                    .tooltip(&tip)
                    .show(ui)
                    .clicked()
            })
            .inner;
        if clicked {
            if used {
                self.errors.insert(e.id, tip);
            } else {
                return Some(ParamEdit::Delete(e.name.clone()));
            }
        }
        None
    }

    fn status(&self, ui: &mut Ui, e: &ParamEntry) -> bool {
        let p = gustave_widgets::style::theme(ui.ctx()).palette;
        match self.errors.get(&e.id).or(e.error.as_ref()) {
            Some(m) => {
                controls::colored(ui, m, p.danger);
                true
            }
            None => false,
        }
    }

    /// One row of the wide table (and a message row under it when it has an error).
    fn row(&mut self, ui: &mut Ui, doc: &Document, e: &ParamEntry, edits: &mut Vec<ParamEdit>) {
        edits.extend(self.name_field(ui, doc, e, COL_NAME, View::Table));
        edits.extend(self.expr_field(ui, doc, e, COL_EXPR, View::Table));
        if e.error.is_some() {
            controls::muted(ui, "—");
        } else {
            controls::mono(ui, &e.value);
        }
        edits.extend(self.unit_field(ui, e, View::Table));
        edits.extend(self.comment_field(ui, e, COL_COMMENT));
        if e.users.is_empty() {
            controls::muted(ui, Msg::ParamUnused.text());
        } else {
            let all = e.users.join(", ");
            let shown = if all.chars().count() > 28 {
                format!("{}…", all.chars().take(27).collect::<String>())
            } else {
                all.clone()
            };
            ui.allocate_ui_with_layout(
                egui::vec2(180.0, 20.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(180.0);
                    ui.add(egui::Label::new(shown).truncate())
                        .on_hover_text(all);
                },
            );
        }
        edits.extend(self.delete_button(ui, e, View::Table));
        ui.end_row();
        if self.errors.contains_key(&e.id) || e.error.is_some() {
            ui.label("");
            self.status(ui, e);
            ui.end_row();
        }
    }

    /// One card of the compact list.
    fn card(&mut self, ui: &mut Ui, doc: &Document, e: &ParamEntry, edits: &mut Vec<ParamEdit>) {
        controls::card(ui, |ui| {
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 100.0).max(60.0);
                edits.extend(self.name_field(ui, doc, e, w, View::List));
                edits.extend(self.unit_field(ui, e, View::List));
                edits.extend(self.delete_button(ui, e, View::List));
            });
            let w = ui.available_width();
            edits.extend(self.expr_field(ui, doc, e, w, View::List));
            ui.horizontal_wrapped(|ui| {
                if e.error.is_none() {
                    controls::mono(ui, format!("= {}", e.value));
                }
                if !e.users.is_empty() {
                    controls::muted(ui, Msg::ParamUsedBy.fmt(&[&e.users.len()]))
                        .on_hover_text(e.users.join(", "));
                }
            });
            if !e.comment.is_empty() {
                controls::muted(ui, &e.comment);
            }
            self.status(ui, e);
        });
    }
}

/// « Add a parameter »: a free name, 10 mm.
fn add(doc: &Document) -> ParamEdit {
    ParamEdit::Set {
        name: free_name(doc),
        value: "10 mm".into(),
        unit: Some("mm".into()),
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
        assert!(!hauteur.users.is_empty());
        assert!(hauteur.error.is_none());
        // « largeur » est utilisé par « hauteur » (expression) : la liste le nomme.
        let largeur = e.iter().find(|p| p.name == "largeur").expect("largeur");
        assert!(
            largeur.users.contains(&"hauteur".to_string()),
            "{:?}",
            largeur.users
        );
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
        assert_eq!(
            ParamEdit::Comment {
                name: "a".into(),
                text: "jeu".into()
            }
            .request(),
            (
                "core.property.set",
                json!({"object": "a", "key": "comment", "value": {"text": "jeu"}})
            )
        );
    }

    #[test]
    fn errors_are_said_plainly() {
        let h = crate::demo::demo_host();
        let doc = h.doc();
        assert!(rename_error(doc, "hauteur", "haut eur").is_some());
        assert!(rename_error(doc, "hauteur", "2x").is_some());
        let taken = rename_error(doc, "hauteur", "largeur").expect("taken");
        assert!(taken.contains("largeur"), "{taken}");
        assert_eq!(rename_error(doc, "hauteur", "h2"), None);
        assert!(expression_error(doc, "largeur / 2").is_none());
        assert!(expression_error(doc, "inconnu * 2").is_some());
    }

    #[test]
    fn comments_round_trip_in_one_step() {
        let mut h = crate::demo::demo_host();
        let steps = h.doc().undo_labels().len();
        let (op, p) = ParamEdit::Comment {
            name: "largeur".into(),
            text: "Largeur hors tout".into(),
        }
        .request();
        h.execute(op, p, gustave_api::ExecOptions::default())
            .expect("comment");
        assert_eq!(h.doc().undo_labels().len(), steps + 1);
        let e = param_entries(h.doc());
        let largeur = e.iter().find(|p| p.name == "largeur").expect("largeur");
        assert_eq!(largeur.comment, "Largeur hors tout");
    }
}
