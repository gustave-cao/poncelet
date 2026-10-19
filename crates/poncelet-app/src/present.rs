//! How Poncelet presents its objects in the properties panel: feature parameters are
//! editable expressions (`distance`, `radius`, `angle`… — edits become
//! `core.property.set`), references show the name of the referenced object, edge
//! selections are listed by persistent name, the stored mesh of an imported body is
//! summarised, and the rollback marker is hidden.

use crate::model::ROLLBACK_PROP;
use gustave_document::{Document, Object, Value};
use gustave_shell::ObjectPresenter;
use gustave_widgets::property_grid::{PropRow, PropValue};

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
        match (key, value) {
            (ROLLBACK_PROP, _) => Some(Vec::new()),
            (_, Value::Ref(id)) => {
                let name = doc
                    .get(*id)
                    .map(|o| o.name.clone())
                    .unwrap_or_else(|| id.to_string());
                Some(vec![PropRow::read_only(key, key, PropValue::Mono(name))])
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
            ("edges", Value::Json(serde_json::Value::Array(list))) => {
                let names: Vec<String> = list
                    .iter()
                    .map(|e| {
                        let kind = e.get("select").and_then(|s| s.as_str()).unwrap_or("edge");
                        let id = e.get("id").and_then(|s| s.as_str()).unwrap_or("?");
                        if kind == "face" {
                            format!("[{id}]")
                        } else {
                            id.to_string()
                        }
                    })
                    .collect();
                Some(
                    names
                        .into_iter()
                        .enumerate()
                        .map(|(i, n)| {
                            PropRow::read_only(
                                &format!("edges.{i}"),
                                &format!("{key} {i}"),
                                PropValue::Mono(n),
                            )
                        })
                        .collect(),
                )
            }
            _ => None,
        }
    }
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
        assert_eq!(target.value, PropValue::Mono("Plate".into()));
        let radius = rows
            .iter()
            .find(|r| r.key == "prop.radius")
            .expect("radius");
        assert!(radius.editable);
        assert_eq!(
            rows.iter().filter(|r| r.key.starts_with("edges.")).count(),
            4
        );
        assert!(rows.iter().all(|r| r.key != ROLLBACK_PROP));
    }
}
