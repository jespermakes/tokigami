//! Tokigami: Essential Sound's Auto-Match off the window's thread (Jesper Makes fork, 18 Dec 2026,
//! item 2 of our design notes on communication, 17 Dec 2026).
//!
//! Upstream `essentialSound.autoMatch` measures every clip's BS.1770 loudness on the thread it is
//! called on, the window's when the panel's button or an agent in the open window runs it: 20 s
//! to a minute and a half frozen on a long film, then not a word. Here the same rules (each clip
//! to its sound type's target, or the `target` given; the match gain on top of the clip's own) are
//! split in three: [`jobs`] reads what to measure from the session, [`measure`] reads the media on
//! a worker thread with a [`Progress`] and a Stop, and `hyprcut.autoMatch.apply` writes the
//! measured values as one undo step. The headless engine (`hc file`, `mcp --headless`) keeps the
//! upstream command: no window waits there.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use filmcraft_audio_dsp::LoudnessMeter;
use filmcraft_project::{ClipId, TrackItem};
use filmcraft_render::SourceProvider;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad, f64_p, has_seq};
use crate::{EngineError, Result, Session};

pub const APPLY: &str = "hyprcut.autoMatch.apply";
/// The card in the open window: asks first, then measures (`hyprcut_match_card`).
pub const OPEN: &str = "hyprcut.autoMatch.open";
/// Starts at once in the open window, no question; the answer says it started.
pub const RUN: &str = "hyprcut.autoMatch.run";
/// Where a run in the open window stands, and the last one's result.
pub const STATUS: &str = "hyprcut.autoMatch.status";
const LABEL: &str = "Auto-Match Loudness";

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: APPLY,
            label: "Auto-Match Loudness (measured)",
            menu: &[],
            shortcut: None,
            params: r#"{"matches":[{"clip":id,"measuredLufs":f64,"targetLufs":f64}]}  (measured off the window's thread; one undo step)"#,
            enabled: has_seq,
            run: apply_cmd,
            journal: true,
            named: crate::commands::NamedKeys::NONE,
        },
        window(
            OPEN,
            "Auto-Match Loudness…",
            r#"{"clips":[id]?,"target":lufs?}  (the card in the open window: asks first, then measures with the window free)"#,
        ),
        window(
            RUN,
            "Auto-Match Loudness: start now",
            r#"{"clips":[id]?,"target":lufs?}  (open window: starts measuring at once and answers {started:true}; ask hyprcut.autoMatch.status)"#,
        ),
        window(STATUS, "Auto-Match Loudness: status", "{}  (open window: running, clip n of N, and the last run's result)"),
    ]
}

fn window(id: &'static str, label: &'static str, params: &'static str) -> CommandSpec {
    CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: has_seq, run: window_only, journal: false, named: crate::commands::NamedKeys::NONE }
}

fn window_only(_: &mut Session, _: &Value) -> Result<Value> {
    Err(bad(OPEN, "this belongs to the open window; headless, essentialSound.autoMatch measures and matches in one go"))
}

/// One clip to measure: a copy of it (the worker reads the media through it), its target and the
/// match gain it carries now (measured without it, as upstream).
#[derive(Clone, Debug)]
pub struct Job {
    pub item: TrackItem,
    pub target: f64,
    pub current_gain: f64,
}

/// One measured clip: its loudness without the match gain, its target and the gain that meets it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Match {
    pub clip: ClipId,
    pub measured: f64,
    pub target: f64,
    pub gain: f64,
}

impl Match {
    pub fn new(clip: ClipId, measured: f64, target: f64) -> Self {
        Match { clip, measured, target, gain: filmcraft_audio_dsp::normalize_gain_db(measured, target) }
    }
}

/// What the window shows while it measures: clips and samples done, and Stop.
#[derive(Default, Debug)]
pub struct Progress {
    pub clips_done: AtomicUsize,
    pub clips_total: AtomicUsize,
    pub samples_done: AtomicU64,
    pub samples_total: AtomicU64,
    pub stop: AtomicBool,
}

impl Progress {
    /// How far, by sound measured (a long clip weighs more than a short one).
    pub fn fraction(&self) -> f32 {
        let total = self.samples_total.load(Ordering::Relaxed).max(1);
        (self.samples_done.load(Ordering::Relaxed) as f64 / total as f64).clamp(0.0, 1.0) as f32
    }
}

/// What a run would do, read from the session (no media read): the clips to measure, the ones
/// left out and why (`{clip, skipped}`, as upstream reports them), and the sample rate.
pub fn jobs(s: &Session, p: &Value) -> Result<(Vec<Job>, Vec<Value>, u32)> {
    let clips = crate::essential_sound::targets(s, p);
    let target_p = f64_p(p, "target");
    let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let sr = seq.settings.sample_rate.max(1);
    let mut out = Vec::new();
    let mut skipped = Vec::new();
    for it in seq.audio_tracks.iter().flat_map(|t| t.items.iter()).filter(|i| clips.contains(&i.id)) {
        let Some(st) = it.essential.as_ref() else {
            skipped.push(json!({"clip": it.id.0, "skipped": "no audio type"}));
            continue;
        };
        let target = target_p.unwrap_or_else(|| s.prefs.audio.loudness_target(st.kind)).clamp(-60.0, 0.0);
        out.push(Job { item: it.clone(), target, current_gain: st.loudness_gain_db() });
    }
    Ok((out, skipped, sr))
}

/// The samples a job reads.
fn span(item: &TrackItem, sr: u32) -> (i64, i64) {
    (item.start.to_units_floor(sr as i64), item.end().to_units_floor(sr as i64))
}

/// Measure every job (reads the media: run it off the window's thread). Silent clips come back as
/// skipped. None when stopped.
pub fn measure(jobs: &[Job], sr: u32, sources: &dyn SourceProvider, progress: &Progress) -> Option<(Vec<Match>, Vec<Value>)> {
    progress.clips_total.store(jobs.len(), Ordering::Relaxed);
    let total: i64 = jobs.iter().map(|j| span(&j.item, sr)).map(|(a, b)| (b - a).max(0)).sum();
    progress.samples_total.store(total as u64, Ordering::Relaxed);
    let mut matches = Vec::new();
    let mut silent = Vec::new();
    for (k, j) in jobs.iter().enumerate() {
        progress.clips_done.store(k, Ordering::Relaxed);
        match loudness(&j.item, sr, sources, progress)? {
            Some(l) => matches.push(Match::new(j.item.id, l - j.current_gain, j.target)),
            None => silent.push(json!({"clip": j.item.id.0, "skipped": "silent"})),
        }
    }
    progress.clips_done.store(jobs.len(), Ordering::Relaxed);
    Some((matches, silent))
}

/// `essential_sound::clip_loudness`, a second at a time with the progress moving and Stop heard
/// between seconds. Outer None: stopped; inner None: silent or no audio.
fn loudness(item: &TrackItem, sr: u32, sources: &dyn SourceProvider, progress: &Progress) -> Option<Option<f64>> {
    let (a0, a1) = span(item, sr);
    let Some(mono) = filmcraft_render::audio::clip_is_mono(item, sources) else {
        progress.samples_done.fetch_add((a1 - a0).max(0) as u64, Ordering::Relaxed);
        return Some(None);
    };
    let mut meter = LoudnessMeter::new(sr as f64, if mono { 1 } else { 2 });
    let mut pos = a0;
    while pos < a1 {
        if progress.stop.load(Ordering::Relaxed) {
            return None;
        }
        let n = (a1 - pos).min(sr as i64) as usize;
        let Some([l, r]) = filmcraft_render::audio::clip_signal(item, pos, n, sr, sources) else {
            progress.samples_done.fetch_add((a1 - pos) as u64, Ordering::Relaxed);
            return Some(None);
        };
        if mono {
            let m: Vec<f32> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect();
            meter.process(&[&m]);
        } else {
            meter.process(&[&l, &r]);
        }
        pos += n as i64;
        progress.samples_done.fetch_add(n as u64, Ordering::Relaxed);
    }
    Some(Some(meter.integrated()).filter(|v| v.is_finite()))
}

/// Write `matches` as one undo step, the way upstream's Auto-Match writes them.
pub fn apply(s: &mut Session, matches: &[Match]) -> Result<usize> {
    if matches.is_empty() {
        return Err(bad(APPLY, "no clips with an audio type and audible audio in the selection"));
    }
    let ids: Vec<ClipId> = matches.iter().map(|m| m.clip).collect();
    crate::essential_sound::update(s, APPLY, LABEL, None, &ids, |it, e| {
        if let (Some(st), Some(m)) = (e.as_mut(), matches.iter().find(|m| m.clip == it.id)) {
            st.loudness.enabled = true;
            st.loudness.measured_lufs = Some(m.measured);
            st.loudness.target_lufs = Some(m.target);
            st.loudness.gain_db = m.gain;
        }
        Ok(())
    })
}

/// The report upstream's command answers with, one row a clip.
pub fn report(matches: &[Match], skipped: &[Value]) -> Value {
    let mut rows: Vec<Value> =
        matches.iter().map(|m| json!({"clip": m.clip.0, "measuredLufs": m.measured, "targetLufs": m.target, "gainDb": m.gain})).collect();
    rows.extend(skipped.iter().cloned());
    json!({"clips": rows})
}

fn apply_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    let Some(list) = p.get("matches").and_then(Value::as_array) else {
        return Err(bad(APPLY, "`matches` is a list of {clip, measuredLufs, targetLufs}"));
    };
    let mut matches = Vec::new();
    for m in list {
        let (Some(clip), Some(measured), Some(target)) =
            (m.get("clip").and_then(Value::as_u64), m.get("measuredLufs").and_then(Value::as_f64), m.get("targetLufs").and_then(Value::as_f64))
        else {
            return Err(bad(APPLY, "each match needs clip, measuredLufs and targetLufs"));
        };
        if !measured.is_finite() {
            return Err(bad(APPLY, "measuredLufs must be a number"));
        }
        matches.push(Match::new(ClipId(clip), measured, target.clamp(-60.0, 0.0)));
    }
    let n = apply(s, &matches)?;
    Ok(json!({"matched": n, "clips": report(&matches, &[])["clips"]}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The demo film with every sound clip typed as dialogue.
    fn film() -> (Session, Vec<ClipId>) {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        let ids: Vec<ClipId> = s.active_sequence().unwrap().audio_tracks.iter().flat_map(|t| t.items.iter()).map(|i| i.id).collect();
        assert!(!ids.is_empty(), "the demo film has sound");
        let list: Vec<u64> = ids.iter().map(|c| c.0).collect();
        s.execute("essentialSound.setType", json!({"clips": list, "type": "dialogue"})).unwrap();
        (s, ids)
    }

    fn levels(s: &Session, ids: &[ClipId]) -> Vec<(f64, Option<f64>, Option<f64>)> {
        let seq = s.active_sequence().unwrap();
        ids.iter()
            .map(|c| {
                let i = seq.find_item(*c).unwrap().1;
                let l = &i.essential.as_ref().unwrap().loudness;
                (i.gain_db, l.measured_lufs, l.target_lufs)
            })
            .collect()
    }

    fn worker_run(s: &Session, p: &Value, progress: &Progress) -> Option<(Vec<Match>, Vec<Value>)> {
        let (jobs, _, sr) = jobs(s, p).unwrap();
        let provider = s.media.provider(s.project.clone(), s.services.clone());
        measure(&jobs, sr, &provider, progress)
    }

    #[test]
    fn measured_off_the_window_it_lands_where_the_one_step_auto_match_lands() {
        let (mut old, ids) = film();
        let list: Vec<u64> = ids.iter().map(|c| c.0).collect();
        let p = json!({"clips": list, "target": -16.0});
        old.execute("essentialSound.autoMatch", p.clone()).unwrap();
        let (mut new, _) = film();
        let (matches, _) = worker_run(&new, &p, &Progress::default()).expect("not stopped");
        assert!(!matches.is_empty(), "the demo film has audible sound");
        apply(&mut new, &matches).unwrap();
        for (a, b) in levels(&old, &ids).iter().zip(levels(&new, &ids)) {
            assert!((a.0 - b.0).abs() < 1e-6, "clip gain {} against {}", a.0, b.0);
            assert_eq!(a.2, b.2, "same target");
            assert!(a.1.zip(b.1).is_none_or(|(x, y)| (x - y).abs() < 1e-6), "same measured loudness");
        }
    }

    #[test]
    fn stop_leaves_the_film_as_it_was() {
        let (s, ids) = film();
        let before = levels(&s, &ids);
        let progress = Progress::default();
        progress.stop.store(true, Ordering::Relaxed);
        assert!(worker_run(&s, &json!({"clips": ids.iter().map(|c| c.0).collect::<Vec<_>>()}), &progress).is_none());
        assert_eq!(levels(&s, &ids), before);
    }

    #[test]
    fn one_undo_takes_back_every_clip() {
        let (mut s, ids) = film();
        let before = levels(&s, &ids);
        let p = json!({"clips": ids.iter().map(|c| c.0).collect::<Vec<_>>(), "target": -16.0});
        let (matches, _) = worker_run(&s, &p, &Progress::default()).unwrap();
        let rows: Vec<Value> = matches.iter().map(|m| json!({"clip": m.clip.0, "measuredLufs": m.measured, "targetLufs": m.target})).collect();
        s.execute(APPLY, json!({"matches": rows})).unwrap();
        assert_ne!(levels(&s, &ids), before, "the levels moved");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(levels(&s, &ids), before, "one undo restores all of them");
    }
}
