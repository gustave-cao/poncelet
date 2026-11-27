//! Command-line arguments (kept dependency-free on purpose).

use gustave_design_tokens::ThemeKind;
use gustave_widgets::Lang;
use std::path::PathBuf;

/// Usage text.
pub const USAGE: &str = "\
Usage: poncelet [OPTIONS] [PATH]

Arguments:
  [PATH]                 .gustave file or .gustaveproj folder to open

Options:
  --demo                 open an in-memory demo document
  --demo-assembly        open a demo assembly (its parts are written to a temporary
                         folder)
  --screenshot <PNG>     render a few frames, save a PNG of the window and exit
  --script <TOML>        run a UX scenario (injected pointer/keyboard events, captures,
                         readable state dumps), then exit; see tools/README-scenarios.md
  --theme <THEME>        light | dark | high-contrast
  --lang <LANG>          fr | en
  --size <WxH>           window size in logical pixels (default 1280x800)
  --renderer <NAME>      wgpu | glow (default: wgpu when an adapter is found, else glow)
  --show <STATE>         open palette | palette:<query> | preferences | ai | ai:journal |
                         ai:confirm | ai:indicator | <operation id>
                         [<operation id>{json params}][!preview] | draw:<tool>:x,y;x,y;…
                         (documentation captures; draw: clicks every position in mm but
                         the last one, where the cursor rests: point|line|rectangle|circle|arc)
  --ribbon <TAB[/PAGE]>  ribbon tab (and page of its second row) shown at start-up, not
                         saved: model | jewelry | jewelry/stones | jewelry/settings |
                         jewelry/rings | jewelry/fabrication | inspect | tools…
                         (documentation captures; the sketch shows its own tab)
  -h, --help             print this help";

/// Parsed arguments.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Args {
    /// Document to open.
    pub path: Option<PathBuf>,
    /// Demo mode.
    pub demo: bool,
    /// Demo assembly.
    pub demo_assembly: bool,
    /// Screenshot output.
    pub screenshot: Option<PathBuf>,
    /// UX scenario to run (`--script`).
    pub script: Option<PathBuf>,
    /// Theme override.
    pub theme: Option<ThemeKind>,
    /// Language override.
    pub lang: Option<Lang>,
    /// Window size.
    pub size: Option<(f32, f32)>,
    /// Renderer override.
    pub renderer: Option<String>,
    /// Interface state to open (`palette`, `palette:<query>`, `preferences`, operation id).
    pub show: Option<String>,
    /// Ribbon tab or `tab/page` shown at start-up (`--ribbon`, ADR-0041, ADR-0042), not
    /// saved.
    pub ribbon: Option<String>,
    /// `--help`.
    pub help: bool,
}

fn parse_size(s: &str) -> Option<(f32, f32)> {
    let (w, h) = s.split_once(['x', 'X'])?;
    let (w, h) = (w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?);
    (w >= 200.0 && h >= 200.0 && w <= 16384.0 && h <= 16384.0).then_some((w, h))
}

impl Args {
    /// Parses arguments (without the program name).
    pub fn parse(it: impl IntoIterator<Item = String>) -> Result<Args, String> {
        let mut a = Args::default();
        let mut it = it.into_iter();
        while let Some(arg) = it.next() {
            let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} expects a value"));
            match arg.as_str() {
                "--demo" => a.demo = true,
                "--demo-assembly" => a.demo_assembly = true,
                "-h" | "--help" => a.help = true,
                "--screenshot" => a.screenshot = Some(PathBuf::from(value("--screenshot")?)),
                "--script" => a.script = Some(PathBuf::from(value("--script")?)),
                "--theme" => {
                    let v = value("--theme")?;
                    a.theme = Some(ThemeKind::from_id(&v).ok_or(format!("unknown theme `{v}`"))?);
                }
                "--lang" => {
                    let v = value("--lang")?;
                    a.lang = Some(Lang::from_id(&v).ok_or(format!("unknown language `{v}`"))?);
                }
                "--size" => {
                    let v = value("--size")?;
                    a.size =
                        Some(parse_size(&v).ok_or(format!("invalid size `{v}` (e.g. 1280x800)"))?);
                }
                "--show" => a.show = Some(value("--show")?),
                "--ribbon" => a.ribbon = Some(value("--ribbon")?),
                "--renderer" => {
                    let v = value("--renderer")?.to_ascii_lowercase();
                    if v != "wgpu" && v != "glow" {
                        return Err(format!("unknown renderer `{v}`"));
                    }
                    a.renderer = Some(v);
                }
                s if s.starts_with('-') => return Err(format!("unknown option `{s}`")),
                _ => {
                    if a.path.is_some() {
                        return Err("only one document path is accepted".into());
                    }
                    a.path = Some(PathBuf::from(arg));
                }
            }
        }
        if u8::from(a.demo) + u8::from(a.demo_assembly) + u8::from(a.path.is_some()) > 1 {
            return Err("--demo, --demo-assembly and PATH are mutually exclusive".into());
        }
        if a.script.is_some() && a.screenshot.is_some() {
            return Err(
                "--script and --screenshot are mutually exclusive (use a `capture` step)".into(),
            );
        }
        Ok(a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Args, String> {
        Args::parse(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn parses_screenshot_mode() {
        let a = p(&[
            "--screenshot",
            "out.png",
            "--theme",
            "dark",
            "--size",
            "1024x700",
            "--demo",
        ])
        .expect("ok");
        assert!(a.demo);
        assert_eq!(a.screenshot, Some(PathBuf::from("out.png")));
        assert_eq!(a.theme, Some(ThemeKind::Dark));
        assert_eq!(a.size, Some((1024.0, 700.0)));
        assert_eq!(
            p(&["--ribbon", "inspect"]).expect("ok").ribbon.as_deref(),
            Some("inspect")
        );
    }

    #[test]
    fn rejects_bad_input() {
        assert!(p(&["--theme", "pink"]).is_err());
        assert!(p(&["--size", "10x10"]).is_err());
        assert!(p(&["--screenshot"]).is_err());
        assert!(p(&["a.gustave", "b.gustave"]).is_err());
        assert!(p(&["--demo", "a.gustave"]).is_err());
        assert!(p(&["--wat"]).is_err());
        assert!(p(&["--script", "a.toml", "--screenshot", "b.png"]).is_err());
        assert_eq!(
            p(&["--demo", "--script", "a.toml"]).expect("ok").script,
            Some(PathBuf::from("a.toml"))
        );
        assert_eq!(
            p(&["doc.gustaveproj"]).expect("ok").path,
            Some(PathBuf::from("doc.gustaveproj"))
        );
    }
}
