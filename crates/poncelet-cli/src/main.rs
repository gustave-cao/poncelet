//! `poncelet-cli` — the Gustave command line extended with parametric 3D operations
//! (`design.*`). The graphical application `poncelet` is built elsewhere (`gustave-ui`).

fn main() -> std::process::ExitCode {
    gustave_cli::main_with_version(
        gustave_cli::Toolkit {
            name: "poncelet",
            registry: poncelet_core::registry(),
            features: poncelet_core::features,
        },
        env!("CARGO_PKG_VERSION"),
    )
}
