//! Tests of `hyprcut.music.fit` on generated music (120 BPM, 16 bars, 32 s): each target ends the
//! music where it should, within a beat, in one undo step; the refusals say why and change nothing.

use std::sync::Arc;

use filmcraft_audio_dsp::remix as dsp;
use filmcraft_project::{ClipId, TrackItem};
use filmcraft_time::Tick;
use serde_json::json;

use crate::Session;

const SR: u32 = 48_000;

fn beat() -> Tick {
    Tick::from_seconds_f64(0.5)
}

/// A sequence with the generated music on A1 at 0 s (and a second copy at `next` s), the music
/// selected, and black video of `video` seconds on V1 at 0 s.
fn session(next: Option<f64>, video: Option<f64>) -> (Session, ClipId) {
    let (m, _) = dsp::test_music(SR, 120.0, 16, 3);
    let mut s = Session::default();
    s.execute("file.newSequence", json!({"name": "fit", "audio": 2, "video": 1})).unwrap();
    let inter: Vec<f32> = (0..m[0].len()).flat_map(|i| [m[0][i], m[1][i]]).collect();
    let bytes: Arc<[u8]> = crate::previews::write_wav_f32(&inter, SR).into();
    let item = crate::commands::import_bytes(&mut s, "/music.wav", bytes, None).unwrap();
    let r = s.execute("timeline.place", json!({"item": item.0, "audioTrack": "A1", "seconds": 0.0})).unwrap();
    let c = ClipId(r["clips"][0].as_u64().unwrap());
    if let Some(at) = next {
        s.execute("timeline.place", json!({"item": item.0, "audioTrack": "A1", "seconds": at})).unwrap();
    }
    if let Some(secs) = video {
        let black = s.execute("file.newBlackVideo", json!({"seconds": secs})).unwrap()["item"].as_u64().unwrap();
        s.execute("timeline.place", json!({"item": black, "videoTrack": "V1", "seconds": 0.0})).unwrap();
    }
    s.execute("timeline.select", json!({"clips": [c.0]})).unwrap();
    (s, c)
}

fn item(s: &Session, c: ClipId) -> TrackItem {
    s.active_sequence().unwrap().find_item(c).unwrap().1.clone()
}

fn video_end(s: &Session) -> Tick {
    s.active_sequence().unwrap().video_tracks.iter().map(|t| t.end()).max().unwrap()
}

#[test]
fn to_video_end_shorter_and_longer() {
    for secs in [20.0, 45.0] {
        let (mut s, c) = session(None, Some(secs));
        let end = video_end(&s);
        assert!(end > Tick::ZERO, "the black video is on V1");
        let n0 = s.history.undo.len();
        let r = s.execute("hyprcut.music.fit", json!({"to": "videoEnd"})).unwrap();
        let it = item(&s, c);
        assert!((it.end() - end).abs() <= beat(), "video {secs} s: music ends {:.3} s from the picture", (it.end() - end).seconds());
        assert_eq!(r["to"], "videoEnd");
        assert_eq!(r["remixed"], true);
        assert!(!r["cuts"].as_array().unwrap().is_empty(), "the music was cut at least once");
        assert_eq!(s.history.undo.len(), n0 + 1, "one undo step");
    }
}

#[test]
fn to_seconds_and_sliders_reach_the_remix() {
    let (mut s, c) = session(None, None);
    let r = s.execute("hyprcut.music.fit", json!({"to": "seconds", "seconds": 12.0, "segments": 0.0})).unwrap();
    assert!((item(&s, c).duration - Tick::from_seconds_f64(12.0)).abs() <= beat());
    assert_eq!(r["to"], "seconds");
    let few = r["pieces"].as_array().unwrap().len();
    let many = s.execute("hyprcut.music.fit", json!({"to": "seconds", "seconds": 12.0, "segments": 100.0})).unwrap();
    assert!(many["pieces"].as_array().unwrap().len() > few, "more segments, more pieces");
}

#[test]
fn to_gap_never_runs_into_the_next_clip() {
    for next in [25.0, 40.0] {
        let (mut s, c) = session(Some(next), None);
        let at = Tick::from_seconds_f64(next);
        s.execute("hyprcut.music.fit", json!({"clip": c.0, "to": "gap"})).unwrap_or_else(|e| panic!("next at {next}: {e}"));
        let end = item(&s, c).end();
        assert!(end <= at, "next clip at {next} s: music ends at {:.3} s", end.seconds());
        assert!(at - end <= beat() + beat(), "next clip at {next} s: {:.3} s left empty", (at - end).seconds());
    }
}

#[test]
fn to_range_moves_to_in_and_ends_inside_out_in_one_step() {
    let (mut s, c) = session(None, None);
    let (i, o) = (Tick::from_seconds_f64(5.0), Tick::from_seconds_f64(25.0));
    s.edit_sequence("marks", move |q, _, _| {
        q.mark_in = Some(i);
        q.mark_out = Some(o);
        Ok(())
    })
    .unwrap();
    let before = item(&s, c);
    let n0 = s.history.undo.len();
    s.execute("hyprcut.music.fit", json!({"to": "range"})).unwrap();
    let it = item(&s, c);
    assert_eq!(it.start, i, "the music starts at In");
    assert!(it.end() <= o && o - it.end() <= beat() + beat(), "music ends {:.3} s before Out", (o - it.end()).seconds());
    assert_eq!(s.history.undo.len(), n0 + 1, "the move and the fit are one undo step");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(item(&s, c), before, "one undo takes both back");
}

#[test]
fn refusals_say_why_and_change_nothing() {
    let (mut s, c) = session(None, None);
    let n0 = s.history.undo.len();
    let why = |s: &mut Session, p| s.execute("hyprcut.music.fit", p).unwrap_err().to_string();
    assert!(why(&mut s, json!({"to": "videoEnd"})).contains("no video"));
    assert!(why(&mut s, json!({"to": "range"})).contains("In and an Out"));
    assert!(why(&mut s, json!({"to": "gap"})).contains("no gap"));
    assert!(why(&mut s, json!({})).contains("what to fit to"));
    assert!(why(&mut s, json!({"to": "somewhere"})).contains("somewhere"));
    assert!(why(&mut s, json!({"to": "seconds", "seconds": 0.0})).contains("more than 0"));
    assert!(why(&mut s, json!({"to": "seconds"})).contains("how many seconds"));
    // another clip in the range
    let (i, o) = (Tick::from_seconds_f64(40.0), Tick::from_seconds_f64(60.0));
    let item_id = item(&s, c).item;
    s.execute("timeline.place", json!({"item": item_id.0, "audioTrack": "A1", "seconds": 45.0})).unwrap();
    s.edit_sequence("marks", move |q, _, _| {
        q.mark_in = Some(i);
        q.mark_out = Some(o);
        Ok(())
    })
    .unwrap();
    let n1 = s.history.undo.len();
    assert!(why(&mut s, json!({"clip": c.0, "to": "range"})).contains("inside the In to Out range"));
    assert_eq!(s.history.undo.len(), n1, "a refusal adds no undo step");
    // nothing selected and no clip given
    s.execute("edit.deselectAll", json!({})).unwrap();
    assert!(why(&mut s, json!({"to": "seconds", "seconds": 10.0})).contains("select a music clip"));
    assert!(n1 > n0);
}

#[test]
fn a_video_clip_is_refused() {
    let (mut s, _) = session(None, Some(10.0));
    let v = s.active_sequence().unwrap().video_tracks[0].items[0].id;
    let e = s.execute("hyprcut.music.fit", json!({"clip": v.0, "to": "seconds", "seconds": 5.0})).unwrap_err().to_string();
    assert!(e.contains("sound track"), "{e}");
}

/// The whole sequence's left channel, `secs` long.
fn mix(s: &Session, secs: f64) -> Vec<f32> {
    let provider = s.media.provider(s.project.clone(), s.services.clone());
    let q = s.active_sequence().unwrap();
    filmcraft_render::audio::mix_sequence(&s.project, q, 0, (secs * SR as f64) as usize, &provider).channels.swap_remove(0)
}

/// A cut through fitted music changes nothing you hear: the right half carries on where the cut
/// is (it used to start the music over, Jesper, 16 Dec 2026), and the end fade-out stays at the end.
/// Only a cut inside a joint's crossfade changes it, and only there.
#[test]
fn a_cut_through_fitted_music_plays_the_same() {
    let (mut s, c) = session(None, None);
    s.execute("hyprcut.music.fit", json!({"to": "seconds", "seconds": 45.0})).unwrap();
    let it = item(&s, c);
    let rm = filmcraft_render::remix::Remix::of(&it).unwrap();
    assert!(rm.pieces.len() > 2, "the fit has joints to cut between");
    let secs = it.duration.seconds();
    let before = mix(&s, secs);
    // one cut in the middle of the second piece, one a sliver after the last joint
    let mid = rm.pieces[0].len + Tick(rm.pieces[1].len.0 / 2);
    let last = rm.len() - rm.pieces.last().unwrap().len + Tick::from_seconds_f64(0.001);
    for t in [mid, last] {
        let r = s.execute("timeline.razor", json!({"time": t.0, "track": "A1"})).unwrap();
        assert_eq!(r["cuts"], 1);
    }
    let seq = s.active_sequence().unwrap();
    let halves: Vec<&TrackItem> = seq.audio_tracks[0].items.iter().collect();
    assert_eq!(halves.len(), 3);
    assert!(
        halves.iter().all(|h| filmcraft_render::remix::Remix::of(h).is_some_and(|r| !r.pieces.is_empty() && r.len() == h.duration)),
        "every half has a playable plan as long as itself"
    );
    let after = mix(&s, secs);
    // a cut inside a joint's crossfade turns that blend into a hard cut; everything else is exact
    let joint = (rm.len() - rm.pieces.last().unwrap().len).to_units_floor(SR as i64) as usize;
    let near = (joint - rm.xfade.to_units_floor(SR as i64) as usize)..(joint + rm.xfade.to_units_floor(SR as i64) as usize);
    let worst = before.iter().zip(&after).enumerate().filter(|(i, _)| !near.contains(i)).map(|(_, (a, b))| (a - b).abs()).fold(0f32, f32::max);
    assert!(worst < 1e-4, "the cut changed the sound by {worst}");
}
