//! The land contract reads what roughcut writes, refuses what it cannot know, and tells time left
//! honestly.

use serde_json::json;

use super::*;

fn run_line() -> Value {
    json!({"v":1,"t":"2026-12-18T21:00:00.000+01:00","event":"run","film":"door","title":"Door",
        "chapters":[{"key":"c1","title":"One","planned":30.0},{"key":"c2","title":"Two","planned":40.0},{"key":"c3","title":"Three","planned":50.0}],
        "stages":["cut","review","fix"],"after":["film"]})
}

fn at(min: u32) -> String {
    format!("2026-12-18T21:{min:02}:00.000+01:00")
}

fn stage(min: u32, ch: &str, st: &str, start: bool) -> Event {
    event(&json!({"v":1,"t":at(min),"event":"stage","chapter":ch,"stage":st,"state":if start {"start"} else {"end"}})).unwrap()
}

#[test]
fn every_event_of_the_contract_reads_and_a_newer_version_is_refused_by_name() {
    let lines = [
        run_line(),
        json!({"v":1,"t":at(1),"event":"stage","chapter":"c1","stage":"cut","state":"start"}),
        json!({"v":1,"t":at(2),"event":"draft","chapter":"c1","file":"land/c1.draft.json"}),
        json!({"v":1,"t":at(3),"event":"final","chapter":"c1","file":"land/c1.json"}),
        json!({"v":1,"t":at(4),"event":"error","chapter":null,"stage":null,"message":"x","fatal":true}),
        json!({"v":1,"t":at(5),"event":"done","ok":false}),
    ];
    for l in &lines {
        assert!(event(l).is_ok(), "{l}");
    }
    assert_eq!(event(&json!({"v":2,"t":at(1),"event":"done","ok":true})), Err(Unread::Newer(2)));
    assert!(matches!(event(&json!({"t":at(1),"event":"done"})), Err(Unread::Bad(_))), "no version is not version 1");
    let text = format!("{}\nnot json\n\n{}\n", run_line(), json!({"v":1,"t":at(1),"event":"what"}));
    let (events, bad) = read_lines(&text);
    assert_eq!(events.len(), 1);
    assert_eq!(bad.iter().map(|b| b.0).collect::<Vec<_>>(), vec![2, 4], "bad lines are named by number, the good ones still read");
}

#[test]
fn a_land_file_with_a_track_or_time_out_of_range_does_not_read() {
    let ok = json!({"v":1,"chapter":"c1","duration":10.0,"clips":[{"id":"a","track":"V1","in":0.0,"out":2.0,"file":"/x.mp4","src":1.0}]});
    assert!(land(&ok).is_ok());
    for (k, v) in [("track", json!("V10")), ("track", json!("B1")), ("out", json!(0.0)), ("file", json!("x.mp4")), ("src", json!(-1.0))] {
        let mut bad = ok.clone();
        bad["clips"][0][k] = v.clone();
        assert!(land(&bad).is_err(), "{k} = {v}");
    }
}

#[test]
fn slots_follow_film_order_and_a_landed_length_moves_the_chapters_after_it() {
    let mut b = Board::default();
    b.apply(&event(&run_line()).unwrap());
    let before = b.slots();
    assert!(before[1].0 < before[2].0 && before[0].0 == 0.0);
    b.landed("c3", 20.0, true, 10.0, 4); // out of order: the slots before it do not move
    assert_eq!(b.slots()[1], before[1]);
    b.landed("c1", 60.0, true, 11.0, 4);
    assert!(b.slots()[1].0 > before[1].0 && b.slots()[2].0 > before[2].0, "a longer first chapter pushes the rest along");
}

#[test]
fn time_left_waits_for_a_final_then_gives_a_range_that_shrinks() {
    let mut b = Board::default();
    b.apply(&event(&run_line()).unwrap());
    let t = |m: u32| unix(&at(m)).unwrap();
    for e in [stage(1, "c1", "cut", true), stage(1, "c2", "cut", true)] {
        b.apply(&e);
    }
    b.landed("c1", 30.0, true, t(5), 3);
    assert_eq!(b.time_left(t(6)), None, "a draft says nothing about how long a chapter takes");
    b.landed("c1", 30.0, false, t(11), 3); // c1 took 10 min
    b.apply(&stage(12, "c3", "cut", true));
    let (lo, hi) = b.time_left(t(12)).unwrap();
    assert!(lo <= hi && hi > 0.0);
    let (lo2, hi2) = b.time_left(t(14)).unwrap();
    assert!(lo2 <= lo && hi2 < hi, "the range shrinks while the chapters run");
    b.apply(&event(&json!({"v":1,"t":at(30),"event":"done","ok":true})).unwrap());
    assert_eq!(b.time_left(t(30)), None, "nothing is left once the run is done");
}

#[test]
fn an_error_is_kept_and_only_a_fatal_one_ends_the_run() {
    let mut b = Board::default();
    b.apply(&event(&run_line()).unwrap());
    b.apply(&event(&json!({"v":1,"t":at(2),"event":"error","chapter":"c2","stage":"fix","message":"the EDL does not check","fatal":false})).unwrap());
    assert!(b.error.as_ref().is_some_and(|e| e.0.contains("Two") && !e.1) && !b.ended());
    assert!(b.chapters[1].error.is_some());
    b.apply(&event(&json!({"v":1,"t":at(3),"event":"error","message":"out of tokens","fatal":true})).unwrap());
    assert!(b.ended());
}
