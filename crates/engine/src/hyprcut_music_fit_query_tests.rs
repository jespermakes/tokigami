//! Tests of Fit music wave 2 in the engine (`hyprcut.music.fit` with marks, `.info`, `.ghost`,
//! `.match`, `.joint`) on generated music (120 BPM, 4/4): the new targets, marks that reach the
//! plan, settings that survive save, reopen and undo, a fade per joint that is heard, old plans
//! that play as before, and read-only queries that answer without the analysis.

use std::sync::Arc;

use filmcraft_audio_dsp::remix as dsp;
use filmcraft_project::{ClipId, TrackItem};
use filmcraft_render::remix::Remix;
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::Session;
use crate::hyprcut_music_fit_settings::Settings;

const SR: u32 = 48_000;

fn beat() -> f64 {
    0.5
}

/// A sequence with generated music of `bars` bars on A1 at 0 s (selected), from a WAV in memory.
fn session(bars: usize) -> (Session, ClipId, Vec<Vec<f32>>) {
    let (m, _) = dsp::test_music(SR, 120.0, bars, 3);
    let mut s = Session::default();
    s.execute("file.newSequence", json!({"name": "fit", "audio": 2, "video": 1})).unwrap();
    let inter: Vec<f32> = (0..m[0].len()).flat_map(|i| [m[0][i], m[1][i]]).collect();
    let bytes: Arc<[u8]> = crate::previews::write_wav_f32(&inter, SR).into();
    let item = crate::commands::import_bytes(&mut s, "/music.wav", bytes, None).unwrap();
    let r = s.execute("timeline.place", json!({"item": item.0, "audioTrack": "A1", "seconds": 0.0})).unwrap();
    let c = ClipId(r["clips"][0].as_u64().unwrap());
    s.execute("timeline.select", json!({"clips": [c.0]})).unwrap();
    (s, c, m)
}

fn item(s: &Session, c: ClipId) -> TrackItem {
    s.active_sequence().unwrap().find_item(c).unwrap().1.clone()
}

fn info(s: &mut Session, c: ClipId) -> Value {
    s.execute("hyprcut.music.fit.info", json!({"clip": c.0})).unwrap()
}

/// Output samples of the sequence's sound, left channel.
fn mix(s: &Session, from: f64, secs: f64) -> Vec<f32> {
    let provider = s.media.provider(s.project.clone(), s.services.clone());
    let q = s.active_sequence().unwrap();
    let a0 = (from * f64::from(SR)) as i64;
    filmcraft_render::audio::mix_sequence(&s.project, q, a0, (secs * f64::from(SR)) as usize, &provider).channels[0].clone()
}

#[test]
fn queries_answer_without_the_analysis_and_after_a_warm_up() {
    // 19 bars: no other test analyses music of this length, so the cache cannot have it
    let (mut s, c, _) = session(19);
    assert_eq!(info(&mut s, c), json!({"needsAnalysis": true}), "not analysed: the query reads nothing");
    assert_eq!(s.execute("hyprcut.music.fit.match", json!({"clip": c.0, "joint": 0})).unwrap(), json!({"needsAnalysis": true}));
    crate::hyprcut_music_fit::warm_job(&s, c).unwrap().run().unwrap();
    let v = info(&mut s, c);
    assert!(v["source"]["bpm"].as_f64().is_some_and(|b| (b - 120.0).abs() < 2.0), "{}", v["source"]["bpm"]);
    let beats = v["source"]["beats"].as_array().unwrap().len();
    let bars = v["source"]["bars"].as_array().unwrap().len();
    assert!(bars * 4 <= beats + 4 && bars * 4 + 4 >= beats, "a bar every four beats: {bars} bars, {beats} beats");
    assert!(!v["source"]["sections"].as_array().unwrap().is_empty());
    assert!(v["fit"].is_null(), "not fitted yet");
    assert!(s.execute("hyprcut.music.fit.ghost", json!({"clip": c.0, "joint": 0, "bars": 1})).unwrap_err().to_string().contains("not fitted"));
}

#[test]
fn info_ghost_match_and_joint_moves() {
    let (mut s, c, _) = session(16);
    s.execute("hyprcut.music.fit", json!({"to": "seconds", "seconds": 20.0})).unwrap();
    let v = info(&mut s, c);
    let joints = v["fit"]["joints"].as_array().unwrap().clone();
    assert!(!joints.is_empty());
    let choices = v["choices"].as_array().unwrap();
    assert!(choices.len() >= 2, "{} choices", choices.len());
    assert_eq!(choices[0]["pieces"], v["fit"]["pieces"], "choice 0 is the fit");
    let m = s.execute("hyprcut.music.fit.match", json!({"clip": c.0, "joint": 0})).unwrap();
    assert_eq!(m.as_array().unwrap().len(), 33);
    let ghost = s.execute("hyprcut.music.fit.ghost", json!({"clip": c.0, "joint": 0, "bars": 1})).unwrap();
    assert_eq!(ghost["possible"], true, "{ghost}");
    let n0 = s.history.undo.len();
    let before = item(&s, c);
    let r = s.execute("hyprcut.music.fit.joint", json!({"clip": c.0, "joint": 0, "moveBars": 1})).unwrap();
    assert_eq!(s.history.undo.len(), n0 + 1, "one undo step");
    let after = info(&mut s, c);
    assert_eq!(after["fit"]["pieces"], ghost["pieces"], "the ghost showed what the move does");
    let moved = after["fit"]["joints"].as_array().unwrap().iter().find(|j| j["pinned"] == true).expect("the moved joint is pinned").clone();
    let was = joints[0]["film"].as_f64().unwrap();
    assert!((moved["film"].as_f64().unwrap() - was - 2.0).abs() <= beat(), "a bar (2 s) later: {was} to {}", moved["film"]);
    assert!((item(&s, c).duration.seconds() - 20.0).abs() <= beat());
    assert!(r["joints"].is_array());
    // the pin is stored with the clip
    assert_eq!(Settings::of(&item(&s, c)).pinned.len(), 1);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(item(&s, c), before, "undo takes the move back");
    s.execute("edit.redo", json!({})).unwrap();
    // the next-best match is another joint
    let r = s.execute("hyprcut.music.fit.joint", json!({"clip": c.0, "joint": 0, "next": true})).unwrap();
    assert_ne!(r["cuts"][0], json!(null));
    // refusals
    let why = |s: &mut Session, p: Value| s.execute("hyprcut.music.fit.joint", p).unwrap_err().to_string();
    assert!(why(&mut s, json!({"clip": c.0, "joint": 99, "moveBars": 1})).contains("no joint 99"));
    assert!(why(&mut s, json!({"clip": c.0, "joint": 0})).contains("say one of"));
    assert!(why(&mut s, json!({"clip": c.0, "joint": 0, "moveBars": 1, "fade": 0.1})).contains("say one of"));
    assert!(why(&mut s, json!({"clip": c.0, "joint": 0, "moveBars": 400})).contains("runs out"));
    assert!(why(&mut s, json!({"clip": c.0, "joint": 0, "fade": 99.0})).contains("fade"));
}

#[test]
fn marks_reach_the_plan_and_later_fits_keep_them() {
    let (mut s, c, _) = session(16);
    let keep = [6.0, 18.0];
    s.execute("hyprcut.music.fit", json!({"to": "seconds", "seconds": 22.0, "keep": [keep]})).unwrap();
    let cuts = |s: &Session| -> Vec<(f64, f64)> {
        let rm = Remix::of(&item(s, c)).unwrap();
        rm.pieces.windows(2).map(|w| ((w[0].src + w[0].len).seconds(), w[1].src.seconds())).collect()
    };
    let inside = |x: f64| keep[0] + 0.01 < x && x < keep[1] - 0.01;
    for (from, to) in cuts(&s) {
        assert!(!inside(from) && !inside(to), "a joint {from:.2} to {to:.2} s cuts the kept stretch");
    }
    // a later fit without marks keeps them
    s.execute("hyprcut.music.fit", json!({"to": "seconds", "seconds": 24.0})).unwrap();
    assert_eq!(Settings::of(&item(&s, c)).keep, vec![keep]);
    for (from, to) in cuts(&s) {
        assert!(!inside(from) && !inside(to), "a joint {from:.2} to {to:.2} s cuts the kept stretch");
    }
    // a hit point: 20 s of the music plays at 8 s of the film
    s.execute("hyprcut.music.fit", json!({"to": "seconds", "seconds": 24.0, "keep": [], "hits": [{"source": 20.0, "film": 8.0}]})).unwrap();
    let rm = Remix::of(&item(&s, c)).unwrap();
    let mut out = Tick::ZERO;
    let mut at = None;
    for p in &rm.pieces {
        let t = Tick::from_seconds_f64(20.0);
        if p.src <= t && t < p.src + p.len {
            at = Some((out + (t - p.src)).seconds());
        }
        out += p.len;
    }
    let at = at.expect("20 s of the music plays");
    assert!((at - 8.0).abs() <= beat(), "20 s of the music plays at {at:.2} s of the film");
    // choice, then skip and a fade ending, then tempo
    let c0 = Remix::of(&item(&s, c)).unwrap().pieces;
    s.execute("hyprcut.music.fit", json!({"to": "seconds", "seconds": 24.0, "hits": [], "choice": 0})).unwrap();
    let c0b = Remix::of(&item(&s, c)).unwrap().pieces;
    assert_ne!(c0b, c0, "without the hit the fit is another");
    s.execute("hyprcut.music.fit", json!({"to": "seconds", "seconds": 24.0, "choice": 1})).unwrap();
    assert_ne!(Remix::of(&item(&s, c)).unwrap().pieces, c0b, "choice 1 is another fit");
    assert!(s.execute("hyprcut.music.fit", json!({"to": "seconds", "seconds": 24.0, "choice": 99})).unwrap_err().to_string().contains("only"));
    let r =
        s.execute("hyprcut.music.fit", json!({"to": "seconds", "seconds": 20.0, "choice": 0, "skip": [[10.0, 14.0]], "ending": "fade", "fade": 1.5})).unwrap();
    assert!(r["endFadeSeconds"].as_f64().unwrap() > 0.5, "{r}");
    for p in &Remix::of(&item(&s, c)).unwrap().pieces {
        let (x, y) = (p.src.seconds(), (p.src + p.len).seconds());
        assert!(y <= 10.02 || x >= 13.98, "a piece plays {x:.2} to {y:.2} s, inside the skip");
    }
    let half = s.execute("hyprcut.music.fit", json!({"to": "seconds", "seconds": 20.0, "choice": 0, "tempo": "half"})).unwrap();
    assert!(half["bpm"].as_f64().unwrap() < 70.0, "half of 120 BPM: {}", half["bpm"]);
    // malformed marks are refused, nothing changes
    let n = s.history.undo.len();
    for bad in [
        json!({"keep": [[5.0]]}),
        json!({"skip": "x"}),
        json!({"hits": [{"source": 1.0}]}),
        json!({"ending": "loud"}),
        json!({"tempo": "fast"}),
        json!({"fade": -1.0}),
    ] {
        let mut p = bad.clone();
        p["to"] = json!("seconds");
        p["seconds"] = json!(20.0);
        assert!(s.execute("hyprcut.music.fit", p).is_err(), "{bad} is refused");
    }
    assert_eq!(s.history.undo.len(), n);
}

#[test]
fn marker_next_cut_and_voice_over_targets() {
    let (mut s, c, m) = session(16);
    let rate = s.sequence_rate();
    s.execute("markers.add", json!({"time": rate.snap_nearest(Tick::from_seconds_f64(14.0)).0, "name": "Drop"})).unwrap();
    s.execute("hyprcut.music.fit", json!({"to": "marker", "marker": "drop"})).unwrap();
    assert!((item(&s, c).end().seconds() - 14.0).abs() <= beat(), "ends at the marker: {}", item(&s, c).end().seconds());
    assert!(s.execute("hyprcut.music.fit", json!({"to": "marker", "marker": "nope"})).unwrap_err().to_string().contains("no marker named"));
    // cuts at 1 s (less than a bar in) and 15 s: the next cut is 15 s
    let a = s.execute("file.newBlackVideo", json!({"seconds": 1.0})).unwrap()["item"].as_u64().unwrap();
    let b = s.execute("file.newBlackVideo", json!({"seconds": 14.0})).unwrap()["item"].as_u64().unwrap();
    s.execute("timeline.place", json!({"item": a, "videoTrack": "V1", "seconds": 0.0})).unwrap();
    s.execute("timeline.place", json!({"item": b, "videoTrack": "V1", "seconds": 1.0})).unwrap();
    s.execute("hyprcut.music.fit", json!({"clip": c.0, "to": "nextCut"})).unwrap();
    assert!((item(&s, c).end().seconds() - 15.0).abs() <= beat(), "ends at the cut a bar in: {}", item(&s, c).end().seconds());
    // voice-over on a track named VO, from 5 s for 30 s
    assert!(s.execute("hyprcut.music.fit", json!({"clip": c.0, "to": "voEnd"})).unwrap_err().to_string().contains("no voice-over"));
    s.edit_sequence("name", |q, _, _| {
        q.audio_tracks[1].name = "VO".into();
        Ok(())
    })
    .unwrap();
    let inter: Vec<f32> = (0..m[0].len().min(30 * SR as usize)).flat_map(|i| [m[0][i], m[1][i]]).collect();
    let vo = crate::commands::import_bytes(&mut s, "/vo.wav", crate::previews::write_wav_f32(&inter, SR).into(), None).unwrap();
    s.execute("timeline.place", json!({"item": vo.0, "audioTrack": "A2", "seconds": 5.0})).unwrap();
    s.execute("hyprcut.music.fit", json!({"clip": c.0, "to": "voEnd"})).unwrap();
    assert!((item(&s, c).end().seconds() - 35.0).abs() <= beat(), "ends with the voice-over: {}", item(&s, c).end().seconds());
}

#[test]
fn a_fade_per_joint_is_heard_and_undone() {
    let (mut s, c, _) = session(16);
    s.execute("hyprcut.music.fit", json!({"to": "seconds", "seconds": 20.0})).unwrap();
    let v = info(&mut s, c);
    let j0 = v["fit"]["joints"][0]["film"].as_f64().unwrap();
    let before = mix(&s, 0.0, 20.0);
    let n0 = s.history.undo.len();
    let r = s.execute("hyprcut.music.fit.joint", json!({"clip": c.0, "joint": 0, "fade": 0.4})).unwrap();
    assert_eq!(r["fade"], 0.4);
    assert_eq!(s.history.undo.len(), n0 + 1);
    assert!((info(&mut s, c)["fit"]["joints"][0]["fade"].as_f64().unwrap() - 0.4).abs() < 1e-6);
    let after = mix(&s, 0.0, 20.0);
    let k = |t: f64| (t * f64::from(SR)) as usize;
    let near = (k(j0 - 0.2)..k(j0 + 0.2)).map(|i| (after[i] - before[i]).abs()).fold(0f32, f32::max);
    let far = (0..k(j0 - 0.25)).map(|i| (after[i] - before[i]).abs()).fold(0f32, f32::max);
    assert!(near > 1e-3, "the longer fade is heard around the joint");
    assert!(far < 1e-6, "and nowhere before it: {far}");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(mix(&s, 0.0, 20.0), before, "undo brings the old fade back");
}

#[test]
fn settings_survive_save_and_reopen() {
    let dir = crate::media_test_util::tmp_dir("fit-settings");
    let (m, _) = dsp::test_music(SR, 120.0, 16, 3);
    let inter: Vec<f32> = (0..m[0].len()).flat_map(|i| [m[0][i], m[1][i]]).collect();
    let wav = dir.join("music.wav");
    std::fs::write(&wav, crate::previews::write_wav_f32(&inter, SR)).unwrap();
    let mut s = Session::default();
    s.execute("file.newSequence", json!({"name": "fit", "audio": 2, "video": 1})).unwrap();
    let items = s.execute("file.import", json!({"paths": [wav.to_string_lossy()]})).unwrap()["items"].clone();
    let r = s.execute("timeline.place", json!({"item": items[0], "audioTrack": "A1", "seconds": 0.0})).unwrap();
    let c = ClipId(r["clips"][0].as_u64().unwrap());
    // a stretch with a fade ending has joints
    s.execute("hyprcut.music.fit", json!({"clip": c.0, "to": "seconds", "seconds": 41.0, "keep": [[4.0, 9.0]], "ending": "fade", "fade": 1.0})).unwrap();
    s.execute("hyprcut.music.fit.joint", json!({"clip": c.0, "joint": 0, "fade": 0.25})).unwrap();
    let it = item(&s, c);
    let sound = mix(&s, 0.0, 41.0);
    let path = dir.join("fit.fcproj").to_string_lossy().into_owned();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    let mut t = Session::default();
    t.execute("file.open", json!({"path": path})).unwrap();
    let back = item(&t, c);
    assert_eq!(Remix::of(&back), Remix::of(&it), "the plan survives");
    assert_eq!(Settings::of(&back), Settings::of(&it), "the settings survive");
    assert_eq!(filmcraft_render::hyprcut_fit::fades(&back), filmcraft_render::hyprcut_fit::fades(&it), "the fades survive");
    assert_eq!(Settings::of(&back).keep, vec![[4.0, 9.0]]);
    assert_eq!(mix(&t, 0.0, 41.0), sound, "and it plays the same");
}

#[test]
fn an_old_plan_plays_as_before() {
    // a clip fitted by the stock remix carries none of our parameters: it plays its pieces
    let (mut s, c, m) = session(16);
    s.execute("clip.remix", json!({"clip": c.0, "seconds": 18.0})).unwrap();
    let it = item(&s, c);
    assert_eq!(Settings::of(&it), Settings::default());
    assert_eq!(filmcraft_render::hyprcut_fit::fades(&it), (Vec::new(), Tick::ZERO));
    let rm = Remix::of(&it).unwrap();
    let plan = rm.plan_at(SR);
    let n = plan.len() as usize;
    let want = dsp::render(&plan, 0, n, 2, &mut |src, len| {
        m.iter().map(|ch| (0..len as i64).map(|k| ch.get((src + k).max(0) as usize).copied().filter(|_| src + k >= 0).unwrap_or(0.0)).collect()).collect()
    });
    let got = mix(&s, 0.0, n as f64 / f64::from(SR));
    let worst = (0..n.min(got.len())).map(|i| (got[i] - want[0][i]).abs()).fold(0f32, f32::max);
    assert!(worst < 1e-5, "the old plan plays as the stock render: off by {worst}");
    // info reads it as a fit with the plan's own fade at every joint
    crate::hyprcut_music_fit::warm_job(&s, c).unwrap().run().unwrap();
    let v = info(&mut s, c);
    for j in v["fit"]["joints"].as_array().unwrap() {
        assert!((j["fade"].as_f64().unwrap() - dsp::XFADE_S).abs() < 1e-6);
    }
}

#[test]
fn a_preview_is_the_fit_its_release_stores() {
    // 23 bars: no other test analyses music of this length, so the cache cannot have it
    let (mut s, c, _) = session(23);
    let ask = |s: &mut Session, secs: f64| s.execute("hyprcut.music.fit.preview", json!({"clip": c.0, "seconds": secs})).unwrap();
    assert_eq!(ask(&mut s, 30.0), json!({"needsAnalysis": true}), "not analysed: the preview reads nothing");
    crate::hyprcut_music_fit::warm_job(&s, c).unwrap().run().unwrap();
    // the clip's stored settings shape the preview as they shape the fit: a kept stretch, a moved
    // joint, another choice; then a fade ending
    s.execute("hyprcut.music.fit", json!({"clip": c.0, "to": "seconds", "seconds": 26.0, "keep": [[8.0, 14.0]]})).unwrap();
    let moves = (0..4).flat_map(|j| [1, -1, 2, -2].map(|n| (j, n)));
    let moved = moves.into_iter().any(|(j, n)| s.execute("hyprcut.music.fit.joint", json!({"clip": c.0, "joint": j, "moveBars": n})).is_ok());
    assert!(moved, "a joint moves by hand");
    s.execute("hyprcut.music.fit", json!({"clip": c.0, "to": "seconds", "seconds": 26.0, "choice": 1})).unwrap();
    let stored = Settings::of(&item(&s, c));
    assert!(!stored.pinned.is_empty() && stored.choice == 1 && !stored.keep.is_empty(), "{stored:?}");
    let mut both = 0;
    for (k, secs) in [24.3, 31.0, 37.52, 27.0, 33.4].into_iter().enumerate() {
        if k == 3 {
            s.execute("hyprcut.music.fit", json!({"clip": c.0, "to": "seconds", "seconds": 26.0, "choice": 0, "pinned": [], "ending": "fade", "fade": 1.0}))
                .unwrap();
        }
        let n0 = s.history.undo.len();
        let p = ask(&mut s, secs);
        assert_eq!(s.history.undo.len(), n0, "a preview changes nothing");
        // what the drag's release runs
        let r = s.execute("hyprcut.music.fit", json!({"clip": c.0, "to": "seconds", "seconds": secs}));
        let v = info(&mut s, c);
        match r {
            Ok(_) => {
                both += 1;
                assert_eq!(p["possible"], true, "{secs} s: {p}");
                assert_eq!(p["pieces"], v["fit"]["pieces"], "{secs} s: the preview's pieces are the stored ones");
                assert_eq!(p["joints"], v["fit"]["joints"], "{secs} s: and its joints, scores and fades");
                assert_eq!(p["endFade"], v["fit"]["endFade"]);
                s.execute("edit.undo", json!({})).unwrap();
            }
            Err(e) => assert_eq!(p["possible"], false, "{secs} s: the fit is refused ({e}), so is the preview: {p}"),
        }
        assert_eq!(ask(&mut s, secs), p, "asked again: the same answer");
    }
    assert!(both >= 3, "most lengths fit");
    assert!(s.execute("hyprcut.music.fit.preview", json!({"clip": c.0, "seconds": -1.0})).is_err());
}

#[test]
fn three_choices_that_differ_and_say_how() {
    let (mut s, c, _) = session(48);
    for secs in [30.0, 52.0, 70.0] {
        s.execute("hyprcut.music.fit", json!({"clip": c.0, "to": "seconds", "seconds": secs, "choice": 0})).unwrap();
        let v = info(&mut s, c);
        let ch = v["choices"].as_array().unwrap().clone();
        assert_eq!(ch.len(), 3, "{secs} s: {}", Value::Array(ch.clone()));
        assert_eq!(ch[0]["pieces"], v["fit"]["pieces"], "choice 1 is the fit as it is");
        for (i, x) in ch.iter().enumerate() {
            for y in &ch[..i] {
                assert_ne!(x["pieces"], y["pieces"], "{secs} s: two choices are the same fit");
                assert_ne!(x["description"], y["description"], "{secs} s: two choices read the same: {}", x["description"]);
            }
        }
    }
}
