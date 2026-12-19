//! AG-08: the sheet diff. Identical sheets give an empty diff, a trim is one changed clip, a ripple
//! folds into a few lines, and a sheet kept from before a turn diffs against the film now.

use std::sync::Arc;
use std::time::Instant;

use filmcraft_project::{ClipId, ItemId, ItemKind, Label, TrackKind};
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

fn diff(s: &mut Session, p: Value) -> Value {
    s.execute("hyprcut.sheet.diff", p).unwrap()
}

/// A film of 2,000 clips: 1,000 two-second shots on V1, each with its linked sound on A1, played
/// from the demo's media. `notes` notes stand every 50 s.
pub(crate) fn big_film(notes: usize) -> Session {
    let mut s = demo();
    let seq = s.state.active_sequence.unwrap();
    let q = s.project.sequence(seq).unwrap();
    let pick = |k: TrackKind| q.tracks(k).iter().flat_map(|t| t.items.iter()).next().cloned();
    let v = pick(TrackKind::Video).expect("the demo has a picture clip");
    let a = pick(TrackKind::Audio).unwrap_or_else(|| v.clone());
    let p = Arc::make_mut(&mut s.project);
    let step = Tick::from_seconds_f64(2.0);
    let mut vs = Vec::new();
    let mut as_ = Vec::new();
    for i in 0..1000i64 {
        let link = p.alloc_id();
        for (tpl, out) in [(&v, &mut vs), (&a, &mut as_)] {
            let mut c = tpl.clone();
            c.id = ClipId(p.alloc_id());
            c.start = Tick(step.0 * i);
            c.duration = step;
            c.source_in = Tick::ZERO;
            c.speed = 1.0;
            c.link = Some(link);
            c.markers.clear();
            c.name = format!("shot {i}");
            out.push(c);
        }
    }
    let q = p.sequence_mut(seq).unwrap();
    for kind in [TrackKind::Video, TrackKind::Audio] {
        for t in q.tracks_mut(kind) {
            t.items.clear();
            t.transitions.clear();
        }
    }
    q.markers.clear();
    q.tracks_mut(TrackKind::Video)[0].items = vs;
    q.tracks_mut(TrackKind::Audio)[0].items = as_;
    for n in 0..notes {
        s.execute("hyprcut.note.add", json!({"text": format!("note {n}: tighten here?"), "seconds": 25.0 + 50.0 * n as f64})).unwrap();
    }
    s
}

/// The first clip line on track `track` of a sheet: (anchor, out).
fn first_clip(text: &str, track: &str) -> (String, f64) {
    let l = text.lines().find(|l| l.starts_with('c') && l.split_whitespace().nth(1) == Some(track)).expect("a clip line");
    let w: Vec<&str> = l.split_whitespace().collect();
    (w[0].to_string(), w[3].parse().unwrap())
}

/// The sequence copied, as a new sequence item whose clips all have new ids.
fn copy_sequence(s: &mut Session) -> ItemId {
    let seq = s.state.active_sequence.unwrap();
    let p = Arc::make_mut(&mut s.project);
    let item = p.items.get(&seq).unwrap().clone();
    let ItemKind::Sequence(q) = item.kind else { panic!("not a sequence") };
    let mut q = (*q).clone();
    for kind in [TrackKind::Video, TrackKind::Audio] {
        for t in q.tracks_mut(kind) {
            for it in &mut t.items {
                it.id = ClipId(p.alloc_id());
            }
        }
    }
    p.add_item("copy", Label::Forest, ItemKind::Sequence(Arc::new(q)), None)
}

#[test]
fn diff_of_identical_sequences_is_empty() {
    let mut s = demo();
    let seq = s.state.active_sequence.unwrap().0;
    let d = diff(&mut s, json!({"from": seq}));
    assert_eq!(d["empty"], true, "{}", d["diff"]);
    assert!(d["clips"]["same"].as_u64().unwrap() > 0);
    // a copy has new clip ids: matched by file and source in, still nothing changed
    let copy = copy_sequence(&mut s);
    let d = diff(&mut s, json!({"from": copy.0, "to": seq}));
    assert_eq!(d["empty"], true, "{}", d["diff"]);
    // a sheet kept as text, with every timecode and the says lines, reads the same as the film
    let rich = s.execute("hyprcut.sheet", json!({"timecode": "all"})).unwrap()["sheet"].as_str().unwrap().to_string();
    let d = diff(&mut s, json!({"from": rich}));
    assert_eq!(d["empty"], true, "{}", d["diff"]);
}

#[test]
fn a_trim_shows_as_one_changed_clip() {
    let mut s = demo();
    let before = sheet(&mut s);
    let (anchor, out) = first_clip(&before, "V1");
    s.execute("hyprcut.sheet.edit", json!({"edits": format!("{anchor} out {:.3}", out - 0.2)})).unwrap();
    let d = diff(&mut s, json!({"from": before}));
    assert_eq!(d["clips"]["changed"], 1, "{}", d["diff"]);
    for k in ["added", "removed", "moved"] {
        assert_eq!(d["clips"][k], 0, "{k}: {}", d["diff"]);
    }
    let text = d["diff"].as_str().unwrap();
    let changed: Vec<&str> = text.lines().filter(|l| l.starts_with('~')).collect();
    assert_eq!(changed.len(), 1, "{text}");
    assert!(changed[0].contains("out ") && changed[0].contains(anchor.split('#').next().unwrap()), "{text}");
    assert_eq!(d["changes"][0]["kind"], "changed");
}

#[test]
fn a_ripple_on_the_2000_clip_film_folds_into_a_few_lines() {
    let mut s = big_film(0);
    let t0 = Instant::now();
    let before = sheet(&mut s);
    let sheet_ms = t0.elapsed().as_secs_f64() * 1000.0;
    // take the first shot and its sound out, every later clip moves up by 2 s
    let first: Vec<String> = before.lines().filter(|l| l.contains("\"shot 0\"")).map(|l| l.split_whitespace().next().unwrap().to_string()).collect();
    assert_eq!(first.len(), 2);
    // the ripple takes the linked sound along
    let r = s.execute("hyprcut.sheet.edit", json!({"edits": format!("ripple {}", first[0])}));
    assert!(r.is_ok(), "{r:?}");
    let t1 = Instant::now();
    let d = diff(&mut s, json!({"from": before}));
    let diff_ms = t1.elapsed().as_secs_f64() * 1000.0;
    let text = d["diff"].as_str().unwrap();
    eprintln!("2000-clip film: sheet {sheet_ms:.1} ms, diff (render now + match) {diff_ms:.1} ms, {} lines, {} bytes", text.lines().count(), text.len());
    assert_eq!(d["clips"]["removed"], 2, "{text}");
    assert!(d["clips"]["moved"].as_u64().unwrap() > 1900, "{text}");
    assert!(text.lines().count() < 20, "the moves fold into runs:\n{text}");
    assert!(text.lines().any(|l| l.starts_with("= V1 ")), "{text}");
    // the full form lists them one by one
    let full = diff(&mut s, json!({"from": before, "full": true}));
    assert!(full["diff"].as_str().unwrap().lines().count() > 1900);
}

#[test]
fn bad_sides_are_refused() {
    let mut s = demo();
    assert!(s.execute("hyprcut.sheet.diff", json!({})).is_err());
    assert!(s.execute("hyprcut.sheet.diff", json!({"from": 999_999})).is_err());
    assert!(s.execute("hyprcut.sheet.diff", json!({"from": "not a sheet"})).is_err());
}
