// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: markers that ripple with the cut, and the ones a ripple must never lose (Jesper
//! Makes fork, RE-06, 19 Dec 2026).
//!
//! With the skin on, every new session has Markers ▸ Ripple Sequence Markers on (one line in
//! `Session::new`), so a ripple delete, extract or ripple trim moves the markers after it by the
//! length it took out, and a playhead note keeps pointing at the shot it was written about.
//!
//! Stock ripple deletes the markers inside the span it removes. Two kinds stay: playhead notes
//! (`hyprcut_note::is_note`, the user's words to the agent) and privacy markers named
//! [`BLUR_MARKER`] (a blur the converter could not bring over; the export guard counts them, so
//! losing one hides the warning). They move to the cut point instead. One hook, in
//! `sequence_tools::ripple_markers`, which every ripple path goes through.
//!
//! The cut sheet refuses to change or delete a [`BLUR_MARKER`] unless the call passes
//! `"blurMarkers": true` (`hyprcut_sheet`).

use filmcraft_project::Marker;
use filmcraft_time::Tick;

/// The name the converter (`tools/bench/rc2cut.py`) gives the marker of a blur it left out. The
/// export guard in `ui-egui` (`hyprcut_export_guard::MARKER`) holds the same words.
pub const BLUR_MARKER: &str = "BLUR NOT CONVERTED";

/// Whether the new-session default turns marker ripple on: with the skin.
pub fn ripple_by_default() -> bool {
    crate::hyprcut_export::on()
}

/// A privacy marker: named [`BLUR_MARKER`] (with or without a note after it).
pub fn is_blur(m: &Marker) -> bool {
    m.name.starts_with(BLUR_MARKER)
}

/// A marker a ripple keeps when its span is cut out: a note or a privacy marker.
pub fn kept_through_cut(m: &Marker) -> bool {
    crate::hyprcut_note::is_note(m) || is_blur(m)
}

/// Before a ripple removes `[cut, from)`: the kept markers inside it move to `from`, so the shift
/// that follows lands them on the cut point instead of deleting them. Stock with the skin off.
pub(crate) fn keep_in_cut(markers: &mut [Marker], cut: Tick, from: Tick) {
    if !crate::hyprcut_export::on() {
        return;
    }
    for m in markers.iter_mut().filter(|m| m.start >= cut && m.start < from && kept_through_cut(m)) {
        m.start = from;
    }
}

#[cfg(test)]
#[path = "hyprcut_marker_ripple_tests.rs"]
mod tests;
