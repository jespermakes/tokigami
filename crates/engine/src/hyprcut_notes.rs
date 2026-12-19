// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: story notes, what the film is for, who it is for and what is still open (Jesper Makes
//! fork, 18 Dec 2026, AF-5).
//!
//! | command | changes the film | result |
//! |---|---|---|
//! | `hyprcut.notes.get {}` | no | `{"text", "empty", "lines", "bytes"}` |
//! | `hyprcut.notes.set {"text"} \| {"append"}, "merge"?` | yes, one undo step | `{"text", "changed"}` |
//!
//! **Where they are kept.** In the film's own `notes` field, the one stock already has for its
//! Project Notes window (schema v15). Not a new block. That field is part of the FilmCraft schema:
//! a FilmCraft build opens a film with story notes, shows them in its Project Notes window, and
//! keeps them when it saves. A block of our own would open there too (unknown keys are ignored),
//! but a FilmCraft save would drop it, and that is the one thing lane 6 (our own header) exists
//! for. So story notes need no format change at all: a `.tokigami` with notes is byte for byte what
//! stock writes for a project with those notes, and a `.fcproj` stays exactly stock, notes or not.
//!
//! **Who reads them.** The Project panel's Story row (`ui-egui/src/hyprcut_notes_row.rs`), the cut
//! sheet (comment lines under the stamp, [`sheet_block`]; read only there, so a notes change never
//! makes a sheet stale), and the agent panel's context ([`for_agent`]).
//!
//! Hooks: `commands.rs` (the registry), `hyprcut_sheet.rs::render` and
//! `hyprcut_agent_context.rs::context`, one line each.

use std::fmt::Write as _;

use serde_json::{Value, json};

use crate::commands::{CommandSpec, always};
use crate::{EngineError, Result, Session};

fn bad(msg: impl Into<String>) -> EngineError {
    crate::commands::bad("hyprcut.notes.set", msg)
}

/// Longest notes accepted: the same limit stock's Project Notes has (it is the same field).
pub const MAX_BYTES: usize = crate::panels::MAX_NOTES_BYTES;

/// The undo step's name.
const LABEL: &str = "Edit Story Notes";

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "hyprcut.notes.get",
            label: "Get Story Notes",
            menu: &[],
            shortcut: None,
            params: "{}",
            enabled: always,
            run: get,
            journal: false,
            named: crate::commands::NamedKeys::NONE,
        },
        CommandSpec {
            id: "hyprcut.notes.set",
            label: "Edit Story Notes",
            menu: &[],
            shortcut: None,
            params: r#"{"text":str} | {"append":str}, "merge":str?"#,
            enabled: always,
            run: set,
            journal: true,
            named: crate::commands::NamedKeys::NONE,
        },
    ]
}

fn get(s: &mut Session, _: &Value) -> Result<Value> {
    let text = &s.project.notes;
    Ok(json!({"text": text, "empty": text.trim().is_empty(), "lines": text.lines().count(), "bytes": text.len()}))
}

/// The notes after an `append`: the new text on a line of its own.
fn appended(notes: &str, line: &str) -> String {
    if notes.is_empty() {
        line.to_string()
    } else if notes.ends_with('\n') {
        format!("{notes}{line}")
    } else {
        format!("{notes}\n{line}")
    }
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let text = p.get("text").map(|v| v.as_str().ok_or_else(|| bad("`text` must be a string")));
    let append = p.get("append").map(|v| v.as_str().ok_or_else(|| bad("`append` must be a string")));
    let new = match (text, append) {
        (Some(t), None) => t?.to_string(),
        (None, Some(a)) => appended(&s.project.notes, a?),
        (Some(_), Some(_)) => return Err(bad("give `text` (the whole notes) or `append` (one more line), not both")),
        (None, None) => return Err(bad("need `text` (the whole notes) or `append` (one more line)")),
    };
    if new.len() > MAX_BYTES {
        return Err(bad(format!("the notes would be too long ({} bytes; at most {MAX_BYTES})", new.len())));
    }
    let changed = s.project.notes != new;
    if changed {
        let body = |pr: &mut filmcraft_project::Project, _: &mut crate::EditorState| {
            pr.notes = new.clone();
            Ok(())
        };
        match p.get("merge").and_then(Value::as_str) {
            Some(key) => s.edit_merged(LABEL, &format!("hyprcut.notes:{key}"), body)?,
            None => s.edit(LABEL, body)?,
        }
    }
    Ok(json!({"text": s.project.notes, "changed": changed}))
}

/// The notes as cut sheet lines: comments, so the sheet's reader skips them and its stamp does not
/// hold them (changing the notes never makes a sheet stale). Each line of the notes is one
/// `# | ` line, so an agent sees exactly where they start and end.
pub fn sheet_block(notes: &str) -> String {
    let mut out = String::new();
    if notes.trim().is_empty() {
        let _ = writeln!(out, "# story notes: none yet (write them with hyprcut.notes.set)");
        return out;
    }
    let _ = writeln!(out, "# story notes (read only here; change them with hyprcut.notes.set):");
    for line in notes.lines() {
        let _ = writeln!(out, "# | {line}");
    }
    out
}

/// The agent's few lines about the film, with the story notes after them when there are any.
pub fn for_agent(film: String, notes: &str) -> String {
    if notes.trim().is_empty() {
        return format!("{film}\nStory notes: none yet. If the user tells you what the film is for, offer to write it down with hyprcut.notes.set.");
    }
    format!(
        "{film}\nStory notes (what the film is for, who for, what is open; the user and agents both write them, so when they disagree with the request, the request wins):\n{}",
        notes.trim_end()
    )
}

#[cfg(test)]
#[path = "hyprcut_notes_tests.rs"]
mod tests;
