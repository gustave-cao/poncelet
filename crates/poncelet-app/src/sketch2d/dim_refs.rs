//! Éditeur d'esquisse, revue doc 19, lot I1 (R-1702) : une cote reprise par une autre.
//!
//! Conception (français, voir ADR-0024) :
//! - pendant la saisie d'une valeur (éditeur de cote ou champ de saisie dynamique), un
//!   clic sur une cote de la même esquisse insère son nom dans le champ ; une cote sans
//!   nom en reçoit un (`d1`, `d2`…), déclaré dans la même étape d'annulation que la
//!   valeur qui l'utilise (`core.batch` pour l'éditeur, `names` de `sketch.draw` pour le
//!   tracé) ;
//! - l'aperçu de la valeur connaît ces noms (valeurs mesurées de l'esquisse) ;
//! - une cote de référence (mesurée) ou la cote éditée elle-même ne s'insèrent pas : le
//!   message le dit tout de suite, sans attendre la validation ;
//! - lot J, J1 (R-1903) : pendant un tracé, un clic sur le **texte** d'une cote insère
//!   toujours son nom dans le champ actif (le premier, qui a le focus implicite de la
//!   frappe directe, si aucun n'a le focus) : une cote ne sert jamais de point
//!   d'accroche. Ailleurs (ligne de cote, vide), le clic place le point.
//!
//! Module enfant de `sketch2d`.

use super::*;
use gustave_features::sketch_refs::{self, DimensionName};
use gustave_units::Quantity;
use std::collections::BTreeMap;

/// Values of the dimension names usable in a value of one sketch.
pub(super) type Locals = BTreeMap<String, Quantity>;

/// Named dimensions of the sketch `name` with their measured value, plus the names
/// `pending` (given by a click, not declared yet).
pub(super) fn sketch_locals(doc: &Document, name: &str, pending: &[(u32, String)]) -> Locals {
    let mut out = Locals::new();
    let (Some(o), Some(s)) = (doc.by_name(name), sketch_of(doc, name)) else {
        return out;
    };
    let names = sketch_refs::dimension_names(o)
        .into_iter()
        .map(|(n, c)| (c, n))
        .chain(pending.iter().cloned());
    for (c, n) in names {
        let Some(con) = s.constraint(ConstraintId(c)) else {
            continue;
        };
        let Some(v) = s.measure(con) else { continue };
        let dim = if con.is_angular() {
            Dimension::ANGLE
        } else {
            Dimension::LENGTH
        };
        out.insert(n, Quantity::from_base(v, dim));
    }
    out
}

/// Names of the dimensions that would depend on each other if the dimension `editing`
/// of `sketch` took the value `text` (lot J, J1, R-1906): `editing` first, then the name
/// used in `text` that leads back to it; `None` without a cycle. `pending`: the names
/// given by a click, not declared yet.
pub(super) fn cycle_names(
    doc: &Document,
    sketch: &str,
    editing: u32,
    text: &str,
    pending: &[(u32, String)],
) -> Option<Vec<String>> {
    let o = doc.by_name(sketch)?;
    let names: Vec<(String, u32)> = sketch_refs::dimension_names(o)
        .into_iter()
        .chain(pending.iter().map(|(c, n)| (n.clone(), *c)))
        .collect();
    let used = |t: &str| -> Vec<(String, u32)> {
        names
            .iter()
            .filter(|(n, _)| uses_name(t, n))
            .cloned()
            .collect()
    };
    let name_of = |c: u32| {
        names
            .iter()
            .find(|(_, k)| *k == c)
            .map_or_else(|| format!("dim_{c}"), |(n, _)| n.clone())
    };
    for (first, start) in used(text) {
        let mut stack = vec![start];
        let mut seen = std::collections::BTreeSet::new();
        while let Some(c) = stack.pop() {
            if c == editing {
                let mut out = vec![name_of(editing)];
                if first != out[0] {
                    out.push(first);
                }
                return Some(out);
            }
            if !seen.insert(c) {
                continue;
            }
            if let Some(gustave_document::Value::Expr(e)) = o.props.get(&format!("dim_{c}")) {
                stack.extend(used(e).into_iter().map(|(_, k)| k));
            }
        }
    }
    None
}

/// `true` when the expression `text` uses the name `name` (a whole word).
pub(super) fn uses_name(text: &str, name: &str) -> bool {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
        .any(|w| w == name)
}

/// Text of a field after a click on the dimension named `name`: the name replaces an
/// empty or untouched (pre-filled) text, else it is appended.
pub(super) fn insert_name(text: &str, untouched: bool, name: &str) -> String {
    let t = text.trim_end();
    if t.is_empty() || untouched {
        name.to_string()
    } else if t.ends_with(|c: char| c.is_alphanumeric() || c == ')' || c == '_') {
        // Une valeur suivie d'un nom sans opérateur ne se lit pas : « + » par défaut.
        format!("{t} + {name}")
    } else {
        format!("{t} {name}")
    }
}

/// Outcome of a click on a dimension while typing a value.
pub(super) enum Pick {
    /// The name to insert (and whether it must be declared).
    Name(String),
    /// Refused, with the message to show.
    Refused(String),
}

impl SketchEditor {
    /// Name of the dimension `constraint` of `sketch` to insert in a value: its name,
    /// else a pending one, else a new free `d<k>` recorded in `self.pending_refs`.
    /// `editing`: the dimension being edited (it cannot use itself).
    pub(super) fn pick_dimension(
        &mut self,
        doc: &Document,
        sketch: &str,
        constraint: u32,
        editing: Option<u32>,
    ) -> Pick {
        if editing == Some(constraint) {
            return Pick::Refused(Msg::SkDimSelfReference.text().to_string());
        }
        let (Some(o), Some(s)) = (doc.by_name(sketch), sketch_of(doc, sketch)) else {
            return Pick::Refused(String::new());
        };
        let Some(c) = s.constraint(ConstraintId(constraint)) else {
            return Pick::Refused(String::new());
        };
        if c.value().is_none() {
            return Pick::Refused(String::new());
        }
        let name = sketch_refs::dimension_name(o, constraint).or_else(|| {
            self.pending_refs
                .iter()
                .find(|(sk, c, _)| sk == sketch && *c == constraint)
                .map(|(_, _, n)| n.clone())
        });
        if s.is_driven(ConstraintId(constraint)) {
            let f = gustave_document::Fault::new(
                gustave_document::codes::SKETCH_DIMENSION_DRIVEN_SOURCE,
                "a reference dimension cannot drive another one",
            )
            .with("key", format!("dim_{constraint}"))
            .with("name", name.unwrap_or_default());
            return Pick::Refused(gustave_shell::doc_view::fault_text(&f));
        }
        let name = name.unwrap_or_else(|| {
            let reserved: Vec<String> = self
                .pending_refs
                .iter()
                .filter(|(sk, _, _)| sk == sketch)
                .map(|(_, _, n)| n.clone())
                .collect();
            let n = sketch_refs::auto_name(doc, o, &reserved);
            self.pending_refs
                .push((sketch.to_string(), constraint, n.clone()));
            n
        });
        Pick::Name(name)
    }

    /// Pending names of `sketch` (constraint, name).
    pub(super) fn pending_of(&self, sketch: &str) -> Vec<(u32, String)> {
        self.pending_refs
            .iter()
            .filter(|(sk, _, _)| sk == sketch)
            .map(|(_, c, n)| (*c, n.clone()))
            .collect()
    }

    /// Pending names of `sketch` that `texts` use, as `sketch.draw` names.
    pub(super) fn pending_used(&self, sketch: &str, texts: &[String]) -> Vec<DimensionName> {
        self.pending_of(sketch)
            .into_iter()
            .filter(|(_, n)| texts.iter().any(|t| uses_name(t, n)))
            .map(|(constraint, name)| DimensionName { constraint, name })
            .collect()
    }

    /// Click on the dimension `d` while a value is being typed: inserts its name in the
    /// dimension editor or the dynamic input field that had the focus. Returns `true`
    /// when the click was used.
    pub(super) fn reference_click(
        &mut self,
        ctx: &egui::Context,
        cx: &mut ViewportContext<'_>,
        scenes: &[SketchScene],
        d: DimHit,
        dyn_focus: Option<usize>,
    ) -> bool {
        let Some(sketch) = scenes.get(d.sketch).map(|s| s.name.clone()) else {
            return false;
        };
        let doc = cx.host.doc();
        if let Some(ed) = &self.editor {
            if ed.sketch != sketch {
                return false;
            }
            let editing = match ed.target {
                EditTarget::Existing { constraint, .. } => Some(constraint),
                EditTarget::New(_) => None,
            };
            match self.pick_dimension(doc, &sketch, d.constraint, editing) {
                Pick::Name(n) => {
                    if let Some(ed) = &mut self.editor {
                        let untouched = ed.text.trim() == ed.initial.trim();
                        ed.text = insert_name(&ed.text, untouched, &n);
                        // Le champ qui a le focus garde sa copie du texte : la remplacer.
                        ValueField::replace_text(ctx, "sk-dim-editor", &ed.text);
                        // Une cote de référence qui reçoit une valeur devient pilotante.
                        ed.reference = false;
                        ed.error = None;
                        ed.over = false;
                        ed.focus_end = true;
                    }
                }
                Pick::Refused(m) => {
                    if let Some(ed) = &mut self.editor {
                        ed.error = (!m.is_empty()).then_some(m);
                        ed.focus_end = true;
                    }
                }
            }
            return true;
        }
        // Champ de saisie dynamique qui avait le focus (ou en cours de frappe), sinon le
        // premier (focus implicite de la frappe directe, R-1903).
        let Some(i) = dyn_focus
            .or_else(|| self.dyn_input.texts.iter().position(|t| !t.is_empty()))
            .or_else(|| (!self.dyn_input.texts.is_empty()).then_some(0))
        else {
            return false;
        };
        if self.current.as_deref() != Some(sketch.as_str()) {
            return false;
        }
        match self.pick_dimension(doc, &sketch, d.constraint, None) {
            Pick::Name(n) => {
                if let Some(t) = self.dyn_input.texts.get_mut(i) {
                    *t = insert_name(t, false, &n);
                    ValueField::replace_text(ctx, ("sk-dyn-field", i), t);
                }
                self.dyn_input.focus = Some(i);
            }
            Pick::Refused(m) => {
                if !m.is_empty() {
                    cx.toasts.push(ToastKind::Error, m);
                }
                self.dyn_input.focus = Some(i);
            }
        }
        true
    }

    /// Keeps the pending names in step with the typed texts: dropped when no shape is
    /// in progress and no editor is open; passed to the drawing tool otherwise.
    pub(super) fn sync_pending_refs(&mut self) {
        let drawing = self.sketcher.tool_state().is_some_and(|t| !t.is_idle())
            || self.dyn_input.texts.iter().any(|t| !t.is_empty());
        if self.editor.is_none() && !drawing {
            self.pending_refs.clear();
        }
        // Tous les noms donnés pendant la forme : une valeur tapée à une étape précédente
        // (premier côté d'un rectangle 3 points) peut les utiliser.
        let names = match &self.current {
            Some(sk) if self.editor.is_none() => self
                .pending_of(sk)
                .into_iter()
                .map(|(constraint, name)| DimensionName { constraint, name })
                .collect(),
            _ => Vec::new(),
        };
        self.sketcher.set_dimension_names(names);
    }

    /// Steps declaring the pending names of the editor's sketch that `text` uses.
    pub(super) fn name_steps(&self, sketch: &str, text: &str) -> Vec<serde_json::Value> {
        self.pending_used(sketch, &[text.to_string()])
            .into_iter()
            .map(|n| {
                json!({"op": "sketch.name_dimension",
                       "params": {"sketch": sketch, "constraint": n.constraint, "name": n.name}})
            })
            .collect()
    }

    /// Toast after a deletion that unlinked named dimensions (their users keep the value).
    pub(super) fn report_unlinked(cx: &mut ViewportContext<'_>, result: &serde_json::Value) {
        let names: Vec<String> = result
            .get("unlinked")
            .and_then(serde_json::Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| format!("«\u{a0}{s}\u{a0}»")))
                    .collect()
            })
            .unwrap_or_default();
        if !names.is_empty() {
            cx.toasts.push(
                ToastKind::Info,
                Msg::SkDimUnlinked.fmt(&[&names.join(", ")]),
            );
        }
    }
}

/// Is `at` (screen) on the text of the dimension `d` (not on its lines)? Lot J, J1,
/// R-1903: during a shape, a click there inserts the name of the dimension.
pub(super) fn on_dimension_text(
    scenes: &[SketchScene],
    view: &gustave_canvas2d::transform::ViewTransform,
    d: DimHit,
    at: egui::Pos2,
) -> bool {
    scenes.get(d.sketch).is_some_and(|s| {
        gustave_canvas2d::dimension_layouts(s, view)
            .iter()
            .any(|l| {
                l.constraint == d.constraint
                    && (at.x - l.text_pos.x).abs() <= l.half.0 + 2.0
                    && (at.y - l.text_pos.y).abs() <= l.half.1 + 2.0
            })
    })
}
