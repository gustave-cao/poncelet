//! `poncelet-cli analyse` (ADR-0030 §3): replays a state snapshot and checks it.
//!
//! Conception (français) : la sous-commande est traitée avant l'analyseur d'arguments
//! commun de `gustave-cli` (qui ne connaît que les sous-commandes de la suite), pour ne
//! rien changer au cœur partagé. Rapport texte en français (stdout), ou JSON avec
//! `--json` ; `--document CHEMIN` écrit le document de l'instantané (`.gustave` ou
//! `.gustaveproj`) pour l'ouvrir dans Poncelet. Codes de sortie : 0 aucune anomalie,
//! 1 au moins une anomalie, 2 instantané illisible ou arguments invalides.

use poncelet_core::snapshot::Snapshot;
use poncelet_core::snapshot::analyse::analyse;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

/// Usage of the subcommand.
pub const USAGE: &str = "\
poncelet-cli analyse INSTANTANÉ [--json] [--document SORTIE]

Rejoue un instantané d'état écrit par Poncelet (« Capturer l'état », Maj+F9) et vérifie
ses invariants : historique d'annulation cohérent, deux reconstructions identiques,
même résultat que l'application, solides fermés et de volume positif, sans triangle
dégénéré, esquisses résolues, erreurs et opération échouée reproduites.

  --json             rapport JSON (codes stables `analyse.*`) au lieu du texte
  --document SORTIE  écrit aussi le document de l'instantané (.gustave ou .gustaveproj)

Code de sortie : 0 aucune anomalie, 1 au moins une anomalie, 2 instantané illisible.";

struct Options {
    snapshot: PathBuf,
    json: bool,
    document: Option<PathBuf>,
}

fn parse(args: &[OsString]) -> Result<Option<Options>, String> {
    let mut snapshot = None;
    let mut json = false;
    let mut document = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.to_str() {
            Some("-h" | "--help") => return Ok(None),
            Some("--json") => json = true,
            Some("--document") => {
                document = Some(PathBuf::from(
                    it.next().ok_or("--document attend un chemin")?,
                ));
            }
            Some(s) if s.starts_with('-') => return Err(format!("option inconnue : {s}")),
            _ if snapshot.is_none() => snapshot = Some(PathBuf::from(a)),
            _ => return Err("un seul instantané à la fois".into()),
        }
    }
    let snapshot = snapshot.ok_or("instantané manquant")?;
    Ok(Some(Options {
        snapshot,
        json,
        document,
    }))
}

/// Runs `analyse` (also spelled `analyze`) when it is the subcommand; `None` otherwise.
pub fn dispatch(args: &[OsString]) -> Option<ExitCode> {
    let first = args.first()?.to_str()?;
    if !matches!(first, "analyse" | "analyze") {
        return None;
    }
    Some(run(&args[1..]))
}

fn run(args: &[OsString]) -> ExitCode {
    let opts = match parse(args) {
        Ok(Some(o)) => o,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("poncelet-cli analyse : {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let snap = match Snapshot::read(&opts.snapshot) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("poncelet-cli analyse : {} : {e}", opts.snapshot.display());
            return ExitCode::from(2);
        }
    };
    if let Some(out) = &opts.document {
        let written = snap
            .document
            .document()
            .map_err(|e| e.to_string())
            .and_then(|d| gustave_cli::save_document(&d, out).map_err(|e| format!("{e:#}")));
        match written {
            Ok(()) => eprintln!("document écrit : {}", out.display()),
            Err(e) => {
                eprintln!("poncelet-cli analyse : {} : {e}", out.display());
                return ExitCode::from(2);
            }
        }
    }
    let report = analyse(&snap);
    if opts.json {
        match serde_json::to_string_pretty(&report) {
            Ok(t) => println!("{t}"),
            Err(e) => {
                eprintln!("poncelet-cli analyse : {e}");
                return ExitCode::from(2);
            }
        }
    } else {
        println!("Analyse de {}\n", opts.snapshot.display());
        print!("{}", report.text());
    }
    ExitCode::from(report.exit_code())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(v: &[&str]) -> Vec<OsString> {
        v.iter().map(OsString::from).collect()
    }

    #[test]
    fn arguments() {
        assert!(dispatch(&os(&["check", "-d", "x"])).is_none());
        let o = parse(&os(&["s.json", "--json", "--document", "d.gustaveproj"]))
            .expect("ok")
            .expect("options");
        assert!(o.json);
        assert_eq!(o.snapshot, PathBuf::from("s.json"));
        assert_eq!(o.document, Some(PathBuf::from("d.gustaveproj")));
        assert!(parse(&os(&[])).is_err());
        assert!(parse(&os(&["a", "b"])).is_err());
        assert!(parse(&os(&["--help"])).expect("ok").is_none());
    }
}
