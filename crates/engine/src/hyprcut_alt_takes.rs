// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: alternative takes on a clip, one key to swap (Jesper Makes fork, 19 Dec 2026, AG-13,
//! SPEC-v2 B.4).
//!
//! The agent (or Jesper) hangs second choices on a clip: other source ranges, from the same file or
//! another, each with why it could go there. One key (Alt+T, `hyprcut.alt.swap`) puts the next one
//! in the clip's place; the take that stood there joins the end of the list, so pressing on walks
//! through every take and comes back to the first. Each swap is one undo step.
//!
//! | command | changes the film | what it does |
//! |---|---|---|
//! | `hyprcut.alt.add {"clip", "item"?, "in"\|"inSeconds", "len"?\|"lenSeconds"?, "why"?, "clipWhy"?}` | one undo step | one alternative (or `"takes": [...]` several) |
//! | `hyprcut.alt.swap {"clip"?}` | one undo step | the next take into the clip's slot (Alt+T) |
//! | `hyprcut.alt.list {"clip"?}` | no | one clip's takes, or every clip that has some |
//! | `hyprcut.alt.clear {"clip", "take"?}` | one undo step | one alternative (by its number) or all |
//!
//! **The length rule: the slot stays.** A swap keeps the clip's start and length on the timeline
//! and changes only what it shows: the new take starts at its own in point and runs as long as the
//! slot. Nothing after it moves. B.4 is about machine-placed clips, laid against the voice-over: a
//! ripple would pull every later shot off its line and every cut after it would need checking, which
//! is the opposite of "one key, look, undo". When the take's file ends before the slot is full, the
//! in point moves earlier until it fits; when the whole file is shorter than the slot the swap is
//! refused and nothing changes. A take's `len` is what the agent thought good; it is shown, never
//! used to cut.
//!
//! **Where the takes are kept.** In a stock clip marker on the clip itself: kind Comment, colour
//! Iris, length zero, at the clip's source in point, named `alt takes`. Its comment holds one line
//! per take (`take 17 in 3175200000000 len 1270080000000 why: the wider one`), and a first line
//! `why: ...` for the take standing in the clip now. A clip marker belongs to the clip, so the takes
//! move with every move, ripple and trim, and a `.fcproj` and a `.tokigami` need no new field:
//! FilmCraft opens, shows and keeps them as a clip marker, and a stock save stays a stock save. The
//! cut sheet's clip tag does not hash markers, so adding takes leaves the clip's anchor as it was.
//!
//! **Linked sound.** A clip linked to a partner that shows the same file (picture and its camera
//! sound) carries the partner along: same file, same shift of the in point. A partner from another
//! file (separate sound) stays.

use std::fmt::Write as _;

use filmcraft_project::{ClipId, ItemId, ItemKind, Label, Marker, MarkerId, MarkerKind, Sequence, TrackItem};
use filmcraft_time::{TICKS_PER_SECOND, Tick};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad, f64_p, has_seq, str_p, u64_p};
use crate::hyprcut_sheet::clips_at;
use crate::{EngineError, Result, Session};

pub const ADD: &str = "hyprcut.alt.add";
pub const SWAP: &str = "hyprcut.alt.swap";
pub const LIST: &str = "hyprcut.alt.list";
pub const CLEAR: &str = "hyprcut.alt.clear";
/// The swap's key.
pub const KEY: &str = "Alt+T";

/// The name of the marker that holds a clip's takes.
pub const NAME: &str = "alt takes";
/// How the marker looks where FilmCraft draws clip markers.
pub const COLOR: Label = Label::Iris;
/// Most alternatives on one clip.
pub const MAX_TAKES: usize = 16;
/// Longest reason accepted.
const MAX_WHY: usize = 2000;

pub(crate) fn commands() -> Vec<CommandSpec> {
    let spec = |id, label, shortcut, params, run, journal| CommandSpec {
        id,
        label,
        menu: &[],
        shortcut,
        params,
        enabled: has_seq,
        run,
        journal,
        named: crate::commands::NamedKeys::NONE,
    };
    vec![
        spec(
            ADD,
            "Add Alternative Take",
            None,
            r#"{"clip":"c281#398c"|"c281"|281,"item":u64?,"in":ticks?,"inSeconds":f64?,"len":ticks?,"lenSeconds":f64?,"why":str?,"clipWhy":str?} or {"clip",...,"takes":[{"item"?,"in"|"inSeconds","len"?|"lenSeconds"?,"why"?}]}  (item: the clip's own file when left out)"#,
            add,
            true,
        ),
        spec(
            SWAP,
            "Swap to Next Take",
            Some(KEY),
            r#"{"clip":"c281#398c"|"c281"|281?}  (the selected clip, else the clip with takes under the playhead; the slot stays, see hyprcut_alt_takes)"#,
            swap,
            true,
        ),
        spec(LIST, "List Alternative Takes", None, r#"{"clip":"c281#398c"|"c281"|281?}  (every clip with takes when left out)"#, list, false),
        spec(
            CLEAR,
            "Clear Alternative Takes",
            None,
            r#"{"clip":"c281#398c"|"c281"|281,"take":u64?}  (take: its number from hyprcut.alt.list, 1 first; all when left out)"#,
            clear,
            true,
        ),
    ]
}

/// One alternative: a source range and why it could stand there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Take {
    pub item: ItemId,
    /// Media time of its first frame.
    pub source_in: Tick,
    /// How much of it the agent thought good, in media time; shown, never used to cut.
    pub len: Option<Tick>,
    pub why: String,
}

/// A clip's takes as its marker holds them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Alts {
    /// Why the take standing in the clip now is there.
    pub why: String,
    /// The alternatives, next first.
    pub takes: Vec<Take>,
}

/// True for the clip marker that holds takes.
pub fn is_alts(m: &Marker) -> bool {
    m.kind == MarkerKind::Comment && m.name == NAME
}

/// The takes on a clip, `None` when it has none.
pub fn alts_of(it: &TrackItem) -> Option<Alts> {
    let a = parse(&it.markers.iter().find(|m| is_alts(m))?.comment);
    (!a.takes.is_empty()).then_some(a)
}

/// How many alternatives a clip has (0 for none): what the timeline's mark shows.
pub fn count(it: &TrackItem) -> usize {
    it.markers.iter().find(|m| is_alts(m)).map_or(0, |m| parse(&m.comment).takes.len())
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse(comment: &str) -> Alts {
    let mut a = Alts::default();
    for line in comment.lines() {
        if let Some(w) = line.strip_prefix("why: ") {
            a.why = w.to_string();
            continue;
        }
        let Some(rest) = line.strip_prefix("take ") else { continue };
        let (head, why) = match rest.split_once(" why: ") {
            Some((h, w)) => (h, w.to_string()),
            None => (rest, String::new()),
        };
        let words: Vec<&str> = head.split_whitespace().collect();
        let num = |i: usize| words.get(i).and_then(|w| w.parse::<i64>().ok());
        let (Some(item), Some("in"), Some(at)) = (num(0), words.get(1).copied(), num(2)) else { continue };
        let len = if words.get(3) == Some(&"len") { num(4).map(Tick) } else { None };
        let Ok(item) = u64::try_from(item) else { continue };
        a.takes.push(Take { item: ItemId(item), source_in: Tick(at), len, why });
    }
    a
}

fn write(a: &Alts) -> String {
    let mut out = String::new();
    if !a.why.is_empty() {
        let _ = writeln!(out, "why: {}", a.why);
    }
    for t in &a.takes {
        let _ = write!(out, "take {} in {}", t.item.0, t.source_in.0);
        if let Some(l) = t.len {
            let _ = write!(out, " len {}", l.0);
        }
        if !t.why.is_empty() {
            let _ = write!(out, " why: {}", t.why);
        }
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// Puts `a` on the clip (in its marker, made when missing, dropped when `a` has no takes and no
/// reason). The marker stands at the clip's source in point.
fn store(it: &mut TrackItem, a: &Alts, new_id: impl FnOnce() -> MarkerId) {
    if a.takes.is_empty() && a.why.is_empty() {
        it.markers.retain(|m| !is_alts(m));
        return;
    }
    let comment = write(a);
    if let Some(m) = it.markers.iter_mut().find(|m| is_alts(m)) {
        m.comment = comment;
        m.start = it.source_in;
    } else {
        it.markers.push(Marker {
            url: String::new(),
            author: String::new(),
            custom_color: None,
            id: new_id(),
            start: it.source_in,
            duration: Tick::ZERO,
            name: NAME.into(),
            comment,
            kind: MarkerKind::Comment,
            color: COLOR,
        });
    }
    it.markers.sort_by_key(|m| m.start);
}

/// The clip's anchor as the cut sheet writes it (`c281#398c`).
pub fn anchor(s: &Session, q: &Sequence, it: &TrackItem) -> String {
    let head = format!("c{}#", it.id.0);
    clips_at(s, q, it.start)
        .into_iter()
        .find_map(|l| l.split_whitespace().next().filter(|w| w.starts_with(&head)).map(str::to_string))
        .unwrap_or_else(|| format!("c{}", it.id.0))
}

/// The clip a call names: `"c281#398c"` (refused when the tag is stale), `"c281"` or `281`.
fn named_clip(s: &Session, p: &Value, cmd: &str) -> Result<Option<TrackItem>> {
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let (id, tag) = match p.get("clip") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Number(n)) => (n.as_u64().ok_or_else(|| bad(cmd, "`clip` must be a clip id"))?, None),
        Some(Value::String(t)) => {
            let t = t.trim();
            let (id, tag) = match t.split_once('#') {
                Some((id, tag)) => (id, Some(tag)),
                None => (t, None),
            };
            let id = id.strip_prefix('c').unwrap_or(id).parse::<u64>().map_err(|_| bad(cmd, format!("`{t}` is not a clip (c281#398c, from the cut sheet)")))?;
            (id, tag.map(str::to_string))
        }
        _ => return Err(bad(cmd, "`clip` is an anchor from the cut sheet (c281#398c) or a clip id")),
    };
    let (_, it) = q.find_item(ClipId(id)).ok_or_else(|| bad(cmd, format!("there is no clip c{id} on this sequence (deleted?); read the sheet again")))?;
    if let Some(tag) = tag {
        let now = anchor(s, q, it);
        if now.split_once('#').map(|(_, t)| t) != Some(tag.as_str()) {
            return Err(bad(cmd, format!("c{id} changed since you read it; nothing changed. It is now {now}")));
        }
    }
    Ok(Some(it.clone()))
}

/// The clip a swap works on when the call names none: a selected clip with takes, else a clip with
/// takes under the playhead, picture first, the top track first.
fn default_clip(s: &Session) -> Option<TrackItem> {
    let q = s.active_sequence()?;
    for id in &s.state.selection {
        if let Some((_, it)) = q.find_item(*id)
            && count(it) > 0
        {
            return Some(it.clone());
        }
    }
    let t = s.playhead();
    let video = q.video_tracks.iter().rev();
    video.chain(q.audio_tracks.iter()).flat_map(|tr| tr.items.iter()).find(|it| it.start <= t && t < it.end() && count(it) > 0).cloned()
}

fn ticks_p(p: &Value, key: &str, cmd: &str) -> Result<Option<Tick>> {
    if let Some(v) = p.get(key).filter(|v| !v.is_null()) {
        let t = v.as_i64().ok_or_else(|| bad(cmd, format!("`{key}` is a whole number of ticks ({TICKS_PER_SECOND} a second)")))?;
        return Ok(Some(Tick(t)));
    }
    let secs = format!("{key}Seconds");
    match f64_p(p, &secs) {
        Some(f) if f.is_finite() && f.abs() < 1.0e7 => Ok(Some(Tick((f * TICKS_PER_SECOND as f64).round() as i64))),
        Some(_) => Err(bad(cmd, format!("`{secs}` is out of range"))),
        None => Ok(None),
    }
}

fn why_p(p: &Value, key: &str, cmd: &str) -> Result<Option<String>> {
    let Some(w) = str_p(p, key) else { return Ok(None) };
    let w = one_line(w);
    if w.len() > MAX_WHY {
        return Err(bad(cmd, format!("`{key}` is too long ({} bytes; at most {MAX_WHY})", w.len())));
    }
    Ok(Some(w))
}

/// One take from the call, checked against the project.
fn take_p(s: &Session, p: &Value, clip: &TrackItem) -> Result<Take> {
    let item = match p.get("item") {
        None | Some(Value::Null) => clip.item,
        Some(_) => ItemId(u64_p(p, "item").ok_or_else(|| bad(ADD, "`item` is a project item id"))?),
    };
    let it = s.project.item(item).ok_or_else(|| bad(ADD, format!("there is no project item {}", item.0)))?;
    if s.state.active_sequence == Some(item) {
        return Err(bad(ADD, "a clip's take cannot be the sequence it stands in"));
    }
    if !matches!(it.kind, ItemKind::Media(_) | ItemKind::Subclip { .. } | ItemKind::Sequence(_)) {
        return Err(bad(ADD, format!("item {} is not footage, sound or a sequence", item.0)));
    }
    let source_in = ticks_p(p, "in", ADD)?.ok_or_else(|| bad(ADD, "need `in` (ticks) or `inSeconds`: where the take starts in its file"))?;
    if source_in < Tick::ZERO {
        return Err(bad(ADD, "`in` is before the file starts"));
    }
    let len = ticks_p(p, "len", ADD)?;
    if len.is_some_and(|l| l <= Tick::ZERO) {
        return Err(bad(ADD, "`len` must be longer than zero"));
    }
    Ok(Take { item, source_in, len, why: why_p(p, "why", ADD)?.unwrap_or_default() })
}

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = named_clip(s, p, ADD)?.ok_or_else(|| bad(ADD, "need `clip`: its anchor from the cut sheet (c281#398c)"))?;
    let mut new: Vec<Take> = Vec::new();
    match p.get("takes") {
        Some(Value::Array(list)) => {
            for t in list {
                new.push(take_p(s, t, &clip)?);
            }
        }
        Some(_) => return Err(bad(ADD, "`takes` is a list of {\"item\"?, \"in\"|\"inSeconds\", \"len\"?, \"why\"?}")),
        None => new.push(take_p(s, p, &clip)?),
    }
    let clip_why = why_p(p, "clipWhy", ADD)?;
    if new.is_empty() && clip_why.is_none() {
        return Err(bad(ADD, "nothing to add: `takes` is empty"));
    }
    let mut a = clip.markers.iter().find(|m| is_alts(m)).map(|m| parse(&m.comment)).unwrap_or_default();
    if a.takes.len() + new.len() > MAX_TAKES {
        return Err(bad(ADD, format!("at most {MAX_TAKES} takes on one clip ({} there, {} more asked)", a.takes.len(), new.len())));
    }
    a.takes.extend(new);
    if let Some(w) = clip_why {
        a.why = w;
    }
    let label = if a.takes.len() > 1 { "Add Alternative Takes" } else { "Add Alternative Take" };
    s.edit_sequence(label, |q, ctx, _| {
        let (_, it) = q.find_item_mut(clip.id).ok_or_else(|| EngineError::Other("the clip is gone".into()))?;
        store(it, &a, || MarkerId(ctx.alloc()));
        Ok(())
    })?;
    answer(s, clip.id)
}

/// The name a clip carries after a swap: the new file's name when it showed the old file's name,
/// else the name the person gave it.
fn name_after(s: &Session, it: &TrackItem, new_item: ItemId) -> String {
    let old = s.project.item(it.item).map(|i| i.name.clone());
    match (old, s.project.item(new_item)) {
        (Some(old), Some(new)) if old == it.name => new.name.clone(),
        _ => it.name.clone(),
    }
}

/// Where a take starts so it fills a slot of `need` (media time): at its own in point, moved
/// earlier when its file (from `lo` to `end`; `None` has no end) ends too soon; `None` when the
/// whole file is shorter than the slot.
pub fn fit(source_in: Tick, need: Tick, lo: Tick, end: Option<Tick>) -> Option<Tick> {
    let at = source_in.max(lo);
    match end {
        Some(end) if at + need > end => Some(end - need).filter(|a| *a >= lo),
        _ => Some(at),
    }
}

fn swap(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = match named_clip(s, p, SWAP)? {
        Some(c) => c,
        None => default_clip(s).ok_or_else(|| bad(SWAP, "no clip with alternative takes is selected or under the playhead"))?,
    };
    let Some(mut a) = alts_of(&clip) else {
        return Err(bad(SWAP, format!("c{} has no alternative takes; add some with {ADD}", clip.id.0)));
    };
    let next = a.takes.remove(0);
    let need = Tick((clip.duration.0 as f64 * clip.speed.abs()).round() as i64);
    a.takes.push(Take { item: clip.item, source_in: clip.source_in, len: Some(need), why: std::mem::take(&mut a.why) });
    a.why = next.why.clone();
    let name = name_after(s, &clip, next.item);
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let partners: Vec<(ClipId, String)> = match clip.link {
        Some(l) => q
            .all_tracks()
            .flat_map(|t| t.items.iter())
            .filter(|o| o.id != clip.id && o.link == Some(l) && o.item == clip.item)
            .map(|o| (o.id, name_after(s, o, next.item)))
            .collect(),
        None => Vec::new(),
    };
    s.edit_sequence("Swap Take", |q, ctx, _| {
        let (lo, end) = ((ctx.media_start)(next.item), (ctx.media_duration)(next.item));
        let at = fit(next.source_in, need, lo, end).ok_or_else(|| {
            let long = end.map_or(0.0, |e| (e - lo).seconds());
            bad(SWAP, format!("the next take is {long:.2} s long, the slot needs {:.2} s; nothing changed", need.seconds()))
        })?;
        let shift = at - clip.source_in;
        let (_, it) = q.find_item_mut(clip.id).ok_or_else(|| EngineError::Other("the clip is gone".into()))?;
        it.item = next.item;
        it.source_in = at;
        it.name = name;
        store(it, &a, || MarkerId(ctx.alloc()));
        for (id, name) in partners {
            if let Some((_, o)) = q.find_item_mut(id) {
                o.item = next.item;
                o.source_in += shift;
                o.name = name;
            }
        }
        Ok(())
    })?;
    answer(s, clip.id)
}

fn clear(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = named_clip(s, p, CLEAR)?.ok_or_else(|| bad(CLEAR, "need `clip`: its anchor from the cut sheet (c281#398c)"))?;
    let mut a = clip.markers.iter().find(|m| is_alts(m)).map(|m| parse(&m.comment)).unwrap_or_default();
    match u64_p(p, "take") {
        Some(n) => {
            let i = usize::try_from(n).ok().and_then(|n| n.checked_sub(1)).filter(|i| *i < a.takes.len());
            let i = i.ok_or_else(|| bad(CLEAR, format!("c{} has no take {n} (it has {})", clip.id.0, a.takes.len())))?;
            a.takes.remove(i);
        }
        None => a = Alts::default(),
    }
    s.edit_sequence("Clear Alternative Takes", |q, ctx, _| {
        let (_, it) = q.find_item_mut(clip.id).ok_or_else(|| EngineError::Other("the clip is gone".into()))?;
        store(it, &a, || MarkerId(ctx.alloc()));
        Ok(())
    })?;
    answer(s, clip.id)
}

fn take_json(s: &Session, n: usize, t: &Take) -> Value {
    let file = s.project.item(t.item).map(|i| i.name.clone()).unwrap_or_default();
    json!({
        "take": n, "item": t.item.0, "file": file, "in": t.source_in.0, "inSeconds": t.source_in.seconds(),
        "len": t.len.map(|l| l.0), "lenSeconds": t.len.map(Tick::seconds), "why": t.why,
    })
}

fn clip_json(s: &Session, q: &Sequence, it: &TrackItem) -> Value {
    let a = it.markers.iter().find(|m| is_alts(m)).map(|m| parse(&m.comment)).unwrap_or_default();
    let takes: Vec<Value> = a.takes.iter().enumerate().map(|(i, t)| take_json(s, i + 1, t)).collect();
    let file = s.project.item(it.item).map(|i| i.name.clone()).unwrap_or_default();
    json!({
        "clip": it.id.0, "anchor": anchor(s, q, it), "start": it.start.seconds(), "end": it.end().seconds(),
        "now": {"item": it.item.0, "file": file, "in": it.source_in.0, "inSeconds": it.source_in.seconds(), "why": a.why},
        "takes": takes, "key": KEY,
    })
}

fn answer(s: &Session, id: ClipId) -> Result<Value> {
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let (_, it) = q.find_item(id).ok_or_else(|| EngineError::Other("the clip is gone".into()))?;
    Ok(clip_json(s, q, it))
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(clip) = named_clip(s, p, LIST)? {
        return answer(s, clip.id);
    }
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let clips: Vec<Value> = q.all_tracks().flat_map(|t| t.items.iter()).filter(|it| count(it) > 0).map(|it| clip_json(s, q, it)).collect();
    Ok(json!({"clips": clips, "key": KEY}))
}

#[cfg(test)]
#[path = "hyprcut_alt_takes_tests.rs"]
mod tests;
