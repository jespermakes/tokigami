//! The busy mark (Jesper Makes fork, 17 Dec 2026; the frame mark since 21 Dec 2026): while
//! Tokigami works, the mark moves, the way a spinning watch or a ring told you an old Mac or
//! Windows was busy. The frame's folded corner breathes, folding further and back
//! ([`crate::hyprcut_fold_look::paint_mark`]). The seal had seven animations to choose from; the
//! frame has one, so the choice went with the seal.
//!
//! - When: a film opens, a one-click job runs (the work card), or an export runs.
//! - Where: the mark in the top bar, on the work card, on the splash, and a small mark beside the
//!   pointer while it is over the window.
//! - The setting: command `hyprcut.busySeal` (`{"pointer":false}` keeps the pointer plain;
//!   `{"show":5}` plays it for five seconds; with neither, the pointer's mark turns on or off), View
//!   ▸ Busy Mark, Ctrl+Alt+Shift+B. Kept in `tokigami-busy-seal` in the data folder.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use egui::{Pos2, vec2};
use serde_json::{Value, json};

use crate::FilmcraftApp;

/// The command id (registered in the engine, `filmcraft_engine::hyprcut_busy`).
pub const COMMAND: &str = filmcraft_engine::hyprcut_busy::BUSY_SEAL;
/// The file in the data folder that keeps the setting.
const FILE: &str = filmcraft_engine::hyprcut_settings::BUSY_SEAL;
/// The pointer's mark, in points, and where it sits from the pointer's tip.
const POINTER_MARK: f32 = 20.0;
const POINTER_AT: egui::Vec2 = vec2(16.0, 18.0);

struct State {
    pointer: bool,
    dir: Option<PathBuf>,
    /// When the busy spell running now started.
    spell: Option<f64>,
    /// `{"show": s}` asked for a spell until this time; NEG_INFINITY when not.
    show_until: f64,
    /// `{"show": s}` came in and waits for the next frame's clock.
    show_for: Option<f64>,
}

static STATE: Mutex<State> = Mutex::new(State { pointer: true, dir: None, spell: None, show_until: f64::NEG_INFINITY, show_for: None });

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.lock().ok().map(|mut s| f(&mut s))
}

/// Read the setting kept in the data folder `dir` (once, at start; `hyprcut_place::apply_defaults`).
/// `pointer off` on any line keeps the pointer plain; a first line naming one of the seal's
/// animations, from before the frame mark, is ignored.
pub fn load_from(dir: &Path) {
    let kept = filmcraft_engine::hyprcut_settings::read_text(dir, FILE);
    let pointer = !kept.lines().any(|l| l.trim() == "pointer off");
    with(|s| {
        s.pointer = pointer;
        s.dir = Some(dir.to_path_buf());
    });
}

fn keep(s: &State) {
    if let Some(dir) = &s.dir {
        let text = format!("frame\n{}\n", if s.pointer { "pointer on" } else { "pointer off" });
        filmcraft_engine::hyprcut_settings::keep(dir.join(FILE), text.into_bytes());
    }
}

/// Hook, `menus::invoke_command`: `hyprcut.busySeal` sets the pointer's mark or plays the busy
/// mark now. Other ids are not ours.
pub fn command(app: &mut FilmcraftApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if id != COMMAND || !crate::hyprcut::enabled() {
        return None;
    }
    if params.get("seal").is_some() {
        return Some(Err(tl!("Tokigami has one busy mark now, the folding frame: there is no other to pick. Use pointer or show.").to_string()));
    }
    let pointer = params.get("pointer").and_then(Value::as_bool);
    let show = params.get("show").and_then(Value::as_f64).filter(|s| s.is_finite() && *s > 0.0).map(|s| s.min(60.0));
    // with nothing asked, the command turns the pointer's mark on or off
    let toggle = pointer.is_none() && show.is_none();
    let pointer = with(|s| {
        if let Some(p) = pointer {
            s.pointer = p;
        } else if toggle {
            s.pointer = !s.pointer;
        }
        if pointer.is_some() || toggle {
            keep(s);
        }
        if show.is_some() {
            s.show_for = show;
        }
        s.pointer
    })?;
    if toggle {
        app.status(if pointer { tl!("The busy mark beside the pointer: on") } else { tl!("The busy mark beside the pointer: off") }.to_string());
    }
    Some(Ok(json!({"pointer": pointer, "showing": show})))
}

/// What the app is busy with now, if anything: a film opening, a work card job, an export.
fn working(app: &FilmcraftApp) -> bool {
    crate::hyprcut_brand::loading() || crate::hyprcut_work::running() || crate::hyprcut_fix_card::running() || crate::jobs::running_export(app).is_some()
}

/// Hook, once a frame (`app/frame.rs`): start or end the busy spell, keep the mark moving, and
/// put the small mark beside the pointer.
pub fn tick(app: &FilmcraftApp, ctx: &egui::Context) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let now = ctx.input(|i| i.time);
    let busy = working(app);
    let Some((spell, pointer)) = with(|s| {
        if let Some(d) = s.show_for.take() {
            s.show_until = now + d;
        }
        let on = busy || now < s.show_until;
        match (on, s.spell) {
            (true, None) => s.spell = Some(now),
            (false, Some(_)) => s.spell = None,
            _ => {}
        }
        (s.spell, s.pointer)
    }) else {
        return;
    };
    let Some(started) = spell else {
        return;
    };
    ctx.request_repaint_after(std::time::Duration::from_millis(33));
    // only over the editor itself: over a card, a menu or a tooltip the mark would sit on their
    // words (it covered "clips" on the fix card), and a card shows its own mark at work
    if pointer && let Some(at) = ctx.pointer_hover_pos().filter(|at| over_the_editor(ctx, *at)) {
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("hyprcut-busy-pointer")));
        crate::hyprcut_fold_look::paint_mark(&painter, at + POINTER_AT, POINTER_MARK, Some(now - started));
    }
}

/// True when `at` is over the editor's own panels and windows, not over something drawn on top of
/// them (a card, a popup, a tooltip, which are Foreground and up).
fn over_the_editor(ctx: &egui::Context, at: Pos2) -> bool {
    ctx.layer_id_at(at).is_none_or(|l| l.order < egui::Order::Foreground)
}

/// How far into the busy spell running now (seconds). None when idle.
pub fn now(ctx: &egui::Context) -> Option<f64> {
    let t = ctx.input(|i| i.time);
    with(|s| s.spell.map(|started| t - started)).flatten()
}

/// Hook for every place the mark sits: moving while Tokigami works, still otherwise.
pub fn paint_mark(painter: &egui::Painter, min: Pos2, side: f32) {
    crate::hyprcut_fold_look::paint_mark(painter, min, side, now(painter.ctx()));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pointer's mark keeps off a card drawn over the editor (it once sat on the fix card's
    /// "clips"), and still shows over the editor itself.
    #[test]
    fn the_pointer_mark_keeps_off_a_card() {
        let ctx = egui::Context::default();
        let input = || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))), ..Default::default() };
        for _ in 0..2 {
            ctx.run_ui(input(), |ui| {
                ui.allocate_space(ui.available_size());
                egui::Area::new(egui::Id::unique("card")).order(egui::Order::Foreground).fixed_pos(Pos2::new(200.0, 200.0)).show(ui.ctx(), |ui| {
                    ui.allocate_space(vec2(300.0, 150.0));
                });
            })
            .textures_delta
            .clear();
        }
        assert!(!over_the_editor(&ctx, Pos2::new(300.0, 260.0)), "over the card");
        assert!(over_the_editor(&ctx, Pos2::new(60.0, 60.0)), "over the editor");
    }
}
