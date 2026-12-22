// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: every save of a film writes on a worker (Jesper Makes fork, 18 Dec 2026, SAVE-1 and
//! SAVE-2; 19 Dec 2026, SP-01 and RE-10).
//!
//! On a cold network drive the write of a film (temp file, fsync, rename, fsync of the folder)
//! held the window for seconds, and on a big film the encode and the deep copy of the project
//! before it held it for tens of milliseconds more. Here the window hands the worker a [`Job`]:
//! the project's `Arc` (no copy), the media pool's `Arc` and the view, which cost nothing to
//! take. The worker makes the stored copy (media paths relative to the film), encodes it, lays a
//! `.tokigami` out ([`crate::hyprcut_format::film_bytes`], whose lean writer proves itself by
//! reading back what it wrote), writes the schema backup when one is due, keeps the version it
//! replaces ([`previous_path`]), writes the film, and only then the view side file
//! ([`crate::hyprcut_view`]), bound to the film it just wrote. Three kinds ([`Kind`]):
//!
//! - **Save** over the open film. Its destination is resolved when the job starts, not when it is
//!   asked for: a Save asked while a Save As runs goes to the film's new file once that landed,
//!   and to the old one if it failed (RE-10).
//! - **Save As** to another film. The new path, the title, the recent files and the saved revision
//!   are adopted only once the write has landed, and only if the same film is still open. A
//!   failed write keeps the old path (and the old name, which Save As changes first) and says so
//!   ([`Outcome::Failed`]).
//! - **Save a Copy**: nothing about the open film changes, on success or failure. A copy over the
//!   open film's own file is refused (`commands.rs`, RE-10).
//!
//! **Who waits.** A save the window started ([`on_worker`]: a key, a menu, a button, a file
//! dialog, the save prompt) answers at once (`"saving": true`); the window shows the outcome when
//! [`poll`] hands it over. Every other save (the control channel, an agent, the command line, a
//! test) goes through the same worker and waits for it, so its answer still means "written",
//! and the UI thread itself never touches the drive. Folder projects, the web build and
//! `HYPRCUT_SKIN=off` keep the stock synchronous path (`commands.rs`, [`takes`]).
//!
//! The project counts as saved at the revision that was handed over, not the one current when the
//! write lands: an edit made during the write stays unsaved. Writes run one at a time, in the
//! order they were asked for; a Save that waits behind another Save of the same film is replaced
//! by the newer one.
//!
//! **One lock per path.** Every write of a film (this worker, the stock path, and Auto Save when
//! it also saves the project) goes through [`write_now`], [`write_newest`] or [`autosave_write`],
//! which hold a lock for that path, so two writers never write one file at once. Revisions only
//! grow within a session, so the lock also remembers the newest revision written to each path: a
//! window save or Auto Save older than what is already on the drive is skipped (Auto Save also
//! skips the same revision, so a save the person made keeps the view it wrote), and the newest
//! state always wins whatever order the threads reach the lock in. A save that waits always
//! writes (it is the newest by the time it runs: everything before it landed first). The
//! newest-wins rule assumes one session writes a given path, as in the app.
//!
//! All worker state is per UI thread (the thread that runs the session's commands). Hooks:
//! `commands.rs::write_project` calls [`takes`], [`job`] and [`save`]; `autosave.rs::auto_save`
//! calls [`autosave_write`]; `file.revert` calls [`wait`].

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use filmcraft_project::{Project, ProjectView};
use serde_json::{Value, json};

use crate::{EngineError, Result, Services, Session};

/// Which save a write is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// File > Save over the open film.
    Save,
    /// File > Save As: the open film moves to the new path once it is written.
    SaveAs,
    /// File > Save a Copy: the open film stays where it is.
    Copy,
}

impl Kind {
    /// The command id the person used.
    pub fn command(self) -> &'static str {
        match self {
            Kind::Save => "file.save",
            Kind::SaveAs => "file.saveAs",
            Kind::Copy => "file.saveCopy",
        }
    }
}

/// What became of a save that went to the worker, for the window to show.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// The file at `path` now holds the project as it was at `revision` (or newer: `superseded`,
    /// another writer had already put a newer state there).
    Saved { kind: Kind, path: String, revision: u64, ms: f64, superseded: bool },
    /// Nothing was written over `path`: the old file is as it was, the open film keeps its path and
    /// stays unsaved.
    Failed { kind: Kind, path: String, error: String },
}

/// A Save As renames the project after its new file before the hand-over; a failed write gives
/// the old name back.
pub(crate) struct Rename {
    pub(crate) from: (String, String),
    pub(crate) to: String,
}

/// One save, as the window hands it over: nothing in it took a copy of the film.
pub(crate) struct Job {
    id: u64,
    kind: Kind,
    /// `None`: the open film, wherever it is when the job starts (RE-10).
    dest: Option<String>,
    /// Where the open film was when the save was asked for: a Save whose film was closed since
    /// goes there.
    asked_path: Option<String>,
    project: Arc<Project>,
    media: Arc<crate::MediaPool>,
    view: ProjectView,
    revision: u64,
    epoch: u64,
    rename: Option<Rename>,
    /// The name (project, root bin) the written copy takes in place of the one handed over: a
    /// Save queued behind a Save As that failed goes out with the name that Save As gave back.
    name: Option<(String, String)>,
    /// A control call waits for this job's answer ([`held`]): no later Save replaces it.
    held: bool,
    /// Refuse when a file is already at the destination ([`keeping`]): asked by the worker.
    keep: bool,
}

/// What the worker needs to write one film, resolved on the UI thread when the job starts.
struct Ready {
    path: String,
    project: Arc<Project>,
    media: Arc<crate::MediaPool>,
    view: ProjectView,
    name: Option<(String, String)>,
    plan: crate::hyprcut_view::Plan,
    /// The schema backup due before this write: its path and the schema of the original.
    backup: Option<(String, u32)>,
    lean: bool,
    revision: u64,
    when: When,
    services: Arc<dyn Services>,
    keep: bool,
}

/// What a write did: `wrote` false when a newer state was already there.
struct Written {
    wrote: bool,
    bytes: usize,
    backup: Option<String>,
}

/// The write the worker is doing now.
struct Flight {
    landed: Landed,
    started: web_time::Instant,
    rx: Receiver<std::result::Result<Written, String>>,
    worker: Option<std::thread::JoinHandle<()>>,
}

type Waker = Arc<dyn Fn() + Send + Sync>;

/// What a save that waits gets back: the command's answer.
type Answer = std::result::Result<Value, String>;

thread_local! {
    /// Set while the window runs a save the person started ([`on_worker`]).
    static ASKED: Cell<bool> = const { Cell::new(false) };
    /// The write in progress.
    static FLIGHT: RefCell<Option<Flight>> = const { RefCell::new(None) };
    /// The writes asked for while [`FLIGHT`] runs, oldest first.
    static QUEUE: RefCell<VecDeque<Job>> = const { RefCell::new(VecDeque::new()) };
    /// What finished since the window last asked ([`poll`]).
    static DONE: RefCell<Vec<Outcome>> = const { RefCell::new(Vec::new()) };
    /// Wakes the window when a write lands, so the outcome shows without waiting for input.
    static WAKER: RefCell<Option<Waker>> = const { RefCell::new(None) };
    /// The save that waits for its own answer ([`save`]), and that answer once it landed.
    static WAITING: RefCell<Option<(u64, Option<Answer>)>> = const { RefCell::new(None) };
    /// Set while a control call's save runs that answers once it landed ([`held`]).
    static HOLD: Cell<bool> = const { Cell::new(false) };
    /// The held saves, by job id, and each one's answer once it landed ([`take_held`]).
    static HELD: RefCell<HashMap<u64, Option<Answer>>> = RefCell::new(HashMap::new());
    /// Set while a save runs that must not replace a file already there ([`keeping`]).
    static KEEP: Cell<bool> = const { Cell::new(false) };
    /// Job ids, so a save that waits finds its own answer.
    static NEXT_ID: Cell<u64> = const { Cell::new(1) };
}

/// Run `f` (the window's `file.save`, `file.saveAs` or `file.saveCopy`) with the worker allowed to
/// answer before the write lands. Only the window calls this, and only for a save the person
/// started from a key, a menu, a button, a file dialog or the save prompt.
pub fn on_worker<T>(f: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ASKED.set(false);
        }
    }
    ASKED.set(true);
    let _reset = Reset;
    f()
}

/// Run `f` (a control call's `file.save`, `file.saveAs`, `file.saveCopy` or Save a FilmCraft Copy)
/// with its answer held: the save goes to the worker behind everything asked before it and answers
/// at once with `"held": <job>`; the answer the call would have waited for comes from
/// [`take_held`] once the write landed. The window keeps drawing meanwhile (the control save held
/// the frame 222 ms on the door film, our design notes on opening speed (SP-02), 19 Dec 2026).
pub fn held<T>(f: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            HOLD.set(false);
        }
    }
    HOLD.set(true);
    let _reset = Reset;
    f()
}

/// Run `f` (Save a FilmCraft Copy with no path) so that its save refuses when a file is already at
/// the destination. The worker asks the drive, not the UI thread (`hyprcut_filmcraft_copy` asked
/// `file_size` on the UI thread before).
pub(crate) fn keeping<T>(keep: bool, f: impl FnOnce() -> T) -> T {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            KEEP.set(self.0);
        }
    }
    let _reset = Reset(KEEP.replace(keep));
    f()
}

/// The words a save that kept an existing file refuses with.
pub(crate) const EXISTS: &str = "a file with this name already exists (pass \"replace\": true, or a path)";

/// The answer of the held save `job`, once its write landed (given once).
pub fn take_held(job: u64) -> Option<Answer> {
    HELD.with(|h| {
        let mut h = h.borrow_mut();
        if h.get(&job).is_some_and(Option::is_some) { h.remove(&job).flatten() } else { None }
    })
}

/// How the window is woken when a write lands (it repaints and calls [`poll`]).
pub fn set_waker(wake: impl Fn() + Send + Sync + 'static) {
    WAKER.with(|w| *w.borrow_mut() = Some(Arc::new(wake)));
}

/// True while a write runs or waits on this thread.
pub fn busy() -> bool {
    FLIGHT.with(|f| f.borrow().is_some()) || QUEUE.with(|q| !q.borrow().is_empty())
}

/// Where the open film is moving: the newest Save As of it still writing or waiting.
pub fn moving_to(s: &Session) -> Option<String> {
    let film = |kind: Kind, epoch: u64| kind == Kind::SaveAs && epoch == s.document_epoch;
    let queued = QUEUE.with(|q| q.borrow().iter().rev().find(|j| film(j.kind, j.epoch)).and_then(|j| j.dest.clone()));
    queued.or_else(|| FLIGHT.with(|f| f.borrow().as_ref().filter(|f| film(f.landed.kind, f.landed.epoch)).map(|f| f.landed.path.clone())))
}

/// The file being written now, if any.
pub fn writing() -> Option<String> {
    FLIGHT.with(|f| f.borrow().as_ref().map(|f| f.landed.path.clone()))
}

/// Whether two spellings of a film's path name the same file, compared by their words only, as
/// the working folder makes them absolute: the drive is never asked (it may be cold, and this
/// runs on the UI thread). `/a/./b` and `/a//b` match `/a/b`; `/a/x/../b`, a link and its target do not (that needs the drive).
pub fn same_path(a: &str, b: &str) -> bool {
    let words = |p: &str| std::path::absolute(p).unwrap_or_else(|_| std::path::PathBuf::from(p));
    let (a, b) = (words(a), words(b));
    let normal = |p: &std::path::Path| p.components().filter(|c| *c != std::path::Component::CurDir).map(|c| c.as_os_str().to_owned()).collect::<Vec<_>>();
    normal(&a) == normal(&b)
}

/// Whether a save of the film at `path` goes through the worker: a film file (`.tokigami` or
/// `.fcproj`), not a project folder, with the fork's skin on, off the web.
pub(crate) fn takes(s: &Session, path: &str) -> bool {
    if cfg!(target_arch = "wasm32") || !crate::hyprcut_export::on() {
        return false;
    }
    #[cfg(not(target_arch = "wasm32"))]
    if s.folder.is_some() || crate::folder_edit::is_manifest(path) {
        return false;
    }
    crate::hyprcut_format::is_film(path)
}

/// The save `write_project` asks for, as a job: `dest` `None` is the open film wherever it is
/// when the job starts; `adopt` Save or Save As (the film takes the path), else Save a Copy;
/// `renamed_from` the name Save As replaced.
pub(crate) fn job(s: &Session, dest: Option<&str>, adopt: bool, renamed_from: Option<(String, String)>) -> Job {
    let open = moving_to(s).or_else(|| s.path.clone());
    let kind = match (adopt, dest) {
        (false, _) => Kind::Copy,
        (true, None) => Kind::Save,
        (true, Some(d)) if renamed_from.is_none() && open.as_deref() == Some(d) && moving_to(s).is_none() => Kind::Save,
        (true, Some(_)) => Kind::SaveAs,
    };
    let id = NEXT_ID.with(|n| n.replace(n.get() + 1));
    Job {
        id,
        kind,
        dest: dest.map(str::to_string),
        asked_path: open,
        project: s.project.clone(),
        media: s.media.clone(),
        view: s.project_view(),
        revision: s.revision,
        epoch: s.document_epoch,
        rename: renamed_from.map(|from| Rename { from, to: s.project.name.clone() }),
        name: None,
        held: false,
        keep: KEEP.get(),
    }
}

/// Save `job`. From the window ([`on_worker`]) it answers at once with `"saving": true`; any other
/// caller waits until the write landed (on the worker all the same) and gets its answer.
pub(crate) fn save(s: &mut Session, job: Job) -> Result<Value> {
    let asked = ASKED.replace(false);
    let hold = HOLD.replace(false);
    let (id, kind, revision) = (job.id, job.kind, job.revision);
    if hold && !asked {
        // behind everything asked before it, as a save that waits; the window draws on
        let path = job.dest.clone().or_else(|| job.asked_path.clone()).unwrap_or_default();
        HELD.with(|h| h.borrow_mut().insert(id, None));
        let job = Job { held: true, ..job };
        if busy() {
            enqueue(job);
        } else {
            begin(s, job, When::NotOlder);
        }
        return Ok(json!({"path": path, "saving": true, "held": id, "revision": revision, "kind": kind.command()}));
    }
    if asked {
        let path = job.dest.clone().or_else(|| job.asked_path.clone()).unwrap_or_default();
        let queued = busy();
        if queued {
            enqueue(job);
        } else {
            begin(s, job, When::NotOlder);
        }
        return Ok(json!({"path": path, "saving": true, "queued": queued, "revision": revision, "kind": kind.command()}));
    }
    // everything asked before this lands first: it is the newest by the time it writes
    wait(s);
    WAITING.with(|w| *w.borrow_mut() = Some((id, None)));
    begin(s, job, When::Always);
    wait(s);
    let answer = WAITING.with(|w| w.borrow_mut().take()).and_then(|(_, a)| a);
    answer.unwrap_or_else(|| Err("the save stopped before it finished".into())).map_err(EngineError::Other)
}

/// A Save over the open film replaces a Save of the same film that still waits; everything else
/// waits its turn.
fn enqueue(job: Job) {
    QUEUE.with(|q| {
        let mut q = q.borrow_mut();
        if job.kind == Kind::Save
            && let Some(last) = q.back_mut()
            && last.kind == Kind::Save
            && !last.held
            && last.dest == job.dest
            && last.epoch == job.epoch
        {
            *last = job;
        } else {
            q.push_back(job);
        }
    });
}

/// Resolve `job`'s destination now, on the UI thread, and start its write on a worker (or here,
/// when no thread can be made). A Save with no film to go to fails at once.
fn begin(s: &mut Session, job: Job, when: When) {
    let same_film = s.document_epoch == job.epoch;
    let path = job.dest.clone().or_else(|| if same_film { s.path.clone() } else { job.asked_path.clone() });
    let mut landed =
        Landed { id: job.id, kind: job.kind, path: path.clone().unwrap_or_default(), revision: job.revision, epoch: job.epoch, rename: job.rename, ms: 0.0 };
    let Some(path) = path else {
        return finish(s, landed, Err("the film has no file yet: use Save As".into()));
    };
    if !takes(s, &path) && !crate::hyprcut_format::is_film(&path) {
        return finish(s, landed, Err(format!("{path}: not a film file (.tokigami or .fcproj)")));
    }
    // the first save over a film upgraded from an older schema keeps the original first
    let backup = (job.kind != Kind::Copy && same_film && s.path.as_deref() == Some(path.as_str()) && s.loaded_schema < filmcraft_format::SCHEMA_VERSION)
        .then(|| (crate::commands::schema_backup_path(&path, s.loaded_schema), s.loaded_schema));
    let ready = Ready {
        plan: crate::hyprcut_view::plan(s, &path),
        path,
        project: job.project,
        media: job.media,
        view: job.view,
        name: job.name,
        backup,
        lean: crate::hyprcut_format::lean(), // asked here: a test's choice lives on this thread
        revision: job.revision,
        when,
        services: s.services.clone(),
        keep: job.keep,
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let waker = WAKER.with(|w| w.borrow().clone());
    let started = web_time::Instant::now();
    let slot = Arc::new(Mutex::new(Some(ready)));
    let for_worker = slot.clone();
    let spawned = std::thread::Builder::new().name("hyprcut-save".into()).spawn(move || {
        let ready = for_worker.lock().unwrap_or_else(|e| e.into_inner()).take();
        let _ = tx.send(ready.as_ref().map_or_else(|| Err("the save could not start".into()), run));
        if let Some(wake) = waker {
            wake();
        }
    });
    match spawned {
        Ok(worker) => FLIGHT.with(|f| *f.borrow_mut() = Some(Flight { landed, started, rx, worker: Some(worker) })),
        Err(_) => {
            // no thread to write on: write it here rather than lose it
            let ready = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
            let r = ready.as_ref().map_or_else(|| Err("the save could not start".into()), run);
            landed.ms = ms_since(started);
            finish(s, landed, r);
        }
    }
}

/// The worker's part of a save: the stored copy, the encode, the layout, the size check, the
/// schema backup, the film (keeping the version it replaces), then the view, bound to that film.
fn run(r: &Ready) -> std::result::Result<Written, String> {
    let path = r.path.as_str();
    let fail = |e: &dyn std::fmt::Display| format!("{path}: {e}");
    if r.keep && r.services.file_size(path).is_ok() {
        return Err(fail(&EXISTS));
    }
    // media paths are stored relative to the film when they can be (#3067)
    let mut stored = crate::doc_path::project_for_document(&r.project, Some(path), |p| r.media.follow(p));
    if let Some((name, root)) = &r.name {
        let p = stored.to_mut();
        p.name.clone_from(name);
        p.root.name.clone_from(root);
    }
    // the view goes beside the film only where its folder can be made; else it stays inside
    let side = match &r.plan {
        crate::hyprcut_view::Plan::Side(data) => match crate::hyprcut_view::prepare(data) {
            Ok(()) => Some(data),
            Err(e) => {
                log::warn!("{path}: could not keep the view beside the film in {} ({e}); it stays in the film", data.display());
                None
            }
        },
        _ => None,
    };
    let inside = match &r.plan {
        crate::hyprcut_view::Plan::Inside => Some(&r.view),
        crate::hyprcut_view::Plan::Out => None,
        crate::hyprcut_view::Plan::Side(_) => side.is_none().then_some(&r.view),
    };
    let compact = filmcraft_format::encode_with_view(&stored, inside, false);
    drop(stored);
    let film = crate::hyprcut_format::film_bytes_when(r.lean, path, &compact).unwrap_or(compact); // a .tokigami: lean (read back), or laid out
    // RE-17 (A12): a film the reader would refuse is not written over the one that opens
    if film.len() as u64 > filmcraft_format::MAX_PROJECT_BYTES {
        return Err(fail(&format!(
            "not saved: the film would be {} MB, over the {} MB a film may be to open again",
            film.len() >> 20,
            filmcraft_format::MAX_PROJECT_BYTES >> 20
        )));
    }
    let backup = match &r.backup {
        Some((b, schema)) => keep_schema_original(&*r.services, path, b, *schema)?,
        None => None,
    };
    let wrote = locked(path, r.revision, r.when, &film, || r.services.write_file(path, &film)).map_err(|e| fail(&e))?;
    if wrote && let Some(data) = side {
        // after the film, bound to it: a failed film write leaves the old view where it was
        if let Err(e) = crate::hyprcut_view::write(data, path, &r.view) {
            log::warn!("{path}: the film is saved, its view was not kept in {} ({e})", data.display());
        }
    }
    Ok(Written { wrote, bytes: film.len(), backup })
}

/// RE-12: the first save over a film upgraded from schema `schema` keeps the original at `backup`
/// first. An original that is there but cannot be read refuses the save; only a missing one
/// has nothing to keep. `Ok(Some(backup))` when it was written now.
fn keep_schema_original(services: &dyn Services, path: &str, backup: &str, schema: u32) -> std::result::Result<Option<String>, String> {
    if services.file_size(backup).is_ok() {
        return Ok(None);
    }
    match services.read_file_bounded(path, filmcraft_format::MAX_PROJECT_BYTES) {
        Ok(old) => services.write_file(backup, &old).map(|()| Some(backup.to_string())).map_err(|e| format!("{backup}: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{path}: not saved, the schema v{schema} original could not be kept as {backup}: {e}")),
    }
}

/// Per frame on the UI thread: finish the write that landed, start the one that waits, and hand
/// over what finished since the last call.
pub fn poll(s: &mut Session) -> Vec<Outcome> {
    step(s, false);
    DONE.with(|d| std::mem::take(&mut *d.borrow_mut()))
}

/// Block until every write that runs or waits has landed (a save that waits, Revert, quitting).
/// What finished stays for the next [`poll`].
pub fn wait(s: &mut Session) {
    while busy() {
        step(s, true);
    }
}

/// Finish the flight if it landed (or, `block`, once it lands), then start the next write.
fn step(s: &mut Session, block: bool) {
    let landed = FLIGHT.with(|f| {
        let mut f = f.borrow_mut();
        let stopped = |flight: &Flight| Err(format!("{}: the save stopped before it finished", flight.landed.path));
        let r = match f.as_ref() {
            Some(flight) if block => Some(flight.rx.recv().unwrap_or_else(|_| stopped(flight))),
            Some(flight) => match flight.rx.try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(stopped(flight)),
            },
            None => None,
        };
        r.and_then(|r| f.take().map(|flight| (flight, r)))
    });
    if let Some((mut flight, r)) = landed {
        if let Some(worker) = flight.worker.take() {
            let _ = worker.join(); // it sent its answer: it is ending
        }
        flight.landed.ms = ms_since(flight.started);
        finish(s, flight.landed, r);
    }
    while FLIGHT.with(|f| f.borrow().is_none())
        && let Some(next) = QUEUE.with(|q| q.borrow_mut().pop_front())
    {
        begin(s, next, When::NotOlder);
    }
}

fn ms_since(t0: web_time::Instant) -> f64 {
    t0.elapsed().as_secs_f64() * 1000.0
}

/// A write that runs or landed: which job and save, which file, the revision and document it
/// holds, how long it took.
struct Landed {
    id: u64,
    kind: Kind,
    path: String,
    revision: u64,
    epoch: u64,
    rename: Option<Rename>,
    ms: f64,
}

/// A write landed with `r` (`wrote` false: a newer state was already there). The open film takes
/// what the write means only when it is still the same document. A save that waits gets its
/// answer; the window gets the outcome.
fn finish(s: &mut Session, w: Landed, r: std::result::Result<Written, String>) {
    let same_film = s.document_epoch == w.epoch;
    let answer: Answer = match &r {
        Ok(done) => Ok(json!({"path": w.path, "bytes": done.bytes, "ms": w.ms, "backup": done.backup, "superseded": !done.wrote})),
        Err(e) => Err(e.clone()),
    };
    let outcome = match r {
        Ok(done) => {
            if same_film {
                match w.kind {
                    Kind::Save if s.path.as_deref() == Some(w.path.as_str()) => {
                        s.loaded_schema = filmcraft_format::SCHEMA_VERSION; // any backup due was kept
                        if w.revision > s.saved_revision && w.revision <= s.revision {
                            s.saved_revision = w.revision;
                            s.note_recent_project();
                            s.sync_persistence();
                        }
                    }
                    Kind::Save => {}
                    Kind::SaveAs => adopt(s, &w.path, w.revision),
                    Kind::Copy => {}
                }
            }
            Outcome::Saved { kind: w.kind, path: w.path, revision: w.revision, ms: w.ms, superseded: !done.wrote }
        }
        Err(error) => {
            // nothing was saved: a Save As gives the film its old name back, unless something
            // renamed it since
            if same_film && let Some(rename) = w.rename {
                // a Save of this film waiting behind it was handed the new name: it gets the old one
                QUEUE.with(|q| {
                    for job in q.borrow_mut().iter_mut().filter(|j| j.epoch == w.epoch && j.project.name == rename.to) {
                        job.name = Some(rename.from.clone());
                    }
                });
                if s.project.name == rename.to {
                    let p = Arc::make_mut(&mut s.project);
                    p.name = rename.from.0;
                    p.root.name = rename.from.1;
                }
            }
            Outcome::Failed { kind: w.kind, path: w.path, error }
        }
    };
    let answer = HELD.with(|h| match h.borrow_mut().get_mut(&w.id) {
        Some(slot) => {
            *slot = Some(answer);
            None
        }
        None => Some(answer),
    });
    let waited = answer.is_none()
        || WAITING.with(|wt| match wt.borrow_mut().as_mut() {
            Some((id, slot)) if *id == w.id => {
                *slot = answer;
                true
            }
            _ => false,
        });
    if !waited {
        DONE.with(|d| d.borrow_mut().push(outcome));
    }
}

/// A Save As landed: the open film is now the file at `path`, saved at `revision`.
fn adopt(s: &mut Session, path: &str, revision: u64) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        s.folder = None;
    }
    s.path = Some(path.to_string());
    s.previews_follow_path();
    s.note_recent_project();
    s.saved_revision = revision.min(s.revision);
    s.loaded_schema = filmcraft_format::SCHEMA_VERSION;
    s.sync_persistence();
}

/// Run `f` on a short-lived thread and wait for it: for the few drive calls a command must make
/// before it can answer (`file.newProject`'s checks and write, the snapshot of a replaced film),
/// so the UI thread itself never touches the drive. With the skin off, on the web or with no
/// thread to be had, `f` runs here. A panic in `f` goes on here.
pub(crate) fn off_thread<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    if cfg!(target_arch = "wasm32") || !crate::hyprcut_export::on() {
        return f();
    }
    let slot = Mutex::new(Some(f));
    let take = || slot.lock().unwrap_or_else(|e| e.into_inner()).take();
    let ran = std::thread::scope(|scope| {
        let h = std::thread::Builder::new().name("hyprcut-io".into()).spawn_scoped(scope, || take().map(|f| f())).ok()?;
        h.join().unwrap_or_else(|p| std::panic::resume_unwind(p))
    });
    match ran {
        Some(t) => t,
        // no thread: `f` is still in the slot (a thread that ran took it and answered)
        None => match take() {
            Some(f) => f(),
            None => std::panic::resume_unwind(Box::new("off_thread: the work was taken and gave no answer")),
        },
    }
}

// ---------------------------------------------------------------- one lock per path

/// The newest revision written to a path, behind that path's lock.
type PathLock = Arc<Mutex<Option<u64>>>;

/// The lock for `path`, made on first use. The map only grows by one entry per film saved in
/// this process.
fn path_lock(path: &str) -> PathLock {
    static PATHS: OnceLock<Mutex<HashMap<String, PathLock>>> = OnceLock::new();
    let mut paths = PATHS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    paths.entry(path.to_string()).or_default().clone()
}

/// Hold `path`'s lock (no other film write of `path` runs until the guard drops).
fn hold(lock: &PathLock) -> MutexGuard<'_, Option<u64>> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

/// When a write under a path's lock goes ahead, given the newest revision already written there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum When {
    /// Always (a synchronous save: it waited for the worker, so it is the newest).
    Always,
    /// Unless something newer is there (a save on the worker: the person asked for this one, so an
    /// equal revision is written again, with the view of the open sequences it carries).
    NotOlder,
    /// Only when newer than what is there (Auto Save: an equal revision is already on the drive).
    Newer,
}

/// Write under the held lock; `Ok(false)` when `when` skipped it.
fn write_held(newest: &mut Option<u64>, revision: u64, when: When, write: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<bool> {
    let skip = match (when, *newest) {
        (When::NotOlder, Some(n)) => n > revision,
        (When::Newer, Some(n)) => n >= revision,
        _ => false,
    };
    if skip {
        return Ok(false);
    }
    write()?;
    *newest = Some(if when == When::Always { revision } else { newest.map_or(revision, |n| n.max(revision)) });
    Ok(true)
}

/// Write `bytes` (what `write` puts in the file) to `path` at `revision` under its lock (no other
/// film write of `path` runs meanwhile, in this process or a CLI run), and only if the file still
/// holds what this process last saw of it (RE-04, [`crate::hyprcut_disk`]). With the skin off,
/// just `write`.
fn locked(path: &str, revision: u64, when: When, bytes: &[u8], write: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<bool> {
    if !crate::hyprcut_export::on() {
        return write().map(|()| true);
    }
    let lock = path_lock(path);
    let mut newest = hold(&lock);
    let _os = crate::hyprcut_disk::os_lock(path);
    let wrote = write_held(&mut newest, revision, when, || {
        crate::hyprcut_disk::check(path)?;
        if when != When::Newer {
            keep_previous(path); // RE-12: a save the person made keeps the version it replaces
        }
        write()
    })?;
    if wrote {
        crate::hyprcut_disk::seen(path, bytes);
    }
    Ok(wrote)
}

/// Where the version a save replaces is kept: `film.tokigami~1`, next to the film (RE-12).
pub fn previous_path(path: &str) -> String {
    format!("{path}~1")
}

/// Keep the film at `path` as [`previous_path`] before a save replaces it: one generation, a hard
/// link when the drive allows it (no copy over the network), else a copy. Runs where the save
/// writes (the worker, or a save that writes at once), never more than the save itself costs. A
/// film not there yet keeps nothing; a failure is logged and the save goes ahead (the film
/// itself is still written atomically).
fn keep_previous(path: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let film = std::path::Path::new(path);
        match std::fs::symlink_metadata(film) {
            Ok(m) if m.is_file() => {}
            Ok(_) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) => return log::warn!("{path}: the version before this save was not kept: {e}"),
        }
        let prev = previous_path(path);
        let tmp = format!("{prev}.tmp");
        let _ = std::fs::remove_file(&tmp);
        let kept = std::fs::hard_link(film, &tmp).or_else(|_| std::fs::copy(film, &tmp).map(|_| ())).and_then(|()| std::fs::rename(&tmp, &prev));
        if let Err(e) = kept {
            let _ = std::fs::remove_file(&tmp);
            log::warn!("{path}: the version before this save was not kept as {prev}: {e}");
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = path;
}

/// A synchronous save of `path` at `revision`: waits for any other writer of `path`, then always
/// writes.
pub(crate) fn write_now(path: &str, revision: u64, bytes: &[u8], write: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<()> {
    locked(path, revision, When::Always, bytes, write).map(|_| ())
}

/// A window save's rule ([`run`] with [`When::NotOlder`]): waits for any other writer of `path`,
/// and writes only if nothing newer is there by then (`Ok(false)`: skipped, the newer state stays).
#[cfg(test)]
fn write_newest(path: &str, revision: u64, bytes: &[u8], write: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<bool> {
    locked(path, revision, When::NotOlder, bytes, write)
}

/// Auto Save's write of the open film (Preferences > Auto Save > save the project too): under
/// the path's lock, and skipped when the same or a newer revision already landed (the file holds
/// that state, which includes everything this snapshot has).
pub(crate) fn autosave_write(path: &str, revision: u64, bytes: &[u8]) -> std::io::Result<()> {
    locked(path, revision, When::Newer, bytes, || filmcraft_format::atomic_write(std::path::Path::new(path), bytes)).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("hc-save-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The demo project saved at `dir/film.fcproj`, clean.
    fn saved_film(dir: &std::path::Path) -> (Session, String) {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        let path = dir.join("film.fcproj").to_string_lossy().into_owned();
        s.execute("file.saveAs", json!({"path": path})).unwrap();
        assert!(!s.is_dirty());
        (s, path)
    }

    fn edit(s: &mut Session) {
        s.execute("sequence.addEdit", json!({"seconds": 1.0})).unwrap();
        assert!(s.is_dirty());
    }

    fn save_on_worker(s: &mut Session) -> Value {
        on_worker(|| s.execute("file.save", json!({}))).unwrap()
    }

    fn reopened(path: &str) -> Session {
        let mut t = Session::default();
        t.execute("file.open", json!({"path": path})).unwrap();
        t
    }

    #[test]
    fn a_save_on_the_worker_reopens_equal_and_leaves_the_film_saved() {
        let d = temp_dir("equal");
        let (mut s, path) = saved_film(&d);
        edit(&mut s);
        let r = save_on_worker(&mut s);
        assert_eq!(r["saving"], true, "{r}");
        wait(&mut s);
        let done = poll(&mut s);
        assert!(matches!(&done[..], [Outcome::Saved { kind: Kind::Save, .. }]), "{done:?}");
        assert!(!s.is_dirty());
        assert_eq!(*reopened(&path).project, *s.project);
        // the same bytes as the old path writes
        let worker = std::fs::read(&path).unwrap();
        s.execute("file.save", json!({})).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), worker);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_write_says_so_and_keeps_the_old_file() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp_dir("fail");
        let (mut s, path) = saved_film(&d);
        let before = std::fs::read(&path).unwrap();
        edit(&mut s);
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o555)).unwrap();
        save_on_worker(&mut s);
        wait(&mut s);
        let done = poll(&mut s);
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(&done[..], [Outcome::Failed { kind: Kind::Save, .. }]), "{done:?}");
        assert!(s.is_dirty(), "a failed save leaves the film unsaved");
        assert_eq!(std::fs::read(&path).unwrap(), before, "the old file is untouched");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn two_saves_end_with_the_newest() {
        let d = temp_dir("two");
        let (mut s, path) = saved_film(&d);
        edit(&mut s);
        save_on_worker(&mut s);
        edit(&mut s);
        let second = save_on_worker(&mut s);
        let newest = s.project.clone();
        wait(&mut s);
        assert!(!s.is_dirty(), "the second save covers the second edit ({second})");
        assert_eq!(*reopened(&path).project, *newest);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_edit_made_during_the_write_stays_unsaved() {
        let d = temp_dir("during");
        let (mut s, path) = saved_film(&d);
        edit(&mut s);
        save_on_worker(&mut s);
        let saved = s.project.clone();
        edit(&mut s); // while the worker writes
        wait(&mut s);
        assert!(s.is_dirty(), "the edit after the encode is not in the file");
        assert_eq!(*reopened(&path).project, *saved);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_a_save_the_window_asked_for_goes_to_the_worker() {
        let d = temp_dir("scope");
        let (mut s, path) = saved_film(&d);
        edit(&mut s);
        // a control or agent save (not asked through `on_worker`) writes now, every kind
        let r = s.execute("file.save", json!({})).unwrap();
        assert!(r.get("saving").is_none() && !busy() && !s.is_dirty(), "{r}");
        edit(&mut s);
        let copy = d.join("copy.fcproj").to_string_lossy().into_owned();
        let r = s.execute("file.saveCopy", json!({"path": copy})).unwrap();
        assert!(r.get("saving").is_none() && !busy() && s.is_dirty(), "{r}");
        let other = d.join("other.fcproj").to_string_lossy().into_owned();
        let r = s.execute("file.saveAs", json!({"path": other})).unwrap();
        assert!(r.get("saving").is_none() && !busy() && !s.is_dirty(), "{r}");
        assert_eq!(s.path.as_deref(), Some(other.as_str()));
        // from the window, Save As and Save a Copy go to the worker too
        edit(&mut s);
        let third = d.join("third.fcproj").to_string_lossy().into_owned();
        let r = on_worker(|| s.execute("file.saveAs", json!({"path": third}))).unwrap();
        assert_eq!(r["saving"], true, "{r}");
        wait(&mut s);
        assert_ne!(path, third);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_save_now_waits_for_the_worker_first() {
        let d = temp_dir("order");
        let (mut s, path) = saved_film(&d);
        edit(&mut s);
        save_on_worker(&mut s);
        edit(&mut s);
        s.execute("file.save", json!({})).unwrap(); // the old path, e.g. the quit prompt's Save
        assert!(!busy() && !s.is_dirty());
        assert_eq!(*reopened(&path).project, *s.project, "the newest is on disk, not the worker's older bytes");
        let _ = std::fs::remove_dir_all(&d);
    }

    fn save_as_on_worker(s: &mut Session, path: &str) -> Value {
        on_worker(|| s.execute("file.saveAs", json!({"path": path}))).unwrap()
    }

    #[test]
    fn a_save_as_on_the_worker_moves_the_film_only_once_written_and_reopens_equal() {
        let d = temp_dir("as");
        let (mut s, old) = saved_film(&d);
        edit(&mut s);
        let new = d.join("renamed.fcproj").to_string_lossy().into_owned();
        let r = save_as_on_worker(&mut s, &new);
        assert_eq!(r["saving"], true, "{r}");
        assert_eq!(s.path.as_deref(), Some(old.as_str()), "the path waits for the write");
        wait(&mut s);
        let done = poll(&mut s);
        assert!(matches!(&done[..], [Outcome::Saved { kind: Kind::SaveAs, .. }]), "{done:?}");
        assert_eq!(s.path.as_deref(), Some(new.as_str()));
        assert!(!s.is_dirty());
        assert_eq!(s.project.name, "renamed");
        assert_eq!(*reopened(&new).project, *s.project);
        // the same bytes as the old path writes
        let worker = std::fs::read(&new).unwrap();
        s.execute("file.saveAs", json!({"path": new})).unwrap();
        assert_eq!(std::fs::read(&new).unwrap(), worker);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_save_as_keeps_the_old_path_name_and_file() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp_dir("asfail");
        let (mut s, old) = saved_film(&d);
        let before = std::fs::read(&old).unwrap();
        let name = s.project.name.clone();
        edit(&mut s);
        let locked = d.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        let new = locked.join("elsewhere.fcproj").to_string_lossy().into_owned();
        save_as_on_worker(&mut s, &new);
        wait(&mut s);
        let done = poll(&mut s);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(&done[..], [Outcome::Failed { kind: Kind::SaveAs, .. }]), "{done:?}");
        assert_eq!(s.path.as_deref(), Some(old.as_str()), "the film stays where it was");
        assert_eq!(s.project.name, name, "and keeps its name");
        assert!(s.is_dirty(), "a failed save leaves the film unsaved");
        assert_eq!(std::fs::read(&old).unwrap(), before, "the old file is untouched");
        assert!(!std::path::Path::new(&new).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_edit_during_a_save_as_write_stays_unsaved() {
        let d = temp_dir("asduring");
        let (mut s, _) = saved_film(&d);
        edit(&mut s);
        let new = d.join("moved.fcproj").to_string_lossy().into_owned();
        save_as_on_worker(&mut s, &new);
        let saved = s.project.clone();
        edit(&mut s); // while the worker writes
        wait(&mut s);
        assert_eq!(s.path.as_deref(), Some(new.as_str()));
        assert!(s.is_dirty(), "the edit after the encode is not in the file");
        assert_eq!(*reopened(&new).project, *saved);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_save_as_lands_on_the_film_that_asked_for_it_only() {
        let d = temp_dir("asother");
        let (mut s, _) = saved_film(&d);
        edit(&mut s);
        let new = d.join("first.fcproj").to_string_lossy().into_owned();
        save_as_on_worker(&mut s, &new);
        s.execute("file.newProject", json!({})).unwrap(); // another film opens while it writes
        wait(&mut s);
        assert_ne!(s.path.as_deref(), Some(new.as_str()), "the new film does not take the old one's path");
        assert!(std::path::Path::new(&new).is_file(), "the file is still written");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_save_a_copy_never_moves_the_open_film() {
        let d = temp_dir("copy");
        let (mut s, path) = saved_film(&d);
        edit(&mut s);
        let copy = d.join("copy.fcproj").to_string_lossy().into_owned();
        let r = on_worker(|| s.execute("file.saveCopy", json!({"path": copy}))).unwrap();
        assert_eq!(r["saving"], true, "{r}");
        let at_encode = s.project.clone();
        wait(&mut s);
        let done = poll(&mut s);
        assert!(matches!(&done[..], [Outcome::Saved { kind: Kind::Copy, .. }]), "{done:?}");
        assert_eq!(s.path.as_deref(), Some(path.as_str()));
        assert!(s.is_dirty(), "a copy does not save the open film");
        assert_eq!(*reopened(&copy).project, *at_encode);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn writes_land_in_the_order_asked_and_a_queued_save_as_is_never_dropped() {
        let d = temp_dir("queue");
        let (mut s, old) = saved_film(&d);
        edit(&mut s);
        save_on_worker(&mut s);
        let new = d.join("queued.fcproj").to_string_lossy().into_owned();
        save_as_on_worker(&mut s, &new);
        assert_eq!(moving_to(&s).as_deref(), Some(new.as_str()));
        edit(&mut s);
        // the window's next Save goes where the film is moving (`moving_to`), not the old file
        let r = on_worker(|| s.execute("file.save", json!({"path": new}))).unwrap();
        assert_eq!(r["queued"], true, "{r}");
        wait(&mut s);
        assert_eq!(moving_to(&s), None);
        assert_eq!(s.path.as_deref(), Some(new.as_str()), "the Save As landed");
        assert!(!s.is_dirty(), "the last save covers the last edit");
        assert_eq!(*reopened(&new).project, *s.project);
        assert_eq!(reopened(&old).project.name, "film", "the old file keeps its own name");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The bytes Auto Save writes for the open film (as `autosave.rs` encodes them).
    fn autosave_bytes(s: &Session, path: &str) -> Vec<u8> {
        let stored = crate::doc_path::project_for_document(&s.project, Some(path), |p| s.media.follow(p));
        filmcraft_format::encode(&stored, false)
    }

    #[test]
    fn an_older_autosave_after_a_newer_save_leaves_the_newest_on_disk() {
        let d = temp_dir("lock-a");
        let (mut s, path) = saved_film(&d);
        edit(&mut s);
        let (older, older_rev) = (autosave_bytes(&s, &path), s.revision);
        edit(&mut s);
        save_on_worker(&mut s);
        wait(&mut s);
        // Auto Save took its snapshot before the second edit and reaches the drive last
        autosave_write(&path, older_rev, &older).unwrap();
        assert_eq!(*reopened(&path).project, *s.project, "the newer save stays");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_autosave_of_the_revision_just_saved_leaves_the_save_alone() {
        let d = temp_dir("lock-eq");
        let (mut s, path) = saved_film(&d);
        edit(&mut s);
        save_on_worker(&mut s);
        wait(&mut s);
        let saved = std::fs::read(&path).unwrap();
        let autosave = autosave_bytes(&s, &path);
        assert_ne!(autosave, saved, "Auto Save writes no view of the open sequences");
        autosave_write(&path, s.revision, &autosave).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), saved, "the person's save, with its view, stays");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_newer_autosave_before_an_older_save_leaves_the_newest_on_disk() {
        let d = temp_dir("lock-b");
        let (mut s, path) = saved_film(&d);
        let lock = path_lock(&path);
        let mut held = hold(&lock); // Auto Save holds the file: the worker save waits for it
        edit(&mut s);
        save_on_worker(&mut s);
        edit(&mut s);
        let (newer, newer_rev) = (autosave_bytes(&s, &path), s.revision);
        write_held(&mut held, newer_rev, When::Newer, || std::fs::write(&path, &newer)).unwrap();
        drop(held);
        wait(&mut s);
        let done = poll(&mut s);
        assert!(matches!(&done[..], [Outcome::Saved { superseded: true, .. }]), "{done:?}");
        assert_eq!(*reopened(&path).project, *s.project, "the newer Auto Save stays");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn two_writers_never_write_one_path_at_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let d = temp_dir("lock-c");
        let path = d.join("film.fcproj").to_string_lossy().into_owned();
        let inside = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let threads: Vec<_> = (0..8u64)
            .map(|i| {
                let (path, inside, most) = (path.clone(), inside.clone(), most.clone());
                std::thread::spawn(move || {
                    let write = || -> std::io::Result<()> {
                        let n = inside.fetch_add(1, Ordering::SeqCst) + 1;
                        most.fetch_max(n, Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        inside.fetch_sub(1, Ordering::SeqCst);
                        Ok(())
                    };
                    if i % 2 == 0 { write_now(&path, i, b"", write).unwrap() } else { write_newest(&path, i, b"", write).map(|_| ()).unwrap() }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert_eq!(most.load(Ordering::SeqCst), 1, "one writer at a time");
        let _ = std::fs::remove_dir_all(&d);
    }
}
