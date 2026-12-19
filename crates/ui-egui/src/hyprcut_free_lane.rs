//! Sound dropped past the top video track lands where nothing is in its way (Jesper Makes fork).
//!
//! A clip dropped above the top video track makes a new video track; stock puts its sound on the
//! audio track of the same number, over whatever is already there at that time. Ours looks from
//! that track down for the first run of unlocked audio tracks that are empty over the drop, and
//! makes a new audio track when none is free. Before the 16 Dec merge this lived in the old
//! `interact.rs`; it is now two hooks in `panels/timeline/drops.rs` (the preview and the place).

use filmcraft_project::{Sequence, Track};
use filmcraft_time::Tick;

/// The first audio track index from the one stock uses on, where `lanes` tracks in a row are
/// unlocked and empty over `t .. t + dur`; `None` = a new track. Stock's own answer when the skin
/// is off.
pub fn audio_lane(seq: &Sequence, lanes: usize, t: Tick, dur: Tick) -> Option<usize> {
    let from = seq.video_tracks.len();
    let stock = (from < seq.audio_tracks.len()).then_some(from);
    if !crate::hyprcut::enabled() {
        return stock;
    }
    free(seq, from, lanes, t, dur)
}

fn free(seq: &Sequence, from: usize, lanes: usize, t: Tick, dur: Tick) -> Option<usize> {
    let end = t + dur;
    let clear = |track: &Track| !track.locked && !track.items.iter().any(|c| c.start < end && c.end() > t);
    let lanes = lanes.max(1);
    (from..seq.audio_tracks.len()).find(|&i| seq.audio_tracks.get(i..i.saturating_add(lanes)).is_some_and(|run| run.iter().all(clear)))
}
