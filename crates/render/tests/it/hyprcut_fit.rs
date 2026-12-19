//! A fitted clip's playback with Fit music's stored fades (`hyprcut_fit`): a clip saved before
//! wave 2 (only the stock remix state) plays exactly as the stock render, a stored fade per joint
//! changes the sound only around its joint, and damaged fades are ignored.

use filmcraft_audio_dsp::remix as dsp;
use filmcraft_frame::AudioBuffer;
use filmcraft_project::{ParamValue, TrackItem};
use filmcraft_render::hyprcut_fit::{FADES, fades, set_fades};
use filmcraft_render::remix::{Remix, TickPiece, read};
use filmcraft_time::Tick;

const SR: u32 = 48_000;

fn sec(x: f64) -> Tick {
    Tick::from_seconds_f64(x)
}

/// A fitted clip as a file saved before wave 2 holds it: the stock remix state only.
fn old_clip() -> TrackItem {
    let mut it: TrackItem = serde_json::from_value(serde_json::json!({
        "id": 1, "item": 2, "name": "m", "label": "Violet", "start": 0, "duration": sec(1.6).0, "source_in": 0,
        "speed": 1.0, "enabled": true, "effects": []
    }))
    .expect("track item");
    Remix {
        target: sec(1.6),
        segments: 50.0,
        variations: 50.0,
        original: sec(3.0),
        xfade: sec(0.02),
        pieces: vec![TickPiece { src: sec(0.0), len: sec(0.6) }, TickPiece { src: sec(1.2), len: sec(0.5) }, TickPiece { src: sec(2.0), len: sec(0.5) }],
    }
    .store(&mut it);
    it
}

/// A tone with a slow ramp in it, so every source position sounds different.
fn source(m: i64, len: usize) -> Option<AudioBuffer> {
    let ch: Vec<f32> =
        (0..len as i64).map(|k| (m + k) as f32).map(|t| if (0.0..144_000.0).contains(&t) { (t * 0.05).sin() * (0.2 + t / 2e5) } else { 0.0 }).collect();
    Some(AudioBuffer { sample_rate: SR, channels: vec![ch.clone(), ch] })
}

fn play(it: &TrackItem) -> Vec<f32> {
    let n = it.duration.to_units_floor(i64::from(SR)) as usize;
    read(it, &source, 0, n, SR).expect("a fitted clip").channels[0].clone()
}

#[test]
fn an_old_plan_plays_as_the_stock_render() {
    let it = old_clip();
    assert_eq!(fades(&it), (Vec::new(), Tick::ZERO), "nothing of ours stored");
    let plan = Remix::of(&it).expect("remix").plan_at(SR);
    let n = plan.len() as usize;
    let want = dsp::render(&plan, 0, n, 2, &mut |s, len| source(s, len).map(|b| b.channels).unwrap_or_default());
    assert_eq!(play(&it), want[0]);
}

#[test]
fn a_stored_fade_changes_only_its_joint() {
    let it = old_clip();
    let stock = play(&it);
    let mut faded = it.clone();
    set_fades(&mut faded, &[sec(0.3), sec(0.02)], Tick::ZERO);
    let got = play(&faded);
    let k = |t: f64| (t * f64::from(SR)) as usize;
    let diff = |r: std::ops::Range<usize>| r.map(|i| (got[i] - stock[i]).abs()).fold(0f32, f32::max);
    assert!(diff(k(0.45)..k(0.75)) > 1e-3, "the first joint (0.6 s) sounds different");
    assert_eq!(diff(0..k(0.44)), 0.0, "nothing before it");
    assert_eq!(diff(k(0.76)..stock.len()), 0.0, "nor the second joint, which kept the plan's fade");
    // an end fade quiets the end
    let mut end = it.clone();
    set_fades(&mut end, &[], sec(0.4));
    let e = play(&end);
    assert!(e[e.len() - 50..].iter().map(|v| v.abs()).fold(0f32, f32::max) < stock[stock.len() - 50..].iter().map(|v| v.abs()).fold(0f32, f32::max));
    // and taking the fades away gives the stock sound back
    set_fades(&mut faded, &[], Tick::ZERO);
    assert_eq!(play(&faded), stock);
}

#[test]
fn damaged_fades_are_ignored() {
    let it = old_clip();
    let stock = play(&it);
    for bad in ["x,y", "-5,3", "1", "99999999999999999999", "1,2,3,4,5"] {
        let mut d = it.clone();
        if let Some(e) = d.effects.iter_mut().find(|e| e.effect == filmcraft_render::remix::EFFECT) {
            e.params.insert(FADES.to_string(), filmcraft_project::Param::new(ParamValue::Text(bad.into())));
        }
        assert_eq!(play(&d), stock, "{bad:?} plays as the stock render");
    }
    // a fade longer than a piece beside it is not used either
    let mut long = it.clone();
    set_fades(&mut long, &[sec(5.0), sec(0.02)], Tick::ZERO);
    assert_eq!(play(&long), stock);
}
