//! Hyprcut (Jesper Makes fork): saving never holds the window (SAVE-1 and SAVE-2, 18 Dec 2026).
//!
//! A save the person starts (Ctrl+S, File ▸ Save, Save As, Save a Copy, a Save button, the file
//! dialog's answer) encodes the film on the UI thread and writes it on a worker
//! ([`filmcraft_engine::hyprcut_save`]). The status line says "Saving…" at once and "Project
//! saved to …" when the file is on the drive; a Save As moves the film to its new path only then.
//! A write that fails says so there and in the log, and leaves the film unsaved and where it was.
//! Control and agent calls (`engine.execute`, `ui.menu.invoke`) go through the same worker and
//! wait for it, so their reply still means "written" while the UI thread touches no drive
//! (SP-01), unless they ask for the window's way with `"background": true` (`ui.menu.invoke`, for
//! tests of this path). The save prompt uses the window's way too (`panels/save_prompts.rs`).
//!
//! A control call's save (`engine.execute` of a save, [`from_control`]) holds its reply, not the
//! frame: the worker writes, the window draws on, and the reply goes out once the file is written
//! (the frame held 222 ms on the door film before, our design notes on opening speed (SP-02), 19 Dec 2026).
//!
//! Hooks: `menus.rs` routes the saves through [`command`]; `app/files.rs` hands the Save As and
//! Save a Copy dialog's answer to [`dialog_save`]; `app/control.rs` marks a control request with
//! [`control_scope`]; [`poll`] runs every frame from the close path
//! ([`crate::hyprcut_quit::close_path`]).

use std::cell::{Cell, RefCell};

use filmcraft_engine::hyprcut_save::{self, Kind, Outcome};
use serde_json::{Value, json};

use crate::FilmcraftApp;

thread_local! {
    /// Set while a control request runs: its saves write before it answers.
    static IN_CONTROL: Cell<bool> = const { Cell::new(false) };
    /// Control calls waiting for their held save ([`from_control`]).
    static HOLDING: RefCell<Vec<Holding>> = const { RefCell::new(Vec::new()) };
}

/// A control call whose save the worker writes: the job, the call, and where its reply goes.
struct Holding {
    job: u64,
    id: String,
    params: Value,
    reply: std::sync::mpsc::Sender<Value>,
    /// What the command added to its answer besides the save's own (Save a FilmCraft Copy's
    /// `"filmcraft": true`), for the reply once written.
    extra: serde_json::Map<String, Value>,
}

/// The keys a held answer carries for the save itself, not for the command around it.
const HELD_KEYS: [&str; 6] = ["path", "saving", "held", "revision", "kind", "queued"];

/// The saves a control call may wait for off the frame.
fn held_command(id: &str) -> bool {
    matches!(id, "file.save" | "file.saveAs" | "file.saveCopy") || id == filmcraft_engine::hyprcut_filmcraft_copy::ID
}

/// `app/control.rs`: a control call's save (`engine.execute`) goes to the worker behind everything
/// asked before it, and its reply waits there instead of the frame. The reply is what it was: the
/// command's answer once the film is written, or its error. True when the request was taken here
/// (answered or held).
pub fn from_control(app: &mut FilmcraftApp, ctx: &egui::Context, req: &crate::control::ControlRequest) -> bool {
    crate::hyprcut::enabled() && switched_on() && take_control(app, ctx, req)
}

/// [`from_control`] past the switches.
fn take_control(app: &mut FilmcraftApp, ctx: &egui::Context, req: &crate::control::ControlRequest) -> bool {
    if req.method != "engine.execute" {
        return false;
    }
    let p = &req.params;
    let Some(id) = p.get("command").or(p.get("id")).and_then(Value::as_str).filter(|id| held_command(id)) else { return false };
    let params = p.get("params").cloned().unwrap_or(json!({}));
    let r = {
        let _control = control_scope();
        app.engine_call = true;
        let r = hyprcut_save::held(|| crate::menus::invoke_command(app, ctx, id, params.clone()));
        app.engine_call = false;
        r
    };
    match r.as_ref().ok().and_then(|v| v.get("held")).and_then(Value::as_u64) {
        Some(job) => {
            let extra = r.ok().and_then(|v| v.as_object().cloned()).unwrap_or_default().into_iter().filter(|(k, _)| !HELD_KEYS.contains(&k.as_str())).collect();
            HOLDING.with(|h| h.borrow_mut().push(Holding { job, id: id.to_string(), params, reply: req.reply.clone(), extra }));
        }
        None => {
            let r = r.map(|v| crate::hyprcut_export::annotate(app, id, &params, v));
            let _ = req.reply.send(craft::automation::control::result_reply(r));
        }
    }
    true
}

/// Answer every held control call whose save landed.
fn answer_held(app: &mut FilmcraftApp) {
    let landed: Vec<(Holding, Result<Value, String>)> = HOLDING.with(|h| {
        let mut h = h.borrow_mut();
        let mut landed = Vec::new();
        let mut i = 0;
        while i < h.len() {
            match hyprcut_save::take_held(h[i].job) {
                Some(answer) => landed.push((h.remove(i), answer)),
                None => i += 1,
            }
        }
        landed
    });
    for (held, answer) in landed {
        match &answer {
            Ok(v) => crate::menus::saved_status(app, &held.id, v["path"].as_str().unwrap_or_default()),
            Err(e) => app.ui.status = e.clone(),
        }
        let r = answer.map(|mut v| {
            if let Some(o) = v.as_object_mut() {
                o.extend(held.extra.clone());
            }
            crate::hyprcut_export::annotate(app, &held.id, &held.params, v)
        });
        let _ = held.reply.send(craft::automation::control::result_reply(r));
    }
}

/// Marks a control request until the guard drops (`app/control.rs`, around `control::handle`).
pub fn control_scope() -> impl Drop {
    struct Scope(bool);
    impl Drop for Scope {
        fn drop(&mut self) {
            IN_CONTROL.set(self.0);
        }
    }
    Scope(IN_CONTROL.replace(true))
}

/// `HYPRCUT_SAVE_WORKER=off` saves on the UI thread as before (a way back, or a measurement).
fn switched_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("HYPRCUT_SAVE_WORKER").map_or(true, |v| v != "off"))
}

/// The menus hook: a save the person started goes to the worker. `None` lets every other save
/// (and every other command) take the old route.
pub fn command(app: &mut FilmcraftApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if !crate::hyprcut::enabled() || !switched_on() {
        return None;
    }
    save(app, id, params)
}

/// The Save As or Save a Copy dialog answered `path` (`app/files.rs`): true when the save was
/// taken here (the status line says how it goes), false to run the old synchronous save.
pub fn dialog_save(app: &mut FilmcraftApp, cmd: &str, path: &str) -> bool {
    crate::hyprcut::enabled() && switched_on() && picked(app, cmd, path)
}

/// [`dialog_save`] past the switches.
fn picked(app: &mut FilmcraftApp, cmd: &str, path: &str) -> bool {
    if IN_CONTROL.get() || !matches!(cmd, "file.saveAs" | "file.saveCopy") {
        return false;
    }
    let _ = run(app, cmd, json!({"path": path})); // how it went is on the status line
    true
}

/// [`command`] past the switches.
fn save(app: &mut FilmcraftApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if app.engine_call {
        return None;
    }
    let background = params.get("background").and_then(Value::as_bool) == Some(true);
    if IN_CONTROL.get() && !background {
        return None;
    }
    let mut params = params.clone();
    if let Some(p) = params.as_object_mut() {
        p.remove("background");
    }
    match id {
        "file.save" => {
            // a Save As still writing: this Save goes to the film's new file once that landed, and
            // stays with the old one if it fails (the engine resolves where it goes when it starts)
            let film = hyprcut_save::moving_to(&app.session).or_else(|| app.session.path.clone())?;
            if params.get("path").is_some_and(|p| p.as_str() != Some(film.as_str())) {
                return None;
            }
            if let Some(p) = params.as_object_mut() {
                p.remove("path");
            }
        }
        // without a path these open the file dialog, which answers through `dialog_save`
        "file.saveAs" | "file.saveCopy" if params.get("path").and_then(Value::as_str).is_some() => {}
        _ => return None,
    }
    Some(run(app, id, params))
}

/// Run the save `id` with the worker allowed, and say in the status line how it goes.
fn run(app: &mut FilmcraftApp, id: &str, params: Value) -> Result<Value, String> {
    let path = params.get("path").and_then(Value::as_str).map(str::to_string).or_else(|| app.session.path.clone()).unwrap_or_default();
    let session = &mut app.session;
    let r = hyprcut_save::on_worker(|| session.execute(id, params)).map_err(|e| e.to_string());
    match &r {
        Ok(v) if v["saving"] == true => {
            let path = v["path"].as_str().map_or(path, str::to_string); // where the engine will write it
            app.ui.status = tlf!("Saving to {path}…", path);
        }
        Ok(_) => {
            crate::menus::saved_status(app, id, &path);
            crate::panels::script::hyprcut_script::saved_note(app);
            if let Some(kind) = kind_of(id) {
                crate::hyprcut_save_card::saved(kind, &path);
            }
        }
        Err(e) => {
            app.ui.status = e.clone();
            if let Some(kind) = kind_of(id) {
                crate::hyprcut_save_card::raise(kind, &path, e);
            }
        }
    }
    r
}

/// Every frame: show what the worker finished, and wake the window when it does.
pub fn poll(app: &mut FilmcraftApp, ctx: &egui::Context) {
    thread_local! {
        static WAKER_SET: Cell<bool> = const { Cell::new(false) };
    }
    if !WAKER_SET.replace(true) {
        let ctx = ctx.clone();
        hyprcut_save::set_waker(move || ctx.request_repaint());
    }
    for outcome in hyprcut_save::poll(&mut app.session) {
        say(app, outcome);
    }
    answer_held(app);
}

/// Block until every save in flight is on the drive (quitting), then show how it ended.
pub fn finish_all(app: &mut FilmcraftApp) {
    hyprcut_save::wait(&mut app.session);
    for outcome in hyprcut_save::poll(&mut app.session) {
        say(app, outcome);
    }
    answer_held(app);
}

/// The save `id` is, for the failed-save card.
fn kind_of(id: &str) -> Option<Kind> {
    [Kind::Save, Kind::SaveAs, Kind::Copy].into_iter().find(|k| k.command() == id)
}

fn say(app: &mut FilmcraftApp, outcome: Outcome) {
    match outcome {
        Outcome::Saved { kind, path, ms, .. } => {
            log::info!("hyprcut save: {} wrote {path} in {ms:.0} ms", kind.command());
            crate::menus::saved_status(app, kind.command(), &path);
            crate::panels::script::hyprcut_script::saved_note(app);
            crate::hyprcut_save_card::saved(kind, &path);
        }
        Outcome::Failed { kind, path, error } => {
            let message = match kind {
                Kind::Save => tlf!("The project was not saved: {error}", error),
                Kind::SaveAs => tlf!("The project was not saved, it stays where it was: {error}", error),
                Kind::Copy => tlf!("The copy was not saved: {error}", error),
            };
            app.session.log.push(filmcraft_engine::panels::Level::Error, "save", message.clone());
            app.ui.status = message;
            crate::hyprcut_save_card::raise(kind, &path, &error); // RE-05: it stays until he acts
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An app on the demo film saved at a fresh path, with one edit not saved.
    fn edited_app(tag: &str) -> (FilmcraftApp, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("hc-ui-save-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut session = filmcraft_engine::Session::default();
        session.execute("file.openDemoProject", json!({})).unwrap();
        let path = dir.join("film.fcproj").to_string_lossy().into_owned();
        session.execute("file.saveAs", json!({"path": path})).unwrap();
        let mut app = FilmcraftApp::new(session, &egui::Context::default());
        app.session.execute("sequence.addEdit", json!({"seconds": 1.0})).unwrap();
        assert!(app.session.is_dirty());
        (app, dir)
    }

    /// A control call's save holds its reply, not the frame: the request is taken with no reply
    /// yet, the frame's poll sends it once the worker wrote the film, and it is the answer of a
    /// save that waited (the path written, the film clean).
    #[test]
    fn a_control_save_replies_once_written_without_holding_the_frame() {
        let (mut app, dir) = edited_app("control");
        let ctx = egui::Context::default();
        let (req, rx) = crate::control::ControlRequest::new("engine.execute", json!({"command": "file.save"}));
        assert!(take_control(&mut app, &ctx, &req), "taken here");
        assert!(rx.try_recv().is_err(), "no reply before the write landed: the frame went on");
        let t0 = std::time::Instant::now();
        let reply = loop {
            poll(&mut app, &ctx);
            if let Ok(r) = rx.try_recv() {
                break r;
            }
            assert!(t0.elapsed() < std::time::Duration::from_secs(10), "the held save never answered");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(reply["result"]["path"].as_str(), app.session.path.as_deref(), "{reply}");
        assert!(!app.session.is_dirty());
        // a held FilmCraft copy keeps what its command adds to the answer
        let copy = dir.join("copy.fcproj").to_string_lossy().into_owned();
        let (req, rx) =
            crate::control::ControlRequest::new("engine.execute", json!({"command": filmcraft_engine::hyprcut_filmcraft_copy::ID, "params": {"path": copy}}));
        assert!(take_control(&mut app, &ctx, &req));
        let reply = loop {
            poll(&mut app, &ctx);
            if let Ok(r) = rx.try_recv() {
                break r;
            }
            assert!(t0.elapsed() < std::time::Duration::from_secs(20), "the held copy never answered");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(reply["result"]["filmcraft"], true, "{reply}");
        assert!(reply["result"].get("held").is_none(), "{reply}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_the_person_starts_goes_to_the_worker_and_says_so_when_written() {
        let (mut app, dir) = edited_app("window");
        let r = save(&mut app, "file.save", &json!({})).expect("taken here").unwrap();
        assert_eq!(r["saving"], true, "{r}");
        finish_all(&mut app);
        assert!(!app.session.is_dirty());
        assert!(app.ui.status.contains("saved"), "{}", app.ui.status);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_control_save_keeps_the_old_path() {
        let (mut app, dir) = edited_app("control");
        {
            let _control = control_scope();
            assert!(save(&mut app, "file.save", &json!({})).is_none(), "ui.menu.invoke file.save writes before it answers");
        }
        app.engine_call = true;
        assert!(save(&mut app, "file.save", &json!({})).is_none(), "engine.execute file.save writes before it answers");
        app.engine_call = false;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_as_from_the_dialog_moves_the_film_once_written() {
        let (mut app, dir) = edited_app("dialog");
        let old = app.session.path.clone();
        let new = dir.join("moved.fcproj").to_string_lossy().into_owned();
        assert!(picked(&mut app, "file.saveAs", &new));
        assert_eq!(app.session.path, old, "the title keeps the old path until the file is written");
        assert!(app.ui.status.contains("Saving"), "{}", app.ui.status);
        finish_all(&mut app);
        assert_eq!(app.session.path.as_deref(), Some(new.as_str()));
        assert!(!app.session.is_dirty());
        assert!(app.ui.status.contains("saved"), "{}", app.ui.status);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ctrl_s_during_a_save_as_saves_to_the_new_file() {
        let (mut app, dir) = edited_app("follow");
        let new = dir.join("moved.fcproj").to_string_lossy().into_owned();
        assert!(picked(&mut app, "file.saveAs", &new));
        app.session.execute("sequence.addEdit", json!({"seconds": 2.0})).unwrap();
        save(&mut app, "file.save", &json!({})).expect("taken here").unwrap();
        finish_all(&mut app);
        assert_eq!(app.session.path.as_deref(), Some(new.as_str()));
        assert!(!app.session.is_dirty(), "the second edit is in the new file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_save_as_says_so_and_keeps_the_old_path() {
        use std::os::unix::fs::PermissionsExt;
        let (mut app, dir) = edited_app("dialogfail");
        let old = app.session.path.clone();
        let locked = dir.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        let new = locked.join("moved.fcproj").to_string_lossy().into_owned();
        assert!(picked(&mut app, "file.saveAs", &new));
        finish_all(&mut app);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(app.session.path, old);
        assert!(app.session.is_dirty());
        assert!(app.ui.status.contains("not saved"), "{}", app.ui.status);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_control_save_as_waits_unless_it_asks_for_the_background() {
        let (mut app, dir) = edited_app("bg");
        let _control = control_scope();
        let a = dir.join("a.fcproj").to_string_lossy().into_owned();
        assert!(save(&mut app, "file.saveAs", &json!({"path": a})).is_none(), "ui.menu.invoke file.saveAs writes before it answers");
        assert!(!picked(&mut app, "file.saveAs", &a));
        let b = dir.join("b.fcproj").to_string_lossy().into_owned();
        let r = save(&mut app, "file.saveAs", &json!({"path": b, "background": true})).expect("taken here").unwrap();
        assert_eq!(r["saving"], true, "{r}");
        finish_all(&mut app);
        assert_eq!(app.session.path.as_deref(), Some(b.as_str()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
