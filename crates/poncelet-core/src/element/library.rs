//! Element libraries: folders of element packages (`<slug>.cuvpkg/`).
//!
//! Conception (français, doc 21 §4) : une bibliothèque est un simple dossier — celui de
//! l'utilisateur (« Mes éléments ») ou le dossier `elements/` du projet, que l'interface
//! choisit et passe aux opérations. Chaque élément y est un **paquet au format
//! `.cuvpkg`** de Cuvier (doc 06 §3), sous forme de dossier :
//!
//! ```text
//! clip-12.cuvpkg/
//! ├── cuvpkg.toml               manifeste (id local/elements/<slug>, kind = "part",
//! │                             nom, description, mots-clés, licence privée, hashes)
//! ├── geometry/model.gustave    document Gustave : une fonction `design.element`
//! │                             qui porte la définition complète (`frozen`)
//! ├── geometry/model.step       la partie à ajouter en STEP AP214 (échange, exigé
//! │                             par Cuvier pour une pièce)
//! └── thumbnails/iso.png        vignette isométrique
//! ```
//!
//! Le manifeste suit le modèle de `cuvpkg::Manifest` (sections `package`, `license`,
//! `provenance`, `quality`, `files` avec des hashes `b3:`) : un paquet peut être publié
//! plus tard sur un serveur Cuvier sans conversion. Licence par défaut
//! `LicenseRef-proprietary`, `redistributable = false` : un élément reste privé tant que
//! l'utilisateur ne choisit pas une licence (doc 06 §1.4). Aucune date n'est écrite : le
//! même élément donne les mêmes octets.

use super::{ElementDef, thumbnail};
use gustave_document::{Document, Fault, Object, Value};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Extension of package folders.
pub const PACKAGE_EXTENSION: &str = "cuvpkg";
/// Manifest of a package.
pub const MANIFEST_FILE: &str = "cuvpkg.toml";
/// Native model of a package (one `design.element` feature).
pub const MODEL_FILE: &str = "geometry/model.gustave";
/// Exchange model of the part to add (STEP AP214, required by `.cuvpkg` parts).
pub const STEP_FILE: &str = "geometry/model.step";
/// Thumbnail of a package.
pub const THUMBNAIL_FILE: &str = "thumbnails/iso.png";
/// Server part of the ids of local elements.
pub const LOCAL_NAMESPACE: &str = "local/elements";

/// An element found in a library folder.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct ElementEntry {
    /// Package folder.
    pub path: String,
    /// Package id.
    pub id: String,
    /// Package version.
    pub version: String,
    /// Name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Keywords.
    pub keywords: Vec<String>,
    /// Names of the anchors.
    pub anchors: Vec<String>,
    /// The element has a part to remove.
    pub removal: bool,
    /// `frozen` or `template` (lot L3).
    pub nature: String,
    /// Category (free text, empty: none), lot L3.
    pub category: String,
    /// Parameters of a template, asked at insertion (lot L3).
    pub parameters: Vec<super::template::TemplateParam>,
    /// Thumbnail file, if present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    package: PackageSection,
    license: LicenseSection,
    provenance: Provenance,
    /// Parameters of a template that have bounds (Cuvier `[parameters]`: a parameter
    /// without `range` nor `values` is refused by `cuvier check`), lot L3.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    parameters: BTreeMap<String, ManifestParam>,
    #[serde(default)]
    quality: Quality,
    #[serde(default)]
    files: BTreeMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ManifestParam {
    #[serde(rename = "type")]
    ty: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    default: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    range: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct PackageSection {
    id: String,
    version: String,
    kind: String,
    #[serde(default)]
    name: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    description: BTreeMap<String, String>,
    #[serde(default)]
    classification: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct LicenseSection {
    #[serde(default)]
    spdx: String,
    #[serde(default)]
    redistributable: bool,
    #[serde(default)]
    attribution: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Provenance {
    source: String,
    #[serde(default)]
    authors: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Quality {
    #[serde(default)]
    score: u32,
    #[serde(default = "unrated")]
    tier: String,
    #[serde(default)]
    checks: Vec<String>,
}

fn unrated() -> String {
    "unrated".into()
}

/// Language of the names written in the manifest (the interface writes French).
const LANG: &str = "fr";

/// Folder-safe, id-safe form of a name: lowercase ASCII letters and digits separated
/// by `-` (accents dropped), at most 48 characters; `element` when nothing is left.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(fold_char) {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 48 {
            break;
        }
    }
    let s = out.trim_matches('-').to_string();
    if s.is_empty() { "element".into() } else { s }
}

/// Letter without its accent (Latin letters used in French and its neighbours).
fn fold_char(c: char) -> Vec<char> {
    let base = match c {
        'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => 'a',
        'À' | 'Â' | 'Ä' | 'Á' | 'Ã' | 'Å' => 'A',
        'ç' => 'c',
        'Ç' => 'C',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'É' | 'È' | 'Ê' | 'Ë' => 'E',
        'î' | 'ï' | 'í' | 'ì' => 'i',
        'Î' | 'Ï' | 'Í' | 'Ì' => 'I',
        'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
        'Ô' | 'Ö' | 'Ó' | 'Ò' | 'Õ' => 'O',
        'ù' | 'û' | 'ü' | 'ú' => 'u',
        'Ù' | 'Û' | 'Ü' | 'Ú' => 'U',
        'ÿ' => 'y',
        'ñ' => 'n',
        'œ' => return vec!['o', 'e'],
        'Œ' => return vec!['O', 'E'],
        'æ' => return vec!['a', 'e'],
        'Æ' => return vec!['A', 'E'],
        other => other,
    };
    vec![base]
}

/// Search form of a text: lowercase, accents dropped.
fn folded(text: &str) -> String {
    text.chars()
        .flat_map(fold_char)
        .flat_map(char::to_lowercase)
        .collect()
}

/// `true` when every word of `query` appears in the name, the description, a keyword
/// or the category of the element (case and accents ignored). An empty query matches everything.
pub fn matches(entry: &ElementEntry, query: &str) -> bool {
    let hay = folded(&format!(
        "{} {} {} {}",
        entry.name,
        entry.description,
        entry.keywords.join(" "),
        entry.category
    ));
    folded(query).split_whitespace().all(|w| hay.contains(w))
}

/// Package folder of the element `name` in `dir`.
pub fn package_dir(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{}.{PACKAGE_EXTENSION}", slug(name)))
}

fn unreadable(path: &Path, reason: &str, detail: impl Into<String>) -> Fault {
    let detail = detail.into();
    Fault::new(
        crate::codes::ELEMENT_UNREADABLE,
        format!("element `{}` is unreadable: {detail}", path.display()),
    )
    .with("path", path.display().to_string())
    .with("reason", reason)
    .with("detail", detail)
}

fn io_fault(path: &Path, e: &std::io::Error) -> Fault {
    let reason = if e.kind() == std::io::ErrorKind::NotFound {
        "missing"
    } else {
        "invalid"
    };
    unreadable(path, reason, e.to_string())
}

/// Bytes of the files of a package (relative path → content), in a fixed order.
pub fn package_files(def: &ElementDef) -> Result<Vec<(String, Vec<u8>)>, Fault> {
    package_files_with(def, &Sharing::private())
}

/// Licence and authors written in a manifest (lot L3): private by default, chosen when
/// the element is shared, kept when the package is renamed or described again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sharing {
    /// SPDX expression.
    pub spdx: String,
    /// May be redistributed.
    pub redistributable: bool,
    /// Attribution text.
    pub attribution: String,
    /// Authors.
    pub authors: Vec<String>,
}

impl Sharing {
    /// The private licence of a new element (`LicenseRef-proprietary`, not
    /// redistributable).
    pub fn private() -> Self {
        Self {
            spdx: "LicenseRef-proprietary".into(),
            redistributable: false,
            attribution: String::new(),
            authors: Vec::new(),
        }
    }
}

/// Licence and authors of the package `path` (private when unreadable).
pub fn read_sharing(path: &Path) -> Sharing {
    std::fs::read_to_string(path.join(MANIFEST_FILE))
        .ok()
        .and_then(|t| toml::from_str::<Manifest>(&t).ok())
        .map_or_else(Sharing::private, |m| Sharing {
            spdx: m.license.spdx,
            redistributable: m.license.redistributable,
            attribution: m.license.attribution,
            authors: m.provenance.authors,
        })
}

/// [`package_files`] with a chosen licence.
pub fn package_files_with(
    def: &ElementDef,
    sharing: &Sharing,
) -> Result<Vec<(String, Vec<u8>)>, Fault> {
    let model = model_bytes(def)?;
    let add = crate::mesh_from_json(&def.add, "E").map_err(Fault::generic)?;
    let mut parts: Vec<(&kernel_api::Mesh, [u8; 3])> = vec![(&add, [150, 170, 200])];
    let remove = match &def.remove {
        Some(r) => Some(crate::mesh_from_json(r, "E").map_err(Fault::generic)?),
        None => None,
    };
    if let Some(r) = &remove {
        parts.push((r, [230, 140, 70]));
    }
    let png = thumbnail::png(
        &thumbnail::render(&parts, thumbnail::SIZE),
        thumbnail::SIZE,
        thumbnail::SIZE,
    );
    let step = step_bytes(def, &add)?;
    let mut files = BTreeMap::new();
    files.insert(MODEL_FILE.to_string(), gustave_storage::blob_hash(&model));
    files.insert(STEP_FILE.to_string(), gustave_storage::blob_hash(&step));
    files.insert(THUMBNAIL_FILE.to_string(), gustave_storage::blob_hash(&png));
    let mut name = BTreeMap::new();
    name.insert(LANG.to_string(), def.name.clone());
    let mut description = BTreeMap::new();
    if !def.description.trim().is_empty() {
        description.insert(LANG.to_string(), def.description.clone());
    }
    let manifest = Manifest {
        package: PackageSection {
            id: def.id.clone(),
            version: def.version.clone(),
            kind: "part".into(),
            name,
            description,
            classification: classification(&def.category),
            tags: def.keywords.clone(),
        },
        license: LicenseSection {
            spdx: sharing.spdx.clone(),
            redistributable: sharing.redistributable,
            attribution: sharing.attribution.clone(),
        },
        provenance: Provenance {
            source: "contributed".into(),
            authors: sharing.authors.clone(),
        },
        parameters: manifest_params(def),
        quality: Quality {
            score: 0,
            tier: unrated(),
            checks: Vec::new(),
        },
        files,
    };
    let toml = toml::to_string(&manifest).map_err(|e| Fault::generic(e.to_string()))?;
    Ok(vec![
        (MANIFEST_FILE.to_string(), toml.into_bytes()),
        (MODEL_FILE.to_string(), model),
        (STEP_FILE.to_string(), step),
        (THUMBNAIL_FILE.to_string(), png),
    ])
}

/// Cuvier classification of a category: `elements/<slug>` (none without category).
fn classification(category: &str) -> Vec<String> {
    if category.trim().is_empty() {
        Vec::new()
    } else {
        vec![format!("elements/{}", slug(category))]
    }
}

/// Bounded parameters of a template, in the Cuvier `[parameters]` form.
fn manifest_params(def: &ElementDef) -> BTreeMap<String, ManifestParam> {
    let Some(t) = &def.template else {
        return BTreeMap::new();
    };
    t.parameters
        .iter()
        .filter_map(|p| {
            let (min, max) = (p.min.clone()?, p.max.clone()?);
            let ty = match p.unit.as_str() {
                "mm" => "length",
                "deg" => "angle",
                "" => "number",
                _ => return None,
            };
            Some((
                p.name.clone(),
                ManifestParam {
                    ty: ty.into(),
                    default: Some(p.default.clone()),
                    range: vec![min, max],
                    description: p.description.clone(),
                },
            ))
        })
        .collect()
}

/// STEP text of the part to add (fixed time stamp: same element, same bytes).
fn step_bytes(def: &ElementDef, add: &kernel_api::Mesh) -> Result<Vec<u8>, Fault> {
    let solids = [kernel_step::ExportSolid {
        name: &def.name,
        mesh: add,
        colour: None,
    }];
    let opts = kernel_step::ExportOptions {
        file_name: "model.step".into(),
        product_name: def.name.clone(),
        originating_system: "Gustave Poncelet".into(),
        time_stamp: Some("2026-01-01T00:00:00".into()),
        ..kernel_step::ExportOptions::default()
    };
    let (text, _) =
        kernel_step::write_step(&solids, &opts).map_err(|e| Fault::generic(e.to_string()))?;
    Ok(text.into_bytes())
}

/// The native model of a package: a document holding one `design.element` feature
/// with the definition, posed on XY (opening it in Poncelet shows the element).
fn model_document(def: &ElementDef) -> Result<Document, Fault> {
    let blank = Document::new(def.name.clone());
    let name = crate::import::object_name(&blank, &def.name, &[]);
    let json = serde_json::to_value(def).map_err(|e| Fault::generic(e.to_string()))?;
    let mut o = Object::new(super::ELEMENT_KIND, name)
        .with(super::FROZEN_KEY, Value::Json(json))
        .with("operation", Value::Text("new".into()));
    // Identifiants tirés de la définition (lot L3) : le même élément donne les mêmes
    // octets, ce qu'exige une archive partagée reproductible.
    o.id = stable_uuid(def, "object")
        .parse::<gustave_document::ObjectId>()
        .map_err(|e| Fault::generic(e.to_string()))?;
    let mut meta = blank.meta.clone();
    meta.id = serde_json::from_value(serde_json::Value::String(stable_uuid(def, "document")))
        .map_err(|e| Fault::generic(e.to_string()))?;
    Document::from_parts(meta, vec![o]).map_err(|e| Fault::generic(e.to_string()))
}

/// A UUID text derived from the definition (its hash, id and version) and `salt`.
fn stable_uuid(def: &ElementDef, salt: &str) -> String {
    let h = gustave_storage::blob_hash(
        format!(
            "{}|{}|{}|{}|{salt}",
            def.hash, def.id, def.version, def.name
        )
        .as_bytes(),
    );
    let hex: String = h
        .trim_start_matches("b3:")
        .chars()
        .chain(std::iter::repeat('0'))
        .take(32)
        .collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

fn model_bytes(def: &ElementDef) -> Result<Vec<u8>, Fault> {
    // Le stockage écrit un fichier SQLite : on passe par un fichier temporaire.
    let doc = model_document(def)?;
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!(
        "poncelet-element-{}-{seq}-{}.gustave",
        std::process::id(),
        slug(&def.name)
    ));
    let _ = std::fs::remove_file(&tmp);
    gustave_storage::save(&doc, &tmp).map_err(|e| Fault::generic(e.to_string()))?;
    let bytes = std::fs::read(&tmp).map_err(|e| Fault::generic(e.to_string()));
    let _ = std::fs::remove_file(&tmp);
    bytes
}

/// Writes the package of `def` in the library folder `dir` (created if needed) and
/// returns its folder. Refuses an existing package unless `overwrite`
/// ([`crate::codes::ELEMENT_EXISTS`]).
pub fn write_package(dir: &Path, def: &ElementDef, overwrite: bool) -> Result<PathBuf, Fault> {
    write_package_with(dir, def, overwrite, &Sharing::private())
}

/// [`write_package`] with a chosen licence (lot L3).
pub fn write_package_with(
    dir: &Path,
    def: &ElementDef,
    overwrite: bool,
    sharing: &Sharing,
) -> Result<PathBuf, Fault> {
    let path = package_dir(dir, &def.name);
    if path.exists() && !overwrite {
        return Err(exists_fault(&def.name, &path));
    }
    let files = package_files_with(def, sharing)?;
    let write = |rel: &str, bytes: &[u8]| -> Result<(), Fault> {
        let p = path.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|e| Fault::generic(e.to_string()))?;
        }
        std::fs::write(&p, bytes).map_err(|e| Fault::generic(e.to_string()))
    };
    for (rel, bytes) in &files {
        write(rel, bytes)?;
    }
    Ok(path)
}

/// Fault of an element name already used in a library.
pub fn exists_fault(name: &str, path: &Path) -> Fault {
    Fault::new(
        crate::codes::ELEMENT_EXISTS,
        format!(
            "an element named `{name}` already exists in this library ({}); choose another \
             name or replace it",
            path.display()
        ),
    )
    .with("name", name)
    .with("path", path.display().to_string())
}

/// Reads the definition of the element package `path` (its native model).
pub fn read_package(path: &Path) -> Result<ElementDef, Fault> {
    let model = path.join(MODEL_FILE);
    if !path.join(MANIFEST_FILE).is_file() {
        let e = std::fs::metadata(path.join(MANIFEST_FILE))
            .err()
            .unwrap_or_else(|| std::io::Error::other("not a file"));
        return Err(io_fault(path, &e));
    }
    if let Err(e) = std::fs::metadata(&model) {
        return Err(io_fault(path, &e));
    }
    let doc =
        gustave_storage::load(&model).map_err(|e| unreadable(path, "invalid", e.to_string()))?;
    let o = doc
        .objects()
        .find(|o| o.kind == super::ELEMENT_KIND)
        .ok_or_else(|| unreadable(path, "invalid", "the model holds no element"))?;
    let def = super::element_def(o).map_err(|e| unreadable(path, "format", e.message))?;
    if def.geometry_hash() != def.hash {
        return Err(unreadable(
            path,
            "invalid",
            "the geometry does not match its hash (damaged file)",
        ));
    }
    Ok(def)
}

/// Reads the manifest of a package (name, description, keywords) and its model
/// (anchors, part to remove).
pub fn read_entry(path: &Path) -> Result<ElementEntry, Fault> {
    let text = std::fs::read_to_string(path.join(MANIFEST_FILE)).map_err(|e| io_fault(path, &e))?;
    let m: Manifest =
        toml::from_str(&text).map_err(|e| unreadable(path, "invalid", e.to_string()))?;
    let def = read_package(path)?;
    let pick = |map: &BTreeMap<String, String>| {
        map.get(LANG)
            .or_else(|| map.get("en"))
            .or_else(|| map.values().next())
            .cloned()
            .unwrap_or_default()
    };
    let name = pick(&m.package.name);
    let thumb = path.join(THUMBNAIL_FILE);
    Ok(ElementEntry {
        path: path.display().to_string(),
        id: m.package.id,
        version: m.package.version,
        name: if name.is_empty() {
            def.name.clone()
        } else {
            name
        },
        description: pick(&m.package.description),
        keywords: m.package.tags,
        anchors: def.anchor_names(),
        removal: def.remove.is_some(),
        nature: def.nature.clone(),
        category: def.category.clone(),
        parameters: def
            .template
            .as_ref()
            .map(|t| t.parameters.clone())
            .unwrap_or_default(),
        thumbnail: thumb.is_file().then(|| thumb.display().to_string()),
    })
}

/// Elements of the library folders `dirs` matching `query` (see [`matches`]), sorted
/// by name then path; unreadable packages are returned apart (path, fault).
pub fn list(dirs: &[PathBuf], query: &str) -> (Vec<ElementEntry>, Vec<(String, Fault)>) {
    let mut found = Vec::new();
    let mut problems = Vec::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = rd
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.is_dir()
                    && p.extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case(PACKAGE_EXTENSION))
            })
            .collect();
        paths.sort();
        for p in paths {
            match read_entry(&p) {
                Ok(e) if matches(&e, query) => found.push(e),
                Ok(_) => {}
                Err(f) => problems.push((p.display().to_string(), f)),
            }
        }
    }
    found.sort_by(|a, b| {
        folded(&a.name)
            .cmp(&folded(&b.name))
            .then_with(|| a.path.cmp(&b.path))
    });
    (found, problems)
}

// --- Lot L3 : gestion de la bibliothèque (renommer, décrire, classer, copier, supprimer).

/// Next patch version (`1.1.0` → `1.1.1`): what a change of description gives.
pub fn bump_patch(version: &str) -> String {
    let mut parts = version.split('.').map(|x| x.parse::<u64>().ok());
    match (
        parts.next().flatten(),
        parts.next().flatten(),
        parts.next().flatten(),
    ) {
        (Some(a), Some(b), Some(c)) => format!("{a}.{b}.{}", c + 1),
        _ => "1.0.1".into(),
    }
}

/// `true` when `path` is a package folder (it holds a manifest).
pub fn is_package(path: &Path) -> bool {
    path.join(MANIFEST_FILE).is_file()
}

/// Package folders of the library folders `dirs`, sorted per folder.
fn package_dirs(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = rd
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.is_dir()
                    && p.extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case(PACKAGE_EXTENSION))
            })
            .collect();
        paths.sort();
        out.extend(paths);
    }
    out
}

/// The package of id `id` in the library folders `dirs` (first found), e.g. an element
/// renamed or moved since it was inserted.
pub fn find_by_id(dirs: &[PathBuf], id: &str) -> Option<PathBuf> {
    package_dirs(dirs)
        .into_iter()
        .find(|p| read_package(p).is_ok_and(|d| d.id == id))
}

/// Distinct categories of some elements, sorted (case and accents ignored).
pub fn categories(entries: &[ElementEntry]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in entries {
        let c = e.category.trim();
        if !c.is_empty() && !out.iter().any(|x| folded(x) == folded(c)) {
            out.push(c.to_string());
        }
    }
    out.sort_by_key(|c| folded(c));
    out
}

/// `true` when the element is in the category `category` (case and accents ignored;
/// empty: every element).
pub fn in_category(entry: &ElementEntry, category: &str) -> bool {
    let c = category.trim();
    c.is_empty() || folded(&entry.category) == folded(c)
}

/// Removes the package folder `path` (it must hold a manifest).
pub fn remove_package(path: &Path) -> Result<(), Fault> {
    if !is_package(path) {
        let e = std::io::Error::new(std::io::ErrorKind::NotFound, "no package here");
        return Err(io_fault(path, &e));
    }
    std::fs::remove_dir_all(path).map_err(|e| Fault::generic(e.to_string()))
}
/// Copies the package folder `src` into `dst` file by file (bytes kept: licence,
/// signature and hashes stay as they are). `dst` is emptied first.
pub fn copy_package(src: &Path, dst: &Path) -> Result<(), Fault> {
    fn walk(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        let mut entries: Vec<_> = std::fs::read_dir(from)?.filter_map(Result::ok).collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for e in entries {
            let ty = e.file_type()?;
            let target = to.join(e.file_name());
            if ty.is_dir() {
                walk(&e.path(), &target)?;
            } else if ty.is_file() {
                std::fs::copy(e.path(), &target)?;
            }
            // Les liens symboliques ne sont pas suivis (un paquet n'en contient pas).
        }
        Ok(())
    }
    if !is_package(src) {
        let e = std::io::Error::new(std::io::ErrorKind::NotFound, "no package here");
        return Err(io_fault(src, &e));
    }
    if dst.exists() {
        std::fs::remove_dir_all(dst).map_err(|e| Fault::generic(e.to_string()))?;
    }
    walk(src, dst).map_err(|e| Fault::generic(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_ascii_ids() {
        assert_eq!(slug("Clip de façade Ø12"), "clip-de-facade-12");
        assert_eq!(slug("  --  "), "element");
        assert_eq!(slug("Œillet"), "oeillet");
    }

    #[test]
    fn search_ignores_case_and_accents() {
        let e = ElementEntry {
            path: String::new(),
            id: String::new(),
            version: "1.0.0".into(),
            name: "Clip élastique".into(),
            description: "Pour façade".into(),
            keywords: vec!["attache".into()],
            anchors: vec![],
            removal: false,
            nature: "frozen".into(),
            category: String::new(),
            parameters: vec![],
            thumbnail: None,
        };
        assert!(matches(&e, "ELASTIQUE facade"));
        assert!(matches(&e, "attache"));
        assert!(matches(&e, ""));
        assert!(!matches(&e, "vis"));
    }
}
