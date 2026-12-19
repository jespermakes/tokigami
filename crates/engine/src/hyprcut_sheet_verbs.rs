//! Sheet verbs (Jesper Makes fork, AG-03, 19 Dec 2026): the edits a cut sheet line cannot say by
//! changing numbers. They go in `hyprcut.sheet.edit`, one per edit, next to anchored edits:
//!
//! | verb | does |
//! |---|---|
//! | `ripple c281#7f3a` | ripple delete: the clip and its linked partners go, everything later moves up |
//! | `split c281#7f3a at 12.5` | cuts the clip (and its linked partners) at 12.5 s on the timeline |
//! | `enable c281#7f3a` / `disable c281#7f3a` | turns the clip and its linked partners on or off |
//! | `speed c281#7f3a 2.0` (`... 0.5 ripple`) | plays it at 2x (0.5 = half speed); `ripple` moves the clips after it |
//! | `insert f3 10.0 14.0 at 42.0` (`... track V2`) | inserts seconds 10 to 14 of file f3 at 42 s, pushing later clips right |
//!
//! A verb names its clip by the full anchor, checked like every edit: a stale tag refuses the whole
//! call. File keys are the sheet's (`f3`), and the footage sheet's for files not on the timeline:
//! both number the same dictionary ([`super::file_dictionary`]). Anchored changes run first, then
//! the verbs in the order given, all as one undo step; a verb that fails takes the whole call back.

use filmcraft_project::{ClipId, ItemId};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use super::{DRY_RUN, Sheet, Via, apply_here, file_dictionary, frame_tick, split_anchor, words};
use crate::commands::bad;
use crate::{EngineError, Result, Session};

/// What a verb does.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Kind {
    Ripple,
    Split { at: f64 },
    Enable(bool),
    Speed { factor: f64, ripple: bool },
    Insert { key: String, from: f64, to: f64, at: f64, track: Option<String> },
}

#[derive(Clone, Debug)]
pub(super) struct Verb {
    pub n: usize,
    /// The anchor as written (`c281#7f3a`), or the file key for an insert.
    pub anchor: String,
    /// The clip it names; `None` for an insert.
    pub clip: Option<u64>,
    pub tag: Option<String>,
    pub kind: Kind,
}

const VERBS: &[&str] = &["ripple", "split", "enable", "disable", "speed", "insert"];

fn secs(raw: &str, what: &str) -> std::result::Result<f64, String> {
    let v: f64 = raw.parse().map_err(|_| format!("{what} `{raw}` is not a number of seconds"))?;
    if !v.is_finite() || !(0.0..=1.0e7).contains(&v) {
        return Err(format!("{what} `{raw}` is out of range"));
    }
    Ok(v)
}

/// The clip anchor of a verb: `c281#7f3a`, tag required.
fn clip_anchor(raw: &str) -> std::result::Result<(u64, String), String> {
    let (head, tag) = split_anchor(raw);
    let id = head.strip_prefix('c').filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())).and_then(|d| d.parse().ok());
    match (id, tag) {
        (Some(id), Some(tag)) => Ok((id, tag)),
        (Some(_), None) => Err(format!("`{raw}` has no tag: copy the whole anchor from the sheet ({head}#....), so a stale line is caught")),
        _ => Err(format!("`{raw}` is not a clip anchor (c281#7f3a)")),
    }
}

/// A verb edit, or `None` when the edit does not start with a verb.
pub(super) fn parse(n: usize, raw: &str) -> std::result::Result<Option<Verb>, String> {
    let w = words(raw)?;
    let Some(first) = w.first().map(|f| f.to_ascii_lowercase()) else { return Ok(None) };
    if !VERBS.contains(&first.as_str()) {
        return Ok(None);
    }
    let arg = |i: usize, what: &str| w.get(i).cloned().ok_or_else(|| format!("`{first}` needs {what}"));
    if first == "insert" {
        // insert f3 10.0 14.0 at 42.0 [track V2]
        let key = arg(1, "a file key (f3)")?;
        if !(key.starts_with('f') && key.len() > 1 && key[1..].bytes().all(|b| b.is_ascii_digit())) {
            return Err(format!("`{key}` is not a file key (f3, from the sheet or the footage sheet)"));
        }
        let from = secs(&arg(2, "the source seconds it starts at")?, "from")?;
        let to = secs(&arg(3, "the source seconds it ends at")?, "to")?;
        if to <= from {
            return Err(format!("the range {from} to {to} is empty: write insert f3 FROM TO at TIME"));
        }
        if w.get(4).map(|k| k.to_ascii_lowercase()).as_deref() != Some("at") {
            return Err("write insert f3 FROM TO at TIME (track V2)".into());
        }
        let at = secs(&arg(5, "the timeline seconds after `at`")?, "at")?;
        let track = match (w.get(6).map(|k| k.to_ascii_lowercase()), w.get(7)) {
            (None, _) => None,
            (Some(k), Some(t)) if k == "track" && w.len() == 8 => Some(t.clone()),
            _ => return Err("after `at TIME` only `track V2` may follow".into()),
        };
        return Ok(Some(Verb { n, anchor: key.clone(), clip: None, tag: None, kind: Kind::Insert { key, from, to, at, track } }));
    }
    let (id, tag) = clip_anchor(&arg(1, "a clip anchor (c281#7f3a)")?)?;
    let rest: Vec<String> = w.get(2..).unwrap_or_default().iter().map(|x| x.to_ascii_lowercase()).collect();
    let kind = match first.as_str() {
        "ripple" | "enable" | "disable" if !rest.is_empty() => return Err(format!("`{first}` takes only the anchor")),
        "ripple" => Kind::Ripple,
        "enable" => Kind::Enable(true),
        "disable" => Kind::Enable(false),
        "split" => match rest.as_slice() {
            [k, v] if k == "at" => Kind::Split { at: secs(v, "at")? },
            _ => return Err("write split c281#7f3a at SECONDS (timeline seconds)".into()),
        },
        _ => {
            let (factor, ripple) = match rest.as_slice() {
                [f] => (f, false),
                [f, r] if r == "ripple" => (f, true),
                _ => return Err("write speed c281#7f3a FACTOR (2.0 is twice as fast, 0.5 half), and `ripple` to move later clips".into()),
            };
            let factor: f64 = factor.parse().map_err(|_| format!("speed `{factor}` is not a number"))?;
            if !(0.01..=100.0).contains(&factor) {
                return Err(format!("speed {factor} is out of range (0.01 to 100)"));
            }
            Kind::Speed { factor, ripple }
        }
    };
    let anchor = w.get(1).cloned().unwrap_or_default();
    Ok(Some(Verb { n, anchor, clip: Some(id), tag: Some(tag), kind }))
}

/// Anchored edits (when any), then the verbs, as one undo step; a dry run takes everything back.
pub(super) fn run(s: &mut Session, edited: Option<Sheet>, verbs: &[Verb], dry_run: bool, via: Via) -> Result<Value> {
    let mut done: Vec<Value> = Vec::new();
    let r = s.edit_group(via.label, |s| {
        if let Some(sheet) = edited {
            let r = apply_here(s, sheet, false, false, via)?;
            if let Some(cmds) = r["commands"].as_array() {
                done.extend(cmds.iter().cloned());
            }
        }
        for v in verbs {
            let step = one(s, v).map_err(|e| bad(via.cmd, format!("edit {} ({}): {e}. Nothing was changed", v.n, v.anchor)))?;
            done.push(step);
        }
        if dry_run { Err(EngineError::Other(DRY_RUN.into())) } else { Ok(()) }
    });
    match r {
        Ok(()) => {}
        Err(EngineError::Other(m)) if m == DRY_RUN => {}
        Err(e) => return Err(e),
    }
    Ok(json!({"applied": done.len(), "commands": done, "dryRun": dry_run}))
}

/// The clip and its linked partners.
fn with_partners(s: &Session, id: ClipId) -> Vec<ClipId> {
    let Some(q) = s.active_sequence() else { return vec![id] };
    let link = q.find_item(id).and_then(|(_, i)| i.link);
    let mut out = vec![id];
    if let Some(l) = link {
        out.extend(q.all_tracks().flat_map(|t| t.items.iter()).filter(|i| i.link == Some(l) && i.id != id).map(|i| i.id));
    }
    out
}

/// Run one verb; the answer is the step it ran, as `commands` lists them.
fn one(s: &mut Session, v: &Verb) -> std::result::Result<Value, String> {
    let clip = v.clip.map(ClipId);
    let exec = |s: &mut Session, cmd: &str, p: Value| -> std::result::Result<Value, String> {
        s.execute(cmd, p.clone()).map_err(|e| format!("{cmd}: {e}"))?;
        Ok(json!({"id": cmd, "params": p}))
    };
    let rate = s.sequence_rate();
    match (&v.kind, clip) {
        (Kind::Ripple, Some(c)) => exec(s, "edit.rippleDelete", json!({"clips": [c.0]})),
        (Kind::Split { at }, Some(c)) => {
            let (start, end) = s.active_sequence().and_then(|q| q.find_item(c)).map(|(_, i)| (i.start, i.end())).ok_or("the clip is gone")?;
            let t = frame_tick(rate, *at);
            if t <= start || t >= end {
                return Err(format!("{at} s is not inside the clip ({} to {} s)", super::secs(start), super::secs(end)));
            }
            exec(s, "timeline.razor", json!({"clip": c.0, "time": t.0}))
        }
        (Kind::Enable(on), Some(c)) => {
            let ids = with_partners(s, c);
            let on = *on;
            s.edit_sequence(if on { "Enable" } else { "Disable" }, |q, _, _| {
                for id in &ids {
                    if let Some((_, it)) = q.find_item_mut(*id) {
                        it.enabled = on;
                    }
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
            Ok(json!({"id": "clip.enable", "params": {"clips": ids.iter().map(|c| c.0).collect::<Vec<_>>(), "enabled": on}}))
        }
        (Kind::Speed { factor, ripple }, Some(c)) => exec(s, "clip.speedDuration", json!({"clips": [c.0], "speed": factor * 100.0, "ripple": ripple})),
        (Kind::Insert { key, from, to, at, track }, None) => {
            let q = s.active_sequence().ok_or("no sequence is open")?;
            let dict = file_dictionary(s, q, true);
            let k: usize = key.get(1..).and_then(|d| d.parse().ok()).ok_or("bad file key")?;
            let (path, item): &(String, ItemId) = k
                .checked_sub(1)
                .and_then(|i| dict.get(i))
                .ok_or_else(|| format!("no file {key}: the sheet and the footage sheet list {} files", dict.len()))?;
            let mut p = json!({
                "item": item.0,
                "time": frame_tick(rate, *at).0,
                "sourceIn": Tick::from_seconds_f64(*from).0,
                "duration": Tick::from_seconds_f64(to - from).0,
                "insert": true,
            });
            if let Some(t) = track {
                p["track"] = json!(t);
            }
            exec(s, "timeline.place", p).map_err(|e| format!("{e} (file {key} is {path})"))
        }
        _ => Err("this verb has no clip".into()),
    }
}

#[cfg(test)]
#[path = "hyprcut_sheet_verbs_tests.rs"]
mod tests;
