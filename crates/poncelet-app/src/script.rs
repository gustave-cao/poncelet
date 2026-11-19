//! UX scenario driver (`poncelet --script scenario.toml`).
//!
//! A scenario is a TOML list of `[[step]]` tables run in order. Each step injects real
//! egui input events (pointer, wheel, keys, text) through [`eframe::App::raw_input_hook`],
//! waits, captures the window or dumps a readable state of the interface (visible widgets
//! from the AccessKit tree produced by egui, mode, selection, feature tree, toasts, open
//! dialog). Reviewing agents use it to drive the real application under a virtual X
//! server without any external input tool. The driver only exists when `--script` is
//! given: without it, the application runs the bare [`Shell`].
//!
//! See `tools/README-scenarios.md` for the syntax.

// Conception : tout se passe dans le crochet d'entrée brute d'eframe, appelé au début de
// chaque image. À ce moment, l'état du shell et l'arbre d'accessibilité (capté à la fin
// de l'image précédente par un greffon egui) décrivent la même image : les libellés sont
// résolus et les vidages écrits sur un état cohérent. Une étape d'entrée est découpée en
// une suite d'images (déplacement, appui, relâchement…), suivie de deux images de
// stabilisation pour que l'étape suivante voie l'interface à jour.

use crate::workbench::PonceletWorkbench;
use egui::accesskit;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Vec2, pos2, vec2};
use gustave_shell::Shell;
use gustave_shell::doc_view;
use gustave_widgets::tree::{NodeState, TreeNode};
use serde::Deserialize;
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Outcome of a scenario, read by `main` once the event loop has returned: `None` if the
/// window closed before the end of the script.
pub type ScriptOutcome = Arc<Mutex<Option<Result<(), String>>>>;

/// Frames rendered before the first step (layout, fonts and first tree settle).
const WARMUP_FRAMES: u64 = 10;
/// Settling frames appended to every input step.
const SETTLE_FRAMES: u32 = 2;
/// Default time limit of `wait_idle` and of a capture, in seconds.
const DEFAULT_TIMEOUT: f64 = 60.0;

// ---------------------------------------------------------------------------------------
// Syntaxe TOML.

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScenarioFile {
    #[serde(default)]
    step: Vec<StepSpec>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct StepSpec {
    #[serde(rename = "move")]
    move_to: Option<[f32; 2]>,
    click: Option<[f32; 2]>,
    double_click: Option<[f32; 2]>,
    drag: Option<DragSpec>,
    scroll: Option<ScrollSpec>,
    key: Option<String>,
    text: Option<String>,
    click_label: Option<String>,
    double_click_label: Option<String>,
    hover_label: Option<String>,
    wait_frames: Option<u32>,
    wait_idle: Option<bool>,
    capture: Option<PathBuf>,
    dump: Option<PathBuf>,
    /// Asks the window to close, as its close button (revue doc 19, P-3).
    close_window: Option<bool>,
    /// From this step on, a part opened by « Ouvrir la pièce » is opened in this window
    /// instead of a new process the driver cannot reach (revue doc 19, P-19); `false`
    /// stops following.
    follow_parts: Option<bool>,
    // Options.
    button: Option<String>,
    mods: Option<Vec<String>>,
    nth: Option<usize>,
    role: Option<String>,
    /// Label targets: exact name only (ignoring case), no substring nor tooltip match
    /// (revue doc 19, P-11).
    exact: Option<bool>,
    timeout: Option<f64>,
    /// Free text, ignored (documents the scenario).
    #[allow(dead_code)]
    comment: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DragSpec {
    from: [f32; 2],
    to: [f32; 2],
    button: Option<String>,
    steps: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScrollSpec {
    at: [f32; 2],
    delta: [f32; 2],
}

/// Where a pointer action happens.
#[derive(Debug, Clone, PartialEq)]
enum Target {
    /// Position in points.
    At(Pos2),
    /// Centre of the widget whose accessible name matches.
    Label {
        text: String,
        nth: usize,
        role: Option<String>,
        /// Exact name only (P-11).
        exact: bool,
    },
}

/// What a step does.
#[derive(Debug, Clone, PartialEq)]
enum Action {
    Move(Target),
    Click {
        target: Target,
        button: PointerButton,
        count: u8,
    },
    Drag {
        from: Pos2,
        to: Pos2,
        button: PointerButton,
        steps: u32,
    },
    Scroll {
        at: Pos2,
        delta: Vec2,
    },
    Key(Key),
    Text(String),
    WaitFrames(u32),
    WaitIdle(Duration),
    Capture(PathBuf),
    Dump(PathBuf),
    CloseWindow,
    FollowParts(bool),
}

/// A parsed step.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// 1-based number of the step in the file.
    number: usize,
    action: Action,
    mods: Modifiers,
}

impl Step {
    fn describe(&self) -> String {
        match &self.action {
            Action::Move(t) => format!("move {}", target_text(t)),
            Action::Click { target, count, .. } if *count == 2 => {
                format!("double_click {}", target_text(target))
            }
            Action::Click { target, .. } => format!("click {}", target_text(target)),
            Action::Drag { from, to, .. } => format!("drag {from:?} -> {to:?}"),
            Action::Scroll { at, delta } => format!("scroll {delta:?} at {at:?}"),
            Action::Key(k) => format!("key {}", k.name()),
            Action::Text(t) => format!("text {t:?}"),
            Action::WaitFrames(n) => format!("wait_frames {n}"),
            Action::WaitIdle(_) => "wait_idle".into(),
            Action::Capture(p) => format!("capture {}", p.display()),
            Action::Dump(p) => format!("dump {}", p.display()),
            Action::CloseWindow => "close_window".into(),
            Action::FollowParts(on) => format!("follow_parts {on}"),
        }
    }
}

fn target_text(t: &Target) -> String {
    match t {
        Target::At(p) => format!("[{}, {}]", p.x, p.y),
        Target::Label {
            text,
            nth,
            role,
            exact,
        } => {
            let mut s = format!("label {text:?}");
            if *nth > 0 {
                let _ = write!(s, " nth={nth}");
            }
            if let Some(r) = role {
                let _ = write!(s, " role={r}");
            }
            if *exact {
                s.push_str(" exact");
            }
            s
        }
    }
}

fn parse_button(name: Option<&str>) -> Result<PointerButton, String> {
    Ok(match name.unwrap_or("left") {
        "left" | "primary" => PointerButton::Primary,
        "right" | "secondary" => PointerButton::Secondary,
        "middle" => PointerButton::Middle,
        other => return Err(format!("unknown button `{other}` (left, right, middle)")),
    })
}

fn parse_mods(names: Option<&[String]>) -> Result<Modifiers, String> {
    let mut m = Modifiers::NONE;
    for n in names.unwrap_or_default() {
        match n.to_ascii_lowercase().as_str() {
            // Sous Linux, « commande » est Ctrl : les raccourcis de l'application sont
            // déclarés avec `Modifiers::COMMAND`.
            "ctrl" | "control" | "cmd" | "command" => {
                m.ctrl = true;
                m.command = true;
            }
            "shift" => m.shift = true,
            "alt" => m.alt = true,
            other => return Err(format!("unknown modifier `{other}` (ctrl, shift, alt)")),
        }
    }
    Ok(m)
}

pub(crate) fn parse_key(name: &str) -> Result<Key, String> {
    let n = name.trim();
    let alias = match n.to_ascii_lowercase().as_str() {
        "esc" | "escape" | "echap" | "échap" => Some(Key::Escape),
        "enter" | "return" | "entree" | "entrée" => Some(Key::Enter),
        "del" | "delete" | "suppr" => Some(Key::Delete),
        "tab" => Some(Key::Tab),
        "space" => Some(Key::Space),
        "backspace" => Some(Key::Backspace),
        _ => None,
    };
    if let Some(k) = alias {
        return Ok(k);
    }
    // Pavé numérique : `Num0`…`Num9` comme annoncé dans README-scenarios.md (P-13).
    if let Some(d) = n
        .strip_prefix("Num")
        .or_else(|| n.strip_prefix("num"))
        .filter(|d| d.len() == 1 && d.chars().all(|c| c.is_ascii_digit()))
    {
        return Key::from_name(d).ok_or_else(|| format!("unknown key `{n}`"));
    }
    Key::from_name(n)
        .or_else(|| Key::from_name(&n.to_ascii_uppercase()))
        .ok_or_else(|| {
            format!("unknown key `{n}` (egui key names: A, Enter, Escape, F2, ArrowUp…)")
        })
}

fn pos(p: [f32; 2]) -> Pos2 {
    pos2(p[0], p[1])
}

impl StepSpec {
    /// Is the step empty (no action, no option; a `comment` alone is allowed)? An empty
    /// `[[step]]` (left at the end of a file, or used as a section title with a comment)
    /// is skipped instead of failing the scenario (revue doc 19, P-14).
    fn is_empty(&self) -> bool {
        let StepSpec {
            move_to,
            click,
            double_click,
            drag,
            scroll,
            key,
            text,
            click_label,
            double_click_label,
            hover_label,
            wait_frames,
            wait_idle,
            capture,
            dump,
            close_window,
            follow_parts,
            button,
            mods,
            nth,
            role,
            exact,
            timeout,
            comment: _,
        } = self;
        move_to.is_none()
            && click.is_none()
            && double_click.is_none()
            && drag.is_none()
            && scroll.is_none()
            && key.is_none()
            && text.is_none()
            && click_label.is_none()
            && double_click_label.is_none()
            && hover_label.is_none()
            && wait_frames.is_none()
            && wait_idle.is_none()
            && capture.is_none()
            && dump.is_none()
            && close_window.is_none()
            && follow_parts.is_none()
            && button.is_none()
            && mods.is_none()
            && nth.is_none()
            && role.is_none()
            && exact.is_none()
            && timeout.is_none()
    }

    fn into_step(self, number: usize) -> Result<Step, String> {
        let mods = parse_mods(self.mods.as_deref())?;
        let button = parse_button(self.button.as_deref())?;
        let label = |text: String| Target::Label {
            text,
            nth: self.nth.unwrap_or(0),
            role: self.role.clone(),
            exact: self.exact == Some(true),
        };
        let timeout = Duration::from_secs_f64(self.timeout.unwrap_or(DEFAULT_TIMEOUT).max(0.1));
        let mut actions = Vec::new();
        if let Some(p) = self.move_to {
            actions.push(Action::Move(Target::At(pos(p))));
        }
        if let Some(p) = self.click {
            actions.push(Action::Click {
                target: Target::At(pos(p)),
                button,
                count: 1,
            });
        }
        if let Some(p) = self.double_click {
            actions.push(Action::Click {
                target: Target::At(pos(p)),
                button,
                count: 2,
            });
        }
        if let Some(d) = self.drag {
            actions.push(Action::Drag {
                from: pos(d.from),
                to: pos(d.to),
                button: parse_button(d.button.as_deref().or(self.button.as_deref()))?,
                steps: d.steps.unwrap_or(10).clamp(1, 1000),
            });
        }
        if let Some(s) = self.scroll {
            actions.push(Action::Scroll {
                at: pos(s.at),
                delta: vec2(s.delta[0], s.delta[1]),
            });
        }
        if let Some(k) = &self.key {
            actions.push(Action::Key(parse_key(k)?));
        }
        if let Some(t) = self.text.clone() {
            actions.push(Action::Text(t));
        }
        if let Some(t) = self.click_label.clone() {
            actions.push(Action::Click {
                target: label(t),
                button,
                count: 1,
            });
        }
        if let Some(t) = self.double_click_label.clone() {
            actions.push(Action::Click {
                target: label(t),
                button,
                count: 2,
            });
        }
        if let Some(t) = self.hover_label.clone() {
            actions.push(Action::Move(label(t)));
        }
        if let Some(n) = self.wait_frames {
            actions.push(Action::WaitFrames(n));
        }
        if self.wait_idle == Some(true) {
            actions.push(Action::WaitIdle(timeout));
        }
        if let Some(p) = self.capture {
            actions.push(Action::Capture(p));
        }
        if let Some(p) = self.dump {
            actions.push(Action::Dump(p));
        }
        if self.close_window == Some(true) {
            actions.push(Action::CloseWindow);
        }
        if let Some(on) = self.follow_parts {
            actions.push(Action::FollowParts(on));
        }
        match actions.len() {
            1 => Ok(Step {
                number,
                action: actions.remove(0),
                mods,
            }),
            0 => Err(
                "no action (move, click, double_click, drag, scroll, key, text, \
                      click_label, double_click_label, hover_label, wait_frames, wait_idle, \
                      capture, dump, close_window, follow_parts)"
                    .into(),
            ),
            _ => Err("several actions in one step: use one [[step]] per action".into()),
        }
    }
}

/// Parses a scenario (TOML text).
pub fn parse(text: &str) -> Result<Vec<Step>, String> {
    let file: ScenarioFile = toml::from_str(text).map_err(|e| e.to_string())?;
    // Étapes vides ignorées (P-14) ; les numéros restent ceux du fichier.
    let steps = file
        .step
        .into_iter()
        .enumerate()
        .filter(|(_, s)| !s.is_empty())
        .map(|(i, s)| {
            s.into_step(i + 1)
                .map_err(|e| format!("step {}: {e}", i + 1))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if steps.is_empty() {
        return Err("the scenario has no [[step]] with an action".into());
    }
    Ok(steps)
}

/// Reads and parses a scenario file.
pub fn load(path: &Path) -> Result<Vec<Step>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

// ---------------------------------------------------------------------------------------
// Arbre d'accessibilité.

/// Latest AccessKit tree produced by egui (full update at every frame).
type SharedTree = Arc<Mutex<Option<accesskit::TreeUpdate>>>;

/// egui plugin keeping a copy of the AccessKit tree of every frame.
struct TreeTap(SharedTree);

impl egui::plugin::Plugin for TreeTap {
    fn debug_name(&self) -> &'static str {
        "poncelet.script"
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        if let Some(update) = &output.platform_output.accesskit_update
            && let Ok(mut t) = self.0.lock()
        {
            *t = Some(update.clone());
        }
    }
}

/// A visible widget of the AccessKit tree.
#[derive(Debug, Clone, PartialEq)]
struct Widget {
    role: String,
    /// First line of the accessible name (the visible label).
    name: String,
    /// Following lines of the accessible name (tooltip text of the tool bar), joined.
    tip: Option<String>,
    value: Option<String>,
    rect: egui::Rect,
    disabled: bool,
    toggled: Option<bool>,
    focused: bool,
    /// Inside a floating container (window, popup, menu) drawn over the panels: searched
    /// first by label targets (revue doc 19, P-11).
    floating: bool,
}

impl Widget {
    fn line(&self, index: usize, screen: egui::Rect) -> String {
        let r = self.rect;
        let c = r.center();
        let mut s = format!(
            "#{index:<3} {:<14} {:?} rect=[{:.0}, {:.0}, {:.0}, {:.0}] center=[{:.0}, {:.0}]",
            self.role,
            self.name,
            r.min.x,
            r.min.y,
            r.width(),
            r.height(),
            c.x,
            c.y
        );
        if let Some(t) = &self.tip {
            let _ = write!(s, " tip={t:?}");
        }
        if let Some(v) = &self.value {
            let _ = write!(s, " value={v:?}");
        }
        if let Some(t) = self.toggled {
            let _ = write!(s, " checked={t}");
        }
        if self.disabled {
            s.push_str(" DISABLED");
        }
        if self.focused {
            s.push_str(" FOCUSED");
        }
        if self.floating {
            s.push_str(" FLOATING");
        }
        if !screen.contains(c) {
            s.push_str(" OFFSCREEN");
        }
        s
    }
}

/// Flattens the tree in depth-first order, keeping the named widgets with bounds.
fn widgets(update: &accesskit::TreeUpdate) -> Vec<Widget> {
    let nodes: std::collections::HashMap<accesskit::NodeId, &accesskit::Node> =
        update.nodes.iter().map(|(id, n)| (*id, n)).collect();
    let Some(root) = update
        .tree
        .as_ref()
        .map(|t| t.root)
        .or_else(|| update.nodes.first().map(|(id, _)| *id))
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    // Parcours en profondeur depuis la racine, puis depuis les nœuds non rattachés.
    let starts = std::iter::once(root).chain(update.nodes.iter().map(|(id, _)| *id));
    let mut stack = Vec::new();
    for start in starts {
        stack.push((start, false));
        while let Some((id, floating)) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(node) = nodes.get(&id) else {
                continue;
            };
            // Fenêtre, fenêtre surgissante ou menu (sauf la fenêtre racine) : ses enfants
            // sont dessinés par-dessus les panneaux (P-11).
            let opens_float = id != root
                && matches!(
                    node.role(),
                    accesskit::Role::Window
                        | accesskit::Role::Dialog
                        | accesskit::Role::AlertDialog
                        | accesskit::Role::Menu
                        | accesskit::Role::MenuListPopup
                );
            let inner = floating || opens_float;
            stack.extend(node.children().iter().rev().map(|c| (*c, inner)));
            // Les fragments de texte répètent le libellé de leur parent.
            if node.is_hidden() || node.role() == accesskit::Role::TextRun {
                continue;
            }
            let Some(b) = node.bounds() else {
                continue;
            };
            let label = node.label().filter(|l| !l.trim().is_empty());
            let value = node.value().filter(|v| !v.trim().is_empty());
            let name = label
                .or(value)
                .or_else(|| node.description())
                .or_else(|| node.tooltip())
                .or_else(|| node.placeholder())
                .map(|s| s.trim().to_string());
            let Some(full) = name.filter(|n| !n.is_empty()) else {
                continue;
            };
            let mut lines = full.lines().map(str::trim).filter(|l| !l.is_empty());
            let name = lines.next().unwrap_or_default().to_string();
            let tip: Vec<&str> = lines.collect();
            // Infobulle : suite du nom (barre d'outils) ou description distincte du nom.
            let tip = (!tip.is_empty()).then(|| tip.join(" | ")).or_else(|| {
                node.description()
                    .map(|d| d.lines().map(str::trim).collect::<Vec<_>>().join(" | "))
                    .map(|d| match d.strip_prefix(&format!("{name} | ")) {
                        Some(rest) => rest.to_string(),
                        None => d,
                    })
                    .filter(|d| !d.is_empty() && *d != name && full != *d)
            });
            // La valeur n'est répétée que si elle diffère du nom (champs de saisie).
            let value = value
                .map(|v| v.trim().to_string())
                .filter(|v| *v != full)
                .or_else(|| node.numeric_value().map(|v| format!("{v}")));
            out.push(Widget {
                role: format!("{:?}", node.role()),
                name,
                tip,
                value,
                rect: egui::Rect::from_min_max(
                    pos2(b.x0 as f32, b.y0 as f32),
                    pos2(b.x1 as f32, b.y1 as f32),
                ),
                disabled: node.is_disabled(),
                toggled: node.toggled().map(|t| t != accesskit::Toggled::False),
                focused: update.focus == id,
                floating,
            });
        }
    }
    out
}

/// Finds the widget a label target designates. Exact name (first line of the accessible
/// name) first, then the same name ignoring case, then names containing the text, then
/// tooltip texts containing it (both ignoring case). The last two tiers skip widgets of
/// role `Unknown` (rows without a role of their own), and are skipped with `exact`.
/// Within a tier, widgets of floating containers (windows, popups, menus) come first: they
/// are drawn over the panels (revue doc 19, P-11).
fn find<'a>(
    list: &'a [Widget],
    text: &str,
    nth: usize,
    role: Option<&str>,
    exact: bool,
    screen: egui::Rect,
) -> Result<&'a Widget, String> {
    let wanted = text.trim();
    let lower = wanted.to_lowercase();
    let usable: Vec<&Widget> = list
        .iter()
        .filter(|w| screen.contains(w.rect.center()))
        .filter(|w| role.is_none_or(|r| w.role.eq_ignore_ascii_case(r)))
        .collect();
    let matches = |w: &Widget, tier: u8| match tier {
        0 => w.name == wanted,
        1 => w.name.to_lowercase() == lower,
        _ if w.role == "Unknown" => false,
        2 => w.name.to_lowercase().contains(&lower),
        _ => w
            .tip
            .as_ref()
            .is_some_and(|t| t.to_lowercase().contains(&lower)),
    };
    let tiers = if exact { 2 } else { 4 };
    for tier in 0..tiers {
        let mut hits: Vec<&Widget> = usable
            .iter()
            .copied()
            .filter(|w| matches(w, tier))
            .collect();
        // Tri stable : l'ordre du parcours est gardé dans chaque groupe.
        hits.sort_by_key(|w| !w.floating);
        if hits.is_empty() {
            continue;
        }
        return hits.get(nth).copied().ok_or_else(|| {
            format!(
                "label {wanted:?}: only {} match(es), nth = {nth} is out of range",
                hits.len()
            )
        });
    }
    // Suggestions : les noms qui partagent un mot avec la recherche.
    let words: Vec<String> = lower.split_whitespace().map(str::to_string).collect();
    let mut close: Vec<String> = list
        .iter()
        .filter(|w| {
            let n = w.name.to_lowercase();
            words.iter().any(|x| x.len() > 2 && n.contains(x.as_str()))
        })
        .map(|w| format!("{:?} ({})", w.name, w.role))
        .collect();
    close.dedup();
    close.truncate(10);
    Err(if close.is_empty() {
        format!(
            "label {wanted:?} not found among {} visible widgets (make a `dump` step to list them)",
            usable.len()
        )
    } else {
        format!(
            "label {wanted:?} not found; close names: {}",
            close.join(", ")
        )
    })
}

// ---------------------------------------------------------------------------------------
// Exécution.

/// One frame of work of the driver.
#[derive(Debug)]
enum Op {
    /// Events injected in one frame, with the held modifiers.
    Input(Vec<Event>, Modifiers),
    /// Frames to let pass.
    Wait(u32),
    /// Waits until the document worker, the dialog preview and the workbench commands are
    /// idle (three idle frames in a row).
    Idle {
        deadline: Instant,
        stable: u32,
    },
    Capture {
        path: PathBuf,
        deadline: Instant,
    },
    Dump(PathBuf),
    /// Close request of the window (its close button).
    Close,
    /// Starts (`true`) or stops following the parts opened from an assembly (P-19).
    Follow(bool),
}

/// State of a requested capture.
type CaptureSlot = Arc<Mutex<Option<Result<(), String>>>>;

/// The scenario driver.
struct Driver {
    steps: Vec<Step>,
    next: usize,
    current: Option<usize>,
    queue: VecDeque<Op>,
    tree: SharedTree,
    pointer: Pos2,
    /// Modifiers currently held (sent as `ModifiersChanged`).
    held: Modifiers,
    frame: u64,
    screen: egui::Rect,
    pixels_per_point: f32,
    /// Capture to request in the next `ui` pass, and its outcome.
    capture_request: Option<PathBuf>,
    capture: Option<CaptureSlot>,
    outcome: ScriptOutcome,
    finished: bool,
    /// Parts opened by « Ouvrir la pièce » are opened in this window (P-19): number of
    /// opened parts already handled.
    follow_parts: Option<usize>,
}

impl Driver {
    fn fail(&mut self, msg: String) {
        let step = self
            .current
            .and_then(|i| self.steps.get(i))
            .map(|s| format!("step {} ({})", s.number, s.describe()))
            .unwrap_or_else(|| "scenario".into());
        let msg = format!("{step}: {msg}");
        if let Ok(mut o) = self.outcome.lock() {
            *o = Some(Err(msg));
        }
        self.queue.clear();
        self.finished = true;
    }

    fn succeed(&mut self) {
        if let Ok(mut o) = self.outcome.lock() {
            *o = Some(Ok(()));
        }
        self.finished = true;
    }

    fn widgets(&self) -> Vec<Widget> {
        self.tree
            .lock()
            .ok()
            .and_then(|t| t.as_ref().map(widgets))
            .unwrap_or_default()
    }

    fn resolve(&self, target: &Target) -> Result<Pos2, String> {
        match target {
            Target::At(p) => Ok(*p),
            Target::Label {
                text,
                nth,
                role,
                exact,
            } => {
                let list = self.widgets();
                let w = find(&list, text, *nth, role.as_deref(), *exact, self.screen)?;
                if w.disabled {
                    eprintln!(
                        "poncelet: script: warning: {:?} ({}) is disabled",
                        w.name, w.role
                    );
                }
                Ok(w.rect.center())
            }
        }
    }

    /// Expands a step into frames of work.
    fn expand(&mut self, step: &Step) -> Result<(), String> {
        let m = step.mods;
        let mut q = VecDeque::new();
        let button_ev = |pos, button, pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: m,
        };
        let mut input = true;
        match &step.action {
            Action::Move(t) => {
                let p = self.resolve(t)?;
                q.push_back(Op::Input(vec![Event::PointerMoved(p)], m));
                self.pointer = p;
            }
            Action::Click {
                target,
                button,
                count,
            } => {
                let p = self.resolve(target)?;
                q.push_back(Op::Input(vec![Event::PointerMoved(p)], m));
                for _ in 0..*count {
                    q.push_back(Op::Input(vec![button_ev(p, *button, true)], m));
                    q.push_back(Op::Input(vec![button_ev(p, *button, false)], m));
                }
                self.pointer = p;
            }
            Action::Drag {
                from,
                to,
                button,
                steps,
            } => {
                q.push_back(Op::Input(vec![Event::PointerMoved(*from)], m));
                q.push_back(Op::Input(vec![button_ev(*from, *button, true)], m));
                for i in 1..=*steps {
                    let p = from.lerp(*to, i as f32 / *steps as f32);
                    q.push_back(Op::Input(vec![Event::PointerMoved(p)], m));
                }
                q.push_back(Op::Input(vec![button_ev(*to, *button, false)], m));
                self.pointer = *to;
            }
            Action::Scroll { at, delta } => {
                q.push_back(Op::Input(vec![Event::PointerMoved(*at)], m));
                q.push_back(Op::Input(
                    vec![Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: *delta,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: m,
                    }],
                    m,
                ));
                self.pointer = *at;
            }
            Action::Key(key) => {
                let ev = |pressed| Event::Key {
                    key: *key,
                    physical_key: Some(*key),
                    pressed,
                    repeat: false,
                    modifiers: m,
                };
                q.push_back(Op::Input(vec![ev(true)], m));
                q.push_back(Op::Input(vec![ev(false)], m));
            }
            Action::Text(t) => q.push_back(Op::Input(vec![Event::Text(t.clone())], m)),
            Action::WaitFrames(n) => {
                q.push_back(Op::Wait(*n));
                input = false;
            }
            Action::WaitIdle(timeout) => {
                q.push_back(Op::Idle {
                    deadline: Instant::now() + *timeout,
                    stable: 0,
                });
                input = false;
            }
            Action::Capture(path) => {
                q.push_back(Op::Capture {
                    path: path.clone(),
                    deadline: Instant::now() + Duration::from_secs_f64(DEFAULT_TIMEOUT),
                });
                input = false;
            }
            Action::CloseWindow => q.push_back(Op::Close),
            Action::FollowParts(on) => {
                q.push_back(Op::Follow(*on));
                input = false;
            }
            Action::Dump(path) => {
                q.push_back(Op::Dump(path.clone()));
                input = false;
            }
        }
        if input {
            if m != Modifiers::NONE {
                // Relâche les modificateurs avant l'étape suivante.
                q.push_back(Op::Input(Vec::new(), Modifiers::NONE));
            }
            q.push_back(Op::Wait(SETTLE_FRAMES));
        }
        self.queue.append(&mut q);
        Ok(())
    }

    /// Start of a frame: injects the events of the current step.
    fn on_input(
        &mut self,
        ctx: &egui::Context,
        raw: &mut egui::RawInput,
        shell: &Shell<PonceletWorkbench>,
    ) {
        ctx.enable_accesskit();
        ctx.request_repaint();
        self.frame += 1;
        if let Some(r) = raw.screen_rect {
            self.screen = r;
        }
        self.pixels_per_point = ctx.pixels_per_point();
        if self.finished || self.frame <= WARMUP_FRAMES {
            return;
        }
        // Le serveur X virtuel n'a pas de gestionnaire de fenêtres : la fenêtre est réputée
        // active, sinon egui ignorerait le clavier.
        raw.focused = true;
        loop {
            if self.queue.is_empty() {
                if self.next >= self.steps.len() {
                    self.succeed();
                    return;
                }
                self.current = Some(self.next);
                let step = self.steps[self.next].clone();
                self.next += 1;
                if let Err(e) = self.expand(&step) {
                    self.fail(e);
                    return;
                }
            }
            let Some(op) = self.queue.front_mut() else {
                continue;
            };
            match op {
                Op::Input(events, mods) => {
                    if *mods != self.held {
                        raw.events.push(Event::ModifiersChanged(*mods));
                        self.held = *mods;
                    }
                    raw.events.append(events);
                    self.queue.pop_front();
                    return;
                }
                Op::Wait(n) => {
                    if *n == 0 {
                        self.queue.pop_front();
                        continue;
                    }
                    *n -= 1;
                    return;
                }
                Op::Idle { deadline, stable } => {
                    if is_idle(shell) {
                        *stable += 1;
                        if *stable >= 3 {
                            self.queue.pop_front();
                            continue;
                        }
                    } else {
                        *stable = 0;
                        if Instant::now() > *deadline {
                            self.fail("the application is still busy (timeout)".into());
                        }
                    }
                    return;
                }
                Op::Capture { path, deadline } => {
                    let path = path.clone();
                    let deadline = *deadline;
                    let done = self
                        .capture
                        .as_ref()
                        .and_then(|slot| slot.lock().ok().and_then(|mut s| s.take()));
                    match done {
                        Some(Ok(())) => {
                            self.capture = None;
                            self.queue.pop_front();
                            continue;
                        }
                        Some(Err(e)) => {
                            self.capture = None;
                            self.fail(format!("capture failed: {e}"));
                            return;
                        }
                        None => {
                            if self.capture.is_none() && self.capture_request.is_none() {
                                self.capture_request = Some(path);
                            } else if Instant::now() > deadline {
                                self.fail("capture timed out".into());
                            }
                            return;
                        }
                    }
                }
                Op::Dump(path) => {
                    let path = path.clone();
                    let text = self.dump_text(shell);
                    if let Err(e) = write_file(&path, &text) {
                        self.fail(format!("{}: {e}", path.display()));
                        return;
                    }
                    self.queue.pop_front();
                }
                Op::Follow(on) => {
                    let on = *on;
                    self.follow_parts = on.then(|| shell.workbench().opened_parts().len());
                    self.queue.pop_front();
                }
                Op::Close => {
                    // Comme la croix : la coquille annule la fermeture et pose la question
                    // quand le document est modifié ; sinon la fenêtre se ferme (fin du
                    // scénario avant son terme).
                    raw.viewports
                        .entry(egui::ViewportId::ROOT)
                        .or_default()
                        .events
                        .push(egui::ViewportEvent::Close);
                    self.queue.pop_front();
                    return;
                }
            }
        }
    }

    /// After the shell's frame: requests the capture, closes the window at the end.
    fn on_ui(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.capture_request.take() {
            let slot: CaptureSlot = Arc::default();
            let out = slot.clone();
            let ctx2 = ctx.clone();
            ctx.request_screenshot(move |image| {
                let res = gustave_shell::screenshot::save_png(&image, &path);
                if let Ok(mut o) = out.lock() {
                    *o = Some(res);
                }
                ctx2.request_repaint();
            });
            self.capture = Some(slot);
        }
        if self.finished {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Readable state of the interface.
    fn dump_text(&self, shell: &Shell<PonceletWorkbench>) -> String {
        use gustave_shell::Workbench as _;
        let mut s = String::new();
        let step = self
            .current
            .and_then(|i| self.steps.get(i))
            .map_or(0, |s| s.number);
        let _ = writeln!(
            s,
            "# Poncelet: interface state (step {step}, frame {})",
            self.frame
        );
        let _ = writeln!(
            s,
            "window: {:.0}x{:.0} points, pixels_per_point={}, pointer=[{:.0}, {:.0}]",
            self.screen.width(),
            self.screen.height(),
            self.pixels_per_point,
            self.pointer.x,
            self.pointer.y
        );
        let wb = shell.workbench();
        let _ = writeln!(
            s,
            "mode: {} ({})",
            wb.toolbar_context().unwrap_or("?"),
            wb.mode_label().map_or("", |m| m.text())
        );
        let _ = writeln!(s, "active_tool: {}", shell.active_tool().unwrap_or("none"));
        let host = shell.host();
        let _ = writeln!(
            s,
            "document: {}{} revision={} busy={}",
            host.display_name("(untitled)"),
            if host.is_modified() {
                " (modified)"
            } else {
                ""
            },
            host.revision(),
            host.is_busy()
        );
        let doc = host.doc();
        let sel = shell.selection();
        match doc_view::selected_object(doc, sel) {
            Some(o) => {
                let _ = writeln!(
                    s,
                    "selection: {} (id {}){}",
                    doc_view::object_label(doc, o, wb.presenter()),
                    o.id,
                    sel.entity
                        .map(|e| format!(", entity {e}"))
                        .unwrap_or_default()
                );
            }
            None => {
                let _ = writeln!(s, "selection: none");
            }
        }
        for line in wb.script_state() {
            let _ = writeln!(s, "{line}");
        }
        if shell.is_palette_open() {
            let _ = writeln!(s, "palette: open");
        }
        match shell.dialog() {
            Some(d) => {
                let _ = writeln!(
                    s,
                    "dialog: {} computing={} needs_confirmation={}",
                    d.op_id(),
                    d.is_computing(),
                    d.needs_confirmation()
                );
                let _ = writeln!(s, "dialog.params: {}", d.draft_params());
                if let Some(e) = d.preview_error() {
                    let _ = writeln!(s, "dialog.preview_error: {e}");
                }
                if let Some(c) = d.preview_changes() {
                    let _ = writeln!(s, "dialog.preview_changes: {}", c.join("; "));
                }
            }
            None => {
                let _ = writeln!(s, "dialog: none");
            }
        }
        let toasts = shell.toasts().items();
        let _ = writeln!(s, "\n## Toasts ({})", toasts.len());
        for t in toasts {
            let _ = writeln!(s, "- [{:?}] {}", t.kind, t.text);
        }
        let errors = host.errors();
        if !errors.is_empty() {
            let _ = writeln!(s, "\n## Recompute errors ({})", errors.len());
            for (a, b, c) in errors {
                let _ = writeln!(s, "- {a}: {b}: {c}");
            }
        }
        let _ = writeln!(s, "\n## Document tree");
        for n in doc_view::tree_nodes_with(doc, wb.presenter()) {
            tree_lines(&mut s, &n, 0);
        }
        let list = self.widgets();
        let _ = writeln!(
            s,
            "\n## Visible widgets ({}; coordinates in points, click at `center`)",
            list.len()
        );
        for (i, w) in list.iter().enumerate() {
            let _ = writeln!(s, "{}", w.line(i, self.screen));
        }
        s
    }
}

fn tree_lines(s: &mut String, n: &TreeNode, depth: usize) {
    let state = match &n.state {
        None | Some(NodeState::Ok) => String::new(),
        Some(NodeState::Dirty) => " [dirty]".into(),
        Some(NodeState::Error(e)) => format!(" [ERROR: {e}]"),
        Some(NodeState::Blocked(e)) => format!(" [blocked: {e}]"),
        Some(NodeState::Suppressed) => " [suppressed]".into(),
    };
    let detail = if n.detail.is_empty() {
        String::new()
    } else {
        format!(" — {}", n.detail)
    };
    let _ = writeln!(s, "{}- {}{detail}{state}", "  ".repeat(depth), n.label);
    for c in &n.children {
        tree_lines(s, c, depth + 1);
    }
}

fn is_idle(shell: &Shell<PonceletWorkbench>) -> bool {
    !shell.host().is_busy()
        && shell.dialog().is_none_or(|d| !d.is_computing())
        && shell.pending_commands().is_empty()
}

fn write_file(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, text)
}

/// The application driven by a scenario: the shell, with injected input.
pub struct ScriptedApp {
    shell: Shell<PonceletWorkbench>,
    driver: Driver,
}

impl ScriptedApp {
    /// Wraps `shell`; `outcome` receives the result of the scenario.
    pub fn new(
        ctx: &egui::Context,
        shell: Shell<PonceletWorkbench>,
        steps: Vec<Step>,
        outcome: ScriptOutcome,
    ) -> Self {
        let tree: SharedTree = Arc::default();
        ctx.add_plugin(TreeTap(tree.clone()));
        ctx.enable_accesskit();
        Self {
            shell,
            driver: Driver {
                steps,
                next: 0,
                current: None,
                queue: VecDeque::new(),
                tree,
                pointer: Pos2::ZERO,
                held: Modifiers::NONE,
                frame: 0,
                screen: egui::Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0)),
                pixels_per_point: 1.0,
                capture_request: None,
                capture: None,
                outcome,
                finished: false,
                follow_parts: None,
            },
        }
    }
}

impl eframe::App for ScriptedApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.driver.on_input(ctx, raw_input, &self.shell);
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.shell.logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.shell.ui(ui, frame);
        // « Ouvrir la pièce » suivi dans cette fenêtre (P-19) : la pièce remplace
        // l'assemblage, après la question des modifications s'il est modifié.
        if let Some(seen) = self.driver.follow_parts {
            let parts = self.shell.workbench().opened_parts();
            let now = parts.len();
            let next = (now > seen).then(|| parts.last().cloned()).flatten();
            self.driver.follow_parts = Some(now);
            if let Some(path) = next {
                self.shell
                    .guard_unsaved(ui.ctx(), gustave_shell::GuardedAction::Open(path));
            }
        }
        if self.driver.finished {
            // Fin du scénario : la fenêtre se ferme sans la question des modifications.
            self.shell.allow_close();
        }
        self.driver.on_ui(ui.ctx());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenarios_are_parsed() {
        let steps = parse(
            r#"
            [[step]]
            click = [10, 20]
            button = "right"
            mods = ["ctrl", "shift"]
            [[step]]
            click_label = "Esquisse"
            nth = 1
            [[step]]
            drag = { from = [0, 0], to = [10, 0], steps = 5 }
            [[step]]
            key = "esc"
            [[step]]
            text = "80"
            [[step]]
            wait_idle = true
            timeout = 5
            [[step]]
            capture = "a.png"
            comment = "first capture"
            [[step]]
            close_window = true
            [[step]]
            follow_parts = true
            "#,
        )
        .expect("valid");
        assert_eq!(steps.len(), 9);
        assert_eq!(steps[7].action, Action::CloseWindow);
        assert_eq!(steps[8].action, Action::FollowParts(true));
        assert_eq!(
            steps[0].action,
            Action::Click {
                target: Target::At(pos2(10.0, 20.0)),
                button: PointerButton::Secondary,
                count: 1
            }
        );
        assert!(steps[0].mods.ctrl && steps[0].mods.shift && !steps[0].mods.alt);
        assert_eq!(
            steps[1].action,
            Action::Click {
                target: Target::Label {
                    text: "Esquisse".into(),
                    nth: 1,
                    role: None,
                    exact: false,
                },
                button: PointerButton::Primary,
                count: 1
            }
        );
        assert_eq!(steps[3].action, Action::Key(Key::Escape));
        assert_eq!(steps[5].action, Action::WaitIdle(Duration::from_secs(5)));
        assert_eq!(steps[6].number, 7);
    }

    #[test]
    fn bad_scenarios_name_the_step() {
        let err = parse("[[step]]\nwait_frames = 1\n[[step]]\nclick = [1, 2]\nkey = \"A\"\n")
            .expect_err("two actions");
        assert!(err.starts_with("step 2:"), "{err}");
        assert!(parse("[[step]]\nkey = \"NoSuchKey\"\n").is_err());
        assert!(parse("[[step]]\nclick = [1, 2]\nbutton = \"fourth\"\n").is_err());
        assert!(parse("[[step]]\nclik = [1, 2]\n").is_err());
        assert!(parse("").is_err());
    }

    fn widget(role: &str, name: &str, x: f32) -> Widget {
        Widget {
            role: role.into(),
            name: name.into(),
            tip: None,
            value: None,
            rect: egui::Rect::from_min_size(pos2(x, 10.0), vec2(20.0, 20.0)),
            disabled: false,
            toggled: None,
            focused: false,
            floating: false,
        }
    }

    #[test]
    fn labels_prefer_exact_names() {
        let screen = egui::Rect::from_min_size(Pos2::ZERO, vec2(500.0, 500.0));
        let list = [
            widget("Button", "Nouvelle esquisse", 0.0),
            widget("Button", "Esquisse", 100.0),
            widget("Label", "esquisse", 200.0),
            widget("Button", "Esquisse", 900.0),
        ];
        let w = find(&list, "Esquisse", 0, None, false, screen).expect("found");
        assert_eq!(w.rect.min.x, 100.0);
        // Hors écran : ignoré, d'où une seule correspondance exacte.
        assert!(find(&list, "Esquisse", 1, None, false, screen).is_err());
        let w = find(&list, "esquisse", 0, Some("label"), false, screen).expect("found");
        assert_eq!(w.rect.min.x, 200.0);
        let w = find(&list, "nouvelle", 0, None, false, screen).expect("substring");
        assert_eq!(w.name, "Nouvelle esquisse");
        let err = find(&list, "Extrusion", 0, None, false, screen).expect_err("absent");
        assert!(err.contains("not found"), "{err}");
    }

    // P-11 : fenêtres flottantes d'abord, pas de correspondance partielle sur un rôle
    // `Unknown`, `exact = true`.
    #[test]
    fn labels_prefer_floating_windows_and_skip_unknown_roles() {
        let screen = egui::Rect::from_min_size(Pos2::ZERO, vec2(500.0, 500.0));
        let mut dialog = widget("Button", "Exporter", 300.0);
        dialog.floating = true;
        let list = [
            widget("Button", "Exporter", 0.0),
            dialog,
            widget("Unknown", "Profil (Esquisse)", 100.0),
            widget("Button", "Esquisse", 200.0),
        ];
        let w = find(&list, "Exporter", 0, None, false, screen).expect("found");
        assert_eq!(w.rect.min.x, 300.0, "the dialog button comes first");
        let w = find(&list, "Exporter", 1, None, false, screen).expect("found");
        assert_eq!(w.rect.min.x, 0.0, "then the ribbon one");
        // « Profil » : seule une ligne `Unknown` le contient : ignorée.
        assert!(find(&list, "Profil", 0, None, false, screen).is_err());
        // `exact` : pas de correspondance partielle.
        assert!(find(&list, "Export", 0, None, true, screen).is_err());
        let w = find(&list, "esquisse", 0, None, true, screen).expect("same name");
        assert_eq!(w.rect.min.x, 200.0);
        let steps = parse("[[step]]\nclick_label = \"Exporter\"\nexact = true\n").expect("valid");
        assert!(matches!(
            &steps[0].action,
            Action::Click {
                target: Target::Label { exact: true, .. },
                ..
            }
        ));
    }

    // P-14 : une étape vide (en fin de fichier, ou avec un commentaire seul) est ignorée ;
    // une option sans action reste une erreur.
    #[test]
    fn empty_steps_are_skipped() {
        let steps = parse("[[step]]\ncomment = \"Section\"\n[[step]]\nkey = \"A\"\n[[step]]\n")
            .expect("empty steps skipped");
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].number, 2, "numbers stay those of the file");
        let err = parse("[[step]]\nkey = \"A\"\n[[step]]\nmods = [\"ctrl\"]\n")
            .expect_err("option without action");
        assert!(err.starts_with("step 2:"), "{err}");
        assert!(parse("[[step]]\n").is_err(), "nothing to do");
    }
}
