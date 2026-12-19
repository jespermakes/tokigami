//! Edits by anchor: a stale line is refused with the line as it is now, a fresh one lands on exactly
//! its clip, in one undo step per call.

use std::sync::Arc;

use filmcraft_project::TrackItem;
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

/// The anchor of clip or marker `head` (`c12`, `m3`) on the sheet.
fn anchor(text: &str, head: &str) -> String {
    let want = format!("{head}#");
    text.lines().filter_map(|l| l.split_whitespace().next()).find(|w| w.starts_with(&want)).unwrap_or_else(|| panic!("no line {head}")).to_string()
}

fn clips(s: &Session) -> Vec<(u64, TrackItem)> {
    let q = s.active_sequence().unwrap();
    let mut v: Vec<_> = q.all_tracks().flat_map(|t| t.items.iter().map(|i| (i.id.0, i.clone()))).collect();
    v.sort_by_key(|c| c.0);
    v
}

/// The last clip on V1 and its linked sound, if any: free room after them, so a move later lands.
fn last_v1(s: &Session) -> TrackItem {
    s.active_sequence().unwrap().video_tracks[0].items.last().unwrap().clone()
}

#[test]
fn every_clip_and_marker_line_starts_with_an_anchor() {
    let mut s = demo();
    s.execute("markers.add", json!({"seconds": 1.0, "name": "door"})).unwrap();
    let text = sheet(&mut s);
    for (id, _) in clips(&s) {
        let a = anchor(&text, &format!("c{id}"));
        let tag = a.split_once('#').unwrap().1;
        assert!(tag.len() == 4 && tag.bytes().all(|b| b.is_ascii_hexdigit()), "{a}");
    }
    let m = s.active_sequence().unwrap().markers[0].id.0;
    anchor(&text, &format!("m{m}"));
}

#[test]
fn an_edit_by_anchor_lands_on_exactly_that_clip_in_one_undo_step() {
    let mut s = demo();
    let before = clips(&s);
    let last = last_v1(&s);
    let text = sheet(&mut s);
    let a = anchor(&text, &format!("c{}", last.id.0));
    let to = last.start.seconds() + 2.0;
    let steps = s.history.undo.len();
    let r = edit(&mut s, &format!("{a} start {to:.3}")).unwrap();
    assert_eq!(s.history.undo.len(), steps + 1, "one undo step");
    for ((id, b), (_, after)) in before.iter().zip(clips(&s).iter()) {
        if *id == last.id.0 {
            assert!(after.start > b.start, "the clip moved later");
            assert_eq!(after.duration, b.duration, "kept its length to the tick");
            assert_eq!(after.source_in, b.source_in, "and its picture");
        } else {
            assert_eq!(after, b, "c{id} did not move");
        }
    }
    // the answer carries the clip's new line, with a new tag, and nothing else changed
    let lines: Vec<&str> = r["lines"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect();
    assert_eq!(lines.len(), 1, "{r}");
    assert!(lines[0].starts_with(&format!("c{}#", last.id.0)) && !lines[0].starts_with(&a), "{r}");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(clips(&s), before);
}

#[test]
fn a_stale_tag_is_refused_nothing_changes_and_the_refusal_carries_the_line_now() {
    let mut s = demo();
    let last = last_v1(&s);
    let text = sheet(&mut s);
    let old = anchor(&text, &format!("c{}", last.id.0));
    // Jesper renames the clip after the agent read the sheet
    s.execute("clip.rename", json!({"clip": last.id.0, "name": "renamed by hand"})).unwrap();
    let now = sheet(&mut s);
    let fresh = anchor(&now, &format!("c{}", last.id.0));
    assert_ne!(old, fresh, "the tag changes when the clip changes");
    let before = Arc::clone(&s.project);
    let steps = s.history.undo.len();
    // a good edit beside the stale one: the whole call is refused
    let other = s.active_sequence().unwrap().video_tracks[0].items[0].clone();
    let good = anchor(&now, &format!("c{}", other.id.0));
    let e = edit(&mut s, &format!("{good} label \"fine\"\n{old} start +2")).unwrap_err().to_string();
    assert!(Arc::ptr_eq(&before, &s.project), "nothing changed");
    assert_eq!(s.history.undo.len(), steps, "no undo step");
    assert!(e.contains(&fresh) && e.contains("renamed by hand"), "the refusal carries the line now: {e}");
    assert!(e.contains("Nothing was changed"), "{e}");
    // written again on the fresh anchor, it lands
    edit(&mut s, &format!("{fresh} start +2")).unwrap();
    assert!(s.active_sequence().unwrap().find_item(last.id).unwrap().1.start > last.start);
}

#[test]
fn tags_stay_the_same_while_the_clip_stays_and_follow_its_changes() {
    let mut s = demo();
    let last = last_v1(&s);
    let a = sheet(&mut s);
    assert_eq!(a, sheet(&mut s), "the same film gives the same sheet");
    // an edit to another clip leaves this clip's tag
    let other = s.active_sequence().unwrap().video_tracks[0].items[0].clone();
    edit(&mut s, &format!("{} label \"other\"", anchor(&a, &format!("c{}", other.id.0)))).unwrap();
    let b = sheet(&mut s);
    assert_eq!(anchor(&a, &format!("c{}", last.id.0)), anchor(&b, &format!("c{}", last.id.0)));
    assert_ne!(anchor(&a, &format!("c{}", other.id.0)), anchor(&b, &format!("c{}", other.id.0)));
    // undo brings the old tag back: the tag is the line's content, not a counter
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(sheet(&mut s), a);
}

#[test]
fn several_edits_in_one_call_are_one_undo_step_and_deletion_is_explicit() {
    let mut s = demo();
    s.execute("markers.add", json!({"seconds": 1.0, "name": "old"})).unwrap();
    let before = clips(&s);
    let text = sheet(&mut s);
    let q = s.active_sequence().unwrap();
    let (first, last) = (q.video_tracks[0].items[0].clone(), last_v1(&s));
    let partner = before.iter().find(|c| c.1.link.is_some() && c.1.link == last.link && c.0 != last.id.0).map(|c| c.0);
    let m = q.markers[0].id.0;
    let mut edits = vec![
        format!("{} label \"opening\"", anchor(&text, &format!("c{}", first.id.0))),
        format!("delete {}", anchor(&text, &format!("c{}", last.id.0))),
        format!("{} name \"new\"; m+ at 2.0 name \"added\"", anchor(&text, &format!("m{m}"))),
    ];
    if let Some(p) = partner {
        edits.push(format!("{} delete", anchor(&text, &format!("c{p}"))));
    }
    let steps = s.history.undo.len();
    let r = edit(&mut s, &edits.join("\n")).unwrap();
    assert_eq!(s.history.undo.len(), steps + 1, "one undo step for the call: {r}");
    let q = s.active_sequence().unwrap();
    assert!(q.find_item(last.id).is_none(), "the deleted clip is gone");
    assert_eq!(q.find_item(first.id).unwrap().1.name, "opening");
    let names: Vec<_> = q.markers.iter().map(|m| m.name.as_str()).collect();
    assert!(names.contains(&"new") && names.contains(&"added"), "{names:?}");
    assert!(r["gone"].as_array().unwrap().iter().any(|g| g == &json!(format!("c{}", last.id.0))), "{r}");
    // a value of `delete` for a key is not a delete, and a key-less anchor changes nothing
    let text = sheet(&mut s);
    let a = anchor(&text, &format!("c{}", first.id.0));
    let before = Arc::clone(&s.project);
    for bad in [a.clone(), format!("{a} gone"), format!("c{} label x", first.id.0), format!("{a} start")] {
        assert!(edit(&mut s, &bad).is_err(), "`{bad}` is refused");
        assert!(Arc::ptr_eq(&before, &s.project));
    }
}

#[test]
fn an_edit_that_cannot_land_changes_nothing_and_names_the_edit() {
    let mut s = demo();
    s.state.linked_selection = true;
    let q = s.active_sequence().unwrap();
    let v1 = &q.video_tracks[0].items;
    let i = (1..v1.len()).find(|&i| v1[i - 1].end() == v1[i].start).expect("two touching clips on V1");
    let (left, right) = (v1[i - 1].clone(), v1[i].clone());
    let text = sheet(&mut s);
    let before = Arc::clone(&s.project);
    // moving the left clip onto the right one is covered by the check, all taken back
    let e = edit(&mut s, &format!("{} start {:.3}", anchor(&text, &format!("c{}", left.id.0)), right.start.seconds())).unwrap_err().to_string();
    assert!(e.contains("edit 1") || e.contains("nothing was changed"), "{e}");
    assert!(*s.project == *before);
}

#[test]
fn a_dry_run_lists_the_commands_and_changes_nothing() {
    let mut s = demo();
    let last = last_v1(&s);
    let text = sheet(&mut s);
    let before = Arc::clone(&s.project);
    let r = s.execute("hyprcut.sheet.edit", json!({"edits": [format!("{} label \"x\"", anchor(&text, &format!("c{}", last.id.0)))], "dryRun": true})).unwrap();
    assert_eq!(r["commands"][0]["id"], "clip.rename");
    assert!(Arc::ptr_eq(&before, &s.project) || *s.project == *before);
}

#[test]
fn a_sheet_without_anchors_still_applies() {
    let mut s = demo();
    let last = last_v1(&s);
    let text = sheet(&mut s);
    // a version 1 sheet: no tags on the ids
    let untag = |l: &str| -> String {
        let l = if l.starts_with("sheet ") { "sheet 1" } else { l };
        match l.split_once(' ') {
            Some((first, rest)) if first.contains('#') && !first.starts_with('#') => format!("{} {rest}\n", first.split_once('#').unwrap().0),
            _ => format!("{l}\n"),
        }
    };
    let old: String = text.lines().map(untag).collect();
    assert!(!old.lines().any(|l| l.starts_with('c') && l.split_whitespace().next().unwrap().contains('#')));
    let before = Arc::clone(&s.project);
    assert_eq!(s.execute("hyprcut.sheet.apply", json!({"sheet": old})).unwrap()["applied"], 0);
    assert!(Arc::ptr_eq(&before, &s.project));
    // and a move in it lands
    let head = format!("c{} ", last.id.0);
    let line = old.lines().find(|l| l.starts_with(&head)).unwrap();
    let w: Vec<&str> = line.split_whitespace().collect();
    let shift = |v: &str| format!("{:.3}", v.parse::<f64>().unwrap() + 2.0);
    let moved = format!("{} {} {} {} {} {}", w[0], w[1], shift(w[2]), shift(w[3]), w[4], w[5]);
    s.execute("hyprcut.sheet.apply", json!({"sheet": old.replace(line, &moved)})).unwrap();
    assert!(s.active_sequence().unwrap().find_item(last.id).unwrap().1.start > last.start);
}

/// What a smaller model wrote in the measured lab runs (AF-8 note): each lands, or the refusal says
/// how to write it.
#[test]
fn a_one_sided_slip_carries_its_partner_a_dash_deletes_and_a_blocked_edge_names_the_neighbour() {
    let mut s = demo();
    let q = s.active_sequence().unwrap();
    let v1 = &q.video_tracks[0].items;
    let i = (1..v1.len()).find(|&i| v1[i - 1].end() == v1[i].start && v1[i - 1].link.is_some()).expect("two touching linked clips on V1");
    let (left, right) = (v1[i - 1].clone(), v1[i].clone());
    let partner = clips(&s).into_iter().find(|c| c.1.link == left.link && c.0 != left.id.0).unwrap().1;
    let text = sheet(&mut s);
    let a = anchor(&text, &format!("c{}", left.id.0));

    // the right clip's out edge pushed into its own neighbour: refused, and the refusal names who is in the way
    let before = Arc::clone(&s.project);
    let e = edit(&mut s, &format!("{a} out +0.4")).unwrap_err().to_string();
    // with its tag (AG-03), so the agent can name it in the next edit without reading the sheet again
    assert!(e.contains(&format!("{} stands there", anchor(&text, &format!("c{}", right.id.0)))), "{e}");
    assert!(e.contains("`in`"), "and says how to move a cut: {e}");
    assert!(*s.project == *before, "nothing changed");

    // a slip named on the picture alone slips the sound with it, once
    edit(&mut s, &format!("{a} src +0.5")).unwrap();
    let q = s.active_sequence().unwrap();
    let slipped = |c: &TrackItem| q.find_item(c.id).unwrap().1.source_in.seconds() - c.source_in.seconds();
    assert!((slipped(&left) - 0.5).abs() < 0.05 && (slipped(&partner) - 0.5).abs() < 0.05, "both slipped by half a second");

    // the sheet's own delete mark works as an edit
    let text = sheet(&mut s);
    let gone: Vec<u64> = clips(&s).into_iter().filter(|c| c.0 == right.id.0 || (right.link.is_some() && c.1.link == right.link)).map(|c| c.0).collect();
    let dashes: Vec<String> = gone.iter().map(|id| format!("-{}", anchor(&text, &format!("c{id}")))).collect();
    edit(&mut s, &dashes.join("\n")).unwrap();
    assert!(gone.iter().all(|id| s.active_sequence().unwrap().find_item(filmcraft_project::ClipId(*id)).is_none()), "deleted");
}
