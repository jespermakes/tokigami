//! AG-10: loudness and silence measured off the UI thread, on fixtures whose loudness is known.

use std::path::Path;

use serde_json::{Value, json};

use crate::Session;
use crate::media_test_util::tmp_dir;

const SR: u32 = 48_000;

/// A stereo 1 kHz sine at `dbfs` peak, with silent stretches, written as a float WAV. EBU Tech 3341
/// case 1: a stereo 1 kHz sine at -23 dBFS reads -23 LUFS.
fn tone(path: &Path, parts: &[(f64, Option<f64>)]) -> String {
    let mut out = Vec::new();
    let mut n = 0u64;
    for &(seconds, dbfs) in parts {
        let amp = dbfs.map_or(0.0, |d| 10f64.powf(d / 20.0));
        for _ in 0..(seconds * f64::from(SR)) as u64 {
            let v = (amp * (2.0 * std::f64::consts::PI * 1000.0 * n as f64 / f64::from(SR)).sin()) as f32;
            out.extend([v, v]);
            n += 1;
        }
    }
    std::fs::write(path, filmcraft_export::write_wav(&out, 2, SR, filmcraft_export::SampleFormat::Float32).unwrap()).unwrap();
    path.to_string_lossy().into_owned()
}

/// A session whose sequence plays `file` from 0 on A1.
fn film(file: &str) -> Session {
    let mut s = Session::default();
    let item = s.execute("file.import", json!({"paths": [file]})).unwrap()["items"][0].as_u64().unwrap();
    s.execute("file.newSequence", json!({"name": "m", "video": 1, "audio": 1})).unwrap();
    s.execute("timeline.place", json!({"item": item, "time": 0, "track": "A1"})).unwrap();
    s
}

/// Start a measure and wait for its answer (the command itself never waits).
fn measure(s: &mut Session, cmd: &str, p: Value) -> Value {
    let started = s.execute(cmd, p).unwrap();
    assert_eq!(started["running"], true, "{started}");
    let job = started["job"].clone();
    for _ in 0..600 {
        let r = s.execute("hyprcut.measure.result", json!({"job": job})).unwrap();
        if r["done"] == true {
            assert!(r.get("error").is_none(), "{r}");
            return r["result"].clone();
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("the measure did not finish");
}

#[test]
fn loudness_reads_a_known_tone_and_follows_its_level() {
    let d = tmp_dir("measure-loudness");
    let quiet = tone(&d.join("quiet.wav"), &[(4.0, Some(-23.0))]);
    let loud = tone(&d.join("loud.wav"), &[(4.0, Some(-13.0))]);
    let mut s = film(&quiet);
    let (rev, steps) = (s.revision, s.history.undo.len());
    let q = measure(&mut s, "hyprcut.measure.loudness", json!({}));
    let mut s2 = film(&loud);
    let l = measure(&mut s2, "hyprcut.measure.loudness", json!({}));
    let (qi, li) = (q["integratedLufs"].as_f64().unwrap(), l["integratedLufs"].as_f64().unwrap());
    assert!((qi + 23.0).abs() < 3.5, "near -23 LUFS through the mixer's pan law: {q}");
    assert!(((li - qi) - 10.0).abs() < 0.5, "10 dB louder reads 10 LU louder: {qi} {li}");
    assert_eq!((s.revision, s.history.undo.len()), (rev, steps), "a measure changes nothing");
    let clip = &q["clips"][0];
    assert!((clip["integratedLufs"].as_f64().unwrap() - qi).abs() < 0.5, "the one clip is the mix: {q}");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn silence_finds_the_quiet_stretch_between_two_tones() {
    let d = tmp_dir("measure-silence");
    let f = tone(&d.join("gap.wav"), &[(1.0, Some(-20.0)), (1.5, None), (1.0, Some(-20.0))]);
    let mut s = film(&f);
    let r = measure(&mut s, "hyprcut.measure.silence", json!({"minSeconds": 0.5}));
    let found = r["silences"].as_array().unwrap();
    assert_eq!(found.len(), 1, "{r}");
    let (a, b) = (found[0]["start"].as_f64().unwrap(), found[0]["end"].as_f64().unwrap());
    assert!((a - 1.0).abs() < 0.05 && (b - 2.5).abs() < 0.05, "{r}");
    let _ = std::fs::remove_dir_all(d);
}
