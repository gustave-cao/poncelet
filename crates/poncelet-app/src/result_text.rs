//! Readable results of the read-only checks of the dialogs (review doc 19, vague de
//! contrôle, lot C, R-1129).
//!
//! Conception (français) : la carte « Résultat » d'un dialogue montrait la réponse JSON
//! « lisible » (« Ok : oui · Corps : … · Errors : · Threads : »), avec des clés et des
//! messages anglais. Pour Vérifier et Interférences, le résultat est rédigé ici : le
//! verdict en tête, puis une ligne par problème (« Axe1 ∩ Support2 · 61 mm³ · profondeur
//! 0,2 mm »). Les détails techniques (triangles, tolérance, paires testées, messages
//! anglais du noyau) restent au mode développeur, qui montre le JSON brut.

use gustave_widgets::Msg;
use gustave_widgets::numfmt;
use serde_json::Value;

/// Text of the result of `op` shown in its dialog, `None` for the generic presentation.
pub fn result_text(op: &str, result: &Value) -> Option<String> {
    match op {
        "design.check" => Some(check_text(result)),
        "design.interference" => Some(interference_text(result)),
        // Lot L2 du doc 19 : nomenclature de l'assemblage.
        "design.assembly.bom" => Some(crate::dialogs::lot_l2::bom_text(result)),
        "design.gem.estimate" => crate::dialogs::lot_bj::estimate_text(result),
        "design.ring.size" => crate::dialogs::lot_bj::ring_size_text(result),
        "design.casting.check" => crate::dialogs::lot_bj_cast::casting_check_text(result),
        "design.gem.place" => crate::dialogs::lot_bj_cast::place_text(result),
        "design.jewel.summary" => crate::dialogs::lot_bj_cast::summary_text(result),
        "design.gem.row" => crate::dialogs::lot_bj_p2::row_text(result),
        "design.ring.resize" => crate::dialogs::lot_bj_p3::resize_text(result),
        "design.print.advice" => crate::dialogs::lot_bj_p3::print_text(result),
        "design.casting.sprue" => crate::dialogs::lot_bj_p3::sprue_text(result),
        "design.gem.render" => crate::dialogs::lot_bj_p3::render_text(result),
        _ => None,
    }
}

/// Toasts of the jewellery operations that change the part (doc 24, F-12): the first
/// line of their worded result, the whole text on hover; a warning when something does
/// not follow or a problem is found.
pub fn write_toasts(op: &str, result: &Value) -> Option<Vec<gustave_shell::ResultToast>> {
    // Doc 24, F-15 : les alertes du serti construit (pierre trop haute, grain qui ne
    // touche rien, seconde galerie impossible…), pas seulement celles des cotes.
    if op == "design.setting" {
        let alerts = list(result, "alerts");
        if alerts.is_empty() {
            return None;
        }
        let name = str_of(result, "name");
        let mut out = vec![(
            gustave_widgets::toast::ToastKind::Success,
            Msg::Applied.fmt(&[&name]),
            None,
        )];
        for a in alerts {
            if let Ok(a) =
                serde_json::from_value::<poncelet_core::jewelry::setting::Alert>(a.clone())
            {
                out.push((
                    gustave_widgets::toast::ToastKind::Warning,
                    crate::dialogs::lot_bj::alert_text(&a),
                    None,
                ));
            }
        }
        return Some(out);
    }
    let text = match op {
        "design.gem.place" | "design.gem.row" | "design.ring.resize" | "design.casting.sprue" => {
            result_text(op, result)?
        }
        _ => return None,
    };
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default().to_string();
    let rest: Vec<&str> = lines.collect();
    let warn = !list(result, "issues").is_empty()
        || list(result, "notes").iter().any(|n| {
            matches!(
                n.get("kind").and_then(Value::as_str).or_else(|| n.as_str()),
                Some(
                    "not_resizable"
                        | "fixed_position"
                        | "expression_replaced"
                        | "stone_too_deep"
                        | "stone_too_wide"
                        | "halo_unsupported"
                        | "service_refuses"
                )
            )
        });
    let kind = if warn {
        gustave_widgets::toast::ToastKind::Warning
    } else {
        gustave_widgets::toast::ToastKind::Success
    };
    let mut out = vec![(kind, first, (!rest.is_empty()).then(|| text.clone()))];
    // Les lignes suivantes restent lisibles sans survol : un message par ligne.
    for l in rest.into_iter().take(6) {
        out.push((kind, l.to_string(), None));
    }
    Some(out)
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn problems_text(n: usize) -> String {
    if n == 1 {
        Msg::OneProblem.text().to_string()
    } else {
        Msg::ManyProblems.fmt(&[&n])
    }
}

/// `design.check`: verdict, objects in error, invalid bodies, thread findings, assembly.
fn check_text(r: &Value) -> String {
    let mut lines = Vec::new();
    // Objets en erreur : `[nom, fault]`, rédigés depuis le code (ADR-0021).
    for e in list(r, "errors") {
        let name = e.get(0).and_then(Value::as_str).unwrap_or_default();
        let text = e
            .get(1)
            .cloned()
            .and_then(|f| serde_json::from_value::<gustave_document::Fault>(f).ok())
            .map(|f| gustave_shell::doc_view::fault_text(&f))
            .unwrap_or_default();
        lines.push(format!("{name} : {text}"));
    }
    for b in list(r, "bodies") {
        let name = str_of(b, "body");
        if b.get("valid").and_then(Value::as_bool) == Some(true) {
            lines.push(Msg::CheckBodyValid.fmt(&[&name]));
            continue;
        }
        let mut why = Vec::new();
        if b.get("closed").and_then(Value::as_bool) == Some(false) {
            why.push(Msg::CheckBodyOpen.text());
        }
        if b.get("manifold").and_then(Value::as_bool) == Some(false) {
            why.push(Msg::CheckBodyNonManifold.text());
        }
        if b.get("oriented").and_then(Value::as_bool) == Some(false) {
            why.push(Msg::CheckBodyOrientation.text());
        }
        lines.push(Msg::CheckBodyInvalid.fmt(&[&name, &why.join(", ")]));
    }
    // Filetages : seulement s'il y en a (R-1129).
    for t in list(r, "threads") {
        let designation = str_of(t, "designation");
        let feature = str_of(t, "feature");
        let issues = list(t, "issues");
        if issues.is_empty() {
            lines.push(Msg::CheckThreadOk.fmt(&[&designation, &feature]));
        }
        for i in issues {
            let text = crate::thread_texts::issue_text_json(i);
            lines.push(Msg::CheckThreadIssue.fmt(&[&designation, &feature, &text]));
        }
    }
    let assembly = list(r, "assembly").len();
    if assembly > 0 {
        lines.push(Msg::CheckAssemblyProblems.fmt(&[&assembly]));
    }
    lines.extend(list(r, "interferences").iter().map(interference_row));
    for m in list(r, "missing_parts") {
        lines.push(Msg::CheckMissingPart.fmt(&[&str_of(m, "component"), &str_of(m, "path")]));
    }
    // Appariement choisi dans le dialogue (revue doc 19, lot H2, R-1552) : le même verdict
    // que la ligne en direct, compté dans le résultat.
    let pairing = r.get("pairing").filter(|p| p.is_object());
    let pairing_level = pairing.map_or("", |p| str_of(p, "verdict"));
    if let Some(p) = pairing {
        lines.push(Msg::CheckPairing.fmt(&[
            &str_of(p, "external"),
            &str_of(p, "internal"),
            &crate::thread_texts::pairing_text_json(p),
        ]));
    }
    let ok = r.get("ok").and_then(Value::as_bool).unwrap_or(false);
    let verdict = if ok && pairing_level == "warning" {
        Msg::ChecksOneWarning.text().to_string()
    } else if ok {
        Msg::ChecksClean.text().to_string()
    } else {
        let n = list(r, "errors").len()
            + list(r, "bodies")
                .iter()
                .filter(|b| b.get("valid").and_then(Value::as_bool) != Some(true))
                .count()
            + list(r, "threads")
                .iter()
                .filter(|t| {
                    list(t, "issues")
                        .iter()
                        .any(|i| str_of(i, "severity") == "error")
                })
                .count()
            + assembly
            + list(r, "interferences").len()
            + list(r, "missing_parts").len()
            + usize::from(pairing_level == "error");
        problems_text(n.max(1))
    };
    std::iter::once(verdict)
        .chain(lines)
        .collect::<Vec<_>>()
        .join("\n")
}

/// « Axe1 ∩ Support2 · 61 mm³ · profondeur 0,2 mm ».
fn interference_row(i: &Value) -> String {
    let a = str_of(i, "a");
    let b = str_of(i, "b");
    if i.get("uncertain").is_some_and(|u| !u.is_null()) {
        return Msg::InterferenceUncertainRow.fmt(&[&a, &b]);
    }
    let volume =
        crate::model::volume_text(i.get("volume_mm3").and_then(Value::as_f64).unwrap_or(0.0));
    let depth = numfmt::mm(i.get("depth_mm").and_then(Value::as_f64).unwrap_or(0.0), 2);
    Msg::InterferenceDepthRow.fmt(&[&a, &b, &volume, &depth])
}

/// `design.interference`: verdict, one line per pair, contacts.
fn interference_text(r: &Value) -> String {
    let found = list(r, "interferences");
    let mut lines = vec![match found.len() {
        0 => Msg::AssemblyNoInterference.text().to_string(),
        1 => Msg::InterferenceCountOne.text().to_string(),
        n => Msg::InterferenceCountMany.fmt(&[&n]),
    }];
    lines.extend(found.iter().map(|i| {
        let row = interference_row(i);
        if i.get("threaded").and_then(Value::as_bool) == Some(true) {
            format!("{row} · {}", Msg::InterferenceThreaded.text())
        } else {
            row
        }
    }));
    let contacts: Vec<String> = list(r, "contacts")
        .iter()
        .filter_map(|c| {
            let c = c.as_array()?;
            Some(format!(
                "{} – {}",
                c.first()?.as_str()?,
                c.get(1)?.as_str()?
            ))
        })
        .collect();
    if !contacts.is_empty() {
        lines.push(Msg::InterferenceContacts.fmt(&[&contacts.join(", ")]));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn f12_write_results_of_the_jewellery_tools_are_shown() {
        gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
        // Rang : l'écart réel et la note de l'alliance complète, en avertissement.
        let row = json!({"layout": "ring", "count": 28, "carats_total": 0.9, "gap_mm": 0.24,
            "notes": [{"kind": "not_resizable", "values": {}, "message": ""},
                      {"kind": "stone_too_deep", "values": {"gap_mm": 0.2, "min_mm": 0.5},
                       "message": ""}]});
        let t = write_toasts("design.gem.row", &row).expect("toasts");
        assert_eq!(t[0].0, gustave_widgets::toast::ToastKind::Warning);
        assert!(t.len() >= 3, "{t:?}");
        // Serti : les alertes de la construction.
        let set = json!({"name": "Setting1", "alerts": [
            {"kind": "stone_high", "values": {"mm": 0.6}, "message": "x"}]});
        let t = write_toasts("design.setting", &set).expect("toasts");
        assert!(t[1].1.contains("rondiste"), "{t:?}");
        assert!(write_toasts("design.setting", &json!({"name": "S", "alerts": []})).is_none());
        assert!(write_toasts("design.extrude", &json!({})).is_none());
    }

    #[test]
    fn check_and_interference_results_read_in_french() {
        gustave_widgets::i18n::set_lang(gustave_widgets::i18n::Lang::Fr);
        let check = json!({
            "ok": false,
            "bodies": [{"body": "Plaque", "feature": "Extrude1", "closed": true,
                "manifold": true, "oriented": true, "valid": true,
                "issues": [], "triangles": 12}],
            "errors": [],
            "threads": [],
            "interferences": [{"a": "Axe1", "body_a": "Axe", "b": "Support2",
                "body_b": "Support", "volume_mm3": 61.264873, "depth_mm": 0.2,
                "min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 1.0], "threaded": false}]
        });
        let t = result_text("design.check", &check)
            .expect("check text")
            .replace('\u{a0}', " ");
        assert!(t.starts_with("1 problème"), "{t}");
        assert!(
            t.contains("Axe1 ∩ Support2 · 61 mm³ · profondeur 0,2 mm"),
            "{t}"
        );
        assert!(t.contains("Plaque"), "{t}");
        for word in ["Ok", "Errors", "Threads", "Feature", "Volume", "Tolerance"] {
            assert!(!t.contains(word), "{word} in {t}");
        }
        let inter = json!({"interferences": [], "contacts": [["A1", "B1"]],
            "tested": 3, "occurrences": 2, "tolerance_mm": 0.01});
        let t = result_text("design.interference", &inter).expect("interference text");
        assert!(t.starts_with("Aucune interférence"), "{t}");
        assert!(
            t.contains("A1 – B1") && !t.contains("0,01") && !t.contains("0.01"),
            "{t}"
        );
        assert!(result_text("design.extrude", &json!({})).is_none());
    }
}
