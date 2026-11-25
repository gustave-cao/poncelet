//! Export dialog of Poncelet (revue doc 19, R-604 / R-605): list of formats, absolute
//! path in the document's folder with a file chooser, body, what the format keeps exact,
//! and the toasts reporting the written file.

use gustave_document::Document;
use gustave_shell::file_dialog::{FileDialog, FileOutcome};
use gustave_widgets::Msg;
use gustave_widgets::controls::{self, Button};
use gustave_widgets::style::theme;
use gustave_widgets::toast::ToastKind;
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};

/// Formats of `design.export`: (value, extensions, label).
pub const FORMATS: &[(&str, &[&str], Msg)] = &[
    ("step", &["step", "stp"], Msg::FormatStep214),
    ("step-ap242", &["step", "stp"], Msg::FormatStep242),
    ("stl", &["stl"], Msg::FormatStl),
    ("stl-ascii", &["stl"], Msg::FormatStlAscii),
    ("obj", &["obj"], Msg::FormatObj),
    ("glb", &["glb"], Msg::FormatGlb),
    ("3mf", &["3mf"], Msg::Format3mf),
];

/// File name (without extension) proposed for an export: the document title, else the
/// name of its file, else `piece`.
pub fn export_stem(doc: &Document, path: Option<&Path>) -> String {
    let title = doc.meta.title.trim();
    if !title.is_empty() {
        return title.to_string();
    }
    path.and_then(Path::file_stem)
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "piece".to_string())
}

/// Format of the parameters: `format`, else deduced from the path's extension (as the
/// operation does), else STEP.
pub fn format_of(params: &Json) -> &'static str {
    if let Some(f) = params.get("format").and_then(Json::as_str)
        && let Some((v, _, _)) = FORMATS.iter().find(|(v, _, _)| *v == f)
    {
        return v;
    }
    let path = params
        .get("path")
        .and_then(Json::as_str)
        .unwrap_or_default();
    let ext = Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    FORMATS
        .iter()
        .find(|(_, exts, _)| exts.contains(&ext.as_str()))
        .map_or("step", |(v, _, _)| v)
}

/// `path` with the extension of `format` (unchanged when it already has one of them).
pub fn with_format_extension(path: &str, format: &str) -> String {
    let Some((_, exts, _)) = FORMATS.iter().find(|(v, _, _)| *v == format) else {
        return path.to_string();
    };
    let p = Path::new(path);
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if exts.contains(&ext.as_str()) {
        return path.to_string();
    }
    p.with_extension(exts[0]).display().to_string()
}

/// Absolute form of a written path (the operation writes relative paths in the folder
/// of the process).
fn absolute(path: &str) -> PathBuf {
    let p = PathBuf::from(path);
    std::fs::canonicalize(&p).unwrap_or_else(|_| {
        if p.is_absolute() {
            p
        } else {
            std::env::current_dir().map(|d| d.join(&p)).unwrap_or(p)
        }
    })
}

/// Toasts after an export: the absolute path written, the exact cylinders and, when
/// curved surfaces stay as facets, a warning (R-604, R-605).
pub fn export_toasts(result: &Json) -> Vec<gustave_shell::ResultToast> {
    let path = absolute(result["path"].as_str().unwrap_or_default());
    // Nom du fichier seul, chemin complet au survol (R-508, R-1133).
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let mut done = Msg::ExportedTo.fmt(&[&name]);
    let cylinders = result["cylindrical_faces"].as_u64().unwrap_or(0);
    if cylinders > 0 {
        done = format!("{done} · {}", Msg::ExportCylinders.fmt(&[&cylinders]));
    }
    let cones = result["conical_faces"].as_u64().unwrap_or(0);
    if cones > 0 {
        done = format!("{done} · {}", Msg::ExportCones.fmt(&[&cones]));
    }
    // Doc 24, F-11 : volume du métal écrit pour la fonte (surépaisseur comprise).
    if let Some(v) = result["volume_mm3"].as_f64() {
        done = format!(
            "{done} · {}",
            Msg::ExportCastVolume.fmt(&[&gustave_widgets::numfmt::number(v, 1)])
        );
    }
    let mut out = vec![(ToastKind::Success, done, Some(path.display().to_string()))];
    // Filetages cosmétiques absents du fichier (revue doc 19, lot H2, R-1563).
    let cosmetic = result["cosmetic_threads"].as_u64().unwrap_or(0);
    if cosmetic > 0 {
        out.push((
            ToastKind::Warning,
            Msg::ExportCosmeticThreads.fmt(&[&cosmetic]),
            None,
        ));
    }
    let faceted = result["faceted_curved"].as_u64().unwrap_or(0);
    if faceted > 0 {
        out.push((
            ToastKind::Warning,
            Msg::ExportApproximated.fmt(&[&faceted]),
            None,
        ));
    } else if !result["format"]
        .as_str()
        .unwrap_or_default()
        .starts_with("step")
    {
        out.push((
            ToastKind::Info,
            Msg::ExportMeshNote.text().to_string(),
            None,
        ));
    }
    out
}

fn browse_id() -> egui::Id {
    egui::Id::unique("poncelet.export.browse")
}

/// Dedicated form of `design.export`.
pub fn export_form(ui: &mut egui::Ui, params: &mut Json, doc: &Document) -> bool {
    let mut changed = false;
    // Dernier format choisi (revue doc 19, lot H3, R-1610) : un dialogue neuf (pas encore
    // de `format`) le reprend au lieu de revenir à STEP à chaque ouverture.
    let remembered = egui::Id::unique("poncelet.export.last_format");
    if params.get("format").is_none()
        && format_of(params) == "step"
        && let Some(last) = ui.ctx().data_mut(|d| d.get_persisted::<String>(remembered))
        && let Some((v, _, _)) = FORMATS.iter().find(|(v, _, _)| *v == last)
    {
        params["format"] = json!(v);
        let path = params["path"].as_str().unwrap_or_default().to_string();
        if !path.is_empty() {
            params["path"] = json!(with_format_extension(&path, v));
        }
        changed = true;
    }
    // Format : liste fermée ; changer de format change l'extension du fichier.
    let format = format_of(params);
    if params.get("format").and_then(Json::as_str) != Some(format) {
        params["format"] = json!(format);
        changed = true;
    }
    controls::label(ui, Msg::FieldExportFormat.text());
    let shown = FORMATS
        .iter()
        .find(|(v, _, _)| *v == format)
        .map_or("", |(_, _, l)| l.text());
    controls::dropdown(ui, "export-format", shown, |ui| {
        for (v, _, label) in FORMATS {
            if controls::choice_item(ui, *v == format, label.text()) && *v != format {
                params["format"] = json!(v);
                let path = params["path"].as_str().unwrap_or_default().to_string();
                params["path"] = json!(with_format_extension(&path, v));
                ui.ctx()
                    .data_mut(|d| d.insert_persisted(remembered, v.to_string()));
                changed = true;
            }
        }
    });
    let format = format_of(params);
    // Fichier : chemin absolu, sélecteur de fichiers.
    controls::label(ui, Msg::FieldExportFile.text());
    let mut path = params["path"].as_str().unwrap_or_default().to_string();
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 110.0).max(120.0);
        if controls::text_input(ui, &mut path, "piece.step", w).changed() {
            params["path"] = json!(path.trim());
            changed = true;
        }
        if Button::new(Msg::Browse.text()).show(ui).clicked() {
            let current = PathBuf::from(path.trim());
            let dir = current
                .parent()
                .filter(|d| d.is_dir())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
            let name = current
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let exts = FORMATS
                .iter()
                .find(|(v, _, _)| *v == format)
                .map_or(&["step"][..], |(_, e, _)| e);
            let label = Msg::FileOfType.fmt(&[&exts.join(", ")]);
            let fd = FileDialog::save(Msg::ExportTitle.text(), dir, &name, exts, &label);
            ui.ctx().data_mut(|d| d.insert_temp(browse_id(), fd));
        }
    });
    if let Some(mut fd) = ui.ctx().data_mut(|d| d.get_temp::<FileDialog>(browse_id())) {
        match fd.show(ui.ctx()) {
            FileOutcome::Pending => {
                ui.ctx().data_mut(|d| d.insert_temp(browse_id(), fd));
            }
            outcome => {
                ui.ctx().data_mut(|d| d.remove::<FileDialog>(browse_id()));
                if let FileOutcome::Chosen(p) = outcome {
                    params["path"] = json!(p.display().to_string());
                    changed = true;
                }
            }
        }
    }
    // Corps : tous (un fichier) ou un seul.
    controls::label(ui, Msg::FieldExportBody.text());
    let bodies: Vec<String> = poncelet_core::bodies(doc)
        .into_iter()
        .map(|b| b.name)
        .collect();
    let body = params
        .get("body")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string();
    // Dans un assemblage, « tout » comprend aussi les pièces visibles (lot 7, R-704).
    let all = if poncelet_core::assembly::occurrences(doc).is_empty() {
        Msg::ExportAllBodies
    } else {
        Msg::ExportEverything
    };
    let shown = if body.is_empty() {
        all.text().to_string()
    } else {
        body.clone()
    };
    controls::dropdown(ui, "export-body", &shown, |ui| {
        if controls::choice_item(ui, body.is_empty(), all.text()) && !body.is_empty() {
            if let Some(m) = params.as_object_mut() {
                m.remove("body");
            }
            changed = true;
        }
        for b in &bodies {
            if controls::choice_item(ui, *b == body, b) && *b != body {
                params["body"] = json!(b);
                changed = true;
            }
        }
    });
    // Ce que le format garde exact (R-605).
    let warning = theme(ui.ctx()).palette.warning;
    // Filetages cosmétiques : aucun format ne les porte (R-1563).
    let cosmetic = poncelet_core::cosmetic_threads(doc);
    if cosmetic > 0 {
        controls::colored(ui, Msg::ExportCosmeticThreads.fmt(&[&cosmetic]), warning);
    }
    if format.starts_with("step") {
        let mut faceted = params["faceted"].as_bool().unwrap_or(false);
        if controls::checkbox(ui, &mut faceted, Msg::ExportFaceted.text()).changed() {
            params["faceted"] = json!(faceted);
            changed = true;
        }
        controls::colored(ui, Msg::ExportStepNote.text(), warning);
    } else {
        // Remis à faux, pas retiré (lot J2 du doc 19, ENV4-11) : le formulaire généré
        // garde la case du schéma et la rendait à chaque image ; la retirer comptait
        // comme une modification à chaque image, l'aperçu était jeté et relancé sans fin.
        if params["faceted"].as_bool() == Some(true) {
            params["faceted"] = json!(false);
            changed = true;
        }
        controls::colored(ui, Msg::ExportMeshNote.text(), warning);
        // Lot BJ : un bijou se fond sans ses pierres.
        if doc
            .objects()
            .any(|o| poncelet_core::jewelry::is_jewelry_kind(&o.kind))
        {
            controls::muted(ui, Msg::ExportCastingHint.text());
        }
    }
    changed |= jewelry_options(ui, params, doc);
    changed
}

/// Lot BJ : état des sertis exporté (sans changer la pièce) et pierres laissées hors du
/// fichier ; avertissement quand des sertis fermés partent à la fonte.
fn jewelry_options(ui: &mut egui::Ui, params: &mut Json, doc: &Document) -> bool {
    use poncelet_core::jewelry::{GEM_KIND, SETTING_KIND};
    let settings: Vec<&gustave_document::Object> =
        doc.objects().filter(|o| o.kind == SETTING_KIND).collect();
    let has_gems = doc.objects().any(|o| o.kind == GEM_KIND);
    let mut changed = false;
    if !settings.is_empty() {
        controls::label(ui, Msg::FieldExportSettingState.text());
        let current = params["setting_state"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let options = [
            ("", Msg::ExportStateAsModeled),
            ("open", Msg::ExportStateOpen),
            ("set", Msg::ExportStateSet),
        ];
        let shown = options
            .iter()
            .find(|(v, _)| *v == current)
            .map_or(Msg::ExportStateAsModeled.text(), |(_, m)| m.text());
        controls::dropdown(ui, "export-setting-state", shown, |ui| {
            for (v, m) in options {
                if controls::choice_item(ui, v == current, m.text()) && v != current {
                    if v.is_empty() {
                        if let Some(o) = params.as_object_mut() {
                            o.remove("setting_state");
                        }
                    } else {
                        params["setting_state"] = json!(v);
                    }
                    changed = true;
                }
            }
        });
    }
    if has_gems {
        // Pour la fonte, les pierres restent toujours dehors : la case est grisée et
        // cochée (doc 24, F-29).
        let for_casting = params["for_casting"].as_bool().unwrap_or(false);
        let mut exclude = for_casting || params["exclude_stones"].as_bool().unwrap_or(false);
        let r = ui
            .add_enabled_ui(!for_casting, |ui| {
                controls::checkbox(ui, &mut exclude, Msg::ExportExcludeStones.text())
            })
            .inner;
        if !for_casting && r.changed() {
            params["exclude_stones"] = json!(exclude);
            changed = true;
        }
    }
    if casting_with_set_settings(params, doc) {
        let warning = theme(ui.ctx()).palette.warning;
        controls::colored(ui, Msg::ExportSetForCasting.text(), warning);
    }
    // Doc 23, A-01 et A-06 : fichier contrôlé pour la fonte, retrait et surépaisseur.
    if !settings.is_empty() || has_gems || params["for_casting"].as_bool().unwrap_or(false) {
        let mut casting = params["for_casting"].as_bool().unwrap_or(false);
        if controls::checkbox(ui, &mut casting, Msg::ExportForCasting.text()).changed() {
            params["for_casting"] = json!(casting);
            changed = true;
        }
        if casting {
            changed |= number_input(ui, params, "shrink_pct", Msg::FieldShrinkPct, "0");
            controls::muted(ui, Msg::ShrinkHint.text());
            changed |= number_input(
                ui,
                params,
                "finish_allowance",
                Msg::FieldFinishAllowance,
                "0",
            );
            controls::muted(ui, Msg::AllowanceHint.text());
        }
    }
    changed
}

/// A number typed in a text field (« 1,5 »), stored as a number in `key` (removed when
/// empty); the text being typed is kept between frames.
fn number_input(
    ui: &mut egui::Ui,
    params: &mut Json,
    key: &str,
    label: Msg,
    placeholder: &str,
) -> bool {
    controls::label(ui, label.text());
    let id = egui::Id::unique(("export-number", key));
    let stored = params[key].as_f64();
    let mut text = ui
        .ctx()
        .data_mut(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| {
            stored.map_or_else(String::new, |v| gustave_widgets::numfmt::number(v, 2))
        });
    let before = text.clone();
    controls::text_input(ui, &mut text, placeholder, 120.0);
    if text == before {
        return false;
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, text.clone()));
    match poncelet_core::jewelry::parse_number(&text) {
        Some(v) => params[key] = json!(v),
        None => {
            if let Some(o) = params.as_object_mut() {
                o.remove(key);
            }
        }
    }
    true
}

/// `true` when an export meant for casting (stones left out, mesh format) writes closed
/// settings: imposed `set` state, or settings left set in the part.
pub fn casting_with_set_settings(params: &Json, doc: &Document) -> bool {
    use poncelet_core::jewelry::SETTING_KIND;
    let casting = params["exclude_stones"].as_bool().unwrap_or(false)
        && !format_of(params).starts_with("step");
    if !casting {
        return false;
    }
    match params["setting_state"].as_str() {
        Some("set") => true,
        Some(_) => false,
        None => doc.objects().any(|o| {
            o.kind == SETTING_KIND
                && !matches!(&o.props.get("state"), Some(gustave_document::Value::Text(t)) if t == "open")
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_export_is_named_after_the_document() {
        assert_eq!(export_stem(&Document::new("equerre"), None), "equerre");
        assert_eq!(
            export_stem(&Document::new(""), Some(Path::new("/a/plaque.gustave"))),
            "plaque"
        );
        assert_eq!(export_stem(&Document::new("  "), None), "piece");
    }

    #[test]
    fn the_format_follows_the_path_and_changes_its_extension() {
        assert_eq!(format_of(&json!({"path": "/a/p.STL"})), "stl");
        assert_eq!(format_of(&json!({"path": "/a/p"})), "step");
        assert_eq!(
            format_of(&json!({"path": "/a/p.stl", "format": "obj"})),
            "obj"
        );
        assert_eq!(with_format_extension("/a/p.step", "3mf"), "/a/p.3mf");
        assert_eq!(with_format_extension("/a/p.stp", "step-ap242"), "/a/p.stp");
        assert_eq!(with_format_extension("/a/p", "glb"), "/a/p.glb");
    }

    #[test]
    fn export_toasts_give_the_path_and_warn_about_facets() {
        let t = export_toasts(&json!({
            "path": "/tmp/p.step", "format": "step",
            "cylindrical_faces": 4, "conical_faces": 3, "faceted_curved": 2
        }));
        assert_eq!(t[0].0, ToastKind::Success);
        // Nom seul dans le texte, chemin complet au survol (R-1133).
        assert!(
            t[0].1.contains("p.step") && !t[0].1.contains("/tmp"),
            "{}",
            t[0].1
        );
        assert_eq!(t[0].2.as_deref(), Some("/tmp/p.step"));
        assert!(t[0].1.contains('4'));
        // R-1137 : les cônes exacts sont annoncés aussi.
        assert!(t[0].1.contains(&Msg::ExportCones.fmt(&[&3])), "{}", t[0].1);
        assert_eq!(t[1].0, ToastKind::Warning);
        let t = export_toasts(&json!({"path": "rel.stl", "format": "stl"}));
        let cwd = std::env::current_dir().expect("cwd");
        let detail = t[0].2.clone().unwrap_or_default();
        assert!(detail.contains(&cwd.display().to_string()), "{detail}");
        assert_eq!(t[1].0, ToastKind::Info);
    }

    /// ENV4-11 (lot J2 du doc 19) : en STL, le formulaire ne compte plus de modification à
    /// chaque image (le formulaire généré rend `faceted: false` ; le retirer relançait
    /// l'aperçu sans fin).
    #[test]
    fn env4_11_a_mesh_format_form_is_stable_from_frame_to_frame() {
        let ctx = egui::Context::default();
        let doc = Document::new("p");
        for fmt in ["stl", "obj", "3mf"] {
            let mut params =
                json!({"format": fmt, "path": format!("/tmp/p.{fmt}"), "faceted": false});
            let mut changed = true;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                changed = export_form(ui, &mut params, &doc);
            });
            out.textures_delta.clear();
            assert!(!changed, "{fmt}: {params}");
            // Une case cochée en STEP est bien remise à faux.
            let mut params =
                json!({"format": fmt, "path": format!("/tmp/p.{fmt}"), "faceted": true});
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                changed = export_form(ui, &mut params, &doc);
            });
            out.textures_delta.clear();
            assert!(
                changed && params["faceted"] == json!(false),
                "{fmt}: {params}"
            );
        }
    }
}
