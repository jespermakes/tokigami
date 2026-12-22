//! The rough cut lands live (18 Dec 2026): our design notes on the land contract, 18 Dec 2026
//! and our design notes on the agent working visibly, 18 Dec 2026.
//!
//! A rough cut run writes `status.jsonl` and one land file per chapter draft and final (the
//! contract, [`crate::hyprcut_live_contract`]). The window's watcher reads them on a worker and
//! hands them to `hyprcut.live.feed`, which lands each chapter on the run's own sequence,
//! `rough cut (agent)`: one undo step a landing, a final replacing its draft in place, a chapter
//! whose length changed moving the chapters after it. It never touches another sequence. The first
//! landing of a run switches the timeline to the run's sequence (Jesper, 18 Dec); later ones leave
//! the timeline where the user put it.
//!
//! | command | does |
//! |---|---|
//! | `hyprcut.live.feed {lines, lands, skipMissing?}` | status lines (objects) and the land files they name (`{path: object}`); lands what they say, or answers `needs` with the files to import first and changes nothing (`skipMissing`: lands the chapters that can) |
//! | `hyprcut.live.get {}` | the run as the strip reads it |
//! | `hyprcut.live.watch {room?}` / `hyprcut.live.stop {}` | the window's watcher (window only) |
//!
//! Nothing here reads a drive: the land files come in as JSON, the footage must be in the bin.
//! `HYPRCUT_LIVE=off` switches it all off (the kill switch); it is on otherwise.

use std::collections::BTreeMap;
use std::sync::Mutex;

use filmcraft_project::{ClipId, ItemId, ItemKind, MediaRef};
use filmcraft_time::{TICKS_PER_SECOND, Tick};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad};
use crate::hyprcut_live_contract::{self as contract, Board, Event, Land};
use crate::{EngineError, Result, Session};

/// The kill switch.
pub const SWITCH: &str = "HYPRCUT_LIVE";
pub const FEED: &str = "hyprcut.live.feed";
pub const GET: &str = "hyprcut.live.get";
pub const WATCH: &str = "hyprcut.live.watch";
pub const STOP: &str = "hyprcut.live.stop";
/// The VO cut's card: follows a vocut out folder (window only).
pub const VOCUT_WATCH: &str = "hyprcut.vocut.watch";
/// The run's sequence.
pub const NAME: &str = "rough cut (agent)";

/// False only when `HYPRCUT_LIVE=off`.
pub fn switched_on() -> bool {
    !std::env::var(SWITCH).is_ok_and(|v| v.eq_ignore_ascii_case("off"))
}

/// What one chapter put on the run's sequence: taken off when the chapter lands again, shifted
/// when a chapter before it changes length.
#[derive(Clone, Default)]
struct Placed {
    clips: Vec<ClipId>,
    markers: Vec<u64>,
}

#[derive(Default)]
struct State {
    board: Board,
    /// The run's sequence, once something landed.
    seq: Option<ItemId>,
    /// What landed per chapter (the lengths behind the slots).
    lands: BTreeMap<String, Land>,
    /// The clips and markers each chapter put on the run's sequence.
    placed: BTreeMap<String, Placed>,
    /// Lines or files that did not read, in words (the newest few).
    unread: Vec<String>,
    /// The watcher's own word (watching which room, or why it stopped).
    watching: Option<String>,
}

static LIVE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = LIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    f(g.get_or_insert_with(State::default))
}

/// The run as the strip reads it: the board, what could not be read, the watcher's word. None
/// before a run.
pub fn snapshot() -> Option<(Board, Vec<String>, Option<String>)> {
    with(|st| (!st.board.chapters.is_empty() || st.watching.is_some()).then(|| (st.board.clone(), st.unread.clone(), st.watching.clone())))
}

/// The watcher says what it watches, or why it stopped (None: it stopped quietly).
pub fn set_watching(word: Option<String>) {
    with(|st| st.watching = word);
}

/// Forgets the run (tests; a new film).
pub fn reset() {
    with(|st| *st = State::default());
}

fn note_unread(st: &mut State, what: String) {
    st.unread.push(what);
    let n = st.unread.len();
    if n > 8 {
        st.unread.drain(..n - 8);
    }
}

/// The bin item that plays `file`: the first media item with that exact path.
pub fn item_for(s: &Session, file: &str) -> Option<ItemId> {
    s.project.items.iter().find_map(|(id, it)| match &it.kind {
        ItemKind::Media(m) if matches!(&m.media, MediaRef::File { path } if path == file) => Some(*id),
        _ => None,
    })
}

fn ticks(seconds: f64) -> Tick {
    Tick((seconds * TICKS_PER_SECOND as f64).round() as i64)
}

/// `seconds` on the active sequence's frame grid. Everything the run lays and shifts sits on it,
/// as `timeline.place` would put it anyway: off the grid, a placed clip could reach a part of a
/// frame into the next chapter and be cut by it, and a shift by an exact amount then collided.
fn grid(s: &Session, seconds: f64) -> Tick {
    s.sequence_rate().snap_nearest(ticks(seconds))
}

fn feed(s: &mut Session, p: &Value) -> Result<Value> {
    if !switched_on() {
        return Err(bad(FEED, format!("the live rough cut is switched off ({SWITCH}=off)")));
    }
    let lines = p.get("lines").and_then(Value::as_array).cloned().unwrap_or_default();
    let files = p.get("lands").and_then(Value::as_object).cloned().unwrap_or_default();
    // read everything first: nothing changes until all of it is known to land
    let mut events = Vec::new();
    let mut unread = Vec::new();
    for (n, l) in lines.iter().enumerate() {
        match contract::event(l) {
            Ok(e) => events.push(e),
            Err(why) => unread.push(format!("status line {}: {why}", n + 1)),
        }
    }
    let mut lands: BTreeMap<String, Land> = BTreeMap::new();
    for (path, (chapter, draft)) in contract::land_files(&events) {
        match files.get(&path).map(contract::land) {
            Some(Ok(mut l)) => {
                l.draft = draft; // the status line says which it is
                l.chapter = chapter;
                lands.insert(path, l);
            }
            Some(Err(why)) => unread.push(format!("{path}: {why}")),
            None => unread.push(format!("{path}: the file was not there to read")),
        }
    }
    let bin = bin_index(s);
    let mut needs: Vec<String> = lands.values().flat_map(|l| l.clips.iter().map(|c| c.file.clone())).filter(|f| !bin.contains_key(f.as_str())).collect();
    drop(bin);
    needs.sort();
    needs.dedup();
    if !needs.is_empty() {
        if !p.get("skipMissing").and_then(Value::as_bool).unwrap_or(false) {
            return Ok(json!({"needs": needs, "applied": false}));
        }
        // after an import that did not bring them in: the chapters that need them wait for a
        // later draft or final, and the strip says which files
        lands.retain(|path, l| {
            let missing: Vec<&str> = l.clips.iter().map(|c| c.file.as_str()).filter(|f| needs.iter().any(|n| n == f)).collect();
            if let Some(f) = missing.first() {
                unread.push(format!("{path}: {f} could not be imported"));
            }
            missing.is_empty()
        });
    }
    let mut landed = Vec::new();
    let mut errors = Vec::new();
    for e in &events {
        let new_run = matches!(e, Event::Run { .. });
        with(|st| {
            if new_run {
                // a new run gets a new sequence; the old one stays as it is
                st.seq = None;
                st.lands.clear();
                st.placed.clear();
                st.unread.clear();
            }
            st.board.apply(e);
        });
        let (file, t) = match e {
            Event::Draft { file, t, .. } | Event::Final { file, t, .. } => (file, *t),
            _ => continue,
        };
        let Some(l) = lands.get(file) else { continue };
        match land(s, l, t) {
            Ok(v) => landed.push(v),
            Err(err) => {
                let msg = format!("{}: {err}", l.chapter);
                with(|st| st.board.error = Some((format!("could not land {msg}"), false)));
                errors.push(msg);
            }
        }
    }
    with(|st| {
        for u in &unread {
            note_unread(st, u.clone());
        }
    });
    Ok(json!({"applied": true, "events": events.len(), "landed": landed, "errors": errors, "unread": unread}))
}

/// The tracks a set of land files needs: (video, audio).
fn tracks_needed<'a>(lands: impl Iterator<Item = &'a Land>) -> (usize, usize) {
    lands.flat_map(|l| l.clips.iter()).fold((1, 1), |(v, a), c| if c.video { (v.max(c.track), a) } else { (v, a.max(c.track)) })
}

/// Lands one chapter: its slot and every landed chapter after it are laid again, one undo step.
fn land(s: &mut Session, l: &Land, t: f64) -> Result<Value> {
    // only what this landing needs of the run: not every land file landed so far
    let (board, known, (need_v, need_a), placed) = with(|st| {
        let need = tracks_needed(st.lands.iter().filter(|(k, _)| **k != l.chapter).map(|(_, v)| v).chain(std::iter::once(l)));
        (st.board.clone(), st.seq, need, st.placed.clone())
    });
    let Some(i) = board.index(&l.chapter) else {
        return Err(bad(FEED, format!("chapter {} is not in the run", l.chapter)));
    };
    let mut after = board.clone();
    after.landed(&l.chapter, l.duration, l.draft, t, l.clips.len());
    let slots = after.slots();
    let known = known.filter(|id| s.project.sequence(*id).is_some());
    let first = known.is_none();
    let watching = s.state.active_sequence;
    // the landed chapters after this one, and how far a change of this chapter's length moves
    // them: the same for all of them, so they shift in one move and are not laid again
    let later: Vec<String> = board.chapters.iter().skip(i + 1).filter(|c| placed.contains_key(&c.planned.key)).map(|c| c.planned.key.clone()).collect();
    let before = board.slots();
    let first_later = board.chapters.iter().enumerate().skip(i + 1).find(|(_, c)| placed.contains_key(&c.planned.key)).map(|(j, _)| j);
    let mut moved = 0;
    let label = format!("Agent: {} {}", board.chapters[i].planned.title, if l.draft { "draft" } else { "final" });
    let mut laid = Placed::default();
    let r = s.one_undo_step_or_none(&label, |s| -> Result<ItemId> {
        let seq = match known {
            Some(id) => id,
            None => ItemId(
                s.execute("file.newSequence", json!({"name": NAME, "video": need_v.max(3), "audio": need_a.max(4)}))?["sequence"]
                    .as_u64()
                    .ok_or_else(|| EngineError::Other("file.newSequence gave no sequence".into()))?,
            ),
        };
        s.state.active_sequence = Some(seq);
        let have_v = s.project.sequence(seq).map_or(0, |q| q.video_tracks.len());
        if need_v > have_v {
            return Err(bad(FEED, format!("the chapter needs V{need_v}; the run's sequence has V{have_v}")));
        }
        let by = first_later.map_or(0, |j| grid(s, slots[j].0).0 - grid(s, before[j].0).0);
        let plan = plan_lay(s, l, slots[i].0)?;
        let old = placed.get(&l.chapter).cloned().unwrap_or_default();
        let shifted: Vec<Placed> = if by != 0 { later.iter().filter_map(|k| placed.get(k).cloned()).collect() } else { Vec::new() };
        laid = s.edit(&label, |p, _| apply_landing(p, seq, &old, &shifted, by, &plan, need_a))?;
        moved = shifted.len();
        Ok(seq)
    });
    let seq = match r {
        Ok(seq) => seq,
        Err(e) => {
            s.state.active_sequence = watching.filter(|w| s.project.sequence(*w).is_some());
            return Err(e);
        }
    };
    // the first landing shows the run; the rest leave the timeline where the user has it
    if first || watching.is_none_or(|w| s.project.sequence(w).is_none()) {
        s.state.active_sequence = Some(seq);
        if !s.state.open_sequences.contains(&seq) {
            s.state.open_sequences.push(seq);
        }
        s.events.push(crate::Event::OpenSequence(seq));
    } else {
        s.state.active_sequence = watching;
    }
    let clips = l.clips.len();
    with(|st| {
        st.seq = Some(seq);
        st.board.landed(&l.chapter, l.duration, l.draft, t, clips);
        st.lands.insert(l.chapter.clone(), l.clone());
        st.placed.insert(l.chapter.clone(), laid);
    });
    Ok(json!({"chapter": l.chapter, "draft": l.draft, "clips": clips, "at": slots[i].0, "duration": l.duration, "sequence": seq.0, "moved": moved}))
}

/// One clip (or a linked picture and sound) a landing puts down, read before the edit.
struct Want {
    item: ItemId,
    name: Option<String>,
    video: Option<usize>,
    audio: Option<usize>,
    start: Tick,
    range: filmcraft_time::TimeRange,
}

/// What a landing lays, worked out from the session before its one edit: the clips on the frame
/// grid, what the overwrite needs to know of each item, and the markers.
struct LayPlan {
    wants: Vec<Want>,
    /// per item: media duration, media start, picture size, pixel aspect
    items: BTreeMap<ItemId, (Option<Tick>, Tick, (u32, u32), Option<(u32, u32)>)>,
    scaling: String,
    marks: Vec<(Tick, String, String)>,
}

/// Works out a chapter laid at `at` seconds on the active (the run's) sequence. A picture and its
/// own sound with the same file, times and source in go down linked; a file with no sound gets no
/// sound clip; a clip shorter than a frame is left out.
fn plan_lay(s: &Session, l: &Land, at: f64) -> Result<LayPlan> {
    let by_id: BTreeMap<&str, usize> = l.clips.iter().enumerate().map(|(n, c)| (c.id.as_str(), n)).collect();
    let mut done = vec![false; l.clips.len()];
    let mut wants = Vec::new();
    let bin = bin_index(s);
    for (n, c) in l.clips.iter().enumerate() {
        if done[n] {
            continue;
        }
        done[n] = true;
        let item = bin.get(c.file.as_str()).copied().ok_or_else(|| bad(FEED, format!("{} is not in the bin", c.file)))?;
        let partner = c.link.as_deref().and_then(|id| by_id.get(id).copied()).filter(|&m| {
            let o = &l.clips[m];
            !done[m] && o.video != c.video && o.file == c.file && (o.tin - c.tin).abs() < 1e-6 && (o.tout - c.tout).abs() < 1e-6 && (o.src - c.src).abs() < 1e-6
        });
        let (tin, tout) = (grid(s, at + c.tin), grid(s, at + c.tout));
        if tout <= tin {
            continue;
        }
        let (mut video, mut audio) = if c.video { (Some(c.track), None) } else { (None, Some(c.track)) };
        if let Some(m) = partner {
            done[m] = true;
            if c.video {
                audio = Some(l.clips[m].track);
            } else {
                video = Some(l.clips[m].track);
            }
        }
        let (has_v, has_a) = s.project.source_streams(item);
        let (video, audio) = (video.filter(|_| has_v), audio.filter(|_| has_a));
        if video.is_none() && audio.is_none() {
            continue;
        }
        let name = c.label.clone().or_else(|| partner.and_then(|m| l.clips[m].label.clone()));
        wants.push(Want { item, name, video, audio, start: tin, range: filmcraft_time::TimeRange::new(ticks(c.src), Tick(tout.0 - tin.0)) });
    }
    let items = wants
        .iter()
        .map(|w| w.item)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|i| {
            (
                i,
                (
                    crate::media_duration(&s.project, &s.media, i),
                    crate::media_start(&s.project, i),
                    s.project.source_size(i).unwrap_or((1920, 1080)),
                    s.project.source_par(i),
                ),
            )
        })
        .collect();
    let mut marks: Vec<(Tick, String, String)> = l.gaps.iter().map(|g| (grid(s, at + g.tin), g.text.clone(), "left for the card".to_string())).collect();
    marks.extend(l.marks.iter().map(|m| (grid(s, at + m.at), m.name.clone(), m.comment.clone())));
    Ok(LayPlan { wants, items, scaling: s.prefs.media.default_media_scaling.clone(), marks })
}

/// Every media file in the bin by its path, for the clips' lookups (one pass, not one per clip).
fn bin_index(s: &Session) -> BTreeMap<&str, ItemId> {
    let mut m = BTreeMap::new();
    for (id, it) in s.project.items.iter() {
        if let ItemKind::Media(md) = &it.kind
            && let MediaRef::File { path } = &md.media
        {
            m.entry(path.as_str()).or_insert(*id);
        }
    }
    m
}

/// A landing, in the one edit it is (a command per step copied the whole film each time, and a
/// command per clip held the window 4 s on a 1 h film in the lab): take off what this chapter
/// put there before, shift the chapters after it by `delta` ticks, lay the chapter, add its
/// markers. Returns what the chapter now has on the sequence.
fn apply_landing(p: &mut filmcraft_project::Project, seq: ItemId, old: &Placed, later: &[Placed], delta: i64, plan: &LayPlan, need_a: usize) -> Result<Placed> {
    let have_a = p.sequence(seq).map_or(0, |q| q.audio_tracks.len());
    if need_a > have_a {
        crate::commands::ensure_audio_tracks(p, seq, 0, need_a, FEED)?;
    }
    let shifted: std::collections::BTreeSet<ClipId> = later.iter().flat_map(|c| c.clips.iter().copied()).collect();
    let shifted_marks: std::collections::BTreeSet<u64> = later.iter().flat_map(|c| c.markers.iter().copied()).collect();
    {
        let q = p.sequence_mut(seq).ok_or(EngineError::NoSequence)?;
        for t in q.video_tracks.iter_mut().chain(q.audio_tracks.iter_mut()) {
            t.items.retain(|i| !old.clips.contains(&i.id));
            if delta != 0 {
                for it in t.items.iter_mut().filter(|i| shifted.contains(&i.id)) {
                    it.start = Tick(it.start.0.saturating_add(delta).max(0));
                }
                t.items.sort_by_key(|i| i.start);
            }
        }
        q.markers.retain(|m| !old.markers.contains(&m.id.0));
        if delta != 0 {
            for m in q.markers.iter_mut().filter(|m| shifted_marks.contains(&m.id.0)) {
                m.start = Tick(m.start.0.saturating_add(delta).max(0));
            }
        }
    }
    let q = p.sequence(seq).ok_or(EngineError::NoSequence)?;
    let rate = q.settings.frame_rate;
    let frame = (q.settings.width, q.settings.height);
    let seq_par = q.settings.par;
    let vt: Vec<_> = q.video_tracks.iter().map(|t| t.id).collect();
    let at: Vec<_> = q.audio_tracks.iter().map(|t| t.id).collect();
    let mut placements = Vec::new();
    for w in &plan.wants {
        let (_, _, src_size, src_par) = plan.items[&w.item];
        let link = (w.video.is_some() && w.audio.is_some()).then(|| p.alloc_id());
        if let Some(t) = w.video {
            let dest = *vt.get(t - 1).ok_or_else(|| bad(FEED, format!("the run's sequence has no V{t}")))?;
            let mut v = p.make_track_item(w.item, filmcraft_project::TrackKind::Video, w.start, w.range, rate).ok_or_else(|| bad(FEED, "bad item"))?;
            v.link = link;
            for e in &mut v.effects {
                filmcraft_project::resolve_auto_points(e, frame, src_size);
            }
            let shown = filmcraft_project::conformed_size(src_size, src_par.unwrap_or(seq_par), seq_par);
            if shown != (f64::from(frame.0), f64::from(frame.1)) {
                crate::settings::apply_media_scaling(&mut v, &plan.scaling, frame, shown);
            }
            if let Some(n) = &w.name {
                v.name = n.clone();
            }
            placements.push((dest, v));
        }
        if let Some(t) = w.audio {
            let dest = *at.get(t - 1).ok_or_else(|| bad(FEED, format!("the run's sequence has no A{t}")))?;
            let mut a = p.make_track_item(w.item, filmcraft_project::TrackKind::Audio, w.start, w.range, rate).ok_or_else(|| bad(FEED, "bad item"))?;
            a.link = link;
            if let Some(n) = &w.name {
                a.name = n.clone();
            }
            placements.push((dest, a));
        }
    }
    let durations = |id: ItemId| plan.items.get(&id).and_then(|l| l.0);
    let starts = |id: ItemId| plan.items.get(&id).map_or(Tick::ZERO, |l| l.1);
    let mut next = p.next_id;
    let q = p.sequence_mut(seq).ok_or(EngineError::NoSequence)?;
    let mut ctx = filmcraft_edit::EditCtx { next_id: &mut next, media_duration: &durations, media_start: &starts, min_duration: rate.frame_duration() };
    let clips = if placements.is_empty() { Vec::new() } else { filmcraft_edit::overwrite(q, placements, &mut ctx)? };
    p.next_id = next;
    let mut markers = Vec::new();
    for (start, name, comment) in &plan.marks {
        let id = p.alloc_id();
        markers.push(id);
        let q = p.sequence_mut(seq).ok_or(EngineError::NoSequence)?;
        q.markers.push(filmcraft_project::Marker {
            url: String::new(),
            author: "rough cut".into(),
            custom_color: None,
            id: filmcraft_project::MarkerId(id),
            start: *start,
            duration: Tick::ZERO,
            name: name.clone(),
            comment: comment.clone(),
            kind: filmcraft_project::MarkerKind::Comment,
            color: filmcraft_project::Label::Green,
        });
    }
    if let Some(q) = p.sequence_mut(seq) {
        q.markers.sort_by_key(|m| m.start);
    }
    Ok(Placed { clips, markers })
}

fn get(_: &mut Session, _: &Value) -> Result<Value> {
    let Some((b, unread, watching)) = snapshot() else { return Ok(Value::Null) };
    Ok(json!({
        "title": b.title,
        "line": b.line,
        "watching": watching,
        "chapters": b.chapters.iter().map(|c| json!({
            "key": c.planned.key, "title": c.planned.title, "planned": c.planned.planned,
            "stage": c.stage.as_ref().map(|s| &s.0), "landed": c.landed.map(|l| json!({"duration": l.0, "draft": l.1})),
            "final": c.finished.is_some(), "error": c.error,
        })).collect::<Vec<_>>(),
        "slots": b.slots(),
        "counts": b.counts(),
        "timeLeft": b.time_left(now_unix()),
        "error": b.error.as_ref().map(|e| json!({"message": e.0, "fatal": e.1})),
        "done": b.done.map(|d| json!({"ok": d.1})),
        "unread": unread,
        "sequence": with(|st| st.seq.map(|q| q.0)),
    }))
}

/// Seconds since 1970, from the wall clock (the status lines' `t` are wall times too).
pub fn now_unix() -> f64 {
    chrono::Utc::now().timestamp_millis() as f64 / 1000.0
}

fn window_only(_: &mut Session, _: &Value) -> Result<Value> {
    Err(bad(WATCH, "the watcher belongs to the open window; headless, read the files and call hyprcut.live.feed"))
}

fn spec(id: &'static str, label: &'static str, params: &'static str, journal: bool, run: fn(&mut Session, &Value) -> Result<Value>) -> CommandSpec {
    CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: crate::commands::always, run, journal, named: crate::commands::NamedKeys::NONE }
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        spec(
            FEED,
            "Rough cut live: feed",
            r#"{"lines":[status line object],"lands":{"land/ch3.draft.json":land object},"skipMissing":bool?}  (the land contract, version 1; answers needs:[paths] to import first, or with skipMissing lands the rest)"#,
            // not journaled: every landing would keep its land files (all their clips) in the
            // journal; the run is in its own status.jsonl and land files
            false,
            feed,
        ),
        spec(GET, "Rough cut live: the run", "{}", false, get),
        spec(WATCH, "Rough cut live: watch a film room", r#"{"room":dir?}  (default: the film's roughcut folder; the open window only)"#, false, window_only),
        spec(STOP, "Rough cut live: stop watching", "{}", false, window_only),
        spec(
            VOCUT_WATCH,
            "VO cut: follow a run",
            r#"{"out":dir?}  (vocut's --out folder; default the film's vocut folder; a card shows take N of M)"#,
            false,
            window_only,
        ),
    ]
}

#[cfg(test)]
#[path = "hyprcut_live_tests.rs"]
mod tests;
