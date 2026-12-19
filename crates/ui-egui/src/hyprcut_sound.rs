//! Fix the sound, on the fix card (Jesper Makes fork, 15 Dec 2026; the card, 17 Dec 2026).
//!
//! The button in the timeline's toolbar (or Clip ▸ Fix the Sound…, or `hyprcut.fixSound.open`)
//! opens the fix card (`hyprcut_fix_card.rs`). It asks first: each choice a plain sentence, on or
//! off (the voice-over to one level, as loud as it goes, loud camera sound down, the camera sound as
//! the main sound in a talking-head film, the music ducked under speech), set as the film last ran
//! with, or as the film suggests. Fix the sound runs it: the clips are measured on a worker thread,
//! so the window never waits on a drive, and the card says step by step what it is doing, how far,
//! and about how long is left. Then the gains and the music's dips go in as one `hyprcut.fixSound`
//! command, one undo step; the card closes and one line says what changed. The rules are the
//! engine's (`filmcraft_engine::hyprcut_sound`). Stock with the skin off. A member of the timeline
//! toolbar's lead slot, after Nest: hooks in `panels/timeline.rs`; the card: `app/frame.rs`;
//! the commands: `menus.rs`.

use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};

use craft::theme::Variant;
use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _};
use egui::Response;
use filmcraft_engine::hyprcut_sound::{CHOICES, Choices, Counts, OPEN, Outcome, Plan, Progress, RUN, STEP_DUCK, STEP_MEASURE, choices_for, count, plan_with};
use serde_json::{Value, json};

use crate::FilmcraftApp;

/// The card's key.
const KEY: &str = "fixSound";
/// The engine command; called with no gains it is run on the card (AG-05).
const FIX: &str = "hyprcut.fixSound";

enum Card {
    /// Before: the choices.
    Asking { choices: Choices, counts: Counts, remembered: bool, suggested_head: bool },
    /// The work, on a worker thread.
    /// `job`: the caller's job when a call started it (`hyprcut.job.result`).
    Running { choices: Choices, counts: Counts, progress: Arc<Progress>, rx: Receiver<Option<Plan>>, started: f64, stopping: bool, job: Option<u64> },
}

static CARD: Mutex<Option<Card>> = Mutex::new(None);

fn running() -> bool {
    CARD.lock().is_ok_and(|c| matches!(*c, Some(Card::Running { .. })))
}

/// The toolbar lead members Hyprcut adds after stock's (Nest): the button, or none with the skin off.
pub fn lead(ui: &mut egui::Ui) -> Vec<Response> {
    if !crate::hyprcut::enabled() {
        return Vec::new();
    }
    let busy = running();
    let label = if busy { tl!("Fixing…") } else { tl!("Fix sound…") };
    let shown = Button::new(label)
        .variant(Variant::GHOST)
        .enabled(!busy)
        .tooltip(tl!("Asks first, then levels the voice-over, turns loud camera sound down and can duck the music. One undo step.").to_string())
        .automation_key("timeline.fixSound")
        .show(ui);
    vec![shown.response]
}

/// After the toolbar: `member` is the button's response (the lead slot's member after Nest). A
/// click opens the card.
pub fn after(app: &mut FilmcraftApp, _ctx: &egui::Context, member: Option<&Response>) {
    if !crate::hyprcut::enabled() {
        return;
    }
    if member.is_some_and(Response::clicked) && !running() {
        let _ = open(app); // a refusal is on the status line
    }
}

/// Hook, `menus::invoke_command`: `hyprcut.fixSound.open` opens the card, `hyprcut.fixSound.run`
/// runs it with the card showing (with the film's choices and the ones it names on top).
pub fn command(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    // AG-05: `hyprcut.fixSound` with no gains would measure every clip in place; with the window
    // open it runs as `run` does, on the card's worker, and answers that it is running
    let unmeasured = id == FIX && params.get("gains").is_none();
    if (id != OPEN && id != RUN && !unmeasured) || !crate::hyprcut::enabled() {
        return None;
    }
    let id = if unmeasured { RUN } else { id };
    if running() {
        return Some(Err(tl!("Fix the sound is already running").to_string()));
    }
    if id == OPEN {
        return Some(open(app).map(|c| json!({"open": true, "choices": c})));
    }
    let base = match CARD.lock().ok().and_then(|c| match &*c {
        Some(Card::Asking { choices, .. }) => Some(*choices),
        _ => None,
    }) {
        Some(c) => c,
        None => choices_for(&app.session).0,
    };
    let choices = match base.with(RUN, params) {
        Ok(c) => c,
        Err(e) => return Some(Err(e.to_string())),
    };
    let r = start(app, ctx, choices).map(|_| json!({"running": true, "choices": choices}));
    // the caller learns how it went from the job
    Some(r.map(|mut v| {
        let job = filmcraft_engine::hyprcut_bg_job::start(FIX);
        if let Ok(mut c) = CARD.lock()
            && let Some(Card::Running { job: slot, .. }) = c.as_mut()
        {
            *slot = Some(job);
        }
        v["job"] = json!(job);
        v
    }))
}

/// Opens the card with the film's choices.
fn open(app: &mut FilmcraftApp) -> Result<Choices, String> {
    let Some(seq) = app.session.active_sequence() else {
        let say = tl!("Open a sequence first").to_string();
        app.ui.status = say.clone();
        return Err(say);
    };
    let counts = count(&app.session.project, seq);
    let (choices, remembered) = choices_for(&app.session);
    if let Ok(mut c) = CARD.lock() {
        *c = Some(Card::Asking { choices, counts, remembered, suggested_head: !remembered && choices.talking_head });
    }
    Ok(choices)
}

/// Measure on a worker thread, from a snapshot of the film as it is now.
fn start(app: &mut FilmcraftApp, ctx: &egui::Context, choices: Choices) -> Result<(), String> {
    let Some(seq_id) = app.session.state.active_sequence else {
        return Err(tl!("Open a sequence first").to_string());
    };
    let project = app.session.project.clone();
    let counts = project.sequence(seq_id).map(|q| count(&project, q)).unwrap_or_default();
    let provider = app.session.media.provider(project.clone(), app.session.services.clone());
    let (tx, rx) = channel();
    let progress = Arc::new(Progress::default());
    let (worker, card_ctx) = (progress.clone(), ctx.clone());
    std::thread::Builder::new()
        .name("hyprcut-fix-sound".into())
        .spawn(move || {
            let plan = project.sequence(seq_id).and_then(|seq| plan_with(&project, seq, &provider, &worker, choices));
            let _ = tx.send(plan);
            card_ctx.request_repaint();
        })
        .map_err(|e| format!("Fix the sound could not start: {e}"))?;
    if let Ok(mut c) = CARD.lock() {
        *c = Some(Card::Running { choices, counts, progress, rx, started: ctx.input(|i| i.time), stopping: false, job: None });
    }
    crate::hyprcut_fix_card::working(true);
    app.ui.status = tl!("Fixing the sound…").to_string();
    Ok(())
}

/// "27 voice-over clips, 140 camera clips and 3 music clips."
fn film_line(c: Counts) -> String {
    tlf!("This film has voice-over clips: {v}, camera clips: {c}, music clips: {m}.", v = c.voice, c = c.camera, m = c.music)
}

/// Why a choice has nothing to do in this film, if so.
fn why_not(key: &str, choices: Choices, c: Counts) -> Option<&'static str> {
    match key {
        "voice" if c.voice == 0 => Some(tl!("no voice-over in this film")),
        "voicePeak" if c.voice == 0 && !(choices.talking_head && c.camera > 0) => Some(tl!("no voice-over in this film")),
        "camera" if c.camera == 0 => Some(tl!("no camera sound in this film")),
        "camera" if choices.talking_head => Some(tl!("off while the camera sound is the main sound")),
        "talkingHead" if c.camera == 0 => Some(tl!("no camera sound in this film")),
        "duck" if c.music == 0 => Some(tl!("no music in this film")),
        _ => None,
    }
}

/// The card, each frame (`app/frame.rs`).
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let Ok(mut guard) = CARD.lock() else { return };
    match guard.as_mut() {
        None => {}
        Some(Card::Asking { choices, counts, remembered, suggested_head }) => {
            let mut lead = film_line(*counts);
            if *suggested_head {
                lead += " ";
                lead += tl!("There is no voice-over, so it looks like a talking-head film: the camera sound is kept as the main sound.");
            } else if *remembered {
                lead += " ";
                lead += tl!("Set as you left it for this film.");
            }
            let (c, n) = (*choices, *counts);
            let mut changed: Vec<(&str, bool)> = Vec::new();
            let ((go, close), rect) = crate::hyprcut_fix_card::card(ctx, KEY, tl!("Fix the sound"), &lead, |ui| {
                ui.label(egui::RichText::new(tl!("What should it do?")).strong().color(crate::hyprcut::palette().text));
                ui.add_space(6.0);
                let mut now = c;
                for (key, sentence) in CHOICES {
                    let mut on = now.get(key).unwrap_or(false);
                    let r = crate::hyprcut_fix_card::switch(
                        app,
                        ui,
                        &mut on,
                        &format!("hyprcut.fixSound.choice.{key}"),
                        crate::i18n::t(sentence),
                        why_not(key, now, n),
                    );
                    if r.changed() {
                        now.set(key, on);
                        changed.push((key, on));
                    }
                }
                let main = (tl!("Fix the sound"), "hyprcut.fixSound.go", !now.none());
                crate::hyprcut_fix_card::buttons(app, ui, Some(main), (tl!("Cancel"), "hyprcut.fixSound.cancel"))
            });
            crate::hyprcut_fix_card::named(app, KEY, rect, tl!("Fix the sound"), &lead);
            for (key, on) in changed {
                choices.set(key, on);
                // the registered command keeps it for this film, as an agent would set it
                if let Err(e) = app.session.execute("hyprcut.fixSound.choices", json!({ key: on })) {
                    app.ui.status = tlf!("The choice was not kept: {e}", e = e);
                }
            }
            let choices = *choices;
            if close {
                *guard = None;
            } else if go {
                drop(guard);
                if let Err(e) = start(app, ctx, choices) {
                    app.ui.status = e;
                }
            }
        }
        Some(Card::Running { choices, counts, progress, rx, started, stopping, job }) => {
            let now = ctx.input(|i| i.time);
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                result => {
                    let (choices, took, job) = (*choices, now - *started, *job);
                    *guard = None;
                    drop(guard);
                    crate::hyprcut_fix_card::working(false);
                    let answer = finish(app, ctx, result.ok().flatten(), choices, took);
                    if let Some(job) = job {
                        filmcraft_engine::hyprcut_bg_job::finish(job, answer);
                    }
                    return;
                }
            }
            let p = progress.as_ref();
            let (done, total) = (p.clips_done.load(Ordering::Relaxed), p.clips_total.load(Ordering::Relaxed));
            let step = p.step.load(Ordering::Relaxed);
            let mut texts = vec![
                tl!("Finding the voice-over, camera and music clips").to_string(),
                crate::hyprcut_fix_card::count(total.max(1), tl!("Measuring 1 clip"), tlf!("Measuring {n} clips", n = total.max(1))),
            ];
            if choices.duck {
                texts.push(crate::hyprcut_fix_card::count(
                    counts.music,
                    tl!("Finding where someone speaks over the music in 1 clip"),
                    tlf!("Finding where someone speaks over the music in {n} clips", n = counts.music),
                ));
            }
            texts.push(tl!("Setting the levels, one undo step").to_string());
            let at = match step {
                STEP_MEASURE => 1,
                STEP_DUCK => 2,
                _ => 0,
            };
            let min = |ms: u64| (ms as f64 / 60_000.0).round() as u64;
            let line = match step {
                _ if *stopping => tl!("stopping, nothing will change").to_string(),
                STEP_MEASURE if total > 0 => tlf!(
                    "clip {n} of {total} · {a} of {b} min of sound",
                    n = (done + 1).min(total),
                    total = total,
                    a = min(p.done_ms.load(Ordering::Relaxed)),
                    b = min(p.total_ms.load(Ordering::Relaxed)).max(1)
                ),
                STEP_DUCK => tlf!(
                    "music clip {n} of {total}",
                    n = (p.music_done.load(Ordering::Relaxed) + 1).min(p.music_total.load(Ordering::Relaxed).max(1)),
                    total = p.music_total.load(Ordering::Relaxed)
                ),
                _ => String::new(),
            };
            let fraction = p.fraction();
            let time = crate::hyprcut_fix_card::time_line(now - *started, fraction);
            let steps = crate::hyprcut_fix_card::steps_at(texts, at);
            let lead = film_line(*counts);
            let (stop, rect) = crate::hyprcut_fix_card::card(ctx, KEY, tl!("Fixing the sound"), &lead, |ui| {
                crate::hyprcut_fix_card::steps(ctx, ui, KEY, &steps, &line, fraction, &time);
                let other = if *stopping { (tl!("Stopping…"), "hyprcut.fixSound.stop") } else { (tl!("Stop"), "hyprcut.fixSound.stop") };
                crate::hyprcut_fix_card::buttons(app, ui, None, other).1
            });
            crate::hyprcut_fix_card::named(app, KEY, rect, tl!("Fixing the sound"), &format!("{lead} {line} {time}"));
            if stop && !*stopping {
                progress.stop.store(true, Ordering::Relaxed);
                *stopping = true;
            }
        }
    }
}

/// What a fix changes, one part per kind of clip, each "1 clip" or "{n} clips".
fn parts(o: &Outcome, choices: Choices) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    if o.voice > 0 && choices.voice {
        parts.push(crate::hyprcut_fix_card::count(o.voice, tl!("1 voice-over clip levelled"), tlf!("{n} voice-over clips levelled", n = o.voice)));
    } else if o.voice > 0 {
        parts.push(crate::hyprcut_fix_card::count(
            o.voice,
            tl!("1 voice-over clip made as loud as it goes"),
            tlf!("{n} voice-over clips made as loud as they go", n = o.voice),
        ));
    }
    if o.camera_levelled > 0 {
        parts.push(crate::hyprcut_fix_card::count(
            o.camera_levelled,
            tl!("1 camera clip levelled as the main sound"),
            tlf!("{n} camera clips levelled as the main sound", n = o.camera_levelled),
        ));
    }
    if o.camera_down > 0 {
        parts.push(crate::hyprcut_fix_card::count(
            o.camera_down,
            tl!("1 loud camera clip turned down"),
            tlf!("{n} loud camera clips turned down", n = o.camera_down),
        ));
    }
    if o.ducked > 0 {
        parts.push(crate::hyprcut_fix_card::count(
            o.ducked,
            tl!("music ducked under speech in 1 clip"),
            tlf!("music ducked under speech in {n} clips", n = o.ducked),
        ));
    }
    parts
}

/// The clips it left as they were, as whole sentences after the line.
fn tail(o: &Outcome, choices: Choices) -> String {
    let mut tail = String::new();
    if o.camera_kept > 0 && !choices.talking_head && choices.camera {
        tail += " ";
        tail += &crate::hyprcut_fix_card::count(
            o.camera_kept,
            tl!("1 quiet camera clip left as it was."),
            tlf!("{n} quiet camera clips left as they were.", n = o.camera_kept),
        );
    }
    if o.locked > 0 {
        tail += " ";
        tail += &crate::hyprcut_fix_card::count(
            o.locked,
            tl!("1 clip on a locked track was left as it was."),
            tlf!("{n} clips on locked tracks were left as they were.", n = o.locked),
        );
    }
    if o.music_kept > 0 {
        tail += " ";
        tail += &crate::hyprcut_fix_card::count(
            o.music_kept,
            tl!("1 music clip with your own volume keyframes was left alone."),
            tlf!("{n} music clips with your own volume keyframes were left alone.", n = o.music_kept),
        );
    }
    tail
}

/// The done line when the fix changed something, None when it had nothing to change.
fn said(o: &Outcome, choices: Choices) -> Option<String> {
    let parts = parts(o, choices);
    if parts.is_empty() {
        return None;
    }
    let line = format!("{}.{} {}", parts.join(", "), tail(o, choices), tl!("Ctrl+Z undoes it."));
    Some(match line.get(..1) {
        Some(first) => first.to_uppercase() + line.get(1..).unwrap_or(""),
        None => line,
    })
}

/// The done line when there was nothing to change, `measured` clips measured.
fn unchanged(o: &Outcome, choices: Choices, measured: usize) -> String {
    let first =
        crate::hyprcut_fix_card::count(measured, tl!("Nothing to change (1 clip measured)."), tlf!("Nothing to change ({n} clips measured).", n = measured));
    format!("{first}{}", tail(o, choices))
}

/// The measuring is done: apply it as one command, close the card and say what changed.
/// The answer, for a caller's job: the command's own, or why nothing changed.
fn finish(app: &mut FilmcraftApp, ctx: &egui::Context, plan: Option<Plan>, choices: Choices, took: f64) -> Result<Value, String> {
    let say = |app: &mut FilmcraftApp, title: &str, line: String| crate::hyprcut_fix_card::done(app, ctx, KEY, title, line, took);
    let Some(plan) = plan else {
        say(app, tl!("Fix the sound stopped"), tl!("Stopped; nothing changed.").to_string());
        return Err("stopped; nothing changed".into());
    };
    let Some(changed) = said(&plan.outcome(choices), choices) else {
        let line = unchanged(&plan.outcome(choices), choices, plan.fixes.len());
        say(app, tl!("The sound was fine"), line.clone());
        return Ok(json!({"changed": 0, "ducked": 0, "lockedSkipped": plan.locked, "musicKept": plan.music_kept, "said": line, "choices": choices}));
    };
    let gains: Vec<_> = plan.fixes.iter().map(|f| json!({"clip": f.clip.0, "gainDb": f.after})).collect();
    let ducks: Vec<_> = plan
        .ducks
        .iter()
        .map(|d| json!({"clip": d.clip.0, "base": d.base, "stamp": d.stamp, "keys": d.keys.iter().map(|(t, v)| json!({"time": t.0, "levelDb": v})).collect::<Vec<_>>()}))
        .collect();
    let mut params = json!(choices);
    params["gains"] = json!(gains);
    params["ducks"] = json!(ducks);
    match app.session.execute("hyprcut.fixSound", params) {
        Ok(r) => {
            // RE-14: music he changed while it listened keeps his edit
            let stale = r["stale"].as_array().map_or(0, Vec::len);
            let changed = if stale > 0 {
                format!(
                    "{changed} {}",
                    crate::hyprcut_fix_card::count(
                        stale,
                        tl!("1 music clip changed while it listened and was not ducked."),
                        tlf!("{n} music clips changed while it listened and were not ducked.", n = stale)
                    )
                )
            } else {
                changed
            };
            say(app, tl!("The sound is fixed"), changed);
            Ok(r)
        }
        Err(e) => {
            say(app, tl!("Fix the sound failed"), tlf!("Fix the sound failed, nothing changed: {e}", e = e));
            Err(e.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_with_nothing_to_do_says_why_and_talking_head_takes_the_camera_rule_off() {
        let film = Counts { voice: 0, camera: 12, music: 0 };
        let head = Choices { talking_head: true, ..Choices::default() };
        assert!(why_not("voice", head, film).is_some(), "no voice-over to level");
        assert!(why_not("duck", head, film).is_some(), "no music to duck");
        assert!(why_not("camera", head, film).is_some(), "the machine rule is off in a talking-head film");
        assert!(why_not("voicePeak", head, film).is_none(), "the camera voice can still go as loud as it goes");
        assert!(why_not("camera", Choices::default(), film).is_none());
    }

    /// One clip is "1 clip", never "1 clips"; two are clips.
    #[test]
    fn one_clip_is_said_as_one_and_two_as_many() {
        let all = Choices { voice: true, camera: true, talking_head: false, ..Choices::default() };
        let each = |n| Outcome { voice: n, camera_down: n, camera_levelled: n, camera_kept: n, ducked: n, music_kept: n, locked: n };
        for one in [said(&each(1), all), Some(unchanged(&each(1), all, 1))] {
            let one = one.unwrap_or_default();
            assert!(!one.is_empty() && !one.contains("clips") && !one.contains(" were "), "{one}");
        }
        assert!(said(&each(2), all).is_some_and(|l| l.contains("clips")));
    }
}
