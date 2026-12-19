//! Zoom on the playhead with the wheel (Jesper Makes fork; rebuilt on the craft timeline 16 Dec 2026).
//!
//! In Hyprcut, Ctrl+wheel and Alt+wheel over the timeline's time area zoom, and the playhead goes
//! to the middle of the view (stock: Alt+wheel zooms about the pointer, Ctrl+wheel scrolls
//! sideways; Shift+wheel still scrolls sideways). The `=` and `-` keys and the zoom bar's handles
//! are the panel's own: they zoom about the playhead and keep it where it is on screen.
//!
//! The panel reads the wheel through craft's wheel service, which splits a frame's wheel input
//! before any pass plugin runs, so the turns are taken earlier still, from the frame's raw input
//! ([`take`], in the app's `raw_input_hook`). Input a control client injects arrives after that
//! hook and is not taken: under `--control-input-only` the wheel is the panel's own. Hooks:
//! `app.rs` ([`take`]), `panels/timeline.rs` ([`apply`]); nothing with the skin off.

use egui::{Event, MouseWheelUnit, Rect};
use filmcraft_project::Sequence;
use filmcraft_time::Tick;

use crate::FilmcraftApp;

/// One wheel reading's zoom: `e^(dy * 0.01)`, within half to double. Close to the panel's own
/// Alt+wheel (`1 + dy * 0.01`) for a small turn, but a turn down undoes the same turn up, so in
/// then out lands where it began (with `1 + x` it did not: 1.4 x 0.6 = 0.84).
pub fn wheel_factor(points: f32) -> f64 {
    (f64::from(points) * 0.01).clamp(-std::f64::consts::LN_2, std::f64::consts::LN_2).exp()
}

/// Wheel points of one reading of `unit`.
fn points(unit: MouseWheelUnit, delta: f32, page: f32) -> f32 {
    match unit {
        MouseWheelUnit::Point => delta,
        MouseWheelUnit::Line => delta * 40.0,
        MouseWheelUnit::Page => delta * page,
    }
}

/// The view after one zoom by `factor` with the playhead `at` in the middle of a time area `width`
/// points wide, over content that ends at `end`.
pub fn zoomed(view: craft::timeline::TimeView, factor: f64, at: Tick, width: f32, end: Tick) -> craft::timeline::TimeView {
    let mut v = view;
    v.zoom_about_within(factor, at, width, end);
    let half = Tick::from_seconds_f64(f64::from(width) / 2.0 / v.points_per_second.max(1e-9));
    v.start = (at - half).clamp(Tick::ZERO, v.max_start(end, width));
    v
}

/// The wheel claimed this pass, and where the time area was last pass.
#[derive(Default)]
pub struct Wheel {
    area: Option<(egui::ViewportId, egui::LayerId, Rect)>,
    pending: f64,
}

impl egui::Plugin for Wheel {
    fn debug_name(&self) -> &'static str {
        "hyprcut.timeline.wheel_zoom"
    }
}

/// Hook, `app.rs` `raw_input_hook`, before egui and craft's wheel service see the frame's input:
/// take the Ctrl/Alt wheel turns over the time area (last pass's), to zoom by in [`apply`].
pub fn take(ctx: &egui::Context, raw: &mut egui::RawInput) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let wheel = ctx.plugin_or_default::<Wheel>();
    let mut wheel = wheel.lock();
    let Some((viewport, layer, area)) = wheel.area else { return };
    if raw.viewport_id != viewport {
        return;
    }
    let zooms = |m: &egui::Modifiers| (m.ctrl || m.command || m.alt) && !m.shift;
    if !raw.events.iter().any(|e| matches!(e, Event::MouseWheel { modifiers, .. } if zooms(modifiers))) {
        return;
    }
    let page = area.height().max(1.0);
    let mut pointer = ctx.input(|i| i.pointer.latest_pos());
    let mut factor = 1.0;
    raw.events.retain(|e| match e {
        Event::PointerMoved(p) => {
            pointer = Some(*p);
            true
        }
        Event::MouseWheel { unit, delta, modifiers, .. } if zooms(modifiers) => {
            let over = pointer.is_some_and(|p| area.contains(p) && ctx.layer_id_at(p) == Some(layer));
            if !over {
                return true;
            }
            let dy = if delta.y != 0.0 { delta.y } else { delta.x };
            factor *= wheel_factor(points(*unit, dy, page));
            false
        }
        _ => true,
    });
    if factor.is_finite() && (factor - 1.0).abs() > 1e-6 {
        wheel.pending = if wheel.pending == 0.0 { factor } else { wheel.pending * factor };
    }
}

/// Hook, `panels/timeline.rs`, before the panel shows: zoom by the wheel claimed this pass, then
/// remember where the time area is (`layout`, last pass's), for the next pass's claim.
pub fn apply(app: &mut FilmcraftApp, ctx: &egui::Context, layer: egui::LayerId, seq: &Sequence, layout: Option<&crate::hyprcut_tl_layout::Layout>) {
    let wheel = ctx.plugin_or_default::<Wheel>();
    let mut wheel = wheel.lock();
    let pending = std::mem::take(&mut wheel.pending);
    let Some(layout) = layout.filter(|_| crate::hyprcut::enabled()) else {
        wheel.area = None;
        return;
    };
    // the ruler zooms too, as the stock wheel does over it
    wheel.area = Some((ctx.viewport_id(), layer, layout.content.union(layout.ruler)));
    if pending == 0.0 {
        return;
    }
    let width = layout.content.width();
    let tv = &mut app.ui.timeline;
    tv.time = zoomed(tv.time, pending, app.session.playhead(), width, seq.duration());
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(start: f64, pps: f64) -> craft::timeline::TimeView {
        craft::timeline::TimeView::new(Tick::from_seconds_f64(start), pps)
    }

    /// The wheel zooms with the playhead in the middle, wherever it was on screen.
    #[test]
    fn hyprcut_a_wheel_zoom_puts_the_playhead_in_the_middle() {
        let at = Tick::from_seconds_f64(60.0);
        let end = Tick::from_seconds_f64(600.0);
        let before = view(55.0, 40.0); // the playhead near the left edge of an 800-point area
        let after = zoomed(before, 2.0, at, 800.0, end);
        assert!(after.points_per_second > before.points_per_second, "a turn up zooms in");
        let x = after.x_of(at, 0.0);
        assert!((x - 400.0).abs() < 1.0, "the playhead sits in the middle, at {x}");
        let out = zoomed(before, 0.5, at, 800.0, end);
        assert!(out.points_per_second < before.points_per_second, "a turn down zooms out");
    }

    /// Wheel in by some turns, then out by the same turns: the zoom is back where it was.
    #[test]
    fn hyprcut_wheel_in_then_out_restores_the_zoom() {
        for pts in [3.0_f32, 40.0, 120.0, 400.0] {
            let there = (0..5).map(|_| wheel_factor(pts)).product::<f64>();
            let back = (0..5).map(|_| wheel_factor(-pts)).product::<f64>();
            assert!((there * back - 1.0).abs() < 1e-9, "{pts} points in then out ends at {}", there * back);
            assert!(wheel_factor(pts) > 1.0 && wheel_factor(-pts) < 1.0);
        }
    }

    /// Near the film's start the view cannot go before zero: the playhead then stays left of the middle.
    #[test]
    fn hyprcut_the_view_never_starts_before_zero() {
        let after = zoomed(view(0.0, 40.0), 0.5, Tick::from_seconds_f64(1.0), 800.0, Tick::from_seconds_f64(600.0));
        assert!(after.start >= Tick::ZERO);
        assert!(after.x_of(Tick::from_seconds_f64(1.0), 0.0) < 400.0);
    }
}
