//! The rough cut lands on its own sequence, a chapter at a time, one undo step each; a final
//! replaces its draft; it never touches the user's sequence.

use std::sync::Mutex;

use filmcraft_media::DemoScene;
use serde_json::{Value, json};

use super::*;
use crate::Session;

/// The run is one per process: the tests take turns.
static TURN: Mutex<()> = Mutex::new(());

/// A film with one 2 s movie in its bin and the user's own (emptied) sequence open: (session,
/// the user's sequence, the movie's path).
fn film() -> (Session, ItemId, String) {
    reset();
    let dir = crate::media_test_util::tmp_dir("live");
    let movie = dir.join("take.mp4");
    crate::media_test_util::make_movie(&movie, DemoScene::Aurora, 64, 36, 48);
    let (mut s, _, mine) = crate::media_test_util::session_with(&[&movie]);
    let q = s.active_sequence().unwrap();
    let all: Vec<u64> = q.video_tracks.iter().chain(&q.audio_tracks).flat_map(|t| t.items.iter().map(|i| i.id.0)).collect();
    s.execute("timeline.delete", json!({"clips": all})).unwrap();
    (s, mine, movie.to_string_lossy().into_owned())
}

fn t(sec: u32) -> String {
    format!("2026-12-18T21:{:02}:{:02}.000+01:00", sec / 60, sec % 60)
}

fn run_line() -> Value {
    json!({"v":1,"t":t(0),"event":"run","film":"door","title":"Door",
        "chapters":[{"key":"c1","title":"One","planned":1.0},{"key":"c2","title":"Two","planned":1.0},{"key":"c3","title":"Three","planned":1.0}],
        "stages":["cut","review","fix"]})
}

fn status(sec: u32, event: &str, ch: &str, draft: bool) -> Value {
    json!({"v":1,"t":t(sec),"event":event,"chapter":ch,"file":land_path(ch, draft)})
}

fn land_path(ch: &str, draft: bool) -> String {
    if draft { format!("land/{ch}.draft.json") } else { format!("land/{ch}.json") }
}

/// A chapter of `n` linked picture-and-sound clips of 0.25 s, `duration` long.
fn land_file(ch: &str, file: &str, n: usize, duration: f64) -> Value {
    let mut clips = Vec::new();
    for k in 0..n {
        let tin = k as f64 * 0.25;
        clips.push(
            json!({"id":format!("v{k}"),"track":"V1","in":tin,"out":tin+0.25,"file":file,"src":tin,"link":format!("a{k}"),"label":format!("{ch} shot {k}")}),
        );
        clips.push(json!({"id":format!("a{k}"),"track":"A1","in":tin,"out":tin+0.25,"file":file,"src":tin,"link":format!("v{k}")}));
    }
    json!({"v":1,"chapter":ch,"duration":duration,"clips":clips,"markers":[{"at":0.0,"name":ch,"comment":""}]})
}

fn feed_one(s: &mut Session, lines: Vec<Value>, lands: Vec<(String, Value)>) -> Value {
    let lands: serde_json::Map<String, Value> = lands.into_iter().collect();
    s.execute(FEED, json!({"lines": lines, "lands": lands})).unwrap()
}

/// The run's clips as (start seconds, is picture, name), sorted.
fn run_clips(s: &Session) -> Vec<(f64, bool, String)> {
    let seq = with(|st| st.seq).unwrap();
    let q = s.project.sequence(seq).unwrap();
    let mut v: Vec<(f64, bool, String)> = q
        .video_tracks
        .iter()
        .map(|t| (t, true))
        .chain(q.audio_tracks.iter().map(|t| (t, false)))
        .flat_map(|(t, video)| t.items.iter().map(move |i| (i.start.0 as f64 / TICKS_PER_SECOND as f64, video, i.name.clone())))
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

fn clip_count(s: &Session, seq: ItemId) -> usize {
    s.project.sequence(seq).map(|q| q.video_tracks.iter().chain(&q.audio_tracks).map(|t| t.items.len()).sum()).unwrap_or(0)
}

#[test]
fn drafts_land_in_their_slots_out_of_order_and_a_final_replaces_its_draft() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (mut s, mine, file) = film();
    feed_one(&mut s, vec![run_line()], vec![]);
    let steps = s.history.undo.len();
    // chapter 3 first: it lands in its own slot, after the room held for 1 and 2
    let r = feed_one(&mut s, vec![status(10, "draft", "c3", true)], vec![(land_path("c3", true), land_file("c3", &file, 2, 1.0))]);
    assert!(r["landed"][0]["at"].as_f64().is_some_and(|at| at > 1.5), "chapter 3 sits after the room held for 1 and 2: {r}");
    let seq = with(|st| st.seq).unwrap();
    assert_ne!(seq, mine);
    assert_eq!(s.state.active_sequence, Some(seq), "the first landing switches the timeline to the run");
    // the user goes back to their own sequence; later landings leave them there
    s.execute("sequence.open", json!({"item": mine.0})).unwrap();
    feed_one(&mut s, vec![status(20, "draft", "c1", true)], vec![(land_path("c1", true), land_file("c1", &file, 3, 1.0))]);
    assert_eq!(s.state.active_sequence, Some(mine), "a later landing does not take the timeline away");
    let drafts = clip_count(&s, seq);
    assert_eq!(drafts, 2 * (2 + 3), "picture and sound of both drafts");
    // the final of chapter 1 has one clip less: it replaces the draft, nothing of the draft stays
    feed_one(&mut s, vec![status(30, "final", "c1", false)], vec![(land_path("c1", false), land_file("c1", &file, 2, 1.0))]);
    assert_eq!(clip_count(&s, seq), 2 * (2 + 2));
    let marks = s.project.sequence(seq).unwrap().markers.len();
    assert_eq!(marks, 2, "a chapter's markers come with its final and go with its draft: one each here");
    assert_eq!(s.history.undo.len(), steps + 3, "one undo step a landing");
    assert_eq!(clip_count(&s, mine), 0, "the user's sequence is never touched");
    let linked = s.project.sequence(seq).unwrap().video_tracks[0].items.iter().all(|i| i.link.is_some());
    assert!(linked, "a picture and its own sound land linked");
    s.undo();
    assert_eq!(clip_count(&s, seq), drafts, "undo brings the draft back");
}

#[test]
fn a_chapter_that_lands_longer_than_its_slot_moves_the_chapters_after_it() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (mut s, _, file) = film();
    feed_one(&mut s, vec![run_line()], vec![]);
    feed_one(&mut s, vec![status(10, "draft", "c2", true)], vec![(land_path("c2", true), land_file("c2", &file, 1, 1.0))]);
    let first = |s: &Session, ch: &str| run_clips(s).iter().find(|c| c.2.starts_with(ch)).map(|c| c.0);
    let before = first(&s, "c2").unwrap();
    feed_one(&mut s, vec![status(20, "draft", "c1", true)], vec![(land_path("c1", true), land_file("c1", &file, 1, 3.0))]);
    let after = first(&s, "c2").unwrap();
    assert!(after > before, "chapter 2 moved along when chapter 1 came in longer than planned: {before} -> {after}");
    let c1_end = run_clips(&s).iter().filter(|c| c.2.starts_with("c1")).map(|c| c.0 + 0.25).fold(0.0, f64::max);
    assert!(after >= c1_end, "and nothing overlaps");
    let seq = with(|st| st.seq).unwrap();
    let mark = s.project.sequence(seq).unwrap().markers.iter().find(|m| m.name == "c2").map(|m| m.start.0 as f64 / TICKS_PER_SECOND as f64);
    assert!(mark.is_some_and(|m| (m - after).abs() < 0.01), "chapter 2's marker moved with its clips: {mark:?} vs {after}");
}

#[test]
fn footage_not_in_the_bin_is_asked_for_and_nothing_changes() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (mut s, _, _) = film();
    feed_one(&mut s, vec![run_line()], vec![]);
    let before = s.project.clone();
    let board = snapshot().unwrap().0;
    let r = feed_one(&mut s, vec![status(10, "draft", "c1", true)], vec![(land_path("c1", true), land_file("c1", "/nowhere/new.mp4", 1, 1.0))]);
    assert_eq!(r["needs"], json!(["/nowhere/new.mp4"]));
    assert!(std::sync::Arc::ptr_eq(&s.project, &before), "the film is as it was");
    assert_eq!(snapshot().unwrap().0, board, "the run is as it was, so the same lines can come again after the import");
}

#[test]
fn a_bad_land_file_and_an_error_line_show_on_the_run_and_the_rest_goes_on() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (mut s, _, file) = film();
    feed_one(&mut s, vec![run_line()], vec![]);
    let broken = json!({"v":1,"chapter":"c2","duration":1.0,"clips":[{"track":"V12","in":0.0,"out":1.0,"file":file,"src":0.0}]});
    let r = feed_one(
        &mut s,
        vec![
            status(10, "draft", "c2", true),
            status(11, "draft", "c1", true),
            json!({"v":1,"t":t(12),"event":"error","chapter":"c3","stage":"cut","message":"the agent gave up","fatal":false}),
        ],
        vec![(land_path("c2", true), broken), (land_path("c1", true), land_file("c1", &file, 1, 1.0))],
    );
    assert_eq!(r["landed"].as_array().map(Vec::len), Some(1), "chapter 1 still lands: {r}");
    let (board, unread, _) = snapshot().unwrap();
    assert!(unread.iter().any(|u| u.contains("c2.draft")), "{unread:?}");
    assert!(board.error.as_ref().is_some_and(|e| e.0.contains("gave up") && !e.1));
    assert!(!board.ended());
}

#[test]
fn chapters_shifted_by_an_earlier_landing_keep_every_clip_and_their_finals_still_replace_them() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (mut s, _, file) = film();
    feed_one(&mut s, vec![run_line()], vec![]);
    // later chapters first, butting up against each other (3 clips of 0.25 s in 0.75 s), then
    // earlier ones shorter than planned (the rest moves left) and longer, off the frame grid
    let steps: [(u32, &str, bool, usize, f64); 5] =
        [(10, "c3", true, 3, 0.75), (20, "c2", true, 3, 0.75), (30, "c1", true, 3, 0.77), (40, "c2", false, 4, 1.07), (50, "c1", false, 4, 1.37)];
    for (sec, ch, draft, n, dur) in steps {
        let event = if draft { "draft" } else { "final" };
        feed_one(&mut s, vec![status(sec, event, ch, draft)], vec![(land_path(ch, draft), land_file(ch, &file, n, dur))]);
    }
    let seq = with(|st| st.seq).unwrap();
    assert_eq!(clip_count(&s, seq), 2 * (4 + 4 + 3), "every clip of c1 final, c2 final and c3 draft, picture and sound");
    let clips = run_clips(&s);
    for ch in ["c1", "c2", "c3"] {
        let pictures = clips.iter().filter(|c| c.1 && c.2.starts_with(ch)).count();
        assert!(pictures > 0, "{ch} has its pictures: {clips:?}");
    }
}

/// A chapter of `n` linked clips that tile its whole `duration` edge to edge (lengths off the
/// frame grid, as an agent's cut gives them).
fn tiled(ch: &str, file: &str, n: usize, duration: f64) -> Value {
    let step = duration / n as f64;
    let mut clips = Vec::new();
    for k in 0..n {
        let (tin, tout) = (k as f64 * step, (k + 1) as f64 * step);
        clips
            .push(json!({"id":format!("v{k}"),"track":"V1","in":tin,"out":tout,"file":file,"src":0.1,"link":format!("a{k}"),"label":format!("{ch} shot {k}")}));
        clips.push(json!({"id":format!("a{k}"),"track":"A1","in":tin,"out":tout,"file":file,"src":0.1,"link":format!("v{k}")}));
    }
    json!({"v":1,"chapter":ch,"duration":duration,"clips":clips})
}

#[test]
fn chapters_cut_edge_to_edge_off_the_frame_grid_all_land_when_earlier_ones_move_them() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (mut s, _, file) = film();
    feed_one(&mut s, vec![run_line()], vec![]);
    let steps: [(u32, &str, bool, usize, f64); 6] = [
        (10, "c3", true, 3, 0.77),
        (20, "c2", true, 3, 0.83),
        (30, "c1", true, 3, 0.71),
        (40, "c2", false, 4, 1.09),
        (50, "c3", false, 4, 0.93),
        (60, "c1", false, 4, 1.37),
    ];
    for (sec, ch, draft, n, dur) in steps {
        let event = if draft { "draft" } else { "final" };
        let r = feed_one(&mut s, vec![status(sec, event, ch, draft)], vec![(land_path(ch, draft), tiled(ch, &file, n, dur))]);
        assert!(r["errors"].as_array().is_none_or(Vec::is_empty), "{ch} {event} landed: {r}");
    }
    let seq = with(|st| st.seq).unwrap();
    assert_eq!(clip_count(&s, seq), 2 * (4 + 4 + 4), "every clip of the three finals");
}

#[test]
fn a_landing_changes_the_film_as_often_for_forty_clips_as_for_four() {
    // a command per clip copied the whole film each time and froze the window on a 1 h film
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (mut s, _, file) = film();
    feed_one(&mut s, vec![run_line()], vec![]);
    feed_one(&mut s, vec![status(5, "draft", "c3", true)], vec![(land_path("c3", true), tiled("c3", &file, 2, 1.0))]);
    let mut changes = Vec::new();
    for (sec, ch, n) in [(10, "c2", 4), (20, "c1", 40)] {
        let before = s.revision;
        let r = feed_one(&mut s, vec![status(sec, "draft", ch, true)], vec![(land_path(ch, true), tiled(ch, &file, n, 2.0))]);
        assert!(r["landed"][0]["moved"].as_u64().is_some_and(|m| m > 0), "{ch} moved the chapters after it: {r}");
        changes.push(s.revision - before);
    }
    assert_eq!(changes[0], changes[1], "the film changes the same number of times however many clips land: {changes:?}");
}
