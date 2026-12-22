//! The fix card (Jesper Makes fork, 17 Dec 2026): what Fix the sound and Fix the colours
//! show, in the splash's look (`hyprcut_fold.rs`). FilmCraft does its work in silence; Tokigami
//! says what it is about to do, asks first where a guess could go wrong, and says what it is doing
//! while it works.
//!
//! One card, three moments:
//! 1. **Before**: the choices, each a plain sentence he can switch on or off, and the button that
//!    runs it, which has the keyboard: Enter runs, Escape closes, Tab walks the choices.
//! 2. **While it works**: the steps, the one it is on with the busy mark beside it and a line on how
//!    far, the done ones ticked; a bar, the clock and about how long is left; Stop (or Escape).
//! 3. **When it is done**: the card simply closes (no fold-away, Jesper hated it) and one line says
//!    what changed, on the work card corner (`hyprcut_work::note`) and the status line.
//!
//! The editor behind goes dark and takes no clicks while the card is up. Theme tokens only (the
//! palette). A screen reader hears each step once (a polite live region). The tools own their state
//! and call [`card`], [`switch`] and [`steps`] each frame.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use egui::{Color32, FontFamily, FontId, Rect, Stroke, pos2, vec2};

use crate::FilmcraftApp;

/// The card's width, at most.
pub const WIDTH: f32 = 640.0;
const SEAL: f32 = 56.0;

/// Tools working now, for the busy mark (`hyprcut_busy`).
static WORKING: AtomicUsize = AtomicUsize::new(0);
/// What the live region last said, per card, so a step is heard once.
static SAID: Mutex<Vec<(&'static str, String)>> = Mutex::new(Vec::new());

/// True while a fix runs (the busy mark moves).
pub fn running() -> bool {
    WORKING.load(Ordering::Relaxed) > 0
}

/// A fix starts or ends its work (pair every `true` with one `false`).
pub fn working(on: bool) {
    if on {
        WORKING.fetch_add(1, Ordering::Relaxed);
    } else {
        let _ = WORKING.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| Some(n.saturating_sub(1)));
    }
}

/// Where a step stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Done,
    Now,
    Todo,
}

/// One step of the work, in words.
pub struct Step {
    pub text: String,
    pub state: State,
}

/// The steps of a run, from the step it is on: the ones before are done, the ones after to do.
pub fn steps_at(texts: Vec<String>, now: usize) -> Vec<Step> {
    texts
        .into_iter()
        .enumerate()
        .map(|(i, text)| Step {
            text,
            state: if i < now {
                State::Done
            } else if i == now {
                State::Now
            } else {
                State::Todo
            },
        })
        .collect()
}

/// The card: the editor dims behind it, and in the middle a sheet in the splash's look with the
/// seal (moving while `live`), the title and the lead line, then `body`. `id` keys the card's
/// layers; pass the returned rectangle to [`named`] for its automation id.
pub fn card<R>(ctx: &egui::Context, id: &'static str, title: &str, lead: &str, body: impl FnOnce(&mut egui::Ui) -> R) -> (R, Rect) {
    let pal = crate::hyprcut::palette();
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique(("hyprcut-fix-card-veil", id))).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        ui.interact(screen, egui::Id::unique(("hyprcut-fix-card-veil-hit", id)), egui::Sense::click_and_drag());
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(170));
    });
    let width = WIDTH.min(screen.width() - 48.0).max(200.0);
    let area = egui::Area::new(egui::Id::unique(("hyprcut-fix-card", id)))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(pal.desk)
                .stroke(Stroke::new(2.0, pal.accent))
                .inner_margin(egui::Margin::same(24))
                .shadow(egui::epaint::Shadow { offset: [0, 8], blur: 32, spread: 4, color: Color32::from_black_alpha(200) })
                .show(ui, |ui| {
                    ui.set_width(width - 48.0);
                    ui.set_max_height(screen.height() - 96.0);
                    ui.horizontal(|ui| {
                        let (seal, _) = ui.allocate_exact_size(vec2(SEAL, SEAL), egui::Sense::hover());
                        crate::hyprcut_busy::paint_mark(ui.painter(), seal.min, SEAL);
                        ui.add_space(16.0);
                        ui.vertical(|ui| {
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new(title).font(FontId::new(20.0, FontFamily::Name("semibold".into()))).color(pal.text));
                            ui.add_space(2.0);
                            ui.add(egui::Label::new(egui::RichText::new(lead).size(13.0).color(pal.soft)).wrap());
                        });
                    });
                    ui.add_space(14.0);
                    body(ui)
                })
                .inner
        });
    ctx.move_to_top(area.response.layer_id);
    (area.inner, area.response.rect)
}

/// The card's automation entry, `hyprcut.<id>.card`: its label is the title and the lead line.
pub fn named(app: &mut FilmcraftApp, id: &str, rect: Rect, title: &str, lead: &str) {
    app.auto.add(&format!("hyprcut.{id}.card"), rect, &format!("{title}: {lead}"));
}

/// One choice: a checkbox whose label is the sentence that says what it does. `why_not`, when the
/// film gives it nothing to do, greys it out and says why. Its automation id is `id`; the caller
/// keeps the value and sends the change through its command.
pub fn switch(app: &mut FilmcraftApp, ui: &mut egui::Ui, on: &mut bool, id: &str, sentence: &str, why_not: Option<&str>) -> egui::Response {
    let pal = crate::hyprcut::palette();
    let label = match why_not {
        Some(why) => format!("{sentence} ({why})"),
        None => sentence.to_string(),
    };
    let text = egui::RichText::new(&label).size(14.0).color(if why_not.is_some() { pal.dim } else { pal.text });
    let r = ui.add_enabled(why_not.is_none(), egui::Checkbox::new(on, text));
    app.auto.add_response(id, &r, &label);
    ui.add_space(4.0);
    r
}

/// The two buttons at the foot: the one that does it (accent) and the other (Escape). The main
/// button takes the keyboard when the card opens, so Enter (or Space) runs it, by the
/// house rule for every dialog (`hyprcut_dialog_keys`: Enter presses the focused button; it would
/// otherwise focus Cancel). Returns (main clicked, other clicked). `main` is None to leave it out.
pub fn buttons(app: &mut FilmcraftApp, ui: &mut egui::Ui, main: Option<(&str, &str, bool)>, other: (&str, &str)) -> (bool, bool) {
    let pal = crate::hyprcut::palette();
    let mut out = (false, false);
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if let Some((label, id, enabled)) = main {
            let b = egui::Button::new(egui::RichText::new(label).color(pal.desk).strong()).fill(pal.accent).min_size(vec2(170.0, 32.0));
            let r = ui.add_enabled(enabled, b);
            // the keyboard goes to it the frame the card opens (not drawn the frame before), never
            // later: a click on a choice or the name field keeps the keyboard where it went
            // frames, not passes: a frame may run more than one pass
            let pass = ui.ctx().cumulative_frame_nr();
            let seen = egui::Id::unique(("hyprcut-fix-card-main", id));
            let last: Option<u64> = ui.ctx().data(|d| d.get_temp(seen));
            ui.ctx().data_mut(|d| d.insert_temp(seen, pass));
            if enabled && last.is_none_or(|l| l + 1 < pass) {
                r.request_focus();
            }
            app.auto.add_response(id, &r, label);
            out.0 = r.clicked();
        }
        let r = ui.add(egui::Button::new(other.0).min_size(vec2(100.0, 32.0)));
        app.auto.add_response(other.1, &r, other.0);
        out.1 = r.clicked();
    });
    if ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        out.1 = true;
    }
    out
}

/// The work: each step on its own line (ticked, the busy mark beside the one it is on, dim to do),
/// `line` under the step it is on, then the bar and `time`. Painted with labels, so a screen reader
/// reads them in order; the step it is on is also said once in a live region.
pub fn steps(ctx: &egui::Context, ui: &mut egui::Ui, key: &'static str, steps: &[Step], line: &str, fraction: Option<f32>, time: &str) {
    let pal = crate::hyprcut::palette();
    for s in steps {
        ui.horizontal(|ui| {
            let (mark, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
            match s.state {
                State::Done => {
                    ui.painter().text(mark.center(), egui::Align2::CENTER_CENTER, "✓", FontId::proportional(15.0), pal.accent);
                }
                State::Now => crate::hyprcut_busy::paint_mark(ui.painter(), mark.min + vec2(1.0, 1.0), 16.0),
                State::Todo => {
                    ui.painter().circle_filled(mark.center(), 2.5, pal.dim);
                }
            }
            ui.add_space(6.0);
            let colour = match s.state {
                State::Done => pal.soft,
                State::Now => pal.text,
                State::Todo => pal.dim,
            };
            let text = egui::RichText::new(&s.text).size(14.0).color(colour);
            ui.add(egui::Label::new(if s.state == State::Now { text.strong() } else { text }).wrap());
        });
        if s.state == State::Now && !line.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                ui.add(egui::Label::new(egui::RichText::new(line).size(12.5).color(pal.soft).monospace()).wrap());
            });
        }
        ui.add_space(4.0);
    }
    ui.add_space(10.0);
    bar(ui, fraction, ctx.input(|i| i.time));
    ui.add_space(4.0);
    ui.label(egui::RichText::new(time).size(12.0).color(pal.dim).monospace());
    if let Some(now) = steps.iter().find(|s| s.state == State::Now) {
        announce(ctx, key, &now.text);
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(40));
}

/// A slim bar the width of the card: filled to `fraction`, or a walking block while the work is
/// not counted yet, so it is plain the app is alive.
pub fn bar(ui: &mut egui::Ui, fraction: Option<f32>, now: f64) {
    let pal = crate::hyprcut::palette();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 0.0, pal.well);
    match fraction {
        Some(f) => {
            p.rect_filled(Rect::from_min_size(r.min, vec2(r.width() * f.clamp(0.0, 1.0), r.height())), 0.0, pal.accent);
        }
        None => {
            let at = ((now * 0.7).fract() as f32) * (r.width() - 60.0).max(0.0);
            p.rect_filled(Rect::from_min_size(pos2(r.min.x + at, r.min.y), vec2(60.0_f32.min(r.width()), r.height())), 0.0, pal.accent);
        }
    }
}

/// "running 0:42 · about 2 min left", or what is known so far.
pub fn time_line(elapsed: f64, fraction: Option<f32>) -> String {
    let run = tlf!("running {t}", t = crate::hyprcut_work::clock(elapsed));
    match fraction.and_then(|f| crate::hyprcut_work::time_left(elapsed, f)) {
        Some(left) => format!("{run} · {left}"),
        None if fraction.is_some() => format!("{run} · {}", tl!("working out how long")),
        None => format!("{run} · {}", tl!("counting the work")),
    }
}

/// The step it is on, said once to a screen reader.
fn announce(ctx: &egui::Context, key: &'static str, text: &str) {
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = !said.iter().any(|(k, t)| *k == key && t == text);
    if fresh {
        said.retain(|(k, _)| *k != key);
        said.push((key, text.to_string()));
    }
    ctx.accesskit_node_builder(egui::Id::unique(("hyprcut-fix-card-live", key)), |node| {
        node.set_role(egui::accesskit::Role::Status);
        node.set_live(if fresh { egui::accesskit::Live::Polite } else { egui::accesskit::Live::Off });
        node.set_label(text.to_string());
    });
}

/// Hook, `app/frame.rs`: the fix cards, after the panels.
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    crate::hyprcut_sound::show(app, ctx);
    crate::hyprcut_colorfix::show(app, ctx);
    crate::hyprcut_duck_card::show(app, ctx);
    crate::hyprcut_match_card::show(app, ctx);
}

/// Hook, `menus::invoke_command`: the fix cards' own commands (open, run), and Generate Keyframes
/// from a menu or `ui.menu.invoke` (the window's path; `engine.execute` keeps upstream's). Other
/// ids are not ours.
pub fn command(app: &mut FilmcraftApp, ctx: &egui::Context, id: &str, params: &serde_json::Value) -> Option<Result<serde_json::Value, String>> {
    crate::hyprcut_sound::command(app, ctx, id, params)
        .or_else(|| crate::hyprcut_colorfix::command(app, ctx, id, params))
        .or_else(|| crate::hyprcut_duck_card::take(app, ctx, id, params))
}

/// `one` when `n` is 1, else `many`: each a whole sentence of its own, so a card never says
/// "1 clips" and a translation can word the one and the many its own way.
pub fn count(n: impl TryInto<u64>, one: &str, many: String) -> String {
    if n.try_into().is_ok_and(|n| n == 1) { one.to_string() } else { many }
}

/// The card closed: its one line on what changed goes to the status line and the work card corner.
pub fn done(app: &mut FilmcraftApp, ctx: &egui::Context, key: &'static str, title: &str, line: String, took: f64) {
    crate::hyprcut_work::note(ctx, key, title, &line, took);
    app.ui.status = line;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_steps_before_the_one_it_is_on_are_done_and_the_rest_to_do() {
        let s = steps_at(vec!["find".into(), "measure".into(), "duck".into(), "set".into()], 1);
        let states: Vec<State> = s.iter().map(|s| s.state).collect();
        assert_eq!(states, [State::Done, State::Now, State::Todo, State::Todo]);
        assert!(steps_at(vec!["a".into(), "b".into()], 2).iter().all(|s| s.state == State::Done), "past the last, all done");
    }
}
