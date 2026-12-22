//! Tokigami: the busy mark's place in the registry (Jesper Makes fork, 17 Dec 2026).
//!
//! `hyprcut.busySeal` (the id kept from the seal) sets whether the small busy mark rides beside
//! the pointer while Tokigami works, or plays the busy mark now. The mark lives in the desktop app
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
        label: "Busy Mark",
        menu: &["View"],
        shortcut: Some("Cmd+Alt+Shift+B"),
        params: r#"{"pointer":bool?, "show":seconds?}  (with neither, the pointer's mark turns on or off; show plays it now)"#,
        enabled: always,
        run: headless,
        journal: false,
        named: crate::commands::NamedKeys::NONE,
    }]
}

fn headless(_: &mut Session, _: &Value) -> Result<Value> {
    Err(bad(BUSY_SEAL, "the busy mark belongs to the open window; there is none here"))
}
