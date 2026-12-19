//! Tokigami's Start page, round two (Jesper Makes fork, 17 Dec 2026): the making steps fold away
//! under the recent films, and a Premiere project opens from the drop box.
//!
//! The steps (`hyprcut_workflow`) sit under one row, "from voice-over to finished film ▸". It is
//! folded once there are recent films, so the films come first; a brand-new user with none sees
//! the steps open, so the idea lands once. A click on the row, its key (m) or `hyprcut.start.steps`
//! switches it, and the choice is kept in `tokigami-start-steps` in the data folder.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use egui::{Align2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use filmcraft_engine::hyprcut_start::{FROM_PREMIERE, STEPS};
use serde_json::{Value, json};

use crate::FilmcraftApp;
use crate::hyprcut::Tokens;

const FILE: &str = filmcraft_engine::hyprcut_settings::START_STEPS;
/// The fold row's key on Start.
pub const KEY: egui::Key = egui::Key::M;

/// 0: never chosen (open only for a user with no recent films), 1: open, 2: folded.
static CHOSEN: AtomicU8 = AtomicU8::new(0);
static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Read the choice kept in the data folder `dir` (once, at start; `hyprcut_place::apply_defaults`).
pub fn load_from(dir: &Path) {
    let kept = filmcraft_engine::hyprcut_settings::read_text(dir, FILE);
    CHOSEN.store(parse(&kept), Ordering::Relaxed);
    if let Ok(mut d) = DIR.lock() {
        *d = Some(dir.to_path_buf());
    }
}

fn parse(kept: &str) -> u8 {
    match kept.trim() {
        "open" => 1,
        "folded" => 2,
        _ => 0,
    }
}

/// Whether the steps show: as chosen, else open only while there are no recent films.
fn is_open(chosen: u8, has_recent: bool) -> bool {
    match chosen {
        1 => true,
        2 => false,
        _ => !has_recent,
    }
}

/// Whether Start shows its steps now.
pub fn open(app: &FilmcraftApp) -> bool {
    is_open(CHOSEN.load(Ordering::Relaxed), !app.session.prefs.general.recent_projects.is_empty())
}

fn set(show: bool) {
    CHOSEN.store(if show { 1 } else { 2 }, Ordering::Relaxed);
    let dir = DIR.lock().ok().and_then(|d| d.clone());
    // the data folder is on the machine's own disk, as the Record tab's setting is
    if let Some(dir) = dir {
        filmcraft_engine::hyprcut_settings::keep(dir.join(FILE), if show { b"open\n".to_vec() } else { b"folded\n".to_vec() });
    }
}

/// `menus::route` hook: `hyprcut.start.steps {open?}` and `hyprcut.start.fromPremiere`.
pub fn command(app: &mut FilmcraftApp, _ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if !crate::hyprcut::enabled() {
        return None;
    }
    match id {
        STEPS => {
            let show = params.get("open").and_then(Value::as_bool).unwrap_or_else(|| !open(app));
            set(show);
            Some(Ok(json!({"open": show})))
        }
        FROM_PREMIERE => Some(if crate::hyprcut_import::open_premiere(app) {
            app.ui.mode = crate::state::Mode::Import; // the picker is drawn over Start
            Ok(json!({"picker": "premiere"}))
        } else {
            Err("the film picker could not start".into())
        }),
        _ => None,
    }
}

fn row_id() -> egui::Id {
    egui::Id::unique("hc-start-steps")
}

/// True while the fold row has the keyboard: Start's keys still work then.
pub fn owns_focus(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.focused()) == Some(row_id())
}

/// The fold row at `top`, from `left` to `right`: `── from voice-over to finished film ▸ ──── m`.
/// Returns its bottom edge.
pub fn fold_row(app: &mut FilmcraftApp, ui: &mut egui::Ui, p: &egui::Painter, left: f32, right: f32, top: f32, typing: bool) -> f32 {
    let pal = crate::hyprcut::palette();
    let ctx = ui.ctx().clone();
    let showing = open(app);
    let row = Rect::from_min_max(pos2(left, top), pos2(right, top + 28.0));
    let resp = ui.interact(row, row_id(), Sense::click());
    let label = format!("{} {}", tl!("from voice-over to finished film"), if showing { "▾" } else { "▸" });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, showing, &label));
    app.auto.add_response("home.steps", &resp, &label);
    let mid = row.center().y;
    let colour = if resp.hovered() || resp.has_focus() { pal.text } else { pal.dim };
    let g = p.layout_no_wrap(label, Tokens::ui(12.0), colour);
    let w = g.size().x;
    p.line_segment([pos2(left, mid), pos2(left + 14.0, mid)], Stroke::new(1.0, pal.raise));
    p.galley(pos2(left + 22.0, mid - g.size().y / 2.0), g, colour);
    let kr = Rect::from_center_size(pos2(right - 10.0, mid), vec2(20.0, 20.0));
    p.line_segment([pos2(left + 30.0 + w, mid), pos2(kr.min.x - 10.0, mid)], Stroke::new(1.0, pal.raise));
    p.rect_stroke(kr, 0.0, Stroke::new(1.0, pal.accent), StrokeKind::Inside);
    p.text(kr.center(), Align2::CENTER_CENTER, "m", Tokens::ui(12.0), pal.accent);
    crate::hyprcut_site::start_row(app, ui, p, kr.min.x, mid); // SITE-1: how it works
    if resp.has_focus() {
        p.rect_stroke(row.expand(2.0), 0.0, Stroke::new(1.5, pal.accent), StrokeKind::Outside);
    }
    let pressed = !typing && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, KEY));
    if resp.clicked() || pressed {
        let _ = crate::menus::invoke(app, &ctx, STEPS, json!({}));
    }
    row.max.y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_steps_open_for_a_new_user_and_fold_once_there_are_films() {
        assert!(is_open(parse(""), false), "no films yet: the steps show, so the idea lands");
        assert!(!is_open(parse(""), true), "recent films come first");
    }

    #[test]
    fn a_kept_choice_beats_the_default() {
        assert!(is_open(parse("open\n"), true));
        assert!(!is_open(parse("folded\n"), false));
    }
}
