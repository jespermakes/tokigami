//! The window title in the header (Jesper Makes fork, firstrun 18 Dec 2026).
//!
//! The header shows the film's name in the gap between the menus and the workspace switcher. On a
//! narrow window that gap is smaller than the name and the framework cuts it: "Toki…", or just
//! "…" with the agent's button in the bar. A cut name tells a stranger nothing, so with the skin on
//! the name is left out when it does not fit, and shows again as soon as the gap holds it. The bar
//! keeps the whole name as its accessible name either way (`header.rs` sets it as the bar's
//! label), so a screen reader still hears which film is open.
//!
//! The gap is the one the bar left last pass (`note_gap`, at the end of the leading content); a
//! change in the answer asks for one more pass, so a resized window shows the right title at once.

use egui::{Color32, FontId, Id};

/// Points the name may want past its measured width (rounding, the face's side bearings).
const SLACK: f32 = 4.0;

fn gap_id() -> Id {
    Id::unique("hyprcut.header.gap")
}

fn shown_id() -> Id {
    Id::unique("hyprcut.header.title_shown")
}

/// Whether a name `width` wide is shown in a gap `free` wide.
fn fits(width: f32, free: Option<f32>) -> bool {
    free.is_none_or(|free| width + SLACK <= free)
}

/// The width of `text` in the title's type (the body role, the interface face).
fn width_of(ui: &egui::Ui, text: &str) -> f32 {
    let size = craft::ui::runtime::env::Env::of(ui).tokens.typography.body.size;
    ui.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::PLACEHOLDER).size().x)
}

/// Hook, `header.rs`: the title to show for the film named `text`; empty with the skin on when the
/// gap the bar left last pass does not hold it whole.
pub fn fitted(ui: &egui::Ui, text: &str) -> String {
    if !crate::hyprcut::enabled() || text.is_empty() {
        return text.to_owned();
    }
    let free = ui.ctx().data(|d| d.get_temp::<f32>(gap_id()));
    let width = width_of(ui, text);
    ui.ctx().data_mut(|d| d.insert_temp(shown_id(), width));
    if fits(width, free) { text.to_owned() } else { String::new() }
}

/// Hook, `header.rs`, at the end of the bar's leading content: note the room left for the title,
/// less the bar's `margin` at both ends, and ask for another pass when the title's answer changes.
pub fn note_gap(ui: &egui::Ui, margin: Option<f32>) {
    if !crate::hyprcut::enabled() {
        return;
    }
    let free = (ui.available_width() - 2.0 * margin.unwrap_or_default()).max(0.0);
    let (last, width) = ui.ctx().data_mut(|d| {
        let last = d.get_temp::<f32>(gap_id());
        d.insert_temp(gap_id(), free);
        (last, d.get_temp::<f32>(shown_id()))
    });
    if let Some(width) = width
        && fits(width, last) != fits(width, Some(free))
    {
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyprcut_a_name_shows_only_where_the_gap_holds_it_whole() {
        assert!(fits(120.0, Some(200.0)));
        assert!(!fits(120.0, Some(110.0)), "a name wider than the gap is left out, not cut");
        assert!(!fits(120.0, Some(121.0)), "a name that only just touches both ends is left out too");
        assert!(fits(120.0, None), "before the bar was measured the name shows");
    }
}
