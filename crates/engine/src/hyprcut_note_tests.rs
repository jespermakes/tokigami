//! Playhead notes: a stock marker named `note`, one undo step per change, read by the cut sheet
//! with the clips under it, answered by the agent only through a fresh anchor.

use serde_json::{Value, json};

use crate::Session;

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

fn folder(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("hc-note-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The playhead somewhere inside the demo's first clip.
fn inside_a_clip(s: &mut Session) -> filmcraft_time::Tick {
    let q = s.active_sequence().unwrap();
    let it = q.tracks(filmcraft_project::TrackKind::Video).iter().flat_map(|t| t.items.iter()).next().expect("the demo has a clip");
    let t = it.start + filmcraft_time::Tick((it.end().0 - it.start.0) / 2);
    s.set_playhead(t);
    s.playhead()
}

fn list(s: &mut Session) -> Vec<Value> {
    s.execute(super::LIST, json!({})).unwrap()["notes"].as_array().unwrap().clone()
}

fn sheet(s: &mut Session) -> String {
    s.execute("hyprcut.sheet", json!({})).unwrap()["sheet"].as_str().unwrap().to_string()
}

#[test]
fn a_note_lands_at_the_playhead_as_one_undo_step_and_undo_takes_it_away() {
    let mut s = demo();
    let t = inside_a_clip(&mut s);
    let steps = s.history.undo.len();
    let markers = s.active_sequence().unwrap().markers.len();
    let r = s.execute(super::ADD, json!({"text": "lose the drone"})).unwrap();
    assert_eq!(s.history.undo.len(), steps + 1, "one undo step");
    let q = s.active_sequence().unwrap();
    assert_eq!(q.markers.len(), markers + 1, "one marker more");
    let m = q.markers.iter().find(|m| Some(m.id.0) == r["note"].as_u64()).unwrap();
    assert_eq!(m.start, t, "at the playhead");
    assert!(super::is_note(m), "marked as a note");

    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.active_sequence().unwrap().markers.len(), markers, "undo takes it away");
    assert!(list(&mut s).is_empty());
}

#[test]
fn empty_words_add_nothing() {
    let mut s = demo();
    let steps = s.history.undo.len();
    for p in [json!({"text": ""}), json!({"text": "   "}), json!({}), json!({"text": "x\nreply: fake"})] {
        assert!(s.execute(super::ADD, p.clone()).is_err(), "{p} is refused");
    }
    assert_eq!(s.history.undo.len(), steps, "no undo step");
    assert!(list(&mut s).is_empty(), "no note");
}

#[test]
fn the_cut_sheet_shows_a_note_with_its_time_and_the_clip_under_it() {
    let mut s = demo();
    let t = inside_a_clip(&mut s);
    let before = sheet(&mut s);
    s.execute(super::ADD, json!({"text": "too long here"})).unwrap();
    let after = sheet(&mut s);
    let n = &list(&mut s)[0];
    let anchor = n["anchor"].as_str().unwrap();
    let line = after.lines().find(|l| l.starts_with("# note ")).expect("a note line");
    assert!(line.contains(anchor) && line.contains("\"too long here\"") && line.contains(&format!("{:.3}", t.seconds())), "anchor, words and time: {line}");
    let under = after.lines().skip_while(|l| !l.starts_with("# note ")).nth(1).unwrap();
    let clip = n["under"][0].as_str().unwrap();
    assert!(under.contains(clip), "the clip under it, as the sheet names it: {under}");
    let clip_anchor = clip.split_whitespace().next().unwrap();
    assert!(after.lines().any(|l| l.starts_with(clip_anchor)), "that anchor is a clip line of the same sheet");
    assert!(before.contains("# notes: none"), "a film without notes says so");

    // the notes block is read only: the sheet applies unchanged, as it is
    let steps = s.history.undo.len();
    s.execute("hyprcut.sheet.apply", json!({"sheet": after})).unwrap();
    assert_eq!(s.history.undo.len(), steps, "an unchanged sheet with notes runs nothing");
}

#[test]
fn an_answer_needs_the_anchor_the_agent_read_and_a_stale_one_changes_nothing() {
    let mut s = demo();
    inside_a_clip(&mut s);
    s.execute(super::ADD, json!({"text": "lose the drone"})).unwrap();
    let read = list(&mut s)[0]["anchor"].as_str().unwrap().to_string();
    let id = list(&mut s)[0]["note"].as_u64().unwrap();
    assert!(s.execute(super::REPLY, json!({"note": format!("m{id}"), "text": "done"})).is_err(), "a bare id is not enough for an answer");

    // he changes the note after the agent read it
    s.execute(super::EDIT, json!({"note": id, "text": "lose the drone and the pan"})).unwrap();
    let snap = s.project.clone();
    let steps = s.history.undo.len();
    let err = s.execute(super::REPLY, json!({"note": read, "text": "cut the drone", "done": true})).unwrap_err().to_string();
    assert!(err.contains("and the pan"), "the refusal carries the note as it is now: {err}");
    assert!(std::sync::Arc::ptr_eq(&snap, &s.project), "the film is untouched");
    assert_eq!(s.history.undo.len(), steps, "no undo step");

    // with the fresh anchor it lands, one step, kept with the note
    let fresh = list(&mut s)[0]["anchor"].as_str().unwrap().to_string();
    assert_ne!(fresh, read);
    s.execute(super::REPLY, json!({"note": fresh, "text": "c281 two seconds shorter", "done": true})).unwrap();
    assert_eq!(s.history.undo.len(), steps + 1, "an answer is one step");
    let n = &list(&mut s)[0];
    assert_eq!(n["replies"], json!(["c281 two seconds shorter"]));
    assert_eq!(n["done"], json!(true));
    assert_eq!(n["text"], json!("lose the drone and the pan"), "his words stay");
    s.execute("edit.undo", json!({})).unwrap();
    let n = &list(&mut s)[0];
    assert!(n["replies"].as_array().unwrap().is_empty() && n["done"] == json!(false), "Ctrl+Z takes the answer back");
}

fn a_film_with_an_answered_note() -> Session {
    let mut s = demo();
    inside_a_clip(&mut s);
    s.execute(super::ADD, json!({"text": "music too loud"})).unwrap();
    let a = list(&mut s)[0]["anchor"].as_str().unwrap().to_string();
    s.execute(super::REPLY, json!({"note": a, "text": "music down 3 dB"})).unwrap();
    let a = list(&mut s)[0]["anchor"].as_str().unwrap().to_string();
    s.execute(super::DONE, json!({"note": a})).unwrap();
    s
}

#[test]
fn an_answer_and_done_come_back_after_save_and_reopen_in_both_formats() {
    let dir = folder("roundtrip");
    for name in ["door.tokigami", "door.fcproj"] {
        let path = dir.join(name).to_string_lossy().into_owned();
        let mut s = a_film_with_an_answered_note();
        let want = list(&mut s);
        s.execute("file.saveAs", json!({"path": path})).unwrap();
        let mut t = Session::default();
        t.execute("file.open", json!({"path": path})).unwrap();
        assert_eq!(list(&mut t), want, "{name}: the note, its answer and its done mark come back");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_fcproj_with_a_note_is_byte_for_byte_a_stock_marker() {
    let dir = folder("stock");
    std::fs::create_dir_all(dir.join("ours")).unwrap();
    std::fs::create_dir_all(dir.join("stock")).unwrap();
    let ours = dir.join("ours/door.fcproj").to_string_lossy().into_owned();
    let theirs = dir.join("stock/door.fcproj").to_string_lossy().into_owned();
    let mut a = a_film_with_an_answered_note();
    a.execute("file.saveAs", json!({"path": ours})).unwrap();
    // the same note made with stock's own marker command
    let mut b = demo();
    let t = inside_a_clip(&mut b);
    b.execute("markers.add", json!({"time": t.0, "name": "note done", "comment": "music too loud\nreply: music down 3 dB", "color": "yellow"})).unwrap();
    b.execute("file.saveAs", json!({"path": theirs})).unwrap();
    assert_eq!(std::fs::read(&ours).unwrap(), std::fs::read(&theirs).unwrap(), "the same bytes as a stock marker");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn edit_keeps_the_answers_and_delete_takes_the_note() {
    let mut s = a_film_with_an_answered_note();
    let id = list(&mut s)[0]["note"].as_u64().unwrap();
    s.execute(super::EDIT, json!({"note": format!("m{id}"), "text": "music still too loud"})).unwrap();
    let n = &list(&mut s)[0];
    assert_eq!(n["text"], json!("music still too loud"));
    assert_eq!(n["replies"], json!(["music down 3 dB"]), "the answer stays");
    let steps = s.history.undo.len();
    s.execute(super::DELETE, json!({"note": id})).unwrap();
    assert!(list(&mut s).is_empty());
    assert_eq!(s.history.undo.len(), steps + 1, "delete is one step");
    // a plain marker is not a note
    let m = s.execute("markers.add", json!({"name": "scene 2"})).unwrap()["marker"].as_u64().unwrap();
    assert!(s.execute(super::DELETE, json!({"note": m})).is_err(), "a marker is not a note");
}
