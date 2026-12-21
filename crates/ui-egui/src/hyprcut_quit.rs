//! Hyprcut (Jesper Makes fork): closing the editor waits for a save or an export in flight, and
//! always ends the process (SAVE-1, 18 Dec 2026).
//!
//! [`close_path`] replaces the root window's close path (`framework::close_path`, one hook): every
//! frame it shows what the save worker finished ([`crate::hyprcut_save::poll`]). A close asked for
//! while a save writes, or while an export runs, is held: the status line says why, and the close
//! is asked for again once the file is on the drive or the export has ended (finished or cancelled
//! by the person). Nothing is killed. Then the save prompt gets its say, as before.
//!
//! [`on_exit`] (one hook, first line of `on_exit`) waits for any save still writing, and for the
//! narration takes the Record page has queued or could not write (RE-03).
//!
//! [`ends_now`] (one hook, the last lines of `main`) is the quit that did not quit (10 of 43 lab
//! runs, our design notes on save and quit, 18 Dec 2026). After the window closed, `main` returned and
//! the C library ran every exit handler, the GPU driver's among them, while frame workers were
//! still decoding: the driver tore itself down under them (`cuCtxPopCurrent failed (4)` in the
//! logs of 11 of the 13 runs that stayed) and the exit never finished. Making the frame workers end
//! first was not enough (2 of 120 still stayed: other threads hold the GPU too). So once the
//! window is gone and everything is saved, flushed and recorded, the process ends at once
//! (`filmcraft_platform::hyprcut_exit::exit_now`, called by `main` when [`ends_now`] says so),
//! without those handlers.

use std::cell::Cell;
use std::io::Write;
use std::time::Duration;

use craft::ui::shell::embed::{self, CloseDecision};

use crate::FilmcraftApp;

thread_local! {
    /// A close was held for a save or an export: ask for it again once that is done.
    static CLOSE_AFTER: Cell<bool> = const { Cell::new(false) };
}

/// What a close waits for, if anything.
fn waits_for(app: &mut FilmcraftApp) -> Option<String> {
    filmcraft_engine::hyprcut_record::poll(&mut app.session); // RE-03: narration takes count too
    if filmcraft_engine::hyprcut_save::busy() {
        Some(tl!("Saving the project, then closing…").to_string())
    } else if filmcraft_engine::hyprcut_record::writing(&app.session) {
        Some(tl!("Saving the narration takes, then closing…").to_string())
    } else if crate::jobs::running_export(app).is_some() {
        Some(tl!("An export is running: Tokigami closes when it is done. Cancel the export to close now.").to_string())
    } else {
        None
    }
}

/// The close path with the skin on (true: done here). Off, the stock close path runs.
pub fn close_path(ctx: &egui::Context, app: &mut FilmcraftApp) -> bool {
    if !crate::hyprcut::enabled() {
        return false;
    }
    crate::hyprcut_save::poll(app, ctx);
    crate::panels::script::hyprcut_script::poll(app, ctx); // picked script files, script exports and files
    if CLOSE_AFTER.get() {
        if waits_for(app).is_none() {
            CLOSE_AFTER.set(false);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            // an export reports no repaint of its own while the window is idle: look again soon
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
    embed::logic(ctx, || {
        crate::panels::script::hyprcut_script::commit_open(app); // the line being typed is part of the film
        if let Some(why) = waits_for(app) {
            CLOSE_AFTER.set(true);
            app.ui.status = why;
            ctx.request_repaint();
            return CloseDecision::Hold;
        }
        if crate::panels::save_prompts::intercept_quit(app, ctx) { CloseDecision::Hold } else { CloseDecision::Close }
    });
    true
}

/// First thing in `on_exit`: a save still writing lands before the session shuts down.
pub fn on_exit(app: &mut FilmcraftApp) {
    crate::hyprcut_agent::stop_at_quit(); // RE-08: no agent goes on working after the window closed
    if filmcraft_engine::hyprcut_save::busy() {
        log::info!("hyprcut quit: waiting for the save in flight");
        crate::hyprcut_save::finish_all(app);
    }
    // RE-03: a take queued or failed is written (or left in the rescue folder) before the end
    filmcraft_engine::hyprcut_record::finish_writes(&mut app.session);
    // B9: a clean film keeps the view he left (its side file, on this machine's own disk)
    if filmcraft_engine::hyprcut_view::keep_at_quit(&app.session) {
        log::info!("hyprcut quit: kept the film's view");
    }
    // FAT-04: a setting just changed (look, agent, fix choices) is on disk before the process ends
    if !filmcraft_engine::hyprcut_settings::flush(Duration::from_secs(2)) {
        log::warn!("hyprcut quit: a settings file was still being written");
    }
}

/// The last line of `main`, after the window closed (`window_ran`: it opened and ran) and the app
/// recorded how it ended: true when the process should end now, without the exit handlers
/// (`filmcraft_platform::hyprcut_exit::exit_now`), the log flushed first. False (and `main` ends as
/// before) with the skin off, when the window never ran, or with `HYPRCUT_QUIT_NOW=off`.
pub fn ends_now(window_ran: bool) -> bool {
    if !crate::hyprcut::enabled() || !window_ran || std::env::var_os("HYPRCUT_QUIT_NOW").is_some_and(|v| v == "off") {
        return false;
    }
    log::info!("hyprcut quit: the window is closed, the process ends");
    log::logger().flush();
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    true
}
