// Sessions sans fenêtre de la vague de contrôle, lot D (revue doc 19) : fichiers,
// assemblage, filetage cosmétique, mise en page. Fichier propre au lot (inclus depuis
// session_tests.rs).

use super::{App, toast_texts};
use gustave_api::ExecOptions;
use gustave_document::Document;
use serde_json::json;

/// Temporary folder removed by the guard.
struct TmpDir(std::path::PathBuf);

impl TmpDir {
    fn new(tag: &str) -> TmpDir {
        let d = std::env::temp_dir().join(format!("poncelet-vagueD-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("tmp dir");
        TmpDir(d)
    }
}

impl Drop for TmpDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Plate saved as `plaque.gustave` in `dir`.
fn saved_plate(dir: &std::path::Path) -> std::path::PathBuf {
    let plate = dir.join("plaque.gustave");
    gustave_shell::host::save(crate::demo::demo_host().doc(), &plate).expect("save");
    plate
}

fn draft(app: &App) -> serde_json::Value {
    app.shell.dialog().expect("dialog").draft_params().clone()
}

/// R-1136 : la première pièce insérée est fixée (case cochée, écrite dans les
/// paramètres), les suivantes sont libres ; le dossier listé suit le fichier tapé.
#[test]
fn the_first_inserted_part_is_fixed_and_the_next_ones_are_free() {
    use poncelet_core::assembly::is_fixed;
    let dir = TmpDir::new("insert");
    let plate = saved_plate(&dir.0);
    let mut app = App::new(crate::demo::new_host(Document::new("")));
    for (round, fixed) in [(1, true), (2, false)] {
        app.shell.request(gustave_shell::ShellRequest::Invoke {
            op: "design.occurrence.insert".into(),
            params: json!({"path": plate.display().to_string()}),
            preview: false,
        });
        app.frame(Vec::new());
        app.frame(Vec::new());
        assert_eq!(draft(&app)["fixed"], json!(fixed), "round {round}");
        app.shell.apply_dialog();
        app.frame(Vec::new());
        app.frame(Vec::new());
        let doc = app.shell.host().doc();
        let o = doc
            .by_name(&format!("plaque{round}"))
            .unwrap_or_else(|| panic!("plaque{round}: {:?}", toast_texts(&app)));
        assert_eq!(is_fixed(o), fixed, "plaque{round}");
    }
    // Dossier proposé : celui du fichier tapé, sinon le dernier parcouru, sinon le
    // dossier du document.
    let other = std::path::Path::new("/nulle/part");
    assert_eq!(
        crate::dialogs::insert_folder(&plate.display().to_string(), None, Some(other)),
        Some(dir.0.clone())
    );
    assert_eq!(
        crate::dialogs::insert_folder("", Some(&dir.0), Some(other)),
        Some(dir.0.clone())
    );
    assert_eq!(
        crate::dialogs::insert_folder("absent/x.gustave", None, Some(other)),
        Some(other.to_path_buf())
    );
}

/// `path` written relative to the current folder (`../..` up to the root).
fn relative_to_cwd(path: &std::path::Path) -> std::path::PathBuf {
    let cwd = std::env::current_dir().expect("cwd");
    let mut rel = std::path::PathBuf::new();
    for _ in cwd.components().skip(1) {
        rel.push("..");
    }
    rel.join(path.strip_prefix("/").expect("absolute temp dir"))
}

/// R-1138 : un document ouvert par un chemin relatif propose des chemins absolus
/// (export dans son dossier).
#[test]
fn a_document_opened_by_a_relative_path_proposes_absolute_paths() {
    let dir = TmpDir::new("relative");
    let abs = std::fs::canonicalize(&dir.0).expect("canonical");
    let mut host = crate::demo::new_host(Document::new(""));
    host.execute(
        "design.plate",
        json!({"width": 60, "height": 40, "thickness": "8 mm", "hole_diameter": "6 mm"}),
        ExecOptions::default(),
    )
    .expect("plate");
    let rel = relative_to_cwd(&abs.join("plaque.gustave"));
    assert!(rel.is_relative());
    host.save(Some(&rel)).expect("save");
    let mut app = App::new(host);
    app.shell.run_entry(&app.ctx, "design.export");
    app.frame(Vec::new());
    let path = draft(&app)["path"].as_str().unwrap_or_default().to_string();
    assert_eq!(path, abs.join("plaque.step").display().to_string());
}
