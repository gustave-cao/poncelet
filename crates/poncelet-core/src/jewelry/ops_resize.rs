//! `design.ring.resize`: the same ring at another size (doc 23, A-24).
//!
//! Conception (français) : la bague est paramétrique, mais ses pierres sont posées à une
//! hauteur absolue (`plane_offset`) : changer seulement le diamètre les laisserait
//! flotter au-dessus du métal ou s'y enfoncer. L'opération change le diamètre **et**
//! remonte (ou descend) de la même quantité les pierres posées sur la bague ; les sertis,
//! les pierres d'un halo et la tête suivent leur pierre. Elle dit ensuite :
//! - ce qui a suivi (pierres déplacées, sertis reconstruits) ;
//! - ce qui ne peut pas suivre : un apprêt ou une autre fonction posée à des cotes
//!   absolues sur l'anneau, un diamètre donné par une expression (remplacé), l'écart d'un
//!   rang autour de l'anneau (les pierres gardent leur angle : l'écart grandit ou
//!   rétrécit ; le nombre de pierres ne change pas) ;
//! - les problèmes que le contrôle avant la fonte voit sur la bague à la nouvelle taille
//!   (pierres qui se touchent, culasse dans le doigt, fonction en erreur).
//!
//! Le tout est une seule étape d'annulation ; l'essai à blanc (`dry_run`) donne la même
//! liste sans rien changer. Une alliance complète ne se remet pas à taille une fois
//! coulée (Blue Nile) : c'est ici, avant la fonte, qu'il faut le faire.

use super::{RingSizeParams, expr_value, fail, ring_sizes};
use crate::jewelry::casting::{self, gem_info};
use crate::jewelry::{FINDING_KIND, GEM_KIND, RING_KIND, SETTING_KIND};
use gustave_api::{OpError, Registry, Risk, Session, TypedOp};
use gustave_document::{Fault, Value};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

fn resize_fault(key: &str, message: impl Into<String>) -> OpError {
    OpError::Failed(Fault::new(crate::codes::RING_INVALID, message).with("key", key))
}

#[derive(Deserialize, JsonSchema)]
pub(super) struct ResizeParams {
    /// Ring shank to resize (default: the only ring of the part).
    #[serde(default)]
    ring: Option<String>,
    /// New size: `size` with `system`, or `diameter` / `circumference` (mm).
    #[serde(flatten)]
    size: RingSizeParams,
}

/// One thing that changed, or could not follow.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub(super) struct ResizeNote {
    /// Stable kind: `moved` (a stone raised or lowered with the band), `rebuilt` (a
    /// setting that follows its stone), `fixed_position` (a finding or another feature
    /// placed at absolute coordinates on the band: check it), `expression_replaced` (the
    /// diameter was an expression), `row_gap` (stones round the band: their gap
    /// changes, their number does not), `not_resizable` (full eternity: the cast band
    /// cannot be resized later).
    kind: String,
    /// Feature concerned.
    feature: Option<String>,
    /// Values (`moved_mm`, `gap_change_mm`, `stones`…).
    values: BTreeMap<String, f64>,
    /// English sentence.
    message: String,
}

fn note(kind: &str, feature: Option<&str>, values: &[(&str, f64)], message: String) -> ResizeNote {
    ResizeNote {
        kind: kind.into(),
        feature: feature.map(str::to_string),
        values: values.iter().map(|(k, v)| ((*k).to_string(), *v)).collect(),
        message,
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub(super) struct ResizeResult {
    /// Ring shank resized.
    ring: String,
    /// Sizes before.
    before: super::super::ring::RingSizes,
    /// Sizes after.
    after: super::super::ring::RingSizes,
    /// Radial change of the band (mm): half the change of diameter.
    radial_mm: f64,
    /// Metal of the ring body before and after (g, settings as they are).
    mass_before_g: Option<f64>,
    /// See `mass_before_g`.
    mass_after_g: Option<f64>,
    /// Stones raised or lowered with the band.
    moved: Vec<String>,
    /// What followed and what could not.
    notes: Vec<ResizeNote>,
    /// Problems of the casting check on the ring body at the new size (stones that
    /// touch, culet in the finger, features in error…).
    issues: Vec<casting::Issue>,
}

fn real(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Real(x) => Some(*x),
        Value::Int(i) => Some(*i as f64),
        Value::Quantity(q) => Some(q.base_value()),
        _ => None,
    }
}

fn ring_body_mass(s: &mut Session, ring: &str) -> Option<f64> {
    let body = crate::find_body(&s.doc, ring).ok()?.name;
    super::super::ops_casting::metal_volumes(s)
        .into_iter()
        .find(|(b, ..)| *b == body)
        .map(|(_, _, density, v)| v / 1000.0 * density)
}

/// Stones posed on the band (default plane, not following another stone, centre near
/// the band) with their world centre.
fn stones_on(s: &Session, inside: f64, width: f64) -> Vec<(String, [f64; 3])> {
    s.doc
        .objects()
        .filter(|o| o.kind == GEM_KIND)
        .filter(|o| !o.props.contains_key("face") && !o.props.contains_key("follow"))
        .filter(|o| match o.props.get("plane") {
            None => true,
            Some(Value::Text(t)) => t.eq_ignore_ascii_case("xy"),
            _ => false,
        })
        .filter_map(|o| {
            let info = gem_info(s, &o.name)?;
            let c = [
                info.transform[0][3],
                info.transform[1][3],
                info.transform[2][3],
            ];
            let rho = c[0].hypot(c[2]);
            // Au-dessus de l'intérieur de l'anneau, jusqu'à une tête haute ; sur sa largeur.
            let on = rho > inside / 2.0 - 0.5 && rho < inside / 2.0 + 20.0 && c[1].abs() < width;
            on.then(|| (o.name.clone(), c))
        })
        .collect()
}

/// Neighbouring stones round the band (angle about Y), with the angle between them.
fn ring_neighbours(stones: &[(String, [f64; 3])]) -> (Vec<(usize, usize, f64)>, bool) {
    let mut a: Vec<(usize, f64)> = stones
        .iter()
        .enumerate()
        .map(|(i, (_, c))| (i, c[0].atan2(c[2])))
        .collect();
    a.sort_by(|x, y| x.1.total_cmp(&y.1));
    let n = a.len();
    if n < 3 {
        return (Vec::new(), false);
    }
    let mut pairs: Vec<(usize, usize, f64)> = (1..n)
        .map(|k| (a[k - 1].0, a[k].0, a[k].1 - a[k - 1].1))
        .collect();
    let wrap = a[0].1 + 2.0 * std::f64::consts::PI - a[n - 1].1;
    // Un pas régulier : le rang fait le tour quand le dernier écart ressemble aux autres.
    let pitch = pairs.iter().map(|p| p.2).fold(f64::INFINITY, f64::min);
    let full = wrap < pitch * 1.5;
    if full {
        pairs.push((a[n - 1].0, a[0].0, wrap));
    }
    // Seules les voisines proches forment un rang (pas une pierre de centre et une
    // pierre de côté éloignée).
    pairs.retain(|p| p.2 < pitch * 1.5);
    (pairs, full)
}

pub(super) fn resize(s: &mut Session, p: ResizeParams) -> Result<ResizeResult, OpError> {
    crate::ops::recompute(s);
    let ring = match &p.ring {
        Some(r) => r.clone(),
        None => {
            let rings: Vec<String> = s
                .doc
                .objects()
                .filter(|o| o.kind == RING_KIND)
                .map(|o| o.name.clone())
                .collect();
            match rings.as_slice() {
                [one] => one.clone(),
                // Rien à choisir encore : valeur manquante, pas une erreur rouge (R-1131).
                _ => {
                    return Err(crate::ops::missing_value(
                        "ring",
                        "give the ring shank (`ring`): the part has none or several",
                    ));
                }
            }
        }
    };
    let ro = s
        .doc
        .by_name(&ring)
        .filter(|o| o.kind == RING_KIND)
        .cloned()
        .ok_or_else(|| resize_fault("ring", format!("`{ring}` is not a ring shank")))?;
    let outs = s.doc.outputs(ro.id);
    let old_d = real(outs.and_then(|o| o.get("inside_diameter")))
        .ok_or_else(|| resize_fault("ring", format!("ring `{ring}` has no geometry")))?;
    let width = real(outs.and_then(|o| o.get("top_width")))
        .or_else(|| real(outs.and_then(|o| o.get("width"))))
        .unwrap_or(2.5);
    let after = ring_sizes(&p.size)?;
    // Arrondi comme à la création de la bague : la taille actuelle ne change rien.
    let new_d = super::round_mm(after.diameter_mm);
    let delta = (new_d - old_d) / 2.0;
    let before = super::super::ring::sizes(old_d * std::f64::consts::PI);
    let mass_before = ring_body_mass(s, &ring);
    let mut notes = Vec::new();
    if matches!(ro.props.get("diameter"), Some(Value::Expr(_))) {
        notes.push(note(
            "expression_replaced",
            Some(&ring),
            &[],
            format!("the diameter of `{ring}` was an expression: it is replaced by {new_d} mm"),
        ));
    }
    let stones = stones_on(s, old_d, width + 4.0);
    let (pairs, full) = ring_neighbours(&stones);
    // Écart de deux voisines : la corde entre leurs centres change de 2 sin(θ/2) Δ.
    let gap_change = pairs
        .iter()
        .map(|(_, _, t)| 2.0 * (t / 2.0).sin() * delta)
        .fold(None, |m: Option<f64>, x| {
            Some(m.map_or(x, |m| if x.abs() < m.abs() { x } else { m }))
        });
    // Pierres posées à une hauteur absolue : leur `plane_offset` change de Δ.
    let mut moves: Vec<(gustave_document::ObjectId, String, Value)> = Vec::new();
    for (name, _) in &stones {
        let Some(o) = s.doc.by_name(name) else {
            continue;
        };
        let old = match o.props.get("plane_offset") {
            None => 0.0,
            Some(v) => match real(Some(v)) {
                Some(x) => x,
                None => {
                    notes.push(note(
                        "fixed_position",
                        Some(name),
                        &[],
                        format!(
                            "the height of `{name}` is an expression: it is left as it is; \
                             add {delta:.3} mm to it"
                        ),
                    ));
                    continue;
                }
            },
        };
        let new = ((old + delta) * 1000.0).round() / 1000.0;
        moves.push((
            o.id,
            name.clone(),
            expr_value(&json!(new), "plane_offset", "mm")?,
        ));
    }
    // Ce qui suit sa pierre, et ce qui reste à des cotes absolues sur l'anneau.
    let moved_ids: Vec<gustave_document::ObjectId> = moves.iter().map(|m| m.0).collect();
    let ring_body = crate::find_body(&s.doc, &ring).map_err(fail)?;
    for o in s.doc.objects() {
        if o.kind == SETTING_KIND {
            if let Some(Value::Ref(g)) = o.props.get("gem")
                && moved_ids.contains(g)
            {
                notes.push(note(
                    "rebuilt",
                    Some(&o.name),
                    &[],
                    format!("`{}` follows its stone", o.name),
                ));
            }
            continue;
        }
        let targets_ring = matches!(o.props.get("target"), Some(Value::Ref(t)) if *t == ro.id);
        let in_body = ring_body.features.contains(&o.name) && o.id != ro.id;
        if (o.kind == FINDING_KIND && targets_ring)
            || (in_body && !super::super::is_jewelry_kind(&o.kind))
        {
            notes.push(note(
                "fixed_position",
                Some(&o.name),
                &[],
                format!(
                    "`{}` is placed at fixed coordinates on the band: check it at the new size",
                    o.name
                ),
            ));
        }
    }
    if let Some(g) = gap_change
        && g.abs() >= 0.005
    {
        notes.push(note(
            "row_gap",
            None,
            &[("gap_change_mm", g), ("stones", stones.len() as f64)],
            format!(
                "the stones round the band keep their angle: the gap between them changes by \
                 {g:+.2} mm; make the row again to change their number"
            ),
        ));
    }
    if full {
        notes.push(note(
            "not_resizable",
            None,
            &[],
            "stones all around the band: once cast, it cannot be resized; it is made at \
             this size"
                .into(),
        ));
    }
    let mark = s.doc.begin_group();
    let ring_id = ro.id;
    let diameter = expr_value(&json!(new_d), "diameter", "mm")?;
    let origin = s.origin.clone();
    let applied = s
        .doc
        .transact(format!("Resize {ring}"), origin.clone(), |t| {
            t.set(ring_id, "diameter", Some(diameter))?;
            for (id, _, v) in &moves {
                t.set(*id, "plane_offset", Some(v.clone()))?;
            }
            Ok::<(), gustave_document::DocError>(())
        });
    if let Err(e) = applied {
        let _ = s.doc.abort_group(mark);
        return Err(e.into());
    }
    crate::ops::recompute(s);
    let t = casting::preset("standard").ok_or_else(|| fail("no casting preset"))?;
    let body = ring_body.name.clone();
    let keep = [
        "stones_overlap",
        "stones_close",
        "finger",
        "feature_error",
        "shells",
    ];
    let mut issues: Vec<casting::Issue> = casting::check_as_is(s, None, &t)
        .into_iter()
        .map(|(i, _)| i)
        .filter(|i| keep.contains(&i.kind.as_str()))
        .filter(|i| {
            i.body.as_deref().is_none_or(|b| b == body)
                || i.feature
                    .as_deref()
                    .is_some_and(|f| stones.iter().any(|(n, _)| n == f))
        })
        .collect();
    issues.sort_by_key(|i| i.severity != "error");
    // Doc 24, F-14 : des pierres d'un rang qui se chevauchent à la nouvelle taille ne se
    // sertissent pas ; la mise à taille est refusée, le rang est à refaire.
    let overlap = issues.iter().filter(|i| i.kind == "stones_overlap").count();
    if overlap > 0 {
        let _ = s.doc.abort_group(mark);
        crate::ops::recompute(s);
        return Err(OpError::Failed(
            Fault::new(
                crate::codes::RESIZE_ROW_OVERLAP,
                format!(
                    "at FR {} the stones of the band overlap ({overlap} pair(s)): rebuild \
                     the row at the new size (design.gem.row: fewer stones), or keep the size",
                    after.fr
                ),
            )
            .with("pairs", overlap as i64)
            .with("size", after.fr.as_str()),
        ));
    }
    s.doc
        .commit_group(mark, format!("Resize {ring} to FR {}", after.fr), origin)
        .map_err(OpError::from)?;
    let moved: Vec<String> = moves.iter().map(|m| m.1.clone()).collect();
    for m in &moved {
        notes.insert(
            0,
            note(
                "moved",
                Some(m),
                &[("moved_mm", delta)],
                format!("`{m}` moves {delta:+.3} mm with the band"),
            ),
        );
    }
    let mass_after = ring_body_mass(s, &ring);
    Ok(ResizeResult {
        ring,
        before,
        after,
        radial_mm: delta,
        mass_before_g: mass_before,
        mass_after_g: mass_after,
        moved,
        notes,
        issues,
    })
}

pub(super) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.ring.resize",
        "Resize a ring",
        "Changes the size of a design.ring (`size` with `system`, or `diameter`) and \
         moves the stones posed on the band by the same radial amount, so they stay on \
         the metal; their settings, halos and heads follow. Lists what changed and what \
         could not follow: findings or features at fixed coordinates on the band, a \
         diameter given as an expression, the gap of a row round the band (its stones \
         keep their angle and number), a full eternity (not resizable once cast). Then \
         gives the casting-check problems of the ring at the new size (stones that \
         touch, culet in the finger). One undo step; a dry run lists the same without \
         changing anything.",
        Risk::Write,
        vec![
            ("The ring at a French 56", json!({"size": "56"})),
            (
                "Ring2 at a US 6½",
                json!({"ring": "Ring2", "system": "us", "size": "6 1/2"}),
            ),
        ],
        resize,
    ));
}
