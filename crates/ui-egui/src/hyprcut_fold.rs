//! The splash a film opens in (Tokigami plan step 4, Jesper Makes fork, 16 and 17 Dec 2026).
//!
//! While a film opens, a sheet of washi lies in the middle of the window, a card at most 760 by
//! 500 (never the whole screen, Jesper 16 Dec 2026): the seal in its folded space (the busy seal
//! while it loads), TOKIGAMI, 時を折る fold time, and under them the whole load: what opens and how
//! far, the counts (media, waveforms, thumbnails), the flavour line, the bar and the clock. It stays
//! until the film is all in and then simply closes, in the next frame. One card for the whole open:
//! the floating load box it once handed over to is gone (Jesper, 17 Dec 2026: two boxes, one after
//! the other, felt weird). It used to fold away like paper, or fade; Jesper saw it on his own machine the
//! same day: "it just looks stupid... It should just close when it's done." So it does, and the
//! setting that picked fold or fade is gone with it. The file keeps its old name.
//!
//! - It never makes him wait. It shows only when the load has already taken [`SHOW_AFTER`], so a
//!   quick open never flashes it; once on screen it stays at least [`HOLD`], so it is seen and not
//!   a flicker. Any key or click closes it at once; the key is taken before the panels run
//!   ([`before`]), so it does not also play or cut.
//! - It reads no file: the words come from the load's tracker (`hyprcut_brand::open_view`).
//! - In both looks; theme tokens only.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{FontFamily, FontId, Rect, Stroke, pos2, vec2};

use crate::FilmcraftApp;
use crate::hyprcut_brand::{OpenView, Stage};

/// A load still running after this long gets the splash (seconds).
const SHOW_AFTER: f64 = 0.15;
/// Once on screen, the splash stays at least this long (seconds).
const HOLD: f64 = 0.45;

static PHASE: Mutex<Phase> = Mutex::new(Phase::Idle { handled: f64::NEG_INFINITY });
/// The last words shown, for a splash whose load has said all it had to say.
static LAST: Mutex<Option<OpenView>> = Mutex::new(None);
/// A key was pressed while the splash was up (taken in [`before`], so it reaches nothing else).
static POKED: AtomicBool = AtomicBool::new(false);
/// The stage last announced to a screen reader, so it hears each stage once and not every percent.
static SAID: Mutex<Option<(f64, Stage)>> = Mutex::new(None);

// ------------------------------------------------------------------ when

/// Where the splash is. Each variant carries the start time of the load it is about, so one load
/// gets one splash.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    /// No splash. `handled`: the load the last splash was for.
    Idle { handled: f64 },
    /// On screen since `since`.
    Splash { load: f64, since: f64 },
}

/// What the splash needs to know about the open, each frame.
#[derive(Clone, Copy, Debug)]
struct Seen {
    /// The load now: its start time and its stage.
    load: Option<(f64, Stage)>,
    now: f64,
    /// A key or a click this frame.
    poke: bool,
}

/// One frame of the splash's life.
fn step(phase: Phase, s: Seen) -> Phase {
    match phase {
        Phase::Idle { handled } => match s.load {
            Some((started, stage)) if stage != Stage::Ready && started != handled && s.now - started >= SHOW_AFTER => {
                Phase::Splash { load: started, since: s.now }
            }
            _ => phase,
        },
        Phase::Splash { load, since } => match s.load.filter(|l| l.0 == load) {
            _ if s.poke => Phase::Idle { handled: load },
            Some((_, Stage::Opening | Stage::Loading)) => phase,
            // in, or gone: close, once it has been seen
            _ if s.now - since >= HOLD => Phase::Idle { handled: load },
            _ => phase,
        },
    }
}

fn phase() -> Phase {
    *PHASE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Hook, `hyprcut_brand::tick`, before the panels: while the splash is up, a key press is taken
/// here, so it only closes the splash and does not also play, cut or type in the editor.
pub fn before(ctx: &egui::Context) {
    if !matches!(phase(), Phase::Splash { .. }) {
        return;
    }
    let pressed = ctx.input_mut(|i| {
        let pressed = i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. }));
        if pressed {
            i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
        }
        pressed
    });
    if pressed {
        POKED.store(true, Ordering::Relaxed);
    }
}

// ------------------------------------------------------------------ the sheet

/// Where the sheet sits in `screen`: a card in the middle, at most 760 by 500.
fn card(screen: Rect) -> Rect {
    let size = vec2((screen.width() - 48.0).min(760.0), (screen.height() - 48.0).min(500.0)).max(vec2(1.0, 1.0));
    Rect::from_center_size(screen.center(), size)
}

/// The splash itself on `r`: the seal in its folded space, the name, the tag line, and the whole
/// load under them.
fn paint_sheet(p: &egui::Painter, r: Rect, view: &OpenView, now: f64) {
    let pal = crate::hyprcut::palette();
    let p = &p.with_clip_rect(r.expand(2.0));
    let ready = view.stage == Stage::Ready;
    p.rect_filled(r, 0.0, pal.desk);
    p.rect_stroke(r, 0.0, Stroke::new(2.0, if ready { pal.raise } else { pal.accent }), egui::StrokeKind::Inside);
    let cx = r.center().x;
    let seal = (r.height() * 0.2).clamp(48.0, 112.0);
    let mid = pos2(cx, r.min.y + r.height() * 0.28);
    crate::hyprcut_look::folded_space(p, mid, r.height().min(r.width()) * 0.40, seal * 0.72);
    let at = mid - vec2(seal / 2.0, seal / 2.0);
    if ready {
        crate::hyprcut_brand::paint_mark(p, at, seal); // at rest once the film is in
    } else {
        crate::hyprcut_busy::paint_mark(p, at, seal); // moves while it loads
    }
    let ctx = p.ctx();
    let mut y = mid.y + seal / 2.0 + seal * 0.36;
    let word = FontId::new(seal * 0.28, FontFamily::Name("semibold".into()));
    let gap = seal * 0.17;
    let ww = crate::hyprcut_look::spaced_width(ctx, "TOKIGAMI", &word, gap);
    crate::hyprcut_look::spaced(p, pos2(cx - ww / 2.0, y), "TOKIGAMI", word, pal.text, gap);
    y += seal * 0.36;
    let tag_font = FontId::monospace(14.0);
    let jh = 20.0;
    let tw = crate::hyprcut_look::spaced_width(ctx, crate::hyprcut_look::TAG, &tag_font, 5.0);
    let line = crate::hyprcut_look::tag_jp_width(jh) + 14.0 + tw;
    let jw = crate::hyprcut_look::paint_tag_jp(p, pos2(cx - line / 2.0, y), jh, pal.accent);
    crate::hyprcut_look::spaced(p, pos2(cx - line / 2.0 + jw + 14.0, y), crate::hyprcut_look::TAG, tag_font, pal.accent, 5.0);

    // the load, at the foot of the sheet: what and how far, the counts, the flavour line, the bar
    let pad = 36.0;
    let bar = Rect::from_min_max(pos2(r.min.x + pad, r.max.y - 34.0), pos2(r.max.x - pad, r.max.y - 30.0));
    let text = p.with_clip_rect(Rect::from_min_max(pos2(bar.min.x, r.min.y), pos2(bar.max.x, r.max.y)));
    let small = FontId::monospace(11.5);
    let title_y = bar.min.y - 88.0;
    let clock = text.text(pos2(bar.max.x, title_y), egui::Align2::RIGHT_CENTER, &view.time, small.clone(), pal.dim);
    text.with_clip_rect(Rect::from_min_max(pos2(bar.min.x, r.min.y), pos2(clock.min.x - 12.0, r.max.y))).text(
        pos2(bar.min.x, title_y),
        egui::Align2::LEFT_CENTER,
        &view.title,
        FontId::new(16.0, FontFamily::Name("semibold".into())),
        pal.text,
    );
    if !view.detail.is_empty() {
        text.text(pos2(bar.min.x, title_y + 26.0), egui::Align2::LEFT_CENTER, &view.detail, small, pal.soft);
    }
    text.text(pos2(bar.min.x, title_y + 52.0), egui::Align2::LEFT_CENTER, &view.quip, FontId::proportional(13.0), if ready { pal.accent } else { pal.soft });
    p.rect_filled(bar, 0.0, pal.well);
    match view.fraction {
        Some(f) => {
            p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * f.clamp(0.0, 1.0), bar.height())), 0.0, pal.accent);
        }
        None => {
            // not counted yet: a short stretch of the bar walks, so it is plain the app is alive
            let at = ((now * 0.7).fract() as f32) * (bar.width() - 60.0);
            p.rect_filled(Rect::from_min_size(pos2(bar.min.x + at, bar.min.y), vec2(60.0, bar.height())), 0.0, pal.accent);
        }
    }
}

/// A screen reader hears each stage once (a polite live region), not every percent.
fn announce(ctx: &egui::Context, r: Rect, view: &OpenView) {
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = *said != Some((view.started, view.stage));
    *said = Some((view.started, view.stage));
    let title = view.title.split(" · ").next().unwrap_or(&view.title).to_string();
    ctx.accesskit_node_builder(egui::Id::unique("hyprcut-fold-live"), |node| {
        node.set_role(egui::accesskit::Role::Status);
        node.set_live(if fresh { egui::accesskit::Live::Polite } else { egui::accesskit::Live::Off });
        node.set_label(title);
        node.set_bounds(egui::accesskit::Rect { x0: f64::from(r.min.x), y0: f64::from(r.min.y), x1: f64::from(r.min.x + 1.0), y1: f64::from(r.min.y + 1.0) });
    });
}

// ------------------------------------------------------------------ each frame

/// Hook, `app/frame.rs`, after the panels: the splash, with its load, over everything.
pub fn show(app: &mut FilmcraftApp, ctx: &egui::Context) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let now = ctx.input(|i| i.time);
    let view = crate::hyprcut_brand::open_view(app, now);
    if let Some(v) = &view {
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(v.clone());
    }
    let r = card(ctx.content_rect());
    let click = ctx.input(|i| i.pointer.any_pressed());
    let poke = POKED.swap(false, Ordering::Relaxed) || click;
    let phase = {
        let mut g = PHASE.lock().unwrap_or_else(|e| e.into_inner());
        *g = step(*g, Seen { load: view.as_ref().map(|v| (v.started, v.stage)), now, poke });
        *g
    };
    let Phase::Splash { load, .. } = phase else {
        // no splash (a quick load, or the film is in): the load is still readable by automation
        if let Some(v) = &view {
            app.auto.add("hyprcut.load", r, &v.label());
        }
        return;
    };
    // the words for this splash: the load's own while it runs, then the last it said
    let Some(sheet) =
        view.clone().filter(|v| v.started == load).or_else(|| LAST.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|v| v.started == load))
    else {
        return;
    };
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("hyprcut-fold")));
    paint_sheet(&painter, r, &sheet, now);
    // the card takes the clicks on itself: none lands on a button hidden under it
    egui::Area::new(egui::Id::unique("hyprcut-fold-cover")).order(egui::Order::Foreground).fixed_pos(r.min).interactable(true).show(ctx, |ui| {
        ui.allocate_rect(Rect::from_min_size(r.min, r.size()), egui::Sense::click_and_drag());
    });
    app.auto.add("hyprcut.load", r, &sheet.label());
    app.auto.add("hyprcut.splash", r, &format!("Tokigami: {}", sheet.title));
    announce(ctx, r, &sheet);
    ctx.request_repaint_after(std::time::Duration::from_millis(33));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(load: Option<(f64, Stage)>, now: f64) -> Seen {
        Seen { load, now, poke: false }
    }

    fn run(mut phase: Phase, frames: &[Seen]) -> Phase {
        for s in frames {
            phase = step(phase, *s);
        }
        phase
    }

    const IDLE: Phase = Phase::Idle { handled: f64::NEG_INFINITY };

    #[test]
    fn a_quick_open_never_shows_the_splash() {
        let end = run(IDLE, &[seen(Some((1.0, Stage::Opening)), 1.05), seen(Some((1.0, Stage::Ready)), 1.2), seen(None, 2.0)]);
        assert!(matches!(end, Phase::Idle { .. }));
    }

    #[test]
    fn it_stays_for_the_whole_load_then_closes_the_moment_the_film_is_in() {
        let shown = run(IDLE, &[seen(Some((1.0, Stage::Opening)), 1.0), seen(Some((1.0, Stage::Opening)), 1.3)]);
        assert!(matches!(shown, Phase::Splash { .. }));
        let loading = run(shown, &[seen(Some((1.0, Stage::Loading)), 3.0), seen(Some((1.0, Stage::Loading)), 30.0)]);
        assert!(matches!(loading, Phase::Splash { .. }), "it stays while media, waveforms and thumbnails load");
        let gone = step(loading, seen(Some((1.0, Stage::Ready)), 30.02));
        assert!(matches!(gone, Phase::Idle { .. }), "the frame the film is in, it is gone: no ready line held, no way out");
        assert!(matches!(step(gone, seen(Some((1.0, Stage::Loading)), 40.0)), Phase::Idle { .. }), "one load, one splash");
    }

    #[test]
    fn a_short_splash_is_seen_before_it_closes() {
        let shown = step(IDLE, seen(Some((1.0, Stage::Opening)), 1.2));
        let held = step(shown, seen(Some((1.0, Stage::Ready)), 1.3));
        assert!(matches!(held, Phase::Splash { .. }), "not a flicker");
        assert!(matches!(step(held, seen(Some((1.0, Stage::Ready)), 1.2 + HOLD + 0.01)), Phase::Idle { .. }));
    }

    #[test]
    fn a_key_or_click_closes_it_at_once() {
        let shown = run(IDLE, &[seen(Some((1.0, Stage::Loading)), 1.3)]);
        let poked = step(shown, Seen { poke: true, ..seen(Some((1.0, Stage::Loading)), 1.31) });
        assert!(matches!(poked, Phase::Idle { .. }));
    }
}
