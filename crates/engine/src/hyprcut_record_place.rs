//! `record.place` (Record page follow-up, 16 Dec 2026): lay the Record page's takes into the open film.
//!
//! Per script line it takes the last take kept by hand (K, a `kept` line in `takes.jsonl`), else
//! the last good one, and lays them in script order on A1 of a NEW sequence, `vo record N`, with a
//! gap between lines (`gap`, seconds, default [`GAP_S`]). It never overwrites: a second run makes
//! `vo record N+1`. The sequence, the imports and the clips are one undo step (SPEC-v2 B.2).
//!
//! | param | means |
//! |---|---|
//! | `chapter` | 1-based chapter; absent = every chapter, in order |
//! | `box` | the film's box; absent = the box of the open film |
//! | `gap` | seconds between two lines (default 0.4) |
//! | `wait` | read the takes on the calling thread (CLI, headless, tests); never from the GUI |
//!
//! Without `wait` no file is read on the calling thread (HYPRCUT.md rule 7): a worker reads
//! `takes.jsonl` and the WAVs, [`poll`] (from [`Session::poll_persistence`], every UI frame) stages
//! what it read and runs `record.place` again, which then only imports bytes already in memory.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use filmcraft_time::{TICKS_PER_SECOND, Tick};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad, bool_p, str_p, u64_p};
use crate::hyprcut_record::{TakeRecord, film_box, fold_kept, out_dir};
use crate::{EngineError, Result, Session};

const CMD: &str = "record.place";
/// Quiet between two lines, in seconds.
pub const GAP_S: f64 = 0.4;
/// The name of the sequences this makes, before the number.
pub const SEQ_NAME: &str = "vo record";

/// Per line, the take to place: the last one kept by hand, else the last good one. Sorted by
/// chapter, then line. `chapter` is 0-based, as in `takes.jsonl`.
pub fn pick(takes: &[TakeRecord], chapter: Option<usize>) -> Vec<TakeRecord> {
    let mut lines: BTreeMap<(usize, usize), Vec<&TakeRecord>> = BTreeMap::new();
    for t in takes.iter().filter(|t| chapter.is_none_or(|c| c == t.chapter)) {
        lines.entry((t.chapter, t.line)).or_default().push(t);
    }
    // the same choice listening makes (RE-03)
    lines.into_values().filter_map(|l| crate::hyprcut_record::chosen(l).cloned()).collect()
}

/// Lines that have takes but none to place (every take clipped, short or quiet), 0-based.
fn unplaceable(takes: &[TakeRecord], picked: &[TakeRecord], chapter: Option<usize>) -> Vec<(usize, usize)> {
    let mut lines: Vec<(usize, usize)> = takes.iter().filter(|t| chapter.is_none_or(|c| c == t.chapter)).map(|t| (t.chapter, t.line)).collect();
    lines.sort_unstable();
    lines.dedup();
    lines.retain(|l| !picked.iter().any(|p| (p.chapter, p.line) == *l));
    lines
}

/// What the worker read: the takes to place with their bytes.
pub struct Picked {
    key: String,
    lines: Vec<(TakeRecord, String, Arc<[u8]>)>,
    unplaceable: Vec<(usize, usize)>,
    /// Picked takes whose file could not be read: chapter, line (0-based) and path.
    missing: Vec<(usize, usize, String)>,
}

/// Reads `takes.jsonl` and the picked WAVs. Touches the drive: never on the UI thread.
fn read_box(key: String, raw: PathBuf, chapter: Option<usize>) -> std::result::Result<Picked, String> {
    let log = raw.join("takes.jsonl");
    let text = std::fs::read_to_string(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let takes = fold_kept(text.lines().filter_map(|l| serde_json::from_str::<TakeRecord>(l).ok()).collect());
    let picked = pick(&takes, chapter);
    let unplaceable = unplaceable(&takes, &picked, chapter);
    let mut lines = Vec::new();
    let mut missing = Vec::new();
    for t in picked {
        let path = if Path::new(&t.file).is_absolute() { PathBuf::from(&t.file) } else { raw.join(&t.file) };
        match std::fs::read(&path) {
            Ok(b) => lines.push((t, path.to_string_lossy().into_owned(), Arc::from(b))),
            Err(_) => missing.push((t.chapter, t.line, path.to_string_lossy().into_owned())),
        }
    }
    Ok(Picked { key, lines, unplaceable, missing })
}

struct Pending {
    rx: mpsc::Receiver<std::result::Result<Picked, String>>,
    params: Value,
    epoch: u64,
}

thread_local! {
    /// The worker in flight (one at a time), on the session's thread.
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
    /// What a finished worker read, for the `record.place` that [`poll`] runs.
    static STAGED: RefCell<Option<Picked>> = const { RefCell::new(None) };
}

fn take_staged(key: &str) -> Option<Picked> {
    STAGED.with(|s| {
        let mut slot = s.borrow_mut();
        match slot.take() {
            Some(p) if p.key == key => Some(p),
            other => {
                *slot = other;
                None
            }
        }
    })
}

/// Called every UI frame: a finished worker's read is placed through `record.place`.
pub fn poll(s: &mut Session) {
    let done = PENDING.with(|p| {
        let mut slot = p.borrow_mut();
        let got = slot.as_ref().map(|j| j.rx.try_recv());
        match got {
            Some(Ok(r)) => slot.take().map(|j| (r, j)),
            Some(Err(mpsc::TryRecvError::Disconnected)) => slot.take().map(|j| (Err("the take reader stopped".to_string()), j)),
            _ => None,
        }
    });
    let Some((read, job)) = done else { return };
    if job.epoch != s.document_epoch {
        s.error_toast(CMD, "Place Recorded VO: another film was opened; nothing was placed");
        return;
    }
    match read {
        Err(e) => s.error_toast(CMD, format!("Place Recorded VO: {e}")),
        Ok(picked) => {
            STAGED.with(|st| *st.borrow_mut() = Some(picked));
            let r = s.execute(CMD, job.params);
            STAGED.with(|st| *st.borrow_mut() = None);
            match r {
                Ok(v) => s.toast(placed_text(&v)),
                Err(e) => s.error_toast(CMD, format!("Place Recorded VO: {e}")),
            }
        }
    }
}

/// The next free `vo record N`.
fn next_name(s: &Session) -> String {
    let prefix = format!("{SEQ_NAME} ");
    let n = s.project.sequences().filter_map(|q| q.name.strip_prefix(&prefix)?.trim().parse::<u64>().ok()).max().unwrap_or(0);
    format!("{prefix}{}", n + 1)
}

fn place(s: &mut Session, p: &Value) -> Result<Value> {
    let chapter = match u64_p(p, "chapter") {
        Some(0) => return Err(bad(CMD, "chapter is 1-based")),
        Some(n) => Some(n as usize - 1),
        None => None,
    };
    let gap = match p.get("gap") {
        None | Some(Value::Null) => GAP_S,
        Some(v) => v.as_f64().filter(|g| g.is_finite() && (0.0..=60.0).contains(g)).ok_or_else(|| bad(CMD, "gap is seconds, 0 to 60"))?,
    };
    let film = match str_p(p, "box") {
        Some(b) => PathBuf::from(b),
        None => s.path.as_deref().and_then(film_box).ok_or_else(|| bad(CMD, "save the film first, or name the box"))?,
    };
    let raw = out_dir(&film);
    let key = format!("{}|{chapter:?}", raw.display());
    let picked = match take_staged(&key) {
        Some(picked) => picked,
        None if bool_p(p, "wait").unwrap_or(false) => read_box(key, raw, chapter).map_err(|e| bad(CMD, e))?,
        None => return start(s, p, key, raw, chapter),
    };
    lay(s, picked, gap)
}

/// Starts the worker and answers at once.
fn start(s: &mut Session, p: &Value, key: String, raw: PathBuf, chapter: Option<usize>) -> Result<Value> {
    if PENDING.with(|j| j.borrow().is_some()) {
        return Err(bad(CMD, "already reading takes for a placement; wait for it"));
    }
    let (tx, rx) = mpsc::channel();
    let k = key.clone();
    std::thread::Builder::new()
        .name("record place".into())
        .spawn(move || {
            let _ = tx.send(read_box(k, raw, chapter));
        })
        .map_err(|e| bad(CMD, e.to_string()))?;
    PENDING.with(|j| *j.borrow_mut() = Some(Pending { rx, params: p.clone(), epoch: s.document_epoch }));
    Ok(json!({"loading": true, "box": key.split('|').next().unwrap_or_default()}))
}

/// Builds the sequence from bytes in memory: one undo step, nothing on a drive.
fn lay(s: &mut Session, picked: Picked, gap: f64) -> Result<Value> {
    if picked.lines.is_empty() {
        let lines: Vec<String> = picked.missing.iter().map(|(c, l, _)| format!("chapter {} line {}", c + 1, l + 1)).collect();
        return Err(bad(CMD, format!("no good or kept take to place ({} files missing: {})", picked.missing.len(), lines.join(", "))));
    }
    let name = next_name(s);
    let gap = Tick((gap * TICKS_PER_SECOND as f64).round() as i64);
    let (seq, placed) = s.one_undo_step_or_none("Place Recorded VO", |s| -> Result<_> {
        let seq = s.execute("file.newSequence", json!({"name": name, "video": 1, "audio": 1}))?["sequence"]
            .as_u64()
            .ok_or_else(|| EngineError::Other("file.newSequence gave no sequence".into()))?;
        let mut at = Tick::ZERO;
        let mut placed = Vec::new();
        for (t, path, bytes) in picked.lines {
            let item = crate::commands::import_bytes(s, &path, bytes, None)?;
            s.execute("timeline.place", json!({"item": item.0, "time": at.0, "track": "A1"}))?;
            let end = s.active_sequence().and_then(|q| q.audio_tracks.first()).and_then(|a| a.items.iter().map(|i| i.end()).max()).unwrap_or(at);
            placed.push(json!({"chapter": t.chapter + 1, "line": t.line + 1, "take": t.take, "kept": t.kept, "file": path, "start": at.0}));
            at = end + gap;
        }
        Ok((seq, placed))
    })?;
    let unplaceable: Vec<Value> = picked.unplaceable.iter().map(|(c, l)| json!({"chapter": c + 1, "line": l + 1})).collect();
    let missing: Vec<&String> = picked.missing.iter().map(|(_, _, p)| p).collect();
    let missing_lines: Vec<Value> = picked.missing.iter().map(|(c, l, p)| json!({"chapter": c + 1, "line": l + 1, "file": p})).collect();
    Ok(json!({"sequence": seq, "name": name, "placed": placed, "unplaceable": unplaceable, "missing": missing, "missingLines": missing_lines}))
}

/// The toast after a placement: how many lines landed, and every line that did not, and why (RE-03).
pub fn placed_text(v: &Value) -> String {
    let n = v["placed"].as_array().map_or(0, Vec::len);
    let mut text = format!("{n} lines placed in {}", v["name"].as_str().unwrap_or(SEQ_NAME));
    let line = |l: &Value| format!("chapter {} line {}", l["chapter"], l["line"]);
    let missing: Vec<String> = v["missingLines"].as_array().map(|a| a.iter().map(line).collect()).unwrap_or_default();
    let no_take: Vec<String> = v["unplaceable"].as_array().map(|a| a.iter().map(line).collect()).unwrap_or_default();
    if !missing.is_empty() {
        text.push_str(&format!(". Not placed, the file is missing: {}", missing.join(", ")));
    }
    if !no_take.is_empty() {
        text.push_str(&format!(". Not placed, no good or kept take: {}", no_take.join(", ")));
    }
    text
}

pub fn commands() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: CMD,
        label: "Place Recorded VO",
        menu: &[],
        shortcut: None,
        params: r#"{"chapter":n?,"box":dir?,"gap":seconds?,"wait":bool?}"#,
        enabled: crate::commands::always,
        run: place,
        journal: true,
        named: crate::commands::NamedKeys::NONE,
    }]
}

#[cfg(test)]
#[path = "hyprcut_record_place_tests.rs"]
mod tests;
