//! Extra sections of the properties panel: constraint diagnosis of a sketch with the
//! suggested missing constraints, material and physical properties of a body.
//!
//! Conception (français) : les suggestions sont calculées sur l'esquisse résolue du
//! document (sortie `solved` de l'objet, `Sketch::suggest_constraints`), une fois par
//! révision du document ; « Ajouter » exécute `sketch.add_constraint`, « Tout ajouter »
//! un `core.batch` (une seule étape d'annulation). Les propriétés de masse viennent du
//! fil de calcul (masse unitaire du solide, mise à l'échelle par la densité du corps) :
//! rien n'est recalculé sur le fil d'interface.

use crate::model::{BodyView, UnitMass};
use gustave_canvas2d::ConstraintStatus;
use gustave_canvas2d::display::status_color;
use gustave_document::{Document, Object, ObjectId, Value};
use gustave_shell::ShellRequest;
use gustave_sketch::{Constraint, Sketch, Suggestion};
use gustave_widgets::Msg;
use gustave_widgets::controls::{self, Button};
use serde_json::json;

/// Suggestions of the selected sketch, cached per document revision.
#[derive(Default)]
pub struct SketchSuggestions {
    cache: Option<(u64, ObjectId, Vec<Suggestion>)>,
}

impl SketchSuggestions {
    /// Suggestions for the sketch object `o` at document revision `revision`.
    pub fn get(&mut self, doc: &Document, o: &Object, revision: u64) -> &[Suggestion] {
        let fresh = self
            .cache
            .as_ref()
            .is_some_and(|(r, id, _)| *r == revision && *id == o.id);
        if !fresh {
            self.cache = Some((revision, o.id, suggestions_of(doc, o.id)));
        }
        self.cache.as_ref().map(|c| c.2.as_slice()).unwrap_or(&[])
    }
}

/// Suggested constraints of a solved sketch object (empty if it did not solve).
pub fn suggestions_of(doc: &Document, id: ObjectId) -> Vec<Suggestion> {
    let solved = match doc.outputs(id).and_then(|o| o.get("solved")) {
        Some(Value::Json(j)) => j.clone(),
        _ => return Vec::new(),
    };
    serde_json::from_value::<Sketch>(solved)
        .map(|s| s.suggest_constraints())
        .unwrap_or_default()
}

/// Body text wrapped at the available width (the properties panel keeps its width).
fn text(ui: &mut egui::Ui, s: impl Into<String>) {
    let t = gustave_widgets::style::theme(ui.ctx());
    ui.add(
        egui::Label::new(egui::RichText::new(s.into()).color(t.palette.text.to_egui()))
            .wrap()
            .selectable(false),
    );
}

/// Secondary text wrapped at the available width.
fn small(ui: &mut egui::Ui, s: impl Into<String>) {
    let t = gustave_widgets::style::theme(ui.ctx());
    ui.add(
        egui::Label::new(
            egui::RichText::new(s.into())
                .size(gustave_design_tokens::typography::SMALL)
                .color(t.palette.text_muted.to_egui()),
        )
        .wrap()
        .selectable(false),
    );
}

/// Millimetres in the interface language (`12,5`, R-1126).
fn mm(v: f64) -> String {
    gustave_widgets::numfmt::number(v, 3)
}

/// Human description of a suggestion (entity numbers as in `sketch.status`).
pub fn suggestion_label(s: &Suggestion) -> String {
    match &s.constraint {
        Constraint::Coincident { a, b } => Msg::SuggestCoincident.fmt(&[&a.0.0, &b.0.0]),
        Constraint::Horizontal { line } => Msg::SuggestHorizontal.fmt(&[&line.0.0]),
        Constraint::Vertical { line } => Msg::SuggestVertical.fmt(&[&line.0.0]),
        Constraint::Fixed { point, at } => {
            Msg::SuggestAnchor.fmt(&[&point.0.0, &mm(at.x), &mm(at.y)])
        }
        Constraint::Distance { a, b, value } => {
            // Les suggestions de longueur portent sur les deux extrémités d'une ligne.
            Msg::SuggestLength.fmt(&[&format!("{}–{}", a.0.0, b.0.0), &mm(*value)])
        }
        Constraint::Diameter { circle, value } => {
            Msg::SuggestDiameter.fmt(&[&circle.entity().0, &mm(*value)])
        }
        Constraint::Radius { circle, value } => {
            Msg::SuggestRadius.fmt(&[&circle.entity().0, &mm(*value)])
        }
        Constraint::HorizontalDistance { b, value, .. } => {
            Msg::SuggestHorizontalDistance.fmt(&[&b.0.0, &mm(*value)])
        }
        Constraint::VerticalDistance { b, value, .. } => {
            Msg::SuggestVerticalDistance.fmt(&[&b.0.0, &mm(*value)])
        }
        other => other.kind_name().to_string(),
    }
}

/// Parameters of `sketch.add_constraint` for a suggestion.
pub fn suggestion_params(sketch: &str, s: &Suggestion) -> serde_json::Value {
    json!({"sketch": sketch, "constraint": s.constraint})
}

/// Constraint status of a sketch object (from its evaluation outputs).
pub fn sketch_status(doc: &Document, o: &Object) -> ConstraintStatus {
    ConstraintStatus::of_outputs(doc.outputs(o.id))
}

/// Section « Contraintes de l'esquisse » of a selected sketch.
pub fn sketch_section(
    ui: &mut egui::Ui,
    doc: &Document,
    o: &Object,
    suggestions: &[Suggestion],
    requests: &mut Vec<ShellRequest>,
) {
    let theme = gustave_widgets::style::theme(ui.ctx());
    let status = sketch_status(doc, o);
    ui.add_space(10.0);
    controls::section_header(ui, Msg::SketchConstraintsTitle.text());
    // Esquisse sans tracé : « Vide » (ses références ne sont pas de la géométrie, R-1110).
    let empty = gustave_shell::doc_view::object_sketch(doc, o)
        .is_some_and(|sk| !gustave_shell::doc_view::sketch_has_geometry(&sk));
    if empty {
        controls::colored(
            ui,
            Msg::SketchEmpty.text().to_string(),
            theme.palette.text_muted,
        );
        return;
    }
    let label = match status {
        ConstraintStatus::Fully => Msg::FullyConstrained.text().to_string(),
        ConstraintStatus::Under(dof) => Msg::UnderConstrained.fmt(&[&dof]),
        ConstraintStatus::Over => Msg::OverConstrained.text().to_string(),
        ConstraintStatus::Error => Msg::StateError.text().to_string(),
    };
    controls::colored(ui, label, status_color(&theme.viewport, status));
    match status {
        ConstraintStatus::Over => {
            small(ui, Msg::SketchOverHint.text());
        }
        ConstraintStatus::Under(_) if suggestions.is_empty() => {
            small(ui, Msg::SketchSuggestNone.text());
        }
        // Suggestions discrètes (E-14) : repliées par défaut, la couleur des entités suffit
        // à voir ce qui reste libre.
        ConstraintStatus::Under(_) => {
            egui::CollapsingHeader::new(Msg::SkSuggestions.fmt(&[&suggestions.len()]))
                .id_salt(("sketch-suggestions", o.id.to_string()))
                .default_open(false)
                .show(ui, |ui| suggestions_list(ui, o, suggestions, requests));
        }
        _ => {}
    }
}

fn suggestions_list(
    ui: &mut egui::Ui,
    o: &Object,
    suggestions: &[Suggestion],
    requests: &mut Vec<ShellRequest>,
) {
    small(ui, Msg::SketchSuggestionsHint.text());
    for s in suggestions {
        ui.horizontal(|ui| {
            if Button::new(Msg::SketchSuggestApply.text())
                .height(22.0)
                .show(ui)
                .clicked()
            {
                requests.push(ShellRequest::Execute {
                    op: "sketch.add_constraint".into(),
                    params: suggestion_params(&o.name, s),
                });
            }
            text(ui, suggestion_label(s));
        });
    }
    if suggestions.len() > 1
        && Button::new(Msg::SketchSuggestApplyAll.text())
            .primary()
            .height(24.0)
            .show(ui)
            .clicked()
    {
        let steps: Vec<serde_json::Value> = suggestions
            .iter()
            .map(
                |s| json!({"op": "sketch.add_constraint", "params": suggestion_params(&o.name, s)}),
            )
            .collect();
        requests.push(ShellRequest::Execute {
            op: "core.batch".into(),
            params: json!({"label": Msg::SketchSuggestApplyAll.text(), "steps": steps}),
        });
    }
}

/// Mass properties of a body for a density in kg/mm³: `(mass g, inertia diagonal kg·mm²)`.
pub fn scaled_mass(u: &UnitMass, density: f64) -> (f64, [f64; 3]) {
    (
        u.volume * density * 1e3,
        [
            u.inertia[0][0] * density,
            u.inertia[1][1] * density,
            u.inertia[2][2] * density,
        ],
    )
}

fn fmt3(v: f64) -> String {
    // Séparateur décimal de la langue (R-301).
    use gustave_widgets::numfmt::fixed;
    if v.abs() >= 1000.0 {
        fixed(v, 0)
    } else if v.abs() >= 1.0 {
        fixed(v, 2)
    } else {
        fixed(v, 4)
    }
}

/// Name of a built-in material in the interface language (the core table is in English).
pub fn material_label(id: &str, english: &'static str) -> &'static str {
    if gustave_widgets::i18n::lang() == gustave_widgets::i18n::Lang::En {
        return english;
    }
    match id {
        "steel" => "Acier (construction, générique)",
        "aluminium-6061" => "Aluminium 6061",
        "abs" => "ABS (plastique)",
        "pla" => "PLA (plastique)",
        "wood-oak" => "Bois, chêne",
        "brass" => "Laiton",
        // Lot BJ : pierres et métaux de bijouterie.
        "diamond" => "Diamant",
        "corundum" => "Corindon (saphir, rubis)",
        "emerald" => "Béryl : émeraude",
        "aquamarine" => "Béryl : aigue-marine",
        "morganite" => "Béryl : morganite",
        "quartz" => "Quartz (améthyste, citrine)",
        "cubic-zirconia" => "Oxyde de zirconium",
        "zircon" => "Zircon",
        "moissanite" => "Moissanite",
        "spinel" => "Spinelle",
        "topaz" => "Topaze",
        "garnet-almandine" => "Grenat almandin",
        "garnet-pyrope" => "Grenat pyrope",
        "tsavorite" => "Grenat grossulaire (tsavorite)",
        "tourmaline" => "Tourmaline",
        "peridot" => "Péridot",
        "tanzanite" => "Zoïsite (tanzanite)",
        "opal" => "Opale",
        "chrysoberyl" => "Chrysobéryl (alexandrite)",
        "gold-24k" => "Or 24 carats (999)",
        "gold-22k" => "Or 22 carats jaune (916)",
        "gold-18k-yellow" => "Or 18 carats jaune (750)",
        "gold-18k-white" => "Or 18 carats gris au palladium (750)",
        "gold-18k-white-nickel" => "Or 18 carats gris au nickel (750)",
        "gold-18k-rose" => "Or 18 carats rose (750)",
        "gold-14k-yellow" => "Or 14 carats jaune (585)",
        "gold-14k-white" => "Or 14 carats gris (585)",
        "gold-9k" => "Or 9 carats jaune (375)",
        "silver-925" => "Argent 925",
        "platinum-950" => "Platine 950",
        "palladium-950" => "Palladium 950",
        "titanium" => "Titane",
        _ => english,
    }
}

/// Section « Matériau et propriétés physiques » of the body of the selected feature.
pub fn material_section(
    ui: &mut egui::Ui,
    doc: &Document,
    body: &str,
    view: Option<&BodyView>,
    requests: &mut Vec<ShellRequest>,
) {
    use poncelet_core::{DEFAULT_MATERIAL, MATERIALS, base_to_g_cm3, g_cm3_to_base};
    let tip = view.map(|v| v.tip);
    let out = tip.and_then(|t| doc.outputs(t));
    let material = match out.and_then(|o| o.get("material")) {
        Some(Value::Text(t)) => t.clone(),
        _ => DEFAULT_MATERIAL.to_string(),
    };
    let density = out
        .and_then(|o| o.get("density"))
        .and_then(Value::as_quantity)
        .map(|q| q.base_value())
        .unwrap_or_else(|| {
            poncelet_core::material(&material)
                .map(|m| m.density())
                .unwrap_or_else(|| g_cm3_to_base(7.85))
        });
    ui.add_space(10.0);
    controls::section_header(ui, Msg::MaterialTitle.text());
    let current = MATERIALS
        .iter()
        .find(|m| m.id == material)
        .map(|m| material_label(m.id, m.name).to_string())
        .unwrap_or_else(|| material.clone());
    ui.horizontal(|ui| {
        text(ui, Msg::FieldMaterial.text());
        // Largeur fixe : le panneau de propriétés ne doit pas s'élargir.
        egui::ComboBox::from_id_salt(format!("material-{body}"))
            .width(ui.available_width().clamp(80.0, 200.0))
            .truncate()
            .selected_text(current.as_str())
            .show_ui(ui, |ui| {
                for m in MATERIALS {
                    let entry = format!(
                        "{} ({} g/cm³)",
                        material_label(m.id, m.name),
                        m.density_g_cm3
                    );
                    if controls::choice_item(ui, m.id == material, &entry) && m.id != material {
                        requests.push(ShellRequest::Execute {
                            op: "design.material.set".into(),
                            params: json!({"body": body, "material": m.id}),
                        });
                    }
                }
            });
    });
    let Some(u) = view.and_then(|v| v.unit_mass) else {
        small(ui, Msg::MassPending.text());
        return;
    };
    let (mass_g, inertia) = scaled_mass(&u, density);
    text(
        ui,
        Msg::MassMass.fmt(&[&fmt3(mass_g), &fmt3(base_to_g_cm3(density))]),
    );
    text(ui, Msg::MassVolume.fmt(&[&fmt3(u.volume / 1000.0)]));
    text(ui, Msg::MassArea.fmt(&[&fmt3(u.area / 100.0)]));
    text(
        ui,
        Msg::MassCentroid.fmt(&[
            &fmt3(u.centroid[0]),
            &fmt3(u.centroid[1]),
            &fmt3(u.centroid[2]),
        ]),
    );
    text(
        ui,
        Msg::MassInertia.fmt(&[&format!(
            "{} · {} · {}",
            fmt3(inertia[0]),
            fmt3(inertia[1]),
            fmt3(inertia[2])
        )]),
    );
    let size = [0, 1, 2].map(|k| u.bbox[1][k] - u.bbox[0][k]);
    text(
        ui,
        Msg::MassBox.fmt(&[&format!(
            "{} × {} × {}",
            fmt3(size[0]),
            fmt3(size[1]),
            fmt3(size[2])
        )]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_and_mass() {
        let mut s = Sketch::new();
        s.add_line_xy(
            gustave_math::Point2::new(0.0, 0.0),
            gustave_math::Point2::new(10.0, 0.01),
        );
        let list = s.suggest_constraints();
        assert!(!list.is_empty());
        let l = suggestion_label(&list[0]);
        // Sans numéro d'entité interne (R-405) : un chiffre n'apparaît qu'avec une valeur.
        assert!(
            !l.is_empty() && (l.contains("mm") || !l.chars().any(|c| c.is_ascii_digit())),
            "{l}"
        );
        let p = suggestion_params("S", &list[0]);
        assert_eq!(p["sketch"], "S");
        assert!(p["constraint"].is_object());
        let u = UnitMass {
            volume: 1000.0,
            area: 600.0,
            centroid: [5.0; 3],
            inertia: [[1.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 3.0]],
            bbox: [[0.0; 3], [10.0; 3]],
        };
        // 1 cm³ d'acier : 7,85 g.
        let (g, i) = scaled_mass(&u, 7.85e-6);
        assert!((g - 7.85).abs() < 1e-9);
        assert!((i[2] - 3.0 * 7.85e-6).abs() < 1e-15);
        // Virgule décimale (R-1126).
        assert_eq!(mm(12.5000001), "12,5");
    }
}
