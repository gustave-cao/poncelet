//! `poncelet` — Poncelet, the parametric 3D modeller of the Gustave suite: 3D view of the
//! bodies (wgpu, or the CPU rasteriser with the OpenGL renderer), construction tree with
//! a rollback bar, design features (`poncelet-core`) and the 2D sketch editor.
//!
//! ```text
//! poncelet [PATH]                       open a .gustave file or .gustaveproj folder
//! poncelet --demo                       in-memory demo document
//! poncelet --screenshot OUT.png [--theme light|dark|high-contrast] [--size 1280x800]
//!          [--lang fr|en] [PATH | --demo]
//! poncelet --renderer wgpu|glow         force a rendering backend
//! ```

mod args;
mod demo;
mod model;
mod present;
mod renderer;
#[cfg(test)]
mod session_tests;
mod sketch2d;
mod tree;
mod workbench;

use args::Args;
use egui::Key;
use gustave_shell::{
    ModeItem, Preferences, ScreenshotPlan, Shell, ShellConfig, ShellOptions, ToolEntry, ToolItem,
};
use gustave_widgets::{Icon, Msg};
use serde_json::json;
use std::process::ExitCode;

/// Interactive sketching tool (ids understood by `gustave_sketch_tools::ToolKind`).
fn mode(
    icon: Icon,
    label: Msg,
    tool: Option<&'static str>,
    command: &'static str,
    key: Key,
) -> ToolEntry {
    ToolEntry::Mode(ModeItem {
        icon,
        label,
        tool,
        command,
        key: Some(key),
    })
}

fn config(renderer: String) -> ShellConfig {
    let tool = |icon, label, op| {
        ToolEntry::Tool(ToolItem {
            icon,
            label,
            op,
            prefill: json!({}),
        })
    };
    ShellConfig {
        app_name: "Poncelet",
        modes: vec![
            (Msg::ModePart, true),
            (Msg::ModeSketch, true),
            (Msg::ModeAssembly, false),
            (Msg::ModeDrawing, false),
        ],
        toolbar: vec![
            tool(Icon::Sketch, Msg::ToolSketch, "sketch.create"),
            ToolEntry::Separator,
            mode(
                Icon::Pointer,
                Msg::ToolSelect,
                None,
                "ui.tool.select",
                Key::S,
            ),
            mode(
                Icon::Point,
                Msg::ToolPoint,
                Some("point"),
                "ui.tool.point",
                Key::P,
            ),
            mode(
                Icon::Line,
                Msg::ToolLine,
                Some("line"),
                "ui.tool.line",
                Key::L,
            ),
            mode(
                Icon::Rectangle,
                Msg::ToolRectangle,
                Some("rectangle"),
                "ui.tool.rectangle",
                Key::R,
            ),
            mode(
                Icon::Circle,
                Msg::ToolCircle,
                Some("circle"),
                "ui.tool.circle",
                Key::C,
            ),
            mode(Icon::Arc, Msg::ToolArc, Some("arc"), "ui.tool.arc", Key::A),
            ToolEntry::Separator,
            tool(
                Icon::Constraint,
                Msg::ToolConstraint,
                "sketch.add_constraint",
            ),
            ToolEntry::Separator,
            tool(Icon::Extrude, Msg::ToolExtrude, "design.extrude"),
            tool(Icon::Revolve, Msg::ToolRevolve, "design.revolve"),
            tool(Icon::Fillet, Msg::ToolFillet, "design.fillet"),
            tool(Icon::Chamfer, Msg::ToolChamfer, "design.chamfer"),
            ToolEntry::Separator,
            tool(Icon::Import, Msg::ToolImportStep, "design.import"),
            tool(Icon::Export, Msg::ToolExport, "design.export"),
            ToolEntry::Separator,
            tool(Icon::Parameter, Msg::ToolParameter, "core.parameter.set"),
            tool(Icon::Check, Msg::ToolCheck, "design.check"),
        ],
        renderer,
    }
}

fn main() -> ExitCode {
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("poncelet: {msg}\n\n{}", args::USAGE);
            return ExitCode::from(2);
        }
    };
    if args.help {
        println!("{}", args::USAGE);
        return ExitCode::SUCCESS;
    }

    // Document.
    let host = if let Some(path) = &args.path {
        let mut h = demo::new_host(gustave_document::Document::new(""));
        if let Err(e) = h.open(path) {
            eprintln!("poncelet: {}: {e}", path.display());
            return ExitCode::FAILURE;
        }
        h
    } else if args.demo {
        demo::demo_host()
    } else {
        demo::new_host(gustave_document::Document::new(""))
    };
    let select = args.demo.then_some(demo::SELECTED);

    let (renderer, renderer_name) = renderer::choose(args.renderer.as_deref());
    let (screenshot, outcome) = match &args.screenshot {
        Some(p) => {
            let (plan, outcome) = ScreenshotPlan::new(p.clone());
            (Some(plan), Some(outcome))
        }
        None => (None, None),
    };
    let options = ShellOptions {
        // Screenshots are reproducible: no user preferences involved.
        prefs_path: if screenshot.is_some() {
            None
        } else {
            Preferences::default_path()
        },
        theme: args.theme,
        lang: args.lang,
        screenshot,
        initial: args.show.clone(),
    };
    let (w, h) = args.size.unwrap_or((1280.0, 800.0));
    let native = eframe::NativeOptions {
        renderer,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Poncelet")
            .with_app_id("org.gustave.poncelet")
            .with_inner_size([w, h])
            .with_min_inner_size([720.0, 480.0]),
        ..Default::default()
    };
    let result = eframe::run_native(
        "poncelet",
        native,
        Box::new(move |cc| {
            // 3D view through wgpu when eframe runs on wgpu (offscreen MSAA); otherwise
            // (OpenGL renderer) the viewport uses its CPU rasteriser.
            if let Some(rs) = cc.wgpu_render_state.as_ref() {
                gustave_viewport::gpu::install(&cc.egui_ctx, rs, 1);
            }
            let mut shell = Shell::new(
                &cc.egui_ctx,
                config(renderer_name),
                workbench::PonceletWorkbench::default(),
                host,
                options,
            );
            if let Some(name) = select {
                shell.select_by_name(name);
            }
            Ok(Box::new(shell))
        }),
    );
    if let Err(e) = result {
        eprintln!("poncelet: {e}");
        eprintln!("poncelet: hint: try `--renderer glow` (OpenGL) or `--renderer wgpu`.");
        return ExitCode::FAILURE;
    }
    if let Some(outcome) = outcome {
        match outcome.lock().ok().and_then(|mut o| o.take()) {
            Some(Ok(p)) => {
                println!("{}", p.display());
            }
            Some(Err(e)) => {
                eprintln!("poncelet: screenshot failed: {e}");
                return ExitCode::FAILURE;
            }
            None => {
                eprintln!("poncelet: the window closed before the screenshot was taken");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}
