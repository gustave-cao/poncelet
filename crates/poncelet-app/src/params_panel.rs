//! Parameter table of Poncelet (doc 17 E-22): every `core.parameter` with its name,
//! expression, evaluated value and unit, comment and the objects that use it, editable
//! in place — as a compact list in the « Paramètres » tab of the tree panel and as a
//! real table in a wide window (tool-bar button « Paramètres »).
//!
//! Chaque modification est **une** opération, donc une étape d'annulation : expression
//! ou unité → `core.parameter.set`, nom → `core.parameter.rename` (les expressions qui
//! le citent sont réécrites par le cœur), commentaire → `core.property.set` (clé
//! `comment`), ajout → `core.parameter.set` d'un nom libre, suppression → dialogue de
//! `core.parameter.delete` (un paramètre encore utilisé est remplacé par sa valeur dans
//! chaque expression, `replace_with_value`, après avertissement). Les erreurs sont dites
//! en clair avant d'envoyer quoi que ce soit : nom invalide ou déjà pris, expression
//! incorrecte.
//!
//! « Utilisé par » et les erreurs viennent de `core.parameter.list` (champ `used_by` :
//! cote d'esquisse, propriété de fonction ou autre paramètre), calculé par le worker
//! avec les vues du document ([`crate::model::PartViews::parameters`]) ; chaque
//! utilisateur est cliquable (il est sélectionné). Sans ces vues (hôte sans le
//! constructeur de vues de Poncelet), [`parameter_users`] donne les objets dépendants.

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
    /// Where it is used.
    pub users: Vec<ParamUser>,
}

/// Business label of a use (`used_by` of `core.parameter.list`): « Profil · cote C8 »,
/// « Plaque · Distance », or the name of the parameter using it.
fn usage_label(u: &Json) -> String {
    let object = u["object"].as_str().unwrap_or_default();
    let property = u["property"].as_str().unwrap_or_default();
    match u["role"].as_str() {
        Some("parameter") => object.to_string(),
        Some("dimension") => match property.strip_prefix("dim_") {
            Some(n) => Msg::ParamUserDimension.fmt(&[&object, &n]),
            None => format!("{object} · {property}"),
        },
        Some(_) => {
            let field = crate::present::field_label(property).map_or(property, |m| m.text());
            format!("{object} · {field}")
        }
        None => u["label"].as_str().unwrap_or(object).to_string(),
    }
}

/// A use of a parameter (`used_by` of `core.parameter.list`).
#[derive(Debug, Clone, PartialEq)]
pub struct ParamUser {
    /// Object using the parameter (selected on click).
    pub object: String,
    /// Short label: `Esquisse1.dim_3`, `Extrusion1.distance`, another parameter.
    pub label: String,
}

impl ParamEntry {
    /// Labels of the users, comma-separated.
    pub fn users_text(&self) -> String {
        self.users
            .iter()
            .map(|u| u.label.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Objects that use the parameter `id`, by name, in document order: the document's
/// reverse dependency index, plus every object whose expressions name the parameter
/// (fallback when `core.parameter.list` is not available).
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

/// Parameters of a document, in document order; `list` is `core.parameter.list` of the
/// document (users and problems in plain language), when available.
pub fn param_entries(doc: &Document, list: Option<&Json>) -> Vec<ParamEntry> {
    let row = |name: &str| -> Option<&Json> {
        list?
            .get("parameters")?
            .as_array()?
            .iter()
            .find(|r| r["name"] == name)
    };
    doc.objects()
        .filter(|o| o.kind == "core.parameter")
        .map(|o| (o, row(&o.name)))
        .map(|(o, r)| ParamEntry {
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
            error: match r.and_then(|r| r["problem"]["message"].as_str()) {
                Some(m) => Some(m.to_string()),
                None => match doc.state(o.id) {
                    ObjectState::Error(f) | ObjectState::Blocked(f) => Some(f.message),
                    _ => None,
                },
            },
            comment: match o.props.get("comment") {
                Some(Value::Text(c)) => c.clone(),
                _ => String::new(),
            },
            users: match r.and_then(|r| r["used_by"].as_array()) {
                Some(used) => used
                    .iter()
                    .map(|u| ParamUser {
                        object: u["object"].as_str().unwrap_or_default().to_string(),
                        label: usage_label(u),
                    })
                    .collect(),
                None => parameter_users(doc, o.id)
                    .into_iter()
                    .map(|n| ParamUser {
                        object: n.clone(),
                        label: n,
                    })
                    .collect(),
            },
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
    /// `core.parameter.rename` (the expressions using it are rewritten).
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
    /// `core.parameter.delete` (confirmation dialog); a used parameter is replaced by
    /// its value where it is used.
    Delete {
        /// Parameter name.
        name: String,
        /// The parameter is used (`replace_with_value`).
        used: bool,
    },
    /// Select an object using the parameter (not an edit of the document).
    Reveal(String),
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
            ParamEdit::Rename { from, to } => (
                "core.parameter.rename",
                json!({"name": from, "new_name": to}),
            ),
            ParamEdit::Comment { name, text } if text.trim().is_empty() => (
                "core.property.remove",
                json!({"object": name, "key": "comment"}),
            ),
            ParamEdit::Comment { name, text } => (
                "core.property.set",
                json!({"object": name, "key": "comment", "value": {"text": text.trim()}}),
            ),
            ParamEdit::Delete { name, used } => (
                "core.parameter.delete",
                json!({"name": name, "replace_with_value": used}),
            ),
            ParamEdit::Reveal(object) => ("", json!({"object": object})),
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
    pub fn show(&mut self, ui: &mut Ui, doc: &Document, list: Option<&Json>) -> Vec<ParamEdit> {
        let mut edits = Vec::new();
        let entries = param_entries(doc, list);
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
    pub fn show_window(
        &mut self,
        ctx: &egui::Context,
        doc: &Document,
        list: Option<&Json>,
    ) -> Vec<ParamEdit> {
        let mut edits = Vec::new();
        if !self.window {
            return edits;
        }
        let mut open = true;
        let entries = param_entries(doc, list);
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
        let others: Vec<ParamInfo> = crate::dialogs::param_infos(doc)
            .into_iter()
            .filter(|p| p.name != e.name)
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

    /// Delete button: the confirmation dialog of `core.parameter.delete`; a used
    /// parameter is replaced by its value where it is used (said in the tooltip).
    fn delete_button(&mut self, ui: &mut Ui, e: &ParamEntry, view: View) -> Option<ParamEdit> {
        let used = !e.users.is_empty();
        let tip = if used {
            Msg::ParamDeleteUsed.fmt(&[&e.name, &e.users_text()])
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
        clicked.then(|| ParamEdit::Delete {
            name: e.name.clone(),
            used,
        })
    }

    /// Users of a parameter as links (a click selects the object).
    fn users_links(ui: &mut Ui, e: &ParamEntry, edits: &mut Vec<ParamEdit>) {
        for u in &e.users {
            if ui
                .link(egui::RichText::new(&u.label).small())
                .on_hover_text(Msg::ParamRevealUser.fmt(&[&u.object]))
                .clicked()
            {
                edits.push(ParamEdit::Reveal(u.object.clone()));
            }
        }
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
            ui.allocate_ui_with_layout(
                egui::vec2(200.0, 20.0),
                egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
                |ui| {
                    ui.set_max_width(200.0);
                    ui.spacing_mut().item_spacing.x = 6.0;
                    Self::users_links(ui, e, edits);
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
                    controls::muted(ui, Msg::ParamUsedBy.fmt(&[&e.users.len()]));
                    Self::users_links(ui, e, edits);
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
        let list = crate::model::parameter_list(h.doc());
        let e = param_entries(h.doc(), list.as_ref());
        let hauteur = e.iter().find(|p| p.name == "hauteur").expect("hauteur");
        assert_eq!(hauteur.expression, "largeur / 2");
        assert_eq!(hauteur.unit, "mm");
        assert!(hauteur.value.contains("40"), "{}", hauteur.value);
        assert!(!hauteur.users.is_empty());
        assert!(hauteur.error.is_none());
        // « largeur » est utilisé par « hauteur » (expression) : la liste le nomme.
        let largeur = e.iter().find(|p| p.name == "largeur").expect("largeur");
        assert!(
            largeur
                .users
                .iter()
                .any(|u| u.object == "hauteur" && u.label.contains("hauteur")),
            "{:?}",
            largeur.users
        );
        // Sans la table du cœur : les objets dépendants.
        let fallback = param_entries(h.doc(), None);
        let largeur = fallback
            .iter()
            .find(|p| p.name == "largeur")
            .expect("largeur");
        assert!(largeur.users.iter().any(|u| u.object == "hauteur"));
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
            ParamEdit::Delete {
                name: "a".into(),
                used: true
            }
            .request(),
            (
                "core.parameter.delete",
                json!({"name": "a", "replace_with_value": true})
            )
        );
        assert_eq!(
            ParamEdit::Rename {
                from: "a".into(),
                to: "b".into()
            }
            .request(),
            (
                "core.parameter.rename",
                json!({"name": "a", "new_name": "b"})
            )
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
        let e = param_entries(h.doc(), None);
        let largeur = e.iter().find(|p| p.name == "largeur").expect("largeur");
        assert_eq!(largeur.comment, "Largeur hors tout");
    }
}
