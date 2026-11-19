//! Lot L3 du doc 19 : éléments enregistrés, suite (doc 21, ADR-0032 révisé) —
//! paramètres d'un gabarit à l'insertion, nature et paramètres exposés à
//! l'enregistrement, catégories, menu des éléments de la liste (renommer, partager,
//! copier, supprimer), dialogues « Renommer ou décrire », « Partager », « Installer »,
//! « Supprimer ».
//!
//! Conception (français) :
//! - les valeurs d'un gabarit sont des champs de valeur ordinaires (`param_<nom>`,
//!   expressions de la pièce acceptées) ; vides, la valeur enregistrée s'applique et le
//!   champ le dit (« Vide : 8 mm ») ; les bornes sont rappelées ;
//! - la gestion de la bibliothèque passe par les opérations du cœur
//!   (`design.element.describe`, `.copy`, `.delete`, `.share`, `.install`), ouvertes
//!   depuis le menu contextuel d'une ligne de la liste : chacune a son dialogue court,
//!   la suppression demande la confirmation des opérations destructives ;
//! - le filtre de catégorie s'ajoute à la recherche ; il est gardé le temps de la
//!   session (mémoire du dialogue).

use super::lot_l1::{Listed, invalidate, user_dir};
use super::{FormCx, checkbox, combo, expr_bare, field_label, remove, set, text_of};
use egui::Ui;
use gustave_document::{Document, Value};
use gustave_shell::ShellRequest;
use gustave_widgets::Msg;
use gustave_widgets::controls;
use gustave_widgets::form_layout::group_title;
use poncelet_core::element::template::{PARAM_PREFIX, TemplateParam};
use serde_json::{Value as Json, json};
use std::path::Path;

fn category_id() -> egui::Id {
    egui::Id::unique("poncelet.element.category")
}

/// The category chosen above the list (empty: all).
pub(crate) fn category_filter(ui: &mut Ui, items: &[Listed]) -> String {
    let entries: Vec<_> = items.iter().map(|l| l.entry.clone()).collect();
    let cats = poncelet_core::element::library::categories(&entries);
    let mut current = ui
        .ctx()
        .data(|d| d.get_temp::<String>(category_id()))
        .unwrap_or_default();
    if cats.is_empty() {
        return String::new();
    }
    if !current.is_empty() && !cats.contains(&current) {
        current.clear();
    }
    let mut p = json!({"category": current});
    let mut opts: Vec<(&str, &str)> = vec![("", Msg::CategoryAll.text())];
    opts.extend(cats.iter().map(|c| (c.as_str(), c.as_str())));
    if combo(
        ui,
        "element-category",
        Msg::FieldCategory,
        &mut p,
        "category",
        &opts,
        "",
    ) {
        current = text_of(&p, "category");
        ui.ctx()
            .data_mut(|d| d.insert_temp(category_id(), current.clone()));
    }
    current
}

/// Context menu of a row of the library list: describe, share, copy, delete.
pub(crate) fn row_menu(r: &egui::Response, item: &Listed, cx: &mut FormCx<'_>) {
    let path = item.entry.path.clone();
    let user = user_dir();
    let project = cx.project.map(Path::to_path_buf);
    let mut out: Option<ShellRequest> = None;
    r.context_menu(|ui| {
        let invoke = |op: &str, params: Json| ShellRequest::Invoke {
            op: op.into(),
            params,
            preview: false,
        };
        if ui.button(Msg::MenuElementDescribe.text()).clicked() {
            out = Some(invoke(
                "design.element.describe",
                json!({"element": path, "name": item.entry.name,
                       "description": item.entry.description,
                       "keywords": item.entry.keywords,
                       "category": item.entry.category}),
            ));
            ui.close();
        }
        if ui.button(Msg::MenuElementShare.text()).clicked() {
            out = Some(invoke("design.element.share", json!({"element": path})));
            ui.close();
        }
        let target = if item.project { &user } else { &project };
        let label = if item.project {
            Msg::MenuElementCopyUser
        } else {
            Msg::MenuElementCopyProject
        };
        if let Some(dir) = target
            && ui.button(label.text()).clicked()
        {
            out = Some(ShellRequest::Execute {
                op: "design.element.copy".into(),
                params: json!({"element": path, "dir": dir.display().to_string()}),
            });
            ui.close();
        }
        ui.separator();
        if ui.button(Msg::MenuElementDelete.text()).clicked() {
            out = Some(invoke("design.element.delete", json!({"element": path})));
            ui.close();
        }
    });
    if let Some(req) = out {
        cx.requests.push(req);
    }
}

/// « Installer un élément partagé… » under the list.
pub(crate) fn install_button(ui: &mut Ui, cx: &mut FormCx<'_>) {
    if gustave_widgets::controls::Button::new(Msg::ElementInstallButton.text())
        .ghost()
        .height(22.0)
        .show(ui)
        .clicked()
    {
        let dir = user_dir().map(|d| d.display().to_string());
        cx.requests.push(ShellRequest::Invoke {
            op: "design.element.install".into(),
            params: json!({"dir": dir}),
            preview: false,
        });
    }
}

fn fold(text: &str) -> String {
    text.trim().to_string()
}

/// Fields of the parameters of a template (`param_<name>`), empty: the saved value.
pub(crate) fn params_section(
    ui: &mut Ui,
    doc: &Document,
    params: &mut Json,
    list: &[TemplateParam],
) -> bool {
    if list.is_empty() {
        return false;
    }
    let mut changed = false;
    group_title(ui, Msg::GroupElementParams.text());
    // Les valeurs vont dans `parameters` (clé déclarée par l'opération : le dialogue ne
    // garde que celles-là) ; une propriété `param_<nom>` de la fonction modifiée y passe.
    if !params.get("parameters").is_some_and(Json::is_object) {
        set(params, "parameters", json!({}));
        changed = true;
    }
    for p in list {
        let stored = format!("{PARAM_PREFIX}{}", p.name);
        if let Some(v) = params.get(&stored).filter(|v| !v.is_null()).cloned() {
            if params["parameters"].get(&p.name).is_none() {
                params["parameters"][&p.name] = v;
            }
            remove(params, &stored);
            changed = true;
        }
    }
    for p in list {
        let key = p.name.clone();
        let label = if p.description.trim().is_empty() {
            p.name.clone()
        } else {
            format!("{} — {}", p.name, fold(&p.description))
        };
        field_label(ui, &label);
        let hint = Msg::ElementParamDefault.fmt(&[&p.default]);
        changed |= expr_bare(
            ui,
            doc,
            "design.element",
            &key,
            Msg::GroupElementParams,
            &mut params["parameters"],
            Some(&hint),
        );
        if let (Some(a), Some(b)) = (&p.min, &p.max) {
            controls::muted(ui, Msg::ElementParamRange.fmt(&[a, b]));
        }
    }
    changed
}

/// Parameters of the part (`core.parameter`), in document order.
fn part_parameters(doc: &Document) -> Vec<String> {
    doc.objects()
        .filter(|o| o.kind == "core.parameter")
        .map(|o| o.name.clone())
        .collect()
}

/// Nature, exposed parameters and category of « Enregistrer comme élément ».
pub(crate) fn save_extras(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let mut changed = false;
    changed |= text_field(ui, Msg::FieldCategory, params, "category");
    let natures = [
        ("frozen", Msg::NatureFrozen.text()),
        ("template", Msg::NatureTemplate.text()),
    ];
    changed |= combo(
        ui,
        "element-save-nature",
        Msg::FieldNature,
        params,
        "nature",
        &natures,
        "frozen",
    );
    if text_of(params, "nature") != "template" {
        if params.get("parameters").is_some_and(|v| !v.is_null()) {
            remove(params, "parameters");
            changed = true;
        }
        return changed;
    }
    controls::muted(ui, Msg::TipNatureTemplate.text());
    let all = part_parameters(cx.doc);
    if all.is_empty() {
        controls::muted(ui, Msg::ElementNoParams.text());
        return changed;
    }
    field_label(ui, Msg::FieldExposedParams.text());
    let mut chosen: Vec<String> = params
        .get("parameters")
        .and_then(Json::as_array)
        .map(|l| {
            l.iter()
                .filter_map(Json::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    for name in &all {
        let mut on = chosen.contains(name);
        let value = cx
            .doc
            .by_name(name)
            .and_then(|o| o.props.get("value"))
            .map(|v| match v {
                Value::Expr(e) => e.clone(),
                other => format!("{other:?}"),
            })
            .unwrap_or_default();
        if ui.checkbox(&mut on, format!("{name} = {value}")).changed() {
            if on {
                chosen.push(name.clone());
            } else {
                chosen.retain(|n| n != name);
            }
            // Ordre de la table des paramètres.
            chosen.sort_by_key(|n| all.iter().position(|a| a == n));
            set(params, "parameters", json!(chosen));
            changed = true;
        }
    }
    controls::muted(ui, Msg::TemplateSaveHint.text());
    changed
}

fn text_field(ui: &mut Ui, label: Msg, params: &mut Json, key: &str) -> bool {
    field_label(ui, label.text());
    let mut t = text_of(params, key);
    if controls::text_input(ui, &mut t, "", f32::INFINITY).changed() {
        set(params, key, json!(t));
        return true;
    }
    false
}

/// A list typed as « a, b, c ».
fn list_field(ui: &mut Ui, label: Msg, params: &mut Json, key: &str) -> bool {
    field_label(ui, label.text());
    let id = egui::Id::unique(("poncelet.element.list-field", key));
    let stored: Vec<String> = params
        .get(key)
        .and_then(Json::as_array)
        .map(|l| {
            l.iter()
                .filter_map(Json::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let mut text = ui
        .ctx()
        .data(|d| d.get_temp::<String>(id))
        .filter(|t| split(t) == stored)
        .unwrap_or_else(|| stored.join(", "));
    if controls::text_input(ui, &mut text, "", f32::INFINITY).changed() {
        ui.ctx().data_mut(|d| d.insert_temp(id, text.clone()));
        set(params, key, json!(split(&text)));
        return true;
    }
    false
}

fn split(text: &str) -> Vec<String> {
    text.split([',', ';'])
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(String::from)
        .collect()
}

fn element_name(params: &Json) -> String {
    let path = text_of(params, "element");
    poncelet_core::element::library::read_package(Path::new(&path))
        .map(|d| d.name)
        .unwrap_or_else(|_| {
            Path::new(&path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
}

/// « Renommer ou décrire un élément » (`design.element.describe`).
pub(crate) fn describe_form(ui: &mut Ui, params: &mut Json) -> bool {
    let mut changed = false;
    changed |= text_field(ui, Msg::FieldElementName, params, "name");
    changed |= text_field(ui, Msg::FieldDescriptionText, params, "description");
    changed |= list_field(ui, Msg::FieldKeywords, params, "keywords");
    changed |= text_field(ui, Msg::FieldCategory, params, "category");
    controls::muted(ui, Msg::DescribeElementHint.text());
    changed
}

/// « Partager un élément » (`design.element.share`).
pub(crate) fn share_form(ui: &mut Ui, params: &mut Json) -> bool {
    let mut changed = false;
    controls::muted(ui, element_name(params));
    changed |= text_field(ui, Msg::FieldLicense, params, "license");
    controls::muted(ui, Msg::TipLicense.text());
    changed |= list_field(ui, Msg::FieldAuthors, params, "authors");
    changed |= text_field(ui, Msg::FieldAttribution, params, "attribution");
    changed |= text_field(ui, Msg::FieldNamespace, params, "namespace");
    controls::muted(ui, Msg::TipNamespace.text());
    changed |= text_field(ui, Msg::FieldShareOutput, params, "output");
    controls::muted(ui, Msg::TipShareOutput.text());
    changed |= text_field(ui, Msg::FieldSigningKey, params, "key");
    controls::muted(ui, Msg::TipSigningKey.text());
    changed |= checkbox(ui, Msg::FieldUpdateLibrary, params, "update_library", false);
    controls::muted(ui, Msg::ShareHint.text());
    changed
}

/// « Installer un élément partagé » (`design.element.install`).
pub(crate) fn install_form(ui: &mut Ui, params: &mut Json, cx: &FormCx<'_>) -> bool {
    let mut changed = false;
    changed |= text_field(ui, Msg::FieldArchive, params, "archive");
    let user = user_dir().map(|d| d.display().to_string());
    let project = cx.project.map(|d| d.display().to_string());
    let mut libs: Vec<(&str, &str)> = Vec::new();
    if let Some(u) = &user {
        libs.push((u.as_str(), Msg::LibraryUser.text()));
    }
    if let Some(p) = &project {
        libs.push((p.as_str(), Msg::LibraryProject.text()));
    }
    changed |= combo(
        ui,
        "element-install-library",
        Msg::FieldLibrary,
        params,
        "dir",
        &libs,
        "",
    );
    changed |= list_field(ui, Msg::FieldTrustKeys, params, "trust");
    changed |= checkbox(ui, Msg::FieldAllowUnsigned, params, "allow_unsigned", false);
    changed |= checkbox(ui, Msg::FieldOverwrite, params, "overwrite", false);
    controls::muted(ui, Msg::InstallHint.text());
    changed
}

/// « Supprimer un élément de la bibliothèque » (`design.element.delete`): the element
/// named, what stays.
pub(crate) fn delete_form(ui: &mut Ui, params: &Json) -> bool {
    controls::muted(ui, element_name(params));
    controls::muted(ui, Msg::ElementLibraryMissing.text());
    false
}

/// Field missing before the dialogs of this lot can run (said without red, lot J2).
pub(crate) fn missing(op: &str, params: &Json) -> Option<Msg> {
    match op {
        "design.element.share" if text_of(params, "license").trim().is_empty() => {
            Some(Msg::MissingLicense)
        }
        "design.element.install" if text_of(params, "archive").trim().is_empty() => {
            Some(Msg::MissingArchive)
        }
        "design.element.describe" if text_of(params, "name").trim().is_empty() => {
            Some(Msg::MissingElementName)
        }
        _ => None,
    }
}

/// Toasts of the library operations of this lot (the list is read again).
pub(crate) fn toasts(
    op: &str,
    result: &Json,
    project: Option<&Path>,
) -> Option<Vec<gustave_shell::ResultToast>> {
    let ok = gustave_widgets::toast::ToastKind::Success;
    let s = |k: &str| result.get(k).and_then(Json::as_str).unwrap_or("");
    let lib = |path: &str| {
        if project.is_some_and(|p| Path::new(path).starts_with(p)) {
            Msg::LibraryProject.text()
        } else {
            Msg::LibraryUser.text()
        }
    };
    let text = match op {
        "design.element.describe" => Msg::ElementDescribedToast.fmt(&[&s("name"), &s("version")]),
        "design.element.copy" => Msg::ElementCopiedToast.fmt(&[&lib(s("path"))]),
        "design.element.delete" => Msg::ElementDeletedToast.fmt(&[&s("name")]),
        "design.element.share" => Msg::ElementSharedToast.fmt(&[&s("id"), &s("path")]),
        "design.element.install" => Msg::ElementInstalledToast.fmt(&[&s("name"), &lib(s("path"))]),
        _ => return None,
    };
    invalidate();
    Some(vec![(ok, text, None)])
}
