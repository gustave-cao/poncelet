//! Parametric templates: elements whose features are replayed with the parameters given
//! at insertion (`nature = "template"`).
//!
//! Conception (français, lot L3 du doc 19, ADR-0032 §2 révisé, doc 21 §2.3) :
//! - à l'enregistrement, on copie dans la définition les objets de la pièce d'origine
//!   dont dépendent les corps enregistrés (fonctions, esquisses, plans, paramètres :
//!   fermeture des dépendances, ordre du document) ; on choisit les **paramètres
//!   exposés** parmi les `core.parameter` de cette copie ;
//! - à l'insertion, chaque paramètre exposé reçoit une valeur (propriété
//!   `param_<nom>` de la fonction `design.element`, une expression de la pièce hôte :
//!   `épaisseur * 2`, `12 mm`) ; la fonction la remplace par un littéral dans une copie
//!   du gabarit, **recalcule cette copie à part** (document isolé, mêmes fonctions de
//!   Poncelet), prend la forme des corps et la pose comme une forme figée. Aucune
//!   référence ne traverse les documents : le gabarit est autonome ;
//! - la forme aux valeurs par défaut reste dans `add` / `remove` (vignette, STEP,
//!   bibliothèque) ; les repères qui ont une règle ([`super::anchors`]) sont recalculés
//!   sur la forme produite ;
//! - déterminisme : la forme est une fonction pure de la définition et des valeurs ; le
//!   cache de la fonction comprend l'empreinte de la définition et les littéraux ; les
//!   formes produites sont aussi gardées dans une petite mémoire (déplacer l'élément ne
//!   recalcule pas le gabarit).

use super::anchors;
use super::{Anchor, ElementDef};
use crate::cache::StableHasher;
use gustave_document::{Document, EvalContext, Fault, Object, Value};
use kernel_api::Mesh;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Prefix of the `design.element` properties holding the value of an exposed parameter.
pub const PARAM_PREFIX: &str = "param_";

/// The replayable part of a template element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Template {
    /// Objects of the source part the saved bodies depend on, in document order
    /// (`gustave_document::Object` as JSON).
    #[schemars(with = "Vec<serde_json::Value>")]
    pub objects: Vec<serde_json::Value>,
    /// Feature whose shape is the part to add (tip of the saved body).
    pub add: String,
    /// Feature whose shape is the part to remove, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remove: Option<String>,
    /// Exposed parameters, in the order shown.
    #[serde(default)]
    pub parameters: Vec<TemplateParam>,
}

/// A parameter of a template, given a value at insertion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TemplateParam {
    /// Name of the `core.parameter` in the template.
    pub name: String,
    /// Default value, as a literal (`10.0 mm`, `30.0 deg`, `4.0`).
    pub default: String,
    /// Expression of the source part (`largeur / 2`), shown for information.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub expression: String,
    /// Unit of a plain number typed for it (`mm`, `deg`, or empty).
    #[serde(default)]
    pub unit: String,
    /// Description shown next to the field.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Smallest value allowed (literal), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<String>,
    /// Largest value allowed (literal), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<String>,
}

/// Value of a literal (`10 mm`) evaluated without a document.
pub(crate) fn literal_quantity(src: &str) -> Result<gustave_units::Quantity, String> {
    EvalContext::evaluate_in(&Document::new(""), src)
}

fn param_fault(code: &str, name: &str, msg: String) -> Fault {
    Fault::new(code, msg).with("parameter", name)
}

impl TemplateParam {
    /// Literal of `q` for this parameter, checked against its dimension and bounds
    /// ([`crate::codes::ELEMENT_PARAM_INVALID`]). A plain number is read in [`Self::unit`].
    pub fn literal_of(&self, q: gustave_units::Quantity) -> Result<String, Fault> {
        let invalid = |why: &str, extra: Option<(&str, &str)>| {
            let mut f = param_fault(
                crate::codes::ELEMENT_PARAM_INVALID,
                &self.name,
                format!("parameter `{}`: {why}", self.name),
            )
            .with("reason", why);
            if let Some((k, v)) = extra {
                f = f.with(k, v);
            }
            f
        };
        let default = literal_quantity(&self.default)
            .map_err(|e| invalid("unreadable default", Some(("detail", &e))))?;
        let q = if q.dimension().is_none() && !default.dimension().is_none() {
            literal_quantity(&format!("{:?} {}", q.base_value(), self.unit))
                .map_err(|e| invalid("unit", Some(("detail", &e))))?
        } else {
            q
        };
        if q.dimension() != default.dimension() {
            return Err(invalid("unit", Some(("unit", &self.unit))));
        }
        for (bound, below) in [(&self.min, true), (&self.max, false)] {
            let Some(b) = bound else { continue };
            let Ok(bq) = literal_quantity(b) else {
                continue;
            };
            let out = if below {
                q.base_value() < bq.base_value() - 1e-12
            } else {
                q.base_value() > bq.base_value() + 1e-12
            };
            if out {
                let mut f = invalid("range", None);
                if let Some(m) = &self.min {
                    f = f.with("min", m.as_str());
                }
                if let Some(m) = &self.max {
                    f = f.with("max", m.as_str());
                }
                return Err(f);
            }
        }
        gustave_document::quantity_literal(q)
            .map(|e| e.to_string())
            .ok_or_else(|| invalid("not a finite value", None))
    }
}

/// Literal values of the exposed parameters of `o` (a `design.element` feature):
/// `param_<name>` evaluated in the host, else the default. Unknown `param_*`
/// properties fail ([`crate::codes::ELEMENT_PARAM_UNKNOWN`]).
pub(crate) fn values_of(
    ctx: &EvalContext<'_>,
    o: &Object,
    t: &Template,
) -> Result<Vec<(String, String)>, Fault> {
    for key in o.props.keys() {
        if let Some(n) = key.strip_prefix(PARAM_PREFIX)
            && !t.parameters.iter().any(|p| p.name == n)
        {
            return Err(unknown_param(n, t));
        }
    }
    t.parameters
        .iter()
        .map(|p| {
            let key = format!("{PARAM_PREFIX}{}", p.name);
            let lit = match o.props.get(&key) {
                None => p.default.clone(),
                Some(raw) => {
                    let v = ctx
                        .eval_value_fault(raw)
                        .map_err(|f| f.with("key", key.as_str()))?;
                    let q = v.as_quantity().ok_or_else(|| {
                        param_fault(
                            crate::codes::ELEMENT_PARAM_INVALID,
                            &p.name,
                            format!("parameter `{}` must be a number or a quantity", p.name),
                        )
                        .with("reason", "unit")
                    })?;
                    p.literal_of(q)?
                }
            };
            Ok((p.name.clone(), lit))
        })
        .collect()
}

/// Fault of a parameter that the template does not expose.
pub fn unknown_param(name: &str, t: &Template) -> Fault {
    let names: Vec<String> = t.parameters.iter().map(|p| p.name.clone()).collect();
    param_fault(
        crate::codes::ELEMENT_PARAM_UNKNOWN,
        name,
        format!(
            "the element has no parameter `{name}` (parameters: {})",
            names.join(", ")
        ),
    )
    .with("parameters", names)
}

/// Shape of a template for some parameter values (element coordinates).
#[derive(Debug, Clone)]
pub struct Generated {
    /// Part to add (faces keep the template's persistent names).
    pub add: Mesh,
    /// Part to remove, if any.
    pub remove: Option<Mesh>,
    /// Anchors recomputed on this shape (those without a rule are kept).
    pub anchors: Vec<Anchor>,
}

fn failed(def: &ElementDef, detail: String) -> Fault {
    Fault::new(
        crate::codes::ELEMENT_TEMPLATE_FAILED,
        format!("template `{}` cannot be rebuilt: {detail}", def.name),
    )
    .with("element", def.name.as_str())
    .with("detail", detail)
}

/// The template document with the parameter values set.
pub fn template_document(
    def: &ElementDef,
    t: &Template,
    values: &[(String, String)],
) -> Result<Document, Fault> {
    let mut objects: Vec<Object> = Vec::with_capacity(t.objects.len());
    for v in &t.objects {
        let o: Object = serde_json::from_value(v.clone())
            .map_err(|e| failed(def, format!("unreadable object: {e}")))?;
        objects.push(o);
    }
    for (name, lit) in values {
        let o = objects
            .iter_mut()
            .find(|o| &o.name == name && o.kind == "core.parameter")
            .ok_or_else(|| unknown_param(name, t))?;
        o.props.insert("value".into(), Value::Expr(lit.clone()));
    }
    let mut meta = Document::new(def.name.clone()).meta;
    meta.rollback = None;
    Document::from_parts(meta, objects).map_err(|e| failed(def, e.to_string()))
}

type Memo = Mutex<(HashMap<u64, Arc<Generated>>, Vec<u64>)>;

fn memo() -> &'static Memo {
    static M: OnceLock<Memo> = OnceLock::new();
    M.get_or_init(|| Mutex::new((HashMap::new(), Vec::new())))
}

/// Number of generated shapes kept in memory.
const MEMO_SIZE: usize = 32;

/// Key of the shape of `def` for `values`.
pub(crate) fn values_key(def: &ElementDef, values: &[(String, String)]) -> u64 {
    let mut h = StableHasher::new();
    h.str(&def.hash);
    for (n, v) in values {
        h.str(n).str(v);
    }
    h.finish()
}

/// Rebuilds the template of `def` with `values` (memoised).
pub fn generate(def: &ElementDef, values: &[(String, String)]) -> Result<Arc<Generated>, Fault> {
    let t = def
        .template
        .as_ref()
        .ok_or_else(|| failed(def, "the element is not a template".into()))?;
    let key = values_key(def, values);
    if let Ok(m) = memo().lock()
        && let Some(g) = m.0.get(&key)
    {
        return Ok(g.clone());
    }
    let mut doc = template_document(def, t, values)?;
    let features = crate::features();
    let tip = |name: &str| {
        doc.by_name(name)
            .map(|o| o.id)
            .ok_or_else(|| failed(def, format!("feature `{name}` is missing")))
    };
    let add_id = tip(&t.add)?;
    let remove_id = t.remove.as_deref().map(tip).transpose()?;
    let add =
        crate::body::feature_shape(&mut doc, &features, add_id).map_err(|e| failed(def, e))?;
    if !add.validity.is_valid() {
        return Err(failed(def, "the body is not a valid solid".into()));
    }
    let remove = match remove_id {
        Some(id) => Some(
            crate::body::feature_shape(&mut doc, &features, id)
                .map_err(|e| failed(def, e))?
                .solid
                .mesh()
                .clone(),
        ),
        None => None,
    };
    let anchors = def
        .anchors
        .iter()
        .map(|a| match &a.rule {
            Some(rule) => anchors::resolve(rule, &a.name, &add),
            None => Ok(a.clone()),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let g = Arc::new(Generated {
        add: add.solid.mesh().clone(),
        remove,
        anchors,
    });
    if let Ok(mut m) = memo().lock() {
        if m.1.len() >= MEMO_SIZE {
            let old = m.1.remove(0);
            m.0.remove(&old);
        }
        m.0.insert(key, g.clone());
        m.1.push(key);
    }
    Ok(g)
}
