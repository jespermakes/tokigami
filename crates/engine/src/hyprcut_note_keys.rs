//! Tokigami: the open notes, by key and to the agent (Jesper Makes fork, AG-07, 19 Dec 2026).
//!
//! He leaves notes with Shift+N while he watches. These keys finish the loop:
//!
//! | command | key | does |
//! |---|---|---|
//! | `hyprcut.note.next {}` | Alt+N | the playhead to the next open note |
//! | `hyprcut.note.previous {}` | Alt+Shift+N | the playhead to the open note before it |
//! | `hyprcut.agent.notes {}` | Cmd+Shift+N | every open note to the agent as one request (one undo step) |
//!
//! `hyprcut.agent.notes` belongs to the window's agent panel; [`request`] writes what it sends, from
//! memory, so a test or another agent gets the same words.

use serde_json::{Value, json};

use crate::commands::{CommandSpec, NamedKeys, always, bad, has_seq};
use crate::hyprcut_note::{Note, notes};
use crate::{Result, Session};

pub const NEXT: &str = "hyprcut.note.next";
pub const PREVIOUS: &str = "hyprcut.note.previous";
pub const TO_AGENT: &str = "hyprcut.agent.notes";

pub(crate) fn commands() -> Vec<CommandSpec> {
    let spec = |id, label, shortcut, params, enabled, run| CommandSpec {
        id,
        label,
        menu: &[],
        shortcut: Some(shortcut),
        params,
        enabled,
        run,
        // moving the playhead or sending a request is no film edit
        journal: false,
        named: NamedKeys::NONE,
    };
    vec![
        spec(NEXT, "Next Open Note", "Alt+N", "{}", has_seq, |s, _| step(s, true)),
        spec(PREVIOUS, "Previous Open Note", "Alt+Shift+N", "{}", has_seq, |s, _| step(s, false)),
        spec(TO_AGENT, "Send the Open Notes to the Agent", "Cmd+Shift+N", "{}", always, |_, _| {
            Err(bad(TO_AGENT, "the agent panel belongs to the open window; there is none here"))
        }),
    ]
}

fn open_notes(s: &Session) -> Vec<Note> {
    s.active_sequence().map(notes).unwrap_or_default().into_iter().filter(|n| !n.done).collect()
}

/// The playhead to the next (or previous) open note; it stays where it is when there is none.
fn step(s: &mut Session, forward: bool) -> Result<Value> {
    // by frame: the playhead stands on a frame, a note may stand between two
    let rate = s.active_sequence().map(|q| q.settings.frame_rate).ok_or_else(|| bad(NEXT, "no sequence is open"))?;
    let now = rate.frame_at(s.playhead());
    let open = open_notes(s);
    let to = if forward { open.iter().find(|n| rate.frame_at(n.at) > now) } else { open.iter().rev().find(|n| rate.frame_at(n.at) < now) };
    let Some(n) = to else {
        let word = if forward { "after" } else { "before" };
        return Ok(json!({"moved": false, "open": open.len(), "note": format!("no open note {word} the playhead")}));
    };
    s.set_playhead(n.at);
    Ok(json!({"moved": true, "note": n.anchor, "at": n.at.seconds(), "text": n.text, "open": open.len()}))
}

/// The request `hyprcut.agent.notes` sends: every open note with its anchor, time and the clips
/// under it. None when no note is open.
pub fn request(s: &Session) -> Option<String> {
    let q = s.active_sequence()?;
    let open = open_notes(s);
    if open.is_empty() {
        return None;
    }
    let mut out = format!(
        "Work through my {} open notes on the timeline. Do what each asks, then answer it with hyprcut.note.reply (done: true when it is handled; \
         if you cannot do one, answer why and leave it open). Read the cut sheet first.\n",
        open.len()
    );
    for n in &open {
        let under = crate::hyprcut_sheet::clips_at(s, q, n.at);
        out.push_str(&format!("- {} at {:.3} s: \"{}\"", n.anchor, n.at.seconds(), n.text));
        if !under.is_empty() {
            out.push_str(&format!(" (under it: {})", under.join(", ")));
        }
        out.push('\n');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_notes() -> Session {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        s.execute("hyprcut.note.add", json!({"text": "first", "seconds": 1.0})).unwrap();
        s.execute("hyprcut.note.add", json!({"text": "second", "seconds": 3.0})).unwrap();
        s
    }

    #[test]
    fn the_keys_walk_the_open_notes_and_skip_done_ones() {
        let mut s = with_notes();
        s.execute("hyprcut.note.add", json!({"text": "handled", "seconds": 2.0})).unwrap();
        let handled = notes(s.active_sequence().unwrap()).into_iter().find(|n| n.text == "handled").unwrap();
        s.execute("hyprcut.note.done", json!({"note": handled.anchor})).unwrap();
        s.set_playhead(filmcraft_time::Tick::ZERO);
        assert_eq!(s.execute(NEXT, json!({})).unwrap()["text"], "first");
        assert_eq!(s.execute(NEXT, json!({})).unwrap()["text"], "second", "the done note is passed over");
        assert_eq!(s.execute(NEXT, json!({})).unwrap()["moved"], false);
        assert_eq!(s.execute(PREVIOUS, json!({})).unwrap()["text"], "first");
    }

    #[test]
    fn the_request_carries_every_open_note_by_anchor() {
        let s = with_notes();
        let r = request(&s).unwrap();
        for n in notes(s.active_sequence().unwrap()) {
            assert!(r.contains(&n.anchor) && r.contains(&n.text), "{r}");
        }
        assert!(request(&Session::default()).is_none());
    }
}
