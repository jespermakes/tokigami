// SPDX-FileCopyrightText: 2026 Jesper Makes
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tokigami: read-only sound measures for agents (Jesper Makes fork, AG-10, 19 Dec 2026).
//!
//! | command | changes | what it does |
//! |---|---|---|
//! | `hyprcut.measure.loudness {"start"?, "end"?, "clips"?}` | no | starts measuring the mix (EBU R 128: integrated, range, loudest moment and short term, sample and true peak) and, unless `clips` is false, each audio clip as it plays; answers `{"job"}` |
//! | `hyprcut.measure.silence {"start"?, "end"?, "thresholdDb"?, "minSeconds"?}` | no | starts finding the stretches where the mix stays under `thresholdDb` (default -50 dBFS) for at least `minSeconds` (default 0.5); answers `{"job"}` |
//! | `hyprcut.measure.result {"job"}` | no | `{"done", "progress" (0 to 1), "result"}` or `{"done": true, "error"}` |
//!
//! `start` and `end` are seconds on the sequence (default: all of it). The work runs on a worker
//! over a snapshot of the film taken when the command ran, so the UI thread never reads a drive
//! (HYPRCUT.md rule 7) and an edit made meanwhile does not change the answer. Nothing is written.
//! Finished jobs are kept for the last [`KEEP`] measures.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use filmcraft_audio_dsp::LoudnessMeter;
use filmcraft_project::{Project, Sequence, TrackItem};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad, bool_p, f64_p, has_seq, u64_p};
use crate::{Result, Session};

const LOUDNESS: &str = "hyprcut.measure.loudness";
const SILENCE: &str = "hyprcut.measure.silence";
const RESULT: &str = "hyprcut.measure.result";
/// How many finished measures are kept for `result`.
const KEEP: usize = 16;

pub(crate) fn commands() -> Vec<CommandSpec> {
    let spec = |id, label, params, run| CommandSpec {
        id,
        label,
        menu: &[],
        shortcut: None,
        params,
        enabled: has_seq,
        run,
        journal: false,
        named: crate::commands::NamedKeys::NONE,
    };
    vec![
        spec(LOUDNESS, "Measure Loudness", r#"{"start":seconds?,"end":seconds?,"clips":bool=true}"#, loudness_cmd),
        spec(SILENCE, "Find Silence", r#"{"start":seconds?,"end":seconds?,"thresholdDb":f64=-50,"minSeconds":f64=0.5}"#, silence_cmd),
        CommandSpec { enabled: always, ..spec(RESULT, "Measure Result", r#"{"job":u64}"#, result_cmd) },
    ]
}

fn always(_: &Session) -> std::result::Result<(), String> {
    Ok(())
}

/// One measure: its progress and, once done, its answer.
struct Job {
    done: AtomicBool,
    /// Samples measured so far, of `total`.
    progress: AtomicU64,
    total: u64,
    result: Mutex<Option<std::result::Result<Value, String>>>,
}

static JOBS: LazyLock<Mutex<BTreeMap<u64, Arc<Job>>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
static NEXT: AtomicU64 = AtomicU64::new(1);

/// What a measure reads: the film as it was when the command ran.
struct Snapshot {
    project: Arc<Project>,
    seq: Sequence,
    sources: crate::media_pool::PoolProvider,
    sr: u32,
    /// Sample range on the sequence, `[a0, a1)`.
    a0: i64,
    a1: i64,
}

fn snapshot(s: &Session, p: &Value, cmd: &str) -> Result<Snapshot> {
    let seq = s.active_sequence().ok_or_else(|| bad(cmd, "no sequence is open"))?.clone();
    let sr = seq.settings.sample_rate.max(1);
    let end_of = seq.duration();
    let at = |key: &str, default: Tick| -> Result<Tick> {
        match f64_p(p, key) {
            None => Ok(default),
            Some(v) if v.is_finite() && v >= 0.0 => Ok(Tick::from_seconds_f64(v).min(end_of)),
            Some(v) => Err(bad(cmd, format!("`{key}` {v} is not a time in seconds"))),
        }
    };
    let (start, end) = (at("start", Tick::ZERO)?, at("end", end_of)?);
    if end <= start {
        return Err(bad(cmd, "nothing to measure: the range is empty (the sequence has no length there)"));
    }
    let project = s.project.clone();
    let sources = s.media.provider(project.clone(), s.services.clone());
    Ok(Snapshot { project, seq, sources, sr, a0: start.to_units_floor(i64::from(sr)), a1: end.to_units_floor(i64::from(sr)) })
}

/// Run `work` on a worker; the answer is the job id.
fn spawn(cmd: &str, total: u64, work: impl FnOnce(&Job) -> std::result::Result<Value, String> + Send + 'static) -> Result<Value> {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let job = Arc::new(Job { done: AtomicBool::new(false), progress: AtomicU64::new(0), total: total.max(1), result: Mutex::new(None) });
    {
        let mut jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
        jobs.insert(id, job.clone());
        while jobs.len() > KEEP {
            let Some(oldest) = jobs.iter().find(|(_, j)| j.done.load(Ordering::Relaxed)).map(|(k, _)| *k) else { break };
            jobs.remove(&oldest);
        }
    }
    let worker = job.clone();
    std::thread::Builder::new()
        .name("hyprcut-measure".into())
        .spawn(move || {
            let r = work(&worker);
            *worker.result.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            worker.done.store(true, Ordering::Release);
        })
        .map_err(|e| bad(cmd, format!("could not start the measure: {e}")))?;
    Ok(json!({"job": id, "running": true}))
}

fn result_cmd(_: &mut Session, p: &Value) -> Result<Value> {
    let id = u64_p(p, "job").ok_or_else(|| bad(RESULT, "need `job`: the id hyprcut.measure.loudness or .silence answered"))?;
    let job = JOBS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .cloned()
        .ok_or_else(|| bad(RESULT, format!("no measure {id} (only the last {KEEP} are kept)")))?;
    if !job.done.load(Ordering::Acquire) {
        let progress = job.progress.load(Ordering::Relaxed) as f64 / job.total as f64;
        return Ok(json!({"job": id, "done": false, "progress": (progress * 100.0).round() / 100.0}));
    }
    match job.result.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        Some(Ok(v)) => Ok(json!({"job": id, "done": true, "progress": 1.0, "result": v})),
        Some(Err(e)) => Ok(json!({"job": id, "done": true, "error": e})),
        None => Ok(json!({"job": id, "done": true, "error": "the measure ended without an answer"})),
    }
}

/// dB with one decimal, or null for silence (a meter answers -inf there).
fn db(v: f64) -> Value {
    if v.is_finite() && v > -120.0 { json!((v * 10.0).round() / 10.0) } else { Value::Null }
}

fn secs(samples: i64, sr: u32) -> f64 {
    (samples as f64 / f64::from(sr) * 1000.0).round() / 1000.0
}

/// The sequence mix, a second at a time: `f(start, left, right)`.
fn each_second(snap: &Snapshot, job: &Job, mut f: impl FnMut(i64, &[f32], &[f32])) {
    let mut pos = snap.a0;
    while pos < snap.a1 {
        let n = (snap.a1 - pos).min(i64::from(snap.sr)) as usize;
        let b = filmcraft_render::audio::mix_sequence(&snap.project, &snap.seq, pos, n, &snap.sources);
        let silent = vec![0.0; n];
        let l = b.channels.first().map_or(silent.as_slice(), Vec::as_slice);
        let r = b.channels.get(1).map_or(l, Vec::as_slice);
        f(pos, l, r);
        pos += n as i64;
        job.progress.fetch_add(n as u64, Ordering::Relaxed);
    }
}

fn loudness_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    let snap = snapshot(s, p, LOUDNESS)?;
    let with_clips = bool_p(p, "clips").unwrap_or(true);
    let clips: Vec<(String, TrackItem)> = if with_clips {
        let (t0, t1) = (Tick::from_units(snap.a0, i64::from(snap.sr)), Tick::from_units(snap.a1, i64::from(snap.sr)));
        snap.seq
            .audio_tracks
            .iter()
            .enumerate()
            .flat_map(|(i, t)| t.items.iter().filter(move |it| it.start < t1 && it.end() > t0).map(move |it| (format!("A{}", i + 1), it.clone())))
            .collect()
    } else {
        Vec::new()
    };
    let total = (snap.a1 - snap.a0) as u64 * (1 + clips.len() as u64);
    spawn(LOUDNESS, total, move |job| {
        let mut meter = LoudnessMeter::new(f64::from(snap.sr), 2);
        each_second(&snap, job, |_, l, r| meter.process(&[l, r]));
        let m = meter.summary();
        let rows: Vec<Value> = clips
            .iter()
            .map(|(track, it)| {
                let one = clip_loudness(&snap, it, job);
                json!({"clip": it.id.0, "track": track, "name": it.name, "integratedLufs": one.map(|x| db(x.0)), "maxMomentaryLufs": one.map(|x| db(x.1)), "samplePeakDb": one.map(|x| db(x.2))})
            })
            .collect();
        Ok(json!({
            "start": secs(snap.a0, snap.sr),
            "end": secs(snap.a1, snap.sr),
            "integratedLufs": db(m.integrated_lufs),
            "loudnessRangeLu": db(m.loudness_range_lu),
            "maxMomentaryLufs": db(m.max_momentary_lufs),
            "maxShortTermLufs": db(m.max_short_term_lufs),
            "samplePeakDb": db(m.sample_peak_dbfs),
            "truePeakDb": db(m.true_peak_dbtp),
            "clips": rows,
        }))
    })
}

/// A clip's signal as it plays (with its gain), inside the measured range: integrated loudness,
/// loudest moment and sample peak.
fn clip_loudness(snap: &Snapshot, it: &TrackItem, job: &Job) -> Option<(f64, f64, f64)> {
    let sr = snap.sr;
    let a0 = it.start.to_units_floor(i64::from(sr)).max(snap.a0);
    let a1 = it.end().to_units_floor(i64::from(sr)).min(snap.a1);
    let mono = filmcraft_render::audio::clip_is_mono(it, &snap.sources)?;
    let mut meter = LoudnessMeter::new(f64::from(sr), if mono { 1 } else { 2 });
    let mut peak = 0.0f32;
    let mut pos = a0;
    while pos < a1 {
        let n = (a1 - pos).min(i64::from(sr)) as usize;
        let [l, r] = filmcraft_render::audio::clip_signal(it, pos, n, sr, &snap.sources)?;
        peak = l.iter().chain(&r).fold(peak, |m, x| m.max(x.abs()));
        if mono {
            let m: Vec<f32> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect();
            meter.process(&[&m]);
        } else {
            meter.process(&[&l, &r]);
        }
        pos += n as i64;
        job.progress.fetch_add(n as u64, Ordering::Relaxed);
    }
    Some((meter.integrated(), meter.max_momentary(), 20.0 * f64::from(peak.max(1e-9)).log10()))
}

fn silence_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    let snap = snapshot(s, p, SILENCE)?;
    let threshold = f64_p(p, "thresholdDb").unwrap_or(-50.0);
    let min = f64_p(p, "minSeconds").unwrap_or(0.5);
    if !(-120.0..=0.0).contains(&threshold) {
        return Err(bad(SILENCE, format!("`thresholdDb` {threshold} is not between -120 and 0")));
    }
    if !(min.is_finite() && min >= 0.0) {
        return Err(bad(SILENCE, "`minSeconds` is a length in seconds"));
    }
    let total = (snap.a1 - snap.a0) as u64;
    spawn(SILENCE, total, move |job| {
        let sr = snap.sr;
        // 10 ms windows: a window is quiet when its RMS (both channels) stays under the threshold
        let win = (sr / 100).max(1) as usize;
        let limit = 10f64.powf(threshold / 20.0);
        let (mut runs, mut quiet_from): (Vec<(i64, i64)>, Option<i64>) = (Vec::new(), None);
        each_second(&snap, job, |pos, l, r| {
            for (k, (lw, rw)) in l.chunks(win).zip(r.chunks(win)).enumerate() {
                let energy: f64 = lw.iter().chain(rw).map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / (lw.len() + rw.len()).max(1) as f64;
                let at = pos + (k * win) as i64;
                match (energy.sqrt() < limit, quiet_from) {
                    (true, None) => quiet_from = Some(at),
                    (false, Some(from)) => {
                        runs.push((from, at));
                        quiet_from = None;
                    }
                    _ => {}
                }
            }
        });
        if let Some(from) = quiet_from {
            runs.push((from, snap.a1));
        }
        let min_samples = (min * f64::from(sr)) as i64;
        let stretches: Vec<Value> = runs
            .into_iter()
            .filter(|(a, b)| b - a >= min_samples.max(1))
            .map(|(a, b)| json!({"start": secs(a, sr), "end": secs(b, sr), "seconds": secs(b - a, sr)}))
            .collect();
        Ok(json!({"start": secs(snap.a0, sr), "end": secs(snap.a1, sr), "thresholdDb": threshold, "minSeconds": min, "silences": stretches}))
    })
}

#[cfg(test)]
#[path = "hyprcut_measure_tests.rs"]
mod tests;
