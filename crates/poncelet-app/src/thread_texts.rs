//! Texts of the thread checks and of the pairing verdicts in the interface language
//! (review doc 19, lot 4, R-402).
//!
//! Conception (français) : le cœur donne un code stable et des valeurs
//! (`ThreadIssue::params`, `Pairing::params`) ; la phrase française est rédigée ici à
//! partir d'eux, jamais à partir du message anglais (gardé pour les journaux, la ligne de
//! commande et l'assistant). En anglais, le message du cœur est affiché tel quel.

use gustave_widgets::i18n::{Lang, lang};
use gustave_widgets::numfmt::localize_in;
use poncelet_core::threads::{Family, Pairing, ThreadIssue};
use serde_json::Value;
use std::collections::BTreeMap;

type Params = BTreeMap<String, Value>;

fn s<'a>(p: &'a Params, k: &str) -> &'a str {
    p.get(k).and_then(Value::as_str).unwrap_or_default()
}

/// Number written by the core (`6.1`) in French (`6,1`).
fn n(p: &Params, k: &str) -> String {
    localize_in(Lang::Fr, s(p, k))
}

fn list(p: &Params, k: &str, sep: &str) -> String {
    match p.get(k) {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(Value::as_str)
            .map(|t| localize_in(Lang::Fr, t))
            .collect::<Vec<_>>()
            .join(sep),
        Some(Value::String(t)) => localize_in(Lang::Fr, t),
        _ => String::new(),
    }
}

/// French name of a family id (`metric-coarse`), or the id itself.
fn family(id: &str) -> String {
    Family::parse(id)
        .map(|f| crate::dialogs::family_label(f).to_string())
        .unwrap_or_else(|| id.to_string())
}

/// Text of a thread finding in the interface language.
pub fn issue_text(i: &ThreadIssue) -> String {
    text_of_issue(i.code, &i.params, &i.message)
}

/// [`issue_text`] for a finding read from the outputs (`thread_check`, JSON).
pub fn issue_text_json(j: &Value) -> String {
    let params: Params = j["params"]
        .as_object()
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    text_of_issue(
        j["code"].as_str().unwrap_or_default(),
        &params,
        j["message"].as_str().unwrap_or_default(),
    )
}

fn text_of_issue(code: &str, p: &Params, message: &str) -> String {
    if lang() == Lang::En {
        return message.to_string();
    }
    french_issue(code, p)
}

fn french_issue(code: &str, p: &Params) -> String {
    let d = s(p, "designation");
    match code {
        "unknown" => format!(
            "{d} : la taille {} n'existe plus dans la table {} ; choisissez une autre taille.",
            s(p, "size"),
            family(s(p, "family"))
        ),
        "kind" => match s(p, "only") {
            "external" => format!(
                "{d} : {} n'existe qu'en filetage extérieur (mâle).",
                family(s(p, "family"))
            ),
            _ => format!(
                "{d} : {} n'existe qu'en taraudage (femelle).",
                family(s(p, "family"))
            ),
        },
        "class" => format!(
            "{d} : la classe de tolérance {} n'existe pas ici ; choisissez {}.",
            s(p, "class"),
            list(p, "expected", " ou ")
        ),
        "custom" => match s(p, "base") {
            "" => format!("{d} : filetage personnalisé, sans vérification normative."),
            b => {
                format!("{d} : filetage personnalisé (dérivé de {b}), sans vérification normative.")
            }
        },
        "table_status" => match s(p, "status") {
            "draft" => format!(
                "{d} : la ligne {} de la table est un brouillon ; à vérifier sur la norme.",
                s(p, "row")
            ),
            _ => format!(
                "{d} : cotes de la ligne {} issues de sources publiques concordantes (texte \
                 de la norme non consulté).",
                s(p, "row")
            ),
        },
        // Lot J3 du doc 19 (FIL4-1) : pied de la tige en porte-à-faux.
        "stud_overhang" => format!(
            "{d} : le pied de la tige (Ø {} mm) dépasse de sa face ; une partie n'est pas \
             portée par la matière.",
            p.get("diameter")
                .and_then(Value::as_f64)
                .map(|v| gustave_widgets::numfmt::number_in(Lang::Fr, v, 3))
                .unwrap_or_default()
        ),
        // Lot I4 du doc 19 (R-1855) : cône modélisé conservé.
        "cone_kept" => {
            let ratio = |k: &str| {
                p.get(k)
                    .and_then(Value::as_f64)
                    .filter(|r| *r > 1e-9)
                    .map(|r| {
                        format!(
                            "1:{}",
                            gustave_widgets::numfmt::number_in(Lang::Fr, 1.0 / r, 1)
                        )
                    })
                    .unwrap_or_default()
            };
            let mm = |k: &str| {
                p.get(k)
                    .and_then(Value::as_f64)
                    .map(|v| gustave_widgets::numfmt::number_in(Lang::Fr, v, 3))
                    .unwrap_or_default()
            };
            format!(
                "{d} suit le cône modélisé (conicité {}, Ø {} mm au plan de jauge) au lieu \
                 des cotes de la norme ({}, Ø {} mm) : vérifiez l'assemblage avec la pièce \
                 en vis-à-vis.",
                ratio("face_taper"),
                mm("gauge_mm"),
                ratio("expected_taper"),
                mm("expected_gauge_mm")
            )
        }
        "taper" => match (s(p, "taper"), s(p, "face")) {
            ("", f) => format!(
                "{d} est un filetage cylindrique, mais la face est conique ({}) : utilisez \
                 une face cylindrique.",
                localize_in(Lang::Fr, f)
            ),
            (t, "0") => format!(
                "{d} demande une conicité de {t} sur le diamètre, mais la face est \
                 cylindrique : rendez la face conique."
            ),
            (t, f) => format!(
                "{d} demande une conicité de {t} sur le diamètre, mais la face a {} : \
                 corrigez la conicité de la face.",
                localize_in(Lang::Fr, f)
            ),
        },
        "diameter" => {
            let candidates = list(p, "candidates", ", ");
            let mut t = format!(
                "{d} : la face mesure Ø{} mm, hors de la plage attendue ({}) ; mettez la \
                 face aux cotes",
                n(p, "diameter"),
                list(p, "expected", " ou ")
            );
            if candidates.is_empty() {
                t.push('.');
            } else {
                t.push_str(&format!(" ou choisissez {candidates}."));
            }
            t
        }
        "length" => {
            let (l, m) = (n(p, "length"), n(p, "min"));
            match s(p, "case") {
                "useful" => format!(
                    "{d} : longueur filetée de {l} mm, sous la longueur utile minimale de \
                     {m} mm ; allongez le filetage."
                ),
                "npt_internal" => format!(
                    "{d} : taraudage de {l} mm, plus court que L1 + L3 = {m} mm ; allongez \
                     le taraudage."
                ),
                "iso7_internal" => format!(
                    "{d} : taraudage de {l} mm, sous 80 % de la longueur utile minimale du \
                     filetage mâle ({m} mm) ; allongez le taraudage."
                ),
                "short_engagement" => format!(
                    "{d} : longueur de {l} mm, engagement court (groupe S d'ISO 965-1, sous \
                     {m} mm) ; les classes 6H/6g supposent le groupe normal N."
                ),
                "long_engagement" => format!(
                    "{d} : longueur de {l} mm, engagement long (groupe L d'ISO 965-1, \
                     au-delà de {m} mm)."
                ),
                _ => {
                    format!("{d} : filetage plus court qu'un pas ({m} mm) ; allongez le filetage.")
                }
            }
        }
        "needs_repair" | "error" => {
            let fault = s(p, "fault_code");
            gustave_widgets::messages::fault_text_in(Lang::Fr, fault, p, "")
        }
        _ => format!("{d} : point à vérifier sur ce filetage."),
    }
}

/// Explanation of a pairing verdict in the interface language.
pub fn pairing_text(v: &Pairing) -> String {
    if lang() == Lang::En {
        return v.message.clone();
    }
    french_pairing(v.code, &v.params)
}

/// [`pairing_text`] of a pairing serialised in a result (`code`, `params`, `message`;
/// `pairing` of `design.check`, revue doc 19, lot H2, R-1552).
pub fn pairing_text_json(j: &Value) -> String {
    if lang() == Lang::En {
        return j["message"].as_str().unwrap_or_default().to_string();
    }
    let params: Params = j["params"]
        .as_object()
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    french_pairing(j["code"].as_str().unwrap_or_default(), &params)
}

fn french_pairing(code: &str, p: &Params) -> String {
    match code {
        "npt_iso" | "iso_npt" => "NPT (60°) et filetages gaz ISO (profil Whitworth 55°) ne \
                                  doivent pas être assemblés."
            .into(),
        "npt_npt" => "NPT × NPT : étanche avec une pâte ou un ruban ; l'étanchéité à sec \
                      demande du NPTF (ASME B1.20.3) des deux côtés."
            .into(),
        "r_rc" => "R × Rc : étanche dans le filet (ISO 7-1, R2/Rc d'EN 10226), avec un \
                   produit d'étanchéité."
            .into(),
        "r_rp" => "R × Rp : étanche dans le filet (ISO 7-1, R1/Rp d'EN 10226), avec un \
                   produit d'étanchéité."
            .into(),
        "r_g" => "R × G : se visse, mais n'est pas étanche dans le filet (G, ISO 228-1 : \
                  étanchéité par joint ou par portée)."
            .into(),
        "g_g" => "G × G : assemblage mécanique, non étanche dans le filet (ISO 228-1 : \
                  étanchéité par joint ou par portée)."
            .into(),
        "g_iso7" => "G mâle dans un taraudage ISO 7 : appariement étanche non normalisé.".into(),
        "custom" => "Filetage personnalisé : aucun appariement normalisé, vérifiez vous-même \
                     les profils (angle, profondeur, conicité)."
            .into(),
        "same_family" => "Même famille de filetage.".into(),
        "same_system" => "Même système de filetage.".into(),
        "families" => format!(
            "{} et {} ne s'assemblent pas.",
            family(s(p, "external")),
            family(s(p, "internal"))
        ),
        "sides" => "Un appariement demande un filetage extérieur et un taraudage.".into(),
        "hand" => "Un filetage à droite et un filetage à gauche ne s'assemblent pas.".into(),
        "starts" => "Les nombres d'entrées diffèrent.".into(),
        "unknown_family" => "Famille de filetage inconnue.".into(),
        "size" => format!(
            "{} et {} n'ont pas la même taille ou le même pas.",
            s(p, "external"),
            s(p, "internal")
        ),
        // Appariement sur les cotes (R-1206) : la cote fautive et l'écart.
        "angle" => format!(
            "Angles de profil différents : {}° (mâle) et {}° (femelle).",
            n(p, "external_deg"),
            n(p, "internal_deg")
        ),
        "pitch" => format!(
            "Pas différents : {} mm (mâle) et {} mm (femelle), écart {} mm.",
            n(p, "external_mm"),
            n(p, "internal_mm"),
            n(p, "gap_mm")
        ),
        "taper" => format!(
            "Conicités différentes : {} (mâle) et {} (femelle).",
            s(p, "external"),
            s(p, "internal")
        ),
        "gauge" => format!(
            "Diamètres de jauge différents (filetages coniques) : écart {} mm.",
            n(p, "gap_mm")
        ),
        "clearance" => format!(
            "Interférence sur le diamètre {} : mâle jusqu'à Ø {} mm, femelle dès Ø {} mm, \
             écart {} mm.",
            diameter_name(s(p, "diameter")),
            n(p, "external_mm"),
            n(p, "internal_mm"),
            n(p, "gap_mm")
        ),
        "engagement" => format!(
            "Aucun engagement radial : Ø majeur du mâle dès {} mm, Ø mineur de la femelle \
             jusqu'à {} mm (écart {} mm).",
            n(p, "external_mm"),
            n(p, "internal_mm"),
            n(p, "gap_mm")
        ),
        // Jeu nul : contact, pas interférence (revue doc 19, lot H2, R-1553).
        "no_clearance" => format!(
            "Ajustement sans jeu : mâle jusqu'à Ø {} mm, femelle dès Ø {} mm sur le diamètre \
             {} (contact, aucune interférence). Prévoyez un jeu pour pouvoir visser.",
            n(p, "external_mm"),
            n(p, "internal_mm"),
            diameter_name(s(p, "diameter"))
        ),
        "dimensions_ok" if s(p, "diameter").is_empty() => {
            "Mêmes profil, pas, conicité et diamètre de jauge.".into()
        }
        "dimensions_ok" => format!(
            "Cotes compatibles : jeu minimal {} mm sur le diamètre {}, engagement radial {} mm.",
            n(p, "gap_mm"),
            diameter_name(s(p, "diameter")),
            n(p, "engagement_mm")
        ),
        _ => "Appariement à vérifier.".into(),
    }
}

/// French name of a diameter of the pairing (`major`, `pitch`, `minor`).
fn diameter_name(id: &str) -> &str {
    match id {
        "major" => "majeur",
        "pitch" => "moyen",
        "minor" => "mineur",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGLISH: &[&str] = &[
        " the ", " is ", " and ", "must", "needs", "thread", "length", "below",
    ];

    fn p(pairs: &[(&str, Value)]) -> Params {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn every_thread_finding_and_pairing_reads_in_french() {
        let d = ("designation", Value::from("M10x1.5-6g"));
        let cases = [
            (
                "unknown",
                p(&[
                    d.clone(),
                    ("size", "M7".into()),
                    ("family", "metric-coarse".into()),
                ]),
            ),
            (
                "kind",
                p(&[
                    d.clone(),
                    ("family", "r".into()),
                    ("only", "external".into()),
                ]),
            ),
            (
                "class",
                p(&[
                    d.clone(),
                    ("class", "9z".into()),
                    ("expected", serde_json::json!(["6g", "6h"])),
                ]),
            ),
            ("custom", p(&[d.clone(), ("base", "".into())])),
            (
                "table_status",
                p(&[d.clone(), ("row", "M10".into()), ("status", "draft".into())]),
            ),
            (
                "taper",
                p(&[d.clone(), ("taper", "1:16".into()), ("face", "0".into())]),
            ),
            (
                "diameter",
                p(&[
                    d.clone(),
                    ("diameter", "9.2".into()),
                    ("expected", serde_json::json!(["Ø9.7–9.97"])),
                    ("candidates", serde_json::json!(["M9"])),
                ]),
            ),
            (
                "length",
                p(&[
                    d.clone(),
                    ("case", "short_engagement".into()),
                    ("length", "2.5".into()),
                    ("min", "4.5".into()),
                ]),
            ),
        ];
        for (code, params) in &cases {
            let t = french_issue(code, params);
            assert!(t.starts_with("M10x1.5-6g"), "{code}: {t}");
            let padded = format!(" {t} ");
            for w in ENGLISH {
                assert!(!padded.contains(w), "{code}: « {w} » in {t}");
            }
        }
        assert!(french_issue("diameter", &cases[6].1).contains("Ø9,2 mm"));
        for code in [
            "npt_iso",
            "iso_npt",
            "npt_npt",
            "r_rc",
            "r_rp",
            "r_g",
            "g_g",
            "g_iso7",
            "custom",
            "same_family",
            "same_system",
            "families",
            "sides",
            "hand",
            "starts",
            "unknown_family",
            "size",
            "angle",
            "pitch",
            "taper",
            "gauge",
            "clearance",
            "engagement",
            "dimensions_ok",
            "no_clearance",
        ] {
            let params = p(&[("external", "npt".into()), ("internal", "g".into())]);
            let t = french_pairing(code, &params);
            assert_ne!(t, "Appariement à vérifier.", "{code}");
            let padded = format!(" {t} ");
            for w in [" the ", " and ", "must", "do not"] {
                assert!(!padded.contains(w), "{code}: « {w} » in {t}");
            }
        }
    }

    #[test]
    fn dimension_pairings_name_the_diameter_and_the_gap() {
        // R-1206 : la phrase nomme la cote fautive et l'écart, nombres à la française.
        let t = french_pairing(
            "clearance",
            &p(&[
                ("diameter", "pitch".into()),
                ("external_mm", "9.1".into()),
                ("internal_mm", "9.026".into()),
                ("gap_mm", "-0.074".into()),
            ]),
        );
        assert!(
            t.contains("diamètre moyen") && t.contains("-0,074 mm"),
            "{t}"
        );
        let t = french_pairing(
            "dimensions_ok",
            &p(&[
                ("diameter", "major".into()),
                ("gap_mm", "0.05".into()),
                ("engagement_mm", "0.6".into()),
            ]),
        );
        assert!(t.contains("0,05 mm sur le diamètre majeur"), "{t}");
    }

    #[test]
    fn real_findings_carry_their_values() {
        // Les valeurs du cœur suffisent à rédiger la phrase (aucune lecture du message).
        use poncelet_core::threads::{Hand, Thread, ThreadKind, parse_designation};
        let spec = parse_designation("M10").expect("M10").spec;
        let t = Thread::from_spec(spec, ThreadKind::External, "", Hand::Right, 1).expect("t");
        let face = poncelet_core::threads::check::FaceMeasure {
            diameter_mm: 8.0,
            taper: 0.0,
            length_mm: 2.0,
            tolerance_mm: 0.01,
        };
        let issues = poncelet_core::threads::check_thread(&t, Some(&face));
        assert!(!issues.is_empty());
        for i in &issues {
            assert_eq!(i.params["designation"], t.designation.as_str());
            let fr = french_issue(i.code, &i.params);
            assert!(!fr.contains("point à vérifier"), "{}: {fr}", i.code);
        }
        assert!(issues.iter().any(|i| i.code == "diameter"));
    }
}
