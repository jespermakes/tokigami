//! Tokigami: the look switch's place in the registry (Jesper Makes fork).
//!
//! `hyprcut.look` picks the look: Tokigami's own granite colours, or the colours of the Omarchy
//! theme. The look lives in the desktop app (`crates/ui-egui/src/hyprcut_look.rs`), which answers
//! the command before it reaches the engine; it is registered here so it has a menu item, a key
//! and an entry agents can find. Without the app (the command line, a headless session) there is
//! no look to change, and the command says so.

use serde_json::Value;

use crate::commands::{CommandSpec, always, bad};
use crate::{Result, Session};

/// The command id.
pub const LOOK: &str = "hyprcut.look";

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: LOOK,
        label: "Tokigami Look",
        menu: &["View"],
        shortcut: Some("Cmd+Alt+Shift+T"),
        params: r#"{"look":"tokigami"|"omarchy"?}  (switches between the two when left out)"#,
        enabled: always,
        run: headless,
        journal: false,
        named: crate::commands::NamedKeys::NONE,
    }]
}

fn headless(_: &mut Session, _: &Value) -> Result<Value> {
    Err(bad(LOOK, "the look belongs to the open window; there is none here"))
}
