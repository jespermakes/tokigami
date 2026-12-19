//! Hyprcut: Bring Online asks the drive on a worker (Jesper Makes fork, SP-06, 19 Dec 2026).
//!
//! `hyprcut.media.bringOnline` checks each offline item's file at its own path (size, fingerprint,
//! index) through `media.relink`. On a cold network drive that held the window. Here the command
//! runs first on a copy of the film on a worker
//! ([`filmcraft_engine::hyprcut_prefetch::prefetch_import`]), which keeps every answer the drive
//! gave; on a later frame the real command runs with those answers in hand
//! ([`filmcraft_engine::hyprcut_prefetch::replay`]), one undo step per item as before. An answer
//! that is missing falls back to the drive, so it is never wrong, only slower. A call answers
//! `deferred` at once; the status line says how it went.
//!
//! Hooks: `hyprcut_interchange::route` asks [`route`] first, `hyprcut_interchange::show` calls
//! [`tick`].

use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Mutex, PoisonError};

use filmcraft_engine::hyprcut_prefetch::{Film, Prefetched, prefetch_import, replay};
use filmcraft_project::{ItemId, MediaRef};
use serde_json::{Value, json};

use crate::FilmcraftApp;

const BRING: &str = "hyprcut.media.bringOnline";

struct Job {
    params: Value,
    /// The job a caller reads the answer from (`hyprcut.job.result`).
    job: u64,
    rx: Receiver<Prefetched>,
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);

/// The items a call names, or the Project selection, as the command takes them.
fn items(app: &FilmcraftApp, params: &Value) -> Vec<u64> {
    match params.get("items").and_then(Value::as_array) {
        Some(a) => a.iter().filter_map(Value::as_u64).collect(),
        None => app.session.state.project_selection.iter().map(|i| i.0).collect(),
    }
}

/// `hyprcut_interchange::route` hook: Bring Online from a menu or a call goes to the worker.
pub fn route(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if id != BRING || !crate::hyprcut::enabled() || cfg!(target_arch = "wasm32") {
        return None;
    }
    let mut slot = JOB.lock().unwrap_or_else(PoisonError::into_inner);
    if slot.is_some() {
        return Some(Err(tl!("Bring Online is still checking the drive").to_string()));
    }
    let list = items(app, params);
    // the same items when it runs for real, whatever the selection is by then
    let params = json!({"items": list});
    let paths: Vec<String> = list
        .iter()
        .filter_map(|i| app.session.project.item(ItemId(*i)))
        .filter_map(|it| it.as_media())
        .filter_map(|m| match &m.media {
            MediaRef::File { path } => app.session.media.follow(path).ok(),
            _ => None,
        })
        .collect();
    let (film, services) = (Film::of(&app.session), app.session.services.clone());
    let (tx, rx) = std::sync::mpsc::channel();
    let (asked, wake) = (params.clone(), ctx.clone());
    let spawned = std::thread::Builder::new().name("hyprcut-bring-online".into()).spawn(move || {
        let _ = tx.send(prefetch_import(services, film, BRING, &asked, &paths));
        wake.request_repaint();
    });
    if let Err(e) = spawned {
        return Some(Err(format!("Bring Online could not start: {e}")));
    }
    app.ui.status = tl!("Bring Online: checking the drive…").to_string();
    let job = filmcraft_engine::hyprcut_bg_job::start(BRING);
    *slot = Some(Job { params: params.clone(), job, rx });
    Some(Ok(json!({"deferred": true, "job": job, "items": list})))
}

/// Each frame (`hyprcut_interchange::show`): run the command once the drive has answered.
pub fn tick(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let mut slot = JOB.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(job) = slot.as_ref() else { return };
    let answers = match job.rx.try_recv() {
        Err(TryRecvError::Empty) => {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        Ok(a) => Some(a),
        Err(TryRecvError::Disconnected) => None,
    };
    let (params, id) = (job.params.clone(), job.job);
    *slot = None;
    drop(slot);
    let r = match &answers {
        Some(a) => replay(a, || app.session.execute(BRING, params)),
        // the worker died: the command asks the drive itself, as before
        None => app.session.execute(BRING, params),
    }
    .map_err(|e| e.to_string());
    filmcraft_engine::hyprcut_bg_job::finish(id, r.clone());
    app.ui.status = match r {
        Ok(v) => {
            let (on, off) = (v["online"].as_array().map_or(0, Vec::len), v["failed"].as_array().map_or(0, Vec::len));
            match (on, off) {
                (0, 0) => tl!("Bring Online: nothing was offline").to_string(),
                (n, 0) => tlf!("Brought online: {n}", n = n),
                (n, f) => tlf!("Brought online: {n}; still offline: {f} (Link Media… finds them elsewhere)", n = n, f = f),
            }
        }
        Err(e) => tlf!("Bring Online failed: {e}", e = e),
    };
}
