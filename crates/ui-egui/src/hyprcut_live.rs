//! The rough cut, live in the window (18 Dec 2026; our design notes on the agent working visibly,
//! the land contract (our design notes, 18 Dec 2026)).
//!
//! `hyprcut.live.watch {room?}` starts a worker that follows the film room's `status.jsonl`
//! (default: the film's `roughcut` folder) and reads each land file a line names; the window feeds
//! what it read to `hyprcut.live.feed`, which lands the chapters on the run's own sequence. Footage
//! the film does not hold yet is imported first through the import-ahead worker. The window never
//! reads a drive for any of it (HYPRCUT.md rule 7). A strip, bottom left, shows the run: one box per
//! chapter (final, draft, in a stage, an error), what happened last, and time left as a range once
//! a chapter is final. `hyprcut.live.stop {}` stops the watcher. Hooks: `menus::invoke_command`,
//! one line in `app/frame.rs`.
//!
//! A saved film's own `roughcut` folder is watched from the moment it opens. A status file that
//! already holds a finished run when the watcher starts is left alone: the watcher waits for the
//! next run, so opening a film never lands an old run again.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use egui::{FontFamily, FontId, Rect, pos2, vec2};
use filmcraft_engine::hyprcut_live::{self, FEED, STOP, WATCH};
use filmcraft_engine::hyprcut_live_contract::Board;
use serde_json::{Map, Value, json};

use crate::FilmcraftApp;

/// Files one import of a run's new footage takes. Since the replay takes the sources its worker
/// parsed (RE-01), the import's last step on the UI thread costs about the same per import, not
/// per file: 1.4 to 1.8 ms on the 756-item lamp film for 4 or 64 files. 32 a time took 128 new
/// files in 6 ms of UI work instead of 41 ms, and half the worker time
/// (our design notes on opening speed (SP-02), 19 Dec 2026).
const IMPORT_CHUNK: usize = 32;

const HEIGHT: f32 = 104.0;
const SEAL: f32 = 40.0;
/// Seconds the strip stays once the run has ended well.
const AFTER: f64 = 15.0;
/// How often the worker looks at the status file.
const EVERY: Duration = Duration::from_millis(500);

/// What the worker read: new status lines, and the land files they name.
#[derive(Clone, Debug, Default)]
pub struct Batch {
    pub lines: Vec<Value>,
    pub lands: Map<String, Value>,
}

enum Msg {
    Batch(Batch),
    Word(Option<String>),
}

struct Watcher {
    stop: Arc<AtomicBool>,
    rx: Receiver<Msg>,
}

thread_local! {
    static WATCHER: RefCell<Option<Watcher>> = const { RefCell::new(None) };
    /// Batches waiting to land, oldest first, with whether an import already ran for them.
    /// Batches waiting to be fed, each with the files already asked of the import for it.
    static QUEUE: RefCell<VecDeque<(Batch, Vec<String>)>> = const { RefCell::new(VecDeque::new()) };
    /// True while an import for the head batch runs.
    static IMPORTING: Cell<bool> = const { Cell::new(false) };
    /// When the strip first saw the run end (window time).
    static SEEN_END: Cell<Option<f64>> = const { Cell::new(None) };
    /// The film whose own rough cut folder the watcher was started on by itself.
    static AUTO_FOR: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// A saved film is followed by itself: its `roughcut` folder is watched from the moment it opens
/// (a worker looks every half second; nothing shows until a run starts). Once per film, so
/// `hyprcut.live.stop` holds until another film opens.
fn auto_watch(app: &FilmcraftApp, ctx: &egui::Context) {
    let path = app.session.path.clone();
    if AUTO_FOR.with(|a| *a.borrow() == path) {
        return;
    }
    AUTO_FOR.with(|a| *a.borrow_mut() = path.clone());
    if let Some(room) = path
        .as_deref()
        .and_then(filmcraft_engine::hyprcut_record::film_box)
        .map(|b| filmcraft_engine::hyprcut_box::box_subdir(&b, filmcraft_engine::hyprcut_box::Role::RoughCut))
    {
        let _ = watch(ctx, room);
    }
}

/// Hook, `menus::invoke_command`: `hyprcut.live.watch` and `hyprcut.live.stop`.
pub fn command(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if (id != WATCH && id != STOP) || !crate::hyprcut::enabled() {
        return None;
    }
    if id == STOP {
        stop();
        hyprcut_live::set_watching(None);
        return Some(Ok(json!({"stopped": true})));
    }
    if !hyprcut_live::switched_on() {
        return Some(Err(tl!("The live rough cut is switched off (HYPRCUT_LIVE=off)").to_string()));
    }
    let room = match params.get("room").and_then(Value::as_str) {
        Some(r) => PathBuf::from(r),
        None => match app.session.path.as_deref().and_then(filmcraft_engine::hyprcut_record::film_box) {
            Some(b) => filmcraft_engine::hyprcut_box::box_subdir(&b, filmcraft_engine::hyprcut_box::Role::RoughCut), // film folder
            None => return Some(Err(tl!("Save the film first, or name the rough cut's folder").to_string())),
        },
    };
    Some(watch(ctx, room.clone()).map(|_| json!({"watching": room.display().to_string()})))
}

/// Starts following `room` (and stops following any other).
pub fn watch(ctx: &egui::Context, room: PathBuf) -> Result<(), String> {
    stop();
    let flag = Arc::new(AtomicBool::new(false));
    let (tx, rx) = channel();
    let (stop_flag, wake) = (flag.clone(), ctx.clone());
    std::thread::Builder::new().name("hyprcut-live-watch".into()).spawn(move || follow(&room, &stop_flag, &tx, &wake)).map_err(|e| e.to_string())?;
    WATCHER.with(|w| *w.borrow_mut() = Some(Watcher { stop: flag, rx }));
    Ok(())
}

fn stop() {
    WATCHER.with(|w| {
        if let Some(old) = w.borrow_mut().take() {
            old.stop.store(true, Ordering::Relaxed);
        }
    });
    QUEUE.with(|q| q.borrow_mut().clear());
}

/// The room as the strip names it: its last two folders (the film's box and `roughcut`), which fit.
fn short(room: &Path) -> String {
    let parts: Vec<_> = room.components().rev().take(2).collect();
    parts.iter().rev().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// The worker: follows `room/status.jsonl` until `stop`.
fn follow(room: &Path, stop: &AtomicBool, tx: &Sender<Msg>, wake: &egui::Context) {
    let status = room.join("status.jsonl");
    let mut reader = Follower::default();
    let mut said: Option<String> = None;
    while !stop.load(Ordering::Relaxed) {
        let word = match read_new(&status, &mut reader) {
            Ok(Some(lines)) => {
                let batch = with_lands(room, lines);
                if tx.send(Msg::Batch(batch)).is_err() {
                    return;
                }
                wake.request_repaint();
                tlf!("following {room}", room = short(room))
            }
            Ok(None) if reader.skipped => tlf!("no rough cut running in {room}", room = short(room)),
            Ok(None) => tlf!("following {room}", room = short(room)),
            Err(_) => tlf!("waiting for a rough cut to start in {room}", room = short(room)),
        };
        if said.as_ref() != Some(&word) {
            if tx.send(Msg::Word(Some(word.clone()))).is_err() {
                return;
            }
            wake.request_repaint();
            said = Some(word);
        }
        std::thread::sleep(EVERY);
    }
}

/// Where the worker is in the status file.
#[derive(Default, Debug)]
pub struct Follower {
    offset: u64,
    tail: String,
    started: bool,
    /// The file held a finished run when the watcher came: it waits for the next run.
    pub skipped: bool,
}

fn event_of(v: &Value) -> &str {
    v.get("event").and_then(Value::as_str).unwrap_or("")
}

/// The new complete lines of the status file as JSON (a line that is not JSON comes as a string,
/// so the feed names it). `Ok(None)`: nothing new. A file shorter than what was read is a new run.
fn read_new(status: &Path, f: &mut Follower) -> std::io::Result<Option<Vec<Value>>> {
    let mut file = std::fs::File::open(status)?;
    let len = file.metadata()?.len();
    if len < f.offset {
        *f = Follower { started: true, ..Follower::default() };
    }
    if len == f.offset {
        f.started = true;
        return Ok(None);
    }
    file.seek(SeekFrom::Start(f.offset))?;
    let mut bytes = Vec::new();
    file.take(len - f.offset).read_to_end(&mut bytes)?;
    f.offset = len;
    f.tail.push_str(&String::from_utf8_lossy(&bytes));
    let Some(end) = f.tail.rfind('\n') else { return Ok(None) };
    let complete: String = f.tail.drain(..=end).collect();
    Ok(take_lines(&complete, f))
}

/// Splits complete text into lines and applies the first-read rule (an old finished run is
/// skipped). Pure, for the tests.
pub fn take_lines(complete: &str, f: &mut Follower) -> Option<Vec<Value>> {
    let mut lines: Vec<Value> =
        complete.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).unwrap_or_else(|_| Value::String(l.to_string()))).collect();
    if !f.started {
        f.started = true;
        // from the last run on; a run that already ended is not landed again
        if let Some(last_run) = lines.iter().rposition(|v| event_of(v) == "run") {
            lines.drain(..last_run);
        }
        if lines.iter().any(|v| event_of(v) == "done") {
            f.skipped = true;
            return None;
        }
    } else if f.skipped {
        // waiting for the next run: start at its run line
        let run = lines.iter().position(|v| event_of(v) == "run")?;
        lines.drain(..run);
        f.skipped = false;
    }
    (!lines.is_empty()).then_some(lines)
}

/// Reads the land file each draft and final line names (on the worker).
fn with_lands(room: &Path, lines: Vec<Value>) -> Batch {
    let mut lands = Map::new();
    for v in &lines {
        if matches!(event_of(v), "draft" | "final")
            && let Some(file) = v.get("file").and_then(Value::as_str)
            && let Ok(text) = std::fs::read_to_string(room.join(file))
            && let Ok(json) = serde_json::from_str::<Value>(&text)
        {
            lands.insert(file.to_string(), json);
        }
    }
    Batch { lines, lands }
}

/// Each frame: what the worker read, landed in order; footage first imported on a worker.
fn poll(app: &mut FilmcraftApp) {
    WATCHER.with(|w| {
        if let Some(watcher) = w.borrow().as_ref() {
            while let Ok(msg) = watcher.rx.try_recv() {
                match msg {
                    Msg::Batch(b) => QUEUE.with(|q| q.borrow_mut().push_back((b, Vec::new()))),
                    Msg::Word(word) => hyprcut_live::set_watching(word),
                }
            }
        }
    });
    while !IMPORTING.get() {
        let Some((batch, tried)) = QUEUE.with(|q| q.borrow_mut().pop_front()) else { break };
        let params = json!({"lines": batch.lines, "lands": batch.lands, "skipMissing": false});
        match app.session.execute(FEED, params) {
            Ok(r) if r.get("needs").is_some() => {
                // a chapter's new footage in imports of IMPORT_CHUNK files, frames apart: each
                // import's last step runs on the UI thread
                let needs: Vec<String> = r["needs"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
                let next: Vec<String> = needs.iter().filter(|p| !tried.contains(p)).take(IMPORT_CHUNK).cloned().collect();
                if next.is_empty() {
                    // asked for all of them already: land what can land, say what could not
                    let params = json!({"lines": batch.lines, "lands": batch.lands, "skipMissing": true});
                    if let Err(e) = app.session.execute(FEED, params) {
                        app.ui.status = e.to_string();
                    }
                    continue;
                }
                IMPORTING.set(true);
                let mut tried = tried;
                tried.extend(next.iter().cloned());
                let again = batch.clone();
                crate::hyprcut_import_ahead::execute(app, "file.import", json!({"paths": next}), move |_, _| {
                    QUEUE.with(|q| q.borrow_mut().push_front((again, tried)));
                    IMPORTING.set(false);
                });
            }
            Ok(_) => {}
            Err(e) => app.ui.status = e.to_string(),
        }
    }
}

/// "12 min", "1 h 05 min".
fn minutes(s: f64) -> String {
    let m = (s / 60.0).round().max(1.0) as u64;
    if m >= 60 { tlf!("{h} h {m} min", h = m / 60, m = format!("{:02}", m % 60)) } else { tlf!("{m} min", m = m) }
}

/// The time words: how long the run has gone, how long is left, honestly.
pub fn time_words(b: &Board, now: f64) -> String {
    let ran = crate::hyprcut_work::clock((b.done.map_or(now, |d| d.0) - b.started).max(0.0));
    if let Some((_, ok)) = b.done {
        return if ok { tlf!("done in {t}", t = ran) } else { tlf!("stopped after {t}", t = ran) };
    }
    if b.error.as_ref().is_some_and(|e| e.1) {
        return tlf!("stopped after {t}", t = ran);
    }
    let then = if b.after.is_empty() { String::new() } else { tlf!(", then {what}", what = b.after.join(", ")) };
    match b.time_left(now) {
        None => tlf!("running {t} · time left shows once a chapter is final", t = ran),
        Some((_, hi)) if hi < 60.0 => tlf!("running {t} · under a minute left{then}", t = ran, then = then),
        Some((lo, hi)) if minutes(lo) == minutes(hi) => tlf!("running {t} · about {a} left{then}", t = ran, a = minutes(hi), then = then),
        Some((lo, hi)) => tlf!("running {t} · about {a} to {b} left{then}", t = ran, a = minutes(lo), b = minutes(hi), then = then),
    }
}

/// The title: chapters final of all, drafts on the timeline.
pub fn title_words(b: &Board) -> String {
    let (finals, drafts) = b.counts();
    let of = b.chapters.len();
    // the film's name is on the sequence's tab; the strip keeps to what fits in its width
    match drafts {
        0 => tlf!("Rough cut · {n} of {of} chapters final", n = finals, of = of),
        1 => tlf!("Rough cut · {n} of {of} final · 1 draft", n = finals, of = of),
        _ => tlf!("Rough cut · {n} of {of} final · {d} drafts", n = finals, of = of, d = drafts),
    }
}

/// Each frame (`app/frame.rs`, after the panels).
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if !crate::hyprcut::enabled() || !hyprcut_live::switched_on() {
        return;
    }
    auto_watch(app, ctx);
    poll(app);
    let Some((board, unread, watching)) = hyprcut_live::snapshot() else { return };
    if board.chapters.is_empty() {
        return; // watching, no run yet: nothing to show
    }
    let now_t = ctx.input(|i| i.time);
    let ended = board.ended();
    let fatal = board.error.as_ref().is_some_and(|e| e.1) || board.done.is_some_and(|d| !d.1);
    if ended && !fatal {
        let seen = SEEN_END.get().unwrap_or(now_t);
        SEEN_END.set(Some(seen));
        if now_t - seen > AFTER {
            return;
        }
    } else {
        SEEN_END.set(None);
    }
    let live = !ended;
    let now = hyprcut_live::now_unix();
    let t = crate::hyprcut::tokens();
    let screen = ctx.content_rect();
    let width = 500.0_f32.min(screen.width() - 16.0);
    let strip = Rect::from_min_size(pos2(screen.min.x + 8.0, screen.max.y - 30.0 - HEIGHT), vec2(width, HEIGHT));
    let title = title_words(&board);
    let (line, line_is_error) = match (&board.error, unread.last()) {
        (Some((e, _)), _) => (e.clone(), true),
        (None, Some(u)) => (tlf!("could not read {what}", what = u), true),
        (None, None) => (board.line.clone(), false),
    };
    let time = time_words(&board, now);
    let frame_colour = if fatal {
        t.danger
    } else if live {
        t.accent
    } else {
        t.text_dim
    };
    egui::Area::new(egui::Id::unique("hyprcut-live")).order(egui::Order::Foreground).fixed_pos(strip.min).show(ctx, |ui| {
        let (rect, _) = ui.allocate_exact_size(strip.size(), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 0.0, t.panel_bg);
        p.rect_stroke(rect, 0.0, egui::Stroke::new(2.0, frame_colour), egui::StrokeKind::Inside);
        let seal_min = pos2(rect.min.x + 12.0, rect.min.y + 14.0);
        if live {
            crate::hyprcut_busy::paint_mark(p, seal_min, SEAL);
        } else {
            crate::hyprcut_brand::paint_mark(p, seal_min, SEAL);
        }
        let x = seal_min.x + SEAL + 12.0;
        let text = p.with_clip_rect(Rect::from_min_max(pos2(x, rect.min.y), pos2(rect.max.x - 10.0, rect.max.y)));
        text.text(pos2(x, rect.min.y + 16.0), egui::Align2::LEFT_CENTER, &title, FontId::new(14.0, FontFamily::Name("semibold".into())), t.text);
        let small = FontId::new(12.0, FontFamily::Proportional);
        text.text(pos2(x, rect.min.y + 35.0), egui::Align2::LEFT_CENTER, &line, small.clone(), if line_is_error { t.danger } else { t.text });
        // one box per chapter in film order: final filled, draft half, in a stage breathing, error framed red
        let row = Rect::from_min_max(pos2(x, rect.min.y + 49.0), pos2(rect.max.x - 12.0, rect.min.y + 69.0));
        let of = board.chapters.len().max(1);
        let gap = if of > 40 { 1.0 } else { 3.0 };
        let w = ((row.width() - gap * (of as f32 - 1.0)) / of as f32).max(1.0);
        let breathe = 0.55 + 0.45 * ((now_t * 2.4).sin() as f32 * 0.5 + 0.5);
        for (n, c) in board.chapters.iter().enumerate() {
            let b = Rect::from_min_size(pos2(row.min.x + n as f32 * (w + gap), row.min.y), vec2(w, row.height()));
            let (fill, stroke, ink) = if c.finished.is_some() {
                (t.accent, None, t.panel_bg)
            } else if c.landed.is_some() {
                (t.accent.gamma_multiply(0.45), Some(t.accent), t.text)
            } else if c.stage.is_some() && live {
                (t.accent.gamma_multiply(0.18 * breathe), Some(t.accent.gamma_multiply(breathe)), t.text_dim)
            } else {
                (t.text_dim.gamma_multiply(0.30), None, t.text_dim)
            };
            p.rect_filled(b, 0.0, fill);
            if let Some(s) = stroke {
                p.rect_stroke(b, 0.0, egui::Stroke::new(1.5, s), egui::StrokeKind::Inside);
            }
            if c.error.is_some() {
                p.rect_stroke(b, 0.0, egui::Stroke::new(2.0, t.danger), egui::StrokeKind::Inside);
            }
            if w >= 22.0 {
                // the stage's first letter while in one, else the chapter's number
                let mark = match &c.stage {
                    Some((st, _)) if c.finished.is_none() => st.chars().next().map(|ch| ch.to_uppercase().to_string()).unwrap_or_default(),
                    _ => (n + 1).to_string(),
                };
                p.text(b.center(), egui::Align2::CENTER_CENTER, mark, FontId::new(10.0, FontFamily::Proportional), ink);
            }
        }
        text.text(pos2(x, rect.min.y + 84.0), egui::Align2::LEFT_CENTER, &time, small.clone(), t.text_dim);
        if let Some(word) = &watching {
            let tiny = FontId::new(10.0, FontFamily::Proportional);
            text.text(pos2(x, rect.min.y + 97.0), egui::Align2::LEFT_CENTER, word, tiny, t.text_dim.gamma_multiply(0.8));
        }
    });
    app.auto.add("hyprcut.live", strip, &format!("{title}: {line} · {time}"));
    // 25 a second only while a box breathes (a chapter in a stage): each repaint draws the whole
    // window, and a run lasts hours
    let breathing = live && board.chapters.iter().any(|c| c.stage.is_some() && c.finished.is_none() && c.landed.is_none());
    ctx.request_repaint_after(Duration::from_millis(if breathing {
        40
    } else if live {
        250
    } else {
        500
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use filmcraft_engine::hyprcut_live_contract::{Chapter, Planned};

    fn board(finals: &[(f64, f64)], open: usize) -> Board {
        let mut chapters: Vec<Chapter> = finals
            .iter()
            .enumerate()
            .map(|(n, (s, f))| Chapter {
                planned: Planned { key: format!("c{n}"), title: format!("C{n}"), planned: 10.0 },
                started: Some(*s),
                finished: Some(*f),
                landed: Some((10.0, false, *f)),
                ..Chapter::default()
            })
            .collect();
        for n in 0..open {
            chapters.push(Chapter {
                planned: Planned { key: format!("o{n}"), title: format!("O{n}"), planned: 10.0 },
                started: Some(0.0),
                ..Chapter::default()
            });
        }
        Board { title: "Door".into(), started: 0.0, chapters, ..Board::default() }
    }

    #[test]
    fn the_strip_gives_no_time_left_before_a_final_chapter_then_a_range() {
        assert!(time_words(&board(&[], 3), 90.0).contains("once a chapter is final"));
        let words = time_words(&board(&[(0.0, 600.0), (0.0, 1800.0)], 2), 1800.0);
        assert!(words.contains("about") || words.contains("under"), "{words}");
    }

    #[test]
    fn the_title_counts_finals_and_drafts() {
        let mut b = board(&[(0.0, 10.0)], 2);
        b.chapters[1].landed = Some((5.0, true, 5.0));
        let title = title_words(&b);
        assert!(title.contains("1 of 3") && title.contains("1 draft"), "{title}");
    }

    #[test]
    fn a_watcher_leaves_a_finished_run_alone_and_takes_the_next_one_from_its_start() {
        let old = "{\"v\":1,\"event\":\"run\"}\n{\"v\":1,\"event\":\"done\"}\n";
        let mut f = Follower::default();
        assert!(take_lines(old, &mut f).is_none() && f.skipped, "an old finished run is not landed again");
        assert!(take_lines("{\"v\":1,\"event\":\"stage\"}\n", &mut f).is_none(), "nor its stray lines");
        let next = take_lines("{\"v\":1,\"event\":\"run\"}\n{\"v\":1,\"event\":\"draft\"}\n", &mut f).unwrap();
        assert_eq!(next.len(), 2);
        assert!(!f.skipped);
        let mut g = Follower::default();
        let running = take_lines("{\"v\":1,\"event\":\"run\"}\n{\"v\":1,\"event\":\"draft\"}\n", &mut g).unwrap();
        assert_eq!(running.len(), 2, "a run still going when the watcher comes is landed");
    }
}
