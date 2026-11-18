//! Lot L1 du doc 19 : éléments enregistrés (ADR-0032, doc 21) — dialogues « Insérer un
//! élément » (`design.element`) et « Enregistrer comme élément » (`design.element.save`),
//! bibliothèques, vignettes, section des propriétés.
//!
//! Conception (français) :
//! - deux bibliothèques : « Mes éléments » (dossier personnel, à côté des préférences :
//!   `…/poncelet/elements`, ou `PONCELET_ELEMENTS_DIR`) et « Ce projet » (dossier
//!   `elements/` à côté de la pièce, seulement si elle est enregistrée) ;
//! - la liste du dialogue d'insertion se lit au plus toutes les deux secondes (et tout
//!   de suite après un enregistrement) ; chaque élément montre sa vignette, calculée une
//!   fois depuis sa géométrie par le rendu du cœur (le PNG du paquet sert aux autres
//!   outils) ;
//! - poser l'élément : un clic sur une face plane le pose à l'endroit cliqué (position
//!   X, Y dans le repère de la face) ; sans face, sur le plan choisi ; la rotation se
//!   tape ou se fait par quarts de tour ; « Retourner » le fait entrer dans la face ;
//! - en modification, l'élément n'est plus choisi dans la liste : son nom et sa version
//!   sont rappelés (il est figé dans la pièce) ; « Mettre à jour depuis la bibliothèque »
//!   est un bouton du panneau des propriétés.

use super::{
    FormCx, body_names, checkbox, combo, combo_with, element_picker, expr, expr_hinted,
    field_label, plane_options, ref_combo, remove, set, text_of,
};
use crate::workbench::PickedKind;
use egui::Ui;
use gustave_document::{Document, Object};
use gustave_shell::ShellRequest;
use gustave_widgets::Msg;
use gustave_widgets::controls::{self, Button};
use gustave_widgets::form_layout::group_title;
use poncelet_core::element::library::{self, ElementEntry};
use poncelet_core::element::{ANCHOR_BASE, ANCHOR_ORIGIN, ELEMENT_KIND, ElementDef, thumbnail};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Side of the thumbnails shown in the list (points).
const THUMB: f32 = 44.0;

thread_local! {
    /// User library forced by the tests (`None`: the default folder).
    static USER_DIR: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Forces the user library folder of this thread (tests).
#[cfg(test)]
pub(crate) fn set_user_dir(dir: Option<PathBuf>) {
    USER_DIR.with(|d| *d.borrow_mut() = dir);
    invalidate();
}

/// The user's element library: `PONCELET_ELEMENTS_DIR`, else `elements/` in the
/// preferences folder of Poncelet.
pub(crate) fn user_dir() -> Option<PathBuf> {
    if let Some(d) = USER_DIR.with(|d| d.borrow().clone()) {
        return Some(d);
    }
    if let Some(d) = std::env::var_os("PONCELET_ELEMENTS_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    gustave_shell::prefs::Preferences::default_path()
        .and_then(|p| p.parent().map(|d| d.join("poncelet").join("elements")))
}

/// Element library of the project: `elements/` next to the saved part.
pub(crate) fn project_dir(doc_path: Option<&Path>) -> Option<PathBuf> {
    doc_path
        .and_then(Path::parent)
        .filter(|d| !d.as_os_str().is_empty())
        .map(|d| d.join("elements"))
}

/// An element of a library, with its thumbnail.
#[derive(Clone)]
pub(crate) struct Listed {
    pub(crate) entry: ElementEntry,
    pub(crate) project: bool,
    rgba: std::sync::Arc<Vec<u8>>,
}

struct Cache {
    at: Instant,
    dirs: Vec<PathBuf>,
    items: Vec<Listed>,
}

thread_local! {
    static CACHE: RefCell<Option<Cache>> = const { RefCell::new(None) };
    static THUMBS: RefCell<HashMap<String, std::sync::Arc<Vec<u8>>>> = RefCell::new(HashMap::new());
}

/// Forgets the listed libraries (after a save): the next list reads the folders again.
pub(crate) fn invalidate() {
    CACHE.with(|c| *c.borrow_mut() = None);
    THUMBS.with(|t| t.borrow_mut().clear());
    VERSIONS.with(|v| v.borrow_mut().clear());
}

fn thumbnail_of(entry: &ElementEntry) -> std::sync::Arc<Vec<u8>> {
    let key = format!("{}@{}", entry.path, entry.version);
    if let Some(t) = THUMBS.with(|t| t.borrow().get(&key).cloned()) {
        return t;
    }
    let rgba = library::read_package(Path::new(&entry.path))
        .ok()
        .and_then(|def| rgba_of(&def))
        .unwrap_or_default();
    let rgba = std::sync::Arc::new(rgba);
    THUMBS.with(|t| t.borrow_mut().insert(key, rgba.clone()));
    rgba
}

fn rgba_of(def: &ElementDef) -> Option<Vec<u8>> {
    let add = poncelet_core::mesh_from_json(&def.add, "E").ok()?;
    let remove = def
        .remove
        .as_ref()
        .and_then(|r| poncelet_core::mesh_from_json(r, "E").ok());
    let mut parts = vec![(&add, [150u8, 170, 200])];
    if let Some(r) = &remove {
        parts.push((r, [230, 140, 70]));
    }
    Some(thumbnail::render(&parts, thumbnail::SIZE))
}

/// Elements of the user and project libraries (cached for two seconds).
pub(crate) fn listed(project: Option<&Path>) -> Vec<Listed> {
    let mut dirs: Vec<PathBuf> = user_dir().into_iter().collect();
    let proj = project.map(Path::to_path_buf);
    if let Some(p) = &proj
        && !dirs.contains(p)
    {
        dirs.push(p.clone());
    }
    let fresh = CACHE.with(|c| {
        c.borrow()
            .as_ref()
            .filter(|c| c.dirs == dirs && c.at.elapsed() < Duration::from_secs(2))
            .map(|c| c.items.clone())
    });
    if let Some(items) = fresh {
        return items;
    }
    let (entries, _problems) = library::list(&dirs, "");
    let items: Vec<Listed> = entries
        .into_iter()
        .map(|entry| {
            let in_project = proj
                .as_deref()
                .is_some_and(|p| Path::new(&entry.path).starts_with(p));
            let rgba = thumbnail_of(&entry);
            Listed {
                entry,
                project: in_project,
                rgba,
            }
        })
        .collect();
    CACHE.with(|c| {
        *c.borrow_mut() = Some(Cache {
            at: Instant::now(),
            dirs,
            items: items.clone(),
        });
    });
    items
}

fn thumb_texture(ui: &Ui, item: &Listed) -> Option<egui::TextureHandle> {
    let n = thumbnail::SIZE as usize;
    if item.rgba.len() != n * n * 4 {
        return None;
    }
    let id = egui::Id::unique((
        "poncelet.element.thumb",
        &item.entry.path,
        &item.entry.version,
    ));
    if let Some(t) = ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([n, n], &item.rgba);
    let t = ui.ctx().load_texture(
        format!("element:{}", item.entry.path),
        image,
        egui::TextureOptions::LINEAR,
    );
    ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}

/// Shown label of an anchor name.
pub(crate) fn anchor_label(name: &str) -> String {
    match name {
        ANCHOR_BASE => Msg::AnchorBase.text().to_string(),
        ANCHOR_ORIGIN => Msg::AnchorOrigin.text().to_string(),
        other => other.to_string(),
    }
}

/// Definition frozen in the edited feature, if any.
fn edited_def(cx: &FormCx<'_>) -> Option<ElementDef> {
    let o = cx.doc.by_name(cx.editing?)?;
    (o.kind == ELEMENT_KIND)
        .then(|| poncelet_core::element::element_def(o).ok())
        .flatten()
}

fn search_id() -> egui::Id {
    egui::Id::unique("poncelet.element.search")
}

/// Library list: search field, then one row per element (thumbnail, name, what it
/// does); a click chooses it.
fn library_list(ui: &mut Ui, cx: &mut FormCx<'_>, params: &mut Json) -> (bool, Option<Listed>) {
    let mut changed = false;
    let mut query = ui
        .ctx()
        .data(|d| d.get_temp::<String>(search_id()))
        .unwrap_or_default();
    if controls::text_input(ui, &mut query, Msg::ElementSearch.text(), f32::INFINITY).changed() {
        ui.ctx()
            .data_mut(|d| d.insert_temp(search_id(), query.clone()));
    }
    let all = listed(cx.project);
    // Lot L3 : filtre de catégorie, à côté de la recherche.
    let category = super::lot_l3::category_filter(ui, &all);
    let current = text_of(params, "element");
    let chosen = all.iter().find(|l| l.entry.path == current).cloned();
    if all.is_empty() {
        controls::muted(ui, Msg::ElementLibraryEmpty.text());
        return (false, None);
    }
    let shown: Vec<&Listed> = all
        .iter()
        .filter(|l| library::matches(&l.entry, &query) && library::in_category(&l.entry, &category))
        .collect();
    if shown.is_empty() {
        controls::muted(ui, Msg::ElementNoMatch.fmt(&[&query.trim()]));
    }
    egui::ScrollArea::vertical()
        .id_salt("poncelet.element.list")
        .max_height(230.0)
        .show(ui, |ui| {
            for item in shown {
                let selected = item.entry.path == current;
                let r = ui
                    .horizontal(|ui| {
                        match thumb_texture(ui, item) {
                            Some(t) => {
                                ui.add(
                                    egui::Image::new(&t)
                                        .fit_to_exact_size(egui::vec2(THUMB, THUMB)),
                                );
                            }
                            None => {
                                ui.add_space(THUMB);
                            }
                        }
                        ui.vertical(|ui| {
                            let mut title = egui::RichText::new(&item.entry.name).strong();
                            if selected {
                                title = title.color(ui.visuals().selection.stroke.color);
                            }
                            ui.add(egui::Label::new(title).selectable(false));
                            let mut notes: Vec<String> = Vec::new();
                            if !item.entry.description.trim().is_empty() {
                                notes.push(item.entry.description.clone());
                            }
                            if item.entry.removal {
                                notes.push(Msg::ElementRemoves.text().into());
                            }
                            if item.entry.nature == poncelet_core::element::NATURE_TEMPLATE {
                                notes.push(Msg::ElementTemplateNote.text().into());
                            }
                            if item.project {
                                notes.push(Msg::ElementFromProject.text().into());
                            }
                            if !notes.is_empty() {
                                controls::muted(ui, notes.join(" · "));
                            }
                        });
                    })
                    .response;
                // La ligne entière se clique (les textes ne captent pas le clic) ; elle
                // porte le nom de l'élément pour l'accessibilité et le pilote de scénarios.
                let row = egui::Rect::from_min_max(
                    r.rect.min,
                    egui::pos2(ui.max_rect().right(), r.rect.max.y),
                );
                let r = ui.interact(
                    row,
                    egui::Id::unique(("poncelet.element.row", &item.entry.path)),
                    egui::Sense::click(),
                );
                let name = item.entry.name.clone();
                r.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, selected, &name)
                });
                if r.hovered() && !selected {
                    ui.painter().rect_filled(
                        row,
                        3.0,
                        ui.visuals()
                            .widgets
                            .hovered
                            .weak_bg_fill
                            .gamma_multiply(0.4),
                    );
                }
                if selected {
                    ui.painter().rect_stroke(
                        r.rect.expand(1.0),
                        3.0,
                        ui.visuals().selection.stroke,
                        egui::StrokeKind::Outside,
                    );
                }
                // Lot L3 : clic droit, gestion de la bibliothèque.
                let r = r.on_hover_text(Msg::TipElementRow.text());
                super::lot_l3::row_menu(&r, item, cx);
                if r.clicked() && !selected {
                    set(params, "element", json!(item.entry.path));
                    let anchor = text_of(params, "anchor");
                    if !anchor.is_empty() && !item.entry.anchors.contains(&anchor) {
                        remove(params, "anchor");
                    }
                    changed = true;
                }
            }
        });
    // « Choisir un élément dans la liste » : dit au pied du dialogue (lot J2).
    (changed, chosen)
}

/// Rotation field and its quarter-turn buttons.
fn rotation_row(ui: &mut Ui, cx: &FormCx<'_>, params: &mut Json) -> bool {
    let mut changed = expr(
        ui,
        cx.doc,
        "design.element",
        "angle",
        Msg::FieldRotation,
        params,
    );
    let current = params.get("angle").and_then(|v| {
        v.as_f64().or_else(|| {
            v.as_str().and_then(|t| {
                let t = t
                    .trim()
                    .trim_end_matches("deg")
                    .trim()
                    .trim_end_matches('°');
                t.trim().replace(',', ".").parse::<f64>().ok()
            })
        })
    });
    let empty = text_of(params, "angle").trim().is_empty() && !params["angle"].is_number();
    let value = if empty { Some(0.0) } else { current };
    ui.horizontal(|ui| {
        for (label, step) in [(Msg::RotateMinus90, -90.0), (Msg::RotatePlus90, 90.0)] {
            if Button::new(label.text())
                .ghost()
                .height(22.0)
                .enabled(value.is_some())
                .tooltip(Msg::TipRotateStep.text())
                .show(ui)
                .clicked()
                && let Some(v) = value
            {
                let mut a = (v + step) % 360.0;
                if a < 0.0 {
                    a += 360.0;
                }
                if a == 0.0 {
                    remove(params, "angle");
                } else {
                    set(params, "angle", json!(format!("{a} deg")));
                }
                changed = true;
            }
        }
    });
    changed
}

/// « Insérer un élément » (`design.element`).
pub(crate) fn insert_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let op = "design.element";
    let mut changed = false;
    group_title(ui, Msg::GroupElementChoice.text());
    let mut chosen_params = Vec::new();
    let anchors: Vec<String> = match edited_def(cx) {
        Some(def) => {
            controls::muted(ui, Msg::ElementFrozenNote.fmt(&[&def.name, &def.version]));
            def.anchor_names()
        }
        None => {
            let (c, chosen) = library_list(ui, cx, params);
            changed |= c;
            super::lot_l3::install_button(ui, cx);
            chosen_params = chosen
                .as_ref()
                .map(|l| l.entry.parameters.clone())
                .unwrap_or_default();
            chosen.map(|l| l.entry.anchors).unwrap_or_default()
        }
    };
    group_title(ui, Msg::GroupPlacement.text());
    changed |= element_picker(ui, cx, Msg::FieldPoseOn, params, "face", PickedKind::Face);
    let on_face = !text_of(params, "face").is_empty();
    if on_face && !params.get("plane").is_none_or(Json::is_null) {
        // Posé sur une face : le plan n'est plus utilisé (le cœur refuse les deux).
        remove(params, "plane");
        changed = true;
    }
    if !on_face {
        let opts = plane_options(cx);
        changed |= ref_combo(
            ui,
            cx,
            "element-plane",
            Msg::FieldPosePlane,
            params,
            "plane",
            &opts,
            "XY",
        );
    }
    controls::muted(ui, Msg::ElementPoseHint.text());
    if anchors.len() > 1 {
        let labels: Vec<(String, String)> = anchors
            .iter()
            .map(|a| (a.clone(), anchor_label(a)))
            .collect();
        let opts: Vec<(&str, &str)> = labels
            .iter()
            .map(|(a, l)| (a.as_str(), l.as_str()))
            .collect();
        let first = anchors.first().cloned().unwrap_or_default();
        changed |= combo(
            ui,
            "element-anchor",
            Msg::FieldAnchor,
            params,
            "anchor",
            &opts,
            &first,
        );
    }
    let centre = on_face.then(|| Msg::PoseCentreHint.text());
    changed |= expr_hinted(ui, doc, op, "x", Msg::FieldPoseX, params, centre);
    changed |= expr_hinted(ui, doc, op, "y", Msg::FieldPoseY, params, centre);
    changed |= expr(ui, doc, op, "plane_offset", Msg::FieldNormalOffset, params);
    changed |= rotation_row(ui, cx, params);
    changed |= checkbox(ui, Msg::FieldFlipElement, params, "flip", false);
    // Lot L3 : valeurs des paramètres d'un gabarit.
    let template_params = match edited_def(cx) {
        Some(def) => def.template.map(|t| t.parameters).unwrap_or_default(),
        None => chosen_params,
    };
    changed |= super::lot_l3::params_section(ui, doc, params, &template_params);
    changed |= super::lot_k4::operation_row(ui, "element", params, doc);
    changed
}

/// Keywords typed as « a, b, c » (`keywords` is a list).
fn keywords_field(ui: &mut Ui, params: &mut Json) -> bool {
    field_label(ui, Msg::FieldKeywords.text());
    let id = egui::Id::unique("poncelet.element.keywords");
    let stored: Vec<String> = params
        .get("keywords")
        .and_then(Json::as_array)
        .map(|l| {
            l.iter()
                .filter_map(Json::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    // Texte tapé gardé tel quel (virgule en cours de frappe), liste écrite à chaque frappe.
    let mut text = ui
        .ctx()
        .data(|d| d.get_temp::<String>(id))
        .filter(|t| split_keywords(t) == stored)
        .unwrap_or_else(|| stored.join(", "));
    if controls::text_input(ui, &mut text, "", f32::INFINITY).changed() {
        ui.ctx().data_mut(|d| d.insert_temp(id, text.clone()));
        let list = split_keywords(&text);
        if list.is_empty() {
            remove(params, "keywords");
        } else {
            set(params, "keywords", json!(list));
        }
        return true;
    }
    false
}

fn split_keywords(text: &str) -> Vec<String> {
    text.split([',', ';'])
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(String::from)
        .collect()
}

fn text_field(ui: &mut Ui, label: Msg, params: &mut Json, key: &str) -> bool {
    field_label(ui, label.text());
    let mut t = text_of(params, key);
    if controls::text_input(ui, &mut t, "", f32::INFINITY).changed() {
        if t.trim().is_empty() {
            remove(params, key);
        } else {
            set(params, key, json!(t));
        }
        return true;
    }
    false
}

/// « Enregistrer comme élément » (`design.element.save`).
pub(crate) fn save_form(ui: &mut Ui, params: &mut Json, cx: &mut FormCx<'_>) -> bool {
    let doc = cx.doc;
    let mut changed = false;
    group_title(ui, Msg::GroupSelections.text());
    let names = body_names(doc);
    let opts: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), n.as_str())).collect();
    let first = names.first().cloned().unwrap_or_default();
    changed |= combo(
        ui,
        "element-save-body",
        Msg::FieldElementBody,
        params,
        "body",
        &opts,
        &first,
    );
    let body = text_of(params, "body");
    let others: Vec<(&str, &str)> = names
        .iter()
        .filter(|n| **n != body)
        .map(|n| (n.as_str(), n.as_str()))
        .collect();
    if text_of(params, "remove_body") == body && !body.is_empty() {
        remove(params, "remove_body");
        changed = true;
    }
    changed |= combo_with(
        ui,
        "element-save-remove",
        Msg::FieldRemoveBody,
        params,
        "remove_body",
        &others,
        "",
        Msg::RemoveBodyNone,
    );
    controls::muted(ui, Msg::TipRemoveBody.text());
    group_title(ui, Msg::GroupParameters.text());
    changed |= text_field(ui, Msg::FieldElementName, params, "name");
    changed |= text_field(ui, Msg::FieldDescriptionText, params, "description");
    changed |= keywords_field(ui, params);
    // Bibliothèque : le dossier de l'utilisateur ou celui du projet (pièce enregistrée).
    let user = user_dir().map(|d| d.display().to_string());
    let project = cx.project.map(|d| d.display().to_string());
    if text_of(params, "dir").is_empty()
        && let Some(u) = &user
    {
        set(params, "dir", json!(u));
        changed = true;
    }
    let mut libs: Vec<(&str, &str)> = Vec::new();
    if let Some(u) = &user {
        libs.push((u.as_str(), Msg::LibraryUser.text()));
    }
    if let Some(p) = &project {
        libs.push((p.as_str(), Msg::LibraryProject.text()));
    }
    changed |= combo(
        ui,
        "element-save-library",
        Msg::FieldLibrary,
        params,
        "dir",
        &libs,
        "",
    );
    let tip = if project.as_deref() == Some(text_of(params, "dir").as_str()) {
        Msg::TipLibraryProject
    } else {
        Msg::TipLibraryUser
    };
    controls::muted(ui, tip.text());
    if project.is_none() {
        controls::muted(ui, Msg::LibraryProjectUnsaved.text());
    }
    // Repère d'accroche : la valeur montrée est celle écrite (R-006).
    if text_of(params, "anchor").is_empty() && !text_of(params, "anchor_face").is_empty() {
        set(params, "anchor", json!("face"));
        changed = true;
    }
    let anchor_opts = [
        ("base", Msg::AnchorBase.text()),
        ("origin", Msg::AnchorOrigin.text()),
        ("face", Msg::AnchorFace.text()),
        // Lot L3 : arête (bord d'un trou, arête droite) ou sommet du corps.
        ("edge", Msg::AnchorEdge.text()),
        ("point", Msg::AnchorVertex.text()),
    ];
    if combo(
        ui,
        "element-save-anchor",
        Msg::FieldAnchor,
        params,
        "anchor",
        &anchor_opts,
        "base",
    ) {
        match text_of(params, "anchor").as_str() {
            "face" => *cx.active = Some("anchor_face".into()),
            "edge" => *cx.active = Some("anchor_edge".into()),
            "point" => *cx.active = Some("anchor_point".into()),
            _ => {}
        }
        for (kind, key) in [
            ("face", "anchor_face"),
            ("edge", "anchor_edge"),
            ("point", "anchor_point"),
        ] {
            if text_of(params, "anchor") != kind {
                remove(params, key);
            }
        }
        changed = true;
    }
    if text_of(params, "anchor") == "face" {
        changed |= element_picker(
            ui,
            cx,
            Msg::FieldAnchorFace,
            params,
            "anchor_face",
            PickedKind::Face,
        );
        controls::muted(ui, Msg::TipAnchorFace.text());
    }
    if text_of(params, "anchor") == "edge" {
        changed |= element_picker(
            ui,
            cx,
            Msg::FieldAnchorEdge,
            params,
            "anchor_edge",
            PickedKind::Edge,
        );
        controls::muted(ui, Msg::TipAnchorEdge.text());
    }
    if text_of(params, "anchor") == "point" {
        changed |= element_picker(
            ui,
            cx,
            Msg::FieldAnchorVertex,
            params,
            "anchor_point",
            PickedKind::Vertex,
        );
        controls::muted(ui, Msg::TipAnchorVertex.text());
    }
    // Lot L3 : catégorie, nature (forme figée ou gabarit) et paramètres exposés.
    changed |= super::lot_l3::save_extras(ui, params, cx);
    changed |= checkbox(ui, Msg::FieldOverwrite, params, "overwrite", false);
    controls::muted(ui, Msg::SaveElementHint.text());
    changed
}

/// A 3D pick for the element dialogs: a face to pose on (with the clicked point), or
/// the seating face of the saved body. `None` when the pick is not for them.
pub(crate) fn apply_pick(
    op: &str,
    field: &str,
    ev: &super::PickEvent,
    params: &mut Json,
) -> Option<bool> {
    let p = &ev.picked;
    match (op, field, p.kind) {
        ("design.element", "face", PickedKind::Face) => {
            set(params, "face", json!(p.name));
            set(params, "body", json!(p.body));
            remove(params, "plane");
            match ev.face_uv {
                Some([u, v]) => {
                    set(params, "x", json!(super::round3(u)));
                    set(params, "y", json!(super::round3(v)));
                }
                None => {
                    remove(params, "x");
                    remove(params, "y");
                }
            }
            Some(true)
        }
        // Lot L3 : arête ou sommet d'accroche.
        ("design.element.save", "anchor_edge", PickedKind::Edge)
        | ("design.element.save", "anchor_point", PickedKind::Vertex) => {
            set(params, field, json!(p.name));
            let kind = if field == "anchor_edge" {
                "edge"
            } else {
                "point"
            };
            set(params, "anchor", json!(kind));
            if text_of(params, "body").is_empty() {
                set(params, "body", json!(p.body));
            }
            Some(true)
        }
        ("design.element.save", "anchor_face", PickedKind::Face) => {
            set(params, "anchor_face", json!(p.name));
            set(params, "anchor", json!("face"));
            if text_of(params, "body").is_empty() {
                set(params, "body", json!(p.body));
            }
            Some(true)
        }
        _ => None,
    }
}

/// Field missing before the element dialogs can run (said without red, lot J2).
pub(crate) fn missing(op: &str, params: &Json, doc: &Document) -> Option<Msg> {
    // En modification, l'élément est celui de la fonction (figé dans la pièce).
    let edited = doc
        .by_name(&text_of(params, "name"))
        .is_some_and(|o| o.kind == ELEMENT_KIND);
    match op {
        "design.element" if !edited && text_of(params, "element").is_empty() => {
            Some(Msg::ElementChooseFirst)
        }
        "design.element.save" if text_of(params, "name").trim().is_empty() => {
            Some(Msg::MissingElementName)
        }
        _ => super::lot_l3::missing(op, params),
    }
}

/// Properties of an inserted element: its name and version, what its part to remove
/// did, and « Mettre à jour depuis la bibliothèque ».
pub(crate) fn element_properties(
    ui: &mut Ui,
    doc: &Document,
    o: &Object,
    requests: &mut Vec<ShellRequest>,
) {
    if o.kind != ELEMENT_KIND {
        return;
    }
    let Ok(def) = poncelet_core::element::element_def(o) else {
        return;
    };
    ui.add_space(6.0);
    controls::muted(ui, Msg::ElementFrozenNote.fmt(&[&def.name, &def.version]));
    let removal = doc
        .outputs(o.id)
        .and_then(|out| out.get("removal"))
        .and_then(|v| match v {
            gustave_document::Value::Text(t) => Some(t.clone()),
            _ => None,
        });
    match removal.as_deref() {
        Some("applied") => {
            controls::muted(ui, Msg::ElementRemovalApplied.text());
        }
        Some("ignored") => {
            controls::muted(ui, Msg::ElementRemovalIgnored.text());
        }
        _ => {}
    }
    // État vis-à-vis de la bibliothèque : à jour, autre version, introuvable. Le bouton
    // n'est proposé que s'il y a quelque chose à reprendre.
    let source = match o.props.get("source") {
        Some(gustave_document::Value::Text(t)) => t.clone(),
        _ => String::new(),
    };
    match library_version(&source) {
        None => {
            controls::muted(ui, Msg::ElementLibraryMissing.text());
        }
        Some((version, hash)) if version == def.version && hash == def.hash => {
            controls::muted(ui, Msg::ElementUpToDate.text());
        }
        Some((version, _)) => {
            controls::muted(ui, Msg::ElementLibraryNewer.fmt(&[&version]));
            if Button::new(Msg::ElementUpdate.text())
                .ghost()
                .height(24.0)
                .show(ui)
                .clicked()
            {
                requests.push(ShellRequest::Execute {
                    op: "design.element.update".into(),
                    params: json!({"feature": o.name}),
                });
                invalidate();
            }
        }
    }
}

/// Version and geometry hash of a package in its library (`None`: not found).
type LibraryVersion = Option<(String, String)>;

thread_local! {
    static VERSIONS: RefCell<HashMap<String, (Instant, LibraryVersion)>> =
        RefCell::new(HashMap::new());
}

/// Version and geometry hash of the package `path` in its library (`None`: not found or
/// unreadable), read at most every two seconds.
fn library_version(path: &str) -> LibraryVersion {
    if path.is_empty() {
        return None;
    }
    let cached = VERSIONS.with(|v| {
        v.borrow()
            .get(path)
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(2))
            .map(|(_, r)| r.clone())
    });
    if let Some(r) = cached {
        return r;
    }
    let read = library::read_package(Path::new(path))
        .ok()
        .map(|d| (d.version, d.hash));
    VERSIONS.with(|v| {
        v.borrow_mut()
            .insert(path.to_string(), (Instant::now(), read.clone()))
    });
    read
}

/// Toasts of the element operations: the element saved (and where), the update.
pub(crate) fn toasts(
    op: &str,
    result: &Json,
    project: Option<&Path>,
) -> Option<Vec<gustave_shell::ResultToast>> {
    let ok = gustave_widgets::toast::ToastKind::Success;
    match op {
        "design.element.save" => {
            invalidate();
            let name = result.get("name").and_then(Json::as_str)?;
            let path = result.get("path").and_then(Json::as_str).unwrap_or("");
            let lib = if project.is_some_and(|p| Path::new(path).starts_with(p)) {
                Msg::LibraryProject.text()
            } else {
                Msg::LibraryUser.text()
            };
            Some(vec![(ok, Msg::ElementSavedToast.fmt(&[&name, &lib]), None)])
        }
        "design.element.update" => {
            let name = result.get("feature").and_then(Json::as_str)?;
            let version = result.get("version").and_then(Json::as_str).unwrap_or("");
            let text = if result.get("changed").and_then(Json::as_bool) == Some(true) {
                Msg::ElementUpdatedToast.fmt(&[&name, &version])
            } else {
                Msg::ElementUpToDateToast.fmt(&[&name])
            };
            Some(vec![(ok, text, None)])
        }
        _ => super::lot_l3::toasts(op, result, project),
    }
}
