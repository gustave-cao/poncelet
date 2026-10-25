//! Listes de contraintes du panneau de propriétés (revue doc 19, lot 1a).
//!
//! - R-104 : les contraintes de l'entité sélectionnée sont listées, chacune avec un bouton
//!   « Retirer » (`sketch.delete`, une étape d'annulation) ;
//! - R-105 : les contraintes en trop d'une esquisse sur-contrainte (sorties `redundant` et
//!   `conflicting`, ou paramètres de la faute `SKETCH_OVER_CONSTRAINED`) sont désignées,
//!   retirables de la même façon. Le canevas les surligne avec la même couleur.

use gustave_document::{Document, Object};
use gustave_shell::ShellRequest;
use gustave_sketch::{Constraint, ConstraintId, EntityId, EntityKind, Sketch};
use gustave_widgets::Msg;
use gustave_widgets::controls::{self, Button};
use serde_json::json;

/// Label of a constraint in the lists.
pub fn constraint_label(s: &Sketch, id: ConstraintId, c: &Constraint) -> String {
    format!("#{} · {}", id.0, kind_text(s, c))
}

/// Kind of a constraint in the interface language (« Horizontale », « Cote 12 mm »).
fn kind_text(s: &Sketch, c: &Constraint) -> String {
    let geometric = match c {
        Constraint::Horizontal { .. } => Some(Msg::SkConstrainHorizontal),
        Constraint::Vertical { .. } => Some(Msg::SkConstrainVertical),
        Constraint::Parallel { .. } => Some(Msg::SkConstrainParallel),
        Constraint::Perpendicular { .. } => Some(Msg::SkConstrainPerpendicular),
        Constraint::EqualLength { .. } | Constraint::EqualRadius { .. } => {
            Some(Msg::SkConstrainEqual)
        }
        Constraint::Coincident { .. } => Some(Msg::SkConstrainCoincident),
        Constraint::PointOnLine { .. } | Constraint::PointOnCircle { .. } => {
            Some(Msg::SkConstraintOnCurve)
        }
        Constraint::TangentLineCircle { .. } | Constraint::TangentCircles { .. } => {
            Some(Msg::SkConstrainTangent)
        }
        Constraint::Midpoint { .. } => Some(Msg::SkConstrainMidpoint),
        Constraint::Symmetric { .. } => Some(Msg::SkConstrainSymmetric),
        Constraint::Fixed { .. } => Some(Msg::SkConstrainFix),
        _ => None,
    };
    match geometric {
        Some(m) => m.text().to_string(),
        None if c.value().is_some() => {
            let v = s.measure(c).or(c.value()).unwrap_or_default();
            // Même format que le canevas : `12,5 mm`, `30°` (R-1126).
            Msg::SkConstraintDimension
                .fmt(&[&gustave_canvas2d::scene::value_text(v, c.is_angular())])
        }
        None => Msg::SkConstraintOther.fmt(&[&c.kind_name()]),
    }
}

/// Readable name of an entity (« Ligne 2 », « Axe X (référence) »), numbered as in the
/// tree (R-1110).
fn entity_name(s: &Sketch, entity: EntityId) -> String {
    let Some(e) = s.entity(entity) else {
        return format!("#{}", entity.0);
    };
    let kind = match e.kind {
        EntityKind::Point { .. } => Msg::Point,
        EntityKind::Line { .. } => Msg::Line,
        EntityKind::Circle { .. } => Msg::Circle,
        EntityKind::Arc { .. } => Msg::Arc,
    }
    .text();
    match gustave_shell::doc_view::entity_number(s, entity.0) {
        Some(n) => format!("{kind} {n}"),
        None => Msg::EntityReference.fmt(&[&kind]),
    }
}

/// Title of the section of a selected constraint: « Contrainte : Horizontale · Ligne 2 »
/// (revue doc 19, vague de contrôle, R-1120).
pub fn constraint_title(s: &Sketch, c: &Constraint) -> String {
    let names: Vec<String> = c
        .entities()
        .into_iter()
        .map(|e| entity_name(s, e))
        .collect();
    Msg::SkConstraintSection.fmt(&[&kind_text(s, c), &names.join(", ")])
}

/// Section of the constraint symbol selected in the canvas, removable (R-1120).
pub fn constraint_section(
    ui: &mut egui::Ui,
    doc: &Document,
    o: &Object,
    constraint: u32,
    requests: &mut Vec<ShellRequest>,
) {
    let Some(s) = gustave_sketch_tools::sketch_of(doc, &o.name) else {
        return;
    };
    let Some(c) = s.constraint(ConstraintId(constraint)) else {
        return;
    };
    ui.add_space(10.0);
    controls::section_header(ui, &constraint_title(&s, c));
    rows(ui, o, &s, &[ConstraintId(constraint)], requests);
}

/// Constraints of `entity` (directly, or through its end points) in `s`, sorted by id.
pub fn entity_constraints(s: &Sketch, entity: u32) -> Vec<ConstraintId> {
    let mut related = vec![EntityId(entity)];
    // Une ligne ou un arc porte aussi les contraintes de ses points (coïncidences…).
    match s.entity(EntityId(entity)).map(|e| &e.kind) {
        Some(&EntityKind::Line { start, end }) => {
            related.extend([start.entity(), end.entity()]);
        }
        Some(&EntityKind::Circle { center, .. }) => related.push(center.entity()),
        Some(&EntityKind::Arc {
            center, start, end, ..
        }) => related.extend([center.entity(), start.entity(), end.entity()]),
        _ => {}
    }
    let mut out: Vec<ConstraintId> = s
        .constraints()
        .filter(|(_, c)| c.entities().iter().any(|e| related.contains(e)))
        .map(|(id, _)| id)
        .collect();
    out.sort_unstable_by_key(|id| id.0);
    out
}

fn remove_request(sketch: &str, constraint: u32) -> ShellRequest {
    ShellRequest::Execute {
        op: "sketch.delete".into(),
        params: json!({"sketch": sketch, "entities": [], "constraints": [constraint]}),
    }
}

fn rows(
    ui: &mut egui::Ui,
    o: &Object,
    s: &Sketch,
    ids: &[ConstraintId],
    requests: &mut Vec<ShellRequest>,
) {
    for id in ids {
        let Some(c) = s.constraint(*id) else {
            continue;
        };
        ui.horizontal(|ui| {
            if Button::new(Msg::SkConstraintRemove.text())
                .height(22.0)
                .show(ui)
                .clicked()
            {
                requests.push(remove_request(&o.name, id.0));
            }
            controls::label(ui, constraint_label(s, *id, c));
        });
    }
}

/// Extra (redundant or conflicting) constraints of an over-constrained sketch (R-105).
pub fn faulty_section(
    ui: &mut egui::Ui,
    doc: &Document,
    o: &Object,
    requests: &mut Vec<ShellRequest>,
) {
    let faulty = gustave_canvas2d::scene::faulty_constraints(doc, o.id, doc.outputs(o.id));
    if faulty.is_empty() {
        return;
    }
    let Some(s) = gustave_sketch_tools::sketch_of(doc, &o.name) else {
        return;
    };
    ui.add_space(6.0);
    controls::muted(ui, Msg::SkFaultyConstraints.text());
    let ids: Vec<ConstraintId> = faulty.into_iter().map(ConstraintId).collect();
    rows(ui, o, &s, &ids, requests);
}

/// Constraints of the selected entity, each removable (R-104).
pub fn entity_section(
    ui: &mut egui::Ui,
    doc: &Document,
    o: &Object,
    entity: u32,
    requests: &mut Vec<ShellRequest>,
) {
    let Some(s) = gustave_sketch_tools::sketch_of(doc, &o.name) else {
        return;
    };
    if s.entity(EntityId(entity)).is_none() {
        return;
    }
    ui.add_space(10.0);
    controls::section_header(ui, &Msg::SkEntityConstraints.fmt(&[&entity]));
    let ids = entity_constraints(&s, entity);
    if ids.is_empty() {
        controls::muted(ui, Msg::SkEntityConstraintsNone.text());
    }
    rows(ui, o, &s, &ids, requests);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gustave_math::Point2;

    #[test]
    fn a_line_lists_its_own_and_its_end_points_constraints() {
        let mut s = Sketch::new();
        let a = s.add_point(Point2::new(0.0, 0.0));
        let b = s.add_point(Point2::new(10.0, 1.0));
        let l = s.add_line(a, b).expect("line");
        let c = s.add_point(Point2::new(20.0, 5.0));
        let h = s
            .add_constraint(Constraint::Horizontal { line: l })
            .expect("h");
        let f = s
            .add_constraint(Constraint::Fixed {
                point: a,
                at: Point2::new(0.0, 0.0),
            })
            .expect("fix");
        let _other = s
            .add_constraint(Constraint::Fixed {
                point: c,
                at: Point2::new(20.0, 5.0),
            })
            .expect("fix c");
        assert_eq!(entity_constraints(&s, l.entity().0), vec![h, f]);
        let label = constraint_label(&s, h, s.constraint(h).expect("h"));
        assert!(
            label.ends_with(Msg::SkConstrainHorizontal.text()),
            "{label}"
        );
    }
}
