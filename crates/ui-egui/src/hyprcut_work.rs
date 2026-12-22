//! The work card (Jesper Makes fork, 16 Dec 2026): when a one-click job runs for longer than a
//! moment (Fix the sound on a 90-minute film), a card in the bottom right corner says so. The seal
//! folds while the engine works; beside it what the job is doing, how far it is, how long it has
//! run and about how long is left, a bar, and Stop. When the job ends the card says what changed
//! for a few seconds and goes. It takes clicks only on itself, so the cutting goes on under it.
//!
//! A job joins with [`begin`] (a title, a function that reads its progress off its worker's
//! atomics, and how to stop it) and leaves with [`end`]. The card reads the progress itself every
//! frame, so the job's own panel need not be on screen. Hook: one line in `app/frame.rs`.

use std::sync::Mutex;

use craft::theme::Variant;
use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _};
use egui::{FontFamily, FontId, Rect, pos2, vec2};

use crate::FilmcraftApp;

/// What a job says about itself right now.
pub struct Reading {
    /// What it is doing and how far, in words: "measuring 23 of 140 clips".
    pub line: String,
    /// Done, 0 to 1; None while it has not counted its work yet.
    pub fraction: Option<f32>,
}

type Read = Box<dyn Fn() -> Reading + Send>;
type Stop = Box<dyn Fn() + Send>;

struct Work {
    key: &'static str,
    title: String,
    started: f64,
    read: Read,
    stop: Option<Stop>,
    stopping: bool,
    /// When it ended and what it says then.
    ended: Option<(f64, String)>,
    /// The bar where it ended: full when done, where it was when stopped.
    ended_at: f32,
}

static WORK: Mutex<Vec<Work>> = Mutex::new(Vec::new());

/// How long the card stays after a job ends.
const AFTER: f64 = 8.0;
const WIDTH: f32 = 420.0;
const HEIGHT: f32 = 118.0;
const SEAL: f32 = 46.0;

/// A job starts: the card shows `title` and what `read` says until [`end`]. `stop`, when given,
/// puts a Stop button on the card. A job with the same `key` replaces the old card.
pub fn begin(ctx: &egui::Context, key: &'static str, title: &str, read: Read, stop: Option<Stop>) {
    let started = ctx.input(|i| i.time);
    if let Ok(mut w) = WORK.lock() {
        w.retain(|j| j.key != key);
        w.push(Work { key, title: title.to_string(), started, read, stop, stopping: false, ended: None, ended_at: 1.0 });
    }
    ctx.request_repaint();
}

/// The job is done: the card says `summary` for a few seconds, then goes.
pub fn end(ctx: &egui::Context, key: &'static str, title: &str, summary: &str) {
    let now = ctx.input(|i| i.time);
    if let Ok(mut w) = WORK.lock()
        && let Some(j) = w.iter_mut().find(|j| j.key == key)
    {
        j.title = title.to_string();
        j.ended = Some((now, summary.to_string()));
        j.stop = None;
        if j.stopping {
            j.ended_at = (j.read)().fraction.unwrap_or(0.0);
        }
    }
    ctx.request_repaint();
}

/// A job that ran on its own card (the fix card) and is done: the corner card says `summary` for a
/// few seconds, with how long it `took`, and goes.
pub fn note(ctx: &egui::Context, key: &'static str, title: &str, summary: &str, took: f64) {
    let now = ctx.input(|i| i.time);
    if let Ok(mut w) = WORK.lock() {
        w.retain(|j| j.key != key);
        let read: Read = Box::new(|| Reading { line: String::new(), fraction: Some(1.0) });
        w.push(Work {
            key,
            title: title.to_string(),
            started: now - took.max(0.0),
            read,
            stop: None,
            stopping: false,
            ended: Some((now, summary.to_string())),
            ended_at: 1.0,
        });
    }
    ctx.request_repaint();
}

/// True while a job on the card still runs (the busy mark, `hyprcut_busy`).
pub fn running() -> bool {
    WORK.lock().is_ok_and(|w| w.iter().any(|j| j.ended.is_none()))
}

/// "1:05" for 65 seconds, "1:02:05" past the hour.
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// About how long is left after `elapsed` seconds at `fraction` done, in words; None while it is
/// too early to tell (the first seconds and the first few percent say nothing about the rest).
pub fn time_left(elapsed: f64, fraction: f32) -> Option<String> {
    let f = f64::from(fraction);
    if !(0.03..1.0).contains(&f) || elapsed < 3.0 {
        return None;
    }
    let left = elapsed * (1.0 - f) / f;
    Some(if left < 10.0 {
        tl!("a few seconds left").to_string()
    } else if left < 60.0 {
        tlf!("about {n} s left", n = ((left / 5.0).ceil() * 5.0) as u64)
    } else if left < 3600.0 {
        tlf!("about {n} min left", n = (left / 60.0).round().max(1.0) as u64)
    } else {
        tlf!("about {h} h {m} min left", h = (left / 3600.0) as u64, m = (left / 60.0) as u64 % 60)
    })
}

/// The long engine jobs the corner card shows (18 Dec 2026, item 10 of
/// `communication-2026-12-17.md`): the label each starts with, the card's key and title, and what
/// it says when done. Exports have their own card (`hyprcut_export_status`), previews are too
/// short to tell about.
const JOBS: [(&str, &str, &str, &str); 4] = [
    ("Create Proxies", "proxies", "Making proxies", "The proxies are made."),
    ("Ingest: transcode", "ingest", "Copying in the clips", "The clips are in."),
    ("Scene Edit Detection", "scenes", "Finding the cuts in the clips", "Scene detection is done."),
    ("Transcribe", "transcribe", "Transcribing", "The transcript is ready in the Text panel."),
];
/// Seconds a job runs before it gets a card: a quick one does not flash past.
const SHOW_AFTER: f64 = 0.7;

/// Which kind of job a label is, from [`JOBS`].
fn job_kind(label: &str) -> Option<usize> {
    JOBS.iter().position(|(start, ..)| label.starts_with(start))
}

/// The corner card's title for a long engine job, translated: "Finding the cuts in the clips" for
/// scene detection. None for a job the card does not follow.
pub fn job_title(label: &str) -> Option<String> {
    job_kind(label).map(|k| crate::i18n::t(JOBS[k].2).to_string())
}

/// The jobs the card follows: (job id, its [`JOBS`] row, first seen).
static FOLLOWED: Mutex<Vec<(u64, usize, f64)>> = Mutex::new(Vec::new());

/// Each frame, from [`show`]: the long engine jobs (`session.jobs`) mirrored onto the card. A job
/// gets a card once it has run for a moment, its own progress and Stop (its cancel flag) on it,
/// and a done line when it ends, whether its own panel is open or not.
pub fn sync_jobs(app: &mut FilmcraftApp, ctx: &egui::Context) {
    sync_at(app, ctx, ctx.input(|i| i.time));
}

fn sync_at(app: &mut FilmcraftApp, ctx: &egui::Context, now: f64) {
    use std::sync::atomic::Ordering::Relaxed;
    let Ok(mut followed) = FOLLOWED.lock() else { return };
    for job in &app.session.jobs {
        let Some(row) = job_kind(&job.label) else { continue };
        let (_, key, title, said) = JOBS[row];
        let result = job.result.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let at = followed.iter().position(|f| f.0 == job.id);
        match (at, &result) {
            (None, None) => followed.push((job.id, usize::MAX, now)),
            (Some(i), None) if followed[i].1 == usize::MAX && now - followed[i].2 >= SHOW_AFTER => {
                followed[i].1 = row;
                let (progress, stop) = (job.progress.clone(), job.progress.clone());
                let read: Read = Box::new(move || {
                    let (done, total) = (progress.done.load(Relaxed), progress.total.load(Relaxed));
                    let status = progress.status.lock().map(|s| s.clone()).unwrap_or_default();
                    let fraction = (total > 0).then(|| (done as f64 / total as f64).clamp(0.0, 1.0) as f32);
                    let line = if status.trim().is_empty() { fraction.map(|f| format!("{:.0} %", f * 100.0)).unwrap_or_default() } else { status };
                    Reading { line, fraction }
                });
                let stop: Stop = Box::new(move || stop.cancel.store(true, Relaxed));
                begin(ctx, key, crate::i18n::t(title), read, Some(stop));
            }
            (Some(i), Some(r)) => {
                let shown = followed[i].1 != usize::MAX;
                followed.remove(i);
                if shown {
                    match r {
                        Ok(_) => end(ctx, key, crate::i18n::t(title), crate::i18n::t(said)),
                        Err(_) if job.progress.cancel.load(Relaxed) => end(ctx, key, crate::i18n::t(title), tl!("Stopped.")),
                        Err(e) => end(ctx, key, crate::i18n::t(title), &tlf!("It stopped: {e}", e = e)),
                    }
                }
            }
            _ => {}
        }
    }
    // a job that left the list without a result (the film closed): its card goes
    let live: Vec<u64> = app.session.jobs.iter().map(|j| j.id).collect();
    followed.retain(|f| {
        let keep = live.contains(&f.0);
        if !keep && f.1 != usize::MAX {
            end(ctx, JOBS[f.1].1, crate::i18n::t(JOBS[f.1].2), tl!("Stopped."));
        }
        keep
    });
}

/// The cards, bottom right, newest at the bottom (`app/frame.rs`, after the panels).
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if !crate::hyprcut::enabled() {
        return;
    }
    sync_jobs(app, ctx);
    let now = ctx.input(|i| i.time);
    let Ok(mut all) = WORK.lock() else { return };
    all.retain(|j| j.ended.as_ref().is_none_or(|(at, _)| now - at < AFTER));
    if all.is_empty() {
        return;
    }
    let t = crate::hyprcut::tokens();
    let screen = ctx.content_rect();
    let mut bottom = screen.max.y - 40.0;
    let mut running = false;
    for (n, j) in all.iter_mut().rev().enumerate() {
        let card = Rect::from_min_max(pos2(screen.max.x - 16.0 - WIDTH.min(screen.width() - 32.0), bottom - HEIGHT), pos2(screen.max.x - 16.0, bottom));
        bottom = card.min.y - 10.0;
        let reading = match &j.ended {
            Some((_, summary)) => Reading { line: summary.clone(), fraction: Some(j.ended_at) },
            None => (j.read)(),
        };
        let elapsed = now - j.started;
        let live = j.ended.is_none();
        running |= live;
        let mut second = match (&j.ended, reading.fraction) {
            (Some((at, _)), _) if at - j.started < 1.0 => tl!("took under a second").to_string(),
            (Some((at, _)), _) => tlf!("took {t}", t = clock(at - j.started)),
            (None, Some(f)) => match time_left(elapsed, f) {
                Some(left) => format!("{left} · {}", tlf!("running {t}", t = clock(elapsed))),
                None => tlf!("running {t} · working out how long", t = clock(elapsed)),
            },
            (None, None) => tlf!("running {t} · counting the work", t = clock(elapsed)),
        };
        if j.stopping && live {
            second = tl!("stopping, nothing will change").to_string();
        }
        let id = egui::Id::unique(("hyprcut-work", n));
        let mut stop_clicked = false;
        egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(card.min).show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(card.size(), egui::Sense::hover());
            let p = ui.painter();
            p.rect_filled(rect, 0.0, t.panel_bg);
            p.rect_stroke(rect, 0.0, egui::Stroke::new(2.0, if live { t.accent } else { t.text_dim }), egui::StrokeKind::Inside);
            let seal_min = pos2(rect.min.x + 16.0, rect.min.y + 16.0);
            if live {
                crate::hyprcut_busy::paint_mark(p, seal_min, SEAL);
            } else {
                crate::hyprcut_brand::paint_mark(p, seal_min, SEAL);
            }
            let x = seal_min.x + SEAL + 16.0;
            let text = p.with_clip_rect(Rect::from_min_max(pos2(x, rect.min.y), pos2(rect.max.x - if live { 76.0 } else { 12.0 }, rect.max.y)));
            text.text(pos2(x, rect.min.y + 22.0), egui::Align2::LEFT_CENTER, &j.title, FontId::new(14.0, FontFamily::Name("semibold".into())), t.text);
            let small = FontId::new(12.0, FontFamily::Proportional);
            let line_clip = p.with_clip_rect(Rect::from_min_max(pos2(x, rect.min.y), pos2(rect.max.x - 12.0, rect.max.y)));
            // the line wraps to two rows at most (a summary says a lot); the time goes under it
            let mut wrap = egui::text::LayoutJob::simple(reading.line.clone(), small.clone(), t.text, rect.max.x - 12.0 - x);
            wrap.wrap.max_rows = 2;
            let galley = ui.fonts_mut(|f| f.layout_job(wrap));
            let rows = galley.rows.len().max(1) as f32;
            line_clip.galley(pos2(x, rect.min.y + 36.0), galley, t.text);
            line_clip.text(pos2(x, rect.min.y + 36.0 + rows * 17.0 + 10.0), egui::Align2::LEFT_CENTER, &second, small, t.text_dim);
            let bar = Rect::from_min_max(pos2(x, rect.max.y - 22.0), pos2(rect.max.x - 16.0, rect.max.y - 16.0));
            // the whole track shows, so a small fill still reads as a bar on every theme
            p.rect_filled(bar, 0.0, t.text_dim.gamma_multiply(0.35));
            match reading.fraction {
                Some(f) => {
                    p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * f.clamp(0.0, 1.0), bar.height())), 0.0, t.accent);
                }
                None => {
                    // not counted yet: a block that walks, so it is plain the engine is alive
                    let at = ((now * 0.7).fract() as f32) * (bar.width() - 60.0).max(0.0);
                    p.rect_filled(Rect::from_min_size(pos2(bar.min.x + at, bar.min.y), vec2(60.0_f32.min(bar.width()), bar.height())), 0.0, t.accent);
                }
            }
            if live && j.stop.is_some() && !j.stopping {
                let at = Rect::from_min_size(pos2(rect.max.x - 72.0, rect.min.y + 10.0), vec2(60.0, 24.0));
                let r = ui.put(at, |ui: &mut egui::Ui| Button::new(tl!("Stop")).variant(Variant::GHOST).automation_key("hyprcut.work.stop").show(ui).response);
                stop_clicked = r.clicked();
            }
        });
        let label = format!("{}: {} · {second}", j.title, reading.line);
        app.auto.add(if n == 0 { "hyprcut.work" } else { "hyprcut.work.more" }, card, &label);
        if stop_clicked && let Some(stop) = &j.stop {
            stop();
            j.stopping = true;
        }
    }
    // the mark moves while a job runs; a finished card only needs to go away on time
    ctx.request_repaint_after(std::time::Duration::from_millis(if running { 40 } else { 500 }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_left_shrinks_as_the_work_gets_done_and_waits_for_a_fair_guess() {
        assert_eq!(time_left(1.0, 0.5), None, "the first seconds say nothing");
        assert_eq!(time_left(30.0, 0.01), None, "nor the first percent");
        assert_eq!(time_left(30.0, 1.0), None, "nothing is left when it is done");
        // 30 s for a tenth: about 4.5 min to go; 30 s for a half: 30 s to go
        let early = time_left(30.0, 0.1).unwrap_or_default();
        let late = time_left(30.0, 0.5).unwrap_or_default();
        assert!(early.contains("min") && late.contains(" s "), "{early} / {late}");
        assert!(time_left(3600.0, 0.25).unwrap_or_default().contains(" h "));
    }

    #[test]
    fn the_clock_reads_like_a_timecode() {
        assert_eq!(clock(65.4), "1:05");
        assert_eq!(clock(3725.0), "1:02:05");
    }

    /// One pass of the window at `time` seconds, syncing the jobs.
    fn pass(app: &mut FilmcraftApp, ctx: &egui::Context, time: f64) {
        sync_at(app, ctx, time);
    }

    /// What the corner shows for `key`: (still running, the line it says when done).
    fn card(key: &str) -> Option<(bool, Option<String>)> {
        WORK.lock().unwrap().iter().find(|j| j.key == key).map(|j| (j.ended.is_none(), j.ended.as_ref().map(|e| e.1.clone())))
    }

    #[test]
    fn a_long_job_gets_a_card_and_a_done_line_and_a_quick_one_none() {
        use filmcraft_engine::{Job, JobKind};
        let ctx = egui::Context::default();
        let mut app = FilmcraftApp::new(filmcraft_engine::Session::default(), &ctx);
        app.session.jobs.push(Job::new(7001, "Scene Edit Detection (3 clips)".into(), JobKind::Other));
        app.session.jobs.push(Job::new(7002, "Create Proxies (1 clip)".into(), JobKind::Other));
        pass(&mut app, &ctx, 10.0);
        assert!(card("scenes").is_none(), "not in its first moment");
        // the proxies are done at once: no card flashes past
        *app.session.jobs[1].result.lock().unwrap() = Some(Ok(Default::default()));
        pass(&mut app, &ctx, 10.2);
        pass(&mut app, &ctx, 11.0);
        assert!(card("proxies").is_none(), "a quick job gets no card");
        assert_eq!(card("scenes").map(|c| c.0), Some(true), "a job that runs on gets the card");
        *app.session.jobs[0].result.lock().unwrap() = Some(Ok(Default::default()));
        pass(&mut app, &ctx, 12.0);
        let (live, said) = card("scenes").expect("the card stays to say it is done");
        assert!(!live && said.is_some_and(|s| !s.is_empty()), "it ends with a done line");
    }
}
