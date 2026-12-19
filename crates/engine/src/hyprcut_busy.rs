//! Tokigami: the busy seal's place in the registry (Jesper Makes fork, 17 Dec 2026).
//!
//! `hyprcut.busySeal` picks how the red 時 seal moves while Tokigami works: one of the seven
//! animations Jesper chose, or all of them taking turns. The seal lives in the desktop app
//! (`crates/ui-egui/src/hyprcut_busy.rs`), which answers the command before it reaches the
//! engine; it is registered here so it has a menu item, a key and an entry agents can find.

use serde_json::Value;

use crate::commands::{CommandSpec, always, bad};
use crate::{Result, Session};

/// The command id.
pub const BUSY_SEAL: &str = "hyprcut.busySeal";

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: BUSY_SEAL,
        label: "Busy Seal",
        menu: &["View"],
        shortcut: Some("Cmd+Alt+Shift+B"),
        params: r#"{"seal":"mixed"|"crease"|"writing"|"edge"|"hourglass"|"flood"|"snake"|"skyline"?, "pointer":bool?, "show":seconds?}  (the next one when left out; show plays it now)"#,
        enabled: always,
        run: headless,
        journal: false,
        named: crate::commands::NamedKeys::NONE,
    }]
}

fn headless(_: &mut Session, _: &Value) -> Result<Value> {
    Err(bad(BUSY_SEAL, "the busy seal belongs to the open window; there is none here"))
}
