//! Fit music without freezing the window (Jesper Makes fork, 16 Dec 2026).
//!
//! Fitting a music clip analyses the whole track, and the track is read from a drive that may be a
//! cold network share: seconds of waiting. [`request`] is the one way the UI starts a fit. It reads
//! and analyses the track on a worker thread (`filmcraft_engine::hyprcut_music_fit::Warm`), which
//! fills the remix analysis cache; when the worker is done the frame loop ([`poll`]) runs
//! `hyprcut.music.fit` on the UI thread, which finds the analysis in the cache and only plans and
//! edits: one undo step, no drive access. [`busy`] says a clip is being fitted, for drawing.
//!
//! The same worker serves `engine.execute` of `hyprcut.music.fit`, `clip.remix`, `clip.remix.enable`
//! and a re-planning `clip.remix.properties` from the control channel ([`from_control`]: the answer
//! goes back when the fit is done) and from menus and shortcuts ([`defer`]).
//!
//! Hooks: `app/frame.rs` calls [`poll`]; `app/control.rs` asks [`from_control`]; `menus.rs` asks
//! [`defer`]; the Remix tool's drag release (`panels/timeline/interact.rs`) and the Remix
//! Properties dialog (`panels/remix.rs`) call [`request`]. Stock with the skin off.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Instant;

use filmcraft_engine::hyprcut_music_fit::{clip_of, goal, warm_job};
use filmcraft_project::ClipId;
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::control::ControlRequest;

/// What the music is fitted to (the `to` of `hyprcut.music.fit`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// Ends where the last video clip of the sequence ends.
    VideoEnd,
    /// Starts at In, ends at Out.
    Range,
    /// Ends where the next clip on its track starts.
    Gap,
    /// This many seconds long.
    Seconds(f64),
}

/// The Cuts and Freedom sliders (`segments`, `variations`, 0 to 100); `None` keeps the clip's own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FitOpts {
    pub segments: Option<f64>,
    pub variations: Option<f64>,
}

impl Target {
    pub fn params(self, clip: ClipId) -> Value {
        match self {
            Target::VideoEnd => json!({"clip": clip.0, "to": "videoEnd"}),
            Target::Range => json!({"clip": clip.0, "to": "range"}),
            Target::Gap => json!({"clip": clip.0, "to": "gap"}),
            Target::Seconds(s) => json!({"clip": clip.0, "to": "seconds", "seconds": s}),
        }
    }
}

/// One fit under way.
struct Job {
    clip: ClipId,
    /// The film it belongs to (`Session::project_instance`): another film open means drop it.
    film: Weak<()>,
    command: String,
    params: Value,
    /// Set by the worker: the analysis is in the cache, or why it could not be made.
    done: Arc<Mutex<Option<Result<(), String>>>>,
    /// The control request waiting for the answer, if it came from there.
    reply: Option<Sender<Value>>,
    started: Instant,
}

static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());

fn jobs() -> std::sync::MutexGuard<'static, Vec<Job>> {
    JOBS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether `clip` is being fitted (draw "Fitting music…" on it).
pub fn busy(clip: ClipId) -> bool {
    jobs().iter().any(|j| j.clip == clip && !j.command.is_empty())
}

/// Whether `clip`'s track is being read on the worker (a fit, or [`warm`] alone).
pub fn reading(clip: ClipId) -> bool {
    jobs().iter().any(|j| j.clip == clip)
}

/// Counts finished warm-ups, so what was drawn from "not analysed yet" is asked for again.
static WARMED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many warm-ups have finished (the fit lane's caches key on it).
pub fn warmed() -> u64 {
    WARMED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Read and analyse `clip`'s track on the worker, changing nothing: the read-only fit commands
/// answer `needsAnalysis` until this is done (wave 2, `hyprcut_fit_lane.rs`). A clip already being
/// read is left to that job.
pub fn warm(app: &mut FilmcraftApp, clip: ClipId) {
    if reading(clip) {
        return;
    }
    if let Err(e) = spawn(app, clip, String::new(), json!({"clip": clip.0}), None) {
        log::debug!("music warm-up not started: {e}");
    }
}

/// Run a changing fit command from the fit lane or its inspector (`hyprcut.music.fit` with wave 2
/// params, `hyprcut.music.fit.joint`), one undo step either way. A fit and a joint move can need
/// the analysis, so they run on the worker; a joint's fade needs none and runs at once.
pub fn change(app: &mut FilmcraftApp, command: &str, params: Value) -> Result<(), String> {
    if command == "hyprcut.music.fit.joint" && !fits(command, &params) {
        let r = app.session.execute(command, params).map_err(|e| e.to_string())?;
        let j = r.get("joint").and_then(Value::as_u64).unwrap_or(0) + 1;
        let ms = (r.get("fade").and_then(Value::as_f64).unwrap_or(0.0) * 1000.0).round();
        app.ui.status = tlf!("Fade at joint {n}: {ms} ms. Ctrl+Z undoes it.", n = j, ms = ms);
        return Ok(());
    }
    start(app, command, params, None)
}

/// Fit `clip` to `target`, keeping its Cuts and Freedom sliders (or 50 the first time).
pub fn request(app: &mut FilmcraftApp, clip: ClipId, target: Target) {
    request_with(app, clip, target, None, None);
}

/// [`request`] with the sliders: `segments` (Cuts) and `variations` (Freedom), 0 to 100.
pub fn request_with(app: &mut FilmcraftApp, clip: ClipId, target: Target, segments: Option<f64>, variations: Option<f64>) {
    let mut p = target.params(clip);
    if let Some(s) = segments {
        p["segments"] = json!(s);
    }
    if let Some(v) = variations {
        p["variations"] = json!(v);
    }
    if let Err(e) = start(app, "hyprcut.music.fit", p, None) {
        app.ui.status = e;
    }
}

/// The Remix tool's drag release: fit `clip` to `length` on the worker. False with the skin off
/// (the stock command runs instead).
pub fn drag_release(app: &mut FilmcraftApp, clip: ClipId, length: filmcraft_time::Tick) -> bool {
    if crate::hyprcut::enabled() {
        request(app, clip, Target::Seconds(length.seconds()));
    }
    crate::hyprcut::enabled()
}

/// OK in the Remix Properties dialog: fit with its length and sliders on the worker. False with the
/// skin off (the stock command runs instead).
pub fn dialog_ok(app: &mut FilmcraftApp, clip: u64, seconds: f64, segments: f64, variations: f64) -> bool {
    if crate::hyprcut::enabled() {
        request_with(app, ClipId(clip), Target::Seconds(seconds), Some(segments), Some(variations));
    }
    crate::hyprcut::enabled()
}

/// Start the worker for `command` with `params`. A second request for a clip that is being fitted
/// replaces the first one's goal (the last drag wins); the first one's caller hears so.
fn start(app: &mut FilmcraftApp, command: &str, mut params: Value, reply: Option<Sender<Value>>) -> Result<(), String> {
    let clip = if command == "hyprcut.music.fit" { goal(&app.session, &params).map(|g| g.clip) } else { clip_of(&app.session, &params) }?;
    // the clip selected now, not whatever is selected when the worker is done
    if let Some(o) = params.as_object_mut() {
        o.insert("clip".into(), json!(clip.0));
    }
    let film = Arc::downgrade(&app.session.project_instance);
    let mut all = jobs();
    if let Some(j) = all.iter_mut().find(|j| j.clip == clip && j.film.ptr_eq(&film)) {
        if let Some(old) = j.reply.take() {
            let _ = old.send(json!({"ok": false, "error": "replaced by a newer fit of the same clip"}));
        }
        (j.command, j.params, j.reply) = (command.to_string(), params, reply);
        app.ui.status = tl!("Fitting music…").to_string();
        return Ok(());
    }
    drop(all);
    spawn(app, clip, command.to_string(), params, reply)
}

/// Start the worker that reads `clip`'s track; when it is done [`poll`] runs `command` (nothing
/// for an empty one: a warm-up).
fn spawn(app: &mut FilmcraftApp, clip: ClipId, command: String, params: Value, reply: Option<Sender<Value>>) -> Result<(), String> {
    let film = Arc::downgrade(&app.session.project_instance);
    let warm = warm_job(&app.session, clip)?;
    let done: Arc<Mutex<Option<Result<(), String>>>> = Arc::default();
    let slot = done.clone();
    std::thread::Builder::new()
        .name("hyprcut-music-fit".into())
        .spawn(move || {
            let r = warm.run().map_err(|e| e.to_string());
            *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(r);
        })
        .map_err(|e| format!("Fit music could not start: {e}"))?;
    let warm_only = command.is_empty();
    jobs().push(Job { clip, film, command, params, done, reply, started: Instant::now() });
    if !warm_only {
        app.ui.status = tl!("Fitting music…").to_string();
    }
    Ok(())
}

/// Whether a call of `command` with `params` reads the music (and so belongs on the worker).
fn fits(command: &str, params: &Value) -> bool {
    match command {
        "hyprcut.music.fit" | "clip.remix" | "clip.remix.enable" => true,
        // a move can need the analysis; a fade alone never does
        "hyprcut.music.fit.joint" => ["moveBars", "source", "next"].iter().any(|k| params.get(*k).is_some()),
        // without a new target or slider the properties only report
        "clip.remix.properties" => ["duration", "seconds", "frame", "frames", "timecode", "segments", "variations"].iter().any(|k| params.get(*k).is_some()),
        _ => false,
    }
}

/// Control channel (`app/control.rs`): take an `engine.execute` of a fitting command, answer it when
/// the fit is done. False leaves the request to the normal path.
pub fn from_control(app: &mut FilmcraftApp, req: &ControlRequest) -> bool {
    if !crate::hyprcut::enabled() || req.method != "engine.execute" {
        return false;
    }
    let p = &req.params;
    let Some(id) = p.get("command").or(p.get("id")).and_then(Value::as_str) else { return false };
    let params = p.get("params").cloned().unwrap_or(json!({}));
    if !fits(id, &params) {
        return false;
    }
    if let Err(e) = start(app, id, params, Some(req.reply.clone())) {
        // a refusal found without the drive: the command itself says why, as before
        log::debug!("music fit not deferred: {e}");
        return false;
    }
    true
}

/// Menus, shortcuts and `ui.menu.invoke` (`menus::invoke_command`): run a fitting command through
/// the worker and answer at once that it is under way.
pub fn defer(app: &mut FilmcraftApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if !crate::hyprcut::enabled() || !fits(id, params) {
        return None;
    }
    // Enable Remix on a clip that is fitted already only reports
    if id == "clip.remix.enable" && clip_of(&app.session, params).ok().is_some_and(|c| fitted(app, c)) {
        return None;
    }
    let clip = clip_of(&app.session, params).ok()?;
    start(app, id, params.clone(), None).ok().map(|()| Ok(json!({"deferred": true, "clip": clip.0})))
}

fn fitted(app: &FilmcraftApp, c: ClipId) -> bool {
    app.session.active_sequence().and_then(|q| q.find_item(c)).is_some_and(|(_, it)| filmcraft_render::remix::is_remixed(it))
}

/// Per frame (`app/frame.rs`): apply every fit whose analysis is ready, one undo step each.
pub fn poll(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let ready: Vec<(Job, Result<(), String>)> = {
        let mut all = jobs();
        if all.is_empty() {
            return;
        }
        let mut ready = Vec::new();
        let mut i = 0;
        while i < all.len() {
            let r = all[i].done.lock().unwrap_or_else(PoisonError::into_inner).take();
            match r {
                Some(r) => ready.push((all.remove(i), r)),
                None => i += 1,
            }
        }
        if !all.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        ready
    };
    let here = Arc::downgrade(&app.session.project_instance);
    for (job, warmed) in ready {
        if job.command.is_empty() {
            WARMED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if let Err(e) = warmed {
                app.ui.status = tlf!("Fit music could not read the track: {why}", why = e);
            }
            ctx.request_repaint();
            continue;
        }
        let r = if !job.film.ptr_eq(&here) {
            Err("the film was closed before the music was fitted; nothing changed".to_string())
        } else {
            warmed.and_then(|()| app.session.execute(&job.command, job.params.clone()).map_err(|e| e.to_string()))
        };
        log::info!(
            "music fit {} on clip {}: {:.2} s, {}",
            job.command,
            job.clip.0,
            job.started.elapsed().as_secs_f64(),
            if r.is_ok() { "done" } else { "refused" }
        );
        if let Ok(Some(bpm)) = r.as_ref().map(|v| v["bpm"].as_f64()) {
            crate::hyprcut_music_panel::remember_bpm(job.clip, bpm);
        }
        app.ui.status = match &r {
            Ok(v) if job.command == "hyprcut.music.fit.joint" => match v.get("joint").and_then(Value::as_u64) {
                Some(j) => tlf!("Joint {n} moved, the rest fitted around it. Ctrl+Z undoes it.", n = j + 1),
                None => tl!("Joint moved, the rest fitted around it. Ctrl+Z undoes it.").to_string(),
            },
            Ok(v) => done_line(v),
            Err(e) => tlf!("Fit music: {why}. Nothing changed.", why = e),
        };
        if let Some(reply) = job.reply {
            let _ = reply.send(match r {
                Ok(v) => json!({"ok": true, "result": v}),
                Err(e) => json!({"ok": false, "error": e}),
            });
        }
        ctx.request_repaint();
    }
}

/// "Music fitted: 6:00 to 1:00, 2 joints, 111 BPM. Ctrl+Z undoes it."
fn done_line(v: &Value) -> String {
    let mmss = |s: f64| {
        let s = s.max(0.0).round() as u64;
        format!("{}:{:02}", s / 60, s % 60)
    };
    let from = v["originalSeconds"].as_f64().unwrap_or(0.0);
    let to = v["seconds"].as_f64().unwrap_or(0.0);
    let joints = v["cuts"].as_array().map_or(0, Vec::len);
    let bpm = v["bpm"].as_f64().unwrap_or(0.0).round();
    tlf!("Music fitted: {from} to {to}, {joints} joints, {bpm} BPM. Ctrl+Z undoes it.", from = mmss(from), to = mmss(to), joints = joints, bpm = bpm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use filmcraft_audio_dsp::remix as dsp;
    use filmcraft_engine::Session;

    /// Generated music (120 BPM, 32 bars, 64 s) on A1, fitted to 30 s.
    fn fitted() -> (Session, ClipId) {
        let (m, _) = dsp::test_music(48_000, 120.0, 32, 3);
        let mut s = Session::default();
        s.execute("file.newSequence", json!({"name": "fit", "audio": 1, "video": 1})).unwrap();
        let inter: Vec<f32> = (0..m[0].len()).flat_map(|i| [m[0][i], m[1][i]]).collect();
        let bytes: std::sync::Arc<[u8]> = filmcraft_engine::previews::write_wav_f32(&inter, 48_000).into();
        let item = filmcraft_engine::commands::import_bytes(&mut s, "/music.wav", bytes, None).unwrap();
        let r = s.execute("timeline.place", json!({"item": item.0, "audioTrack": "A1", "seconds": 0.0})).unwrap();
        let c = ClipId(r["clips"][0].as_u64().unwrap());
        s.execute("hyprcut.music.fit", json!({"clip": c.0, "to": "seconds", "seconds": 30.0})).unwrap();
        (s, c)
    }

    fn pieces(s: &Session, c: ClipId) -> Vec<crate::hyprcut_fit_data::Piece> {
        crate::hyprcut_fit_data::pieces_of(s.active_sequence().unwrap().find_item(c).unwrap().1)
    }

    /// The engine's own replies read: the fit lane draws what the engine plays.
    #[test]
    fn hyprcut_fit_the_engines_replies_read_as_the_clip_plays() {
        use crate::hyprcut_fit_data as fd;
        let (mut s, c) = fitted();
        let Ok(fd::InfoReply::Info(i)) = fd::parse_info(&s.execute("hyprcut.music.fit.info", json!({"clip": c.0})).unwrap()) else {
            panic!("a fitted clip's info reads")
        };
        let f = i.fit.expect("fitted");
        let now = pieces(&s, c);
        assert_eq!(f.pieces.len(), now.len());
        for (a, b) in f.pieces.iter().zip(&now) {
            assert!((a.source - b.source).abs() < 1e-3 && (a.film - b.film).abs() < 1e-3, "{a:?} plays as {b:?}");
        }
        assert_eq!(f.joints.len(), now.len() - 1);
        assert!(i.source.bars.len() > 4 && !i.choices.is_empty());
        let g = fd::parse_ghost(&s.execute("hyprcut.music.fit.ghost", json!({"clip": c.0, "joint": 0, "bars": 1})).unwrap()).unwrap();
        assert!(!g.pieces.is_empty() || g.refused.is_some());
        let m = fd::parse_match(&s.execute("hyprcut.music.fit.match", json!({"clip": c.0, "joint": 0})).unwrap()).unwrap();
        assert!(m.iter().any(|b| b.beats == 0));
    }

    /// A joint dragged a bar later goes through the engine's `hyprcut.music.fit.joint`: one undo
    /// step, the length kept, and Ctrl+Z puts it back. A fade change is one step too.
    #[test]
    fn hyprcut_fit_a_joint_drag_is_one_undo_step() {
        let (mut s, c) = fitted();
        let before = pieces(&s, c);
        assert!(before.len() >= 2, "the fit has a joint");
        let n0 = s.history.undo.len();
        s.execute("hyprcut.music.fit.joint", json!({"clip": c.0, "joint": 0, "moveBars": 1})).unwrap();
        assert_eq!(s.history.undo.len(), n0 + 1, "one undo step");
        let after = pieces(&s, c);
        let len = |ps: &[crate::hyprcut_fit_data::Piece]| ps.iter().map(|p| p.len).sum::<f64>();
        assert!((len(&after) - len(&before)).abs() < 0.05, "the length stays, to a frame: {before:?} to {after:?}");
        assert!(after[0].len > before[0].len, "piece one plays longer");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(pieces(&s, c), before, "Ctrl+Z puts the joint back");
        s.execute("hyprcut.music.fit.joint", json!({"clip": c.0, "joint": 0, "fade": 0.12})).unwrap();
        assert_eq!(s.history.undo.len(), n0 + 1);
        assert!(s.execute("hyprcut.music.fit.joint", json!({"clip": c.0, "joint": 9, "moveBars": 1})).is_err(), "no such joint");
        assert_eq!(s.history.undo.len(), n0 + 1, "a refusal leaves no step");
    }
}
