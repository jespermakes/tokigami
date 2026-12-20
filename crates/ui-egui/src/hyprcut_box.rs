// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: the film folder in the window (Jesper Makes fork, 19 Dec 2026).
//!
//! **New Film.** With the skin on, File ▸ New ▸ Project asks for the film's name, a place (the
//! last one used, else `Videos/Tokigami`) and, if he wants, a script. It always makes
//! `<place>/<Film name>/` with every folder of the box up front and the `.tokigami` inside
//! (`filmcraft_engine::hyprcut_box::make_for_new`). Hooks in `panels/new_project.rs`.
//!
//! **Move Film into Its Own Folder** (Ctrl+Alt+Shift+F) and **Gather into Film Folder**
//! (Ctrl+Alt+Shift+G). From a key, a menu or a button, both first raise a card that says what
//! will happen: where the film goes (Move is not undoable), or how many files and how much Gather
//! copies. Gather measures, copies and asks the drive about the copies on a worker, with
//! progress on the card and a Cancel; the relink is then one undo step. A call with
//! `"confirm": true` goes straight to the work (Gather answers `{deferred, job}`, its result via
//! `hyprcut.job.result`).
//!
//! Hooks: `menus::invoke_command` asks [`command`]; `app/frame.rs` calls [`show`].
//! Automation ids: `box.confirm`, `box.cancel`, `box.close`, `box.moveFilm`.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError};

use craft::ui::patterns::form_dialogs::{Param, ParamKind};
use craft::ui::runtime::requests::PathKind;
use filmcraft_engine::Services;
use filmcraft_engine::hyprcut_box::{self as engine_box, Copied, Copy, GATHER, MOVE, Progress, RELINK, size_text};
use filmcraft_engine::hyprcut_prefetch::{Film, Prefetched, prefetch_import, replay};
use serde_json::{Value, json};

use crate::FilmcraftApp;

/// The card's state, for the control channel: `hyprcut.box.card {"open"?: false, "confirm"?: true}`.
pub const CARD: &str = "hyprcut.box.card";

// ------------------------------------------------------------------ New Film

/// Whether New Project makes a film folder (the skin is on).
pub fn on() -> bool {
    crate::hyprcut::enabled()
}

/// The film's path in its new box: `<place>/<name>/<name>.tokigami`.
pub fn film_path(place: &str, name: &str) -> String {
    Path::new(place).join(name).join(engine_box::film_file(name)).to_string_lossy().into_owned()
}

/// The place the form starts in: the last place used when it is there, else `Videos/Tokigami`
/// (made when the first film goes in).
pub fn start_place(services: &dyn Services, last: &str) -> Option<String> {
    if !on() {
        return None;
    }
    if !last.is_empty() && !matches!(services.list_dir(last), Some(Err(_))) {
        return Some(last.to_string());
    }
    engine_box::default_place().map(|p| p.to_string_lossy().into_owned())
}

/// The form's rows with the skin on: the film's name, its place, and a script to bring in.
pub fn rows(suggested: &str, place: &str, folders: bool, can_browse: bool) -> Vec<Param> {
    let mut rows = vec![Param::new("name", tl!("Film Name"), ParamKind::text(suggested.to_string())).select_on_focus()];
    if folders {
        rows.push(Param::new("location", tl!("Place"), ParamKind::text(place.to_string())).browse(PathKind::Folder).browse_enabled(can_browse));
        rows.push(
            Param::new("script", tl!("Script (optional)"), ParamKind::text(String::new()))
                .browse(PathKind::open_file(&["md", "txt"]))
                .browse_enabled(can_browse),
        );
    }
    rows
}

/// The form's title.
pub fn title() -> &'static str {
    if on() { tl!("New Film") } else { tl!("New Project") }
}

/// Why a new film can't go there, for what the form can tell without trying: a place that is not
/// a full path, or a folder of the film's name that is there already. None: the skin is off.
pub fn refusal(services: &dyn Services, place: &str, name: &str) -> Option<Option<String>> {
    if !on() {
        return None;
    }
    if !Path::new(place).is_absolute() {
        return Some(Some(tl!("Pick a place for the film's folder").to_string()));
    }
    let dir = Path::new(place).join(name).to_string_lossy().into_owned();
    let taken = matches!(services.list_dir(&dir), Some(Ok(names)) if names.iter().any(|n| !n.starts_with('.')));
    Some(taken.then(|| tlf!("A folder called “{name}” is already in this place", name)))
}

/// The name the suggestion compares against what is in the place: the folder's name.
pub fn taken_key(file_name: String, name: &str) -> String {
    if on() { name.to_lowercase() } else { file_name.to_lowercase() }
}

/// `file.newProject`'s params with the skin on: make the box, bring in the script.
pub fn new_params(params: &mut Value, script: Option<&str>) {
    if !on() {
        return;
    }
    params["box"] = json!(true);
    if let Some(s) = script.map(str::trim).filter(|s| !s.is_empty()) {
        params["script"] = json!(filmcraft_engine::export_tools::expand_home(s));
    }
}

// ------------------------------------------------------------------ the card

enum Card {
    /// The film lies in a shared folder: what a writer said.
    Shared { words: String },
    /// Move's plan, waiting for his yes.
    Move { from: String, to: String },
    /// Gather is measuring the files.
    Measuring,
    /// Gather's plan, waiting for his yes.
    GatherAsk { film_box: String, plan: Vec<Copy>, missing: Vec<String> },
    /// Gather copies.
    Copying { progress: Arc<Progress>, files: usize },
    /// How it went.
    Done { text: String },
}

enum Job {
    Measure { job: u64, confirm: bool, film_box: String, rx: Receiver<(Vec<Copy>, Vec<String>)> },
    Copy { job: u64, rx: Receiver<(Copied, Option<Prefetched>)> },
}

thread_local! {
    static CARD_UP: RefCell<Option<Card>> = const { RefCell::new(None) };
    static JOB: RefCell<Option<Job>> = const { RefCell::new(None) };
    static FRESH: Cell<bool> = const { Cell::new(false) };
}

fn raise(card: Card) {
    CARD_UP.set(Some(card));
    FRESH.set(true);
}

fn close() {
    CARD_UP.set(None);
}

/// Move Film into Its Own Folder from a key, the menu or the Record page: the card that says where.
pub fn ask_move(app: &mut FilmcraftApp) -> Result<Value, String> {
    match app.session.execute(MOVE, json!({})) {
        Ok(plan) => {
            raise(Card::Move { from: plan["from"].as_str().unwrap_or("").into(), to: plan["to"].as_str().unwrap_or("").into() });
            Ok(plan)
        }
        Err(e) => {
            raise(Card::Done { text: e.to_string() });
            Err(e.to_string())
        }
    }
}

fn do_move(app: &mut FilmcraftApp) {
    match app.session.execute(MOVE, json!({"confirm": true})) {
        Ok(r) => raise(Card::Done { text: tlf!("The film now lives in its own folder: {to}", to = r["to"].as_str().unwrap_or("")) }),
        Err(e) => raise(Card::Done { text: e.to_string() }),
    }
}

/// Gather from a key, the menu or a call: measure on a worker, then ask (or, `confirm`, copy).
fn ask_gather(app: &mut FilmcraftApp, ctx: &egui::Context, confirm: bool) -> Result<Value, String> {
    if JOB.with_borrow(Option::is_some) {
        return Err(tl!("Gather is still running").to_string());
    }
    let film_box = match engine_box::writable_box(&app.session, GATHER) {
        Ok(b) => b,
        Err(e) => {
            raise(Card::Shared { words: e.to_string() });
            return Err(e.to_string());
        }
    };
    let plan = engine_box::plan(&app.session, &film_box);
    let (tx, rx) = std::sync::mpsc::channel();
    let wake = ctx.clone();
    std::thread::Builder::new()
        .name("hyprcut-gather-measure".into())
        .spawn(move || {
            let _ = tx.send(engine_box::sizes(plan));
            wake.request_repaint();
        })
        .map_err(|e| e.to_string())?;
    let job = filmcraft_engine::hyprcut_bg_job::start(GATHER);
    JOB.set(Some(Job::Measure { job, confirm, film_box: film_box.to_string_lossy().into_owned(), rx }));
    raise(Card::Measuring);
    Ok(json!({"deferred": true, "job": job}))
}

fn start_copy(app: &mut FilmcraftApp, ctx: &egui::Context, job: u64, plan: Vec<Copy>) {
    let progress = Arc::new(Progress::default());
    let (tx, rx) = std::sync::mpsc::channel();
    let (p, wake, services, film) = (progress.clone(), ctx.clone(), app.session.services.clone(), Film::of(&app.session));
    let files = plan.len();
    let spawned = std::thread::Builder::new().name("hyprcut-gather".into()).spawn(move || {
        let copied = engine_box::copy_all(&plan, &p);
        // ask the drive about the copies here, so the relink on the window reads nothing
        let pre = (!copied.pairs.is_empty()).then(|| {
            let paths: Vec<String> = copied.pairs.iter().map(|(_, p)| p.clone()).collect();
            prefetch_import(services, film, RELINK, &pairs_json(&copied), &paths)
        });
        let _ = tx.send((copied, pre));
        wake.request_repaint();
    });
    match spawned {
        Ok(_) => {
            JOB.set(Some(Job::Copy { job, rx }));
            raise(Card::Copying { progress, files });
        }
        Err(e) => {
            filmcraft_engine::hyprcut_bg_job::finish(job, Err(e.to_string()));
            raise(Card::Done { text: e.to_string() });
        }
    }
}

fn pairs_json(c: &Copied) -> Value {
    json!({"pairs": c.pairs.iter().map(|(i, p)| json!([i, p])).collect::<Vec<_>>()})
}

/// Each frame: take what the workers finished.
fn tick(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let Some(job) = JOB.take() else { return };
    match job {
        Job::Measure { job, confirm, film_box, rx } => match rx.try_recv() {
            Err(TryRecvError::Empty) => JOB.set(Some(Job::Measure { job, confirm, film_box, rx })),
            Err(TryRecvError::Disconnected) => {
                filmcraft_engine::hyprcut_bg_job::finish(job, Err("the measure stopped".into()));
                raise(Card::Done { text: tl!("Gather stopped before it measured the files").to_string() });
            }
            Ok((plan, missing)) => {
                if plan.is_empty() {
                    let text = tl!("Every file of this film is already in its folder.").to_string();
                    filmcraft_engine::hyprcut_bg_job::finish(job, Ok(json!({"copied": 0, "missing": missing})));
                    raise(Card::Done { text });
                } else if confirm {
                    start_copy(app, ctx, job, plan);
                } else {
                    filmcraft_engine::hyprcut_bg_job::finish(
                        job,
                        Ok(json!({"asked": true, "files": plan.len(), "bytes": plan.iter().map(|c| c.bytes).sum::<u64>()})),
                    );
                    raise(Card::GatherAsk { film_box, plan, missing });
                }
            }
        },
        Job::Copy { job, rx } => match rx.try_recv() {
            Err(TryRecvError::Empty) => {
                JOB.set(Some(Job::Copy { job, rx }));
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            }
            Err(TryRecvError::Disconnected) => {
                filmcraft_engine::hyprcut_bg_job::finish(job, Err("the copy stopped".into()));
                raise(Card::Done { text: tl!("Gather stopped before it finished").to_string() });
            }
            Ok((copied, pre)) => {
                let relinked = if copied.pairs.is_empty() {
                    Ok(json!({"relinked": [], "failed": []}))
                } else {
                    let params = pairs_json(&copied);
                    match &pre {
                        Some(p) => replay(p, || app.session.execute(RELINK, params)),
                        None => app.session.execute(RELINK, params),
                    }
                    .map_err(|e| e.to_string())
                };
                let text = report(&copied, relinked.as_ref().ok());
                let answer = relinked.map(|r| {
                    json!({"copied": copied.pairs.len(), "cancelled": copied.cancelled, "relinked": r["relinked"], "notRelinked": r["failed"],
                           "failed": copied.failed.iter().map(|(f, e)| json!({"file": f, "why": e})).collect::<Vec<_>>()})
                });
                filmcraft_engine::hyprcut_bg_job::finish(job, answer);
                app.ui.status.clone_from(&text);
                raise(Card::Done { text });
            }
        },
    }
}

fn report(copied: &Copied, relinked: Option<&Value>) -> String {
    let n = copied.pairs.len();
    let linked = relinked.and_then(|r| r["relinked"].as_array()).map_or(0, Vec::len);
    let mut t = if copied.cancelled {
        tlf!("Gather was cancelled. {n} files were copied and now play from the film's folder.", n = n)
    } else {
        tlf!("Gathered {n} files into the film's folder.", n = n)
    };
    if linked < n {
        t.push(' ');
        t.push_str(&tlf!("{k} of them still play from where they were.", k = n - linked));
    }
    if let Some((file, why)) = copied.failed.first() {
        t.push(' ');
        t.push_str(&tlf!("{k} could not be copied ({file}: {why}).", k = copied.failed.len(), file, why));
    }
    t
}

/// Hook, `menus::invoke_command`: Move and Gather from the window raise the card first; a call
/// with `confirm` goes straight to the work. [`CARD`] answers the card.
pub fn command(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if !on() {
        return None;
    }
    let confirm = params.get("confirm").and_then(Value::as_bool) == Some(true);
    match id {
        MOVE if !confirm => Some(ask_move(app)),
        MOVE => None, // the engine moves it
        GATHER if cfg!(target_arch = "wasm32") => None,
        GATHER => Some(ask_gather(app, ctx, confirm)),
        CARD => {
            if params.get("open").and_then(Value::as_bool) == Some(false) {
                cancel_or_close();
            } else if confirm {
                yes(app, ctx);
            }
            Some(Ok(card_state()))
        }
        _ => None,
    }
}

fn card_state() -> Value {
    CARD_UP.with_borrow(|c| match c {
        None => json!({"open": false}),
        Some(Card::Shared { words }) => json!({"open": true, "card": "shared", "text": words}),
        Some(Card::Move { from, to }) => json!({"open": true, "card": "move", "from": from, "to": to}),
        Some(Card::Measuring) => json!({"open": true, "card": "measuring"}),
        Some(Card::GatherAsk { film_box, plan, missing }) => {
            json!({"open": true, "card": "gather", "box": film_box, "files": plan.len(), "bytes": plan.iter().map(|c| c.bytes).sum::<u64>(), "missing": missing})
        }
        Some(Card::Copying { progress, files }) => json!({"open": true, "card": "copying", "files": files,
            "doneFiles": progress.done_files.load(Ordering::Relaxed), "doneBytes": progress.done_bytes.load(Ordering::Relaxed),
            "totalBytes": progress.total_bytes.load(Ordering::Relaxed)}),
        Some(Card::Done { text }) => json!({"open": true, "card": "done", "text": text}),
    })
}

/// The card's primary button (Enter).
fn yes(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let card = CARD_UP.take();
    match card {
        Some(Card::Move { .. }) => do_move(app),
        Some(Card::Shared { .. }) => {
            let _ = ask_move(app);
        }
        Some(Card::GatherAsk { plan, .. }) => {
            let job = filmcraft_engine::hyprcut_bg_job::start(GATHER);
            start_copy(app, ctx, job, plan);
        }
        Some(Card::Done { .. }) | None => {}
        // still working: the card stays
        Some(other) => CARD_UP.set(Some(other)),
    }
}

/// Esc or Cancel: a running copy is told to stop (the card stays until it has); anything else closes.
fn cancel_or_close() {
    let running = CARD_UP.with_borrow(|c| match c {
        Some(Card::Copying { progress, .. }) => {
            progress.cancel.store(true, Ordering::Relaxed);
            true
        }
        Some(Card::Measuring) => true,
        _ => false,
    });
    if !running {
        close();
    }
}

/// What the card says: (title, body, primary button, its key).
fn words(card: &Card) -> (String, String, Option<&'static str>) {
    match card {
        Card::Shared { words } => (tl!("This film has no folder of its own").to_string(), words.clone(), Some(tl!("Move Film into Its Own Folder"))),
        Card::Move { from, to } => (
            tl!("Move this film into its own folder?").to_string(),
            {
                let name = |p: &str| Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let new_dir = Path::new(to).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
                let (folder, film) = (name(&new_dir), name(from));
                let place = Path::new(&new_dir).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
                tlf!(
                    "Tokigami makes the folder “{folder}” in {place} and saves {film} there, with its kept versions. The old file goes. Every clip stays linked wherever it is. This can't be undone, but you can move the file back yourself.",
                    folder,
                    place,
                    film
                )
            },
            Some(tl!("Move")),
        ),
        Card::Measuring => (tl!("Gather into Film Folder").to_string(), tl!("Measuring the files outside the film's folder…").to_string(), None),
        Card::GatherAsk { film_box, plan, missing } => {
            let bytes: u64 = plan.iter().map(|c| c.bytes).sum();
            let mut body = tlf!(
                "Copy {n} files ({size}) into {film_box}? Footage goes to footage, sound to sound, stills and graphics to art. The originals stay where they are; nothing in the folder is overwritten. Then the film plays from the copies, one undo step.",
                n = plan.len(),
                size = size_text(bytes),
                film_box
            );
            if !missing.is_empty() {
                body.push(' ');
                body.push_str(&tlf!("{k} linked files are not on the drive and are left out.", k = missing.len()));
            }
            (tl!("Gather into Film Folder").to_string(), body, Some(tl!("Gather")))
        }
        Card::Copying { progress, files } => {
            let (done, total) = (progress.done_bytes.load(Ordering::Relaxed), progress.total_bytes.load(Ordering::Relaxed));
            let body = tlf!(
                "Copying {k} of {n} files: {done} of {total}.",
                k = progress.done_files.load(Ordering::Relaxed),
                n = files,
                done = size_text(done),
                total = size_text(total)
            );
            (tl!("Gathering into the film's folder").to_string(), body, None)
        }
        Card::Done { text } => (tl!("Film folder").to_string(), text.clone(), None),
    }
}

/// Hook, `app/frame.rs`: the workers' answers and the card.
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if !on() {
        return;
    }
    tick(app, ctx);
    let Some((title, body, primary, working, fraction)) = CARD_UP.with_borrow(|c| {
        c.as_ref().map(|card| {
            let (t, b, p) = words(card);
            let working = matches!(card, Card::Measuring | Card::Copying { .. });
            let fraction = match card {
                Card::Copying { progress, .. } => {
                    let total = progress.total_bytes.load(Ordering::Relaxed).max(1);
                    Some(progress.done_bytes.load(Ordering::Relaxed) as f32 / total as f32)
                }
                _ => None,
            };
            (t, b, p, working, fraction)
        })
    }) else {
        return;
    };
    if working {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    let fresh = FRESH.replace(false);
    let pal = crate::hyprcut::palette();
    let (mut said_yes, mut said_no) = (false, false);
    egui::Window::new(title.as_str())
        .id(egui::Id::unique("hyprcut-film-folder"))
        .default_width(560.0)
        .resizable(false)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.label(egui::RichText::new(body.as_str()).color(pal.text));
            if let Some(f) = fraction {
                ui.add_space(6.0);
                ui.add(egui::ProgressBar::new(f).desired_width(520.0));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let first = primary.map(|label| {
                    let b = ui.button(format!("{label}  ⏎"));
                    app.auto.add_response("box.confirm", &b, label);
                    said_yes |= b.clicked();
                    b
                });
                let other = if working {
                    tl!("Cancel")
                } else if primary.is_some() {
                    tl!("Not Now")
                } else {
                    tl!("Close")
                };
                let b = ui.button(format!("{other}  Esc"));
                app.auto.add_response(if working { "box.cancel" } else { "box.close" }, &b, other);
                said_no |= b.clicked();
                if fresh {
                    first.as_ref().unwrap_or(&b).request_focus();
                }
            });
        });
    // the card's keys: Enter for its button, Esc to cancel or close
    let (enter, esc) = ctx.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::Enter), i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)));
    said_yes |= enter && primary.is_some();
    said_no |= esc;
    ctx.accesskit_node_builder(egui::Id::unique("hyprcut-film-folder-live"), |node| {
        node.set_role(egui::accesskit::Role::Alert);
        node.set_live(if fresh { egui::accesskit::Live::Assertive } else { egui::accesskit::Live::Off });
        node.set_label(format!("{title}. {body}"));
    });
    if said_yes {
        yes(app, ctx);
    } else if said_no {
        cancel_or_close();
    }
}
