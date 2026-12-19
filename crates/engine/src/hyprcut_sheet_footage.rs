//! The footage sheet (Jesper Makes fork, AG-08, 19 Dec 2026): the media files of the film that no
//! clip of the open sequence plays, with file keys, so an agent can insert a range of one
//! (`insert f14 10.0 14.0 at 42.0`, `hyprcut.sheet.edit`).
//!
//! `hyprcut.sheet.footage {}` answers `{"footage": text, "files": n, "first": k}`. The keys go on
//! from the cut sheet's: the cut sheet names its files `f1` to `fN`, the footage sheet `fN+1` on,
//! both from one dictionary ([`super::file_dictionary`]). When a clip of a new file lands on the
//! timeline the keys shift; `hyprcut.sheet.edit` then answers with the new `files` (the cut
//! sheet's keys) and the agent reads the footage sheet again. Nothing reads a drive: lengths and
//! word counts come from the project in memory.

use std::fmt::Write as _;

use serde_json::{Value, json};

use super::{common_root, file_dictionary, fmt3, quote};
use crate::commands::{CommandSpec, bad, has_seq};
use crate::{Result, Session};

const FOOTAGE: &str = "hyprcut.sheet.footage";

pub(super) fn spec() -> CommandSpec {
    CommandSpec {
        id: FOOTAGE,
        label: "Footage Sheet",
        menu: &[],
        shortcut: None,
        params: "{}",
        enabled: has_seq,
        run: footage_cmd,
        journal: false,
        named: crate::commands::NamedKeys::NONE,
    }
}

fn footage_cmd(s: &mut Session, _: &Value) -> Result<Value> {
    let (text, files, first) = render(s).map_err(|e| bad(FOOTAGE, e))?;
    Ok(json!({"footage": text, "files": files, "first": first}))
}

/// The footage sheet: its text, how many files it lists, and the key number of the first.
pub fn render(s: &Session) -> std::result::Result<(String, usize, usize), String> {
    let q = s.active_sequence().ok_or("no sequence is open")?;
    let on_timeline = file_dictionary(s, q, false).len();
    let all = file_dictionary(s, q, true);
    let rest = all.get(on_timeline..).unwrap_or_default();
    let paths: Vec<String> = rest.iter().map(|(f, _)| f.clone()).collect();
    let root = common_root(&paths);
    let mut out = String::new();
    let _ = writeln!(out, "# Tokigami footage sheet: media files no clip of this sequence plays. Insert a range of one");
    let _ =
        writeln!(out, "# with hyprcut.sheet.edit: insert f{} 10.0 14.0 at 42.0 (track V2). Keys f1 to f{on_timeline} are the cut sheet's.", on_timeline + 1);
    let _ = writeln!(out, "footage {}", rest.len());
    if let Some(r) = &root {
        let _ = writeln!(out, "root {}", quote(r));
    }
    let _ = writeln!(out, "# key file  # length, streams, spoken words");
    for (i, (path, item)) in rest.iter().enumerate() {
        let shown = match root.as_deref().and_then(|r| path.strip_prefix(r)) {
            Some(tail) => format!("./{tail}"),
            None => path.clone(),
        };
        let mut note = String::new();
        if let Some(pi) = s.project.item(*item) {
            let _ = write!(note, "{} s", fmt3(crate::commands::full_duration(s, pi).seconds()));
        }
        let streams = match s.project.source_streams(*item) {
            (true, true) => "picture and sound",
            (true, false) => "picture",
            (false, true) => "sound",
            (false, false) => "no streams",
        };
        let _ = write!(note, ", {streams}");
        if let Some(t) = s.project.transcripts.get(item) {
            let _ = write!(note, ", {} words", t.words.len());
        }
        let _ = writeln!(out, "f{:<3} {}  # {note}", on_timeline + 1 + i, quote(&shown));
    }
    Ok((out, rest.len(), on_timeline + 1))
}

#[cfg(test)]
#[path = "hyprcut_sheet_footage_tests.rs"]
mod tests;
