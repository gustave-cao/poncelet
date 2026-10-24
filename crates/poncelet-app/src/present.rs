//! How Poncelet presents its objects in the properties panel: feature parameters are
//! editable expressions (`distance`, `radius`, `angle`… — edits become
//! `core.property.set`), references show the name of the referenced object, edge
//! selections are summarised (their persistent names in the tooltip), the stored mesh of
//! an imported body is summarised. Labels are business words in the interface language
//! (doc 17 E-42), never the internal keys.

use gustave_document::{Document, Object, Value};
use gustave_shell::ObjectPresenter;
use gustave_shell::doc_view::default_property_row;
use gustave_widgets::Msg;
use gustave_widgets::property_grid::{PropRow, PropValue};

/// Business label of a feature property (`None`: unknown key, shown as is).
pub fn field_label(key: &str) -> Option<Msg> {
    Some(match key {
        "target" => Msg::FieldTarget,
        "profile" => Msg::FieldProfile,
        "operation" => Msg::FieldOperation,
        "extent" => Msg::FieldExtent,
        "direction" => Msg::FieldDirection,
        "distance" => Msg::FieldDistance,
        "draft" => Msg::FieldDraft,
        "symmetric" => Msg::FieldSymmetric,
        "plane" => Msg::FieldSketchPlane,
        "plane_offset" => Msg::FieldPlaneOffset,
        "up_to" | "up_to_face" => Msg::FieldUpTo,
        "radius" => Msg::FieldRadius,
        "angle" => Msg::FieldAngle,
        "axis" => Msg::FieldAxis,
        "edges" => Msg::FieldEdges,
        "faces" => Msg::FieldFaces,
        "face" => Msg::FieldFace,
        "reference_face" => Msg::FieldReferenceFace,
        "tolerance" => Msg::FieldTolerance,
        "thickness" => Msg::FieldThickness,
        "depth" => Msg::FieldDepth,
        "count" | "count2" => Msg::FieldCount,
        "spacing" | "spacing2" => Msg::FieldSpacing,
        "pattern" => Msg::FieldPattern,
        "seeds" => Msg::FieldSeeds,
        "method" => Msg::FieldMethod,
        "base" => Msg::FieldBase,
        "flip" => Msg::FieldFlip,
        "points" => Msg::FieldPoints,
        "planes" => Msg::FieldPlanes,
        "positions" => Msg::FieldPositions,
        "sketch" => Msg::FieldFromSketch,
        "designation" => Msg::FieldDesignation,
        "starts" => Msg::FieldStarts,
        "length" => Msg::FieldLength,
        "material" => Msg::FieldMaterial,
        "vertex" => Msg::FieldVertex,
        "edge" => Msg::FieldEdge,
        // Assemblages : occurrence, composant, liaison (doc 17 E-42).
        "component" => Msg::FieldComponent,
        "placement" => Msg::FieldPlacement,
        "fixed" => Msg::FieldFixed,
        "path" => Msg::FieldPartFile,
        "snapshot" => Msg::FieldSnapshot,
        "mate" => Msg::FieldMateKind,
        "occurrence1" => Msg::FieldFirstOccurrence,
        "occurrence2" => Msg::FieldSecondOccurrence,
        "offset" => Msg::FieldOffset,
        _ => return None,
    })
}

/// Feature properties that only accept a strictly positive value.
pub const POSITIVE_KEYS: &[&str] = &["radius", "thickness", "length"];

/// Presenter of Poncelet's objects.
#[derive(Debug, Clone, Copy, Default)]
pub struct PonceletPresenter;

impl ObjectPresenter for PonceletPresenter {
    fn property_rows(
        &self,
        doc: &Document,
        _object: &Object,
        key: &str,
        value: &Value,
    ) -> Option<Vec<PropRow>> {
        let label = field_label(key).map_or(key, |m| m.text());
        match (key, value) {
            (_, Value::Ref(id)) => {
                let name = doc
                    .get(*id)
                    .map(|o| o.name.clone())
                    .unwrap_or_else(|| id.to_string());
                Some(vec![PropRow::read_only(key, label, PropValue::Text(name))])
            }
            ("mesh", Value::Json(j)) => {
                let tris = j
                    .get("triangles")
                    .and_then(|t| t.as_array())
                    .map_or(0, |t| t.len() / 3);
                Some(vec![PropRow::read_only(
                    key,
                    key,
                    PropValue::Text(format!("{tris} triangles")),
                )])
            }
            // Position d'une occurrence : origine et rotation, pas le repère brut.
            ("placement", Value::Json(j)) => Some(vec![PropRow::read_only(
                key,
                label,
                PropValue::Text(placement_text(j)),
            )]),
            // Copie de la pièce insérée : un résumé (le contenu reste dans le fichier).
            ("snapshot", Value::Json(_)) => Some(vec![PropRow::read_only(
                key,
                label,
                PropValue::Text(Msg::SnapshotText.text().to_string()),
            )]),
            // Pose relative mémorisée d'une liaison : interne, non affichée.
            ("relative", Value::Json(_)) => Some(Vec::new()),
            ("mate", Value::Text(t)) => Some(vec![PropRow::read_only(
                key,
                label,
                PropValue::Text(crate::model::mate_label(t).to_string()),
            )]),
            // Sélection d'arêtes : un résumé, les noms persistants restent dans l'arbre
            // de réparation et l'infobulle de la vue (pas d'identifiant interne affiché).
            ("edges", Value::Json(serde_json::Value::Array(list))) => {
                Some(vec![PropRow::read_only(
                    "edges",
                    label,
                    PropValue::Text(Msg::EdgesCount.fmt(&[&list.len()])),
                )])
            }
            _ if field_label(key).is_some() => {
                let mut row = default_property_row(key, value);
                row.label = label.to_string();
                // Grandeurs strictement positives : un rayon négatif est refusé dans le
                // champ, avant d'atteindre le document (R-303, reste de R-007).
                if row.editable && POSITIVE_KEYS.contains(&key) {
                    row = row.positive();
                }
                Some(vec![row])
            }
            _ => None,
        }
    }
}

/// « Origine (10, 0, 5) mm · rotation 90° » for a `placement` pose (`origin`, `x`, `y`).
fn placement_text(j: &serde_json::Value) -> String {
    let v = |k: &str| -> Option<[f64; 3]> {
        let a = j.get(k)?.as_array()?;
        Some([
            a.first()?.as_f64()?,
            a.get(1)?.as_f64()?,
            a.get(2)?.as_f64()?,
        ])
    };
    let (Some(o), Some(x), Some(y)) = (v("origin"), v("x"), v("y")) else {
        return j.to_string();
    };
    let n = |a: [f64; 3]| {
        let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-12);
        [a[0] / l, a[1] / l, a[2] / l]
    };
    let (x, y) = (n(x), n(y));
    let z = [
        x[1] * y[2] - x[2] * y[1],
        x[2] * y[0] - x[0] * y[2],
        x[0] * y[1] - x[1] * y[0],
    ];
    // Angle de la rotation : trace de la matrice (colonnes x, y, z).
    let c = ((x[0] + y[1] + z[2] - 1.0) / 2.0).clamp(-1.0, 1.0);
    let deg = c.acos().to_degrees();
    let f = |v: f64| {
        let t = format!("{:.3}", if v.abs() < 5e-4 { 0.0 } else { v });
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    let rot = if deg < 0.01 {
        Msg::PlacementNoRotation.text().to_string()
    } else {
        Msg::PlacementRotation.fmt(&[&f(deg)])
    };
    Msg::PlacementText.fmt(&[&f(o[0]), &f(o[1]), &f(o[2]), &rot])
}

#[cfg(test)]
mod tests {
    use super::*;
    use gustave_shell::doc_view::{Selection, property_sections_with};

    #[test]
    fn design_properties_are_presented() {
        let h = crate::model::tests_support::plate_with_fillet();
        let doc = h.doc();
        let fillet = doc.by_name("Fillet1").expect("fillet");
        let sel = Selection {
            object: Some(fillet.id.to_string()),
            entity: None,
        };
        let rows: Vec<PropRow> = property_sections_with(doc, &sel, &PonceletPresenter)
            .into_iter()
            .flat_map(|s| s.rows)
            .collect();
        let target = rows.iter().find(|r| r.key == "target").expect("target");
        assert_eq!(target.value, PropValue::Text("Plate".into()));
        assert_eq!(target.label, Msg::FieldTarget.text());
        let radius = rows
            .iter()
            .find(|r| r.key == "prop.radius")
            .expect("radius");
        assert!(radius.editable);
        assert_eq!(radius.label, Msg::FieldRadius.text());
        let edges = rows.iter().find(|r| r.key == "edges").expect("edges");
        assert_eq!(edges.value, PropValue::Text(Msg::EdgesCount.fmt(&[&4])));
    }

    #[test]
    fn occurrence_placement_reads_as_origin_and_rotation() {
        let j = serde_json::json!({"origin": [10, 0, 5], "x": [0, 1, 0], "y": [-1, 0, 0]});
        let t = placement_text(&j);
        assert!(t.contains("10, 0, 5"), "{t}");
        assert!(t.contains("90"), "{t}");
        let j = serde_json::json!({"origin": [0, 0, 0], "x": [1, 0, 0], "y": [0, 1, 0]});
        assert!(placement_text(&j).contains(Msg::PlacementNoRotation.text()));
    }
}
