//! The VO cut's card (18 Dec 2026; our design notes on the agent working visibly).
//!
//! vocut writes `run.json` (the takes it will hear) first, then one transcript per take into
//! `cache/` as it hears them, and `summary.json` when it is done. `hyprcut.vocut.watch {out?}`
//! follows that folder on a worker and puts it on the corner work card: "hearing take 7 of 12",
//! then "picking the best reading of each line" (vocut writes nothing to count there), then done.
//! Nothing is read on the window's thread. vocut's result still lands as before (the agent imports
//! it as a new sequence).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::hyprcut_work::{self, Reading};

/// How far a vocut run is.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    /// Takes heard (a transcript in the cache), of all the run will hear.
    pub heard: usize,
    pub of: usize,
    /// `summary.json` is newer than `run.json`.
    pub done: bool,
}

/// Reads a vocut out folder: None before `run.json` exists. A take counts as heard when the cache
/// holds a transcript for it written since this run began (an older one from an earlier run is
/// heard again quickly, but it is not this run's work yet).
pub fn progress(out: &Path) -> Option<Progress> {
    let run = out.join("run.json");
    let began = std::fs::metadata(&run).and_then(|m| m.modified()).ok()?;
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&run).ok()?).ok()?;
    let files: Vec<String> =
        v.get("files").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    let cached: Vec<(String, SystemTime)> = std::fs::read_dir(out.join("cache"))
        .map(|d| d.flatten().filter_map(|e| Some((e.file_name().to_string_lossy().into_owned(), e.metadata().ok()?.modified().ok()?))).collect())
        .unwrap_or_default();
    let heard = files
        .iter()
        .filter(|f| {
            let stem = Path::new(f).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            cached.iter().any(|(name, at)| name.starts_with(&format!("{stem}.")) && *at >= began)
        })
        .count();
    let done = std::fs::metadata(out.join("summary.json")).and_then(|m| m.modified()).is_ok_and(|at| at >= began);
    Some(Progress { heard, of: files.len(), done })
}

/// The card's words for a reading.
pub fn words(p: &Progress) -> Reading {
    if p.done {
        return Reading { line: tl!("done").to_string(), fraction: Some(1.0) };
    }
    if p.heard < p.of {
        // hearing the takes is most of the run; picking is the rest
        let f = p.heard as f32 / p.of.max(1) as f32 * 0.85;
        return Reading { line: tlf!("hearing take {n} of {of}", n = p.heard + 1, of = p.of), fraction: Some(f) };
    }
    Reading { line: tl!("picking the best reading of each line").to_string(), fraction: None }
}

static STOP: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

/// Hook, `menus::invoke_command`: `hyprcut.vocut.watch`.
pub fn command(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if id != filmcraft_engine::hyprcut_live::VOCUT_WATCH || !crate::hyprcut::enabled() {
        return None;
    }
    let out = match params.get("out").and_then(Value::as_str) {
        Some(o) => PathBuf::from(o),
        None => match app.session.path.as_deref().and_then(filmcraft_engine::hyprcut_record::film_box) {
            Some(b) => filmcraft_engine::hyprcut_box::box_subdir(&b, filmcraft_engine::hyprcut_box::Role::VoCut), // film folder
            None => return Some(Err(tl!("Save the film first, or name vocut's out folder").to_string())),
        },
    };
    Some(follow(ctx, out.clone()).map(|_| json!({"following": out.display().to_string()})))
}

fn follow(ctx: &egui::Context, out: PathBuf) -> Result<(), String> {
    let stop = Arc::new(AtomicBool::new(false));
    if let Ok(mut s) = STOP.lock()
        && let Some(old) = s.replace(stop.clone())
    {
        old.store(true, Ordering::Relaxed);
    }
    let shared: Arc<Mutex<Option<Progress>>> = Arc::new(Mutex::new(None));
    let (seen, wake, flag) = (shared.clone(), ctx.clone(), stop.clone());
    std::thread::Builder::new()
        .name("hyprcut-vocut-watch".into())
        .spawn(move || {
            let mut shown = false;
            while !flag.load(Ordering::Relaxed) {
                let p = progress(&out);
                let done = p.as_ref().is_some_and(|p| p.done);
                if let Ok(mut s) = seen.lock() {
                    *s = p.clone();
                }
                if p.is_some() && !shown {
                    shown = true;
                    let read_from = seen.clone();
                    let read = Box::new(move || match read_from.lock().ok().and_then(|g| g.clone()) {
                        Some(p) => words(&p),
                        None => Reading { line: tl!("starting").to_string(), fraction: None },
                    });
                    let stop_it = flag.clone();
                    hyprcut_work::begin(&wake, "vocut", tl!("Cutting the voice-over"), read, Some(Box::new(move || stop_it.store(true, Ordering::Relaxed))));
                }
                if done {
                    let of = p.map_or(0, |p| p.of);
                    hyprcut_work::end(&wake, "vocut", tl!("Cutting the voice-over"), &tlf!("The VO cut is done: {n} takes heard.", n = of));
                    return;
                }
                wake.request_repaint();
                std::thread::sleep(Duration::from_millis(700));
            }
            if shown {
                // Stop on the card only stops following; vocut itself runs in the agent's terminal
                hyprcut_work::end(&wake, "vocut", tl!("Cutting the voice-over"), tl!("No longer following the VO cut; it goes on in its terminal."));
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tokigami-vocut-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("cache")).unwrap();
        d
    }

    #[test]
    fn a_run_counts_the_takes_it_has_heard_and_ends_on_its_summary() {
        let out = dir("count");
        assert_eq!(progress(&out), None, "nothing before run.json");
        std::fs::write(out.join("run.json"), r#"{"files":["/t/take 1.wav","/t/take 2.wav","/t/take 3.wav"]}"#).unwrap();
        let p0 = progress(&out).unwrap();
        assert_eq!((p0.heard, p0.of, p0.done), (0, 3, false));
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(out.join("cache/take 1.abc.parakeet.json"), "{}").unwrap();
        std::fs::write(out.join("cache/take 10.abc.parakeet.json"), "{}").unwrap(); // not one of this run's takes
        let p1 = progress(&out).unwrap();
        assert!(p1.heard > p0.heard && p1.heard < p1.of, "{p1:?}");
        assert!(words(&p1).fraction.unwrap_or(0.0) > words(&p0).fraction.unwrap_or(0.0));
        std::fs::write(out.join("summary.json"), "{}").unwrap();
        assert!(progress(&out).unwrap().done);
    }
}
