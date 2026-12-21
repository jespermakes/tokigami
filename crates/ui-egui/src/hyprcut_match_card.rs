//! Essential Sound's Auto-Match on the fix card (Jesper Makes fork, 18 Dec 2026; item 2 of
//! our design notes on communication, 17 Dec 2026).
//!
//! Upstream the button measures every clip's loudness on the window's thread: 20 s to a minute and
//! a half frozen on a long film, then not a word. In Tokigami:
//! - the panel's button, a menu or `ui.menu.invoke` open the card, which asks first: how many clips,
//!   to which target (the panel's own, each clip's sound type's, or the `target` given);
//! - an agent in the open window (`engine.execute essentialSound.autoMatch`, `hyprcut.autoMatch.run`,
//!   `hc run`) never waits on a click: the run starts at once and the answer says so
//!   (`{"started": true, "status": "hyprcut.autoMatch.status"}`), the card shows the work;
//! - the loudness is measured on a worker thread (`hyprcut_automatch::measure`, a copy of the clips
//!   and the media provider), clip n of N, time left, Stop; the levels go in as one
//!   `hyprcut.autoMatch.apply`, one undo step; the card closes with one line on what changed.
//!
//! Hooks: the panel's button reaches [`take`] through `hyprcut_duck_card::take`; the window's
//! commands through `hyprcut_fix_card::command`; drawn by `hyprcut_fix_card::show`.

use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};

use filmcraft_engine::hyprcut_automatch::{APPLY, Job, Match, OPEN, Progress, RUN, STATUS, jobs, measure, report};
use serde_json::{Value, json};

use crate::FilmcraftApp;

const KEY: &str = "autoMatch";
/// The upstream command the panel's button runs.
const UPSTREAM: &str = "essentialSound.autoMatch";

type Measured = Option<(Vec<Match>, Vec<Value>)>;

enum Card {
    Asking { jobs: Vec<Job>, skipped: Vec<Value>, sr: u32 },
    Running { progress: Arc<Progress>, rx: Receiver<Measured>, started: f64, stopping: bool, total: usize, sr: u32, skipped: Vec<Value> },
}

static CARD: Mutex<Option<Card>> = Mutex::new(None);
/// The last run's answer, for `hyprcut.autoMatch.status`.
static LAST: Mutex<Option<Value>> = Mutex::new(None);

/// Hook, through `hyprcut_duck_card::take` (the panel's button) and `hyprcut_fix_card::command`
/// (menus, `ui.menu.invoke`, `engine.execute`): Auto-Match and our own commands. Other ids are not
/// ours.
pub fn take(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if !crate::hyprcut::enabled() {
        return None;
    }
    match id {
        STATUS => Some(Ok(status())),
        OPEN => Some(open(app, params, true)),
        RUN => Some(open(app, params, false).and_then(|_| begin(app, ctx))),
        // an agent's call never waits on a click; the panel's button and menus ask first
        UPSTREAM if app.engine_call => Some(open(app, params, false).and_then(|_| begin(app, ctx))),
        UPSTREAM => Some(open(app, params, true)),
        _ => None,
    }
}

fn status() -> Value {
    let last = LAST.lock().ok().and_then(|l| l.clone()).unwrap_or(Value::Null);
    let Ok(guard) = CARD.lock() else { return json!({"running": false, "last": last}) };
    match guard.as_ref() {
        Some(Card::Running { progress, total, stopping, .. }) => json!({
            "running": true,
            "stopping": stopping,
            "clip": (progress.clips_done.load(Ordering::Relaxed) + 1).min(*total),
            "of": total,
            "fraction": progress.fraction(),
            "last": last,
        }),
        Some(Card::Asking { jobs, .. }) => json!({"running": false, "asking": true, "clips": jobs.len(), "last": last}),
        None => json!({"running": false, "last": last}),
    }
}

/// Read what a run would do (no media read) and put the card up asking, or ready to start.
fn open(app: &mut FilmcraftApp, params: &Value, ask: bool) -> Result<Value, String> {
    if CARD.lock().is_ok_and(|c| matches!(c.as_ref(), Some(Card::Running { .. }))) {
        return Err(tl!("Auto-Match is already measuring; ask hyprcut.autoMatch.status").to_string());
    }
    let (list, skipped, sr) = jobs(&app.session, params).map_err(|e| e.to_string())?;
    if list.is_empty() {
        return Err(tl!("Select clips with a sound type: Auto-Match works on those").to_string());
    }
    let n = list.len();
    if let Ok(mut c) = CARD.lock() {
        *c = Some(Card::Asking { jobs: list, skipped, sr });
    }
    Ok(json!({"asking": ask, "clips": n}))
}

/// Start measuring what the card holds, on a worker thread.
fn begin(app: &mut FilmcraftApp, ctx: &egui::Context) -> Result<Value, String> {
    let Ok(mut guard) = CARD.lock() else { return Err("Auto-Match could not start".into()) };
    let Some(Card::Asking { jobs, skipped, sr }) = guard.take() else { return Err("Auto-Match has nothing to measure".into()) };
    let provider = app.session.media.provider(app.session.project.clone(), app.session.services.clone());
    let (tx, rx) = channel();
    let progress = Arc::new(Progress::default());
    progress.clips_total.store(jobs.len(), Ordering::Relaxed);
    let (worker, wake, total) = (progress.clone(), ctx.clone(), jobs.len());
    std::thread::Builder::new()
        .name("hyprcut-auto-match".into())
        .spawn(move || {
            let _ = tx.send(measure(&jobs, sr, &provider, &worker));
            wake.request_repaint();
        })
        .map_err(|e| format!("Auto-Match could not start: {e}"))?;
    *guard = Some(Card::Running { progress, rx, started: ctx.input(|i| i.time), stopping: false, total, sr, skipped });
    crate::hyprcut_fix_card::working(true);
    Ok(json!({
        "started": true,
        "clips": total,
        "status": STATUS,
        "note": "Measuring off the window's thread; the levels land as one undo step when it is done. Ask hyprcut.autoMatch.status for the result.",
    }))
}

/// The targets in words: "-23 LUFS", or "-23 LUFS (12 clips), -25 LUFS (3 clips)".
fn targets_line(jobs: &[Job]) -> String {
    let mut groups: Vec<(f64, usize)> = Vec::new();
    for j in jobs {
        match groups.iter_mut().find(|g| (g.0 - j.target).abs() < 0.05) {
            Some(g) => g.1 += 1,
            None => groups.push((j.target, 1)),
        }
    }
    if let [(t, _)] = groups.as_slice() {
        return format!("{t:.1} LUFS");
    }
    groups
        .iter()
        .map(|(t, n)| {
            crate::hyprcut_fix_card::count(
                *n,
                &tlf!("{t} LUFS for 1 clip", t = format!("{t:.1}")),
                tlf!("{t} LUFS for {n} clips", t = format!("{t:.1}"), n = n),
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The card, each frame (through `hyprcut_fix_card::show`).
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let Ok(mut guard) = CARD.lock() else { return };
    match guard.as_mut() {
        None => {}
        Some(Card::Asking { jobs, .. }) => {
            let secs: f64 = jobs.iter().map(|j| (j.item.end() - j.item.start).0 as f64 / filmcraft_time::TICKS_PER_SECOND as f64).sum::<f64>().max(0.0);
            let lead = crate::hyprcut_fix_card::count(
                jobs.len(),
                &tlf!("Match 1 clip to {targets}?", targets = targets_line(jobs)),
                tlf!("Match {n} clips to {targets}?", n = jobs.len(), targets = targets_line(jobs)),
            );
            let about = tlf!(
                "Each clip's whole sound is read once (about {m} min of sound) and its level set so it reaches its sound type's target, the one the panel shows. The window stays free while it measures.",
                m = format!("{:.0}", (secs / 60.0).ceil())
            );
            let ((go, close), rect) = crate::hyprcut_fix_card::card(ctx, KEY, tl!("Auto-Match the loudness"), &lead, |ui| {
                let pal = crate::hyprcut::palette();
                ui.add(egui::Label::new(egui::RichText::new(&about).size(13.0).color(pal.text)).wrap());
                let main = (tl!("Match the loudness"), "hyprcut.autoMatch.go", true);
                crate::hyprcut_fix_card::buttons(app, ui, Some(main), (tl!("Cancel"), "hyprcut.autoMatch.cancel"))
            });
            crate::hyprcut_fix_card::named(app, KEY, rect, tl!("Auto-Match the loudness"), &lead);
            if close {
                *guard = None;
            } else if go {
                drop(guard);
                if let Err(e) = begin(app, ctx) {
                    app.ui.status = e;
                }
            }
        }
        Some(Card::Running { progress, rx, started, stopping, total, sr, skipped }) => {
            let now = ctx.input(|i| i.time);
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                result => {
                    let took = now - *started;
                    let skipped = std::mem::take(skipped);
                    *guard = None;
                    drop(guard);
                    crate::hyprcut_fix_card::working(false);
                    finish(app, ctx, result.ok().flatten(), skipped, took);
                    return;
                }
            }
            let done = progress.clips_done.load(Ordering::Relaxed);
            let texts = vec![
                crate::hyprcut_fix_card::count(*total, tl!("Measuring the loudness of 1 clip"), tlf!("Measuring the loudness of {n} clips", n = *total)),
                tl!("Setting the levels, one undo step").to_string(),
            ];
            let steps = crate::hyprcut_fix_card::steps_at(texts, 0);
            let line = if *stopping {
                tl!("stopping, nothing will change").to_string()
            } else {
                let min = |v: u64| format!("{:.0}", v as f64 / f64::from((*sr).max(1)) / 60.0);
                tlf!(
                    "clip {n} of {total} · {a} of {b} min of sound",
                    n = (done + 1).min(*total),
                    total = *total,
                    a = min(progress.samples_done.load(Ordering::Relaxed)),
                    b = min(progress.samples_total.load(Ordering::Relaxed))
                )
            };
            let fraction = Some(progress.fraction());
            let time = crate::hyprcut_fix_card::time_line(now - *started, fraction);
            let lead = tl!("Each clip is measured as the ear hears it (BS.1770), then set to its target.");
            let (stop, rect) = crate::hyprcut_fix_card::card(ctx, KEY, tl!("Matching the loudness"), lead, |ui| {
                crate::hyprcut_fix_card::steps(ctx, ui, KEY, &steps, &line, fraction, &time);
                crate::hyprcut_fix_card::buttons(app, ui, None, (if *stopping { tl!("Stopping…") } else { tl!("Stop") }, "hyprcut.autoMatch.stop")).1
            });
            crate::hyprcut_fix_card::named(app, KEY, rect, tl!("Matching the loudness"), &format!("{line} {time}"));
            if stop && !*stopping {
                progress.stop.store(true, Ordering::Relaxed);
                *stopping = true;
            }
        }
    }
}

/// The line when it is done: `n` clips matched, `quiet` silent ones left alone.
fn done_line(n: usize, quiet: usize) -> String {
    let mut line = crate::hyprcut_fix_card::count(n, tl!("1 clip matched to its loudness target."), tlf!("{n} clips matched to their loudness target.", n = n));
    if quiet > 0 {
        line += " ";
        line += &crate::hyprcut_fix_card::count(quiet, tl!("1 silent clip left as it was."), tlf!("{n} silent clips left as they were.", n = quiet));
    }
    format!("{line} {}", tl!("Ctrl+Z undoes it."))
}

fn finish(app: &mut FilmcraftApp, ctx: &egui::Context, measured: Measured, mut skipped: Vec<Value>, took: f64) {
    let say = |app: &mut FilmcraftApp, title: &str, line: String, result: Value| {
        if let Ok(mut l) = LAST.lock() {
            *l = Some(json!({"done": true, "line": line, "took": took, "result": result}));
        }
        crate::hyprcut_fix_card::done(app, ctx, KEY, title, line, took);
    };
    let Some((matches, silent)) = measured else {
        say(app, tl!("Auto-Match stopped"), tl!("Stopped; nothing changed.").to_string(), json!({"stopped": true}));
        return;
    };
    skipped.extend(silent);
    let rows: Vec<Value> = matches.iter().map(|m| json!({"clip": m.clip.0, "measuredLufs": m.measured, "targetLufs": m.target})).collect();
    if rows.is_empty() {
        say(app, tl!("Nothing to match"), tl!("Every clip was silent; nothing changed.").to_string(), report(&matches, &skipped));
        return;
    }
    match app.session.execute(APPLY, json!({"matches": rows})) {
        Ok(_) => {
            let quiet = skipped.iter().filter(|s| s["skipped"] == "silent").count();
            say(app, tl!("The loudness is matched"), done_line(matches.len(), quiet), report(&matches, &skipped));
        }
        Err(e) => say(app, tl!("Auto-Match failed"), tlf!("Auto-Match failed, nothing changed: {e}", e = e), json!({"error": e.to_string()})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One clip is "1 clip", never "1 clips"; two are clips.
    #[test]
    fn one_clip_is_said_as_one_and_two_as_many() {
        for one in [done_line(1, 0), done_line(1, 1)] {
            assert!(!one.contains("clips") && !one.contains(" were "), "{one}");
        }
        assert!(done_line(2, 2).contains("clips"));
    }
}
