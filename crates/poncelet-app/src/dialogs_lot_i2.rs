//! Lot I, I2 : valeur tapée sans cliquer dans le champ (fichier propre au lot).
//!
//! Conception (français) : chaque fonction désigne son *champ principal*, la cote que le
//! concepteur tape le plus souvent juste après avoir choisi ses éléments dans la vue. Les
//! chiffres tapés pendant que la fonction est ouverte y arrivent sans clic
//! (`gustave_widgets::type_ahead`), les clics dans la vue continuent de choisir, Tab passe
//! d'un champ de valeur au suivant. Le choix, fonction par fonction :
//!
//! - Extrusion et Enlèvement : la distance (profondeur), en « Borgne » seulement (« À
//!   travers tout » et « Jusqu'à » n'ont pas de cote) ;
//! - Révolution : l'angle ;
//! - Congé : le rayon ; Chanfrein : la distance (puis l'angle par Tab) ;
//! - Coque : l'épaisseur ;
//! - Perçage : le diamètre pour un trou simple, lamé ou fraisé (la profondeur suit par
//!   Tab) ; la profondeur pour un taraudage, dont le diamètre vient de la désignation ;
//! - Répétition : le nombre (le pas ou l'angle suit par Tab) ;
//! - Plan de construction : la distance du décalage, ou l'angle ;
//! - Point : X (puis Y, Z par Tab).
//!
//! Le filetage (dialogue repris par le lot I4) et les fonctions sans cote (symétrie,
//! balayage, lissage, liaisons) n'ont pas de champ principal : leurs touches gardent leur
//! rôle habituel.

use serde_json::Value as Json;

/// Key of the primary value field of the dialog of `op` with `params`, if any.
pub fn primary_field(op: &str, params: &Json) -> Option<&'static str> {
    let text = |k: &str| params.get(k).and_then(Json::as_str).unwrap_or("");
    Some(match op {
        "design.extrude" => match text("extent") {
            "" | "blind" => "distance",
            _ => return None,
        },
        "design.revolve" => "angle",
        "design.fillet" => "radius",
        "design.chamfer" => "distance",
        "design.plane" => match text("method") {
            "three_points" => return None,
            "angle" => "angle",
            _ => "distance",
        },
        "design.shell" => "thickness",
        "design.hole" => match (text("hole_type"), text("extent")) {
            ("tapped", "" | "blind") => "depth",
            ("tapped", _) => "thread_depth",
            _ => "diameter",
        },
        "design.pattern" => "count",
        // Filetage (lot I4) : longueur de la tige d'un mâle posé sur des points, longueur
        // taraudée d'un femelle posé sur des points, longueur filetée d'une face.
        "design.thread" if super::lot_e::points_only(params) => {
            if super::lot_i4::is_male(params) {
                "stud_length"
            } else {
                "length"
            }
        }
        "design.thread" if text("extent") == "length" => "length",
        "design.point" if params.get("vertex").is_none() => "x",
        _ => return None,
    })
}

/// Faces the open dialog of `op` will modify (Lot I, I2, R-1753), hatched in the view:
/// the open faces of a shell, the faces of a fillet or a chamfer, the face receiving the
/// holes, the faces threaded. Reference faces (sketch plane, « up to », mirror plane,
/// chamfer reference, mates) stay plainly selected: they are not modified.
pub fn modified_faces<'a>(op: &str, params: &'a Json) -> Vec<&'a str> {
    let keys: &[&str] = match op {
        "design.shell" | "design.fillet" | "design.chamfer" => &["faces"],
        "design.hole" => &["face"],
        "design.thread" => &["face", "faces"],
        _ => &[],
    };
    let mut out = Vec::new();
    for k in keys {
        match params.get(*k) {
            Some(Json::String(s)) if !s.is_empty() => out.push(s.as_str()),
            Some(Json::Array(l)) => out.extend(l.iter().filter_map(Json::as_str)),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_operation_names_the_value_a_designer_types_first() {
        let p = |op: &str, v: Json| primary_field(op, &v);
        assert_eq!(p("design.extrude", json!({})), Some("distance"));
        assert_eq!(p("design.extrude", json!({"extent": "through_all"})), None);
        assert_eq!(p("design.revolve", json!({})), Some("angle"));
        assert_eq!(p("design.fillet", json!({})), Some("radius"));
        assert_eq!(
            p("design.chamfer", json!({"angle": "45 deg"})),
            Some("distance")
        );
        assert_eq!(p("design.shell", json!({})), Some("thickness"));
        assert_eq!(p("design.hole", json!({})), Some("diameter"));
        assert_eq!(
            p("design.hole", json!({"hole_type": "tapped"})),
            Some("depth")
        );
        assert_eq!(
            p(
                "design.hole",
                json!({"hole_type": "tapped", "extent": "through_all"})
            ),
            Some("thread_depth")
        );
        assert_eq!(p("design.pattern", json!({})), Some("count"));
        assert_eq!(p("design.plane", json!({})), Some("distance"));
        assert_eq!(p("design.plane", json!({"method": "angle"})), Some("angle"));
        assert_eq!(p("design.plane", json!({"method": "three_points"})), None);
        assert_eq!(p("design.point", json!({})), Some("x"));
        assert_eq!(p("design.mirror", json!({})), None);
        assert_eq!(p("design.thread", json!({})), None);
        let pt = json!({"sketch": "S", "sketch_point": 1});
        assert_eq!(
            p("design.thread", json!({"points": [pt.clone()]})),
            Some("length")
        );
        assert_eq!(
            p("design.thread", json!({"points": [pt], "kind": "external"})),
            Some("stud_length")
        );
        assert_eq!(
            p("design.thread", json!({"face": "B/f", "extent": "length"})),
            Some("length")
        );
    }

    #[test]
    fn modified_faces_leave_the_reference_faces_out() {
        let v = json!({"faces": ["B/a", "B/b"], "reference_face": "B/c", "face": "B/d"});
        assert_eq!(modified_faces("design.chamfer", &v), ["B/a", "B/b"]);
        assert_eq!(modified_faces("design.hole", &v), ["B/d"]);
        assert_eq!(modified_faces("design.thread", &v), ["B/d", "B/a", "B/b"]);
        assert!(modified_faces("design.mirror", &v).is_empty());
        assert!(modified_faces("design.extrude", &v).is_empty());
    }
}
