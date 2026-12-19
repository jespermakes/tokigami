//! AG-03: sheet verbs (ripple, split, enable, speed, insert) and the two-edge rule. The tagged
//! blocker is checked in `hyprcut_sheet_edit_tests` (a blocked edge names the neighbour).

use filmcraft_project::{ClipId, TrackItem};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::Session;

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

fn sheet(s: &mut Session) -> String {
    s.execute("hyprcut.sheet", json!({})).unwrap()["sheet"].as_str().unwrap().to_string()
}

fn edit(s: &mut Session, edits: &str) -> crate::Result<Value> {
    s.execute("hyprcut.sheet.edit", json!({"edits": edits}))
}

fn anchor(s: &mut Session, id: ClipId) -> String {
    let want = format!("c{}#", id.0);
    sheet(s).lines().filter_map(|l| l.split_whitespace().next()).find(|w| w.starts_with(&want)).unwrap().to_string()
}

fn clip(s: &Session, id: ClipId) -> Option<TrackItem> {
    s.active_sequence().unwrap().find_item(id).map(|(_, i)| i.clone())
}

fn count(s: &Session) -> usize {
    s.active_sequence().unwrap().all_tracks().map(|t| t.items.len()).sum()
}

/// The first two clips on V1 that touch, as (left, right).
fn adjacent_v1(s: &Session) -> (TrackItem, TrackItem) {
    let v1 = &s.active_sequence().unwrap().video_tracks[0].items;
    let i = (1..v1.len()).find(|&i| v1[i - 1].end() == v1[i].start).expect("two touching clips on V1");
    (v1[i - 1].clone(), v1[i].clone())
}

#[test]
fn ripple_closes_the_gap_in_one_undo_step() {
    let mut s = demo();
    // the demo's A2 is sync-locked with a clip in the way, which refuses any ripple on it
    s.execute("timeline.setTrack", json!({"track": "A2", "syncLock": false})).unwrap();
    let (left, right) = adjacent_v1(&s);
    let (before, steps) = (s.project.clone(), s.history.undo.len());
    let a = anchor(&mut s, left.id);
    edit(&mut s, &format!("ripple {a}")).unwrap();
    assert!(clip(&s, left.id).is_none(), "the clip went");
    assert_eq!(clip(&s, right.id).unwrap().start, left.start, "the next clip moved up into its place");
    assert_eq!(s.history.undo.len(), steps + 1, "one undo step");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(*s.project, *before);
}

#[test]
fn split_cuts_the_clip_where_the_edit_says() {
    let mut s = demo();
    let (left, _) = adjacent_v1(&s);
    let n = count(&s);
    let a = anchor(&mut s, left.id);
    let mid = (left.start + Tick(left.duration.0 / 2)).seconds();
    edit(&mut s, &format!("split {a} at {mid:.3}")).unwrap();
    assert!(count(&s) > n, "there are more clips");
    let now = clip(&s, left.id).unwrap();
    assert!(now.end() < left.end() && now.start == left.start, "the clip now ends at the cut");
    // a time outside the clip is refused, nothing changes
    let a = anchor(&mut s, left.id);
    let before = s.project.clone();
    let e = edit(&mut s, &format!("split {a} at 0.0")).unwrap_err().to_string();
    assert!(e.contains("not inside the clip"), "{e}");
    assert_eq!(*s.project, *before);
}

#[test]
fn disable_and_enable_set_the_state_not_toggle_it() {
    let mut s = demo();
    let (left, _) = adjacent_v1(&s);
    let a = anchor(&mut s, left.id);
    edit(&mut s, &format!("disable {a}")).unwrap();
    assert!(!clip(&s, left.id).unwrap().enabled);
    // disabling again keeps it off (a toggle would turn it back on)
    let a = anchor(&mut s, left.id);
    edit(&mut s, &format!("disable {a}")).unwrap();
    assert!(!clip(&s, left.id).unwrap().enabled);
    let a = anchor(&mut s, left.id);
    edit(&mut s, &format!("enable {a}")).unwrap();
    assert!(clip(&s, left.id).unwrap().enabled);
}

#[test]
fn speed_with_ripple_makes_the_clip_shorter_and_pulls_the_next_one_in() {
    let mut s = demo();
    let (left, right) = adjacent_v1(&s);
    let a = anchor(&mut s, left.id);
    edit(&mut s, &format!("speed {a} 2.0 ripple")).unwrap();
    let now = clip(&s, left.id).unwrap();
    assert!(now.duration < left.duration, "twice as fast is shorter");
    assert_eq!(clip(&s, right.id).unwrap().start, now.end(), "the next clip follows it");
}

#[test]
fn insert_puts_a_file_range_in_and_pushes_later_clips_right() {
    let mut s = demo();
    let (left, right) = adjacent_v1(&s);
    let n = count(&s);
    let at = right.start.seconds();
    edit(&mut s, &format!("insert f1 0.0 1.0 at {at:.3} track V1")).unwrap();
    assert!(count(&s) > n, "a clip came in");
    assert!(clip(&s, right.id).unwrap().start > right.start, "the clip after it moved right");
    assert_eq!(clip(&s, left.id).unwrap().start, left.start, "the clip before it stayed");
    let e = edit(&mut s, "insert f999 0 1 at 0").unwrap_err().to_string();
    assert!(e.contains("no file f999"), "{e}");
}

#[test]
fn a_verb_with_a_stale_tag_is_refused() {
    let mut s = demo();
    let (left, _) = adjacent_v1(&s);
    let a = anchor(&mut s, left.id);
    s.execute("clip.rename", json!({"clips": [left.id.0], "name": "renamed"})).unwrap();
    let before = s.project.clone();
    let e = edit(&mut s, &format!("ripple {a}")).unwrap_err().to_string();
    assert!(e.contains("changed since it was read"), "{e}");
    assert_eq!(*s.project, *before);
}

/// Two edges that change the length are a head trim and a tail trim: the source in-point moves
/// with the in edge (it used to stay, as for a move).
#[test]
fn a_two_edge_line_that_changes_the_length_trims_the_head() {
    let mut s = demo();
    let (left, _) = adjacent_v1(&s);
    let a = anchor(&mut s, left.id);
    let (tin, tout) = ((left.start + Tick::from_seconds_f64(0.5)).seconds(), (left.end() - Tick::from_seconds_f64(0.2)).seconds());
    edit(&mut s, &format!("{a} in {tin:.3} out {tout:.3}")).unwrap();
    let now = clip(&s, left.id).unwrap();
    assert!(now.start > left.start && now.end() < left.end(), "both edges moved in");
    assert!(now.source_in > left.source_in, "the head was trimmed: src moved with the in edge");
}
