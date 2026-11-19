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
//! - Congé : le rayon ; Chanfrein : la distance (en « Distance et angle », l'angle suit
//!   par Tab ; la méthode par défaut, « Distances égales », n'a que la distance) ;
//! - Coque : l'épaisseur ;
//! - Perçage : le diamètre pour un trou simple, lamé ou fraisé (la profondeur suit par
//!   Tab) ; la profondeur pour un taraudage, dont le diamètre vient de la désignation ;
//! - Répétition : le nombre (le pas ou l'angle suit par Tab) ;
//! - Plan de construction : la distance du décalage, ou l'angle ;
//! - Point : X (puis Y, Z par Tab).
//!
//! - Filetage (lot I4, complété au lot J, J1, R-1904) : la longueur de la tige d'un mâle
//!   (sur des points ou une face plane), la longueur taraudée d'un femelle sur des points,
//!   la longueur filetée d'une face (en « Toute la face », la frappe passe l'étendue en
//!   « Longueur »).
//!
//! Tab (lot J, J1, R-1901) : le champ principal a le focus implicite de la frappe
//! directe ; Tab passe au champ de valeur suivant, ou reboucle sur le même s'il est seul,
//! et sélectionne tout son texte : la frappe suivante remplace la valeur. Le premier Tab,
//! avant toute saisie, va donc déjà au champ qui suit le champ principal. Même règle dans
//! la saisie dynamique de l'esquisse.
//!
//! Les fonctions sans cote (symétrie, balayage, lissage, liaisons) ou sans cote dans leur
//! réglage courant (« À travers tout », « Jusqu'à ») n'ont pas de champ principal : un
//! chiffre tapé n'y change pas la vue (on y choisit dans la vue, la touche de vue serait
//! une surprise) ; un court message le dit (lot J, J1, R-1904, voir le shell).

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
            "three_points" | "edge_point" | "midplane" => return None,
            // Lot M1 : angle de référence d'un plan tangent, position sur la courbe.
            "angle" | "tangent" => "angle",
            "normal_to_curve" => "ratio",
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
        // Tige filetée posée sur une face plane (seul cas où un mâle a une face) : la
        // longueur de la tige (lot J, J1, R-1904).
        "design.thread" if super::lot_i4::is_male(params) => "stud_length",
        // Face filetée : la longueur filetée, aussi en « Toute la face » (le champ y est
        // affiché ; une valeur tapée passe l'étendue en « Longueur »).
        "design.thread"
            if !text("face").is_empty() && matches!(text("extent"), "" | "full" | "length") =>
        {
            "length"
        }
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
        // Lot J, J1 (R-1904) : face en « Toute la face », tige sur face plane.
        assert_eq!(p("design.thread", json!({"face": "B/f"})), Some("length"));
        assert_eq!(
            p("design.thread", json!({"face": "B/f", "extent": "up_to"})),
            None
        );
        assert_eq!(
            p("design.thread", json!({"face": "B/f", "kind": "external"})),
            Some("stud_length")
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
