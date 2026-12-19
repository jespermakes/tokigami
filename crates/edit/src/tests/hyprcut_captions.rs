//! Hyprcut: a caption stays on the clip it captions through a gap close and a ripple trim.

use super::*;

/// V1: `a` [0,10), a gap, `b` [25,35); a caption under each on a sync-locked caption track.
fn film() -> (Fx, TrackId, ClipId, TrackId) {
    let mut fx = Fx::new();
    let v1 = fx.v(0);
    fx.put(v1, 0, 10, 0);
    let b = fx.put(v1, 25, 10, 0);
    let c1 = fx.add_caption_track("C1", CaptionFormat::Subtitle);
    fx.add_caption(c1, 1, 8, "under a");
    fx.add_caption(c1, 26, 8, "under b");
    (fx, v1, b, c1)
}

fn start_of(fx: &Fx, clip: ClipId) -> i64 {
    R.frame_at(fx.seq.find_item(clip).unwrap().1.start)
}

fn caption_start(fx: &Fx, track: TrackId, text: &str) -> i64 {
    fx.caption_spans(track).into_iter().find(|c| c.2 == text).unwrap().0
}

#[test]
fn closing_a_gap_takes_the_captions_along() {
    let (mut fx, v1, b, c1) = film();
    let lead = caption_start(&fx, c1, "under b") - start_of(&fx, b);
    close_gap(&mut fx.seq, v1, f(15)).unwrap();
    assert_eq!(caption_start(&fx, c1, "under b") - start_of(&fx, b), lead, "the caption stays on its clip");
    assert_eq!(caption_start(&fx, c1, "under a"), 1, "a caption before the gap stays put");
}

#[test]
fn closing_a_gap_leaves_locked_and_unsynced_caption_tracks() {
    let (mut fx, v1, _, c1) = film();
    let c2 = fx.add_caption_track("C2", CaptionFormat::Subtitle);
    fx.add_caption(c2, 26, 8, "under b");
    fx.seq.caption_track_mut(c1).unwrap().locked = true;
    fx.seq.caption_track_mut(c2).unwrap().sync_lock = false;
    let before = (fx.caption_spans(c1), fx.caption_spans(c2));
    close_gap(&mut fx.seq, v1, f(15)).unwrap();
    assert_eq!((fx.caption_spans(c1), fx.caption_spans(c2)), before);
}

#[test]
fn a_whole_caption_in_the_gap_keeps_it_open() {
    let (mut fx, v1, _, c1) = film();
    fx.add_caption(c1, 14, 4, "in the gap");
    let before = fx.seq.clone();
    assert_eq!(close_gap(&mut fx.seq, v1, f(15)), Err(EditError::SyncLockConflict("C1".into())));
    assert_eq!(fx.seq, before, "nothing moved, no caption lost");
}

#[test]
fn ripple_trim_takes_later_captions_along_both_ways() {
    for delta in [-4, 4] {
        let mut fx = Fx::new();
        let v1 = fx.v(0);
        let a = fx.put(v1, 0, 10, 0);
        let b = fx.put(v1, 10, 10, 0);
        let c1 = fx.add_caption_track("C1", CaptionFormat::Subtitle);
        fx.add_caption(c1, 11, 8, "under b");
        let lead = caption_start(&fx, c1, "under b") - start_of(&fx, b);
        let mut n = fx.next;
        ripple_trim_group(&mut fx.seq, &[a], Edge::Out, f(delta), &mut Fx::ctx(&mut n)).unwrap();
        assert_ne!(start_of(&fx, b), 10, "{delta}: b moved");
        assert_eq!(caption_start(&fx, c1, "under b") - start_of(&fx, b), lead, "{delta}: the caption moved with b");
    }
}

#[test]
fn a_shorter_head_shortens_its_own_caption() {
    let mut fx = Fx::new();
    let v1 = fx.v(0);
    fx.put(v1, 0, 10, 0);
    let b = fx.put(v1, 10, 10, 0);
    let c1 = fx.add_caption_track("C1", CaptionFormat::Subtitle);
    fx.add_caption(c1, 10, 10, "under b");
    let mut n = fx.next;
    ripple_trim_group(&mut fx.seq, &[b], Edge::In, f(4), &mut Fx::ctx(&mut n)).unwrap();
    let (s, d, _) = fx.caption_spans(c1).remove(0);
    let (bs, bd) = fx.spans(v1)[1];
    assert_eq!((s, s + d), (bs, bs + bd), "the caption still covers b exactly");
}
