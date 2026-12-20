//! The monitor's time strip settles when nothing moves (Jesper Makes fork, 19 Dec 2026).
//!
//! Stock, a fitted strip (no zoom of its own) is handed `TimelineView::origin_fit` over the whole
//! width each pass, but the video look fits it to the width less its docked zoom bar
//! (`fit_gutter`) and writes that view back. `save_view` drops the corrected view (a fitted strip
//! keeps no zoom), so the next pass hands the uncorrected one again. The view's zoom ease
//! (`timeline.zoom` in `TimelineView::shown`) is retargeted between the two every pass, never
//! settles, and asks for the next frame: an idle editor repainted at the screen's rate (85% of
//! a core on an i7-10510U).
//!
//! Here the strip keeps the view it corrected to, for as long as its origin, end and width hold,
//! and is handed that one: the handed view is the kept view, the ease settles and the window
//! sleeps. Hooks: `panels/monitor_time.rs` ([`held`] in `time_view`, [`keep`] after `save_view`);
//! nothing with the skin off.

use craft::timeline::TimeView;
use filmcraft_time::Tick;

use crate::panels::monitor::Which;

/// What a fitted strip corrected its view to, and the origin, end and width it was fitted over.
#[derive(Clone, Copy, PartialEq)]
struct Kept {
    origin: Tick,
    end: Tick,
    width: f32,
    view: TimeView,
}

fn slot(which: Which) -> egui::Id {
    egui::Id::unique(("hyprcut.stripFit", which == Which::Source))
}

/// The view the fitted strip of `which` corrected to over `origin..end` in `width`, if it still holds.
pub fn held(ctx: &egui::Context, which: Which, origin: Tick, end: Tick, width: f32) -> Option<TimeView> {
    if !crate::hyprcut::enabled() {
        return None;
    }
    let kept: Kept = ctx.data(|d| d.get_temp(slot(which)))?;
    (kept.origin == origin && kept.end == end && kept.width == width).then_some(kept.view)
}

/// After the strip's pass: keep the view a fitted strip showed; a strip with a zoom of its own keeps none.
pub fn keep(ctx: &egui::Context, which: Which, origin: Tick, end: Tick, width: f32, view: TimeView, fitted: bool) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let valid = view.points_per_second.is_finite() && view.points_per_second > 0.0;
    ctx.data_mut(|d| {
        if fitted && valid {
            d.insert_temp(slot(which), Kept { origin, end, width, view });
        } else {
            d.remove::<Kept>(slot(which));
        }
    });
}
