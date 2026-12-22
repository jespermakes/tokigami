//! Hyprcut's agent panel (Jesper Makes fork): a dock tab beside Effects and Properties where you say
//! what you want done to the open film, and an agent on this computer does it. Ctrl+J or the robot
//! in the header opens and closes it.
//!
//! The editor holds no model and no key. It starts the agent program the user already has (any
//! row of the table in `hyprcut_agents.rs`, Claude Code by default; `HYPRCUT_AGENT` names another
//! Claude program) and hands it one plug: the editor's
//! own MCP server (`filmcraft-cli mcp --bridge`), which reaches this window through the control
//! port. The agent can run editor commands and read files, nothing else: no shell, no writing. Every change it
//! makes is an ordinary undo step.
//!
//! The agent's answer is read line by line as it works (`--output-format stream-json`), so the
//! panel shows each command as it runs.

use std::io::BufRead;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use egui::{Align2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use serde_json::{Value, json};

use crate::FilmcraftApp;
// The standing instructions live in the engine beside the film summary, so a test or a CLI session
// gets the same words (`hyprcut.agent.context`).
use filmcraft_engine::hyprcut_agent_context::BRIEF;

// the ready requests, kept in a file of their own; declared here so `lib.rs` stays untouched
#[path = "hyprcut_agent_presets.rs"]
mod presets;
// the agents the panel can start, one table
#[path = "hyprcut_agents.rs"]
pub mod agents;
// the window that connects an agent: let agents in, add Tokigami to the agent (agent setup)
#[path = "hyprcut_agent_connect.rs"]
pub mod connect;
// AG-06: the agent's proposal as ghosts on the timeline, until he accepts or rejects it
#[path = "hyprcut_ghost.rs"]
pub mod ghost;
use crate::hyprcut::Tokens;
pub use agents::{AGENTS, AgentSpec, codex_models_from};

/// The bar on top of the panel, with the robot and the agent's state.
const BAR_H: f32 = 38.0;
/// The request line and the keys under it.
const INPUT_H: f32 = 46.0;
const FOOT_H: f32 = 26.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    You(String),
    Agent(String),
    /// An editor command the agent ran.
    Did(String),
    Problem(String),
    /// More words of the agent's answer, which go on the end of its last line (an agent that
    /// streams its answer in pieces).
    More(String),
    /// A word from the panel itself (the agent or model was changed).
    Note(String),
}

struct Panel {
    /// Put the cursor in the request line on the next frame (the panel was just opened).
    focus: bool,
    /// When the running request started, for the clock in the bar.
    started: Option<std::time::Instant>,
    input: String,
    log: Vec<Line>,
    /// The folded runs of steps the user opened, by the index of their first line in `log`.
    open_steps: std::collections::HashSet<usize>,
    /// Lines the worker has read and the window has not taken yet.
    inbox: Arc<Mutex<Vec<Line>>>,
    running: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
    /// The agent's own conversation id, so a second request carries on the first.
    session: Arc<Mutex<Option<String>>>,
    /// Which agent program and model the next request uses (kept in the data folder).
    choice: Choice,
    /// Which agents were found on the PATH, by their place in [`AGENTS`]; a worker fills it.
    installed: Arc<Mutex<Vec<bool>>>,
    /// Each agent's own model list, by its place in [`AGENTS`]; None until it is known.
    models: Arc<Mutex<Vec<Option<Vec<String>>>>>,
    /// The agent whose install card is open in the panel (an agent that is not installed).
    card: Option<Agent>,
    /// An install or sign-in terminal was opened for this agent; a worker watches the PATH for it.
    waiting: Option<(Agent, std::time::Instant)>,
    /// The picker under the agent's name is open.
    menu: bool,
    /// Where the choice is kept.
    choice_file: Option<std::path::PathBuf>,
    /// An agent turn is open in the engine (AG-01): its edits are one undo step until it ends.
    turn: bool,
    /// Stop was pressed: the turn ends by taking its edits back.
    cancel: bool,
    /// The film the conversation is about (`document_epoch`); another film starts a new chat (AG-04).
    film: Option<u64>,
    /// AG-06: a turn ends as a proposal shown as ghosts, to accept or reject (kept with the choice).
    preview: bool,
}

/// An agent: a row of [`AGENTS`].
pub type Agent = &'static AgentSpec;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub agent: Agent,
    /// None: the agent's own default.
    pub model: Option<String>,
}

impl Choice {
    fn to_json(&self) -> Value {
        json!({"agent": self.agent.key, "model": self.model})
    }
    fn from_json(v: &Value) -> Choice {
        let agent = v["agent"].as_str().and_then(agents::find).unwrap_or_else(agents::default_agent);
        Choice { agent, model: v["model"].as_str().filter(|m| !m.is_empty()).map(str::to_string) }
    }
}

static PANEL: Mutex<Option<Panel>> = Mutex::new(None);
/// Set by the agent button in the header; `show` treats it like Ctrl+J on its next frame.
static TOGGLE: AtomicBool = AtomicBool::new(false);

/// The agent button's picture: a robot head with an antenna, ears and two eyes, as Omarchy's own bar
/// shows its agents. Drawn here on a 16 by 16 grid, no image file. The eyes are holes, so the head is
/// built around them.
pub fn paint_robot(painter: &egui::Painter, rect: Rect, color: egui::Color32) {
    let s = rect.width().min(rect.height()) / 16.0;
    let o = rect.center() - vec2(8.0 * s, 8.0 * s);
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(o + vec2(x0 * s, y0 * s), o + vec2(x1 * s, y1 * s));
    let round = egui::CornerRadius::same((2.0 * s).round().clamp(0.0, 255.0) as u8);
    let top = egui::CornerRadius { sw: 0, se: 0, ..round };
    let bottom = egui::CornerRadius { nw: 0, ne: 0, ..round };
    painter.circle_filled(o + vec2(8.0 * s, 1.6 * s), 1.3 * s, color); // antenna tip
    painter.rect_filled(r(7.4, 2.5, 8.6, 4.5), 0.0, color); // antenna
    painter.rect_filled(r(2.5, 4.5, 13.5, 7.0), top, color);
    for (x0, x1) in [(2.5, 4.8), (6.8, 9.2), (11.2, 13.5)] {
        painter.rect_filled(r(x0, 7.0, x1, 9.6), 0.0, color); // between and beside the eyes
    }
    painter.rect_filled(r(2.5, 9.6, 13.5, 13.5), bottom, color);
    painter.rect_filled(r(0.6, 7.2, 2.5, 10.8), 0.0, color); // ears
    painter.rect_filled(r(13.5, 7.2, 15.4, 10.8), 0.0, color);
}

/// The robot head as a framework glyph, so the header's icon button draws it in its own ink.
#[derive(craft::ui::contract::MemoProps)]
struct RobotGlyph;

static ROBOT: RobotGlyph = RobotGlyph;

impl craft::ui::primitives::Glyph for RobotGlyph {
    fn paint(&self, painter: &egui::Painter, _: &craft::ui::style::UiTokens, rect: Rect, color: egui::Color32, _: bool) {
        paint_robot(painter, rect, color);
    }
}

/// What the header's bell slot shows: stock's bell, or Hyprcut's agent button.
/// The header's bell slot (since the 16 Dec merge the header is the framework's buttons): with the
/// skin on, the agent button takes the bell's place and opens or closes this panel as Ctrl+J does.
/// Returns false with the skin off: the caller draws the bell.
pub fn header_button(app: &mut FilmcraftApp, ui: &mut egui::Ui) -> bool {
    use craft::ui::contract::{Props as _, Show as _};
    if !crate::hyprcut::enabled() {
        return false;
    }
    let _ = app;
    let button = craft::ui::buttons::IconButton::new(craft::ui::primitives::IconSpec::glyph(&ROBOT))
        .label(tl!("Agent (Ctrl+J)").to_string())
        .tooltip(tl!("Agent (Ctrl+J)").to_string())
        .glyphs(craft::ui::style::GlyphRole::Header)
        .automation_key("header.agent")
        .show(ui);
    if craft::ui::contract::clicked(&button) {
        TOGGLE.store(true, Ordering::Relaxed);
        ui.ctx().request_repaint();
    }
    true
}

/// The request as the agent gets it: a few lines about the open film, then what the user typed.
pub fn with_film(film: &str, request: &str) -> String {
    if film.trim().is_empty() {
        return request.to_string();
    }
    format!("The film in the editor right now:\n{}\n\nThe user's request: {request}", film.trim())
}

/// A few words for a run of editor steps, as the folded row shows them: how many, how many of them
/// changed the film, and (while the agent works) what it is doing now.
pub fn steps_summary(steps: &[&str], live: bool) -> String {
    let changes = steps.iter().filter(|s| !is_look(s)).count();
    let mut out = match (steps.len(), changes) {
        (1, 0) => "1 step, only looked".to_string(),
        (1, _) => "1 step, 1 change".to_string(),
        (n, 0) => format!("{n} steps, only looked"),
        (n, 1) => format!("{n} steps, 1 change"),
        (n, c) => format!("{n} steps, {c} changes"),
    };
    if live && let Some(last) = steps.last() {
        out.push_str(&format!(" · {}", doing(last)));
    }
    out
}

/// A step that only looks: reading the film, a frame, a file or the list of commands.
fn is_look(step: &str) -> bool {
    let head = step.split_whitespace().next().unwrap_or("");
    let last = head.rsplit('.').next().unwrap_or(head);
    matches!(
        head,
        "Read"
            | "Grep"
            | "sequence_inspect"
            | "project_inspect"
            | "doc_inspect"
            | "command_list"
            | "render_frame"
            | "render_preview"
            | "ui_inspect"
            | "ui_elements"
            | "ui_screenshot"
    ) || ["inspect", "list", "search", "read", "get", "models", "audioPeak", "context", "presets", "voices", "formats"].iter().any(|w| last.starts_with(w))
        // AG-12 (A-N9): reading the cut sheet, and a dry run, change nothing
        || head == "hyprcut.sheet"
        || step.contains("\"dryRun\":true")
}

/// What a step is doing, in plain words: `sequence.applyVideoTransition {..}` is "apply video transition".
fn doing(step: &str) -> String {
    let head = step.split_whitespace().next().unwrap_or("");
    let plain = match head {
        "sequence_inspect" | "doc_inspect" => return "reading the timeline".into(),
        "project_inspect" => return "reading the bins".into(),
        "command_list" => return "looking up commands".into(),
        "render_frame" | "render_preview" | "ui_screenshot" => return "looking at a frame".into(),
        "Read" | "Grep" => return "reading".into(),
        h => h.rsplit('.').next().unwrap_or(h),
    };
    let mut words = String::new();
    for c in plain.chars() {
        if c.is_uppercase() {
            words.push(' ');
        }
        words.extend(c.to_lowercase());
    }
    words.replace('_', " ")
}

/// What one line of the agent's stream adds to the panel, and the conversation id when it names one.
pub fn read_line(agent: Agent, line: &str) -> (Vec<Line>, Option<String>) {
    (agent.read)(line)
}

/// One tool call in a few words: the editor command and its parameters, or the tool's name.
pub(crate) fn describe_call(tool: &str, editor: bool, input: &Value) -> String {
    let short = |v: &Value| {
        let s = v.to_string();
        if s.chars().count() > 90 { format!("{}…", s.chars().take(90).collect::<String>()) } else { s }
    };
    match input.get("id").or_else(|| input.get("command")).and_then(Value::as_str).filter(|_| editor) {
        Some(cmd) => match input.get("params").filter(|p| !p.is_null()) {
            Some(p) => format!("{cmd} {}", short(p)),
            None => cmd.to_string(),
        },
        None if input.as_object().is_some_and(|o| !o.is_empty()) => format!("{tool} {}", short(input)),
        None => tool.to_string(),
    }
}

/// One request to the agent.
pub struct Request<'a> {
    pub choice: &'a Choice,
    /// The program to start: the agent's own, or what `HYPRCUT_AGENT` names.
    pub program: &'a str,
    /// `filmcraft-cli` beside the editor: the plug.
    pub cli: &'a str,
    /// How the agent's plug reaches this window.
    pub plug: &'a Plug,
    pub prompt: &'a str,
    /// The conversation to carry on.
    pub resume: Option<&'a str>,
    /// The folder the agent starts in, where its config files go.
    pub dir: &'a std::path::Path,
}

/// How the agent's plug reaches the open window ([`agents::plug_args`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plug {
    /// The control port `--control` serves (the launcher starts Tokigami so).
    Bridge(u16),
    /// The agent link Settings › AI Integrations turns on, found by the connection file in this
    /// data folder (None: the default one).
    Window(Option<std::path::PathBuf>),
}

/// How an agent reaches this window now: the launch's control port, else the agent link while it
/// listens; None while neither does (agents are not let in yet).
pub(crate) fn reach(app: &FilmcraftApp) -> Option<Plug> {
    if let Some(port) = app.control_status.as_ref().filter(|c| c.error.is_none()).map(|c| c.port) {
        return Some(Plug::Bridge(port));
    }
    let status = app.agents.status();
    (status.port.is_some() && !status.launch_flags).then(|| Plug::Window(app.session.persistence.as_ref().map(|p| p.data_dir.clone())))
}

/// The agent program and its arguments for one request. Every agent gets the editor's plug and
/// nothing to change files or run a shell with (each row of [`AGENTS`] says how).
pub fn agent_command(r: &Request) -> (String, Vec<String>) {
    (r.program.to_string(), (r.choice.agent.launch)(r).args)
}

/// A folder of its own for the agent to start in, so it picks up no project's instructions.
fn work_dir() -> std::path::PathBuf {
    let dir = filmcraft_engine::hyprcut_data::cache().unwrap_or_else(|| std::env::temp_dir().join("tokigami")).join("agent");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// The variable the agent's plug reads the token's file from: the bridge's own
/// (`filmcraft_automation::bridge::TOKEN_FILE_VAR`; this crate does not depend on that one).
pub(crate) const TOKEN_FILE_VAR: &str = "FILMCRAFT_CONTROL_TOKEN_FILE";

/// The control token, written once to a file only this user can read, in the runtime folder (not
/// the agent's own folder); None when the editor has no token in its environment.
fn token_file() -> Option<std::path::PathBuf> {
    let token = std::env::var("FILMCRAFT_CONTROL_TOKEN").ok().filter(|t| !t.is_empty())?;
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("tokigami");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("control-token-{}", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut f = options.open(&path).ok()?;
    std::io::Write::write_all(&mut f, token.as_bytes()).ok()?;
    Some(path)
}

/// Starts the agent on `prompt`; the agent also gets `film`, the lines about the open film.
fn send(panel: &mut Panel, plug: &Plug, prompt: String, film: &str) -> bool {
    panel.log.push(Line::You(prompt.clone()));
    let prompt = with_film(film, &prompt);
    let Some(cli) = std::env::current_exe().ok().map(|e| e.with_file_name("filmcraft-cli").to_string_lossy().into_owned()) else {
        panel.log.push(Line::Problem(tl!("cannot find the command line tool beside the editor").to_string()));
        return false;
    };
    let agent = panel.choice.agent;
    let program = agent.program_now();
    let resume = panel.session.lock().ok().and_then(|s| s.clone());
    let dir = work_dir();
    let launch = (agent.launch)(&Request { choice: &panel.choice, program: &program, cli: &cli, plug, prompt: &prompt, resume: resume.as_deref(), dir: &dir });
    // the agent's own config for this request (the plug, its tool limits), in its own folder
    for (name, text) in &launch.files {
        let path = dir.join(name);
        let written = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, text));
        if let Err(e) = written {
            panel.log.push(Line::Problem(tlf!("could not write {path}: {e}", path = path.display(), e = e)));
            return false;
        }
    }
    let mut command = Command::new(&program);
    command
        .args(&launch.args)
        .envs(launch.env.iter().map(|(k, v)| (k, v)))
        .current_dir(&dir)
        .stdin(if launch.stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    own_group(&mut command);
    // AG-12: the agent gets the token's file, not the token, so nothing it starts inherits it
    command.env_remove("FILMCRAFT_CONTROL_TOKEN");
    if matches!(plug, Plug::Bridge(_))
        && let Some(file) = token_file()
    {
        command.env(TOKEN_FILE_VAR, file);
    }
    let spawned = command.spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            panel.log.push(Line::Problem(tlf!("could not start `{program}`: {e}. Install it, or pick another agent above.", program = program, e = e)));
            return false;
        }
    };
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else { return false };
    // a long request goes in on stdin (RE-08), written on a thread of its own and then closed
    if let (Some(text), Some(mut pipe)) = (launch.stdin, child.stdin.take()) {
        let _ = std::thread::Builder::new().name("hyprcut-agent-stdin".into()).spawn(move || {
            let _ = std::io::Write::write_all(&mut pipe, text.as_bytes());
        });
    }
    if let Ok(mut slot) = panel.child.lock() {
        *slot = Some(child);
    }
    panel.running.store(true, Ordering::Relaxed);
    let (inbox, running, session, slot) = (panel.inbox.clone(), panel.running.clone(), panel.session.clone(), panel.child.clone());
    let worker = move || {
        let (said, errors) = read_agent(agent, stdout, stderr, |lines, id| {
            if let (Some(id), Ok(mut s)) = (id, session.lock()) {
                *s = Some(id);
            }
            if let Ok(mut inbox) = inbox.lock() {
                inbox.extend(lines);
            }
        });
        let status = slot.lock().ok().and_then(|mut c| c.take()).and_then(|mut c| c.wait().ok());
        if !said || status.is_some_and(|s| !s.success()) {
            let why = if errors.trim().is_empty() {
                tl!("the agent ended without an answer").to_string()
            } else {
                let errors: Vec<char> = errors.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
                errors[errors.len().saturating_sub(400)..].iter().collect()
            };
            if let Ok(mut inbox) = inbox.lock() {
                inbox.push(Line::Problem(why));
            }
        }
        running.store(false, Ordering::Relaxed);
    };
    if std::thread::Builder::new().name("hyprcut-agent".into()).spawn(worker).is_err() {
        panel.running.store(false, Ordering::Relaxed);
    }
    true
}

/// AG-01: opens the engine's agent turn, so every edit the agent makes until it ends is one undo
/// step named after the request. On the window's thread, before the agent's first call can arrive.
fn begin_turn(app: &mut FilmcraftApp, panel: &mut Panel, prompt: &str) {
    use filmcraft_engine::hyprcut_agent_turn as turn;
    panel.cancel = false;
    panel.turn = app.session.execute(turn::BEGIN, json!({"label": prompt})).is_ok();
}

/// AG-01: closes the turn once the agent ended; after Stop, takes its edits back, and says which.
fn end_turn(app: &mut FilmcraftApp, panel: &mut Panel) {
    use filmcraft_engine::hyprcut_agent_turn as turn;
    if !std::mem::take(&mut panel.turn) {
        return;
    }
    let cancel = std::mem::take(&mut panel.cancel);
    let preview = panel.preview && !cancel;
    let Ok(r) = app.session.execute(turn::END, json!({"cancel": cancel, "preview": preview})) else { return };
    let keys = |id: &str| app.session.shortcuts.display(id).unwrap_or_default();
    let note = if r["preview"] == true {
        Some(tlf!(
            "Its changes wait on the timeline as ghosts. {accept} accepts them as one undo step, {reject} rejects them.",
            accept = keys(turn::ACCEPT),
            reject = keys(turn::REJECT)
        ))
    } else if r["filmChanged"] == true {
        Some(tl!("Another film was opened, so the agent was stopped. Its changes stay in the film it worked on.").to_string())
    } else if r["rolledBack"] == true {
        Some(tl!("Its changes were taken back.").to_string())
    } else if cancel && r["editedDuringTurn"] == true {
        Some(tl!("You edited while it worked, so its changes stay: Ctrl+Z takes them back step by step.").to_string())
    } else if cancel && r["steps"].as_u64().is_some_and(|n| n > 0) {
        Some(tl!("Its changes stay: one Ctrl+Z takes them back.").to_string())
    } else {
        None
    };
    if let Some(note) = note {
        panel.log.push(Line::Note(note));
    }
}

/// AG-06: a proposal that can no longer land (he edited, undid, or opened another film) is dropped,
/// and the log says why, so the ghosts never show a change that would not be what lands.
fn drop_stale_proposal(app: &mut FilmcraftApp, panel: &mut Panel) {
    use filmcraft_engine::hyprcut_agent_turn as turn;
    if !turn::proposal(&app.session).is_some_and(|p| p.stale.is_some()) {
        return;
    }
    if app.session.execute(turn::REJECT, json!({})).is_ok() {
        panel.log.push(Line::Note(tl!("The film changed, so the agent's proposal was dropped. Ask again to see it on the film as it is now.").to_string()));
        app.ui.status = tl!("Agent proposal dropped: the film changed").to_string();
    }
}

/// How much of an agent's error output is kept: its end, where the reason is.
const ERRORS_KEPT: usize = 4096;

/// Reads an agent's output to its end (RE-08): its answer line by line into `on`, its error output
/// on a thread of its own, so an agent that writes much there never fills the pipe and hangs the
/// turn. Returns whether it said anything, and the end of its error output.
fn read_agent(
    agent: Agent,
    stdout: impl std::io::Read,
    stderr: impl std::io::Read + Send + 'static,
    mut on: impl FnMut(Vec<Line>, Option<String>),
) -> (bool, String) {
    let errors = std::thread::Builder::new().name("hyprcut-agent-stderr".into()).spawn(move || {
        let mut stderr = stderr;
        let mut kept: Vec<u8> = Vec::new();
        let mut buf = [0u8; 8192];
        while let Ok(n @ 1..) = std::io::Read::read(&mut stderr, &mut buf) {
            kept.extend_from_slice(&buf[..n]);
            if kept.len() > 2 * ERRORS_KEPT {
                kept.drain(..kept.len() - ERRORS_KEPT);
            }
        }
        kept.drain(..kept.len().saturating_sub(ERRORS_KEPT));
        String::from_utf8_lossy(&kept).into_owned()
    });
    let mut said = false;
    for line in std::io::BufReader::new(stdout).lines().map_while(Result::ok) {
        let (lines, id) = read_line(agent, &line);
        said |= !lines.is_empty();
        on(lines, id);
    }
    let errors = errors.ok().and_then(|t| t.join().ok()).unwrap_or_default();
    (said, errors)
}

/// The agent starts as the leader of a process group of its own, so stopping it stops what it
/// started too (its MCP plug).
fn own_group(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = command;
}

/// Stops an agent and every process of its group, then reaps it.
fn stop_child(child: &mut Child) {
    #[cfg(unix)]
    {
        let group = format!("-{}", child.id());
        let _ = Command::new("kill").args(["-TERM", "--", &group]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    let _ = child.kill();
    // reaped here, so it leaves no zombie behind (killed, it ends at once)
    let _ = child.wait();
}

fn stop(panel: &Panel) {
    if let Ok(mut slot) = panel.child.lock()
        && let Some(child) = slot.as_mut()
    {
        stop_child(child);
    }
}

/// Hook, `hyprcut_quit::on_exit` (RE-08): a running agent is stopped with the editor, so no agent
/// goes on working, and spending, after the window closed. Never waits on a busy panel.
pub fn stop_at_quit() {
    if let Ok(slot) = PANEL.try_lock()
        && let Some(panel) = slot.as_ref()
    {
        stop(panel);
    }
}

fn new_panel(app: &FilmcraftApp) -> Panel {
    let choice_file = app.session.persistence.as_ref().map(|p| p.data_dir.join(filmcraft_engine::hyprcut_settings::AGENT));
    let kept = choice_file
        .as_ref()
        .and_then(|f| f.parent().and_then(|d| filmcraft_engine::hyprcut_settings::read(d, filmcraft_engine::hyprcut_settings::AGENT).ok()))
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let choice = kept.as_ref().map_or(Choice { agent: agents::default_agent(), model: None }, Choice::from_json);
    let preview = kept.as_ref().and_then(|v| v["preview"].as_bool()).unwrap_or(true);
    // which agents are here, and the models of those that say without running anything
    let installed: Vec<bool> = AGENTS.iter().map(|a| agents::on_path(&a.program_now())).collect();
    let models = AGENTS.iter().zip(&installed).map(|(a, here)| if *here { a.models_now() } else { None }).collect();
    let panel = Panel {
        choice,
        installed: Arc::new(Mutex::new(installed)),
        models: Arc::new(Mutex::new(models)),
        card: None,
        waiting: None,
        menu: false,
        choice_file,
        turn: false,
        cancel: false,
        film: None,
        preview,
        focus: false,
        started: None,
        input: String::new(),
        log: Vec::new(),
        open_steps: Default::default(),
        inbox: Arc::default(),
        running: Arc::default(),
        child: Arc::default(),
        session: Arc::default(),
    };
    // an agent that prints its models (`opencode models`) is asked on a worker
    for agent in AGENTS {
        if is_installed(&panel, agent) {
            ask_models(&panel, agent);
        }
    }
    panel
}

/// The agent's place in [`AGENTS`].
fn index(agent: Agent) -> usize {
    AGENTS.iter().position(|a| a == agent).unwrap_or(0)
}

/// The keys of the agents found on this computer: the panel's own list, which a worker keeps.
pub(crate) fn installed_keys(app: &FilmcraftApp) -> Vec<&'static str> {
    let Ok(mut slot) = PANEL.lock() else { return Vec::new() };
    let panel = slot.get_or_insert_with(|| new_panel(app));
    AGENTS.iter().filter(|a| is_installed(panel, a)).map(|a| a.key).collect()
}

fn is_installed(panel: &Panel, agent: Agent) -> bool {
    panel.installed.lock().ok().and_then(|v| v.get(index(agent)).copied()).unwrap_or(false)
}

/// The agent's models as far as they are known (empty: only "default").
fn models_of(panel: &Panel, agent: Agent) -> Vec<String> {
    panel.models.lock().ok().and_then(|v| v.get(index(agent)).cloned().flatten()).unwrap_or_default()
}

/// Asks an agent that prints its models for them, on a worker, with a time limit.
fn ask_models(panel: &Panel, agent: Agent) {
    let agents::Models::Command(args, parse) = &agent.models else { return };
    let (args, parse, models, program) = (*args, *parse, panel.models.clone(), agent.program_now());
    let at = index(agent);
    let _ = std::thread::Builder::new().name("hyprcut-agent-models".into()).spawn(move || {
        let Some(text) = output_of(&program, args, &work_dir(), std::time::Duration::from_secs(20)) else { return };
        if let Ok(mut m) = models.lock()
            && let Some(slot) = m.get_mut(at)
        {
            *slot = Some(parse(&text));
        }
    });
}

/// What a program prints, read while it runs (RE-08: a long list never fills the pipe and stalls
/// it); None when it cannot start or takes longer than `limit`, and then it is stopped.
fn output_of(program: &str, args: &[&str], dir: &std::path::Path, limit: std::time::Duration) -> Option<String> {
    let mut child = Command::new(program).args(args).current_dir(dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::Builder::new()
        .name("hyprcut-agent-output".into())
        .spawn(move || {
            let mut text = String::new();
            let _ = std::io::Read::read_to_string(&mut out, &mut text);
            text
        })
        .ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < limit => std::thread::sleep(std::time::Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    reader.join().ok()
}

/// Once a frame: open or close the tab on Ctrl+J or the header's robot, and take what the agent
/// said while the tab may be hidden. Drawing is [`panel`], called by the dock.
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    use crate::dock::{LayoutExt, PanelKind};
    if !crate::hyprcut::enabled() {
        return;
    }
    connect::show(app, ctx);
    // the key is `hyprcut.agent.toggle`'s, in the shortcut registry (RE-08), which sets TOGGLE
    let toggle = TOGGLE.swap(false, Ordering::Relaxed);
    let Ok(mut slot) = PANEL.lock() else { return };
    let panel = slot.get_or_insert_with(|| new_panel(app));
    if toggle {
        if app.ui.dock.is_visible(PanelKind::Agent) {
            let _ = app.apply_dock(craft_behavior::dock::Action::close(PanelKind::Agent));
        } else {
            if !app.ui.dock.contains(&PanelKind::Agent) {
                // the right column, as a tab beside Effects; never over the Program monitor
                let near = [PanelKind::Effects, PanelKind::LumetriColor, PanelKind::Properties]
                    .into_iter()
                    .find(|k| app.ui.dock.contains(k))
                    .unwrap_or(PanelKind::Source);
                app.ui.dock.open_near(PanelKind::Agent, near);
            }
            app.show_panel(PanelKind::Agent);
            panel.focus = true;
        }
    }
    if let Ok(mut inbox) = panel.inbox.lock() {
        take(&mut panel.log, inbox.drain(..));
    }
    let running = panel.running.load(Ordering::Relaxed);
    // AG-04: another film was opened while the agent worked: stop it, its next call is refused anyway
    if running && filmcraft_engine::hyprcut_agent_turn::film_changed_during_turn(&app.session) {
        stop(panel);
    }
    if !running {
        end_turn(app, panel);
        drop_stale_proposal(app, panel);
    }
    if running {
        // the agent's commands arrive over the control port and run on a frame: keep frames coming
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        if !app.ui.dock.is_visible(PanelKind::Agent) {
            app.ui.status = tl!("agent working… (Ctrl+J shows it)").to_string();
        }
    } else {
        panel.started = None;
    }
    if panel.waiting.is_some() {
        // a worker watches the PATH for the agent being installed: look again each second
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }
}

/// Puts what the agent said on the log: more words of an answer go on the end of its last line.
pub fn take(log: &mut Vec<Line>, lines: impl IntoIterator<Item = Line>) {
    for line in lines {
        match (line, log.last_mut()) {
            (Line::More(more), Some(Line::Agent(said))) => said.push_str(&more),
            (Line::More(more), _) => {
                let more = more.trim_start().to_string();
                if !more.is_empty() {
                    log.push(Line::Agent(more));
                }
            }
            (line, _) => log.push(line),
        }
    }
}

/// The ready requests as buttons, one a row: the label, and the request it puts in the line.
fn preset_buttons(app: &mut FilmcraftApp, ui: &mut egui::Ui, pal: &crate::hyprcut::Palette) -> Option<&'static str> {
    let mut picked = None;
    for (label, text) in presets::PRESETS {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
        let id = format!("agent.preset.{}", label.to_ascii_lowercase().replace(' ', "-"));
        app.auto.add(&id, r, label);
        let lit = resp.hovered();
        let p = ui.painter();
        p.rect_filled(r, 0.0, if lit { pal.raise } else { pal.well });
        p.rect_stroke(r, 0.0, Stroke::new(1.0, if lit { pal.accent } else { pal.raise }), StrokeKind::Inside);
        p.text(pos2(r.min.x + 12.0, r.min.y + 13.0), Align2::LEFT_CENTER, label, Tokens::ui(13.0), if lit { pal.accent } else { pal.text });
        p.with_clip_rect(r.shrink(2.0)).text(pos2(r.min.x + 12.0, r.max.y - 12.0), Align2::LEFT_CENTER, text, Tokens::ui(11.0), pal.dim);
        if resp.clicked() {
            picked = Some(text);
        }
        ui.add_space(6.0);
    }
    picked
}

/// The agent and model under the agent's name: a chip that opens a short list. A new agent starts
/// a new chat (a conversation belongs to one program); a new model carries the chat on. Agents
/// that are not on this computer are listed under the ones that are, each with "install".
fn picker(app: &mut FilmcraftApp, ui: &mut egui::Ui, p: &egui::Painter, panel: &mut Panel, at: egui::Pos2, running: bool) -> f32 {
    let pal = crate::hyprcut::palette();
    let model = panel.choice.model.clone().unwrap_or_else(|| "default".into());
    let text = format!("{} · {model}", panel.choice.agent.key);
    let galley = p.layout_no_wrap(text, Tokens::ui(11.5), pal.soft);
    let chip = Rect::from_min_size(pos2(at.x, at.y - 11.0), vec2(galley.size().x + 26.0, 22.0));
    let resp = ui.interact(chip, egui::Id::unique("agent.picker"), Sense::click());
    app.auto.add("agent.picker", chip, "Agent and model");
    let lit = resp.hovered() || panel.menu;
    p.rect_stroke(chip, 0.0, Stroke::new(1.0, if lit { pal.accent } else { pal.raise }), StrokeKind::Inside);
    p.galley_with_override_text_color(pos2(chip.min.x + 8.0, chip.center().y - galley.size().y / 2.0), galley, if lit { pal.text } else { pal.soft });
    let c = pos2(chip.max.x - 9.0, chip.center().y);
    p.add(egui::Shape::convex_polygon(
        vec![c + vec2(-3.5, -2.0), c + vec2(3.5, -2.0), c + vec2(0.0, 2.5)],
        if lit { pal.accent } else { pal.dim },
        Stroke::NONE,
    ));
    if resp.clicked() && !running {
        panel.menu = !panel.menu;
    }
    if !panel.menu {
        return chip.max.x;
    }
    // the list: the agents here, the chosen agent's models, then the agents one can install
    let here: Vec<Agent> = AGENTS.iter().filter(|a| is_installed(panel, a)).collect();
    let missing: Vec<Agent> = AGENTS.iter().filter(|a| !is_installed(panel, a)).collect();
    let models: Vec<Option<String>> = std::iter::once(None).chain(models_of(panel, panel.choice.agent).into_iter().map(Some)).collect();
    const ROW: f32 = 26.0;
    let heads = 2 + usize::from(!missing.is_empty());
    let rows = heads + here.len() + models.len() + missing.len();
    // under the chip, moved left as far as it takes to stay on the screen in a narrow panel
    let size = vec2(300.0, rows as f32 * ROW + 8.0);
    let x = chip.min.x.min(ui.ctx().content_rect().max.x - size.x - 6.0).max(0.0);
    let list = Rect::from_min_size(pos2(x, chip.max.y + 4.0), size);
    let mut pick: Option<Choice> = None;
    let mut install: Option<Agent> = None;
    let area = egui::Area::new(egui::Id::unique("agent.picker.list")).order(egui::Order::Foreground).fixed_pos(list.min).show(ui.ctx(), |ui| {
        let (_, _) = ui.allocate_exact_size(list.size(), Sense::hover());
        let lp = ui.painter().clone();
        lp.rect_filled(list, 0.0, pal.desk);
        lp.rect_stroke(list, 0.0, Stroke::new(1.0, pal.accent), StrokeKind::Outside);
        let mut y = list.min.y + 4.0;
        let head = |lp: &egui::Painter, y: &mut f32, text: &str| {
            lp.text(pos2(list.min.x + 12.0, *y + ROW / 2.0), Align2::LEFT_CENTER, text, Tokens::ui(10.5), pal.dim);
            *y += ROW;
        };
        // one row: a dot and the name, or for an agent that is not here, the name and "install"
        let mut row = |ui: &mut egui::Ui, y: &mut f32, id: String, label: String, on: bool, usable: bool| -> bool {
            let r = Rect::from_min_size(pos2(list.min.x + 4.0, *y), vec2(list.width() - 8.0, ROW));
            *y += ROW;
            let resp = ui.interact(r, egui::Id::unique(id.as_str()), Sense::click());
            app.auto.add(&id, r, &label);
            if resp.hovered() {
                ui.painter().rect_filled(r, 0.0, pal.raise);
            }
            let colour = if !usable {
                pal.soft
            } else if on {
                pal.accent
            } else {
                pal.text
            };
            if usable {
                ui.painter().text(pos2(r.min.x + 10.0, r.center().y), Align2::LEFT_CENTER, if on { "●" } else { "○" }, Tokens::ui(10.0), colour);
            } else {
                let lit = resp.hovered();
                let g = ui.painter().layout_no_wrap(tl!("install").to_string(), Tokens::ui(10.5), pal.accent);
                let b = Rect::from_min_size(pos2(r.max.x - g.size().x - 22.0, r.center().y - 9.0), vec2(g.size().x + 14.0, 18.0));
                ui.painter().rect_stroke(b, 0.0, Stroke::new(1.0, if lit { pal.accent } else { pal.raise }), StrokeKind::Inside);
                ui.painter().galley_with_override_text_color(b.center() - g.size() / 2.0, g, if lit { pal.accent } else { pal.soft });
                ui.painter().text(pos2(r.min.x + 10.0, r.center().y), Align2::LEFT_CENTER, "+", Tokens::ui(11.0), pal.dim);
            }
            ui.painter().text(pos2(r.min.x + 28.0, r.center().y), Align2::LEFT_CENTER, &label, Tokens::ui(12.5), colour);
            resp.clicked()
        };
        head(&lp, &mut y, tl!("agent"));
        for agent in &here {
            let id = format!("agent.picker.{}", agent.key);
            if row(ui, &mut y, id, agent.label.into(), *agent == panel.choice.agent, true) && *agent != panel.choice.agent {
                pick = Some(Choice { agent, model: None });
            }
        }
        head(&lp, &mut y, tl!("model"));
        for model in &models {
            let label = model.clone().unwrap_or_else(|| "default".into());
            let id = format!("agent.picker.model.{label}");
            if row(ui, &mut y, id, label, *model == panel.choice.model, true) {
                pick = Some(Choice { agent: panel.choice.agent, model: model.clone() });
            }
        }
        if !missing.is_empty() {
            head(&lp, &mut y, tl!("not on this computer"));
            for agent in &missing {
                if row(ui, &mut y, format!("agent.install.{}", agent.key), agent.label.into(), false, false) {
                    install = Some(agent);
                }
            }
        }
    });
    // a click anywhere else, or Esc, closes the list
    let outside = (ui.input(|i| i.pointer.any_click()) && !area.response.hovered() && !resp.hovered())
        || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if let Some(choice) = pick {
        panel.menu = false;
        choose(panel, choice);
    } else if let Some(agent) = install {
        // the install card opens in the panel; nothing runs until its button is clicked
        panel.menu = false;
        panel.card = Some(agent);
    } else if outside {
        panel.menu = false;
    }
    chip.max.x
}

/// A fresh conversation: the log cleared, the agent's conversation id forgotten.
fn new_chat(panel: &mut Panel) {
    panel.log.clear();
    panel.open_steps.clear();
    if let Ok(mut s) = panel.session.lock() {
        *s = None;
    }
}

/// AG-04: a conversation is about one film. A request on another film than the last one starts a
/// new chat, so the agent does not carry the old film's ids and plans into this one.
fn new_film_new_chat(app: &FilmcraftApp, panel: &mut Panel) {
    let now = app.session.document_epoch;
    if panel.film.replace(now).is_some_and(|was| was != now)
        && let Ok(mut s) = panel.session.lock()
        && s.take().is_some()
    {
        panel.log.push(Line::Note(tl!("another film: a new chat").to_string()));
    }
}

/// Takes a new choice: says so in the log and keeps it in the data folder.
fn choose(panel: &mut Panel, choice: Choice) {
    if choice.agent != panel.choice.agent {
        if let Ok(mut s) = panel.session.lock() {
            *s = None;
        }
        panel.log.push(Line::Note(tlf!("now {agent}: a new chat", agent = choice.agent.label)));
    } else {
        panel.log.push(Line::Note(tlf!("model: {model}", model = choice.model.clone().unwrap_or_else(|| "default".into()))));
    }
    panel.choice = choice;
    save_choice(panel);
}

/// Keeps the agent, its model and the preview switch in the data folder.
fn save_choice(panel: &Panel) {
    if let Some(file) = &panel.choice_file {
        let mut v = panel.choice.to_json();
        v["preview"] = json!(panel.preview);
        filmcraft_engine::hyprcut_settings::keep(file.clone(), v.to_string().into_bytes());
    }
}

/// What a terminal opened for an agent does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Job {
    Install,
    SignIn,
}

/// Opens a terminal the user sees with the agent's install or sign-in command, which waits there
/// for Enter. Nothing runs behind the user's back and nothing here asks for a password: if the
/// command needs one, it asks in that terminal. Then a worker watches the PATH for the agent.
fn open_terminal(panel: &mut Panel, agent: Agent, job: Job) -> Result<String, String> {
    let (what, command) = match job {
        Job::Install => {
            let way = agent.install_here().ok_or_else(|| {
                tlf!(
                    "No way to install {agent} here: it needs one of {tools}. See {docs}",
                    agent = agent.label,
                    tools = install_tools(agent),
                    docs = agent.docs
                )
            })?;
            (tlf!("Installing {agent}", agent = agent.label), way.command)
        }
        Job::SignIn => (
            tlf!("Signing in to {agent}", agent = agent.label),
            agent.login.ok_or_else(|| tlf!("{agent} signs in on its first request.", agent = agent.label))?,
        ),
    };
    let script = agents::confirm_script(&what, command);
    let (program, args) = agents::terminal(&script).ok_or_else(|| tlf!("No terminal found. Run this yourself: {command}", command = command))?;
    let mut child = Command::new(&program)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| tlf!("Could not open a terminal ({program}): {e}", program = program, e = e))?;
    // reap it when it closes, so it leaves nothing behind
    let _ = std::thread::Builder::new().name("hyprcut-agent-terminal".into()).spawn(move || {
        let _ = child.wait();
    });
    if job == Job::Install {
        watch(panel, agent);
    }
    panel.card = Some(agent);
    panel.menu = false;
    Ok(command.to_string())
}

/// The tools an agent's install ways need, for the message when none is here.
fn install_tools(agent: Agent) -> String {
    agent.install.iter().map(|i| i.needs).collect::<Vec<_>>().join(", ")
}

/// Watches the PATH for an agent being installed, every two seconds for half an hour, on a worker.
/// The agent counts as installed only once its program is found.
fn watch(panel: &mut Panel, agent: Agent) {
    panel.waiting = Some((agent, std::time::Instant::now()));
    let (installed, models, at, program) = (panel.installed.clone(), panel.models.clone(), index(agent), agent.program_now());
    let _ = std::thread::Builder::new().name("hyprcut-agent-watch".into()).spawn(move || {
        for _ in 0..900 {
            if agents::on_path(&program) {
                if let Ok(mut m) = models.lock()
                    && let Some(slot) = m.get_mut(at)
                {
                    *slot = agent.models_now();
                }
                if let Ok(mut v) = installed.lock()
                    && let Some(slot) = v.get_mut(at)
                {
                    *slot = true;
                }
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    });
}

/// The card for one agent at the top of the panel: how it is installed (the exact command), a
/// button that opens a terminal for it, then sign in and use it once it is found.
fn install_card(app: &mut FilmcraftApp, ui: &mut egui::Ui, pal: &crate::hyprcut::Palette, panel: &mut Panel) {
    let Some(agent) = panel.card else { return };
    let found = is_installed(panel, agent);
    let waiting = panel.waiting.is_some_and(|(a, _)| a == agent);
    if found && waiting {
        panel.waiting = None;
        ask_models(panel, agent);
        panel.log.push(Line::Note(format!("{} is installed: found `{}`", agent.label, agent.program_now())));
    }
    let way = agent.install_here();
    let mut act: Option<&str> = None;
    egui::Frame::new().fill(pal.well).stroke(Stroke::new(1.0, pal.accent)).inner_margin(12.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let title = if found { tlf!("{agent} is installed", agent = agent.label) } else { tlf!("Install {agent}", agent = agent.label) };
        ui.label(egui::RichText::new(title).font(Tokens::ui(14.0)).color(pal.text));
        ui.add_space(4.0);
        let say = |ui: &mut egui::Ui, text: String| {
            ui.label(egui::RichText::new(text).font(Tokens::ui(12.0)).color(pal.soft));
        };
        if found {
            match agent.login {
                Some(_) => {
                    say(ui, tl!("If it is new here, sign in first: that is the agent's own login, in a terminal. Tokigami never sees a key.").to_string())
                }
                None => say(ui, tl!("It asks you to sign in on its first request, if it needs to.").to_string()),
            }
        } else {
            match way {
                Some(way) => {
                    say(ui, tl!("This runs in a terminal you can see, and waits for you to press Enter:").to_string());
                    ui.add_space(4.0);
                    egui::Frame::new().fill(pal.desk).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let r = ui.label(egui::RichText::new(way.command).font(Tokens::mono(12.0)).color(pal.text));
                        app.auto.add(&format!("agent.card.command.{}", agent.key), r.rect, way.command);
                    });
                }
                None => say(ui, tlf!("Tokigami finds no way to install it here: it needs one of {tools}.", tools = install_tools(agent))),
            }
            if waiting {
                ui.add_space(4.0);
                say(ui, tlf!("Waiting for `{program}` to appear… finish in the terminal.", program = agent.program_now()));
            }
        }
        if let Some(note) = agent.note {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(note).font(Tokens::ui(12.0)).color(pal.warn));
        }
        ui.add_space(6.0);
        say(ui, agent.docs.to_string());
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let mut button = |ui: &mut egui::Ui, id: &str, label: String, main: bool| {
                let text = egui::RichText::new(label.clone()).font(Tokens::ui(12.5)).color(if main { pal.accent } else { pal.soft });
                let r = ui.add(egui::Button::new(text).fill(pal.desk).stroke(Stroke::new(1.0, if main { pal.accent } else { pal.raise })));
                app.auto.add(&format!("agent.card.{id}.{}", agent.key), r.rect, &label);
                if r.clicked() {
                    act = Some(match id {
                        "install" => "install",
                        "signin" => "signin",
                        "use" => "use",
                        _ => "close",
                    });
                }
            };
            if found {
                button(ui, "use", tlf!("Use {agent}", agent = agent.label), true);
                if agent.login.is_some() {
                    button(ui, "signin", tl!("Sign in…").to_string(), false);
                }
            } else if way.is_some() {
                button(ui, "install", tl!("Install in a terminal").to_string(), !waiting);
            }
            button(ui, "close", tl!("Close").to_string(), false);
            crate::hyprcut_site::agent_card(app, ui); // SITE-1: cutting with your own agent
        });
    });
    ui.add_space(10.0);
    match act {
        Some("install") => match open_terminal(panel, agent, Job::Install) {
            Ok(_) => {}
            Err(e) => panel.log.push(Line::Problem(e)),
        },
        Some("signin") => {
            if let Err(e) = open_terminal(panel, agent, Job::SignIn) {
                panel.log.push(Line::Problem(e));
            }
        }
        Some("use") => {
            panel.card = None;
            if agent != panel.choice.agent {
                choose(panel, Choice { agent, model: None });
            }
        }
        Some(_) => {
            panel.card = None;
            if waiting {
                panel.waiting = None;
            }
        }
        None => {}
    }
}

/// One agent as the commands answer it.
fn agent_json(panel: &Panel, agent: Agent) -> Value {
    let installed = is_installed(panel, agent);
    json!({
        "agent": agent.key,
        "label": agent.label,
        "program": agent.program_now(),
        "installed": installed,
        "models": if installed { json!(models_of(panel, agent)) } else { Value::Null },
        "install": agent.install_here().map(|i| i.command),
        "signIn": agent.login,
        "docs": agent.docs,
        "note": agent.note,
    })
}

/// Hook, `menus::invoke_command`: the agent commands (`hyprcut.agent.list`, `.pick`, `.install`,
/// `.signIn`), so the editor's own agent and any script can do what the picker does. Other ids
/// are not ours.
pub fn command(app: &mut FilmcraftApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    use filmcraft_engine::hyprcut_agents as ids;
    use filmcraft_engine::hyprcut_note_keys as notes;
    if !crate::hyprcut::enabled() || !(ids::PANEL_IDS.contains(&id) || id == notes::TO_AGENT) {
        return None;
    }
    if id == ids::CONNECT {
        return Some(connect::command(app, params));
    }
    let Ok(mut slot) = PANEL.lock() else { return Some(Err(tl!("The agent panel is busy.").to_string())) };
    let panel = slot.get_or_insert_with(|| new_panel(app));
    let running = panel.running.load(Ordering::Relaxed);
    match id {
        // AG-07: every open note to the agent, as one request (one undo step)
        notes::TO_AGENT => {
            let Some(text) = notes::request(&app.session) else {
                return Some(Err(tl!("No open note on this sequence: leave one with Shift+N.").to_string()));
            };
            if !crate::dock::LayoutExt::is_visible(&app.ui.dock, crate::dock::PanelKind::Agent) {
                TOGGLE.store(true, Ordering::Relaxed);
            }
            return Some(submit(app, panel, text).map(|()| json!({"sent": true})));
        }
        ids::TOGGLE => {
            TOGGLE.store(true, Ordering::Relaxed);
            return Some(Ok(json!({"toggled": true})));
        }
        ids::SEND => {
            let text = params.get("text").and_then(Value::as_str).map_or_else(|| panel.input.trim().to_string(), |t| t.trim().to_string());
            let from_line = params.get("text").is_none();
            return Some(submit(app, panel, text).map(|()| {
                if from_line {
                    panel.input.clear();
                }
                json!({"sent": true})
            }));
        }
        ids::STOP if running => {
            stop(panel);
            panel.cancel = true;
            panel.log.push(Line::Problem(tl!("stopped").to_string()));
            return Some(Ok(json!({"stopped": true, "note": tl!("Its changes in this request are taken back once it has ended.")})));
        }
        ids::STOP => return Some(Ok(json!({"stopped": false, "note": tl!("The agent is not working.")}))),
        ids::NEW if running => return Some(Err(tl!("The agent is working: stop it first.").to_string())),
        ids::NEW => {
            new_chat(panel);
            return Some(Ok(json!({"newChat": true})));
        }
        // AG-06: whether a turn ends as a proposal to accept or reject, or lands at once
        ids::PREVIEW_MODE => {
            if let Some(on) = params.get("on").and_then(Value::as_bool) {
                panel.preview = on;
                save_choice(panel);
                panel.log.push(Line::Note(if on {
                    tl!("Preview on: the agent's changes wait as ghosts until you accept them.").to_string()
                } else {
                    tl!("Preview off: the agent's changes land at once, as one undo step.").to_string()
                }));
            }
            return Some(Ok(json!({"preview": panel.preview})));
        }
        _ => {}
    }
    if id == ids::LIST {
        // a fresh look at the PATH, so an agent installed outside Tokigami shows up too
        for agent in AGENTS {
            if !is_installed(panel, agent) && agents::on_path(&agent.program_now()) {
                if let Ok(mut v) = panel.installed.lock() {
                    v[index(agent)] = true;
                }
                if let Ok(mut m) = panel.models.lock() {
                    m[index(agent)] = agent.models_now();
                }
                ask_models(panel, agent);
            }
        }
        let list: Vec<Value> = AGENTS.iter().map(|a| agent_json(panel, a)).collect();
        return Some(Ok(json!({"chosen": panel.choice.to_json(), "agents": list})));
    }
    let key = params.get("agent").and_then(Value::as_str).unwrap_or(panel.choice.agent.key);
    let Some(agent) = agents::find(key) else {
        let keys: Vec<&str> = AGENTS.iter().map(|a| a.key).collect();
        return Some(Err(tlf!("No agent called {key}: {keys}.", key = key, keys = keys.join(", "))));
    };
    let result = match id {
        ids::PICK => {
            let model = params.get("model").and_then(Value::as_str).filter(|m| !m.is_empty() && *m != "default").map(str::to_string);
            if panel.running.load(Ordering::Relaxed) {
                Err(tl!("The agent is working: stop it first.").to_string())
            } else if !is_installed(panel, agent) {
                Err(tlf!("{agent} is not installed. hyprcut.agent.install opens a terminal for it.", agent = agent.label))
            } else {
                choose(panel, Choice { agent, model });
                Ok(json!({"chosen": panel.choice.to_json()}))
            }
        }
        ids::INSTALL if is_installed(panel, agent) => Ok(json!({"agent": agent.key, "installed": true, "note": tl!("Already installed.")})),
        ids::INSTALL => open_terminal(panel, agent, Job::Install).map(|command| {
            json!({
                "agent": agent.key,
                "installed": false,
                "terminal": true,
                "command": command,
                "note": tl!("A terminal shows the command and waits for the user to press Enter. The agent counts as installed only once hyprcut.agent.list finds it."),
            })
        }),
        _ => open_terminal(panel, agent, Job::SignIn).map(|command| {
            json!({"agent": agent.key, "terminal": true, "command": command, "note": tl!("The sign-in runs in the terminal, with the user.")})
        }),
    };
    Some(result)
}

/// The agent tab's contents: the bar with the robot, what was said and done, the request line.
pub fn panel(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect) {
    let pal = crate::hyprcut::palette();
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, 0.0, pal.tile);
    let Ok(mut slot) = PANEL.lock() else { return };
    let panel = slot.get_or_insert_with(|| new_panel(app));
    let running = panel.running.load(Ordering::Relaxed);
    let port = reach(app).is_some().then_some(());
    // let in, but the connection could not start: the panel says why
    let failed = if port.is_none() { connect::problem(app) } else { None };

    // ---- the bar: robot, name, state
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), BAR_H));
    p.rect_filled(bar, 0.0, pal.desk);
    p.line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, if running { pal.accent } else { pal.raise }));
    let t = ui.input(|i| i.time) as f32;
    // the robot breathes while it works
    let robot = if running { pal.accent.gamma_multiply(0.55 + 0.45 * (t * 4.0).sin().abs()) } else { pal.accent };
    paint_robot(&p, Rect::from_center_size(pos2(bar.min.x + 24.0, bar.center().y), vec2(20.0, 20.0)), robot);
    let name = p.text(pos2(bar.min.x + 44.0, bar.center().y), Align2::LEFT_CENTER, tl!("agent"), Tokens::ui(15.0), pal.text);
    let chip_end = picker(app, ui, &p, panel, pos2(name.max.x + 6.0, bar.center().y), running);
    let (state, colour) = match (port, running) {
        (None, _) => (if failed.is_some() { connect::failed() } else { connect::not_connected() }.to_string(), pal.warn),
        (Some(_), true) => {
            let secs = panel.started.get_or_insert_with(std::time::Instant::now).elapsed().as_secs();
            (tlf!("working {clock}", clock = format!("{}:{:02}", secs / 60, secs % 60)), pal.accent)
        }
        (Some(_), false) => (tl!("ready").to_string(), pal.soft),
    };
    let mut right = bar.max.x - 14.0;
    // a fresh conversation, or stop a running one
    // with no agent connected there is no chat to start: the room goes to the warning's words
    let mut clicked = false;
    if running || port.is_some() {
        let (label, id) = if running { (tl!("stop"), "agent.stop") } else { (tl!("new chat"), "agent.new") };
        let galley = p.layout_no_wrap(label.to_string(), Tokens::ui(12.0), pal.text);
        let br = Rect::from_min_max(pos2(right - galley.size().x - 16.0, bar.min.y + 8.0), pos2(right, bar.max.y - 8.0));
        let bresp = ui.interact(br, egui::Id::unique(id), Sense::click());
        app.auto.add(id, br, label);
        p.rect_stroke(br, 0.0, Stroke::new(1.0, if bresp.hovered() { pal.accent } else { pal.raise }), StrokeKind::Inside);
        p.galley_with_override_text_color(br.center() - galley.size() / 2.0, galley, if bresp.hovered() { pal.accent } else { pal.soft });
        right = br.min.x - 12.0;
        clicked = bresp.clicked();
    }
    // the state in words where there is room, else the dot alone
    // a narrow panel says the short form of the warning before it falls back to the dot alone
    let state = if port.is_none() && right - p.layout_no_wrap(state.clone(), Tokens::ui(12.0), colour).size().x - 18.0 <= chip_end {
        tl!("not connected").to_string()
    } else {
        state
    };
    let words = p.layout_no_wrap(state.clone(), Tokens::ui(12.0), colour);
    let dot_x = if right - words.size().x - 18.0 > chip_end {
        let sr = p.text(pos2(right, bar.center().y), Align2::RIGHT_CENTER, &state, Tokens::ui(12.0), colour);
        sr.min.x - 9.0
    } else {
        (chip_end + right + 6.0) / 2.0
    };
    p.circle_filled(pos2(dot_x, bar.center().y), 3.5, colour);
    if port.is_none() {
        // the warning is the way in: a click opens the window that connects an agent
        let hit = Rect::from_min_max(pos2((dot_x - 8.0).min(right - 24.0), bar.min.y + 6.0), pos2(right, bar.max.y - 6.0));
        let wresp = ui.interact(hit, egui::Id::unique("hyprcut-agent-connect-state"), Sense::click()).on_hover_text(tl!("Connect an Agent…"));
        wresp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("agent not connected: Connect an Agent…")));
        app.auto.add_response("agent.connect", &wresp, tl!("agent not connected: Connect an Agent…"));
        if wresp.hovered() {
            p.line_segment([pos2(dot_x + 6.0, bar.center().y + 9.0), pos2(right, bar.center().y + 9.0)], Stroke::new(1.0, colour));
        }
        if wresp.clicked() {
            connect::open();
        }
    }
    if clicked {
        if running {
            stop(panel);
            panel.cancel = true;
            panel.log.push(Line::Problem(tl!("stopped").to_string()));
        } else {
            new_chat(panel);
        }
    }

    // ---- what was said and done, newest at the bottom
    let foot = Rect::from_min_max(pos2(rect.min.x, rect.max.y - FOOT_H), rect.max);
    let line = Rect::from_min_max(pos2(rect.min.x, foot.min.y - INPUT_H), pos2(rect.max.x, foot.min.y));
    let mut log = Rect::from_min_max(bar.left_bottom(), line.right_top());
    // an install card stays in view above the log, which scrolls under it
    if panel.card.is_some() && log.height() > 60.0 {
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(log.shrink2(vec2(14.0, 10.0))).id_salt("hyprcut-agent-card"));
        install_card(app, &mut cui, &pal, panel);
        log.min.y = cui.min_rect().max.y.min(log.max.y);
    }
    let mut picked: Option<&'static str> = None;
    if log.height() > 20.0 {
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(log.shrink2(vec2(14.0, 10.0))).id_salt("hyprcut-agent-log"));
        egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(!panel.log.is_empty()).show(&mut lui, |ui| {
            if panel.log.is_empty() {
                let hello = match (port, &failed) {
                    (Some(_), _) => tl!("Say what you want done to the open film, or start from one of these. A click puts it in the request line: send it as it is, or change it first.").to_string(),
                    (None, Some(why)) => tlf!("Agents are let in, but the connection could not start. {why}", why),
                    (None, None) => tl!("No agent is connected yet. Tokigami lets agents in only when you say so: Connect an Agent… shows how, in a minute.").to_string(),
                };
                ui.label(egui::RichText::new(hello).font(Tokens::ui(13.0)).color(pal.soft));
                if port.is_none() {
                    ui.add_space(8.0);
                    let key = app.session.shortcuts.display(filmcraft_engine::hyprcut_agents::CONNECT).unwrap_or_default();
                    let label = if key.is_empty() { tl!("Connect an Agent…").to_string() } else { format!("{}  {key}", tl!("Connect an Agent…")) };
                    let b = ui.button(egui::RichText::new(label).font(Tokens::ui(13.0)));
                    app.auto.add_response("agent.connectButton", &b, tl!("Connect an Agent…"));
                    if b.clicked() {
                        connect::open();
                    }
                }
                if port.is_some() {
                    ui.add_space(8.0);
                    picked = preset_buttons(app, ui, &pal).or(picked);
                }
            }
            let mut i = 0;
            while i < panel.log.len() {
                // a run of editor steps folds into one row: "12 steps, 9 changes"; a click opens it
                if matches!(panel.log[i], Line::Did(_)) {
                    let first = i;
                    while i < panel.log.len() && matches!(panel.log[i], Line::Did(_)) {
                        i += 1;
                    }
                    let steps: Vec<&str> = panel.log[first..i].iter().filter_map(|l| if let Line::Did(t) = l { Some(t.as_str()) } else { None }).collect();
                    let live = running && i == panel.log.len();
                    let open = panel.open_steps.contains(&first);
                    let summary = steps_summary(&steps, live);
                    let row = ui.add(
                        egui::Button::new(egui::RichText::new(format!("{}  {summary}", if open { "▾" } else { "▸" })).font(Tokens::ui(13.0)).color(pal.soft))
                            .frame(false),
                    );
                    app.auto.add(&format!("agent.steps.{first}"), row.rect, if open { tl!("Hide steps") } else { tl!("Show steps") });
                    if row.clicked() && !panel.open_steps.remove(&first) {
                        panel.open_steps.insert(first);
                    }
                    if open {
                        for step in &steps {
                            ui.label(egui::RichText::new(format!("    {step}")).font(Tokens::ui(12.0)).color(pal.dim));
                        }
                    }
                    ui.add_space(4.0);
                    continue;
                }
                let (mark, text, color) = match &panel.log[i] {
                    Line::You(t) => (format!("{}  ", tl!("you")), t, pal.accent),
                    Line::Agent(t) | Line::More(t) => (String::new(), t, pal.text),
                    Line::Did(t) => (format!("{}  ", tl!("ran")), t, pal.dim),
                    Line::Problem(t) => (format!("{}  ", tl!("problem")), t, pal.warn),
                    Line::Note(t) => (String::new(), t, pal.dim),
                };
                ui.label(egui::RichText::new(format!("{mark}{text}")).font(Tokens::ui(13.0)).color(color));
                ui.add_space(4.0);
                i += 1;
            }
            if running {
                let dots = ".".repeat(1 + (t * 2.0) as usize % 3);
                ui.label(egui::RichText::new(format!("{}{dots}", tl!("working"))).font(Tokens::ui(13.0)).color(pal.soft));
            }
        });
    }

    if let Some(text) = picked {
        // AG-11: a preset that is one fixed command runs at once, no model
        let label = presets::PRESETS.iter().find(|(_, t)| *t == text).map_or("", |(l, _)| *l);
        match presets::direct(label, &app.session) {
            Some((cmd, params)) => {
                panel.log.push(Line::You(label.to_string()));
                panel.log.push(Line::Did(format!("{cmd} (no model needed)")));
                match app.session.execute(cmd, params) {
                    Ok(_) => panel.log.push(Line::Agent(tl!("Done. One Ctrl+Z takes it back.").to_string())),
                    Err(e) => panel.log.push(Line::Problem(e.to_string())),
                }
            }
            None => {
                panel.input = text.to_string();
                panel.focus = true;
            }
        }
    }

    // ---- the request line
    p.line_segment([line.left_top(), line.right_top()], Stroke::new(1.0, pal.raise));
    let field = Rect::from_min_max(pos2(line.min.x + 12.0, line.min.y + 8.0), pos2(line.max.x - 12.0, line.max.y - 8.0));
    let id = egui::Id::unique("hyprcut-agent-input");
    let focused = ui.memory(|m| m.has_focus(id));
    p.rect_filled(field, 0.0, pal.well);
    p.rect_stroke(field, 0.0, Stroke::new(1.0, if focused { pal.accent } else { pal.raise }), StrokeKind::Inside);
    p.text(pos2(field.min.x + 10.0, field.center().y), Align2::LEFT_CENTER, "›", Tokens::ui(16.0), pal.accent);
    let inner = Rect::from_min_max(pos2(field.min.x + 26.0, field.min.y + 4.0), pos2(field.max.x - 8.0, field.max.y - 4.0));
    let edit = egui::TextEdit::singleline(&mut panel.input)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(Tokens::ui(14.0))
        .text_color(pal.text)
        .hint_text(if running { tl!("working… you can type the next request") } else { tl!("what should be done?") })
        .desired_width(inner.width());
    let resp = ui.put(inner, edit);
    app.auto.add("agent.input", field, "Agent");
    if std::mem::take(&mut panel.focus) {
        resp.request_focus();
    }
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let keys = if running { tl!("ctrl+. stop · ctrl+j hide (it keeps working)") } else { tl!("enter send · ctrl+j hide · ctrl+z undo") };
    p.with_clip_rect(foot).text(pos2(foot.min.x + 14.0, foot.center().y), Align2::LEFT_CENTER, keys, Tokens::ui(11.0), pal.dim);

    if enter && !running {
        let prompt = panel.input.trim().to_string();
        if submit(app, panel, prompt).is_ok() {
            panel.input.clear();
            resp.request_focus();
        }
    }
}

/// Sends one request (Enter in the request line, or `hyprcut.agent.send`): the film as it is now,
/// read from memory (no drive on the window's thread), then the agent, then its turn opens.
fn submit(app: &mut FilmcraftApp, panel: &mut Panel, prompt: String) -> Result<(), String> {
    if panel.running.load(Ordering::Relaxed) {
        return Err(tl!("The agent is working: stop it first.").to_string());
    }
    if prompt.is_empty() {
        return Err(tl!("Nothing to send: the request is empty.").to_string());
    }
    if filmcraft_engine::hyprcut_agent_turn::proposal(&app.session).is_some() {
        let keys = |id: &str| app.session.shortcuts.display(id).unwrap_or_default();
        use filmcraft_engine::hyprcut_agent_turn as turn;
        return Err(tlf!(
            "The agent's last proposal is still waiting: accept it ({accept}) or reject it ({reject}) first.",
            accept = keys(turn::ACCEPT),
            reject = keys(turn::REJECT)
        ));
    }
    let Some(plug) = reach(app) else {
        connect::open();
        return Err(connect::not_connected_error(app));
    };

    panel.started = Some(std::time::Instant::now());
    let film = app.session.execute("hyprcut.agent.context", json!({})).ok().and_then(|v| v["film"].as_str().map(str::to_string)).unwrap_or_default();
    new_film_new_chat(app, panel);
    if !send(panel, &plug, prompt.clone(), &film) {
        return Err(tl!("The agent did not start: see the agent tab.").to_string());
    }
    begin_turn(app, panel, &prompt);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use agents::ARG_LIMIT;

    fn claude() -> Agent {
        agents::find("claude").unwrap()
    }
    fn codex() -> Agent {
        agents::find("codex").unwrap()
    }

    #[test]
    fn the_stream_gives_the_words_the_commands_and_the_conversation_id() {
        let (lines, id) = read_line(claude(), r#"{"type":"system","subtype":"init","session_id":"abc"}"#);
        assert!(lines.is_empty());
        assert_eq!(id.as_deref(), Some("abc"));
        let said = r#"{"type":"assistant","message":{"content":[{"type":"text","text":" Lowered two clips. "},{"type":"tool_use","name":"mcp__tokigami__command_run","input":{"id":"clip.audioGain","params":{"db":-6}}}]}}"#;
        let (lines, _) = read_line(claude(), said);
        assert_eq!(lines, [Line::Agent("Lowered two clips.".into()), Line::Did(r#"clip.audioGain {"db":-6}"#.into())]);
        let (lines, _) =
            read_line(claude(), r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__tokigami__sequence_inspect","input":{}}]}}"#);
        assert_eq!(lines, [Line::Did("sequence_inspect".into())]);
        // another tool's `command` is not an editor command
        let (lines, _) = read_line(claude(), r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"/a"}}]}}"#);
        assert_eq!(lines, [Line::Did(r#"Read {"file_path":"/a"}"#.into())]);
    }

    #[test]
    fn an_error_result_is_shown_and_a_good_one_is_not_said_twice() {
        let (lines, _) = read_line(claude(), r#"{"type":"result","subtype":"success","is_error":false,"result":"Lowered two clips."}"#);
        assert!(lines.is_empty());
        let (lines, _) = read_line(claude(), r#"{"type":"result","is_error":true,"result":"Not logged in"}"#);
        assert_eq!(lines, [Line::Problem("Not logged in".into())]);
        assert!(read_line(claude(), "not json").0.is_empty());
    }

    fn request<'a>(choice: &'a Choice, resume: Option<&'a str>) -> Request<'a> {
        Request {
            choice,
            program: choice.agent.program,
            cli: "/bin/filmcraft-cli",
            plug: &Plug::Bridge(9886),
            prompt: "cut here",
            resume,
            dir: std::path::Path::new("/tmp"),
        }
    }

    #[test]
    fn a_folded_run_counts_only_the_steps_that_change_the_film() {
        let steps =
            ["sequence_inspect", r#"command_list {"filter":"x"}"#, r#"transcript.search {"query":"um"}"#, r#"sequence.applyVideoTransition {"clip":1}"#];
        let row = steps_summary(&steps, true);
        assert!(row.starts_with("4 steps, 1 change"), "{row}");
        assert!(row.ends_with("apply video transition"), "{row}");
        assert!(steps_summary(&steps[..3], false).contains("only looked"));
        let sheet = ["hyprcut.sheet {}", r#"hyprcut.sheet.apply {"dryRun":true,"sheet":"x"}"#, r#"hyprcut.sheet.edit {"edits":"c1#ab start 2"}"#];
        assert!(steps_summary(&sheet, false).starts_with("3 steps, 1 change"), "a sheet read and a dry run are looks");
    }

    #[test]
    fn claude_gets_only_the_editor_plug_and_carries_on_a_conversation() {
        let choice = Choice { agent: claude(), model: Some("sonnet".into()) };
        let (program, args) = agent_command(&request(&choice, Some("abc")));
        assert_eq!(program, "claude");
        let at = |flag: &str| args.iter().position(|a| a == flag).map(|i| args[i + 1].clone());
        assert_eq!(at("-p").as_deref(), Some("cut here"));
        assert_eq!(at("--allowedTools").as_deref(), Some("mcp__tokigami,Read,Grep"));
        assert_eq!(at("--tools").as_deref(), Some("Read,Grep"));
        assert_eq!(at("--resume").as_deref(), Some("abc"));
        assert_eq!(at("--model").as_deref(), Some("sonnet"));
        assert!(args.iter().any(|a| a == "--strict-mcp-config"));
        assert!(at("--mcp-config").is_some_and(|c| c.contains("127.0.0.1:9886") && c.contains("/bin/filmcraft-cli") && !c.contains("TOKEN")));
        let default = Choice { agent: claude(), model: None };
        let args = agent_command(&request(&default, None)).1;
        assert!(!args.iter().any(|a| a == "--resume" || a == "--model"));
    }

    #[test]
    fn codex_gets_the_plug_no_shell_and_a_read_only_sandbox() {
        let choice = Choice { agent: codex(), model: Some("gpt-6.2-sol".into()) };
        let (program, args) = agent_command(&request(&choice, None));
        assert_eq!(program, "codex");
        let at = |flag: &str| args.iter().position(|a| a == flag).map(|i| args[i + 1].clone());
        assert_eq!(args.first().map(String::as_str), Some("exec"));
        assert_eq!(at("-s").as_deref(), Some("read-only"));
        assert_eq!(at("--disable").as_deref(), Some("shell_tool"));
        assert_eq!(at("-m").as_deref(), Some("gpt-6.2-sol"));
        let settings: Vec<&String> = args.iter().zip(args.iter().skip(1)).filter(|(a, _)| *a == "-c").map(|(_, b)| b).collect();
        assert!(settings.iter().any(|c| c.starts_with("mcp_servers.tokigami.command=") && c.contains("/bin/filmcraft-cli")));
        assert!(settings.iter().any(|c| c.contains("127.0.0.1:9886")));
        // the brief opens a new conversation; a carried-on one gets the request alone, after its id
        assert!(args.last().is_some_and(|p| p.starts_with("You are the agent inside Tokigami") && p.ends_with("cut here")));
        let args = agent_command(&request(&choice, Some("t1"))).1;
        assert_eq!(args[args.len() - 3..], ["resume", "t1", "cut here"]);
    }

    #[test]
    fn the_codex_stream_gives_the_words_the_commands_the_id_and_the_problems() {
        assert_eq!(read_line(codex(), r#"{"type":"thread.started","thread_id":"t1"}"#).1.as_deref(), Some("t1"));
        let call = r#"{"type":"item.started","item":{"id":"item_1","type":"mcp_tool_call","server":"tokigami","tool":"command_run","arguments":{"id":"clip.audioGain","params":{"db":-6}},"status":"in_progress"}}"#;
        assert_eq!(read_line(codex(), call).0, [Line::Did(r#"clip.audioGain {"db":-6}"#.into())]);
        // the finished call is not shown again
        assert!(read_line(codex(), &call.replace("item.started", "item.completed")).0.is_empty());
        let said = r#"{"type":"item.completed","item":{"id":"item_2","type":"agent_message","text":" Lowered two clips. "}}"#;
        assert_eq!(read_line(codex(), said).0, [Line::Agent("Lowered two clips.".into())]);
        assert_eq!(read_line(codex(), r#"{"type":"turn.failed","error":{"message":"usage limit"}}"#).0, [Line::Problem("usage limit".into())]);
    }

    #[test]
    fn codex_lists_only_the_models_it_shows() {
        let cache = r#"{"models":[{"slug":"a","visibility":"list"},{"slug":"b","visibility":"hide"},{"slug":"c"}]}"#;
        assert_eq!(codex_models_from(cache), ["a", "c"]);
        assert!(codex_models_from("not json").is_empty());
    }

    /// A fake agent: a shell script, started as the panel starts an agent.
    fn fake(script: &str) -> Child {
        let mut c = Command::new("sh");
        c.args(["-c", script]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        own_group(&mut c);
        c.spawn().unwrap()
    }

    /// `f` on a thread, or None when it does not finish in 20 seconds (it hung).
    fn in_time<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        rx.recv_timeout(std::time::Duration::from_secs(20)).ok()
    }

    #[test]
    fn an_agent_that_floods_its_error_output_still_finishes_its_turn() {
        let mut child = fake(r#"head -c 1000000 /dev/zero | tr '\0' x >&2; echo '{"type":"result","is_error":true,"result":"done"}'"#);
        let (out, err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        let read = in_time(move || {
            let mut lines = Vec::new();
            let r = read_agent(claude(), out, err, |l, _| lines.extend(l));
            (r, lines)
        });
        stop_child(&mut child);
        let ((said, errors), lines) = read.expect("the turn hung on a full error pipe");
        assert!(said && lines.contains(&Line::Problem("done".into())), "{lines:?}");
        assert!(errors.len() <= ERRORS_KEPT && errors.ends_with('x'), "only the end of the error output is kept");
    }

    #[test]
    fn stopping_an_agent_leaves_none_of_its_processes() {
        let mut child = fake("sleep 30 & sleep 30");
        let group = child.id();
        std::thread::sleep(std::time::Duration::from_millis(200));
        stop_child(&mut child);
        let alive = || Command::new("kill").args(["-0", "--", &format!("-{group}")]).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
        let t0 = std::time::Instant::now();
        while alive() && t0.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(!alive(), "a process of the agent's group is still running");
    }

    #[test]
    fn a_long_request_never_goes_into_one_argument() {
        let notes = "a note about the film. ".repeat(14_000); // about 300 KB
        for agent in AGENTS {
            let choice = Choice { agent, model: None };
            for resume in [None, Some("t1")] {
                let r = Request { prompt: &notes, ..request(&choice, resume) };
                let launch = (agent.launch)(&r);
                let longest = launch.args.iter().map(String::len).max().unwrap_or(0);
                assert!(longest < ARG_LIMIT, "{}: an argument of {longest} bytes", agent.key);
                let carried = launch.stdin.as_deref().is_some_and(|t| t.contains(&notes)) || launch.files.iter().any(|(_, t)| t.contains(&notes));
                assert!(carried, "{}: the request reaches the agent on stdin or in a file", agent.key);
            }
        }
    }

    #[test]
    fn a_big_model_list_is_read_whole() {
        let script = "head -c 1000000 /dev/zero | tr '\\0' x; echo; echo model-a".to_string();
        let text = in_time(move || output_of("sh", &["-c", &script], std::path::Path::new("/tmp"), std::time::Duration::from_secs(15))).expect("hung");
        assert!(text.is_some_and(|t| t.ends_with("model-a\n")));
    }

    #[test]
    fn a_choice_is_kept_and_read_back() {
        let choice = Choice { agent: codex(), model: Some("x".into()) };
        assert_eq!(Choice::from_json(&choice.to_json()), choice);
        assert_eq!(Choice::from_json(&serde_json::json!({})), Choice { agent: claude(), model: None });
    }
}
