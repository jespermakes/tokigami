//! Hyprcut: caption tracks follow every ripple, not only a ripple delete of clips.
//!
//! Upstream moves sync-locked caption tracks on insert, extract, a ripple delete of clips and (since
//! the 16 Dec merge) a ripple trim, but not when a gap closes (Ripple Delete on a gap): the
//! pictures and sound move and the captions stay behind. These are the hooks for that edit. A locked caption track,
//! or one with sync lock off, stays put, as a video or audio track would.

use filmcraft_project::Sequence;
use filmcraft_time::TimeRange;

use crate::captions;

/// The sync-locked, unlocked caption tracks: the ones a ripple moves.
fn rippling(seq: &mut Sequence) -> impl Iterator<Item = &mut filmcraft_project::CaptionTrack> {
    seq.caption_tracks.iter_mut().filter(|c| !c.locked && c.sync_lock)
}

/// The caption track that keeps `gap` from closing: one that would lose a whole caption lying
/// inside it. A caption that only reaches into the gap is shortened instead, as a ripple delete
/// does. Gives the track's name, for the "in the way" message.
pub(crate) fn in_the_way(seq: &Sequence, gap: TimeRange) -> Option<String> {
    seq.caption_tracks
        .iter()
        .filter(|c| !c.locked && c.sync_lock)
        .find(|c| c.captions.iter().any(|x| x.start >= gap.start && x.end() <= gap.end()))
        .map(|c| c.name.clone())
}

/// A gap closed: later captions move up by its length.
pub(crate) fn close_gap(seq: &mut Sequence, gap: TimeRange) {
    for ct in rippling(seq) {
        captions::extract_range(ct, gap);
    }
}
