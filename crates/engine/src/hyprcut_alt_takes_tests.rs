//! Alternative takes: kept in a clip marker on the clip, swapped in place (the slot stays), one undo
//! step per change, carried through ripple edits and through save and open in both formats.

use filmcraft_project::{ClipId, TrackItem};
use filmcraft_time::{TICKS_PER_SECOND, Tick};
use serde_json::{Value, json};

use crate::Session;

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

fn folder(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("hc-alt-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn clip(s: &Session, id: ClipId) -> TrackItem {
    s.active_sequence().unwrap().find_item(id).unwrap().1.clone()
}

fn all(s: &Session) -> Vec<TrackItem> {
    let mut v: Vec<TrackItem> = s.active_sequence().unwrap().all_tracks().flat_map(|t| t.items.iter().cloned()).collect();
    v.sort_by_key(|c| c.id.0);
    v
}

/// The second clip on V1: it has a clip before it, so a ripple there moves it.
fn second_v1(s: &Session) -> TrackItem {
    let items = &s.active_sequence().unwrap().video_tracks[0].items;
    assert!(items.len() >= 2, "the demo has two clips on V1");
    items[1].clone()
}

/// A film whose second V1 clip carries one alternative: the same file, two seconds further in.
fn with_one_take() -> (Session, TrackItem) {
    let mut s = demo();
    let c = second_v1(&s);
    s.execute(super::ADD, json!({"clip": c.id.0, "in": c.source_in.0 + 2 * TICKS_PER_SECOND, "why": "the steadier one", "clipWhy": "first pick"})).unwrap();
    (s, c)
}

fn takes(s: &mut Session, id: ClipId) -> Vec<Value> {
    s.execute(super::LIST, json!({"clip": id.0})).unwrap()["takes"].as_array().unwrap().clone()
}

#[test]
fn attaching_a_take_is_one_undo_step_keeps_the_clip_and_its_anchor() {
    let mut s = demo();
    let c = second_v1(&s);
    let before = s.execute(super::LIST, json!({"clip": c.id.0})).unwrap()["anchor"].as_str().unwrap().to_string();
    let steps = s.history.undo.len();
    let r = s.execute(super::ADD, json!({"clip": before, "inSeconds": 1.5, "lenSeconds": 3.0, "why": "wider"})).unwrap();
    assert_eq!(s.history.undo.len(), steps + 1, "one undo step");
    assert_eq!(r["anchor"].as_str().unwrap(), before, "the sheet's anchor does not hash takes");
    let t = takes(&mut s, c.id);
    assert_eq!(t.len(), 1);
    assert_eq!(t[0]["item"].as_u64(), Some(c.item.0), "the clip's own file when no item is named");
    assert_eq!(t[0]["in"].as_i64(), Some(TICKS_PER_SECOND * 3 / 2));
    assert_eq!(t[0]["why"].as_str(), Some("wider"));
    let after = clip(&s, c.id);
    assert_eq!((after.start, after.duration, after.source_in, after.item), (c.start, c.duration, c.source_in, c.item), "the clip shows what it showed");
    // every clip lists in the overview, and undo takes the take away
    assert_eq!(s.execute(super::LIST, json!({})).unwrap()["clips"].as_array().unwrap().len(), 1);
    s.undo();
    assert!(takes(&mut s, c.id).is_empty(), "undo took it away");
}

#[test]
fn a_swap_fills_the_same_slot_moves_nothing_else_and_walks_round() {
    let (mut s, c) = with_one_take();
    let before_all = all(&s);
    let others: Vec<TrackItem> = all(&s).into_iter().filter(|o| o.id != c.id && !(c.link.is_some() && o.link == c.link)).collect();
    let steps = s.history.undo.len();
    let r = s.execute(super::SWAP, json!({"clip": c.id.0})).unwrap();
    assert_eq!(s.history.undo.len(), steps + 1, "one undo step");
    let now = clip(&s, c.id);
    assert_eq!((now.start, now.duration), (c.start, c.duration), "the slot stays");
    assert!(now.source_in > c.source_in, "it shows the take further in");
    assert_eq!(now.source_in, c.source_in + Tick(2 * TICKS_PER_SECOND));
    assert_eq!(r["now"]["why"].as_str(), Some("the steadier one"), "the take's reason is now the clip's");
    let back = r["takes"].as_array().unwrap();
    assert_eq!(back.len(), 1, "the take that stood there joined the list");
    assert_eq!(back[0]["in"].as_i64(), Some(c.source_in.0));
    assert_eq!(back[0]["why"].as_str(), Some("first pick"));
    let still: Vec<TrackItem> = all(&s).into_iter().filter(|o| others.iter().any(|x| x.id == o.id)).collect();
    assert_eq!(still, others, "no other clip moved");
    // a linked partner on the same file follows by the same shift
    let partners: Vec<TrackItem> = before_all.iter().filter(|o| o.id != c.id && c.link.is_some() && o.link == c.link && o.item == c.item).cloned().collect();
    for p in &partners {
        let o = clip(&s, p.id);
        assert_eq!(
            (o.item, o.source_in, o.start, o.duration),
            (now.item, p.source_in + (now.source_in - c.source_in), p.start, p.duration),
            "c{} followed",
            p.id.0
        );
    }
    // pressing again comes back to the first take
    s.execute(super::SWAP, json!({"clip": c.id.0})).unwrap();
    let round = clip(&s, c.id);
    assert_eq!((round.item, round.source_in, round.start, round.duration), (c.item, c.source_in, c.start, c.duration), "two swaps walk round");
}

#[test]
fn undo_after_a_swap_restores_the_clip_exactly() {
    let (mut s, c) = with_one_take();
    let before = all(&s);
    s.execute(super::SWAP, json!({"clip": c.id.0})).unwrap();
    assert_ne!(all(&s), before);
    assert_eq!(s.undo().as_deref(), Some("Swap Take"));
    assert_eq!(all(&s), before, "undo gives every clip back, its takes too");
}

#[test]
fn the_key_swaps_the_selected_clip_and_otherwise_the_one_under_the_playhead() {
    let (mut s, c) = with_one_take();
    s.state.selection = vec![c.id];
    s.execute(super::SWAP, json!({})).unwrap();
    assert_ne!(clip(&s, c.id).source_in, c.source_in, "the selected clip swapped");
    s.undo();
    s.state.selection.clear();
    s.set_playhead(c.start + Tick(c.duration.0 / 2));
    s.execute(super::SWAP, json!({})).unwrap();
    assert_ne!(clip(&s, c.id).source_in, c.source_in, "the clip under the playhead swapped");
    s.undo();
    s.set_playhead(Tick::ZERO);
    let steps = s.history.undo.len();
    assert!(s.execute(super::SWAP, json!({})).is_err(), "no clip with takes there");
    assert_eq!(s.history.undo.len(), steps, "a refused swap adds no step");
}

#[test]
fn takes_survive_a_ripple_edit_before_the_clip() {
    let (mut s, c) = with_one_take();
    let first = s.active_sequence().unwrap().video_tracks[0].items[0].clone();
    let mut gone = vec![first.id.0];
    if let Some(l) = first.link {
        gone.extend(all(&s).iter().filter(|o| o.id != first.id && o.link == Some(l)).map(|o| o.id.0));
    }
    // the demo's music on A2 is sync-locked and would block the ripple
    s.execute("timeline.setTrack", json!({"track": "A2", "syncLock": false})).unwrap();
    s.execute("edit.rippleDelete", json!({"clips": gone})).unwrap();
    let moved = clip(&s, c.id);
    assert!(moved.start < c.start, "the ripple pulled the clip earlier");
    assert_eq!(takes(&mut s, c.id).len(), 1, "its take came along");
    s.execute(super::SWAP, json!({"clip": c.id.0})).unwrap();
    let now = clip(&s, c.id);
    assert_eq!((now.start, now.duration), (moved.start, moved.duration), "and still swaps in its new slot");
    assert_eq!(now.source_in, c.source_in + Tick(2 * TICKS_PER_SECOND));
}

#[test]
fn takes_come_back_after_save_and_open_in_both_formats() {
    let dir = folder("roundtrip");
    for name in ["door.tokigami", "door.fcproj"] {
        let path = dir.join(name).to_string_lossy().into_owned();
        let (mut s, c) = with_one_take();
        s.execute(super::ADD, json!({"clip": c.id.0, "inSeconds": 0.5, "lenSeconds": 1.25, "why": "close: \"tight\""})).unwrap();
        let want = s.execute(super::LIST, json!({})).unwrap();
        s.execute("file.saveAs", json!({"path": path})).unwrap();
        let mut t = Session::default();
        t.execute("file.open", json!({"path": path})).unwrap();
        assert_eq!(t.execute(super::LIST, json!({})).unwrap(), want, "{name}: the takes, their reasons and the clip's own come back");
        t.execute(super::SWAP, json!({"clip": c.id.0})).unwrap();
        assert_eq!(clip(&t, c.id).source_in, c.source_in + Tick(2 * TICKS_PER_SECOND), "{name}: and swap after the reopen");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_stale_anchor_is_refused_and_changes_nothing() {
    let (mut s, c) = with_one_take();
    let anchor = s.execute(super::LIST, json!({"clip": c.id.0})).unwrap()["anchor"].as_str().unwrap().to_string();
    s.execute(super::SWAP, json!({"clip": anchor})).unwrap();
    let before = all(&s);
    let steps = s.history.undo.len();
    let e = s.execute(super::SWAP, json!({"clip": anchor})).unwrap_err().to_string();
    assert!(e.contains("changed since you read it"), "{e}");
    assert_eq!((all(&s), s.history.undo.len()), (before, steps));
}

#[test]
fn a_take_past_the_end_of_its_file_moves_earlier_and_a_file_too_short_is_refused() {
    let sec = |n: i64| Tick(n * TICKS_PER_SECOND);
    assert_eq!(super::fit(sec(2), sec(3), Tick::ZERO, Some(sec(10))), Some(sec(2)), "room: its own in point");
    assert_eq!(super::fit(sec(9), sec(3), Tick::ZERO, Some(sec(10))), Some(sec(7)), "past the end: earlier, ending with the file");
    assert_eq!(super::fit(sec(0), sec(3), sec(1), Some(sec(10))), Some(sec(1)), "before the file starts: at its start");
    assert_eq!(super::fit(sec(0), sec(3), Tick::ZERO, Some(sec(2))), None, "a file shorter than the slot is refused");
    assert_eq!(super::fit(sec(50), sec(3), Tick::ZERO, None), Some(sec(50)), "a still has no end");
}

#[test]
fn clear_takes_one_or_all_and_bad_calls_change_nothing() {
    let (mut s, c) = with_one_take();
    s.execute(super::ADD, json!({"clip": c.id.0, "inSeconds": 0.0, "why": "b"})).unwrap();
    s.execute(super::CLEAR, json!({"clip": c.id.0, "take": 1})).unwrap();
    let t = takes(&mut s, c.id);
    assert_eq!(t.len(), 1);
    assert_eq!(t[0]["why"].as_str(), Some("b"), "take 1 went, take 2 is now 1");
    let steps = s.history.undo.len();
    for bad in [
        json!({"clip": c.id.0, "take": 5}),
        json!({"clip": 999_999, "inSeconds": 1.0}),
        json!({"clip": c.id.0, "item": 999_999, "in": 0}),
        json!({"clip": c.id.0}),
    ] {
        let cmd = if bad.get("take").is_some() { super::CLEAR } else { super::ADD };
        assert!(s.execute(cmd, bad.clone()).is_err(), "{bad}");
    }
    assert_eq!(s.history.undo.len(), steps, "refused calls add no step");
    s.execute(super::CLEAR, json!({"clip": c.id.0})).unwrap();
    assert!(clip(&s, c.id).markers.iter().all(|m| !super::is_alts(m)), "clearing all drops the marker");
}

#[test]
fn the_swap_key_is_bound_and_on_no_other_command() {
    let k = crate::shortcuts::Shortcuts::default();
    assert_eq!(k.primary(super::SWAP).as_deref(), Some(super::KEY));
    let others: Vec<_> =
        k.commands().into_iter().filter(|c| c.id != super::SWAP && k.primary(c.id.as_ref()).as_deref() == Some(super::KEY)).map(|c| c.id).collect();
    assert!(others.is_empty(), "{} is also on {others:?}", super::KEY);
}

#[test]
fn a_take_from_another_file_carries_linked_sound_and_the_file_names_along() {
    let mut s = demo();
    let c = second_v1(&s);
    let other = all(&s).into_iter().find(|o| o.item != c.item && s.project.item(o.item).is_some_and(|i| i.name == o.name)).expect("a clip of another file");
    let named = |s: &Session, id| s.project.item(id).unwrap().name.clone();
    s.execute(super::ADD, json!({"clip": c.id.0, "item": other.item.0, "in": other.source_in.0, "why": "the other camera"})).unwrap();
    let before = all(&s);
    s.execute(super::SWAP, json!({"clip": c.id.0})).unwrap();
    let now = clip(&s, c.id);
    assert_eq!((now.item, now.source_in, now.start, now.duration), (other.item, other.source_in, c.start, c.duration));
    if c.name == named(&s, c.item) {
        assert_eq!(now.name, named(&s, other.item), "a clip that showed its file's name shows the new file's");
    }
    for p in before.iter().filter(|o| o.id != c.id && c.link.is_some() && o.link == c.link && o.item == c.item) {
        let o = clip(&s, p.id);
        assert_eq!((o.item, o.start, o.duration), (other.item, p.start, p.duration), "c{} followed to the new file", p.id.0);
        if p.name == named(&s, c.item) {
            assert_eq!(o.name, named(&s, other.item), "c{}'s name followed too", p.id.0);
        }
    }
}
