//! Tests of [`crate::hyprcut_record_place`]: which take each line gets, and a fake film box laid
//! into a new sequence, in order, as one undo step, without touching an earlier placement.

use super::*;
use crate::voiceover::write_wav_f32;

fn rec(chapter: usize, line: usize, take: u32, verdict: &str, file: &str, seconds: f64) -> TakeRecord {
    TakeRecord { chapter, line, take, text: format!("line {line}"), verdict: verdict.into(), kept: false, file: file.into(), seconds }
}

#[test]
fn a_line_gets_its_last_kept_take_else_its_last_good_one() {
    let mut takes = vec![
        rec(0, 0, 1, "good", "a1", 1.0),
        rec(0, 0, 2, "good", "a2", 1.0),
        rec(0, 1, 1, "good", "b1", 1.0),
        rec(0, 1, 2, "clipped", "b2", 1.0),
        rec(0, 2, 1, "quiet", "c1", 1.0),
        rec(1, 0, 1, "good", "d1", 1.0),
    ];
    takes.push(rec(0, 0, 1, "kept", "", 0.0));
    let folded = fold_kept(takes);
    let files: Vec<String> = pick(&folded, None).into_iter().map(|t| t.file).collect();
    assert_eq!(files, ["a1", "b1", "d1"], "kept beats a later good take; a clipped take is never placed");
    let ch1: Vec<String> = pick(&folded, Some(1)).into_iter().map(|t| t.file).collect();
    assert_eq!(ch1, ["d1"]);
    assert_eq!(unplaceable(&folded, &pick(&folded, None), None), [(0, 2)], "a line with only bad takes is reported");
}

/// A box with three lines in chapter 1 (line 2 recorded out of order), one in chapter 2, and a
/// clipped take that must stay out.
fn fake_box() -> (tempfile::TempDir, Vec<f64>) {
    let dir = tempfile::tempdir().unwrap();
    let raw = out_dir(dir.path());
    std::fs::create_dir_all(raw.join("ch01")).unwrap();
    let lengths = [0.8, 1.3, 0.6];
    let mut log = String::new();
    let mut write = |c: usize, l: usize, t: u32, verdict: &str, secs: f64| {
        let name = format!("ch{:02}/ch{:02}-l{:03}-t{t}.wav", c + 1, c + 1, l + 1);
        let n = (secs * 48_000.0) as usize;
        let samples: Vec<f32> = (0..n).map(|i| 0.2 * ((i as f32) * 0.05).sin()).collect();
        std::fs::create_dir_all(raw.join(format!("ch{:02}", c + 1))).unwrap();
        std::fs::write(raw.join(&name), write_wav_f32(&samples, 48_000)).unwrap();
        log.push_str(&serde_json::to_string(&rec(c, l, t, verdict, raw.join(&name).to_str().unwrap(), secs)).unwrap());
        log.push('\n');
    };
    write(0, 0, 1, "good", lengths[0]);
    write(0, 2, 1, "good", lengths[2]);
    write(0, 1, 1, "clipped", 3.0);
    write(0, 1, 2, "good", lengths[1]);
    write(1, 0, 1, "good", 0.5);
    std::fs::write(raw.join("takes.jsonl"), log).unwrap();
    (dir, lengths.to_vec())
}

fn clips(s: &Session, seq: u64) -> Vec<(i64, i64)> {
    let q = s.project.sequence(filmcraft_project::ItemId(seq)).unwrap();
    let mut v: Vec<(i64, i64)> = q.audio_tracks[0].items.iter().map(|i| (i.start.0, i.end().0)).collect();
    v.sort_unstable();
    v
}

#[test]
fn a_chapter_lands_in_a_new_sequence_one_clip_per_line_in_order() {
    let (dir, lengths) = fake_box();
    let mut s = Session::default();
    let steps = s.history.undo.len();
    let seqs = s.project.sequences().count();
    let p = json!({"box": dir.path().to_str().unwrap(), "chapter": 1, "gap": 0.5, "wait": true});
    let r = s.execute(CMD, p.clone()).unwrap();
    assert_eq!(r["name"], "vo record 1");
    let lines: Vec<u64> = r["placed"].as_array().unwrap().iter().map(|x| x["line"].as_u64().unwrap()).collect();
    assert_eq!(lines, [1, 2, 3], "script order, not recording order");
    assert_eq!(r["placed"][1]["take"], 2, "the clipped take stays out");
    let first = r["sequence"].as_u64().unwrap();
    let spans = clips(&s, first);
    assert_eq!(spans.len(), 3, "one clip per line");
    for (i, w) in spans.windows(2).enumerate() {
        assert!(w[1].0 > w[0].1, "a gap after line {}", i + 1);
    }
    for (span, secs) in spans.iter().zip(&lengths) {
        let len = (span.1 - span.0) as f64 / TICKS_PER_SECOND as f64;
        assert!((len - secs).abs() < 0.1, "each clip is its whole take: {len} vs {secs}");
    }
    assert_eq!(s.history.undo.len(), steps + 1, "one undo step");

    // a second run makes number 2 and leaves the first alone
    let r2 = s.execute(CMD, p).unwrap();
    assert_eq!(r2["name"], "vo record 2");
    assert_ne!(r2["sequence"], r["sequence"]);
    assert_eq!(clips(&s, first), spans, "the first placement is untouched");
    assert_eq!(s.project.sequences().count(), seqs + 2);

    s.undo();
    assert_eq!(s.project.sequences().count(), seqs + 1, "one undo takes the second placement away whole");
    assert_eq!(clips(&s, first), spans);
}

#[test]
fn without_wait_the_takes_are_read_off_the_calling_thread_then_placed_by_poll() {
    let (dir, _) = fake_box();
    let mut s = Session::default();
    let seqs = s.project.sequences().count();
    let r = s.execute(CMD, json!({"box": dir.path().to_str().unwrap()})).unwrap();
    assert_eq!(r["loading"], true);
    assert_eq!(s.project.sequences().count(), seqs, "nothing placed before the worker is done");
    let t0 = std::time::Instant::now();
    while s.project.sequences().count() == seqs && t0.elapsed() < std::time::Duration::from_secs(10) {
        std::thread::sleep(std::time::Duration::from_millis(5));
        poll(&mut s);
    }
    let q = s.project.sequences().find(|q| q.name == "vo record 1").expect("poll placed it");
    assert_eq!(clips(&s, q.id.0).len(), 4, "every chapter when none is named");
}

#[test]
fn a_box_without_takes_or_good_ones_places_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Session::default();
    let seqs = s.project.sequences().count();
    assert!(s.execute(CMD, json!({"box": dir.path().to_str().unwrap(), "wait": true})).is_err());
    let raw = out_dir(dir.path());
    std::fs::create_dir_all(&raw).unwrap();
    std::fs::write(raw.join("takes.jsonl"), serde_json::to_string(&rec(0, 0, 1, "quiet", "x.wav", 1.0)).unwrap()).unwrap();
    assert!(s.execute(CMD, json!({"box": dir.path().to_str().unwrap(), "wait": true})).is_err());
    assert!(s.execute(CMD, json!({"box": dir.path().to_str().unwrap(), "chapter": 0, "wait": true})).is_err());
    assert_eq!(s.project.sequences().count(), seqs);
}
