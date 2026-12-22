//! Hyprcut (Jesper Makes fork): media is imported into an open film without the window asking
//! the drive anything.
//!
//! An import opens each new file, reads its fingerprint and its index, and then asks the drive
//! about every media file of the film again (the missing-media scan). On a cold network drive
//! that froze the window for seconds. Here the import is asked ahead: a worker runs the same
//! command on a copy of the film ([`filmcraft_engine::hyprcut_prefetch::prefetch_import`]) and
//! keeps every answer the drive gave; on a later frame the real import runs on the UI thread with
//! those answers in hand ([`filmcraft_engine::hyprcut_prefetch::replay`]). An answer that is
//! missing (the film changed in between) falls back to the drive, so the import is never wrong,
//! only slower.
//!
//! Every way in is hooked: the control door (`engine.execute`, `ui.menu.invoke`), menus and
//! shortcuts (`menus::invoke_command`), drops from the file manager, Paste of files, the quick
//! import picker and the kit buttons. Imports run in the order they were asked for.
//!
//! **The gesture is kept** (improvement spec RE-01, our design notes on lost work, 18 Dec 2026). A
//! deferred import remembers the film it was asked in: if another film is open by the time the
//! drive has answered, nothing is imported and the status line says so (a control request gets
//! that as its error). A drop on the timeline places its files where it was dropped once they are
//! in ([`import_then`]), and the Media Browser's Import keeps the selection it was asked with.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, TryRecvError};

use filmcraft_engine::hyprcut_prefetch::{self, Film, Prefetched};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::control::ControlRequest;

/// What runs once the drive has answered: the caller's own code, again.
type Again = Box<dyn FnOnce(&mut FilmcraftApp, &egui::Context)>;

/// What runs instead when the film the import was asked in is no longer open: why, in words.
type Gone = Box<dyn FnOnce(&mut FilmcraftApp, String)>;

struct Job {
    rx: Receiver<Prefetched>,
    again: Again,
    gone: Gone,
    /// The film the import was asked in (`Session::document_epoch`).
    epoch: u64,
    files: usize,
}

thread_local! {
    /// Imports waiting for their worker, oldest first. Made and run on the UI thread only.
    static JOBS: RefCell<VecDeque<Job>> = const { RefCell::new(VecDeque::new()) };
    /// True while an import runs with its answers: the hooks let it through.
    static REPLAYING: Cell<bool> = const { Cell::new(false) };
    /// The answers of the import that ran last, while more wait: handed on to the next one.
    static LAST: RefCell<Option<Prefetched>> = const { RefCell::new(None) };
}

/// The window's context, for the worker to wake it when the answers are in.
static CTX: OnceLock<egui::Context> = OnceLock::new();

/// `HYPRCUT_IMPORT_AHEAD=off` imports on the UI thread as before (for a measurement, or a way
/// back if this ever goes wrong on his machine).
fn switched_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("HYPRCUT_IMPORT_AHEAD").map_or(true, |v| v != "off"))
}

/// Commands that import media, with the paths they import (what a dry run needs to know).
/// `None` for anything else, and for an import without paths (it opens a picker or a dialog).
/// The Media Browser's Import without paths imports its selection (`selection`).
fn import_paths(id: &str, params: &Value, selection: &[String]) -> Option<Vec<String>> {
    let list = |k: &str| params.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>());
    let one = || params.get("path").and_then(Value::as_str).map(|p| vec![p.to_string()]);
    let paths = match id {
        "file.import" => list("paths").or_else(one)?,
        "mediaBrowser.import" => list("paths").or_else(one).unwrap_or_else(|| selection.to_vec()),
        "edit.pasteMedia" | "hyprcut.kit.add" => list("paths")?,
        filmcraft_engine::hyprcut_import_window::SYNC => list("paths").or_else(one)?, // the quick import's sync
        _ => return None,
    };
    (!paths.is_empty()).then_some(paths)
}

/// The hook: true when `id` is an import that now waits for a worker, and `again` will run on
/// a later frame with the drive's answers. False when it should run now: the skin is off, this is
/// that later run, or `id` is not an import.
pub fn later(app: &FilmcraftApp, id: &str, params: &Value, again: impl FnOnce(&mut FilmcraftApp, &egui::Context) + 'static) -> bool {
    later_or(app, id, params, again, |app, why| app.ui.status = why)
}

/// [`later`], with `gone` run instead of `again` when another film is open by the time the
/// drive has answered (RE-01): nothing is imported then.
fn later_or(
    app: &FilmcraftApp,
    id: &str,
    params: &Value,
    again: impl FnOnce(&mut FilmcraftApp, &egui::Context) + 'static,
    gone: impl FnOnce(&mut FilmcraftApp, String) + 'static,
) -> bool {
    if !crate::hyprcut::enabled() || REPLAYING.get() || !switched_on() {
        return false;
    }
    let Some(paths) = import_paths(id, params, &app.session.browser.selection) else { return false };
    let (tx, rx) = std::sync::mpsc::channel();
    let film = Film::of(&app.session);
    let services = app.session.services.clone();
    let mut params = params.clone();
    if params.get("paths").is_none() && params.get("path").is_none() {
        params["paths"] = json!(paths); // the dry run has no Media Browser selection
    }
    let id = id.to_string();
    let paths_len = paths.len();
    let spawned = std::thread::Builder::new().name("hyprcut-import-ahead".into()).spawn(move || {
        let fetched = hyprcut_prefetch::prefetch_import(services, film, &id, &params, &paths);
        let _ = tx.send(fetched);
        if let Some(ctx) = CTX.get() {
            ctx.request_repaint();
        }
    });
    if spawned.is_err() {
        return false; // no thread: import the old way rather than not at all
    }
    let (epoch, files) = (app.session.document_epoch, paths_len);
    JOBS.with(|j| j.borrow_mut().push_back(Job { rx, again: Box::new(again), gone: Box::new(gone), epoch, files }));
    true
}

/// The Media Browser's Import without paths imports its selection: frozen here, when it is asked,
/// so the import that runs later takes those files and not what is selected by then (RE-01).
fn frozen(app: &FilmcraftApp, id: &str, params: &Value) -> Value {
    let mut p = params.clone();
    if id == "mediaBrowser.import"
        && p.get("paths").is_none()
        && p.get("path").is_none()
        && let Some(paths) = import_paths(id, params, &app.session.browser.selection)
        && let Some(o) = p.as_object_mut()
    {
        o.insert("paths".into(), json!(paths));
    }
    p
}

/// Whether the sequence a drop was made on (`seq`) is still the one open once its `n` files are
/// in; if not, the files stay in the bin and the status line says so (RE-01).
pub fn same_sequence(app: &mut FilmcraftApp, seq: Option<filmcraft_project::ItemId>, n: usize) -> bool {
    if app.session.state.active_sequence == seq {
        return true;
    }
    if n > 0 {
        app.ui.status = tlf!("{n} imported file(s) are in the bin, not on the timeline: another sequence was opened before they were read.", n = n);
    }
    false
}

/// Import `paths` into the bin as a drop does (`FilmcraftApp::import_paths`), then hand the new
/// items to `then`: now, or once the drive has answered, and only if the same film is still open
/// (RE-01: a drop on the timeline used to lose its place when the import waited for the drive).
pub fn import_then(
    app: &mut FilmcraftApp,
    ctx: &egui::Context,
    paths: Vec<String>,
    then: impl FnOnce(&mut FilmcraftApp, &egui::Context, Vec<filmcraft_project::ItemId>) + 'static,
) {
    let params = json!({"paths": paths, "bin": app.import_bin().0, "imageSequence": false});
    let again_paths = paths.clone();
    // `then` runs once, here or in the later run: it lives in a slot both can reach
    let slot = std::rc::Rc::new(Cell::new(Some(then)));
    let later_slot = slot.clone();
    let waits = later_or(
        app,
        "mediaBrowser.import",
        &params,
        move |app, ctx| {
            let items = app.import_paths(ctx, again_paths);
            if let Some(then) = later_slot.take() {
                then(app, ctx, items);
            }
        },
        |app, why| app.ui.status = why,
    );
    if waits {
        app.ui.status = waiting(app, "mediaBrowser.import", &params);
    } else if let Some(then) = slot.take() {
        let items = app.import_paths(ctx, paths);
        then(app, ctx, items);
    }
}

/// [`later`] for a caller that runs the command itself: `then` gets its result, now or later.
pub fn execute(app: &mut FilmcraftApp, id: &str, params: Value, then: impl FnOnce(&mut FilmcraftApp, Result<Value, String>) + 'static) {
    // `then` runs once, here or in the later run: it lives in a slot both can reach
    let slot = std::rc::Rc::new(Cell::new(Some(then)));
    let params = frozen(app, id, &params);
    let (cmd, p, later_slot, gone_slot) = (id.to_string(), params.clone(), slot.clone(), slot.clone());
    let again = move |app: &mut FilmcraftApp, _: &egui::Context| {
        let r = app.session.execute(&cmd, p).map_err(|e| e.to_string());
        if let Some(then) = later_slot.take() {
            then(app, r);
        }
    };
    let gone = move |app: &mut FilmcraftApp, why: String| {
        app.ui.status = why.clone();
        if let Some(then) = gone_slot.take() {
            then(app, Err(why));
        }
    };
    let waits = later_or(app, id, &params, again, gone);
    if waits {
        app.ui.status = waiting(app, id, &params);
    } else if let Some(then) = slot.take() {
        let r = app.session.execute(id, params).map_err(|e| e.to_string());
        then(app, r);
    }
}

/// `menus::invoke_command`: an import from a menu, a shortcut or `ui.menu.invoke` answers at once
/// that it is under way; the import itself, and what it says, come when the drive has answered.
pub fn defer(app: &mut FilmcraftApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    let params = &frozen(app, id, params);
    let (cmd, p) = (id.to_string(), params.clone());
    let waits = later(app, id, params, move |app, ctx| {
        let r = crate::menus::invoke_command(app, ctx, &cmd, p);
        app.ui.status = said(&r);
    });
    waits.then(|| {
        app.ui.status = waiting(app, id, params);
        Ok(json!({"deferred": true}))
    })
}

/// The control door (`app/control.rs`): an import over `engine.execute` or `ui.menu.invoke`
/// answers when it is done, with the import's own result, as it did before. A folder sync
/// answers at once with `{"running": true, "job"}`; its result comes from `hyprcut.job.result`.
pub fn from_control(app: &mut FilmcraftApp, req: &ControlRequest) -> bool {
    if !matches!(req.method.as_str(), "engine.execute" | "ui.menu.invoke") {
        return false;
    }
    let p = &req.params;
    let Some(id) = p.get("command").or(p.get("id")).and_then(Value::as_str) else { return false };
    let params = frozen(app, id, &p.get("params").cloned().unwrap_or(json!({})));
    let (engine, reply, again_id, again_params) = (req.method == "engine.execute", req.reply.clone(), id.to_string(), params.clone());
    // a sync can walk thousands of files: its call answers at once with a job, and the end goes
    // to `hyprcut.job.result`, as the other long control calls do
    let job: Rc<Cell<Option<u64>>> = Rc::default();
    let (gone_job, again_job) = (job.clone(), job.clone());
    let gone_reply = req.reply.clone();
    let gone = move |app: &mut FilmcraftApp, why: String| {
        app.ui.status = why.clone();
        match gone_job.get() {
            Some(j) => filmcraft_engine::hyprcut_bg_job::finish(j, Err(why)),
            None => drop(gone_reply.send(craft::automation::control::result_reply(Err(why)))),
        }
    };
    let waits = later_or(
        app,
        id,
        &params,
        move |app, ctx| {
            // as `control::handle` runs it, once the drive has answered
            let invoke = if engine { crate::menus::invoke_command } else { crate::menus::invoke };
            app.engine_call = engine;
            let r = invoke(app, ctx, &again_id, again_params.clone()).map(|v| crate::hyprcut_export::annotate(app, &again_id, &again_params, v));
            app.engine_call = false;
            match again_job.get() {
                Some(j) => filmcraft_engine::hyprcut_bg_job::finish(j, r),
                None => drop(reply.send(craft::automation::control::result_reply(r))),
            }
        },
        gone,
    );
    if waits {
        app.ui.status = waiting(app, id, &params);
        if id == filmcraft_engine::hyprcut_import_window::SYNC {
            let j = filmcraft_engine::hyprcut_bg_job::start(filmcraft_engine::hyprcut_import_window::SYNC);
            job.set(Some(j));
            let _ = req.reply.send(craft::automation::control::result_reply(Ok(json!({"running": true, "job": j}))));
        }
    }
    waits
}

/// Per frame (`hyprcut_brand::tick`): run every import whose answers are in, in the order asked.
pub fn poll(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let _ = CTX.set(ctx.clone());
    loop {
        let ready = JOBS.with(|j| {
            let mut jobs = j.borrow_mut();
            let r = jobs.front().map(|job| job.rx.try_recv());
            match r {
                Some(Ok(fetched)) => jobs.pop_front().map(|job| (Some(fetched), job)),
                // the worker died: run the import the old way rather than lose it
                Some(Err(TryRecvError::Disconnected)) => jobs.pop_front().map(|job| (None, job)),
                Some(Err(TryRecvError::Empty)) | None => None,
            }
        });
        let Some((fetched, job)) = ready else { break };
        if job.epoch != app.session.document_epoch {
            // RE-01: asked in another film; never into this one
            let why = if job.files == 1 {
                tl!("1 file was not imported: another film was opened while it was being read. Import it again in this film if you want it here.").to_string()
            } else {
                tlf!(
                    "{n} files were not imported: another film was opened while they were being read. Import them again in this film if you want them here.",
                    n = job.files
                )
            };
            (job.gone)(app, why);
            continue;
        }
        let again = job.again;
        REPLAYING.set(true);
        match fetched {
            Some(f) => {
                LAST.with(|l| l.borrow().as_ref().map(|earlier| f.carry(earlier)));
                hyprcut_prefetch::replay(&f, || again(app, ctx));
                LAST.with(|l| *l.borrow_mut() = Some(f));
            }
            None => again(app, ctx),
        }
        REPLAYING.set(false);
    }
    if JOBS.with(|j| j.borrow().is_empty()) {
        LAST.with(|l| *l.borrow_mut() = None);
    } else {
        // the worker wakes the window; this is the net under it
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

/// How many imports wait for the drive (`perf.stats`, under `hyprcut`).
pub fn waiting_count() -> usize {
    JOBS.with(|j| j.borrow().len())
}

fn waiting(app: &FilmcraftApp, id: &str, params: &Value) -> String {
    let n = import_paths(id, params, &app.session.browser.selection).map_or(0, |p| p.len());
    if n == 1 { tl!("Importing 1 file…").to_string() } else { tlf!("Importing {n} files…", n = n) }
}

/// The status line after an import: its errors, or that it is done.
fn said(r: &Result<Value, String>) -> String {
    match r {
        Err(e) => e.clone(),
        Ok(v) => match v.get("errors").and_then(Value::as_array).filter(|e| !e.is_empty()) {
            Some(errs) => errs.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("; "),
            None => {
                let n = v.get("items").and_then(Value::as_array).map_or(0, Vec::len);
                tlf!("Imported {n} item(s)", n = n)
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_imports_with_paths_wait_for_the_drive() {
        let sel = ["/mnt/b.mov".to_string()];
        assert!(import_paths("file.import", &json!({"paths": ["/mnt/a.mp4"]}), &[]).is_some());
        assert!(import_paths("file.import", &json!({}), &sel).is_none(), "no paths: the picker opens instead");
        assert_eq!(import_paths("mediaBrowser.import", &json!({}), &sel), Some(sel.to_vec()), "the Media Browser imports its selection");
        assert!(import_paths("edit.pasteMedia", &json!({"paths": []}), &[]).is_none());
        assert!(import_paths("timeline.place", &json!({"item": 3}), &[]).is_none());
    }
}
