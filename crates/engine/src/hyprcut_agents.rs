//! Tokigami: the agent commands' place in the registry (Jesper Makes fork, 17 Dec 2026).
//!
//! The agent panel can start any of several coding agents and install one that is missing
//! (`crates/ui-egui/src/hyprcut_agents.rs` holds the table). These commands let the editor's own
//! agent and any script do what the panel's picker does: list the agents, pick one and its model,
//! and open a terminal that installs or signs in to one. The desktop app answers them before they
//! reach the engine; they are registered here so agents can find them.

use serde_json::Value;

use crate::commands::{CommandSpec, NamedKeys, always, bad};
use crate::{Result, Session};

/// The agents, which are installed, their models and how to install each.
pub const LIST: &str = "hyprcut.agent.list";
/// Pick the agent and model the panel's next request uses.
pub const PICK: &str = "hyprcut.agent.pick";
/// Open a terminal that shows an agent's install command and waits for the user's Enter.
pub const INSTALL: &str = "hyprcut.agent.install";
/// Open a terminal for an agent's own sign-in.
pub const SIGN_IN: &str = "hyprcut.agent.signIn";
/// Open or close the agent tab (RE-08: a command with a key that can be rebound, not a raw key).
pub const TOGGLE: &str = "hyprcut.agent.toggle";
/// Send a request: `text`, or what is in the request line.
pub const SEND: &str = "hyprcut.agent.send";
/// Stop the running request and take its changes back.
pub const STOP: &str = "hyprcut.agent.stop";
/// A new chat: the log cleared, the agent's conversation forgotten.
pub const NEW: &str = "hyprcut.agent.new";
/// AG-06: whether an agent turn ends as a proposal shown as ghosts (on), or lands at once.
pub const PREVIEW_MODE: &str = "hyprcut.agent.previewMode";
/// Open the window that connects an agent to this Tokigami: let agents in, add Tokigami to the
/// agent once (agent setup, 19 Dec 2026). `{"open": false}` closes it; it answers where the
/// connection stands.
pub const CONNECT: &str = "hyprcut.agent.connect";
/// Every id the window answers.
pub const PANEL_IDS: [&str; 10] = [LIST, PICK, INSTALL, SIGN_IN, TOGGLE, SEND, STOP, NEW, PREVIEW_MODE, CONNECT];

/// Every coding agent the editor knows, Claude Code first: its key (also its program name), the
/// name people see, and the line that adds Tokigami's MCP server to it once per machine, with
/// `{name}` and `{cli}` to fill ([`mcp_line`]). The agent panel's own table
/// (`crates/ui-egui/src/hyprcut_agents.rs`, `AGENTS`) has the same keys in the same order; a test
/// there holds them equal. opencode has no one-line add: its `mcp add` asks, so the line says
/// what to answer after a shell comment.
pub const KNOWN: &[(&str, &str, &str)] = &[
    ("claude", "Claude Code", "claude mcp add --scope user {name} -- {cli} mcp"),
    ("codex", "Codex", "codex mcp add {name} -- {cli} mcp"),
    ("gemini", "Gemini CLI", "gemini mcp add --scope user {name} {cli} mcp"),
    ("qwen", "Qwen Code", "qwen mcp add --scope user {name} {cli} mcp"),
    ("opencode", "opencode", "opencode mcp add  # it asks: name {name}, type local, command {cli} mcp"),
];

/// The line that adds the MCP server `name`, run as `cli mcp`, to the agent `key`; None for an
/// agent [`KNOWN`] does not have.
pub fn mcp_line(key: &str, name: &str, cli: &str) -> Option<String> {
    KNOWN.iter().find(|(k, ..)| *k == key).map(|(_, _, line)| line.replace("{name}", name).replace("{cli}", cli))
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    let spec = |id, label, params| CommandSpec {
        id,
        label,
        menu: &[],
        shortcut: match id {
            TOGGLE => Some("Cmd+J"),
            STOP => Some("Cmd+."),
            CONNECT => Some("Cmd+Shift+J"),
            _ => None,
        },
        params,
        enabled: always,
        run: headless,
        journal: false,
        named: NamedKeys::NONE,
    };
    vec![
        spec(LIST, "List Agents", "{}"),
        spec(PICK, "Pick Agent", r#"{"agent":string, "model":string?}  (an installed agent; model left out: its default)"#),
        spec(INSTALL, "Install Agent", r#"{"agent":string}  (opens a terminal that waits for the user)"#),
        spec(SIGN_IN, "Sign In to Agent", r#"{"agent":string}  (opens a terminal for the agent's own login)"#),
        spec(TOGGLE, "Show or Hide the Agent", "{}"),
        spec(SEND, "Send to the Agent", r#"{"text":string?}  (left out: what is in the request line)"#),
        spec(STOP, "Stop the Agent", "{}  (its changes in this request are taken back)"),
        spec(NEW, "New Agent Chat", "{}"),
        spec(
            CONNECT,
            "Connect an Agent…",
            r#"{"open":bool?}  (opens the window that connects an agent; false closes it; answers whether agents may connect, whether one did, and the line that adds Tokigami to each agent)"#,
        ),
        spec(PREVIEW_MODE, "Agent Preview", r#"{"on":bool?}  (on: the agent's changes wait as ghosts on the timeline until accepted; left out: says which)"#),
    ]
}

fn headless(_: &mut Session, _: &Value) -> Result<Value> {
    Err(bad(LIST, "the agent panel belongs to the open window; there is none here"))
}
