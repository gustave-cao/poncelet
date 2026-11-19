//! Sharing elements through Cuvier: a licensed, optionally signed `.cuvpkg` archive,
//! and its installation in a library (`design.element.share`,
//! `design.element.install`).
//!
//! Conception (français, lot L3 du doc 19, ADR-0032 §5 révisé, doc 21 §5.3) :
//! - un élément reste **privé** tant que l'utilisateur ne choisit pas une licence ;
//!   partager, c'est écrire une **archive** `.cuvpkg` (zip déterministe de la crate
//!   `cuvpkg` de Cuvier) avec la licence SPDX, les auteurs, l'attribution, un espace de
//!   noms (`serveur/espace`, `local/elements` par défaut) et, si une clé est donnée, la
//!   signature ed25519 (`SIGNATURE`). L'archive se publie ensuite avec les outils de
//!   Cuvier (`cuvier repo add`, serveur) ou s'envoie telle quelle ;
//! - une licence qui interdit la redistribution (`LicenseRef-proprietary`, termes
//!   « non redistribuable ») ou dont les termes sont inconnus (`LicenseRef-…`) est
//!   **refusée** : `library.not_redistributable` (doc 05 §3 : un simple avertissement
//!   ne suffit pas) ;
//! - installer une archive vérifie sa structure (extraction sûre de `cuvpkg`), les
//!   empreintes de ses fichiers et sa signature contre les clés de confiance données ;
//!   une archive non signée n'est acceptée qu'avec `allow_unsigned`. Le paquet installé
//!   garde ses octets (licence, signature) ; c'est un élément comme un autre.

use super::library::{self, Sharing};
use crate::ops::{fail, missing_value};
use gustave_api::{OpError, Registry, Risk, TypedOp};
use gustave_document::Fault;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Deserialize, JsonSchema)]
struct ShareParams {
    /// Element package folder to share.
    element: String,
    /// SPDX licence expression (`CC-BY-4.0`, `CC0-1.0`, `MIT OR Apache-2.0`…): it must
    /// allow redistribution.
    #[serde(default)]
    license: Option<String>,
    /// Authors (names or handles).
    #[serde(default)]
    authors: Vec<String>,
    /// Attribution text to keep when redistributing.
    #[serde(default)]
    attribution: Option<String>,
    /// Server and namespace of the shared id (`library.example.org/moi`); default
    /// `local/elements`.
    #[serde(default)]
    namespace: Option<String>,
    /// Archive to write (`…/clip-12-1.0.0.cuvpkg`); default: next to the package
    /// folder, `<slug>-<version>.cuvpkg`.
    #[serde(default)]
    output: Option<String>,
    /// Signing key file (written by `cuvier keygen`); none: unsigned archive.
    #[serde(default)]
    key: Option<String>,
    /// Also write the licence in the library package (it stops being private).
    #[serde(default)]
    update_library: bool,
}

#[derive(Serialize, JsonSchema)]
struct ShareResult {
    /// Archive written (nothing during a dry run).
    path: String,
    /// Shared id.
    id: String,
    /// Version.
    version: String,
    /// Licence written.
    license: String,
    /// Key id of the signature, if signed.
    #[serde(skip_serializing_if = "Option::is_none")]
    signed_by: Option<String>,
    /// `b3:` hash of the archive content (what a server indexes).
    content_hash: String,
    /// Warnings of the Cuvier manifest check (attribution missing…).
    warnings: Vec<String>,
    /// `true` when nothing was written (dry run).
    dry_run: bool,
}

#[derive(Deserialize, JsonSchema)]
struct InstallParams {
    /// Archive (`.cuvpkg` file) or package folder received.
    archive: String,
    /// Library folder to install it into (created if needed).
    dir: String,
    /// Trusted public key files (`.pub`, written by `cuvier keygen`).
    #[serde(default)]
    trust: Vec<String>,
    /// Accept an archive without signature.
    #[serde(default)]
    allow_unsigned: bool,
    /// Replace an element of the same name.
    #[serde(default)]
    overwrite: bool,
}

#[derive(Serialize, JsonSchema)]
struct InstallResult {
    /// Package folder written.
    path: String,
    /// Package id.
    id: String,
    /// Version.
    version: String,
    /// Name.
    name: String,
    /// Licence of the package.
    license: String,
    /// Label of the trusted key that signed it, if signed.
    #[serde(skip_serializing_if = "Option::is_none")]
    signed_by: Option<String>,
    /// `true` when nothing was written (dry run).
    dry_run: bool,
}

fn rejected(path: &Path, reason: &str, detail: impl Into<String>) -> Fault {
    let detail = detail.into();
    Fault::new(
        crate::codes::ELEMENT_PACKAGE_REJECTED,
        format!("package `{}` is refused: {detail}", path.display()),
    )
    .with("path", path.display().to_string())
    .with("reason", reason)
    .with("detail", detail)
}

fn key_fault(path: &Path, detail: impl Into<String>) -> Fault {
    let detail = detail.into();
    Fault::new(
        crate::codes::ELEMENT_KEY_INVALID,
        format!("key `{}` cannot be read: {detail}", path.display()),
    )
    .with("path", path.display().to_string())
    .with("detail", detail)
}

/// The licence `expr`, checked: valid SPDX expression that allows redistribution.
fn checked_license(expr: &str, id: &str) -> Result<cuvpkg::license::LicenseExpr, Fault> {
    let parsed = cuvpkg::license::LicenseExpr::parse(expr).map_err(|e| {
        Fault::new(
            crate::codes::ELEMENT_LICENSE_INVALID,
            format!("licence `{expr}` is not a valid SPDX expression: {e}"),
        )
        .with("license", expr)
        .with("detail", e.to_string())
    })?;
    let r = parsed.redistribution();
    if r != cuvpkg::license::Redistribution::Allowed {
        let why = if r == cuvpkg::license::Redistribution::Forbidden {
            "forbidden"
        } else {
            "unknown"
        };
        return Err(Fault::new(
            crate::codes::LIBRARY_NOT_REDISTRIBUTABLE,
            format!(
                "licence `{expr}` does not allow sharing the element ({why} \
                 redistribution); choose an open licence such as CC-BY-4.0 or CC0-1.0"
            ),
        )
        .with("license", expr)
        .with("redistribution", why)
        .with("packages", vec![id.to_string()]));
    }
    Ok(parsed)
}

/// The shared package: files of `def` with the licence, as a `cuvpkg::Package`.
fn package_of(def: &super::ElementDef, sharing: &Sharing) -> Result<cuvpkg::Package, Fault> {
    let files = library::package_files_with(def, sharing)?;
    let mut manifest = String::new();
    let mut rest: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (path, bytes) in files {
        if path == library::MANIFEST_FILE {
            manifest = String::from_utf8(bytes).map_err(|e| Fault::generic(e.to_string()))?;
        } else {
            rest.insert(path, bytes);
        }
    }
    cuvpkg::Package::from_parts(manifest, rest, None).map_err(|e| Fault::generic(e.to_string()))
}

fn share(s: &mut gustave_api::Session, p: ShareParams) -> Result<ShareResult, OpError> {
    let src = PathBuf::from(p.element.trim());
    let mut def = library::read_package(&src).map_err(OpError::Failed)?;
    let license = p
        .license
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .ok_or_else(|| missing_value("license", "missing `license` (SPDX expression)"))?
        .to_string();
    let namespace = p
        .namespace
        .as_deref()
        .map(|n| n.trim().trim_matches('/'))
        .filter(|n| !n.is_empty())
        .unwrap_or(library::LOCAL_NAMESPACE);
    let id = format!("{namespace}/{}", library::slug(&def.name));
    cuvpkg::PackageId::parse(&id).map_err(|e| {
        fail(format!(
            "`{namespace}` is not a valid namespace (`server/space`, lowercase): {e}"
        ))
    })?;
    checked_license(&license, &id).map_err(OpError::Failed)?;
    def.id = id.clone();
    let sharing = Sharing {
        spdx: license.clone(),
        redistributable: true,
        attribution: p
            .attribution
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_string(),
        authors: p
            .authors
            .iter()
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty())
            .collect(),
    };
    let mut pkg = package_of(&def, &sharing).map_err(OpError::Failed)?;
    let mut warnings = Vec::new();
    for problem in pkg.manifest().validate() {
        if problem.severity == cuvpkg::manifest::Severity::Error {
            return Err(fail(format!(
                "the manifest is refused by Cuvier: {}: {}",
                problem.field, problem.message
            )));
        }
        warnings.push(format!("{}: {}", problem.field, problem.message));
    }
    let signed_by = match p.key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
        None => None,
        Some(k) => {
            let path = Path::new(k);
            let text = std::fs::read_to_string(path)
                .map_err(|e| OpError::Failed(key_fault(path, e.to_string())))?;
            let key = cuvpkg::SigningKey::from_text(&text)
                .map_err(|e| OpError::Failed(key_fault(path, e.to_string())))?;
            let sig = pkg.sign(&key).map_err(|e| fail(e.to_string()))?;
            Some(sig.key_id)
        }
    };
    let content_hash = pkg
        .content_hash()
        .map_err(|e| fail(e.to_string()))?
        .to_string();
    let out = match p.output.as_deref().map(str::trim).filter(|o| !o.is_empty()) {
        Some(o) => PathBuf::from(o),
        None => src
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default()
            .join(format!(
                "{}-{}.{}",
                library::slug(&def.name),
                def.version,
                cuvpkg::ARCHIVE_EXTENSION
            )),
    };
    if !s.dry_run {
        if let Some(parent) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| fail(e.to_string()))?;
        }
        pkg.write_zip(&out).map_err(|e| fail(e.to_string()))?;
        if p.update_library {
            let dir = src.parent().map(Path::to_path_buf).unwrap_or_default();
            library::write_package_with(&dir, &def, true, &sharing).map_err(OpError::Failed)?;
        }
    }
    Ok(ShareResult {
        path: out.display().to_string(),
        id,
        version: def.version.clone(),
        license,
        signed_by,
        content_hash,
        warnings,
        dry_run: s.dry_run,
    })
}

fn install(s: &mut gustave_api::Session, p: InstallParams) -> Result<InstallResult, OpError> {
    let src = PathBuf::from(p.archive.trim());
    let pkg = cuvpkg::Package::read_path(&src, &cuvpkg::Limits::default())
        .map_err(|e| OpError::Failed(rejected(&src, "archive", e.to_string())))?;
    let report = pkg.verify_integrity();
    if !report.is_ok() {
        return Err(OpError::Failed(rejected(
            &src,
            "integrity",
            report.problems().join("; "),
        )));
    }
    let signed_by = match pkg.signature_text() {
        None if p.allow_unsigned => None,
        None => {
            return Err(OpError::Failed(rejected(
                &src,
                "unsigned",
                "the package is not signed (accept it with `allow_unsigned`)",
            )));
        }
        Some(_) => {
            let mut store = cuvpkg::TrustStore::new();
            for t in &p.trust {
                let path = Path::new(t.trim());
                let text = std::fs::read_to_string(path)
                    .map_err(|e| OpError::Failed(key_fault(path, e.to_string())))?;
                let key = cuvpkg::PublicKey::from_text(&text)
                    .map_err(|e| OpError::Failed(key_fault(path, e.to_string())))?;
                let label = path
                    .file_stem()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                store.add(key, label);
            }
            match store.verify_package(&pkg) {
                Ok(v) => Some(v.label),
                Err(_) if p.allow_unsigned && p.trust.is_empty() => None,
                Err(e) => {
                    return Err(OpError::Failed(rejected(&src, "signature", e.to_string())));
                }
            }
        }
    };
    if pkg.file(library::MODEL_FILE).is_none() {
        return Err(OpError::Failed(rejected(
            &src,
            "not_element",
            "the package holds no Poncelet element (geometry/model.gustave)",
        )));
    }
    let m = pkg.manifest();
    let name = m
        .package
        .name
        .get("fr")
        .or_else(|| m.package.name.get("en"))
        .or_else(|| m.package.name.values().next())
        .cloned()
        .unwrap_or_else(|| m.package.id.name().to_string());
    let dir = PathBuf::from(p.dir.trim());
    let dest = library::package_dir(&dir, &name);
    if dest.exists() && !p.overwrite {
        return Err(OpError::Failed(library::exists_fault(&name, &dest)));
    }
    let result = InstallResult {
        path: dest.display().to_string(),
        id: m.package.id.to_string(),
        version: m.package.version.to_string(),
        name: name.clone(),
        license: m.license.spdx.clone(),
        signed_by,
        dry_run: s.dry_run,
    };
    if s.dry_run {
        return Ok(result);
    }
    // Écrit à côté puis remplace : un paquet illisible ne remplace jamais un bon.
    let tmp = dir.join(format!(".installing-{}", library::slug(&name)));
    let _ = std::fs::remove_dir_all(&tmp);
    pkg.write_dir(&tmp).map_err(|e| fail(e.to_string()))?;
    if let Err(f) = library::read_package(&tmp) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(OpError::Failed(rejected(&src, "not_element", f.message)));
    }
    if dest.exists() {
        std::fs::remove_dir_all(&dest).map_err(|e| fail(e.to_string()))?;
    }
    std::fs::rename(&tmp, &dest).map_err(|e| fail(e.to_string()))?;
    Ok(result)
}

/// Registers `design.element.share` and `design.element.install`.
pub(crate) fn register(r: &mut Registry) {
    r.register(TypedOp::new(
        "design.element.share",
        "Share a saved element as a Cuvier package",
        "Writes an element as a `.cuvpkg` archive (deterministic zip of the Cuvier package \
         format) with the chosen SPDX `license`, `authors`, `attribution`, an id in \
         `namespace` (default `local/elements`) and, with `key` (a `cuvier keygen` key), \
         an ed25519 signature: ready for `cuvier repo add`, a Cuvier server or a \
         colleague (design.element.install). A licence that forbids redistribution or \
         is unknown (`LicenseRef-…`) is refused (`library.not_redistributable`). \
         `update_library` also writes the licence in the library package. Nothing is \
         written during a dry run.",
        Risk::Write,
        vec![
            (
                "Share a clip under CC-BY-4.0, signed",
                json!({"element": "elements/clip-12.cuvpkg", "license": "CC-BY-4.0", "authors": ["Camille"], "key": "/home/me/moi.key", "output": "partage/clip-12.cuvpkg"}),
            ),
            (
                "In the namespace of a library server",
                json!({"element": "elements/clip-12.cuvpkg", "license": "CC0-1.0", "namespace": "library.example.org/camille"}),
            ),
        ],
        share,
    ));
    r.register(TypedOp::new(
        "design.element.install",
        "Install a shared element in a library",
        "Installs a `.cuvpkg` archive (or package folder) received from Cuvier or a \
         colleague into a library folder: safe extraction, file hashes checked, \
         signature verified against the `trust` public keys (`.pub` files of `cuvier \
         keygen`); an unsigned package needs `allow_unsigned`. Refusals have the code \
         `element.package_rejected` (`reason`: archive, integrity, signature, unsigned, \
         not_element). The package keeps its bytes (licence, signature). Nothing is \
         written during a dry run.",
        Risk::Write,
        vec![(
            "Install a signed clip in my library",
            json!({"archive": "Téléchargements/clip-12.cuvpkg", "dir": "/home/me/.config/gustave/poncelet/elements", "trust": ["/home/me/camille.pub"]}),
        )],
        install,
    ));
}
