// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The export details window (Jesper Makes fork, 16 Dec 2026).
//!
//! Jesper: "can we have a click on the little line in the bottom and have a status window come
//! up, a little bit more info about how it's going". The status line says how far and how long;
//! a click on it opens a small window that also says what is being made (file, folder, format,
//! size, length), which stage it is in, frames done, time spent, speed against real time, and when
//! it ends, how it ended (size on disk, encoder, warnings) with Show in Folder.
//!
//! Hooks: `app/frame.rs` (the click on the status line, the window each frame), `menus.rs`
//! (the command), `filmcraft_engine::hyprcut_export::note_start` (what the export makes).
//! Command `hyprcut.exportDetails` (`{"open": true|false}`, toggles without it) answers the same
//! rows the window shows. Automation ids: `status.job.details`, `exportDetails.row.<key>`,
//! `exportDetails.cancel`, `exportDetails.reveal`, `exportDetails.close`.

use std::cell::Cell;
use std::sync::atomic::Ordering;
use std::time::Duration;

use egui::{RichText, vec2};
use filmcraft_engine::hyprcut_export::Started;
use filmcraft_engine::{Job, JobKind};
use serde_json::{Value, json};

use crate::FilmcraftApp;

/// The command id.
pub const COMMAND: &str = "hyprcut.exportDetails";

thread_local! {
    /// The job the window shows, while it is open.
    static OPEN: Cell<Option<u64>> = const { Cell::new(None) };
    /// The window was opened this frame: its first button takes the keyboard.
    static FOCUS: Cell<bool> = const { Cell::new(false) };
}

/// The worker that reads how big the export's file is so far, once a second, while the window is
/// open and the export runs. The UI thread never asks the drive (HYPRCUT.md rule 7): a slow or
/// sleeping drive holds only this thread.
struct SizeWatch {
    path: String,
    /// Bytes on disk at the last reading; `u64::MAX` until the first one, or while the file is not
    /// there (an image sequence's path is a pattern).
    bytes: std::sync::Arc<std::sync::atomic::AtomicU64>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl SizeWatch {
    fn start(path: &str) -> Self {
        use std::sync::atomic::{AtomicBool, AtomicU64};
        let (bytes, stop) = (std::sync::Arc::new(AtomicU64::new(u64::MAX)), std::sync::Arc::new(AtomicBool::new(false)));
        let (b, st, p) = (bytes.clone(), stop.clone(), path.to_string());
        let spawned = std::thread::Builder::new().name("hyprcut-export-size".into()).spawn(move || {
            while !st.load(Ordering::Relaxed) {
                b.store(std::fs::metadata(&p).map_or(u64::MAX, |m| m.len()), Ordering::Relaxed);
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        if spawned.is_err() {
            stop.store(true, Ordering::Relaxed);
        }
        Self { path: path.to_string(), bytes, stop }
    }

    fn written(&self) -> Option<u64> {
        Some(self.bytes.load(Ordering::Relaxed)).filter(|&b| b != u64::MAX)
    }
}

impl Drop for SizeWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

thread_local! {
    static WATCH: std::cell::RefCell<Option<SizeWatch>> = const { std::cell::RefCell::new(None) };
}

/// Bytes written so far to `path` while `running`; starts or stops the worker to match.
fn watch_size(path: Option<&str>, running: bool) -> Option<u64> {
    WATCH.with(|w| {
        let mut w = w.borrow_mut();
        match path.filter(|_| running) {
            None => {
                *w = None;
                None
            }
            Some(p) => {
                if w.as_ref().is_none_or(|x| x.path != p) {
                    *w = Some(SizeWatch::start(p));
                }
                w.as_ref().and_then(SizeWatch::written)
            }
        }
    })
}

fn open(job: Option<u64>) {
    OPEN.with(|o| o.set(job));
    FOCUS.with(|f| f.set(job.is_some()));
}

fn shown() -> Option<u64> {
    OPEN.with(Cell::get)
}

/// How a job stands, for the window and the command.
#[derive(Clone, Debug, PartialEq)]
enum State {
    Running,
    Done,
    Cancelled,
    Failed(String),
}

/// The window's rows, worked out from the job and what it was asked to make.
#[derive(Clone, Debug)]
struct Details {
    title: String,
    folder: Option<String>,
    path: Option<String>,
    fraction: f32,
    state: State,
    /// (automation key, label, value)
    rows: Vec<(&'static str, String, String)>,
    warnings: Vec<String>,
}

fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{2009}');
        }
        out.push(c);
    }
    out
}

fn clock(d: Duration) -> String {
    filmcraft_export::format_eta(d)
}

/// The rows for `job`, `elapsed` after it started. `eta` is the job's own estimate.
/// `written` is how big the file is so far, while it runs.
fn details(job: &Job, started: Option<&Started>, elapsed: Option<Duration>, eta: Option<Duration>, written: Option<u64>) -> Details {
    let p = &job.progress;
    let (done, total) = (p.done.load(Ordering::Relaxed), p.total.load(Ordering::Relaxed));
    let status = p.status.lock().map(|s| s.clone()).unwrap_or_default();
    let result = job.result.lock().map(|r| r.clone()).unwrap_or(None);
    let error = p.error.lock().map(|e| e.clone()).unwrap_or(None);
    let finished = p.finished.load(Ordering::Relaxed) || result.is_some();
    let cancelled = p.cancel.load(Ordering::Relaxed);
    let failure = match &result {
        Some(Err(e)) => Some(e.clone()),
        Some(Ok(_)) => None,
        None => error,
    };
    let state = match (&result, failure) {
        (Some(Ok(_)), _) => State::Done,
        _ if cancelled && finished => State::Cancelled,
        (_, Some(e)) => State::Failed(e),
        _ if finished => State::Done,
        _ => State::Running,
    };
    let path = result.as_ref().and_then(|r| r.as_ref().ok()).map(|r| r.path.clone()).or_else(|| started.map(|s| s.path.clone()));
    let file = path.as_deref().map(std::path::Path::new);
    let title = file.and_then(|f| f.file_name()).map_or_else(|| crate::i18n::t(&job.label).to_string(), |n| n.to_string_lossy().into_owned());
    let folder = file.and_then(|f| f.parent()).map(|d| d.display().to_string()).filter(|d| !d.is_empty());
    let fraction = if state == State::Done { 1.0 } else { p.fraction().clamp(0.0, 1.0) };
    let mut rows = Vec::new();

    // what is being made
    if let Some(s) = started {
        let mut film = vec![clock(Duration::from_secs_f64(s.seconds.max(0.0)))];
        if let Some((w, h)) = s.size {
            film.push(format!("{w}\u{00D7}{h}"));
            film.push(tlf!("{fps} fps", fps = trim_rate(s.fps)));
        }
        film.push(if s.audio { tl!("with sound").to_string() } else { tl!("no sound").to_string() });
        rows.push(("format", tl!("Format").to_string(), s.format.clone()));
        rows.push(("film", tl!("Film").to_string(), film.join(" \u{00B7} ")));
    }

    // what it is doing
    let frames = started.filter(|s| s.size.is_some()).map(Started::frames).filter(|&f| f > 0);
    // the units are frames when the job counts the film's frames once (or twice, two passes)
    let passes = frames.and_then(|f| [1, 2].into_iter().find(|k| total == f * k));
    match &state {
        State::Running => {
            let stage = if status.starts_with("Measuring") {
                tl!("Measuring loudness").to_string()
            } else if let (Some(f), Some(2)) = (frames, passes) {
                if done < f { tl!("Pass 1 of 2: reading the film").to_string() } else { tl!("Pass 2 of 2: writing the file").to_string() }
            } else if done == 0 {
                tl!("Starting").to_string()
            } else {
                tl!("Rendering and writing").to_string()
            };
            rows.push(("stage", tl!("Now").to_string(), stage));
            if let (Some(f), Some(k)) = (frames, passes) {
                let at = if k == 2 && done >= f { done - f } else { done.min(f) };
                rows.push(("frames", tl!("Frames").to_string(), tlf!("{done} of {all}", done = grouped(at), all = grouped(f))));
            }
            if let Some(e) = elapsed {
                rows.push(("spent", tl!("Time spent").to_string(), clock(e)));
            }
            let left = eta.map_or_else(|| tl!("working it out\u{2026}").to_string(), clock);
            rows.push(("left", tl!("Time left").to_string(), left));
            if let Some((at, days)) = eta.and_then(filmcraft_engine::hyprcut_export::done_at) {
                let at = match days {
                    0 => at,
                    1 => tlf!("tomorrow {time}", time = at),
                    n => tlf!("in {n} days, {time}", n = n, time = at),
                };
                rows.push(("doneAt", tl!("Done at").to_string(), at));
            }
            if let Some(v) = written.map(|b| size_so_far(b, done, total, frames, passes)) {
                rows.push(("written", tl!("Size so far").to_string(), v));
            }
            if let (Some(e), Some(s), Some(_)) = (elapsed, started, passes)
                && e.as_secs_f64() >= 1.0
                && done > 0
            {
                let per_second = done as f64 / e.as_secs_f64();
                let speed = tlf!("{n} frames a second", n = format!("{per_second:.0}"));
                let real = if s.fps > 0.0 {
                    tlf!("{x}\u{00D7} real time", x = format!("{:.1}", per_second / s.fps / passes.unwrap_or(1) as f64))
                } else {
                    String::new()
                };
                rows.push(("speed", tl!("Speed").to_string(), [speed, real].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" \u{00B7} ")));
            }
        }
        State::Done => {
            if let Some(Ok(r)) = &result {
                rows.push(("took", tl!("Took").to_string(), clock(Duration::from_secs_f64(r.seconds.max(0.0)))));
                rows.push(("size", tl!("Size").to_string(), filmcraft_export::format_bytes(r.bytes)));
                if r.render_fps > 0.0 {
                    let mut v = tlf!("{n} frames a second", n = format!("{:.0}", r.render_fps));
                    if let Some(s) = started.filter(|s| s.fps > 0.0) {
                        v = format!("{v} \u{00B7} {}", tlf!("{x}\u{00D7} real time", x = format!("{:.1}", r.render_fps / s.fps)));
                    }
                    rows.push(("speed", tl!("Speed").to_string(), v));
                }
                if let Some(e) = &r.encoder {
                    let e = if e == "software" { tl!("software (no graphics card)").to_string() } else { e.clone() };
                    rows.push(("encoder", tl!("Encoder").to_string(), e));
                }
            }
        }
        State::Cancelled | State::Failed(_) => {
            if let Some(e) = elapsed {
                rows.push(("spent", tl!("Time spent").to_string(), clock(e)));
            }
        }
    }
    let warnings = match &result {
        Some(Ok(r)) => r.warnings.clone(),
        _ => Vec::new(),
    };
    Details { title, folder, path, fraction, state, rows, warnings }
}

/// `43 MB · about 160 MB at the end`: `b` bytes written with `done` of `total` units done.
fn size_so_far(b: u64, done: u64, total: u64, frames: Option<u64>, passes: Option<u64>) -> String {
    // the part of the file's own run that is done: two passes write only in the second
    let part = match (frames, passes) {
        (Some(f), Some(2)) => done.saturating_sub(f) as f64 / f as f64,
        _ => done as f64 / total.max(1) as f64,
    };
    let mut v = filmcraft_export::format_bytes(b);
    if part >= 0.05 && b > 0 {
        v = tlf!("{now} \u{00B7} about {end} at the end", now = v, end = filmcraft_export::format_bytes((b as f64 / part) as u64));
    }
    v
}

/// `25`, `29.97`, `23.976`.
fn trim_rate(fps: f64) -> String {
    let s = format!("{fps:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn job(app: &FilmcraftApp, id: u64) -> Option<Job> {
    app.session.jobs.iter().find(|j| j.id == id).cloned()
}

fn details_of(job: &Job, written: Option<u64>) -> Details {
    let started = filmcraft_engine::hyprcut_export::started(&job.progress);
    let elapsed = started.as_ref().map(|s| s.at.elapsed());
    details(job, started.as_ref(), elapsed, job.progress.eta(), written)
}

fn to_json(id: u64, d: &Details) -> Value {
    let state = match &d.state {
        State::Running => json!("running"),
        State::Done => json!("done"),
        State::Cancelled => json!("cancelled"),
        State::Failed(_) => json!("failed"),
    };
    let rows: serde_json::Map<String, Value> = d.rows.iter().map(|(k, _, v)| ((*k).to_string(), json!(v))).collect();
    json!({
        "job": id, "file": d.title, "folder": d.folder, "path": d.path, "progress": d.fraction, "state": state,
        "error": match &d.state { State::Failed(e) => json!(e), _ => Value::Null },
        "rows": rows, "warnings": d.warnings,
    })
}

/// An export, a quick export or a render-queue item: what the details window is about.
fn is_export(kind: &JobKind) -> bool {
    matches!(kind, JobKind::Export | JobKind::QuickExport | JobKind::Queue)
}

/// Hook, `app/frame.rs` `job_status`: the status line's word for `job`. Upstream calls any job it
/// has no word for "Exporting" (scene detection read "Exporting… 16%"); here only an export does.
/// A job the corner card follows gets the card's own title, any other its own label.
pub fn verb(job: &Job, upstream: String) -> String {
    if !crate::hyprcut::enabled() {
        return upstream;
    }
    own_verb(job, upstream)
}

fn own_verb(job: &Job, upstream: String) -> String {
    if is_export(&job.kind) || upstream != tl!("Exporting") {
        return upstream;
    }
    crate::hyprcut_work::job_title(&job.label).unwrap_or_else(|| crate::i18n::t(&job.label).to_string())
}

/// Hook, `app/frame.rs` `job_status`: the status line's text and bar, `rect`, open the window
/// for `job` on a click.
pub fn status_click(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: egui::Rect, job: u64) {
    // the details window is about an export: another job's line opens nothing
    if !crate::hyprcut::enabled() || !app.session.jobs.iter().any(|j| j.id == job && is_export(&j.kind)) {
        return;
    }
    let resp = ui.interact(rect, egui::Id::unique(("hyprcut-export-details-line", job)), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tl!("Show how the export is going"));
    app.auto.add("status.job.details", rect, tl!("Export details"));
    if resp.clicked() {
        open(if shown() == Some(job) { None } else { Some(job) });
    }
}

/// Hook, `menus::invoke_command`: `hyprcut.exportDetails` opens, closes or toggles the window and
/// answers its rows. Other ids are not ours.
pub fn command(app: &mut FilmcraftApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if id != COMMAND || !crate::hyprcut::enabled() {
        return None;
    }
    let target = params
        .get("job")
        .and_then(Value::as_u64)
        .or(shown())
        .or_else(|| app.session.jobs.iter().rev().find(|j| is_export(&j.kind) && !j.progress.finished.load(Ordering::Relaxed)).map(|j| j.id));
    let Some(target) = target else {
        return Some(Err(tl!("No export is running.").to_string()));
    };
    let Some(j) = job(app, target) else {
        return Some(Err(tlf!("There is no job {id}.", id = target)));
    };
    let want = params.get("open").and_then(Value::as_bool).unwrap_or(shown() != Some(target));
    open(want.then_some(target));
    let written = WATCH.with(|w| w.borrow().as_ref().and_then(SizeWatch::written));
    let mut out = to_json(target, &details_of(&j, written));
    out["open"] = json!(want);
    Some(Ok(out))
}

/// Hook, `app/frame.rs`: the window, while it is open.
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let Some(id) = shown() else { return };
    let Some(j) = job(app, id).filter(|_| crate::hyprcut::enabled()) else {
        open(None);
        watch_size(None, false);
        return;
    };
    let running = !j.progress.finished.load(Ordering::Relaxed);
    let path = filmcraft_engine::hyprcut_export::started(&j.progress).map(|s| s.path);
    let written = watch_size(path.as_deref(), running);
    let d = details_of(&j, written);
    let t = crate::hyprcut::tokens();
    let mut close = crate::hyprcut_widgets::escape_closes(ctx);
    let focus = FOCUS.with(|f| f.replace(false));
    let screen = ctx.content_rect();
    let mut reveal = None;
    egui::Window::new(tl!("Export"))
        .id(egui::Id::unique("hyprcut-export-details"))
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::RIGHT_BOTTOM)
        .default_pos(screen.right_bottom() - vec2(16.0, 40.0))
        .show(ctx, |ui| {
            ui.set_width(380.0);
            let name = ui.label(RichText::new(&d.title).font(crate::hyprcut::Tokens::semibold(15.0)).color(t.text));
            app.auto.add_response("exportDetails.row.file", &name, &d.title);
            if let Some(f) = &d.folder {
                let r = ui.label(RichText::new(f).size(11.5).color(t.text_dim));
                app.auto.add_response("exportDetails.row.folder", &r, f);
            }
            ui.add_space(8.0);
            let (state_text, state_color) = match &d.state {
                State::Running => (format!("{:.0}%", d.fraction * 100.0), t.text),
                State::Done => (tl!("Done").to_string(), t.text),
                State::Cancelled => (tl!("Cancelled").to_string(), t.text_dim),
                State::Failed(_) => (tl!("Failed").to_string(), t.danger),
            };
            ui.horizontal(|ui| {
                let (bar, _) = ui.allocate_exact_size(vec2(300.0, 8.0), egui::Sense::hover());
                let p = ui.painter();
                // the whole track shows, so a small fill still reads as part of a bar (the separator colour vanishes on some themes)
                p.rect_filled(bar, 4.0, t.text_dim.gamma_multiply(0.35));
                let fill = if matches!(d.state, State::Failed(_)) { t.danger } else { t.accent };
                p.rect_filled(egui::Rect::from_min_size(bar.min, vec2(bar.width() * d.fraction, bar.height())), 4.0, fill);
                let s = ui.label(RichText::new(&state_text).strong().color(state_color));
                app.auto.add_response("exportDetails.row.state", &s, &state_text);
            });
            if let State::Failed(e) = &d.state {
                ui.add_space(4.0);
                let r = ui.label(RichText::new(e).color(t.danger));
                app.auto.add_response("exportDetails.row.error", &r, e);
            }
            ui.add_space(8.0);
            egui::Grid::new("hyprcut-export-details-rows").num_columns(2).spacing(vec2(14.0, 5.0)).show(ui, |ui| {
                for (key, label, value) in &d.rows {
                    ui.label(RichText::new(label).color(t.text_dim));
                    let r = ui.label(RichText::new(value).color(t.text));
                    app.auto.add_response(&format!("exportDetails.row.{key}"), &r, &format!("{label}: {value}"));
                    ui.end_row();
                }
            });
            for w in &d.warnings {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("\u{26A0}  {w}")).size(12.0).color(t.text));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if d.state == State::Running {
                    let c = ui.button(tl!("Cancel Export"));
                    app.auto.add_response("exportDetails.cancel", &c, tl!("Cancel Export"));
                    if c.clicked() {
                        j.progress.cancel.store(true, Ordering::Relaxed);
                    }
                } else {
                    let r = ui.add_enabled(d.state == State::Done && d.path.is_some(), egui::Button::new(tl!("Show in Folder")));
                    app.auto.add_response("exportDetails.reveal", &r, tl!("Show in Folder"));
                    if r.clicked() {
                        reveal = d.path.clone();
                    }
                }
                let c = ui.button(tl!("Close"));
                app.auto.add_response("exportDetails.close", &c, tl!("Close"));
                close |= c.clicked();
                // Close takes the keyboard, never Cancel Export: a stray Enter must not end his export
                if focus {
                    c.request_focus();
                }
            });
        });
    if let Some(path) = reveal {
        craft::ui::runtime::open::request_open(ctx, craft::ui::runtime::open::OpenRequest::Reveal(path.into()));
    }
    if close {
        open(None);
        watch_size(None, false);
    } else if d.state == State::Running {
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started(seconds: f64, fps: f64) -> Started {
        Started::for_test("/mnt/a/door.mp4", seconds, fps)
    }

    fn running(done: u64, total: u64) -> Job {
        let j = Job::new(3, "Exporting".into(), filmcraft_engine::JobKind::Export);
        j.progress.total.store(total, Ordering::Relaxed);
        j.progress.done.store(done, Ordering::Relaxed);
        j
    }

    /// Only an export says "Exporting": scene detection and proxies say what they do, a job with
    /// its own word keeps it.
    #[test]
    fn only_an_export_says_exporting() {
        let exporting = || tl!("Exporting").to_string();
        let export = Job::new(1, "Export door.mp4".into(), JobKind::Export);
        assert_eq!(own_verb(&export, exporting()), exporting());
        for label in ["Scene Edit Detection (3 clips)", "Create Proxies", "Clean up bin backups"] {
            let other = Job::new(2, label.into(), JobKind::Other);
            assert_ne!(own_verb(&other, exporting()), exporting(), "{label}");
        }
        let download = Job::new(3, "Downloading a model".into(), JobKind::Other);
        assert_eq!(own_verb(&download, "Downloading".into()), "Downloading");
    }

    fn row<'a>(d: &'a Details, key: &str) -> Option<&'a str> {
        d.rows.iter().find(|r| r.0 == key).map(|r| r.2.as_str())
    }

    /// Two passes count every frame twice: the window says which pass and the frame within it,
    /// never "15 000 of 10 000".
    #[test]
    fn a_two_pass_export_shows_the_pass_and_the_frame_within_it() {
        let s = started(400.0, 25.0); // 10 000 frames
        let d = details(&running(15_000, 20_000), Some(&s), Some(Duration::from_secs(60)), None, None);
        assert!(row(&d, "stage").is_some_and(|v| v.contains('2')), "{:?}", d.rows);
        assert_eq!(row(&d, "frames"), Some("5\u{2009}000 of 10\u{2009}000"));
    }

    /// The speed against real time: faster than the film plays reads above 1×.
    #[test]
    fn the_speed_is_against_real_time() {
        let s = started(400.0, 25.0);
        let fast = details(&running(5_000, 10_000), Some(&s), Some(Duration::from_secs(50)), None, None); // 100 fps
        let slow = details(&running(500, 10_000), Some(&s), Some(Duration::from_secs(50)), None, None); // 10 fps
        let x = |d: &Details| {
            row(d, "speed").and_then(|v| v.split(" \u{00B7} ").nth(1)).and_then(|v| v.split('\u{00D7}').next()).and_then(|v| v.parse::<f64>().ok())
        };
        assert!(x(&fast).is_some_and(|v| v > 1.0), "{:?}", fast.rows);
        assert!(x(&slow).is_some_and(|v| v < 1.0), "{:?}", slow.rows);
    }

    /// Halfway through, the file's size so far points at about twice that at the end; in the
    /// first of two passes nothing is written yet, so there is no guess.
    #[test]
    fn the_size_so_far_points_at_the_size_at_the_end() {
        let s = started(400.0, 25.0);
        let half = details(&running(5_000, 10_000), Some(&s), None, None, Some(50_000_000));
        let end = filmcraft_export::format_bytes(100_000_000);
        assert!(row(&half, "written").is_some_and(|v| v.contains(&end)), "{:?}", half.rows);
        let first_pass = details(&running(5_000, 20_000), Some(&s), None, None, Some(0));
        assert!(row(&first_pass, "written").is_some_and(|v| !v.contains('\u{00B7}')), "{:?}", first_pass.rows);
    }

    /// A job that failed says so and why; one he cancelled is not a failure.
    #[test]
    fn a_failure_says_why_and_a_cancel_is_not_a_failure() {
        let j = running(10, 100);
        *j.progress.error.lock().unwrap() = Some("disk full".into());
        j.progress.finished.store(true, Ordering::Relaxed);
        assert_eq!(details(&j, None, None, None, None).state, State::Failed("disk full".into()));
        j.progress.cancel.store(true, Ordering::Relaxed);
        assert_eq!(details(&j, None, None, None, None).state, State::Cancelled);
    }
}
