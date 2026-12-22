// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: connect an agent from inside the app, in a minute, without the docs (agent setup,
//! 19 Dec 2026).
//!
//! The first outside tester met a warning in the agent panel that said "no control door", did
//! nothing when clicked, and meant nothing to him; the site had no page for it, and the setting it
//! needed was missing from Edit › Preferences. Now the panel says "agent not connected", and a
//! click opens this window, which holds the whole setup:
//!
//! 1. **Let agents use Tokigami** (Settings › AI Integrations, `integrations.connectAgents`). The
//!    window's Turn On sets it through [`filmcraft_engine::Session::set_agent_settings`], the same
//!    path OK in Settings takes, and only for the person: control input is refused, as Settings
//!    refuses it, so an agent can never let itself in. With it on, the agent panel works at once:
//!    its agent reaches the window through the agent link (`hyprcut_agent::reach`).
//! 2. **Add Tokigami to your agent**, once per machine, for an agent in a terminal: the line each
//!    agent takes ([`filmcraft_engine::hyprcut_agents::mcp_line`], the same lines the VO cut and
//!    rough cut cards show), with a copy button. The agents found on this computer come first;
//!    which are found is the agent panel's own list, looked up off the window's thread.
//!
//! The window closes itself when an agent connects ([`heard`], hooked into the control channel)
//! and says "Agent connected" in the status bar. Settings › AI Integrations shows step 2 too
//! ([`settings_steps`]) until an agent has connected.
//!
//! Let in is not yet connected: the link can fail to start (its port is taken, its token file can't
//! be written, there is no data folder). The window and the panel then say why and what to do
//! ([`problem`]), instead of "Starting the connection…" for ever (22 Dec 2026).
//!
//! Hooks: `hyprcut_agent::show` draws the window ([`show`]); `hyprcut_agent::command` answers
//! [`CONNECT`] ([`command`]); `app/control.rs` calls [`heard`] for each request;
//! `panels/settings.rs` calls [`settings_steps`]. Automation ids: `agentConnect.turnOn`,
//! `agentConnect.copy.<agent>`, `agentConnect.settings`, `agentConnect.readMore`,
//! `agentConnect.close`.

use std::cell::Cell;
use std::time::{Duration, Instant};

use craft::automation::agents::LinkProblem;
use filmcraft_engine::hyprcut_agents::{CONNECT, KNOWN, mcp_line};
use filmcraft_engine::hyprcut_workflow::{MCP_NAME, sh_quote};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::hyprcut::Tokens;

/// How long "Connected" stays in the window before it closes itself.
const CLOSE_AFTER: Duration = Duration::from_millis(1600);

thread_local! {
    /// The window is up.
    static OPEN: Cell<bool> = const { Cell::new(false) };
    /// It was opened since it was last drawn: its first button takes the keyboard.
    static FRESH: Cell<bool> = const { Cell::new(false) };
    /// When it was opened: an agent heard after that connected while it was up.
    static OPENED: Cell<Option<Instant>> = const { Cell::new(None) };
    /// When an agent last reached this window through the agent link.
    static HEARD: Cell<Option<Instant>> = const { Cell::new(None) };
    /// What the last Turn On said when it could not.
    static PROBLEM: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The agent panel's state word while no agent can reach the window.
pub fn not_connected() -> &'static str {
    tl!("agent not connected")
}

/// The panel's state word while agents are let in but the connection could not start.
pub fn failed() -> &'static str {
    tl!("agent can't connect")
}

/// Why no agent can reach the window although agents are let in, and what to do about it; None
/// while agents are not let in, the connection runs, or it is still starting.
pub fn problem(app: &FilmcraftApp) -> Option<String> {
    match door(app) {
        Door::Failed(why) => Some(why),
        _ => None,
    }
}

/// A link problem in plain words, with what to do.
fn problem_words(problem: &LinkProblem) -> String {
    match problem {
        LinkProblem::Listen { port, error } if *port != 0 => {
            tlf!(
                "Port {port} is in use by another program ({error}). In Settings › AI Integrations set Control Port to 0, and Tokigami picks a free one.",
                port,
                error
            )
        }
        LinkProblem::PortOutOfRange(port) => {
            tlf!("Control Port {port} is not a port. In Settings › AI Integrations set it to 0, and Tokigami picks a free one.", port)
        }
        LinkProblem::NotAllowed => tl!("Allow Agent Control is off in Tokigami's preferences file. Turn it on in Settings › AI Integrations.").to_string(),
        LinkProblem::NoSettingsFolder => {
            tl!("Tokigami has no data folder to keep the connection in (no home folder). Start it with --data-dir FOLDER.").to_string()
        }
        LinkProblem::TokenFile(error) | LinkProblem::TokenFileTimeout(error) => {
            tlf!(
                "Tokigami could not write the connection's key in its data folder: {error}. Check that you can write to that folder; Tokigami tries again by itself.",
                error
            )
        }
        other => crate::hyprcut_names::shown_owned(tlf!("{other} Tokigami tries again by itself.", other)),
    }
}

/// The answer to a request sent while no agent can reach the window.
pub fn not_connected_error(app: &FilmcraftApp) -> String {
    if let Some(why) = problem(app) {
        return tlf!("Agents are let in, but the connection could not start. {why}", why);
    }
    let key = app.session.shortcuts.display(CONNECT).unwrap_or_default();
    tlf!("No agent is connected yet. Connect an Agent… ({key}) shows how; the window is open now.", key)
}

/// Opens the window.
pub fn open() {
    if !OPEN.replace(true) {
        FRESH.set(true);
        OPENED.set(Some(Instant::now()));
        PROBLEM.set(None);
    }
}

fn close() {
    OPEN.set(false);
    OPENED.set(None);
}

/// Whether the window is up.
pub fn is_open() -> bool {
    OPEN.get()
}

/// Hook, `app/control.rs`, once per control request: an agent reached this window. Only a request
/// while the agent link runs counts; a `--control` launch serves its own port for the launcher's
/// tools, and a test harness has no link at all.
pub fn heard(app: &FilmcraftApp) {
    let status = app.agents.status();
    if crate::hyprcut::enabled() && status.port.is_some() && !status.launch_flags {
        HEARD.set(Some(Instant::now()));
    }
}

/// Whether an agent reached the window through the agent link in this run.
fn ever_heard() -> bool {
    HEARD.get().is_some()
}

/// An agent connected since the window opened, and when.
fn connected_since_open() -> Option<Instant> {
    match (OPENED.get(), HEARD.get()) {
        (Some(opened), Some(heard)) if heard >= opened => Some(heard),
        _ => None,
    }
}

/// Where letting agents in stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Door {
    /// `--control` serves the window's own port (the launcher): nothing to turn on.
    Launch,
    /// The suite's launcher decides who may connect, not these settings.
    Launcher,
    /// This build can't take agents in a window (a Nightly launch).
    Cannot,
    /// Agents are let in; the link listens on this port (None while it starts).
    On(Option<u16>),
    /// Agents are let in, but the link could not start: why, and what to do.
    Failed(String),
    /// Agents are not let in yet.
    Off,
}

fn door(app: &FilmcraftApp) -> Door {
    if app.control_status.as_ref().is_some_and(|c| c.error.is_none()) {
        return Door::Launch;
    }
    let status = app.agents.status();
    if status.launch_flags {
        return Door::Launch;
    }
    if !app.agents.can_take_agents() {
        return Door::Cannot;
    }
    if app.agents.mcp_flag() && !app.agents.allowed(&app.session.prefs.integrations) {
        return Door::Launcher;
    }
    if !app.agents.allowed(&app.session.prefs.integrations) {
        return Door::Off;
    }
    match (status.port, &status.problem) {
        (None, Some(problem)) => Door::Failed(problem_words(problem)),
        (port, _) => Door::On(port),
    }
}

/// The command an agent runs to reach Tokigami, ready to paste: bare when it is on the PATH, else
/// its full path, quoted.
fn cli() -> String {
    let named = crate::hyprcut_names::cli();
    if named.contains('/') { sh_quote(named) } else { named.to_string() }
}

/// Each known agent: its key, the name people see, whether it is on this computer, and the line
/// that adds Tokigami to it. The ones found come first, in the table's order.
fn agent_lines(app: &FilmcraftApp) -> Vec<(&'static str, &'static str, bool, String)> {
    let found = super::installed_keys(app);
    let cli = cli();
    let mut rows: Vec<_> = KNOWN.iter().map(|(key, name, _)| (*key, *name, found.contains(key), mcp_line(key, MCP_NAME, &cli).unwrap_or_default())).collect();
    rows.sort_by_key(|row| !row.2);
    rows
}

/// Turn On: lets agents use Tokigami, as Settings › AI Integrations does on OK. Only the person:
/// a click or key that control input made is refused, so an agent can't let itself in.
fn turn_on(app: &mut FilmcraftApp) -> Result<(), String> {
    if app.synthetic_pass || app.engine_call {
        return Err(tl!("Only you can let agents in: an agent or a script can't turn this on.").to_string());
    }
    let mut agents = app.session.prefs.integrations.clone();
    agents.connect_agents = true;
    app.session.set_agent_settings(agents).map_err(|e| tlf!("Could not save the setting: {e}", e))
}

/// The answer to [`CONNECT`], for the control channel and tests.
fn state(app: &FilmcraftApp) -> Value {
    let door = door(app);
    let (on, port, by) = match &door {
        Door::Launch => (true, app.control_status.as_ref().map(|c| c.port).or(app.agents.status().port), "launch"),
        Door::Launcher => (false, None, "launcher"),
        Door::Cannot => (false, None, "cannot"),
        Door::On(port) => (true, *port, "settings"),
        Door::Failed(_) => (true, None, "settings"),
        Door::Off => (false, None, "settings"),
    };
    let agents: Vec<Value> =
        agent_lines(app).into_iter().map(|(key, name, found, line)| json!({"agent": key, "name": name, "installed": found, "line": line})).collect();
    json!({
        "open": is_open(),
        "agentsAllowed": on,
        "decidedBy": by,
        "port": port,
        "connected": ever_heard(),
        "panelReady": super::reach(app).is_some(),
        "problem": match &door {
            Door::Failed(why) => Value::from(why.as_str()),
            _ => Value::Null,
        },
        "agents": agents,
        "note": if matches!(door, Door::Failed(_)) {
            tl!("Agents are let in, but the connection could not start: problem says why and what to do.")
        } else if on {
            tl!("Agents may use this window. An agent in a terminal needs Tokigami added once: the line for it is under agents.")
        } else {
            tl!("Agents are not let in yet. Only the person can turn that on: Turn On in this window, or Settings › AI Integrations.")
        },
    })
}

/// Hook, `hyprcut_agent::command`: [`CONNECT`] opens the window, `{"open": false}` closes it; both
/// answer where the connection stands.
pub fn command(app: &mut FilmcraftApp, params: &Value) -> Result<Value, String> {
    if params.get("open").and_then(Value::as_bool) == Some(false) {
        close();
    } else {
        open();
    }
    Ok(state(app))
}

/// Hook, `hyprcut_agent::show`: the window, while it is up.
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if !crate::hyprcut::enabled() || !is_open() {
        return;
    }
    if let Some(at) = connected_since_open() {
        if at.elapsed() >= CLOSE_AFTER {
            close();
            app.status(tl!("Agent connected.").to_string());
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(200));
    }
    let fresh = FRESH.replace(false);
    let pal = crate::hyprcut::palette();
    let door = door(app);
    let mut shut = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let mut run: Option<(&'static str, Value)> = None;
    let mut window_open = true;
    egui::Window::new(tl!("Connect an agent"))
        .id(egui::Id::unique("hyprcut-agent-connect"))
        .open(&mut window_open)
        .default_width(620.0)
        .min_width(560.0)
        .resizable(false)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            if connected_since_open().is_some() {
                ui.label(egui::RichText::new(tl!("Connected. Your agent can work in Tokigami now.")).font(Tokens::ui(15.0)).color(pal.text));
                return;
            }
            ui.label(
                egui::RichText::new(tl!(
                    "An agent on this computer (Claude Code, Codex and others) can cut in Tokigami: in the agent panel (Ctrl+J), or from its own terminal. Set it up once:"
                ))
                .color(pal.soft),
            );
            ui.add_space(4.0);

            // 1: let agents in
            step(ui, &pal, 1, tl!("Let agents use Tokigami"));
            let mut first: Option<egui::Response> = None;
            match &door {
                Door::Off => {
                    ui.label(tl!("Off. Tokigami lets agents in only when you say so. This is Settings › AI Integrations › Let AI agents use this window."));
                    let b = ui.button(egui::RichText::new(tl!("Turn On")).font(Tokens::ui(13.0)));
                    app.auto.add_response("agentConnect.turnOn", &b, tl!("Turn On"));
                    if b.clicked() {
                        PROBLEM.set(turn_on(app).err());
                    }
                    first = Some(b);
                }
                Door::On(port) => {
                    let words = match port {
                        Some(port) => tlf!("On. Agents on this computer can reach this window (port {port}). The agent panel works now.", port),
                        None => tl!("On. Starting the connection…").to_string(),
                    };
                    ui.label(egui::RichText::new(format!("✓ {words}")).color(pal.text));
                }
                Door::Failed(why) => {
                    ui.label(egui::RichText::new(tl!("On, but the connection could not start, so no agent can reach this window yet.")).color(pal.warn));
                    ui.add(egui::Label::new(egui::RichText::new(why).color(pal.text)).wrap());
                }
                Door::Launch => {
                    ui.label(egui::RichText::new(format!("✓ {}", tl!("On. This Tokigami was started with its own agent connection: nothing to turn on."))).color(pal.text));
                }
                Door::Launcher => {
                    ui.label(tl!("Your launcher decides whether agents may connect. Turn them on there."));
                }
                Door::Cannot => {
                    ui.label(crate::hyprcut_names::agents_headless(tl!("This window can't take AI agents.")));
                }
            }
            if let Some(problem) = PROBLEM.with_borrow(Clone::clone) {
                ui.label(egui::RichText::new(problem).color(pal.warn));
            }
            ui.add_space(4.0);

            // 2: add Tokigami to the agent, once per machine
            step(ui, &pal, 2, tl!("Add Tokigami to your agent, once. Run its line in a terminal:"));
            ui.label(egui::RichText::new(tl!("Only for an agent you start in a terminal. The agent panel needs step 1 alone.")).color(pal.dim));
            let copied = agent_rows(app, ui, &pal, "agentConnect");
            if first.is_none() {
                first = copied;
            }
            ui.add_space(4.0);

            // 3: try it
            step(ui, &pal, 3, tl!("Ask your agent about the open film. This window closes when it connects."));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let s = ui.button(tl!("Open Settings"));
                app.auto.add_response("agentConnect.settings", &s, tl!("Open Settings"));
                if s.clicked() {
                    run = Some(("app.settings.integrations", json!({})));
                }
                let r = ui.button(tl!("Read More"));
                app.auto.add_response("agentConnect.readMore", &r, tl!("Read More"));
                if r.clicked() {
                    run = Some((filmcraft_engine::hyprcut_site::OPEN, json!({"page": "agents"})));
                }
                let c = ui.button(tl!("Close"));
                app.auto.add_response("agentConnect.close", &c, tl!("Close"));
                if c.clicked() {
                    shut = true;
                }
                if first.is_none() {
                    first = Some(c);
                }
            });
            if fresh && let Some(first) = first {
                first.request_focus();
            }
        });
    ctx.accesskit_node_builder(egui::Id::unique("hyprcut-agent-connect-live"), |node| {
        node.set_role(egui::accesskit::Role::Status);
        node.set_live(if fresh || connected_since_open().is_some() { egui::accesskit::Live::Polite } else { egui::accesskit::Live::Off });
        node.set_label(if connected_since_open().is_some() { tl!("Connected.") } else { tl!("Connect an agent") });
    });
    if shut || !window_open {
        close();
    }
    if let Some((id, params)) = run {
        if id == "app.settings.integrations" {
            close();
        }
        if let Err(e) = crate::menus::invoke_command(app, ctx, id, params) {
            app.status(e);
        }
    }
}

/// A step's number and heading.
fn step(ui: &mut egui::Ui, pal: &crate::hyprcut::Palette, n: u32, words: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(format!("{n}")).font(Tokens::ui(13.0)).color(pal.accent).strong());
        ui.label(egui::RichText::new(words).font(Tokens::ui(13.5)).color(pal.text));
    });
}

/// One row per agent: its name, whether it is on this computer, its line and a copy button. Ids
/// are `<prefix>.copy.<agent>`. Answers the first copy button, to take the keyboard.
fn agent_rows(app: &mut FilmcraftApp, ui: &mut egui::Ui, pal: &crate::hyprcut::Palette, prefix: &str) -> Option<egui::Response> {
    let mut first = None;
    let mut rows = agent_lines(app);
    let none_found = !rows.iter().any(|r| r.2);
    // the agents on this computer, when there are any; all of them when there are none
    rows.retain(|r| r.2 || none_found);
    let width = ui.available_width().min(600.0);
    for (key, name, found, line) in rows {
        let (mark, colour) = if found { (tl!("on this computer"), pal.soft) } else { (tl!("not found"), pal.dim) };
        let b = ui
            .allocate_ui_with_layout(egui::vec2(width, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(name).font(Tokens::ui(13.0)).color(pal.text));
                ui.label(egui::RichText::new(mark).font(Tokens::ui(11.5)).color(colour));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.button(tl!("Copy"))).inner
            })
            .inner;
        let label = tlf!("Copy the line for {name}", name);
        app.auto.add_response(&format!("{prefix}.copy.{key}"), &b, &label);
        if b.clicked() {
            ui.ctx().copy_text(line.clone());
            app.status(tlf!("Copied. Paste it in a terminal to add Tokigami to {name}.", name));
        }
        egui::Frame::new().fill(pal.well).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
            ui.set_width(width - 16.0);
            ui.add(egui::Label::new(egui::RichText::new(&line).font(Tokens::mono(12.0)).color(if found { pal.text } else { pal.soft })).wrap());
        });
        if first.is_none() && (found || none_found) {
            first = Some(b);
        }
        ui.add_space(4.0);
    }
    if none_found {
        ui.label(egui::RichText::new(tl!("No agent found on this computer. The agent panel's menu installs one.")).color(pal.dim));
    }
    first
}

/// Hook, Settings › AI Integrations: until an agent has connected, the same install step as the
/// window, so the settings tell you what else to do.
pub fn settings_steps(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    if !crate::hyprcut::enabled() || ever_heard() {
        return;
    }
    let pal = crate::hyprcut::palette();
    ui.add_space(8.0);
    ui.label(egui::RichText::new(tl!("No agent has connected yet. For an agent you start in a terminal, add Tokigami to it once:")).color(pal.text));
    agent_rows(app, ui, &pal, "settings.agentConnect");
    ui.label(egui::RichText::new(tl!("The agent panel (Ctrl+J) needs only the switch above.")).color(pal.dim));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window closes itself only for an agent that reached it after it opened.
    #[test]
    fn an_agent_heard_before_the_window_opened_does_not_close_it() {
        HEARD.set(Some(Instant::now()));
        std::thread::sleep(Duration::from_millis(2));
        open();
        assert!(connected_since_open().is_none(), "an old connection is not this one");
        HEARD.set(Some(Instant::now()));
        assert!(connected_since_open().is_some());
        close();
        assert!(connected_since_open().is_none(), "closed, nothing is waiting");
    }

    /// Turn On lets agents in for the person, through the same save Settings uses; a click or key
    /// that control input made is refused, so an agent can't let itself in.
    #[test]
    fn only_the_person_can_turn_agents_on() {
        let mut app = FilmcraftApp::new(filmcraft_engine::Session::default(), &egui::Context::default());
        app.synthetic_pass = true;
        assert!(turn_on(&mut app).is_err(), "control input is refused");
        assert!(!app.session.prefs.integrations.connect_agents, "and changes nothing");
        app.synthetic_pass = false;
        turn_on(&mut app).unwrap();
        assert!(app.session.prefs.integrations.connect_agents, "the person's click lets agents in");
    }

    /// Agents let in, but the link's port is taken: the window's state, the panel's answer and the
    /// command's answer all say why and what to do, instead of "starting" for ever (22 Dec 2026).
    #[test]
    fn a_connection_that_cannot_start_says_why() {
        use craft::automation::agents::{AgentLink, AgentSwitch};
        let taken = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = FilmcraftApp::new(filmcraft_engine::Session::default(), &ctx);
        app.agents = crate::agents::Agents::new(AgentLink::new(Some(dir.path().to_path_buf()), "Tokigami test"), AgentSwitch::fixed(false, true));
        assert_eq!(door(&app), Door::Off);
        assert_eq!(problem(&app), None, "not let in is not a failure");

        app.session.prefs.integrations.connect_agents = true;
        app.session.prefs.integrations.control_port = u32::from(port);
        let settings = app.session.prefs.integrations.clone();
        app.agents.sync(&settings, &ctx);
        let why = problem(&app).expect("let in, nothing listens: the window says why");
        assert!(why.contains(&port.to_string()), "it names the port: {why}");
        let state = state(&app);
        assert_eq!(state["agentsAllowed"], true, "{state}");
        assert_eq!(state["panelReady"], false, "{state}");
        assert_eq!(state["problem"], why.as_str(), "{state}");
        assert!(not_connected_error(&app).contains(&why), "a request sent now gets the reason");

        // a free port: the same switch connects, and nothing is reported
        app.session.prefs.integrations.control_port = 0;
        let settings = app.session.prefs.integrations.clone();
        app.agents.sync(&settings, &ctx);
        assert!(matches!(door(&app), Door::On(Some(_))), "{:?}", door(&app));
        assert_eq!(problem(&app), None);
    }

    /// Edit › Preferences lists every page of the Settings window, AI Integrations among them: the
    /// menu's rows are kept by hand (`menus.rs`), and that page was left out of v0.1.0.
    #[test]
    fn preferences_lists_every_settings_page() {
        use craft::menu::{MenuRole, Node};
        fn ids(nodes: &[Node], out: &mut Vec<String>) {
            for node in nodes {
                match node {
                    Node::Item(item) => out.push(item.command.id.clone()),
                    Node::Submenu { children, .. } => ids(children, out),
                    _ => {}
                }
            }
        }
        let bar = crate::menu_model::build(&FilmcraftApp::new(filmcraft_engine::Session::default(), &egui::Context::default()));
        let edit = bar.menus.iter().find(|menu| menu.role == MenuRole::Edit).expect("an Edit menu");
        let mut rows = Vec::new();
        ids(&edit.children, &mut rows);
        for cat in filmcraft_engine::settings::categories() {
            let id = format!("app.settings.{}", cat.id);
            assert!(rows.contains(&id), "{id} is missing from Edit › Preferences: {rows:?}");
        }
    }
}
