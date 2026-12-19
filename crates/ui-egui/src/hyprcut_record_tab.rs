//! Tokigami: when the top bar shows the Record tab (Jesper Makes fork, 17 Dec 2026).
//!
//! Record does not fit every way of working, so Start's record tile is the main way in and the
//! top bar names Record only when it earns the place: the open film uses it (its box has a script
//! or takes: `record.state`'s `hasScript` and `hasTakes`), the Record page is open, or the user
//! keeps it with View ▸ Record Tab (`hyprcut.recordTab`, kept in `tokigami-record-tab` in the data
//! folder).
//!
//! Whether a film uses Record reads its box, so the engine's worker asks (`hyprcut_record::uses`)
//! when the film opens and again while it is open, so a script dropped in the box or the first
//! take brings the tab.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use filmcraft_engine::hyprcut_workflow as wf;
use serde_json::{Value, json};

use crate::FilmcraftApp;

/// The command id (registered in the engine).
pub const COMMAND: &str = wf::RECORD_TAB;
const FILE: &str = filmcraft_engine::hyprcut_settings::RECORD_TAB;

/// The toggle: keep the tab for every film.
static ON: AtomicBool = AtomicBool::new(false);
static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// True while View ▸ Record Tab is on.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Read the toggle kept in the data folder `dir` (once, at start; `hyprcut_place::apply_defaults`).
pub fn load_from(dir: &Path) {
    let kept = filmcraft_engine::hyprcut_settings::read_text(dir, FILE);
    ON.store(kept.trim() == "on", Ordering::Relaxed);
    if let Ok(mut d) = DIR.lock() {
        *d = Some(dir.to_path_buf());
    }
}

fn set(show: bool) {
    ON.store(show, Ordering::Relaxed);
    let dir = DIR.lock().ok().and_then(|d| d.clone());
    if let Some(dir) = dir {
        filmcraft_engine::hyprcut_settings::keep(dir.join(FILE), if show { b"on\n".to_vec() } else { b"off\n".to_vec() });
    }
}

/// Whether the open film uses Record: `record.state`'s `hasScript` or `hasTakes`, which the
/// engine looks up on a worker when a film opens and again while it is open. False until the first answer.
fn film_uses(app: &mut FilmcraftApp, ctx: &egui::Context) -> bool {
    if !app.project_open() || app.session.path.is_none() {
        return false;
    }
    let (script, takes) = filmcraft_engine::hyprcut_record::uses(&mut app.session);
    if script.is_none() || takes.is_none() {
        // the worker answers in a moment: look again then, not only on the next input
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    script == Some(true) || takes == Some(true)
}

/// Whether the top bar names Record now.
pub fn shown(app: &mut FilmcraftApp, ctx: &egui::Context) -> bool {
    on() || crate::hyprcut_record::on(app) || film_uses(app, ctx)
}

/// Hook, `menus::invoke_command`: `hyprcut.recordTab` keeps the tab or lets it follow the film.
pub fn command(app: &mut FilmcraftApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if id != COMMAND || !crate::hyprcut::enabled() {
        return None;
    }
    let want = match params.get("show") {
        None | Some(Value::Null) => !on(),
        Some(Value::Bool(b)) => *b,
        Some(_) => return Some(Err(tl!("show must be true or false").to_string())),
    };
    set(want);
    app.status(if want {
        tl!("The Record tab stays in the top bar").to_string()
    } else {
        tl!("The Record tab shows for a film with a script or takes; Start always has Record").to_string()
    });
    Some(Ok(json!({"show": want})))
}
