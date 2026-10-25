//! User library of custom threads (doc 19 R-1205, ADR-0023).
//!
//! Conception (français) : un filetage personnalisé peut être enregistré sous un nom et
//! repris dans la liste des désignations. La bibliothèque est un fichier TOML de
//! l'utilisateur, `<configuration>/poncelet/thread-library.toml`, dans le dossier de
//! configuration de la suite (celui de `preferences.toml` : `~/.config/gustave` sous
//! Linux). Elle ne sert qu'à **remplir** le dialogue : la fonction de filetage garde
//! toutes ses propriétés (diamètre, pas, angle, conicité, profondeur, limites, nom) et
//! l'attribut enregistré porte le profil complet ; un document ne dépend donc jamais
//! de la bibliothèque (il s'ouvre et se reconstruit à l'identique ailleurs). Les valeurs
//! sont enregistrées évaluées (mm, degrés) : une expression qui renvoie à un paramètre
//! du document n'a pas de sens hors de lui. Sans chemin (pilote de scénarios, tests),
//! la bibliothèque vit en mémoire le temps de la session.

use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::path::{Path, PathBuf};

/// One saved custom thread (lengths in mm, angle in degrees).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedThread {
    /// Name given by the user (unique in the library).
    pub name: String,
    /// Nominal (major) diameter.
    pub major_diameter: f64,
    /// Pitch, or `tpi`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch: Option<f64>,
    /// Threads per inch, or `pitch`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tpi: Option<f64>,
    /// Included flank angle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flank_angle: Option<f64>,
    /// Taper as typed (`1:16`, `0.0625`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taper: Option<String>,
    /// Radial thread depth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f64>,
    /// Number of starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts: Option<u32>,
    /// `right` or `left`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hand: Option<String>,
    /// Limits of the diameters (`major_min` … `minor_max`), when given.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub limits: std::collections::BTreeMap<String, f64>,
}

/// The library file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct LibraryFile {
    #[serde(default, rename = "thread")]
    threads: Vec<SavedThread>,
}

/// Library of saved threads, with the file it lives in (`None`: in memory only).
#[derive(Debug, Clone, Default)]
pub struct ThreadLibrary {
    path: Option<PathBuf>,
    threads: Vec<SavedThread>,
}

thread_local! {
    static LIBRARY: RefCell<ThreadLibrary> = RefCell::new(ThreadLibrary::default());
}

/// Default location: `poncelet/thread-library.toml` in the configuration folder of the
/// suite (the folder of `preferences.toml`).
pub fn default_path() -> Option<PathBuf> {
    gustave_shell::prefs::Preferences::default_path().and_then(|p| {
        p.parent()
            .map(|d| d.join("poncelet").join("thread-library.toml"))
    })
}

impl ThreadLibrary {
    /// Library read from `path` (a missing file is an empty library).
    pub fn load(path: &Path) -> Result<ThreadLibrary, String> {
        let threads = match std::fs::read_to_string(path) {
            Ok(text) => {
                toml::from_str::<LibraryFile>(&text)
                    .map_err(|e| e.to_string())?
                    .threads
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.to_string()),
        };
        Ok(ThreadLibrary {
            path: Some(path.to_path_buf()),
            threads,
        })
    }

    /// Saved threads, sorted by name.
    pub fn threads(&self) -> &[SavedThread] {
        &self.threads
    }

    /// Adds (or replaces, same name) a thread and writes the file.
    pub fn save(&mut self, t: SavedThread) -> Result<(), String> {
        match self.threads.iter_mut().find(|x| x.name == t.name) {
            Some(x) => *x = t,
            None => self.threads.push(t),
        }
        self.threads.sort_by(|a, b| a.name.cmp(&b.name));
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = toml::to_string_pretty(&LibraryFile {
            threads: self.threads.clone(),
        })
        .map_err(|e| e.to_string())?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }
}

/// Installs the library of the interface thread (at start-up; tests).
pub fn install(lib: ThreadLibrary) {
    LIBRARY.with(|l| *l.borrow_mut() = lib);
}

/// Saved threads of the interface library.
pub fn saved() -> Vec<SavedThread> {
    LIBRARY.with(|l| l.borrow().threads().to_vec())
}

/// Saves a thread in the interface library.
pub fn save(t: SavedThread) -> Result<(), String> {
    LIBRARY.with(|l| l.borrow_mut().save(t))
}

/// Property keys of the limits, in order.
pub const LIMIT_KEYS: [&str; 6] = poncelet_core::threads::custom::LIMIT_KEYS;

impl SavedThread {
    /// Writes the thread as custom properties of a thread dialog (`standard = custom`),
    /// replacing the previous custom values.
    pub fn apply(&self, params: &mut Json) {
        let mm = |v: f64| json!(format!("{} mm", fmt(v)));
        let m = match params.as_object_mut() {
            Some(m) => m,
            None => return,
        };
        for k in [
            "designation",
            "tolerance_class",
            "pitch",
            "tpi",
            "flank_angle",
            "taper",
            "depth",
            "base",
        ]
        .iter()
        .chain(LIMIT_KEYS.iter())
        {
            m.remove(*k);
        }
        m.insert("standard".into(), json!("custom"));
        m.insert("custom_name".into(), json!(self.name));
        m.insert("major_diameter".into(), mm(self.major_diameter));
        match (self.tpi, self.pitch) {
            (Some(n), _) => {
                m.insert("tpi".into(), json!(n));
            }
            (None, Some(p)) => {
                m.insert("pitch".into(), mm(p));
            }
            _ => {}
        }
        if let Some(a) = self.flank_angle {
            m.insert("flank_angle".into(), json!(format!("{} deg", fmt(a))));
        }
        if let Some(t) = &self.taper {
            m.insert("taper".into(), json!(t));
        }
        if let Some(d) = self.depth {
            m.insert("depth".into(), mm(d));
        }
        match self.starts {
            Some(n) if n > 1 => {
                m.insert("starts".into(), json!(n));
            }
            _ => {
                m.remove("starts");
            }
        }
        if let Some(h) = &self.hand {
            m.insert("hand".into(), json!(h));
        }
        for (k, v) in &self.limits {
            m.insert(k.clone(), mm(*v));
        }
    }
}

/// Number written in a stored source (`9.85`, no trailing zeros).
fn fmt(v: f64) -> String {
    let t = format!("{v:.4}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> SavedThread {
        SavedThread {
            name: "Spécial 8".into(),
            major_diameter: 8.0,
            pitch: Some(1.1),
            tpi: None,
            flank_angle: Some(55.0),
            taper: None,
            depth: None,
            starts: Some(2),
            hand: Some("left".into()),
            limits: [("pitch_max".to_string(), 7.2)].into_iter().collect(),
        }
    }

    #[test]
    fn the_library_file_round_trips_and_replaces_by_name() {
        let dir = std::env::temp_dir().join(format!("poncelet-lib-{}", std::process::id()));
        let path = dir.join("poncelet").join("thread-library.toml");
        let _ = std::fs::remove_dir_all(&dir);
        let mut lib = ThreadLibrary::load(&path).expect("empty");
        assert!(lib.threads().is_empty());
        lib.save(sample()).expect("save");
        let mut other = sample();
        other.name = "Arbre 12".into();
        other.major_diameter = 12.0;
        lib.save(other).expect("save");
        let mut again = sample();
        again.pitch = Some(1.2);
        lib.save(again.clone()).expect("replace");
        let back = ThreadLibrary::load(&path).expect("read");
        assert_eq!(back.threads().len(), 2);
        assert_eq!(back.threads()[0].name, "Arbre 12");
        assert_eq!(back.threads()[1], again);
        let text = std::fs::read_to_string(&path).expect("text");
        assert!(text.contains("[[thread]]"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_saved_thread_fills_every_custom_property() {
        let mut p = json!({"designation": "M8", "tolerance_class": "6g", "face": "F"});
        sample().apply(&mut p);
        assert_eq!(p["standard"], "custom");
        assert_eq!(p["custom_name"], "Spécial 8");
        assert_eq!(p["major_diameter"], "8 mm");
        assert_eq!(p["pitch"], "1.1 mm");
        assert_eq!(p["flank_angle"], "55 deg");
        assert_eq!(p["starts"], 2);
        assert_eq!(p["hand"], "left");
        assert_eq!(p["pitch_max"], "7.2 mm");
        assert_eq!(p["face"], "F");
        assert!(p.get("designation").is_none() && p.get("tolerance_class").is_none());
    }

    #[test]
    fn the_default_path_is_in_the_configuration_folder() {
        if let Some(p) = default_path() {
            assert!(
                p.ends_with("gustave/poncelet/thread-library.toml")
                    || p.ends_with("poncelet/thread-library.toml"),
                "{p:?}"
            );
        }
    }
}
