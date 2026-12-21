//! Essential Sound's "Generate Keyframes" on the fix card (Jesper Makes fork, 17 Dec 2026;
//! item 1 of our design notes on communication, 17 Dec 2026).
//!
//! Upstream the button decodes every speech clip under the music on the window's thread: on a long
//! film the window freezes for half a minute or more, says nothing, and the volume keyframes he set
//! on the music by hand are gone. In Tokigami the button opens the fix card instead. When some of
//! the clips carry keyframes of his own it asks first ("keep them": on by default); otherwise it
//! starts at once. The speech is measured on a worker thread with the card saying how far, the dips
//! go in as one `hyprcut.duckMusic` command, one undo step, and the card closes with one line on
//! what changed. Hook: one in `panels/essential_sound.rs`, which hands us the command; the card is
//! drawn by `hyprcut_fix_card::show`.

use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};

use filmcraft_engine::hyprcut_duck::{DUCK_MUSIC, Target, plan, targets};
use filmcraft_engine::hyprcut_sound::{Duck, Progress};
use filmcraft_project::ClipId;
use serde_json::{Value, json};

use crate::FilmcraftApp;

const KEY: &str = "duckMusic";
/// The upstream command the panel's button runs.
const UPSTREAM: &str = "essentialSound.generateDucking";

enum Card {
    Asking { targets: Vec<Target>, keep: bool },
    Running { progress: Arc<Progress>, rx: Receiver<Option<Vec<Duck>>>, started: f64, stopping: bool, kept: usize, total: usize },
}

static CARD: Mutex<Option<Card>> = Mutex::new(None);

/// Hook, `panels/essential_sound.rs`: the panel's Generate Keyframes comes here in the Tokigami
/// skin. Other commands are not ours.
pub fn take(app: &mut FilmcraftApp, ctx: &egui::Context, name: &str, params: &Value) -> Option<Result<Value, String>> {
    // the panel's other measuring button, Auto-Match, comes through the same hook
    if let Some(r) = crate::hyprcut_match_card::take(app, ctx, name, params) {
        return Some(r);
    }
    if name != UPSTREAM || !crate::hyprcut::enabled() {
        return None;
    }
    if CARD.lock().is_ok_and(|c| c.is_some()) {
        return Some(Err(tl!("The music is already being ducked").to_string()));
    }
    // the clips named, else the selection (as upstream's `targets`), with linked partners
    let clips: Vec<ClipId> = filmcraft_engine::essential_sound::targets(&app.session, params);
    let Some(seq) = app.session.active_sequence() else { return Some(Err(tl!("Open a sequence first").to_string())) };
    let list = targets(seq, &clips);
    if list.is_empty() {
        return Some(Err(tl!("Select Music or Ambience clips: ducking works on those types").to_string()));
    }
    if list.iter().any(|t| t.own_keys > 0) {
        if let Ok(mut c) = CARD.lock() {
            *c = Some(Card::Asking { targets: list, keep: true });
        }
        return Some(Ok(json!({"asking": true})));
    }
    Some(start(app, ctx, list, 0).map(|_| json!({"running": true})))
}

fn start(app: &mut FilmcraftApp, ctx: &egui::Context, list: Vec<Target>, kept: usize) -> Result<(), String> {
    let Some(seq_id) = app.session.state.active_sequence else { return Err(tl!("Open a sequence first").to_string()) };
    let project = app.session.project.clone();
    let provider = app.session.media.provider(project.clone(), app.session.services.clone());
    let (tx, rx) = channel();
    let progress = Arc::new(Progress::default());
    progress.music_total.store(list.len(), Ordering::Relaxed);
    let (worker, wake) = (progress.clone(), ctx.clone());
    let total = list.len();
    std::thread::Builder::new()
        .name("hyprcut-duck-music".into())
        .spawn(move || {
            let ducks = project.sequence(seq_id).and_then(|q| plan(&project, q, &list, &provider, &worker));
            let _ = tx.send(ducks);
            wake.request_repaint();
        })
        .map_err(|e| format!("Ducking could not start: {e}"))?;
    if let Ok(mut c) = CARD.lock() {
        *c = Some(Card::Running { progress, rx, started: ctx.input(|i| i.time), stopping: false, kept, total });
    }
    crate::hyprcut_fix_card::working(true);
    Ok(())
}

/// The card's lead: how many clips it ducks, and how many of them carry his own keyframes.
fn lead(n: usize, own: usize, keys: usize) -> String {
    let clips = crate::hyprcut_fix_card::count(n, tl!("One music clip to duck under speech."), tlf!("Music clips to duck under speech: {n}.", n = n));
    if own == 0 {
        return clips;
    }
    if n == 1 {
        return format!("{clips} {}", tlf!("It carries volume keyframes you set by hand ({keys} in all); the dips would replace them.", keys = keys));
    }
    let own = crate::hyprcut_fix_card::count(
        own,
        &tlf!("One of them carries volume keyframes you set by hand ({keys} in all); the dips would replace them.", keys = keys),
        tlf!("{k} of them carry volume keyframes you set by hand ({keys} in all); the dips would replace them.", k = own, keys = keys),
    );
    format!("{clips} {own}")
}

/// The line when it is done: `n` clips ducked, `kept` left with his own keyframes, `stale`
/// changed while it listened and left as they are (RE-14).
fn done_line(n: u64, kept: usize, stale: usize) -> String {
    let mut line = crate::hyprcut_fix_card::count(n, tl!("The music dips under speech in 1 clip."), tlf!("The music dips under speech in {n} clips.", n = n));
    if kept > 0 {
        line += " ";
        line += &crate::hyprcut_fix_card::count(
            kept,
            tl!("1 clip with your own keyframes was left as it was."),
            tlf!("{n} clips with your own keyframes were left as they were.", n = kept),
        );
    }
    if stale > 0 {
        line += " ";
        line += &crate::hyprcut_fix_card::count(
            stale,
            tl!("1 clip changed while it listened and was left as it is; run it again for that one."),
            tlf!("{n} clips changed while it listened and were left as they are; run it again for those.", n = stale),
        );
    }
    format!("{line} {}", tl!("Ctrl+Z undoes it."))
}

/// The card, each frame (through `hyprcut_fix_card::show`).
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let Ok(mut guard) = CARD.lock() else { return };
    match guard.as_mut() {
        None => {}
        Some(Card::Asking { targets, keep }) => {
            let own: Vec<&Target> = targets.iter().filter(|t| t.own_keys > 0).collect();
            let keys: usize = own.iter().map(|t| t.own_keys).sum();
            let lead = lead(targets.len(), own.len(), keys);
            let ((go, close), rect) = crate::hyprcut_fix_card::card(ctx, KEY, tl!("Duck the music"), &lead, |ui| {
                crate::hyprcut_fix_card::switch(
                    app,
                    ui,
                    keep,
                    "hyprcut.duckMusic.choice.keep",
                    tl!("Keep my own volume keyframes: leave those clips as they are"),
                    None,
                );
                let left = if *keep { targets.len() - own.len() } else { targets.len() };
                let main = (tl!("Duck the music"), "hyprcut.duckMusic.go", left > 0);
                crate::hyprcut_fix_card::buttons(app, ui, Some(main), (tl!("Cancel"), "hyprcut.duckMusic.cancel"))
            });
            crate::hyprcut_fix_card::named(app, KEY, rect, tl!("Duck the music"), &lead);
            if close {
                *guard = None;
            } else if go {
                let (keep, all) = (*keep, std::mem::take(targets));
                let kept = if keep { all.iter().filter(|t| t.own_keys > 0).count() } else { 0 };
                let list: Vec<Target> = all.into_iter().filter(|t| !keep || t.own_keys == 0).collect();
                *guard = None;
                drop(guard);
                if let Err(e) = start(app, ctx, list, kept) {
                    app.ui.status = e;
                }
            }
        }
        Some(Card::Running { progress, rx, started, stopping, kept, total }) => {
            let now = ctx.input(|i| i.time);
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                result => {
                    let (took, kept) = (now - *started, *kept);
                    *guard = None;
                    drop(guard);
                    crate::hyprcut_fix_card::working(false);
                    finish(app, ctx, result.ok().flatten(), kept, took);
                    return;
                }
            }
            let done = progress.music_done.load(Ordering::Relaxed);
            let texts = vec![
                crate::hyprcut_fix_card::count(
                    *total,
                    tl!("Listening for speech under the music in 1 clip"),
                    tlf!("Listening for speech under the music in {n} clips", n = *total),
                ),
                tl!("Writing the dips, one undo step").to_string(),
            ];
            let steps = crate::hyprcut_fix_card::steps_at(texts, 0);
            let line = if *stopping {
                tl!("stopping, nothing will change").to_string()
            } else {
                tlf!("clip {n} of {total}", n = (done + 1).min(*total), total = *total)
            };
            let fraction = Some(done as f32 / (*total).max(1) as f32);
            let time = crate::hyprcut_fix_card::time_line(now - *started, fraction);
            let lead = tl!("The music dips while someone speaks, by each clip's own Ducking settings.");
            let (stop, rect) = crate::hyprcut_fix_card::card(ctx, KEY, tl!("Ducking the music"), lead, |ui| {
                crate::hyprcut_fix_card::steps(ctx, ui, KEY, &steps, &line, fraction, &time);
                crate::hyprcut_fix_card::buttons(app, ui, None, (if *stopping { tl!("Stopping…") } else { tl!("Stop") }, "hyprcut.duckMusic.stop")).1
            });
            crate::hyprcut_fix_card::named(app, KEY, rect, tl!("Ducking the music"), &format!("{line} {time}"));
            if stop && !*stopping {
                progress.stop.store(true, Ordering::Relaxed);
                *stopping = true;
            }
        }
    }
}

fn finish(app: &mut FilmcraftApp, ctx: &egui::Context, ducks: Option<Vec<Duck>>, kept: usize, took: f64) {
    let say = |app: &mut FilmcraftApp, title: &str, line: String| crate::hyprcut_fix_card::done(app, ctx, KEY, title, line, took);
    let Some(ducks) = ducks else {
        say(app, tl!("Ducking stopped"), tl!("Stopped; nothing changed.").to_string());
        return;
    };
    let list: Vec<Value> = ducks
        .iter()
        .map(|d| json!({"clip": d.clip.0, "base": d.base, "stamp": d.stamp, "keys": d.keys.iter().map(|(t, v)| json!({"time": t.0, "levelDb": v})).collect::<Vec<_>>()}))
        .collect();
    match app.session.execute(DUCK_MUSIC, json!({"ducks": list})) {
        Ok(r) => {
            let stale = r["stale"].as_array().map_or(0, Vec::len);
            say(app, tl!("The music is ducked"), done_line(r["ducked"].as_u64().unwrap_or(0), kept, stale));
        }
        Err(e) => say(app, tl!("Ducking failed"), tlf!("Ducking failed, nothing changed: {e}", e = e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One clip is "1 clip", never "1 clips"; two are clips.
    #[test]
    fn one_clip_is_said_as_one_and_two_as_many() {
        for one in [lead(1, 1, 1), lead(1, 0, 0), done_line(1, 0, 0), done_line(1, 1, 1)] {
            assert!(!one.contains("clips") && !one.contains(" were "), "{one}");
        }
        for many in [lead(2, 0, 0), done_line(2, 2, 2)] {
            assert!(many.contains("clips"), "{many}");
        }
    }
}
