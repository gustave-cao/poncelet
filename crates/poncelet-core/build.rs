//! Records the commit of the build for the state snapshots (ADR-0030):
//! `PONCELET_COMMIT` if set (packaging, CI), else `git rev-parse --short=12 HEAD` when
//! the sources are a Git checkout; empty otherwise. No dependency.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn main() {
    println!("cargo:rerun-if-env-changed=PONCELET_COMMIT");
    let commit = std::env::var("PONCELET_COMMIT")
        .ok()
        .filter(|c| !c.trim().is_empty())
        .or_else(|| git(&["rev-parse", "--short=12", "HEAD"]));
    // Recalcul à chaque commit ou changement de branche (journal de HEAD), pas à chaque
    // modification des sources.
    match git(&["rev-parse", "--git-path", "logs/HEAD"]) {
        Some(p) if std::path::Path::new(&p).exists() => {
            println!("cargo:rerun-if-changed={p}");
        }
        _ => println!("cargo:rerun-if-changed=build.rs"),
    }
    println!(
        "cargo:rustc-env=PONCELET_BUILD_COMMIT={}",
        commit.unwrap_or_default()
    );
}
