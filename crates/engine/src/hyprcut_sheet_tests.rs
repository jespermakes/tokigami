//! The cut sheet: what it shows, and that applying an edited sheet changes exactly what was edited.

use std::sync::Arc;

use filmcraft_project::{ClipId, TrackItem};
use serde_json::{Value, json};

use super::{fmt3, quote, words};
use crate::Session;

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

fn sheet(s: &mut Session) -> String {
    s.execute("hyprcut.sheet", json!({})).unwrap()["sheet"].as_str().unwrap().to_string()
}

fn apply(s: &mut Session, text: &str) -> crate::Result<Value> {
    s.execute("hyprcut.sheet.apply", json!({"sheet": text}))
}

/// Every clip of the active sequence by id.
fn clips(s: &Session) -> Vec<(u64, TrackItem)> {
    let q = s.active_sequence().unwrap();
    let mut v: Vec<_> = q.all_tracks().flat_map(|t| t.items.iter().map(|i| (i.id.0, i.clone()))).collect();
    v.sort_by_key(|c| c.0);
    v
}

/// The sheet with field `field` (1 = track, 2 = in, 3 = out, 4 = src, 6 = label) of clip `id` set to `value`.
fn set(text: &str, id: u64, field: usize, value: &str) -> String {
    let head = format!("c{id}#");
    let mut found = false;
    let out: Vec<String> = text
        .lines()
        .map(|l| {
            if !l.starts_with(&head) {
                return l.to_string();
            }
            found = true;
            let mut w = words(l).unwrap();
            if w.len() <= field {
                w.push(String::new());
            }
            w[field] = value.to_string();
            if let Some(label) = w.get_mut(6) {
                *label = quote(label);
            }
            w.join(" ")
        })
        .collect();
    assert!(found, "no line for c{id}");
    out.join("\n") + "\n"
}

fn drop_line(text: &str, head: &str) -> String {
    text.lines().filter(|l| !l.starts_with(head)).collect::<Vec<_>>().join("\n") + "\n"
}

/// The sheet with the line starting `head` marked for deletion (a leading `-`).
fn mark_delete(text: &str, head: &str) -> String {
    let mut found = false;
    let out: Vec<String> = text
        .lines()
        .map(|l| {
            if l.starts_with(head) {
                found = true;
                format!("-{l}")
            } else {
                l.to_string()
            }
        })
        .collect();
    assert!(found, "no line {head}");
    out.join("\n") + "\n"
}

#[test]
fn a_missing_line_deletes_nothing_and_names_what_is_missing() {
    let mut s = demo();
    s.execute("markers.add", json!({"seconds": 1.0, "name": "keep me"})).unwrap();
    let text = sheet(&mut s);
    let before = Arc::clone(&s.project);
    let undo = s.history.undo.len();
    let (left, right) = adjacent_v1(&s);
    // a sheet cut off half way, and one with a single line gone
    let first_half: String = text.lines().take_while(|l| !l.starts_with(&format!("c{}#", right.id.0))).map(|l| format!("{l}\n")).collect();
    for edited in [first_half, drop_line(&text, &format!("c{}#", left.id.0)), drop_line(&text, "m")] {
        let e = apply(&mut s, &edited).unwrap_err().to_string();
        assert!(e.contains("leaves out") && e.contains("Nothing was changed"), "{e}");
        assert!(*s.project == *before, "no clip or marker went");
        assert_eq!(s.history.undo.len(), undo, "no undo step");
    }
    let e = apply(&mut s, &drop_line(&text, &format!("c{}#", left.id.0))).unwrap_err().to_string();
    assert!(e.contains(&format!("c{}", left.id.0)), "the error names the missing clip: {e}");
    // a delete mark for a clip that is not there, or beside a line keeping it, is refused
    let ghost = text.clone() + "-c999999\n";
    assert!(apply(&mut s, &ghost).unwrap_err().to_string().contains("not in the film"));
    let both = text.clone() + &format!("-c{}\n", right.id.0);
    assert!(apply(&mut s, &both).unwrap_err().to_string().contains("listed twice"));
    assert!(*s.project == *before);
}

#[test]
fn a_dry_run_or_refused_sheet_of_another_sequence_keeps_his_open_sequence() {
    let mut s = demo();
    let first = s.state.active_sequence.unwrap();
    s.execute("project.select", json!({"items": [first.0]})).unwrap();
    let copy = filmcraft_project::ItemId(s.execute("edit.duplicate", json!({})).unwrap()["items"][0].as_u64().unwrap());
    s.execute("sequence.open", json!({"item": copy.0})).unwrap();
    let text = sheet(&mut s);
    let (left, _) = adjacent_v1(&s);
    s.execute("sequence.open", json!({"item": first.0})).unwrap();
    s.events.clear();
    let open = s.state.open_sequences.clone();
    let renamed = set(&text, left.id.0, 6, "renamed");
    // a dry run, a refused sheet and an unchanged one: his timeline stays where it was
    s.execute("hyprcut.sheet.apply", json!({"sheet": renamed, "dryRun": true})).unwrap();
    apply(&mut s, &drop_line(&text, &format!("c{}#", left.id.0))).unwrap_err();
    apply(&mut s, &text).unwrap();
    assert_eq!(s.state.active_sequence, Some(first));
    assert_eq!(s.state.open_sequences, open);
    assert!(!s.events.iter().any(|e| matches!(e, crate::Event::OpenSequence(id) if *id == copy)), "the window is not told to switch");
    // a sheet that lands opens its sequence, so he sees the edit
    apply(&mut s, &renamed).unwrap();
    assert_eq!(s.state.active_sequence, Some(copy));
}

/// The first two clips on V1 that touch, as (left, right).
fn adjacent_v1(s: &Session) -> (TrackItem, TrackItem) {
    let q = s.active_sequence().unwrap();
    let v1 = &q.video_tracks[0].items;
    let i = (1..v1.len()).find(|&i| v1[i - 1].end() == v1[i].start).expect("two touching clips on V1");
    (v1[i - 1].clone(), v1[i].clone())
}

#[test]
fn the_sheet_lists_every_clip_and_marker_once() {
    let mut s = demo();
    s.execute("markers.add", json!({"seconds": 1.0, "name": "door opens"})).unwrap();
    let text = sheet(&mut s);
    let n_clips = clips(&s).len();
    let clip_lines = text.lines().filter(|l| l.starts_with('c')).count();
    let marker_lines = text.lines().filter(|l| l.starts_with('m')).count();
    assert_eq!(clip_lines, n_clips);
    assert_eq!(marker_lines, s.active_sequence().unwrap().markers.len());
    assert!(text.contains("\"door opens\""));
    // seconds and timecode both, for each clip
    let line = text.lines().find(|l| l.starts_with('c')).unwrap();
    assert!(line.contains('#') && line.contains(':'), "{line}");
}

#[test]
fn an_unchanged_sheet_leaves_the_film_unchanged() {
    let mut s = demo();
    let text = sheet(&mut s);
    let before = Arc::clone(&s.project);
    let steps = s.history.undo.len();
    let r = apply(&mut s, &text).unwrap();
    assert_eq!(r["applied"], 0);
    assert!(Arc::ptr_eq(&before, &s.project), "the project is the same snapshot");
    assert_eq!(s.history.undo.len(), steps, "no undo step");
    // the sheet as an agent might retype it: fewer decimals, other spacing
    let retype = |l: &str| {
        if !l.starts_with('c') {
            return l.to_string();
        }
        // the first word is the anchor (`c12#7f3a`); the reading comment starts after it
        let after_anchor = l.find(' ').unwrap_or(l.len());
        let cut = l[after_anchor..].find(['"', '#']).map_or(l.len(), |i| after_anchor + i);
        let (head, tail) = l.split_at(cut);
        let head: Vec<String> = head.split_whitespace().map(|w| if w.contains('.') { w.trim_end_matches('0').to_string() } else { w.to_string() }).collect();
        format!("{}  {tail}", head.join("\t"))
    };
    let retyped: String = text.lines().map(|l| retype(l) + "\n").collect();
    assert_ne!(retyped, text);
    assert_eq!(apply(&mut s, &retyped).unwrap()["applied"], 0);
    assert!(Arc::ptr_eq(&before, &s.project));
}

#[test]
fn moving_one_clip_in_the_sheet_moves_exactly_that_clip_in_one_undo_step() {
    let mut s = demo();
    let before = clips(&s);
    let q = s.active_sequence().unwrap();
    let last = q.video_tracks[0].items.last().unwrap().clone();
    let text = sheet(&mut s);
    let later = |t: filmcraft_time::Tick| fmt3(t.seconds() + 2.0);
    let edited = set(&set(&text, last.id.0, 2, &later(last.start)), last.id.0, 3, &later(last.end()));
    let steps = s.history.undo.len();
    apply(&mut s, &edited).unwrap();
    let after = clips(&s);
    assert_eq!(before.len(), after.len());
    for ((id, b), (_, a)) in before.iter().zip(&after) {
        if *id == last.id.0 {
            assert!(a.start > b.start, "the clip moved later");
            assert_eq!(a.duration, b.duration, "and kept its length");
            assert_eq!(a.source_in, b.source_in, "and its picture");
        } else {
            assert_eq!(a, b, "c{id} did not move");
        }
    }
    assert_eq!(s.history.undo.len(), steps + 1, "one undo step");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(clips(&s), before);
}

#[test]
fn moving_a_cut_between_two_clips_trims_exactly_those_two() {
    let mut s = demo();
    let before = clips(&s);
    let (left, right) = adjacent_v1(&s);
    let text = sheet(&mut s);
    let cut = fmt3(left.end().seconds() - 0.5);
    let edited = set(&set(&text, left.id.0, 3, &cut), right.id.0, 2, &cut);
    apply(&mut s, &edited).unwrap();
    let after = clips(&s);
    for ((id, b), (_, a)) in before.iter().zip(&after) {
        if *id == left.id.0 {
            assert!(a.end() < b.end(), "the left clip ends earlier");
        } else if *id == right.id.0 {
            assert!(a.start < b.start && a.source_in < b.source_in, "the right clip starts earlier, on earlier picture");
            assert_eq!(a.end(), b.end());
        } else {
            assert_eq!(a, b, "c{id} unchanged");
        }
    }
    let l = after.iter().find(|c| c.0 == left.id.0).unwrap();
    let r = after.iter().find(|c| c.0 == right.id.0).unwrap();
    assert_eq!(l.1.end(), r.1.start, "the cut stays a cut");
}

#[test]
fn a_sheet_from_another_state_of_the_film_is_refused_unless_forced() {
    let mut s = demo();
    let text = sheet(&mut s);
    s.execute("markers.add", json!({"seconds": 2.0, "name": "later edit"})).unwrap();
    let (left, _) = adjacent_v1(&s);
    let edited = set(&text, left.id.0, 6, "renamed");
    let before = Arc::clone(&s.project);
    let e = apply(&mut s, &edited).unwrap_err().to_string();
    assert!(e.contains("changed since"), "{e}");
    assert!(Arc::ptr_eq(&before, &s.project));
    // forced, the stale sheet still never drops the marker it never saw: refused, naming it
    let e = s.execute("hyprcut.sheet.apply", json!({"sheet": edited, "force": true})).unwrap_err().to_string();
    assert!(e.contains("leaves out") && e.contains("m"), "{e}");
    assert!(Arc::ptr_eq(&before, &s.project));
    // forced with the new marker's line added, the stale sheet lands
    let now = sheet(&mut s);
    let later = now.lines().find(|l| l.starts_with('m') && l.contains("\"later edit\"")).unwrap();
    s.execute("hyprcut.sheet.apply", json!({"sheet": format!("{edited}{later}\n"), "force": true})).unwrap();
    let a = clips(&s);
    assert_eq!(a.iter().find(|c| c.0 == left.id.0).unwrap().1.name, "renamed");
    assert!(s.active_sequence().unwrap().markers.iter().any(|m| m.name == "later edit"), "the newer marker stays");
}

#[test]
fn an_edit_that_cannot_land_where_the_line_says_changes_nothing() {
    let mut s = demo();
    s.state.linked_selection = true;
    let before = Arc::clone(&s.project);
    let (left, _) = adjacent_v1(&s);
    assert!(left.link.is_some(), "the demo links picture and sound");
    let text = sheet(&mut s);
    // a slip carries the linked sound, whose line says it stays: refused, all taken back
    let e = apply(&mut s, &set(&text, left.id.0, 4, &fmt3(left.source_in.seconds() + 0.5))).unwrap_err().to_string();
    assert!(e.contains("nothing was changed"), "{e}");
    assert!(*s.project == *before);
    // deleting the picture's line alone takes its sound too: refused
    let e = apply(&mut s, &mark_delete(&text, &format!("c{}#", left.id.0))).unwrap_err().to_string();
    assert!(e.contains("nothing was changed"), "{e}");
    assert!(*s.project == *before);
}

#[test]
fn slipping_both_linked_lines_slips_once() {
    let mut s = demo();
    let (left, _) = adjacent_v1(&s);
    let partner = clips(&s).into_iter().find(|c| c.1.link == left.link && c.0 != left.id.0).unwrap().1;
    let text = sheet(&mut s);
    let want = left.source_in.seconds() + 0.5;
    let edited = set(&set(&text, left.id.0, 4, &fmt3(want)), partner.id.0, 4, &fmt3(partner.source_in.seconds() + 0.5));
    apply(&mut s, &edited).unwrap();
    let q = s.active_sequence().unwrap();
    assert_eq!(fmt3(q.find_item(partner.id).unwrap().1.source_in.seconds()), fmt3(partner.source_in.seconds() + 0.5));
    assert_eq!(fmt3(q.find_item(left.id).unwrap().1.source_in.seconds()), fmt3(want), "slipped by half a second, not a whole one");
}

#[test]
fn labels_deletes_and_markers_go_through() {
    let mut s = demo();
    s.execute("markers.add", json!({"seconds": 1.0, "name": "old"})).unwrap();
    let (left, _) = adjacent_v1(&s);
    let partner = clips(&s).into_iter().find(|c| c.1.link == left.link && c.0 != left.id.0).unwrap().0;
    let (_, right) = adjacent_v1(&s);
    let text = sheet(&mut s);
    let mut edited = mark_delete(&mark_delete(&text, &format!("c{}#", left.id.0)), &format!("c{partner}#"));
    edited = set(&edited, right.id.0, 6, "the door, wide");
    let m = text.lines().find(|l| l.starts_with('m') && l.contains("\"old\"")).unwrap();
    edited = edited.replace(m, &m.replace("\"old\"", "\"new name\""));
    edited.push_str("m+ 3.0 0 \"added\" \"by the sheet\"\n");
    let r = apply(&mut s, &edited).unwrap();
    assert!(r["applied"].as_u64().unwrap() >= 4, "{r}");
    let q = s.active_sequence().unwrap();
    assert!(q.find_item(left.id).is_none() && q.find_item(ClipId(partner)).is_none());
    assert_eq!(q.find_item(right.id).unwrap().1.name, "the door, wide");
    let names: Vec<_> = q.markers.iter().map(|m| m.name.as_str()).collect();
    assert!(names.contains(&"new name") && names.contains(&"added") && !names.contains(&"old"), "{names:?}");
}

#[test]
fn a_dry_run_says_what_it_would_do_and_does_nothing() {
    let mut s = demo();
    let (left, _) = adjacent_v1(&s);
    let text = sheet(&mut s);
    let before = Arc::clone(&s.project);
    let r = s.execute("hyprcut.sheet.apply", json!({"sheet": set(&text, left.id.0, 6, "x"), "dryRun": true})).unwrap();
    assert_eq!(r["commands"][0]["id"], "clip.rename");
    assert!(*s.project == *before);
}

#[test]
fn bad_lines_are_refused_with_their_line_number() {
    let mut s = demo();
    let text = sheet(&mut s);
    let (left, right) = adjacent_v1(&s);
    for (edited, says) in [
        (set(&text, left.id.0, 1, "A1"), "picture stays"),
        (set(&text, left.id.0, 1, "V9"), "no track V9"),
        (set(&text, left.id.0, 5, "f99"), "not in the sheet's file list"),
        (set(&text, left.id.0, 3, "0.000"), "end before it starts"),
        (text.replace(&format!("c{}#", right.id.0), "c999999#"), "not in the film"),
        (text.clone() + "nonsense here\n", "unknown line"),
    ] {
        let e = apply(&mut s, &edited).unwrap_err().to_string();
        assert!(e.contains(says) && e.contains("line "), "{says}: {e}");
    }
}

/// RE-09: a marker line cut short is refused, naming the line; it never empties a note's text.
#[test]
fn a_short_marker_line_is_refused_and_the_note_keeps_its_text() {
    let mut s = demo();
    s.execute("markers.add", json!({"seconds": 1.0, "name": "door", "comment": "keep these words"})).unwrap();
    let text = sheet(&mut s);
    let before = Arc::clone(&s.project);
    let line = text.lines().find(|l| l.starts_with('m') && l.contains("\"door\"")).unwrap().to_string();
    let w = words(&line).unwrap();
    // the line with its comment cut off, and with name and comment cut off
    for short in [format!("{} {} {} {}", w[0], w[1], w[2], quote(&w[3])), format!("{} {} {}", w[0], w[1], w[2])] {
        let e = apply(&mut s, &text.replace(&line, &short)).unwrap_err().to_string();
        assert!(e.contains("line ") && e.contains("missing"), "{e}");
        assert!(*s.project == *before, "the note is unchanged");
    }
    // a negative length is refused, not clamped
    let neg = format!("{} {} -1.0 {} {}", w[0], w[1], quote(&w[3]), quote(&w[4]));
    let e = apply(&mut s, &text.replace(&line, &neg)).unwrap_err().to_string();
    assert!(e.contains("duration") && e.contains("line "), "{e}");
}

/// RE-09: the stamp covers a clip's state (enabled, speed), so a sheet made before that changed is stale.
#[test]
fn disabling_a_clip_makes_an_old_sheet_stale() {
    let mut s = demo();
    let text = sheet(&mut s);
    let (left, _) = adjacent_v1(&s);
    s.execute("clip.enable", json!({"clips": [left.id.0], "enabled": false})).unwrap();
    let e = apply(&mut s, &text).unwrap_err().to_string();
    assert!(e.contains("changed since this sheet was made"), "{e}");
}

#[test]
fn the_sheet_lists_a_clips_alternative_takes_and_still_applies_unchanged() {
    let mut s = demo();
    let text = sheet(&mut s);
    let anchor = text.lines().find(|l| l.starts_with('c')).and_then(|l| l.split_whitespace().next()).unwrap().to_string();
    s.execute("hyprcut.alt.add", json!({"clip": anchor, "inSeconds": 1.5, "lenSeconds": 2.0, "why": "the steadier one", "clipWhy": "first pick"})).unwrap();
    let text = sheet(&mut s);
    let id = anchor.split('#').next().unwrap();
    let mut lines = text.lines().skip_while(|l| !l.starts_with(&format!("{id}#")));
    assert!(lines.next().is_some(), "{text}");
    let under: Vec<&str> = lines.take_while(|l| l.starts_with("  #")).collect();
    assert!(under.iter().any(|l| l.contains("takes 1") && l.contains("\"first pick\"")), "{text}");
    assert!(under.iter().any(|l| l.contains("alt 1: f") && l.contains("@1.500 len 2.000") && l.contains("\"the steadier one\"")), "{text}");
    assert_eq!(apply(&mut s, &text).unwrap()["applied"], 0, "the takes lines are for reading only");
}
