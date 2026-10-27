//! `poncelet-cli` — the Gustave command line extended with parametric 3D operations
//! (`design.*`). The graphical application `poncelet` is built elsewhere (`gustave-ui`).
//!
//! Besides the shared subcommands of `gustave-cli`, `poncelet-cli analyse SNAPSHOT`
//! replays a state snapshot written by Poncelet and checks its invariants (ADR-0030).

mod analyse;

fn main() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if let Some(code) = analyse::dispatch(&args) {
        return code;
    }
    gustave_cli::main_with_version(
        gustave_cli::Toolkit {
            name: "poncelet",
            registry: poncelet_core::registry(),
            features: poncelet_core::features,
        },
        env!("CARGO_PKG_VERSION"),
    )
}
