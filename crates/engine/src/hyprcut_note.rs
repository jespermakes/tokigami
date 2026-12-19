// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: playhead notes, what the user leaves on the timeline for the agent (Jesper Makes fork,
//! 18 Dec 2026).
//!
//! The user presses Shift+N, a comment box opens at the playhead, types and presses Enter: a note
//! stands on the timeline at that frame. The agent reads it in the cut sheet with the time and the
//! clips under it, answers in the note and marks it done. Not story notes (`hyprcut_notes`), which
//! are about the whole film.
//!
//! | command | changes the film | what it does |
//! |---|---|---|
//! | `hyprcut.note.add {"text", "time"\|"seconds"\|"frame"\|"timecode"?}` | one undo step | a note at the playhead (or the time given) |
//! | `hyprcut.note.edit {"note", "text"}` | one undo step | the user's words; replies stay |
//! | `hyprcut.note.delete {"note"}` | one undo step | the note goes |
//! | `hyprcut.note.reply {"note": "m12#09be", "text", "done"?}` | one undo step | the agent's answer, kept with the note |
//! | `hyprcut.note.done {"note": "m12#09be", "done"?}` | one undo step | marks it done (or open again with `false`) |
//! | `hyprcut.note.list {}` | no | every note: anchor, time, words, replies, done, clips under it |
//! | `hyprcut.note.open {}` | no | the window's comment box (Shift+N); answered by the app |
//!
//! **Where a note is kept.** A note is a stock sequence marker, so a `.fcproj` and a `.tokigami`
//! need no new field and FilmCraft opens, shows and keeps notes as markers: kind Comment, colour
//! Yellow (a sticky note, and not the green every new marker gets), length zero, and its name is
//! the tag: `note` while open, `note done` when done. The name is what marks it, not the colour:
//! the colour is only how it looks, and a marker named `note` by hand is a note too. The user's words
//! are the comment; each answer is a line after them that starts with `reply: `. A marker comment
//! is free text in every editor that reads markers, so the answer shows there too.
//!
//! **Stale-safe.** The agent names a note by its anchor from the cut sheet (`m12#09be`, the same tag
//! the sheet's marker line has). `reply` and `done` need the tag; when the note changed since the
//! agent read it (the user edited it, moved it, someone answered) the call is refused, nothing changes,
//! and the refusal carries the note as it is now. `edit` and `delete` take the tag when given and
//! a bare id (`m12`, `12`) from the window, which always holds the note as it stands.

use std::fmt::Write as _;

use filmcraft_project::{Label, Marker, MarkerId, MarkerKind, Sequence};
use filmcraft_time::{Tick, format_timecode_frames};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad, bool_p, has_seq, sequence_time_p, str_p};
use crate::hyprcut_sheet::{clips_at, marker_tag};
use crate::{EngineError, Result, Session};

pub const ADD: &str = "hyprcut.note.add";
pub const EDIT: &str = "hyprcut.note.edit";
pub const DELETE: &str = "hyprcut.note.delete";
pub const REPLY: &str = "hyprcut.note.reply";
pub const DONE: &str = "hyprcut.note.done";
pub const LIST: &str = "hyprcut.note.list";
/// The window's comment box. Registered here so it has a key and an entry agents can find.
pub const OPEN: &str = "hyprcut.note.open";

/// The name of an open note's marker.
pub const NAME_OPEN: &str = "note";
/// The name of a done note's marker.
pub const NAME_DONE: &str = "note done";
/// How a note looks on the timeline (the name marks it, see the module doc).
pub const COLOR: Label = Label::Yellow;
/// What starts an answer's line in the comment.
const REPLY_PREFIX: &str = "reply: ";
/// Longest words or answer accepted.
const MAX_BYTES: usize = 64 * 1024;

pub(crate) fn commands() -> Vec<CommandSpec> {
    let spec = |id, label, params, run, journal| CommandSpec {
        id,
        label,
        menu: &[],
        shortcut: None,
        params,
        enabled: has_seq,
        run,
        journal,
        named: crate::commands::NamedKeys::NONE,
    };
    vec![
        spec(ADD, "Add Note", r#"{"text":str,"time":ticks?,"seconds":f64?,"frame":i64?,"timecode":str?}  (at the playhead when no time is given)"#, add, true),
        spec(EDIT, "Edit Note", r#"{"note":"m12#09be"|"m12"|12,"text":str}"#, edit, true),
        spec(DELETE, "Delete Note", r#"{"note":"m12#09be"|"m12"|12}"#, delete, true),
        spec(
            REPLY,
            "Reply to Note",
            r#"{"note":"m12#09be","text":str,"done":bool?}  (the anchor from the cut sheet; refused when the note changed since)"#,
            reply,
            true,
        ),
        spec(DONE, "Mark Note Done", r#"{"note":"m12#09be","done":bool?}  (done by default; false opens it again)"#, done, true),
        spec(LIST, "List Notes", "{}", list, false),
        CommandSpec {
            id: OPEN,
            label: "Note at Playhead",
            menu: &["Markers"],
            shortcut: Some("Shift+N"),
            params: "{}  (opens the comment box at the playhead in the open window)",
            enabled: has_seq,
            run: |_, _| Err(bad(OPEN, "the comment box belongs to the open window; there is none here. Use hyprcut.note.add {\"text\"}")),
            journal: false,
            named: crate::commands::NamedKeys::NONE,
        },
    ]
}

/// One note as it stands in the film.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: MarkerId,
    /// `m12#09be`: the marker's anchor, as the cut sheet writes it.
    pub anchor: String,
    pub at: Tick,
    /// The user's words.
    pub text: String,
    /// The agent's answers, oldest first.
    pub replies: Vec<String>,
    pub done: bool,
}

/// True for a marker that is a note.
pub fn is_note(m: &Marker) -> bool {
    m.kind == MarkerKind::Comment && (m.name == NAME_OPEN || m.name == NAME_DONE)
}

/// The user's words and the answers, from a note's comment.
fn split(comment: &str) -> (String, Vec<String>) {
    let mut text: Vec<&str> = Vec::new();
    let mut replies: Vec<String> = Vec::new();
    for line in comment.lines() {
        if let Some(r) = line.strip_prefix(REPLY_PREFIX) {
            replies.push(r.to_string());
        } else if let Some(last) = replies.last_mut() {
            // a line break inside an answer written by hand in another editor
            last.push('\n');
            last.push_str(line);
        } else {
            text.push(line);
        }
    }
    (text.join("\n"), replies)
}

/// A note's comment from the user's words and the answers.
fn join(text: &str, replies: &[String]) -> String {
    let mut out = text.to_string();
    for r in replies {
        out.push('\n');
        out.push_str(REPLY_PREFIX);
        out.push_str(r);
    }
    out
}

fn note_of(m: &Marker) -> Note {
    let (text, replies) = split(&m.comment);
    Note { id: m.id, anchor: format!("m{}#{}", m.id.0, marker_tag(m)), at: m.start, text, replies, done: m.name == NAME_DONE }
}

/// The notes of a sequence, in time order.
pub fn notes(q: &Sequence) -> Vec<Note> {
    let mut v: Vec<Note> = q.markers.iter().filter(|m| is_note(m)).map(note_of).collect();
    v.sort_by_key(|n| (n.at, n.id.0));
    v
}

/// The words of one call, checked: not empty (after trimming), not too long. Line breaks in an
/// answer become spaces, so every answer stays one `reply:` line.
fn words(p: &Value, cmd: &str, one_line: bool) -> Result<String> {
    let t = str_p(p, "text").ok_or_else(|| bad(cmd, "need `text`: the words of the note"))?;
    let t = if one_line { t.split_whitespace().collect::<Vec<_>>().join(" ") } else { t.trim().to_string() };
    if t.is_empty() {
        return Err(bad(cmd, "`text` is empty"));
    }
    if t.len() > MAX_BYTES {
        return Err(bad(cmd, format!("`text` is too long ({} bytes; at most {MAX_BYTES})", t.len())));
    }
    if !one_line && t.lines().any(|l| l.starts_with(REPLY_PREFIX)) {
        return Err(bad(cmd, format!("a line of the note may not start with `{REPLY_PREFIX}`: that is how answers are kept")));
    }
    Ok(t)
}

/// The note a call names, checked against its tag. `need_tag`: refuse a bare id.
fn resolve(s: &Session, p: &Value, cmd: &str, need_tag: bool) -> Result<Marker> {
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let (id, tag) = match p.get("note") {
        Some(Value::Number(n)) => (n.as_u64().ok_or_else(|| bad(cmd, "`note` must be a marker id"))?, None),
        Some(Value::String(t)) => {
            let t = t.trim();
            let (id, tag) = match t.split_once('#') {
                Some((id, tag)) => (id, Some(tag.to_string())),
                None => (t, None),
            };
            let id = id.strip_prefix('m').unwrap_or(id).parse::<u64>().map_err(|_| bad(cmd, format!("`{t}` is not a note (m12#09be, from the cut sheet)")))?;
            (id, tag)
        }
        _ => return Err(bad(cmd, "need `note`: its anchor from the cut sheet, like m12#09be")),
    };
    if need_tag && tag.is_none() {
        return Err(bad(
            cmd,
            format!("name the note by its whole anchor (m{id}#....), as the cut sheet gives it, so an answer never lands on a note that changed"),
        ));
    }
    let m = q.markers.iter().find(|m| m.id.0 == id).ok_or_else(|| bad(cmd, format!("there is no note m{id} (it was deleted?); read the sheet again")))?;
    if !is_note(m) {
        return Err(bad(cmd, format!("m{id} is a marker, not a note (a note's marker is named {NAME_OPEN:?})")));
    }
    let now = marker_tag(m);
    if let Some(tag) = tag
        && tag != now
    {
        return Err(bad(cmd, format!("the note changed since you read it; nothing changed. It is now: {}", line(&note_of(m)))));
    }
    Ok(m.clone())
}

/// One note as one line: anchor, time, open or done, the words, the answers.
pub fn line(n: &Note) -> String {
    let mut out = format!("{} {:.3} {} {}", n.anchor, n.at.seconds(), if n.done { "done" } else { "open" }, quote(&n.text));
    for r in &n.replies {
        let _ = write!(out, " reply {}", quote(r));
    }
    out
}

fn quote(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

/// What a changing call answers: the note as it now stands, with its new anchor.
fn answer(s: &Session, id: MarkerId) -> Value {
    match s.active_sequence().and_then(|q| q.markers.iter().find(|m| m.id == id)) {
        Some(m) => {
            let n = note_of(m);
            json!({"note": n.id.0, "anchor": n.anchor, "at": n.at.seconds(), "done": n.done, "line": line(&n)})
        }
        None => json!({"note": id.0, "deleted": true}),
    }
}

/// Changes one note's marker as one undo step.
fn change(s: &mut Session, label: &str, id: MarkerId, f: impl FnOnce(&mut Marker)) -> Result<()> {
    s.edit_sequence(label, |q, _, _| {
        let m = q.markers.iter_mut().find(|m| m.id == id).ok_or_else(|| EngineError::Other("the note is gone".into()))?;
        f(m);
        Ok(())
    })
}

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    let text = words(p, ADD, false)?;
    let at = sequence_time_p(s, p, "", ADD)?.unwrap_or_else(|| s.playhead());
    let id = s.edit_sequence("Add Note", |q, ctx, _| {
        let id = MarkerId(ctx.alloc());
        q.markers.push(Marker {
            url: String::new(),
            author: String::new(),
            custom_color: None,
            id,
            start: at,
            duration: Tick::ZERO,
            name: NAME_OPEN.into(),
            comment: text,
            kind: MarkerKind::Comment,
            color: COLOR,
        });
        q.markers.sort_by_key(|m| m.start);
        Ok(id)
    })?;
    Ok(answer(s, id))
}

fn edit(s: &mut Session, p: &Value) -> Result<Value> {
    let m = resolve(s, p, EDIT, false)?;
    let text = words(p, EDIT, false)?;
    let (was, replies) = split(&m.comment);
    if was != text {
        change(s, "Edit Note", m.id, |m| m.comment = join(&text, &replies))?;
    }
    Ok(answer(s, m.id))
}

fn delete(s: &mut Session, p: &Value) -> Result<Value> {
    let m = resolve(s, p, DELETE, false)?;
    s.edit_sequence("Delete Note", |q, _, _| {
        q.markers.retain(|k| k.id != m.id);
        Ok(())
    })?;
    Ok(answer(s, m.id))
}

fn reply(s: &mut Session, p: &Value) -> Result<Value> {
    let m = resolve(s, p, REPLY, true)?;
    let r = words(p, REPLY, true)?;
    let done = bool_p(p, "done");
    let (text, mut replies) = split(&m.comment);
    replies.push(r);
    change(s, "Agent Answers a Note", m.id, |m| {
        m.comment = join(&text, &replies);
        if let Some(d) = done {
            m.name = if d { NAME_DONE } else { NAME_OPEN }.into();
        }
    })?;
    Ok(answer(s, m.id))
}

fn done(s: &mut Session, p: &Value) -> Result<Value> {
    let m = resolve(s, p, DONE, true)?;
    let d = bool_p(p, "done").unwrap_or(true);
    let name = if d { NAME_DONE } else { NAME_OPEN };
    if m.name != name {
        change(s, if d { "Mark Note Done" } else { "Open Note Again" }, m.id, |m| m.name = name.into())?;
    }
    Ok(answer(s, m.id))
}

fn list(s: &mut Session, _: &Value) -> Result<Value> {
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let ns = notes(q);
    let rows: Vec<Value> = ns
        .iter()
        .map(|n| {
            json!({
                "note": n.id.0, "anchor": n.anchor, "at": n.at.seconds(), "timecode": timecode(q, n.at),
                "text": n.text, "replies": n.replies, "done": n.done, "under": clips_at(s, q, n.at),
            })
        })
        .collect();
    let open = ns.iter().filter(|n| !n.done).count();
    Ok(json!({"notes": rows, "open": open, "done": ns.len() - open}))
}

/// The timeline timecode of `t`, with the sequence's start, as the cut sheet writes it.
fn timecode(q: &Sequence, t: Tick) -> String {
    let rate = q.settings.frame_rate;
    let df = q.settings.drop_frame && rate.supports_drop_frame();
    format_timecode_frames(rate.frame_at(t + rate.tick_of(q.start_timecode)), rate, df)
}

/// The notes as cut sheet lines: comments, so the sheet's reader skips them. The notes are markers,
/// so their marker lines (and the stamp) already hold them; this block adds the clips under each
/// and the answers in a form an agent reads at a glance.
pub fn sheet_block(s: &Session, q: &Sequence, with_timecode: bool) -> String {
    let ns = notes(q);
    let mut out = String::new();
    if ns.is_empty() {
        let _ = writeln!(out, "# notes: none (the user leaves them at the playhead with Shift+N; markers named \"note\")");
        return out;
    }
    let open = ns.iter().filter(|n| !n.done).count();
    let _ = writeln!(out, "# notes from the user, {open} open of {}: anchor at open|done \"words\", the clips under it, the answers.", ns.len());
    let _ = writeln!(out, "# Answer with hyprcut.note.reply {{\"note\":\"<anchor>\",\"text\":\"...\",\"done\":true}}; change the cut with hyprcut.sheet.edit.");
    for n in &ns {
        let tc = if with_timecode { format!("  # {}", timecode(q, n.at)) } else { String::new() };
        let _ = writeln!(out, "# note {} {:.3} {} {}{tc}", n.anchor, n.at.seconds(), if n.done { "done" } else { "open" }, quote(&n.text));
        let under = clips_at(s, q, n.at);
        let _ = writeln!(out, "#   under {}", if under.is_empty() { "nothing (a gap)".to_string() } else { under.join(", ") });
        for r in &n.replies {
            let _ = writeln!(out, "#   reply {}", quote(r));
        }
    }
    out
}

#[cfg(test)]
#[path = "hyprcut_note_tests.rs"]
mod tests;
