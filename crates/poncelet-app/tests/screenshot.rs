//! End-to-end test: runs `poncelet --screenshot` under a private virtual X server (`Xvfb`) and
//! checks the PNG. Skipped when `Xvfb` is not installed or `GUSTAVE_SKIP_GUI_TESTS` is
//! set.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

fn which(cmd: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(cmd))
        .find(|p| p.is_file())
}

fn skip() -> bool {
    if std::env::var_os("GUSTAVE_SKIP_GUI_TESTS").is_some() {
        eprintln!("GUSTAVE_SKIP_GUI_TESTS set: GUI test skipped");
        return true;
    }
    if which("Xvfb").is_none() {
        eprintln!("Xvfb not found: GUI test skipped");
        return true;
    }
    false
}

/// A private virtual X server for one capture. `Xvfb -displayfd` picks a free display
/// number itself and reports it once ready, so captures run in parallel never race for
/// the same display (with `xvfb-run -a`, two tests could pick the same number between
/// the lock check and the server start: one server died and its capture failed).
struct VirtualDisplay {
    server: Child,
    /// Keeps the pipe of the display number open while the server runs.
    _report: BufReader<ChildStdout>,
    display: String,
}

impl VirtualDisplay {
    fn start() -> VirtualDisplay {
        let mut server = Command::new("Xvfb")
            .args([
                "-displayfd",
                "1",
                "-screen",
                "0",
                "1280x800x24",
                "-nolisten",
                "tcp",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn Xvfb");
        let mut report = BufReader::new(server.stdout.take().expect("Xvfb stdout"));
        let mut line = String::new();
        report.read_line(&mut line).expect("Xvfb display number");
        let number = line.trim();
        assert!(
            !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()),
            "Xvfb reported no display number ({line:?})"
        );
        VirtualDisplay {
            display: format!(":{number}"),
            server,
            _report: report,
        }
    }
}

impl Drop for VirtualDisplay {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

/// Runs poncelet in screenshot mode and returns the decoded image.
fn screenshot(out: &Path, extra: &[&str]) -> image::RgbaImage {
    screenshot_of("--demo", out, extra)
}

/// Runs poncelet in screenshot mode on a demo (`--demo`, `--demo-assembly`).
fn screenshot_of(demo: &str, out: &Path, extra: &[&str]) -> image::RgbaImage {
    let _ = std::fs::remove_file(out);
    let display = VirtualDisplay::start();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_poncelet"));
    cmd.env("DISPLAY", &display.display)
        .env_remove("WAYLAND_DISPLAY")
        .args([demo, "--size", "1024x700", "--screenshot"])
        .arg(out)
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn the application");
    let start = Instant::now();
    loop {
        if child.try_wait().expect("wait").is_some() {
            break;
        }
        if start.elapsed() > Duration::from_secs(240) {
            let _ = child.kill();
            panic!("poncelet --screenshot timed out");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let output = child.wait_with_output().expect("output");
    assert!(
        output.status.success(),
        "poncelet failed: {}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(out.is_file(), "no PNG written at {}", out.display());
    image::open(out).expect("decode PNG").to_rgba8()
}

fn mean_luma(img: &image::RgbaImage) -> f64 {
    let sum: f64 = img
        .pixels()
        .map(|p| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64)
        .sum();
    sum / (img.width() as f64 * img.height() as f64)
}

#[test]
fn screenshot_mode_renders_the_demo() {
    if skip() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("poncelet-shot-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");

    let light = screenshot(&dir.join("light.png"), &["--theme", "light"]);
    assert!(
        light.width() >= 1000 && light.height() >= 680,
        "{:?}",
        light.dimensions()
    );
    let first = *light.get_pixel(0, 0);
    let differing = light.pixels().filter(|p| **p != first).count();
    assert!(differing > 10_000, "image is (almost) uniform");
    let mut colours: Vec<[u8; 4]> = light.pixels().map(|p| p.0).collect();
    colours.sort_unstable();
    colours.dedup();
    assert!(colours.len() > 64, "only {} colours", colours.len());

    // Dark theme with the OpenGL renderer: works too, and is darker.
    let dark = screenshot(
        &dir.join("dark.png"),
        &["--theme", "dark", "--renderer", "glow"],
    );
    assert!(
        mean_luma(&dark) + 60.0 < mean_luma(&light),
        "dark {} vs light {}",
        mean_luma(&dark),
        mean_luma(&light)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pixels close to `rgb` (anti-aliasing tolerance).
fn count_near(img: &image::RgbaImage, rgb: [u8; 3], tol: i32) -> usize {
    img.pixels()
        .filter(|p| (0..3).all(|i| (p[i] as i32 - rgb[i] as i32).abs() <= tol))
        .count()
}

#[test]
fn ghost_preview_is_rendered() {
    if skip() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("poncelet-ghost-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let theme = gustave_design_tokens::Theme::light().viewport;
    let ghost = [theme.ghost.r, theme.ghost.g, theme.ghost.b];
    let plain = screenshot(&dir.join("plain.png"), &["--theme", "light"]);
    // A committed vertical segment, then the ghost of a horizontal one (dry run only).
    let drawing = screenshot(
        &dir.join("ghost.png"),
        &[
            "--theme",
            "light",
            "--show",
            "draw:line:80,40;80.3,62;55,62.2",
        ],
    );
    let before = count_near(&plain, ghost, 24);
    let after = count_near(&drawing, ghost, 24);
    assert!(
        after > before + 150,
        "ghost colour pixels: {before} without, {after} with the tool"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Strongly red pixels (interference highlight).
fn count_red(img: &image::RgbaImage) -> usize {
    img.pixels()
        .filter(|p| p[0] > 120 && (p[1] as i32) < 90 && (p[2] as i32) < 90)
        .count()
}

#[test]
fn assembly_interference_is_highlighted() {
    if skip() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("poncelet-asm-shot-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let shown = screenshot_of(
        "--demo-assembly",
        &dir.join("asm.png"),
        &["--theme", "light"],
    );
    // Sans l'axe (masqué), plus d'interférence à surligner.
    let hidden = screenshot_of(
        "--demo-assembly",
        &dir.join("asm-hidden.png"),
        &["--theme", "light", "--show", "3d:hide=Axe1"],
    );
    let (with, without) = (count_red(&shown), count_red(&hidden));
    assert!(
        with > without + 800,
        "red pixels: {with} with the interference, {without} without"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Scenario driver (`--script`): a click on a tool-bar button found by its accessible
/// name opens the dialog, the dump describes it, the capture is written; an unknown
/// label fails with the step number, after the earlier capture.
#[test]
fn script_mode_drives_the_interface() {
    if skip() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("poncelet-script-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let (dump, shot, never) = (dir.join("dump.txt"), dir.join("a.png"), dir.join("b.png"));
    let scenario = dir.join("scenario.toml");
    let text = format!(
        "[[step]]\nwait_idle = true\n[[step]]\nclick_label = \"Congé\"\n\
         [[step]]\nwait_idle = true\n[[step]]\ndump = {:?}\n[[step]]\nkey = \"Escape\"\n\
         [[step]]\ncapture = {:?}\n[[step]]\nclick_label = \"Pas de widget de ce nom\"\n\
         [[step]]\ncapture = {:?}\n",
        dump.display().to_string(),
        shot.display().to_string(),
        never.display().to_string()
    );
    std::fs::write(&scenario, text).expect("scenario");

    let display = VirtualDisplay::start();
    let output = Command::new(env!("CARGO_BIN_EXE_poncelet"))
        .env("DISPLAY", &display.display)
        .env_remove("WAYLAND_DISPLAY")
        .args(["--demo", "--lang", "fr", "--size", "1280x800", "--script"])
        .arg(&scenario)
        .output()
        .expect("run poncelet");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("step 7") && stderr.contains("Pas de widget de ce nom"),
        "{stderr}"
    );
    let dump = std::fs::read_to_string(&dump).expect("dump written");
    assert!(dump.contains("dialog: design.fillet"), "{dump}");
    assert!(dump.contains("mode: part"), "{dump}");
    assert!(dump.contains("\"Valider\""), "{dump}");
    let img = image::open(&shot).expect("capture written").to_rgba8();
    assert!(img.width() >= 1200, "{:?}", img.dimensions());
    assert!(!never.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Lot BJ (doc 22) : le scénario livré `tools/scenarios/bijouterie.toml` fait un bijou
/// entier à la souris — pierre, serti, bague, pose de la pierre sur la bague, conversion
/// de taille, dialogue d'export pour la fonte, sertis ouverts. Les captures restent dans
/// `target/tmp/bijouterie/` pour relecture.
#[test]
fn script_mode_builds_a_jewel() {
    if skip() {
        return;
    }
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("bijouterie");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).expect("dir");
    let shipped =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/scenarios/bijouterie.toml");
    let text = std::fs::read_to_string(&shipped).expect("shipped scenario");
    let scenario = out.join("scenario.toml");
    let prefix = format!("{}/", out.display());
    std::fs::write(&scenario, text.replace("ux-out/", &prefix)).expect("scenario");

    let display = VirtualDisplay::start();
    let output = Command::new(env!("CARGO_BIN_EXE_poncelet"))
        .env("DISPLAY", &display.display)
        .env_remove("WAYLAND_DISPLAY")
        .args(["--lang", "fr", "--size", "1280x800", "--script"])
        .arg(&scenario)
        .output()
        .expect("run poncelet");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    for shot in [
        "bijou-1-pierre.png",
        "bijou-2-serti.png",
        "bijou-3-bague.png",
        "bijou-4-pierre-sur-bague.png",
        "bijou-5-tailles.png",
        "bijou-6-export-fonte.png",
        "bijou-7-serti.png",
        "bijou-8-dialogue-ouvrir.png",
        "bijou-9-ouvert.png",
        "bijou-10-verifier-fonte.png",
        "bijou-11-recapitulatif.png",
        "bijou-12-poser.png",
        "bijou-13-rang.png",
        "bijou-14-beliere.png",
        "bijou-15-epaulements.png",
        "bijou-16-changer-taille.png",
        "bijou-17-pierre-brille.png",
        "bijou-18-impression.png",
        "bijou-19-tige.png",
        "bijou-20-recap-poincons.png",
    ] {
        let img = image::open(out.join(shot)).expect(shot).to_rgba8();
        assert_eq!(img.dimensions(), (1280, 800), "{shot}");
    }
    let dump = std::fs::read_to_string(out.join("bijou-final.txt")).expect("dump");
    for line in [
        "Gem1 — design.gem",
        "Setting1 — design.setting",
        "Ring1 — design.ring",
        "dialog: none",
    ] {
        assert!(dump.contains(line), "{line}\n{dump}");
    }
}

/// Doc 22 §3.7–3.8 : faire correspondre le modèle à sa pierre (section Avancé, photo de
/// démonstration ajustée et appliquée) et l'aperçu de la feuille 1:1, à la souris
/// (`tools/scenarios/pierre-reelle.toml`).
#[test]
fn script_mode_fits_a_real_stone() {
    if skip() {
        return;
    }
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pierre-reelle");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).expect("dir");
    let shipped =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/scenarios/pierre-reelle.toml");
    let text = std::fs::read_to_string(&shipped).expect("shipped scenario");
    let scenario = out.join("scenario.toml");
    let prefix = format!("{}/", out.display());
    std::fs::write(&scenario, text.replace("ux-out/", &prefix)).expect("scenario");

    let display = VirtualDisplay::start();
    let output = Command::new(env!("CARGO_BIN_EXE_poncelet"))
        .env("DISPLAY", &display.display)
        .env_remove("WAYLAND_DISPLAY")
        .args(["--lang", "fr", "--size", "1280x800", "--script"])
        .arg(&scenario)
        .output()
        .expect("run poncelet");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    for shot in [
        "pierre-1-avance.png",
        "pierre-2-infobulle.png",
        "pierre-3-photo.png",
        "pierre-3b-bord-detecte.png",
        "pierre-4-ajustement.png",
        "pierre-5-applique.png",
        "pierre-6-dessus.png",
        "pierre-7-face.png",
        "pierre-8-feuille.png",
        "pierre-9-brille.png",
    ] {
        let img = image::open(out.join(shot)).expect(shot).to_rgba8();
        assert_eq!(img.dimensions(), (1280, 800), "{shot}");
    }
    let dump = std::fs::read_to_string(out.join("pierre-final.txt")).expect("dump");
    assert!(dump.contains("Gem1 — design.gem"), "{dump}");
    assert!(dump.contains("dialog: none"), "{dump}");
}
