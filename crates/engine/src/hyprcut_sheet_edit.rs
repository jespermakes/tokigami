//! Edits by line anchor (Jesper Makes fork, lane AF-8): change a clip or marker by naming
//! its line's anchor, with no line retyped.
//!
//! `hyprcut.sheet.edit {"edits": text | [text], "dryRun"?}`. One edit per line (or split by `;`
//! outside quotes):
//!
//! | edit | does |
//! |---|---|
//! | `c281#7f3a start 42.0` | moves the clip to start at 42 s, keeping its length |
//! | `c281#7f3a in 4.2 out 6.0` | trims its in and out edge (timeline seconds) |
//! | `c281#7f3a src 10.5` / `track V2` / `label "wide"` | slips it (its linked partners slip with it, as on the timeline), moves it to a track, renames it |
//! | `c281#7f3a start +1.5` | a number with a sign is relative: 1.5 s later |
//! | `delete c281#7f3a` (or `c281#7f3a delete`, or the sheet's `-c281#7f3a`) | deletes it; deletion is never implied |
//! | `m12#09be at 3.0 dur 1 name "x" comment "y"` | changes a marker; `delete m12#09be` deletes it |
//! | `m+ at 3.0 name "door"` | adds a marker |
//! | `ripple c281#7f3a`, `split c281#7f3a at 12.5`, `enable`/`disable c281#7f3a`, `speed c281#7f3a 2.0`, `insert f3 10 14 at 42.0` | verbs (AG-03), see `hyprcut_sheet_verbs.rs`; they run after the other edits, in one undo step |
//!
//! Every anchor must carry the tag the agent read. When any tag no longer matches the film (the
//! line changed since it was read, or the clip is gone), the whole call is refused, nothing
//! changes, and the error carries each such line as it is now, with its new tag, so the agent writes
//! the edit again on fresh text and never edits a stale spot. The edits then run through the same
//! machinery as a whole edited sheet ([`super::apply`]): only the difference, one undo step, checked
//! afterwards and taken back whole when a clip did not land where the edit said. The answer lists
//! every line whose text changed (`lines`, with their new anchors) and the anchors that went
//! (`gone`), so the agent can go on without reading the sheet again.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::verbs::{self, Verb};
use super::{MarkerRow, Sheet, Timecode, Via, apply_here, parse, render, split_anchor, words};
use crate::commands::{CommandSpec, bad, bool_p, has_seq};
use crate::{EngineError, Result, Session};

const EDIT: &str = "hyprcut.sheet.edit";
const VIA_EDIT: Via = Via {
    cmd: EDIT,
    label: "Edit Cut Sheet",
    hint: ". In an edit, `start` moves the whole clip and keeps its length; `in` and `out` move one edge (to move a cut: `out` on the left clip, `in` on the right, in one call)",
};

pub(super) fn spec() -> CommandSpec {
    CommandSpec {
        id: EDIT,
        label: "Edit Cut Sheet",
        menu: &[],
        shortcut: None,
        params: r#"{"edits":str|[str],"dryRun":bool?,"blurMarkers":bool? (may change or delete a BLUR NOT CONVERTED marker)}"#,
        enabled: has_seq,
        run: edit_cmd,
        journal: true,
        named: crate::commands::NamedKeys::NONE,
    }
}

fn edit_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    let text = match p.get("edits") {
        Some(Value::String(t)) => t.clone(),
        Some(Value::Array(a)) => {
            let mut lines = Vec::with_capacity(a.len());
            for v in a {
                lines.push(v.as_str().ok_or_else(|| bad(EDIT, "every edit in `edits` is text"))?.to_string());
            }
            lines.join("\n")
        }
        _ => return Err(bad(EDIT, "need `edits`: text like `c281#7f3a start 42.0`, one edit per line")),
    };
    edit(s, &text, bool_p(p, "dryRun").unwrap_or(false), bool_p(p, "blurMarkers").unwrap_or(false))
}

/// What an edit names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Clip(u64),
    Marker(u64),
    NewMarker,
}

#[derive(Debug)]
struct Edit {
    /// 1-based, in the order given.
    n: usize,
    /// The anchor as written.
    anchor: String,
    target: Target,
    tag: Option<String>,
    ops: Vec<(String, String)>,
    delete: bool,
}

const CLIP_KEYS: &[&str] = &["in", "out", "start", "src", "track", "label"];
const MARKER_KEYS: &[&str] = &["at", "dur", "name", "comment"];

/// The edits of a text: one per line, or split by `;` outside a quoted text.
fn split_edits(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut escaped) = (false, false);
    for c in text.chars() {
        if quoted {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                quoted = false;
            }
            cur.push(c);
            continue;
        }
        match c {
            '\n' | '\r' | ';' => out.push(std::mem::take(&mut cur)),
            '"' => {
                quoted = true;
                cur.push(c);
            }
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

fn parse_edit(n: usize, raw: &str) -> std::result::Result<Option<Edit>, String> {
    let w = words(raw)?;
    let Some(first) = w.first() else { return Ok(None) };
    let (anchor, rest, mut delete) = if let Some(a) = first.strip_prefix('-').filter(|a| !a.is_empty() && w.len() == 1) {
        // the sheet's own delete mark (`-c281#7f3a`) works here too
        (a.to_string(), &[][..], true)
    } else if first == "delete" {
        match w.get(1) {
            Some(a) if w.len() == 2 => (a.clone(), &[][..], true),
            _ => return Err("write a delete as `delete c281#7f3a`, one anchor per edit".into()),
        }
    } else {
        (first.clone(), w.get(1..).unwrap_or_default(), false)
    };
    let mut rest: Vec<String> = rest.to_vec();
    if rest.len() == 1 && rest.first().is_some_and(|r| r == "delete") {
        rest.clear();
        delete = true;
    }
    let (head, tag) = split_anchor(&anchor);
    let digits = |h: &str| h.get(1..).filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())).and_then(|d| d.parse::<u64>().ok());
    let target = match head {
        "m+" => Target::NewMarker,
        h if h.starts_with('c') => Target::Clip(digits(h).ok_or_else(|| format!("`{anchor}` is not an anchor (c281#7f3a, m12#09be, or m+)"))?),
        h if h.starts_with('m') => Target::Marker(digits(h).ok_or_else(|| format!("`{anchor}` is not an anchor (c281#7f3a, m12#09be, or m+)"))?),
        _ => return Err(format!("`{anchor}` is not an anchor: an edit starts with one from the sheet (c281#7f3a, m12#09be), `delete`, or m+")),
    };
    match (target, &tag) {
        (Target::NewMarker, Some(_)) => return Err("m+ adds a marker and has no tag".into()),
        (Target::NewMarker, None) if delete => return Err("m+ adds a marker; there is nothing to delete".into()),
        (Target::Clip(_) | Target::Marker(_), None) => {
            return Err(format!("`{anchor}` has no tag: copy the whole anchor from the sheet ({head}#....), so a stale line is caught"));
        }
        _ => {}
    }
    if delete && !rest.is_empty() {
        return Err("a delete takes no other change".into());
    }
    if !delete && rest.is_empty() {
        return Err(format!("`{anchor}` and then what to change: key value pairs, or delete"));
    }
    if rest.len() % 2 == 1 {
        return Err(format!("`{}` has no value (changes come as key value pairs; quote a label with spaces)", rest.last().cloned().unwrap_or_default()));
    }
    let keys = if matches!(target, Target::Clip(_)) { CLIP_KEYS } else { MARKER_KEYS };
    let mut ops = Vec::new();
    for pair in rest.chunks(2) {
        let [k, v] = pair else { continue };
        let (k, v) = (k.to_ascii_lowercase(), v.clone());
        if !keys.contains(&k.as_str()) {
            return Err(format!("`{k}` is not a key here; a {} takes {}", if keys == CLIP_KEYS { "clip" } else { "marker" }, keys.join(", ")));
        }
        ops.push((k, v));
    }
    if target == Target::NewMarker && !ops.iter().any(|(k, _)| k == "at") {
        return Err("m+ needs `at` (seconds)".into());
    }
    Ok(Some(Edit { n, anchor, target, tag, ops, delete }))
}

/// A number of seconds; with a leading sign, relative to `cur`.
fn value(raw: &str, cur: f64, what: &str) -> std::result::Result<f64, String> {
    let v: f64 = raw.parse().map_err(|_| format!("{what} `{raw}` is not a number of seconds"))?;
    let v = if raw.starts_with(['+', '-']) { cur + v } else { v };
    if !v.is_finite() || v.abs() > 1.0e7 {
        return Err(format!("{what} `{raw}` is out of range"));
    }
    Ok(v)
}

/// The id part of a line's anchor (`c281`) when the line has a tagged anchor.
fn anchor_id(line: &str) -> Option<&str> {
    let first = line.split_whitespace().next()?;
    let (head, tag) = split_anchor(first);
    let digits = head.get(1..)?;
    (tag.is_some() && (head.starts_with('c') || head.starts_with('m')) && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then_some(head)
}

/// Apply anchored edits to the active sequence (see the module docs).
pub fn edit(s: &mut Session, text: &str, dry_run: bool, blur_ok: bool) -> Result<Value> {
    let mut edits = Vec::new();
    let mut verb_list: Vec<Verb> = Vec::new();
    for raw in split_edits(text) {
        let n = edits.len() + verb_list.len() + 1;
        let refuse = |e: String| bad(EDIT, format!("edit {n} (`{}`): {e}. Nothing was changed", raw.trim()));
        if let Some(v) = verbs::parse(n, &raw).map_err(refuse)? {
            verb_list.push(v);
        } else if let Some(e) = parse_edit(n, &raw).map_err(refuse)? {
            edits.push(e);
        }
    }
    let n_edits = edits.len() + verb_list.len();
    if n_edits == 0 {
        return Err(bad(EDIT, "no edits: write one like `c281#7f3a start 42.0`"));
    }
    let now_text = render(s, Timecode::Timeline).map_err(|e| bad(EDIT, e))?;
    let now = parse(&now_text).map_err(|e| bad(EDIT, format!("the film's own sheet: {e}")))?;
    let line_text = |line: usize| now_text.lines().nth(line.saturating_sub(1)).unwrap_or_default().trim_end().to_string();

    // ---- every tag must still be the film's: else refuse the whole call, with the lines as they are now
    let mut stale: Vec<String> = Vec::new();
    for e in &edits {
        let found = match e.target {
            Target::Clip(id) => now.clips.iter().find(|c| c.id == id).map(|c| (c.tag.clone(), c.line)),
            Target::Marker(id) => now.markers.iter().find(|m| m.id == Some(id)).map(|m| (m.tag.clone(), m.line)),
            Target::NewMarker => continue,
        };
        match found {
            None => stale.push(format!(
                "edit {} ({}): that {} is not in the film any more",
                e.n,
                e.anchor,
                if matches!(e.target, Target::Clip(_)) { "clip" } else { "marker" }
            )),
            Some((tag, line)) if tag != e.tag => {
                stale.push(format!("edit {} ({}): the line changed since it was read; now:\n{}", e.n, e.anchor, line_text(line)));
            }
            Some(_) => {}
        }
    }
    for v in &verb_list {
        let Some(id) = v.clip else { continue };
        match now.clips.iter().find(|c| c.id == id) {
            None => stale.push(format!("edit {} ({}): that clip is not in the film any more", v.n, v.anchor)),
            Some(c) if c.tag != v.tag => {
                stale.push(format!("edit {} ({}): the line changed since it was read; now:\n{}", v.n, v.anchor, line_text(c.line)));
            }
            Some(_) => {}
        }
    }
    if !stale.is_empty() {
        return Err(bad(
            EDIT,
            format!(
                "{} of {} edit(s) name a line that is not the film's any more. Nothing was changed; write them again against the lines as they are now.\n{}",
                stale.len(),
                n_edits,
                stale.join("\n")
            ),
        ));
    }

    // ---- the film's own sheet with the edits made to it
    let mut edited: Sheet = now.clone();
    edited.from_edits = true;
    edited.blur_ok = blur_ok;
    for c in &mut edited.clips {
        c.line = 0;
    }
    for m in &mut edited.markers {
        m.line = 0;
    }
    let err = |e: &Edit, msg: String| bad(EDIT, format!("edit {} ({}): {msg}. Nothing was changed", e.n, e.anchor));
    for e in &edits {
        match e.target {
            Target::Clip(id) => {
                let Some(pos) = edited.clips.iter().position(|c| c.id == id) else {
                    return Err(err(e, "an earlier edit deletes this clip".into()));
                };
                if e.delete {
                    edited.clips.remove(pos);
                    edited.delete_clips.push((e.n, id));
                    continue;
                }
                let Some(row) = edited.clips.get_mut(pos) else { continue };
                row.line = e.n;
                for (k, v) in &e.ops {
                    match k.as_str() {
                        "in" => row.tin = value(v, row.tin, "in").map_err(|m| err(e, m))?,
                        "out" => row.tout = value(v, row.tout, "out").map_err(|m| err(e, m))?,
                        "start" => {
                            row.moved = true;
                            let len = row.tout - row.tin;
                            row.tin = value(v, row.tin, "start").map_err(|m| err(e, m))?;
                            row.tout = row.tin + len;
                        }
                        "src" => row.src = value(v, row.src, "src").map_err(|m| err(e, m))?,
                        "track" => row.track = v.clone(),
                        _ => row.label = Some(v.clone()),
                    }
                }
            }
            Target::Marker(id) => {
                let Some(pos) = edited.markers.iter().position(|m| m.id == Some(id)) else {
                    return Err(err(e, "an earlier edit deletes this marker".into()));
                };
                if e.delete {
                    edited.markers.remove(pos);
                    edited.delete_markers.push((e.n, id));
                    continue;
                }
                let Some(row) = edited.markers.get_mut(pos) else { continue };
                row.line = e.n;
                set_marker(row, e).map_err(|m| err(e, m))?;
            }
            Target::NewMarker => {
                let mut row = MarkerRow { line: e.n, id: None, tag: None, at: 0.0, dur: 0.0, name: String::new(), comment: String::new() };
                set_marker(&mut row, e).map_err(|m| err(e, m))?;
                edited.markers.push(row);
            }
        }
    }

    carry_slips(s, &edits, &now, &mut edited)?;
    let r = if verb_list.is_empty() {
        apply_here(s, edited, dry_run, false, VIA_EDIT)?
    } else {
        verbs::run(s, (!edits.is_empty()).then_some(edited), &verb_list, dry_run, VIA_EDIT)?
    };
    let applied = r["applied"].as_u64().unwrap_or(0);
    if dry_run || applied == 0 {
        let mut r = r;
        r["edits"] = json!(n_edits);
        return Ok(r);
    }
    // what the agent needs to go on: every line whose text changed, with its new anchor, and what went
    let after_text = render(s, Timecode::Timeline).map_err(|e| bad(EDIT, e))?;
    let before: BTreeSet<&str> = now_text.lines().filter(|l| anchor_id(l).is_some()).map(str::trim_end).collect();
    let lines: Vec<&str> = after_text.lines().filter(|l| anchor_id(l).is_some()).map(str::trim_end).filter(|l| !before.contains(l)).collect();
    let ids_after: BTreeSet<&str> = after_text.lines().filter_map(anchor_id).collect();
    let gone: Vec<&str> = now_text.lines().filter_map(anchor_id).filter(|id| !ids_after.contains(id)).collect();
    let mut answer = json!({"applied": applied, "edits": n_edits, "lines": lines, "gone": gone, "dryRun": false});
    // the file keys shift when a new file lands or the last clip of one goes (AG-08): say the new ones
    let after = parse(&after_text).map_err(|e| bad(EDIT, format!("the film's own sheet: {e}")))?;
    if after.files != now.files {
        answer["files"] = json!(after.files);
        answer["filesNote"] = json!("the file keys changed: these are the cut sheet's now; read hyprcut.sheet.footage again for the rest");
    }
    Ok(answer)
}

/// A slip carries the clip's linked partners, as it does on the timeline: a partner that no edit
/// names gets the same slip, so `c72#4afa src +1` slips picture and sound together instead of being
/// refused because the sound moved too.
fn carry_slips(s: &Session, edits: &[Edit], now: &Sheet, edited: &mut Sheet) -> Result<()> {
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let link_of: BTreeMap<u64, u64> = q.all_tracks().flat_map(|t| t.items.iter()).filter_map(|i| i.link.map(|l| (i.id.0, l))).collect();
    let named: BTreeSet<u64> = edits.iter().filter_map(|e| if let Target::Clip(id) = e.target { Some(id) } else { None }).collect();
    let src_of = |sh: &Sheet, id: u64| sh.clips.iter().find(|c| c.id == id).map(|c| c.src);
    let mut carry = Vec::new();
    for e in edits {
        let Target::Clip(id) = e.target else { continue };
        if e.delete || !e.ops.iter().any(|(k, _)| k == "src") {
            continue;
        }
        let (Some(new), Some(old), Some(link)) = (src_of(edited, id), src_of(now, id), link_of.get(&id)) else { continue };
        for (partner, _) in link_of.iter().filter(|(p, l)| *l == link && **p != id && !named.contains(*p)) {
            carry.push((*partner, new - old, e.n));
        }
    }
    for (partner, delta, n) in carry {
        let Some(old) = src_of(now, partner) else { continue };
        if let Some(row) = edited.clips.iter_mut().find(|c| c.id == partner) {
            row.src = old + delta;
            row.line = n;
        }
    }
    Ok(())
}

fn set_marker(row: &mut MarkerRow, e: &Edit) -> std::result::Result<(), String> {
    for (k, v) in &e.ops {
        match k.as_str() {
            "at" => row.at = value(v, row.at, "at")?,
            "dur" => row.dur = value(v, row.dur, "dur")?,
            "name" => row.name = v.clone(),
            _ => row.comment = v.clone(),
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "hyprcut_sheet_edit_tests.rs"]
mod tests;
