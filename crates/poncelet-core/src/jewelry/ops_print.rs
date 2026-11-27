//! `design.print.advice`: how to print a wax or resin model yourself (doc 23, A-20).
//!
//! Conception (français) : l'opération travaille sur une copie de la pièce, sertis à
//! l'état ouvert comme pour la fonte (c'est ce modèle qui s'imprime puis se coule), sur
//! un corps de métal. Elle classe les orientations ([`crate::jewelry::print`]), donne la
//! meilleure avec ses minima locaux et ses surplombs (marqués dans la vue) et, avec
//! `path`, écrit le STL déjà tourné, posé sur z = 0, sans supports : le logiciel de
//! l'imprimante les ajoute.

use crate::body::bodies;
use crate::jewelry::casting::{gem_info, is_stone_body};
use crate::jewelry::print::{DRAFT_DEG, Orientation, SELF_SUPPORT_DEG, SUPPORT_TIP_MM, rank};
use crate::jewelry::setting::State;
use crate::jewelry::{SETTING_KIND, with_setting_state};
use crate::ops::fail;
use gustave_api::{OpError, Registry, Risk, Session, TypedOp};
use gustave_document::{Fault, ObjectState, Value};
use kernel_api::gustave_math::{Transform3, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

fn print_fault(key: &str, message: impl Into<String>) -> OpError {
    OpError::Failed(Fault::new(crate::codes::JEWEL_INVALID, message).with("key", key))
}

#[derive(Deserialize, JsonSchema)]
struct PrintParams {
    /// Metal body to print (default: the only metal body of the part).
    #[serde(default)]
    body: Option<String>,
    /// Write the model turned to the best orientation, standing on z = 0, without
    /// supports (`.stl`).
    #[serde(default)]
    path: Option<String>,
}

/// A remark of the advice.
#[derive(Debug, Clone, Serialize, JsonSchema)]
struct PrintNote {
    /// `prong_draft` (prongs within 5° of the print direction in the best orientation:
    /// give them a draft or tilt the piece), `support_tip` (touch points down to
    /// 0.3 mm), `no_island` (nothing to support but the lowest point).
    kind: String,
    /// Value (`count`, `tip_mm`).
    value: f64,
    /// English sentence.
    message: String,
}

#[derive(Debug, Serialize, JsonSchema)]
struct PrintResult {
    /// Body checked.
    body: String,
    /// Best orientation.
    best: Orientation,
    /// The next orientations, for comparison (at most 3).
    others: Vec<Orientation>,
    /// Orientation of the part as it is (+Z up), for comparison.
    as_is: Orientation,
    /// Overhang limit used (degrees from the horizontal).
    self_support_deg: f64,
    /// Draft wanted on prongs (degrees).
    draft_deg: f64,
    /// Remarks.
    notes: Vec<PrintNote>,
    /// File written.
    path: Option<String>,
}

fn advice(s: &mut Session, p: PrintParams) -> Result<PrintResult, OpError> {
    let copy = with_setting_state(&s.doc, State::Open);
    let original = std::mem::replace(&mut s.doc, copy);
    let out = advice_in(s, &p);
    s.doc = original;
    crate::ops::recompute(s);
    out
}

fn advice_in(s: &mut Session, p: &PrintParams) -> Result<PrintResult, OpError> {
    crate::ops::recompute(s);
    let metal: Vec<String> = bodies(&s.doc)
        .into_iter()
        .filter(|b| !is_stone_body(s, b))
        .map(|b| b.name)
        .collect();
    let body = match &p.body {
        Some(b) => crate::find_body(&s.doc, b).map_err(fail)?.name,
        None => match metal.as_slice() {
            [one] => one.clone(),
            _ => {
                return Err(OpError::Failed(
                    Fault::new(
                        crate::codes::JEWEL_BODY_NEEDED,
                        "give the metal body to print (`body`): the part has none or several",
                    )
                    .with("tool", "print")
                    .with("count", metal.len() as i64),
                ));
            }
        },
    };
    let b = crate::find_body(&s.doc, &body).map_err(fail)?;
    let tip = b
        .tip_id()
        .ok_or_else(|| fail(format!("`{body}` has no geometry")))?;
    if s.doc.state(tip) != ObjectState::Ok {
        return Err(print_fault("body", format!("`{body}` is in error")));
    }
    let mesh = crate::ops::shape(s, tip)?.solid.mesh().clone();
    // Axes des griffes : l'axe de la pierre de chaque chaton à griffes de ce corps.
    let prongs: Vec<Vec3> = s
        .doc
        .objects()
        .filter(|o| o.kind == SETTING_KIND)
        .filter(|o| match o.props.get("style") {
            Some(Value::Text(t)) => t == "prong",
            None => true,
            _ => false,
        })
        .filter(|o| crate::find_body(&s.doc, &o.name).is_ok_and(|bb| bb.name == body))
        .filter_map(|o| match o.props.get("gem") {
            Some(Value::Ref(g)) => s.doc.get(*g).map(|g| g.name.clone()),
            _ => None,
        })
        .filter_map(|g| gem_info(s, &g))
        .filter_map(|i| {
            let t = i.transform;
            Vec3::new(t[0][2], t[1][2], t[2][2]).normalized()
        })
        .collect();
    let mut all = rank(&mesh, &prongs);
    let best = all.remove(0);
    let as_is = crate::jewelry::print::evaluate(&mesh, Vec3::Z, &prongs);
    let others: Vec<Orientation> = all.into_iter().take(3).collect();
    let mut notes = Vec::new();
    if best.prongs_without_draft > 0 {
        notes.push(PrintNote {
            kind: "prong_draft".into(),
            value: best.prongs_without_draft as f64,
            message: format!(
                "{} prongs stand within {DRAFT_DEG}° of the print direction: give them a \
                 draft of {DRAFT_DEG}° or tilt the piece",
                best.prongs_without_draft
            ),
        });
    }
    if best.minima.len() <= 1 {
        notes.push(PrintNote {
            kind: "no_island".into(),
            value: best.minima.len() as f64,
            message: "no island: only the lowest point and the overhangs need supports".into(),
        });
    }
    notes.push(PrintNote {
        kind: "support_tip".into(),
        value: SUPPORT_TIP_MM,
        message: format!(
            "support touch points can go down to {SUPPORT_TIP_MM} mm; keep them off the \
             seats and the visible faces"
        ),
    });
    let mut written = None;
    if let Some(path) = &p.path {
        let up = Vec3::new(best.up[0], best.up[1], best.up[2]);
        let axis = up.cross(Vec3::Z);
        let angle = up.dot(Vec3::Z).clamp(-1.0, 1.0).acos();
        let turn = if axis.length() < 1e-9 {
            if up.z > 0.0 {
                Transform3::IDENTITY
            } else {
                Transform3::rotation(Vec3::X, std::f64::consts::PI)
            }
        } else {
            Transform3::rotation(axis, angle)
        };
        let mut m = mesh.transformed(&turn);
        let z0 = m.bbox().min.z;
        m.transform(&Transform3::translation(Vec3::new(0.0, 0.0, -z0)));
        if !s.dry_run {
            let mut bytes = Vec::new();
            kernel_api::io::write_stl_binary(&m, &mut bytes).map_err(fail)?;
            std::fs::write(path, &bytes).map_err(|e| fail(format!("{path}: {e}")))?;
        }
        written = Some(path.clone());
    }
    Ok(PrintResult {
        body,
        best,
        others,
        as_is,
        self_support_deg: SELF_SUPPORT_DEG,
        draft_deg: DRAFT_DEG,
        notes,
        path: written,
    })
}

pub(crate) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.print.advice",
        "Advice to print a wax or resin model",
        "For printing the model yourself (settings open, as cast): ranks 26 \
         orientations of a metal `body` and gives the best one (`up`, the direction away \
         from the build plate, and its tilt), its local minima (each starts an island \
         and needs a support) and its overhangs (faces down at less than 19° from the \
         horizontal), the prongs within 5° of the print direction (they want a 5° \
         draft), and the part as it is for comparison. Supports are left to the \
         printer's software (touch points down to 0.3 mm). With `path` (.stl), writes \
         the model turned and standing on z = 0, without supports. Sources: Formlabs \
         jewellery guide and design specifications. Nothing in the part changes.",
        Risk::Read,
        vec![
            ("Best orientation of the only body", json!({})),
            (
                "Oriented STL of Ring1",
                json!({"body": "Ring1", "path": "ring-print.stl"}),
            ),
        ],
        advice,
    ));
}
