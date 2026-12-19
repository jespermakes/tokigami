//! Tokigami's Start page commands (Jesper Makes fork, 17 Dec 2026): fold the making steps away,
//! and open a Premiere project as a new film. Both belong to the open window, so headless they
//! answer an error that says so; the window answers them first (`hyprcut_start` in ui-egui).

use serde_json::Value;

use crate::commands::{CommandSpec, always, bad};
use crate::{Result, Session};

/// Fold or open Start's "from voice-over to finished film" steps.
pub const STEPS: &str = "hyprcut.start.steps";
/// Pick a Premiere project and open it as a new film.
pub const FROM_PREMIERE: &str = "hyprcut.start.fromPremiere";

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: STEPS,
            label: "Show the Making Steps",
            menu: &[],
            shortcut: None,
            params: r#"{"open":bool?}  (switches when left out; kept for the next start)"#,
            enabled: always,
            run: steps_headless,
            journal: false,
            named: crate::commands::NamedKeys::NONE,
        },
        CommandSpec {
            id: FROM_PREMIERE,
            label: "New Film from a Premiere Project",
            menu: &[],
            shortcut: None,
            params: r#"{}  (opens the film picker on Premiere projects; to open one by path, file.open {"path": "....prproj"})"#,
            enabled: always,
            run: premiere_headless,
            journal: false,
            named: crate::commands::NamedKeys::NONE,
        },
    ]
}

fn steps_headless(_: &mut Session, _: &Value) -> Result<Value> {
    Err(bad(STEPS, "the Start page belongs to the open window; there is none here"))
}

fn premiere_headless(_: &mut Session, _: &Value) -> Result<Value> {
    Err(bad(FROM_PREMIERE, "the picker belongs to the open window; open a Premiere project with file.open {\"path\": ...} instead"))
}
