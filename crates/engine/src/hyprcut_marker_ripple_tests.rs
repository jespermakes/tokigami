//! RE-06: notes and privacy markers ripple with the cut and survive a ripple delete over them.

use filmcraft_project::ClipId;
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::Session;

/// Three 48-frame clips in a row on V1 (with linked sound on A1): their ids.
fn three_clips(s: &mut Session) -> [ClipId; 3] {
    s.execute("file.openDemoProject", json!({})).unwrap();
    s.execute("file.newSequence", json!({"name": "Ripple notes", "video": 1, "audio": 1})).unwrap();
    let rate = s.sequence_rate();
    let item = s.project.items.values().find(|i| i.has_video() && i.has_audio() && i.as_media().is_some()).map(|i| i.id).unwrap();
    for n in 0..3 {
        s.execute("timeline.place", json!({"item": item.0, "frame": 48 * n, "sourceIn": rate.tick_of(48).0, "duration": rate.tick_of(48).0})).unwrap();
    }
    let q = s.active_sequence().unwrap();
    [0, 1, 2].map(|n| q.video_tracks[0].items[n].id)
}

fn marker_at(s: &Session, id: &Value) -> Option<Tick> {
    s.active_sequence().unwrap().markers.iter().find(|m| json!(m.id.0) == *id).map(|m| m.start)
}

#[test]
fn a_new_session_ripples_markers_under_the_skin() {
    assert!(Session::default().state.ripple_sequence_markers);
}

#[test]
fn ripple_delete_moves_notes_after_the_cut_and_keeps_notes_and_blurs_inside_it() {
    let mut s = Session::default();
    let [_, middle, _] = three_clips(&mut s);
    let f = |n: i64| s.sequence_rate().tick_of(n);
    let (f48, f60, f70, f80, f120) = (f(48), f(60), f(70), f(80), f(120));
    let after = s.execute("hyprcut.note.add", json!({"text": "cut here", "time": f120.0})).unwrap()["note"].clone();
    let inside = s.execute("hyprcut.note.add", json!({"text": "too long", "time": f60.0})).unwrap()["note"].clone();
    let blur = s.execute("markers.add", json!({"time": f70.0, "name": "BLUR NOT CONVERTED"})).unwrap()["marker"].clone();
    let plain = s.execute("markers.add", json!({"time": f80.0, "name": "beat"})).unwrap()["marker"].clone();

    s.execute("edit.rippleDelete", json!({"clips": [middle.0]})).unwrap();
    assert_eq!(marker_at(&s, &after), Some(f120 - f48), "a note after the cut moves up by its length");
    assert_eq!(marker_at(&s, &inside), Some(f48), "a note inside the cut stays, at the cut point");
    assert_eq!(marker_at(&s, &blur), Some(f48), "a privacy marker inside the cut stays, at the cut point");
    assert_eq!(marker_at(&s, &plain), None, "a plain marker inside the cut goes, as stock does");
    s.active_sequence().unwrap().check().unwrap();
}

fn sheet(s: &mut Session) -> String {
    s.execute("hyprcut.sheet", json!({})).unwrap()["sheet"].as_str().unwrap().to_string()
}

#[test]
fn the_sheet_refuses_to_change_or_delete_a_privacy_marker_unless_the_call_says_so() {
    let mut s = Session::default();
    three_clips(&mut s);
    let id = s.execute("markers.add", json!({"seconds": 1.0, "name": "BLUR NOT CONVERTED"})).unwrap()["marker"].as_u64().unwrap();
    let text = sheet(&mut s);
    let line = text.lines().find(|l| l.starts_with(&format!("m{id}#"))).unwrap().to_string();
    let anchor = line.split_whitespace().next().unwrap().to_string();
    let before = s.project.clone();

    // a whole sheet with -m on it, and an anchored rename and delete: all refused, nothing changes
    let marked = text.replace(&line, &format!("-{line}"));
    let e = s.execute("hyprcut.sheet.apply", json!({"sheet": marked})).unwrap_err().to_string();
    assert!(e.contains("privacy marker"), "{e}");
    for edits in [format!("{anchor} name \"gone\""), format!("delete {anchor}")] {
        let e = s.execute("hyprcut.sheet.edit", json!({"edits": edits})).unwrap_err().to_string();
        assert!(e.contains("privacy marker"), "{e}");
    }
    assert_eq!(*s.project, *before, "the privacy marker is untouched");

    // when the call says so, it goes
    s.execute("hyprcut.sheet.apply", json!({"sheet": marked, "blurMarkers": true})).unwrap();
    assert!(s.active_sequence().unwrap().markers.iter().all(|m| m.id.0 != id));
}
