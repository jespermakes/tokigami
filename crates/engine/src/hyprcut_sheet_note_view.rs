//! The note view (Jesper Makes fork, AG-08, 19 Dec 2026): the cut sheet around one note, held to a
//! time window and a size, so an agent answering a note reads only what it needs and not the
//! whole film.
//!
//! `hyprcut.sheet.note {"note"?, "window"?, "maxLines"?, "maxBytes"?}` answers `{"view": text,
//! "lines", "bytes", "clips", "inWindow", "leftOut", "reach"}`. `note` is the note's anchor from
//! the cut sheet (`m12#09be`, refused when the note changed since) or its bare id; left out, the
//! view stands at `seconds`/`time`/`frame`/`timecode`, else at the playhead. `window` is seconds on
//! each side (10 by default).
//!
//! What it holds: the note with its answers; the clips under it with their handles (media before
//! the in point and after the out point) and their linked partners; then the other clips and the
//! markers of the window, nearest first. Every line is the cut sheet's own line (same anchors, same
//! file keys, the says and takes lines under a clip), so an edit by anchor works from the view
//! alone. When the window holds more than the size allows, the farthest lines go first and the
//! view says how many it left out and how far it reaches. The bound holds always: lines and bytes
//! of the whole answer, the header included.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use filmcraft_project::{ClipId, Sequence};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use super::{Timecode, fmt3, parse, render_with};
use crate::commands::{CommandSpec, bad, has_seq, sequence_time_p};
use crate::hyprcut_note::{Note, line as note_line, notes};
use crate::{EngineError, Result, Session};

const NOTE_VIEW: &str = "hyprcut.sheet.note";
/// Seconds on each side of the note, when the call does not say.
const WINDOW: f64 = 10.0;
const MAX_LINES: usize = 60;
const MAX_BYTES: usize = 6000;
/// A says line under a clip is cut to this many characters in the view.
const SAYS_CHARS: usize = 200;

pub(super) fn spec() -> CommandSpec {
    CommandSpec {
        id: NOTE_VIEW,
        label: "Cut Sheet Around a Note",
        menu: &[],
        shortcut: None,
        params: r#"{"note":str|int? (m12#09be; default: the playhead or seconds/time/frame/timecode),"window":f64=10 (seconds each side),"maxLines":int=60,"maxBytes":int=6000}"#,
        enabled: has_seq,
        run: note_cmd,
        journal: false,
        named: crate::commands::NamedKeys::NONE,
    }
}

fn note_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let note = named_note(q, p)?;
    let at = match &note {
        Some(n) => n.at,
        None => sequence_time_p(s, p, "", NOTE_VIEW)?.unwrap_or_else(|| s.playhead()),
    };
    let window = p.get("window").and_then(Value::as_f64).unwrap_or(WINDOW);
    if !window.is_finite() || window <= 0.0 || window > 1.0e6 {
        return Err(bad(NOTE_VIEW, "`window` is seconds on each side, more than 0"));
    }
    let limit =
        |k: &str, d: usize| p.get(k).and_then(Value::as_u64).map_or(Ok(d), |v| usize::try_from(v).map_err(|_| bad(NOTE_VIEW, format!("`{k}` is too big"))));
    let bound = Bound { lines: limit("maxLines", MAX_LINES)?, bytes: limit("maxBytes", MAX_BYTES)? };
    if bound.lines < 12 || bound.bytes < 1000 {
        return Err(bad(NOTE_VIEW, "the view needs at least 12 lines and 1000 bytes (its header and one clip)"));
    }
    let v = view(s, note.as_ref(), at, window, bound).map_err(|e| bad(NOTE_VIEW, e))?;
    Ok(json!({
        "view": v.text,
        "lines": v.text.lines().count(),
        "bytes": v.text.len(),
        "clips": v.clips,
        "inWindow": v.in_window,
        "leftOut": v.left_out,
        "reach": v.reach,
    }))
}

/// The note a call names, checked against its tag; `None` when the call names none.
fn named_note(q: &Sequence, p: &Value) -> Result<Option<Note>> {
    let (id, tag) = match p.get("note") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Number(n)) => (n.as_u64().ok_or_else(|| bad(NOTE_VIEW, "`note` must be a marker id"))?, None),
        Some(Value::String(t)) => {
            let t = t.trim();
            let (id, tag) = match t.split_once('#') {
                Some((id, tag)) => (id, Some(tag.to_ascii_lowercase())),
                None => (t, None),
            };
            let id =
                id.strip_prefix('m').unwrap_or(id).parse::<u64>().map_err(|_| bad(NOTE_VIEW, format!("`{t}` is not a note (m12#09be, from the cut sheet)")))?;
            (id, tag)
        }
        Some(_) => return Err(bad(NOTE_VIEW, "`note` is a note's anchor (m12#09be) or id")),
    };
    let n = notes(q).into_iter().find(|n| n.id.0 == id).ok_or_else(|| bad(NOTE_VIEW, format!("there is no note m{id}; read the cut sheet again")))?;
    if let Some(tag) = tag
        && !n.anchor.ends_with(&format!("#{tag}"))
    {
        return Err(bad(NOTE_VIEW, format!("the note changed since you read it. It is now: {}", note_line(&n))));
    }
    Ok(Some(n))
}

/// The most the view may hold: lines and bytes of the whole text.
#[derive(Clone, Copy, Debug)]
pub struct Bound {
    pub lines: usize,
    pub bytes: usize,
}

/// A note view, made.
pub struct View {
    pub text: String,
    /// Clip lines shown.
    pub clips: usize,
    /// Clips in the window.
    pub in_window: usize,
    /// Clips and markers in the window that did not fit.
    pub left_out: usize,
    /// Seconds from the note that everything shown is within (the window when nothing was left out).
    pub reach: f64,
}

/// One clip's or marker's lines, ready to place.
struct Block {
    /// The sheet line the block starts at: the order of the sheet.
    line: usize,
    /// Seconds from the note (0 when under it).
    dist: f64,
    under: bool,
    marker: bool,
    text: String,
    /// The file key the clip line names.
    key: Option<String>,
}

fn cut(line: &str, max: usize) -> String {
    if line.chars().count() <= max { line.to_string() } else { format!("{}...", line.chars().take(max).collect::<String>()) }
}

/// The view around `at` (see the module docs).
pub fn view(s: &Session, note: Option<&Note>, at: Tick, window: f64, bound: Bound) -> std::result::Result<View, String> {
    let q = s.active_sequence().ok_or("no sequence is open")?;
    let text = render_with(s, Timecode::None, true)?;
    let sheet = parse(&text)?;
    let lines: Vec<&str> = text.lines().collect();
    let t = at.seconds();
    let (lo, hi) = (t - window, t + window);

    // anchors by clip id, for the linked partners
    let anchors: HashMap<u64, String> = sheet.clips.iter().map(|r| (r.id, format!("c{}#{} {}", r.id, r.tag.as_deref().unwrap_or_default(), r.track))).collect();
    let mut blocks: Vec<Block> = Vec::new();
    for r in &sheet.clips {
        if !(r.tin < hi && r.tout > lo) {
            continue;
        }
        let under = r.tin <= t && t < r.tout;
        let dist = if under {
            0.0
        } else if r.tout <= t {
            t - r.tout
        } else {
            r.tin - t
        };
        let mut b = String::new();
        let _ = writeln!(b, "{}", lines.get(r.line - 1).copied().unwrap_or_default());
        for l in lines.iter().skip(r.line).take_while(|l| l.starts_with("  #")) {
            let _ = writeln!(b, "{}", cut(l, SAYS_CHARS));
        }
        if under {
            let _ = writeln!(b, "{}", handles(s, q, ClipId(r.id), &anchors));
        }
        blocks.push(Block { line: r.line, dist, under, marker: false, text: b, key: Some(r.file.clone()) });
    }
    let in_window = blocks.len();
    for m in &sheet.markers {
        if m.at < lo || m.at > hi || note.is_some_and(|n| Some(n.id.0) == m.id) {
            continue;
        }
        let l = lines.get(m.line - 1).copied().unwrap_or_default();
        blocks.push(Block { line: m.line, dist: (m.at - t).abs(), under: false, marker: true, text: format!("{}\n", cut(l, 400)), key: None });
    }
    blocks.sort_by(|a, b| b.under.cmp(&a.under).then(a.dist.total_cmp(&b.dist)).then(a.line.cmp(&b.line)));

    // the header, then the blocks nearest first while they fit
    let mut head = String::new();
    let _ = writeln!(head, "# Tokigami note view: the cut sheet around one moment, at most {} lines and {} bytes. Its lines are", bound.lines, bound.bytes);
    let _ = writeln!(head, "# cut sheet lines: edit by anchor with hyprcut.sheet.edit, answer the note with hyprcut.note.reply.");
    let _ = writeln!(head, "view 1");
    for l in lines.iter().filter(|l| l.starts_with("sequence ") || l.starts_with("stamp ") || l.starts_with("root ")) {
        let _ = writeln!(head, "{l}");
    }
    match note {
        Some(n) => {
            let _ = writeln!(head, "# note {}", note_line(n));
        }
        None => {
            let _ = writeln!(head, "# at {} (no note named)", fmt3(t));
        }
    }
    let _ = writeln!(head, "window {} {}  # {} s each side", fmt3(lo.max(0.0)), fmt3(hi), fmt3(window));
    let file_line: BTreeMap<&str, &str> = lines
        .iter()
        .filter_map(|l| {
            let k = l.split_whitespace().next()?;
            (k.len() > 1 && k.starts_with('f') && k[1..].bytes().all(|c| c.is_ascii_digit())).then_some((k, *l))
        })
        .collect();
    const SECTIONS: usize = 3; // the three section heads
    const FOOT: &str = "# left out: 99999 clips and markers of the window, farther than 999999.999 s from the moment\n";
    let mut used_lines = head.lines().count() + SECTIONS + 1;
    let mut used_bytes = head.len() + FOOT.len() + 120;
    let mut keys: HashSet<String> = HashSet::new();
    let mut shown: Vec<&Block> = Vec::new();
    let mut reach = window;
    let mut left_out = 0;
    for b in &blocks {
        let new_key = b.key.as_ref().filter(|k| !keys.contains(*k)).and_then(|k| file_line.get(k.as_str()));
        let need_lines = b.text.lines().count() + usize::from(new_key.is_some());
        let need_bytes = b.text.len() + new_key.map_or(0, |l| l.len() + 1);
        if left_out > 0 || used_lines + need_lines > bound.lines || used_bytes + need_bytes > bound.bytes {
            if left_out == 0 {
                reach = b.dist;
            }
            left_out += 1;
            continue;
        }
        used_lines += need_lines;
        used_bytes += need_bytes;
        if let Some(k) = &b.key {
            keys.insert(k.clone());
        }
        shown.push(b);
    }

    let mut out = head;
    let mut ks: Vec<&String> = keys.iter().collect();
    ks.sort_by_key(|k| k[1..].parse::<u64>().unwrap_or(0));
    for k in ks {
        if let Some(l) = file_line.get(k.as_str()) {
            let _ = writeln!(out, "{l}");
        }
    }
    let _ = writeln!(out, "# under it: the clip line, then handles (media before in, after out) and linked partners");
    for b in shown.iter().filter(|b| b.under) {
        out.push_str(&b.text);
    }
    let mut rest: Vec<&&Block> = shown.iter().filter(|b| !b.under && !b.marker).collect();
    rest.sort_by_key(|b| b.line);
    let _ = writeln!(out, "# clips in the window: id track in out src file label");
    for b in rest {
        out.push_str(&b.text);
    }
    let mut marks: Vec<&&Block> = shown.iter().filter(|b| b.marker).collect();
    marks.sort_by_key(|b| b.line);
    let _ = writeln!(out, "# markers in the window: id at duration name comment");
    for b in marks {
        out.push_str(&b.text);
    }
    if left_out > 0 {
        let _ = writeln!(out, "# left out: {left_out} clips and markers of the window, farther than {} s from the moment", fmt3(reach));
    }
    let clips = shown.iter().filter(|b| !b.marker).count();
    Ok(View { text: out, clips, in_window, left_out, reach })
}

/// The handles and linked partners of clip `id`, as a reading line.
fn handles(s: &Session, q: &Sequence, id: ClipId, anchors: &HashMap<u64, String>) -> String {
    let Some((_, it)) = q.find_item(id) else { return "  # handles unknown".into() };
    let mut out = String::from("  # handles");
    match s.project.item(it.item) {
        Some(pi) => {
            let full = crate::commands::full_duration(s, pi).seconds();
            let used = it.duration.seconds() * it.speed.abs();
            let after = (full - it.source_in.seconds() - used).max(0.0);
            let _ = write!(out, " {} before, {} after", fmt3(it.source_in.seconds().max(0.0)), fmt3(after));
        }
        None => out.push_str(" unknown (no media item)"),
    }
    if let Some(link) = it.link {
        let partners: Vec<&str> = q
            .all_tracks()
            .flat_map(|t| t.items.iter())
            .filter(|o| o.link == Some(link) && o.id != id)
            .filter_map(|o| anchors.get(&o.id.0).map(String::as_str))
            .collect();
        if !partners.is_empty() {
            let _ = write!(out, "; linked {}", partners.join(", "));
        }
    }
    out
}

#[cfg(test)]
#[path = "hyprcut_sheet_note_view_tests.rs"]
mod tests;
