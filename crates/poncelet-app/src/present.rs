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
use gustave_widgets::i18n::{Lang, enum_label, lang};
use gustave_widgets::property_grid::{PropRow, PropValue};

/// Business label of a feature property (`None`: unknown key, shown as is).
pub fn field_label(key: &str) -> Option<Msg> {
    Some(match key {
        "target" => Msg::FieldTarget,
        // Lot K1 : corps fusionnés par l'opération « Automatique ».
        "merge" => Msg::FieldMergedBodies,
        // Lot L1 : élément inséré (repère d'accroche, paquet d'origine).
        "anchor" => Msg::FieldAnchor,
        "source" => Msg::FieldElementSource,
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
        // Revue doc 19, lot H3 (R-1603) : propagation tangente.
        "tangent" => Msg::FieldTangentChain,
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
        // Revue doc 19, lot 4 (R-404) : plus aucune clé interne affichée telle quelle.
        "size" => Msg::FieldSize,
        "hole_type" => Msg::FieldHoleType,
        // Lot K3 du doc 19 : entrée et fond d'un perçage.
        "entry" => Msg::GroupHoleEntry,
        "bottom" => Msg::GroupHoleBottom,
        "fit" => Msg::FieldFit,
        "diameter" => Msg::FieldDiameter,
        "x" => Msg::FieldX,
        "y" => Msg::FieldY,
        "z" => Msg::FieldZ,
        "sketch_points" => Msg::FieldPoints,
        "flank_angle" => Msg::FieldFlankAngle,
        "taper" => Msg::FieldTaper,
        "hidden" => Msg::FieldHidden,
        "direction2" => Msg::FieldSecondDirection,
        "standard" => Msg::FieldStandard,
        "hand" => Msg::FieldHand,
        "tolerance_class" => Msg::FieldClass,
        "representation" => Msg::FieldRepresentation,
        "reverse" => Msg::FieldReverse,
        "create_taper" => Msg::FieldCreateTaper,
        "drill_practice" => Msg::FieldDrillPractice,
        "drill_point" => Msg::FieldDrillPoint,
        "thread_depth" => Msg::FieldThreadDepth,
        "sizing" => Msg::FieldSizing,
        "start_offset" => Msg::FieldStartOffset,
        "runout" => Msg::FieldRunoutK2,
        "chamfer" => Msg::FieldChamfer,
        "clearance" => Msg::FieldClearance,
        "pitch" => Msg::FieldPitch,
        "support" => Msg::FieldSupport,
        "contours" => Msg::FieldContours,
        "point" => Msg::FieldPoint,
        "mesh" => Msg::FieldMesh,
        // Revue doc 19, vague de contrôle, lot C (R-1128) : entités d'une liaison.
        "entity1" => Msg::FieldFirstEntity,
        "entity2" => Msg::FieldSecondEntity,
        // Revue doc 19, lot H2 (R-1555) : propriétés du perçage et du filetage.
        "cbore_diameter" => Msg::FieldCboreDiameter,
        "cbore_depth" => Msg::FieldCboreDepth,
        "csink_diameter" => Msg::FieldCsinkDiameter,
        "csink_angle" => Msg::FieldCsinkAngle,
        "csink_head" => Msg::FieldCsinkHead,
        "major_diameter" => Msg::FieldMajorDiameter,
        "tpi" => Msg::FieldTpi,
        "profile_depth" => Msg::FieldProfileDepth,
        "custom_name" => Msg::PropThreadName,
        "kind" => Msg::PropThreadKind,
        "major_min" => Msg::FieldMajorMin,
        "major_max" => Msg::FieldMajorMax,
        "pitch_min" => Msg::FieldPitchDiaMin,
        "pitch_max" => Msg::FieldPitchDiaMax,
        "minor_min" => Msg::FieldMinorMin,
        "minor_max" => Msg::FieldMinorMax,
        // Lot J3 (FIL-5) : propriétés des tiges et des taraudages modélisés.
        "stud_length" => Msg::FieldStudLength,
        "stud_relief" => Msg::FieldStudRelief,
        "at_centre" => Msg::FieldAtCentre,
        "keep_cone" => Msg::FieldKeepCone,
        "hole_depth" => Msg::FieldDrillDepth,
        "hole_diameter" => Msg::FieldTapDrillDiameter,
        // Lot K2 (R-2051) : gorge de dégagement DIN 76.
        "relief" => Msg::FieldRelief,
        "relief_width" => Msg::FieldReliefWidth,
        "relief_diameter" => Msg::FieldReliefDiameter,
        "relief_radius" => Msg::FieldReliefRadius,
        _ => return None,
    })
}

/// Feature properties that only accept a strictly positive value.
pub const POSITIVE_KEYS: &[&str] = &["radius", "thickness", "length"];

/// Presenter of Poncelet's objects.
#[derive(Debug, Clone, Copy, Default)]
pub struct PonceletPresenter;

impl ObjectPresenter for PonceletPresenter {
    fn kind_label(&self, kind: &str) -> Option<String> {
        // Nom métier du type (« Congé »), jamais `design.fillet` (R-404).
        let l = crate::tree::kind_label(kind);
        if l.is_empty() {
            gustave_shell::doc_view::default_kind_label(kind).map(String::from)
        } else {
            Some(l.to_string())
        }
    }

    fn property_rows(
        &self,
        doc: &Document,
        object: &Object,
        key: &str,
        value: &Value,
    ) -> Option<Vec<PropRow>> {
        let label = match (object.kind.as_str(), key) {
            ("design.mirror", "plane") => Msg::FieldMirrorPlane.text(),
            ("design.element", "plane") => Msg::FieldPosePlane.text(),
            // Filetage : « base » est la désignation de départ, pas un plan (R-1128).
            ("design.thread", "base") => Msg::FieldDesignation.text(),
            // Filetage et perçage taraudé (revue doc 19, lot H2, R-1555) : « profile » est
            // le profil du filet, pas une esquisse ; « depth » d'un filetage est la
            // profondeur radiale du filet ; « base » d'un perçage, la taille de départ.
            ("design.thread" | "design.hole", "profile") => Msg::FieldThreadProfileProp.text(),
            ("design.thread", "depth") => Msg::FieldProfileDepth.text(),
            ("design.hole", "base") => Msg::PropBaseDesignation.text(),
            (kind, _) if jewel_label(kind, key).is_some() => {
                jewel_label(kind, key).unwrap_or_default()
            }
            _ => field_label(key).map_or(key, |m| m.text()),
        };
        // Bijouterie (doc 23, E-29, E-30) : libellés et valeurs en clair (« Profil :
        // Demi-jonc », « Taille : Ovale »), jamais « half_round » ni « Autre propriété ».
        if jewel_label(&object.kind, key).is_some() {
            if let Value::Text(t) = value {
                let text = jewel_value(key, t).unwrap_or_else(|| t.clone());
                return Some(vec![PropRow::read_only(key, label, PropValue::Text(text))]);
            }
            if !matches!(value, Value::Ref(_) | Value::Refs(_)) {
                let mut row = default_property_row(key, value);
                row.label = label.to_string();
                return Some(vec![row]);
            }
        }
        match (key, value) {
            // Corps de départ : le nom du corps, pas celui de la fonction qui en porte
            // la version (« Plate » et non « Fillet1 ») ; la fonction en infobulle (R-404).
            ("target", Value::Ref(id)) => {
                let tip = doc.get(*id).map(|o| o.name.clone()).unwrap_or_default();
                let body = poncelet_core::find_body(doc, &tip)
                    .map(|b| b.name)
                    .unwrap_or_else(|_| tip.clone());
                let mut row = PropRow::read_only(key, label, PropValue::Text(body.clone()));
                if body != tip && !tip.is_empty() {
                    row = row.with_tooltip(&Msg::BodyBuiltOn.fmt(&[&tip]));
                }
                Some(vec![row])
            }
            // Opération « Automatique » (lot K1) : ce qu'elle a fait, en clair.
            ("operation", Value::Text(t)) if t == "auto" => Some(vec![PropRow::read_only(
                key,
                label,
                PropValue::Text(auto_text(doc, object)),
            )]),
            // Corps fusionnés : leurs noms de corps (pas ceux des fonctions).
            ("merge", Value::Refs(_)) => Some(Vec::new()),
            // Lot L1 : la géométrie figée d'un élément n'est pas une propriété à lire ; son
            // nom et sa version sont rappelés sous la liste. Le paquet d'origine et le
            // repère se lisent sans se modifier ici (« Modifier… » pour le repère).
            ("frozen", _) if object.kind == poncelet_core::element::ELEMENT_KIND => {
                Some(Vec::new())
            }
            ("source", Value::Text(t)) if object.kind == poncelet_core::element::ELEMENT_KIND => {
                Some(vec![
                    PropRow::read_only(
                        key,
                        label,
                        // Le dossier du paquet ; le chemin complet en infobulle.
                        PropValue::Text(
                            std::path::Path::new(t)
                                .file_name()
                                .map_or_else(|| t.clone(), |n| n.to_string_lossy().into_owned()),
                        ),
                    )
                    .with_tooltip(t),
                ])
            }
            ("anchor", Value::Text(t)) if object.kind == poncelet_core::element::ELEMENT_KIND => {
                Some(vec![PropRow::read_only(
                    key,
                    label,
                    PropValue::Text(crate::dialogs::lot_l1::anchor_label(t)),
                )])
            }
            (_, Value::Ref(id)) => {
                let name = doc.get(*id).map(|o| o.name.clone()).unwrap_or_default();
                Some(vec![PropRow::read_only(key, label, PropValue::Text(name))])
            }
            (_, Value::Refs(ids)) => {
                let names: Vec<String> = ids
                    .iter()
                    .filter_map(|id| doc.get(*id).map(|o| o.name.clone()))
                    .collect();
                Some(vec![PropRow::read_only(
                    key,
                    label,
                    PropValue::Text(names.join(", ")),
                )])
            }
            ("mesh", Value::Json(j)) => {
                let tris = j
                    .get("triangles")
                    .and_then(|t| t.as_array())
                    .map_or(0, |t| t.len() / 3);
                Some(vec![PropRow::read_only(
                    key,
                    label,
                    PropValue::Text(format!("{tris} triangles")),
                )])
            }
            // Position d'une occurrence : origine et rotation, pas le repère brut.
            ("placement", Value::Json(j)) => Some(vec![PropRow::read_only(
                key,
                label,
                PropValue::Text(placement_text(j)),
            )]),
            // Lot L2 : visserie générée depuis les tables de Cuvier — sa désignation de
            // nomenclature, pas la requête brute ; la copie n'a pas de fichier à relire.
            ("standard", Value::Json(j)) => {
                let designation = match object.props.get("snapshot") {
                    Some(Value::Json(s)) => s["standard"]["designation"].as_str(),
                    _ => None,
                }
                .map(str::to_string)
                .unwrap_or_else(|| {
                    format!(
                        "{} {}",
                        j["family"].as_str().unwrap_or_default().to_uppercase(),
                        j["size"].as_str().unwrap_or_default()
                    )
                });
                Some(vec![PropRow::read_only(
                    key,
                    Msg::FieldDesignation.text(),
                    PropValue::Text(designation),
                )])
            }
            ("snapshot", Value::Json(_)) if object.props.contains_key("standard") => {
                Some(vec![PropRow::read_only(
                    key,
                    label,
                    PropValue::Text(Msg::StandardPartText.text().to_string()),
                )])
            }
            // Copie de la pièce insérée : un résumé (le contenu reste dans le fichier).
            ("snapshot", Value::Json(_)) => Some(vec![PropRow::read_only(
                key,
                label,
                PropValue::Text(Msg::SnapshotText.text().to_string()),
            )]),
            // Fichier d'un composant : déjà en entier sous la grille (« Fichier de la
            // pièce », chemin, « Ouvrir la pièce ») ; la ligne de grille le coupait en
            // « Fichier de la … » (reste de R-1128).
            ("path", Value::Text(_)) if object.kind == poncelet_core::assembly::COMPONENT_KIND => {
                Some(Vec::new())
            }
            // Axe de révolution sur une ligne de l'esquisse : « Ligne de l'esquisse »,
            // l'identifiant (E15) en infobulle seulement (reste de R-1128).
            ("axis", Value::Int(i)) => Some(vec![
                PropRow::read_only(
                    key,
                    label,
                    PropValue::Text(Msg::AxisSketchLine.text().into()),
                )
                .with_tooltip(&format!("E{i}")),
            ]),
            // Pose relative mémorisée d'une liaison : interne, non affichée.
            ("relative", Value::Json(_)) => Some(Vec::new()),
            ("mate", Value::Text(t)) => Some(vec![PropRow::read_only(
                key,
                label,
                PropValue::Text(crate::model::mate_label(t).to_string()),
            )]),
            // Entité d'une liaison : « Face de Plaque », le nom persistant en infobulle
            // (R-1128), jamais la clé « entity1 » ni « 1 élément ».
            ("entity1" | "entity2", Value::Json(serde_json::Value::Array(list))) => {
                let text: Vec<String> = list.iter().map(entity_text).collect();
                let items: Vec<String> = list.iter().map(selection_item).collect();
                Some(vec![
                    PropRow::read_only(key, label, PropValue::Text(text.join(", ")))
                        .with_tooltip(&items.join("\n")),
                ])
            }
            // Sélection d'arêtes : un résumé, les noms persistants restent dans l'arbre
            // de réparation et l'infobulle de la vue (pas d'identifiant interne affiché).
            // Sélections (faces, positions, points…) : un résumé « 3 faces » ; les noms
            // persistants et coordonnées restent en infobulle, jamais du JSON (R-404).
            (_, Value::Json(serde_json::Value::Array(list))) => {
                let items: Vec<String> = list.iter().map(selection_item).collect();
                Some(vec![
                    PropRow::read_only(
                        key,
                        label,
                        PropValue::Text(selection_summary(key, items.len())),
                    )
                    .with_tooltip(&items.join("\n")),
                ])
            }
            (_, Value::List(list)) => {
                let items: Vec<String> = list
                    .iter()
                    .map(gustave_shell::doc_view::value_text)
                    .collect();
                Some(vec![
                    PropRow::read_only(
                        key,
                        label,
                        PropValue::Text(selection_summary(key, items.len())),
                    )
                    .with_tooltip(&items.join("\n")),
                ])
            }
            // Valeur d'une liste fermée (opération, étendue, méthode…) : son libellé
            // traduit, en lecture seule (la boîte de la fonction la modifie), jamais la
            // valeur interne « new » ou « two_points » (R-404).
            (_, Value::Text(t)) if enum_label(t).is_some() => Some(vec![PropRow::read_only(
                key,
                label,
                PropValue::Text(enum_label(t).map(|m| m.text()).unwrap_or_default().into()),
            )]),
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
            // Clé sans libellé connu : jamais la clé brute ni du JSON en clair ; la
            // valeur résumée, la clé en infobulle (R-404).
            _ => {
                let mut row = default_property_row(key, value);
                row.label = Msg::PropInternalKey.text().to_string();
                if let PropValue::Json(j) = &row.value {
                    row.value = PropValue::Text(gustave_shell::doc_view::value_text(&Value::Json(
                        j.clone(),
                    )));
                }
                Some(vec![row.with_tooltip(key)])
            }
        }
    }
}

/// What the automatic operation of `object` did (lot K1): « Automatique : fusionné
/// avec Plaque, Pied » or « Automatique : nouveau corps (ne touche aucun corps) ».
pub fn auto_text(doc: &Document, object: &Object) -> String {
    let report = poncelet_core::auto_op::report_of(doc, object);
    if report.bodies.is_empty() {
        Msg::OpAutoNewBody.text().to_string()
    } else {
        Msg::OpAutoMerged.fmt(&[&report.bodies.join(", ")])
    }
}

/// Toast of a creation (or `design.set_operation`) whose operation was automatic (lot
/// K1): « Extrude2 : fusionné avec Plaque » or « Extrude2 : nouveau corps, il ne touche
/// aucun corps existant ». `None` for any other result.
pub fn auto_toasts(result: &serde_json::Value) -> Option<Vec<gustave_shell::ResultToast>> {
    let auto = result.get("auto")?;
    let name = result.get("name").and_then(serde_json::Value::as_str)?;
    let bodies: Vec<&str> = auto
        .get("bodies")
        .and_then(serde_json::Value::as_array)
        .map(|l| l.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    let text = if bodies.is_empty() {
        Msg::AutoNewBodyToast.fmt(&[&name])
    } else {
        Msg::AutoMergedToast.fmt(&[&name, &bodies.join(", ")])
    };
    Some(vec![(
        gustave_widgets::toast::ToastKind::Success,
        text,
        None,
    )])
}

/// Readable text of one selected item: a persistent name, a stored face selection
/// (its name), or coordinates « (10, 0) ».
fn selection_item(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Object(m) => m
            .get("id")
            .or_else(|| m.get("name"))
            .and_then(|n| n.as_str())
            .map(String::from)
            .unwrap_or_default(),
        serde_json::Value::Array(a) => {
            let nums: Vec<String> = a
                .iter()
                .filter_map(|n| n.as_f64())
                .map(|n| gustave_widgets::numfmt::number(n, 3))
                .collect();
            format!("({})", nums.join(" ; "))
        }
        other => other.to_string(),
    }
}

/// « Face de Plaque » for a selected entity (`select`, persistent `id` starting with the
/// part or feature name).
fn entity_text(v: &serde_json::Value) -> String {
    let kind = match v.get("select").and_then(|s| s.as_str()) {
        Some("edge") => Msg::SelKindEdge,
        Some("vertex") => Msg::SelKindVertex,
        _ => Msg::SelKindFace,
    };
    let id = selection_item(v);
    match id.split('/').next().filter(|p| !p.is_empty() && *p != id) {
        Some(part) => Msg::SelEntityOfPart.fmt(&[&kind.text(), &part]),
        None => kind.text().to_string(),
    }
}

/// « 1 face », « 3 faces », « 2 positions »… by the kind of the selection key.
fn selection_summary(key: &str, n: usize) -> String {
    let (one, many) = match key {
        "face" | "faces" | "reference_face" | "up_to" | "up_to_face" => {
            (Msg::SelFaceOne, Msg::SelFaceMany)
        }
        "edge" | "edges" => (Msg::SelEdgeOne, Msg::SelEdgeMany),
        "positions" => (Msg::SelPositionOne, Msg::SelPositionMany),
        "points" | "sketch_points" | "point" => (Msg::SelPointOne, Msg::SelPointMany),
        "planes" => (Msg::SelPlaneOne, Msg::SelPlaneMany),
        "seeds" => (Msg::SelFeatureOne, Msg::SelFeatureMany),
        _ => (Msg::SelItemOne, Msg::SelItemMany),
    };
    if n == 1 {
        one.text().to_string()
    } else {
        many.fmt(&[&n])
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
    let f = |v: f64| gustave_widgets::numfmt::number(v, 3);
    let rot = if deg < 0.01 {
        Msg::PlacementNoRotation.text().to_string()
    } else {
        Msg::PlacementRotation.fmt(&[&f(deg)])
    };
    Msg::PlacementText.fmt(&[&f(o[0]), &f(o[1]), &f(o[2]), &rot])
}

/// Label of a property of a stone, a setting or a ring (doc 23, E-29, E-30): « Taille »,
/// « Profil », « Qualité de taille »… (`None`: the common label).
pub fn jewel_label(kind: &str, key: &str) -> Option<&'static str> {
    if !poncelet_core::jewelry::is_jewelry_kind(kind) {
        return None;
    }
    let en = lang() == Lang::En;
    let pick = |fr: &'static str, e: &'static str| Some(if en { e } else { fr });
    match key {
        "profile" => pick("Profil", "Profile"),
        "material" => pick("Matière", "Material"),
        "size" => pick("Taille du doigt", "Finger size"),
        "system" => pick("Système de taille", "Size system"),
        "gem" => pick("Pierre", "Stone"),
        "style" => pick("Type de serti", "Setting type"),
        "state" => pick("État du serti", "Setting state"),
        "seat_pct" => pick("Siège ouvert, % de la pierre", "Open seat, % of the stone"),
        "bead_diameter" => pick("Diamètre des grains", "Bead diameter"),
        "cut" => pick("Taille", "Cut"),
        "width" => pick("Largeur", "Width"),
        "width2" => pick("Largeur du petit bout", "Narrow end width"),
        "quality" => pick("Qualité de taille", "Cutting quality"),
        "shoulders" => pick("Épaules", "Shoulders"),
        "ends" => pick("Extrémités", "Ends"),
        "asymmetry" => pick("Asymétrie", "Asymmetry"),
        "pavilion" => pick("Pavillon", "Pavilion"),
        "plane" => pick("Plan de pose", "Base plane"),
        "pavilion_mains" => pick("Principales du pavillon", "Pavilion mains"),
        "pavilion_rows" => pick("Rangs de gradins", "Rows of steps"),
        "bulge" => pick("Bombé du pavillon", "Pavilion bulge"),
        "depth" => pick("Profondeur mesurée", "Measured depth"),
        "crown_height" => pick("Hauteur de couronne mesurée", "Measured crown height"),
        "table_width" => pick("Largeur de table mesurée", "Measured table width"),
        "carats_measured" => pick("Poids pesé", "Weighed weight"),
        "table_pct" => pick("Table", "Table"),
        "crown_angle" => pick("Angle de couronne", "Crown angle"),
        "pavilion_angle" => pick("Angle de pavillon", "Pavilion angle"),
        "girdle_pct" => pick("Rondiste", "Girdle"),
        "crown_height_pct" => pick("Hauteur de couronne", "Crown height"),
        "pavilion_depth_pct" => pick("Profondeur du pavillon", "Pavilion depth"),
        "prongs" => pick("Nombre de griffes", "Number of prongs"),
        "prong_diameter" => pick("Diamètre des griffes", "Prong diameter"),
        "wall" => pick("Épaisseur de paroi", "Wall thickness"),
        "lip" => pick("Hauteur au-dessus du rondiste", "Height above the girdle"),
        "hole_pct" => pick("Trou de lumière", "Light hole"),
        "openings" => pick("Ajours", "Openings"),
        "allowance" => pick("Surépaisseur de reprise", "Clean-up allowance"),
        "splay" => pick("Évasement des griffes", "Prong splay"),
        "clearance" => pick("Jeu entre pierre et métal", "Stone clearance"),
        // Doc 23, phase 2.
        "top_width" => pick("Largeur sous la tête", "Width under the head"),
        "top_thickness" => pick("Épaisseur sous la tête", "Thickness under the head"),
        "seat" => pick("Siège de la tête", "Head seat"),
        "cathedral" => pick("Hauteur des arches (cathédrale)", "Arch height (cathedral)"),
        "cathedral_gap" => pick("Écart entre les arches", "Gap between the arches"),
        "galleries" => pick("Galeries", "Galleries"),
        "orbit" => pick("Rotation autour du doigt", "Rotation round the finger"),
        "offset_x" => pick("Décalage X", "Offset X"),
        "offset_y" => pick("Décalage Y", "Offset Y"),
        "offset_z" => pick("Décalage en hauteur", "Height offset"),
        "spin" => pick("Rotation sur elle-même", "Spin"),
        "follow" => pick("Suit la pierre", "Follows the stone"),
        "chain" => pick(
            "Partie la plus large de la chaîne",
            "Widest part of the chain",
        ),
        "inside" => pick("Diamètre intérieur", "Inside diameter"),
        "wire" => pick("Diamètre du fil", "Wire diameter"),
        "type" if kind == poncelet_core::jewelry::FINDING_KIND => pick("Apprêt", "Finding"),
        "dx" => pick("Direction X", "Direction X"),
        "dy" => pick("Direction Y", "Direction Y"),
        "dz" => pick("Direction Z", "Direction Z"),
        "length" if kind == poncelet_core::jewelry::FINDING_KIND => {
            pick("Longueur de la tige", "Sprue length")
        }
        "hole_shape" => pick("Forme de l'ajour", "Opening shape"),
        "keel_pct" => pick("Quille, % de la longueur", "Keel, % of the length"),
        "rail_ext" => pick("Prolongement des rails", "Rail extension"),
        "beads" => pick("Places des grains", "Bead places"),
        _ => None,
    }
}

/// Words of a text value of a jewellery property (`oval` → « Ovale », `half_round` →
/// « Demi-jonc », `gold-18k-yellow` → « Or 18 carats jaune »).
pub fn jewel_value(key: &str, value: &str) -> Option<String> {
    let en = lang() == Lang::En;
    use poncelet_core::jewelry::{cut::Cut, ring::Profile, setting::State, setting::Style};
    Some(match key {
        "cut" => {
            let c = Cut::parse(value)?;
            if en {
                c.info().name_en
            } else {
                c.info().name_fr
            }
            .to_string()
        }
        "style" => {
            let s = Style::parse(value)?;
            if en { s.name_en() } else { s.name_fr() }.to_string()
        }
        "state" => match State::parse(value)? {
            State::Set => Msg::SettingStateSet.text().to_string(),
            State::Open => Msg::SettingStateOpen.text().to_string(),
        },
        "profile" => match Profile::parse(value)? {
            Profile::Flat => Msg::RingProfileFlat.text().to_string(),
            Profile::HalfRound => Msg::RingProfileHalfRound.text().to_string(),
            Profile::Comfort => Msg::RingProfileComfort.text().to_string(),
        },
        "quality" => match value {
            "commercial" => Msg::QualityCommercial.text().to_string(),
            "precision" => Msg::QualityPrecision.text().to_string(),
            _ => return None,
        },
        "pavilion" => match value {
            "step" => Msg::PavilionStep.text().to_string(),
            "brilliant" => Msg::PavilionBrilliant.text().to_string(),
            _ => return None,
        },
        "material" => {
            let m = poncelet_core::material(value)?;
            crate::properties::material_label(m.id, m.name).to_string()
        }
        // Doc 23, A-15 et A-19 : type d'apprêt.
        "type" => match poncelet_core::jewelry::finding::FindingType::parse(value)? {
            poncelet_core::jewelry::finding::FindingType::Bail => {
                Msg::FindingBail.text().to_string()
            }
            poncelet_core::jewelry::finding::FindingType::Post => {
                Msg::FindingPost.text().to_string()
            }
            poncelet_core::jewelry::finding::FindingType::Sprue => {
                Msg::FindingSprue.text().to_string()
            }
        },
        // Doc 24, F-27 : forme de l'ajour dans le panneau Propriétés.
        "hole_shape" => match value {
            "outline" => Msg::HoleOutline.text().to_string(),
            "round" => Msg::HoleRound.text().to_string(),
            "square" => Msg::HoleSquare.text().to_string(),
            "cone" => Msg::HoleCone.text().to_string(),
            _ => return None,
        },
        "system" => match value {
            "fr" => Msg::RingSystemFr.text().to_string(),
            "us" => Msg::RingSystemUs.text().to_string(),
            "uk" => Msg::RingSystemUk.text().to_string(),
            "ch" => Msg::RingSystemCh.text().to_string(),
            "de" => Msg::RingSystemDe.text().to_string(),
            "jp" => Msg::RingSystemJp.text().to_string(),
            _ => return None,
        },
        _ => return None,
    })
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
        assert_eq!(edges.value, PropValue::Text(Msg::SelEdgeMany.fmt(&[&4])));
    }

    #[test]
    fn occurrence_placement_reads_as_origin_and_rotation() {
        let j = serde_json::json!({"origin": [10, 0, 5], "x": [0, 1, 0], "y": [-1, 0, 0]});
        let t = placement_text(&j);
        // Coordonnées au format français, séparées par « ; » (R-1126).
        assert!(t.contains("10 ; 0 ; 5"), "{t}");
        assert!(t.contains("90"), "{t}");
        let j = serde_json::json!({"origin": [0, 0, 0], "x": [1, 0, 0], "y": [0, 1, 0]});
        assert!(placement_text(&j).contains(Msg::PlacementNoRotation.text()));
    }
}
