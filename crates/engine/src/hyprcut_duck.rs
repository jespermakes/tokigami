//! Tokigami: Essential Sound's "Generate Keyframes" off the window's thread (Jesper Makes fork,
//! 17 Dec 2026, our design notes on communication, 17 Dec 2026, item 1).
//!
//! Upstream `essentialSound.generateDucking` decodes every speech clip under each music clip on the
//! thread it is called on, the window's when the panel's button runs it (half a minute to two on a
//! long film, frozen, then not a word), and it wipes the volume keyframes he set by hand without
//! asking. Here the same rules (the clip's own Ducking settings: against which types, sensitivity,
//! reduce by, fades; the same detector) are split in two: [`plan`] measures on a worker thread with a
//! [`Progress`] for the fix card, and `hyprcut.duckMusic` writes the dips as one undo step, leaving
//! out the clips he chose to keep (`keep`). The upstream command stays as it was for agents.

use std::sync::atomic::Ordering;

use filmcraft_project::essential::Section;
use filmcraft_project::{ClipId, ParamValue, Project, Sequence, TrackItem};
use filmcraft_render::SourceProvider;
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad, has_seq};
use crate::hyprcut_sound::{Duck, Progress};
use crate::{Result, Session};

pub const DUCK_MUSIC: &str = "hyprcut.duckMusic";

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: DUCK_MUSIC,
        label: "Duck the Music (measured)",
        menu: &[],
        shortcut: None,
        params: r#"{"ducks":[{"clip":id,"base":f64,"keys":[{"time":ticks,"levelDb":f64}],"stamp"?:u64}]}  (from the fix card's measuring; one undo step; a clip whose stamp no longer matches is left and listed in `stale`)"#,
        enabled: has_seq,
        run: duck_music,
        journal: true,
        named: crate::commands::NamedKeys::NONE,
    }]
}

/// One clip the button would duck, before measuring: whether he set volume keyframes on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub clip: ClipId,
    /// How many volume keyframes of his own the dips would replace.
    pub own_keys: usize,
}

/// The clips of `clips` the ducking works on (a Ducking section in their Essential Sound type).
pub fn targets(seq: &Sequence, clips: &[ClipId]) -> Vec<Target> {
    seq.audio_tracks
        .iter()
        .flat_map(|t| t.items.iter())
        .filter(|i| clips.contains(&i.id))
        .filter(|i| i.essential.as_ref().is_some_and(|e| e.kind.has(Section::Ducking)))
        .map(|i| Target { clip: i.id, own_keys: i.effect("volume").and_then(|e| e.param("level")).map_or(0, |p| p.keyframes.len()) })
        .collect()
}

/// The dips for `targets`, by each clip's own Ducking settings (reads the media: run it off the
/// window's thread). None when stopped.
pub fn plan(project: &Project, seq: &Sequence, targets: &[Target], sources: &dyn SourceProvider, progress: &Progress) -> Option<Vec<Duck>> {
    let _ = project;
    let sr = seq.settings.sample_rate.max(1);
    let all: Vec<&TrackItem> = seq.audio_tracks.iter().flat_map(|t| t.items.iter()).collect();
    progress.music_total.store(targets.len(), Ordering::Relaxed);
    progress.step.store(crate::hyprcut_sound::STEP_DUCK, Ordering::Relaxed);
    let mut out = Vec::new();
    for t in targets {
        if progress.stop.load(Ordering::Relaxed) {
            return None;
        }
        let Some(it) = all.iter().copied().find(|i| i.id == t.clip) else { continue };
        let Some(st) = it.essential.as_ref() else { continue };
        let d = &st.ducking;
        let triggers: Vec<&TrackItem> = all
            .iter()
            .copied()
            .filter(|o| o.id != it.id && o.enabled && o.range().overlaps(&it.range()))
            .filter(|o| match o.essential.as_ref() {
                Some(e) => !e.mute && d.against.contains(&e.kind),
                None => d.against_untyped,
            })
            .collect();
        let (a0, a1) = (it.start.to_units_floor(sr as i64), it.end().to_units_floor(sr as i64));
        let env = crate::essential_sound::trigger_envelope(&triggers, a0, a1, sr, sources);
        let thr = filmcraft_audio_dsp::ducking::sensitivity_threshold_db(d.sensitivity as f32);
        let regions = filmcraft_audio_dsp::ducking::activity(&env, 0.01, thr, 0.1, 0.25);
        let (start_s, end_s) = (a0 as f64 / f64::from(sr), a1 as f64 / f64::from(sr));
        let abs: Vec<(f64, f64)> = regions.iter().map(|(x, y)| (start_s + x, start_s + y)).collect();
        let lvl = it.effect("volume").and_then(|e| e.param("level"));
        let base = match lvl {
            Some(p) if p.is_animated() => p.keyframes.iter().filter_map(|k| k.value.as_f64()).fold(f64::NEG_INFINITY, f64::max),
            Some(p) => p.value.as_f64().unwrap_or(0.0),
            None => 0.0,
        };
        let keys = filmcraft_audio_dsp::ducking::duck_keyframes(&abs, start_s, end_s, base, d.reduce_db, d.fade_s);
        let keys = keys.iter().map(|(t, v)| (Tick::from_seconds_f64(*t).clamp(it.start, it.end()), *v)).collect();
        out.push(Duck { clip: it.id, base, keys, stamp: stamp(seq, it.id) });
        progress.music_done.fetch_add(1, Ordering::Relaxed);
    }
    Some(out)
}

/// What the dips of `clip` were measured from: the clip itself (place, trim, speed, its volume
/// keyframes) and every other audio clip that overlaps it (the speech it ducks under). None when
/// the clip is gone. Kept to 53 bits so it survives a JSON number anywhere (RE-14).
pub fn stamp(seq: &Sequence, clip: ClipId) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let all: Vec<&TrackItem> = seq.audio_tracks.iter().flat_map(|t| t.items.iter()).collect();
    let it = all.iter().copied().find(|i| i.id == clip)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(it).unwrap_or_default().hash(&mut h);
    for o in all.iter().filter(|o| o.id != clip && o.range().overlaps(&it.range())) {
        serde_json::to_string(o).unwrap_or_default().hash(&mut h);
    }
    Some(h.finish() & ((1 << 53) - 1))
}

/// `ducks` split into those whose clip is as it was measured (or carry no stamp) and the clip ids
/// of those that changed since or are gone (RE-14).
pub(crate) fn fresh(seq: &Sequence, ducks: Vec<Duck>) -> (Vec<Duck>, Vec<u64>) {
    let mut stale = Vec::new();
    let ducks = ducks
        .into_iter()
        .filter(|d| match d.stamp {
            Some(st) if stamp(seq, d.clip) != Some(st) => {
                stale.push(d.clip.0);
                false
            }
            _ => true,
        })
        .collect();
    (ducks, stale)
}

/// Writes `ducks` onto their clips, one undo step: each clip's earlier level keyframes are replaced
/// (only clips he chose to duck are in the list) and its Ducking is marked on, as upstream does.
pub(crate) fn apply(s: &mut Session, label: &str, ducks: Vec<Duck>, mark: bool) -> Result<Vec<u64>> {
    s.edit_sequence(label, move |q, _, _| {
        let mut done = Vec::new();
        for i in q.audio_tracks.iter_mut().flat_map(|t| t.items.iter_mut()) {
            let Some(d) = ducks.iter().find(|d| d.clip == i.id) else { continue };
            if mark && let Some(e) = i.essential.as_mut() {
                e.ducking.enabled = true;
            }
            if put(i, d) {
                done.push(i.id.0);
            }
        }
        Ok(done)
    })
}

/// One clip's dips as volume keyframes, replacing its earlier ones; false when it has no level.
pub(crate) fn put(i: &mut TrackItem, d: &Duck) -> bool {
    if i.effect("volume").is_none()
        && let Some(def) = filmcraft_project::find_effect("volume")
    {
        i.effects.insert(0, def.instance());
    }
    // keyframes sit at media time
    let last = (i.end() - Tick(1)).max(i.start);
    let at: Vec<(Tick, f64)> = d.keys.iter().map(|(t, v)| (i.source_time_at((*t).clamp(i.start, last)), *v)).collect();
    let Some(par) = i.effect_mut("volume").and_then(|e| e.param_mut("level")) else { return false };
    par.keyframes.clear();
    par.value = ParamValue::Float(d.base);
    for (mt, v) in at {
        par.put_keyframe(mt, ParamValue::Float(v));
    }
    true
}

fn duck_music(s: &mut Session, p: &Value) -> Result<Value> {
    let list = p.get("ducks").and_then(Value::as_array).ok_or_else(|| bad(DUCK_MUSIC, "`ducks` is required (the measured dips)"))?;
    let ducks = crate::hyprcut_sound::parse_ducks(DUCK_MUSIC, list)?;
    // a clip he moved, trimmed or rode by hand while it listened keeps his edit (RE-14)
    let (ducks, stale) = fresh(s.active_sequence().ok_or(crate::EngineError::NoSequence)?, ducks);
    if ducks.is_empty() {
        return Ok(json!({"ducked": 0, "clips": [], "stale": stale}));
    }
    let done = apply(s, "Generate Ducking Keyframes", ducks, true)?;
    Ok(json!({"ducked": done.len(), "clips": done, "stale": stale}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_with_keyframes_of_his_own_is_counted_before_anything_is_measured() {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        let it = s.active_sequence().unwrap().audio_tracks.iter().flat_map(|t| t.items.iter()).next().cloned().unwrap();
        s.execute("essentialSound.setType", json!({"clips": [it.id.0], "type": "Music"})).unwrap();
        let bare = targets(s.active_sequence().unwrap(), &[it.id]);
        assert_eq!(bare.len(), 1, "music has a Ducking section");
        let keys = Duck { clip: it.id, base: 0.0, keys: vec![(it.start, 0.0), (Tick(it.start.0 + Tick::from_seconds_f64(1.0).0), -6.0)], stamp: None };
        apply(&mut s, "his ride", vec![keys], false).unwrap();
        let own = targets(s.active_sequence().unwrap(), &[it.id]);
        assert!(own[0].own_keys > bare[0].own_keys, "his keyframes are seen, so the card can ask");
    }

    /// RE-14: he rides the music by hand while the card listens; the dips measured on the old
    /// clip are refused and the answer says which clip, his ride stays.
    #[test]
    fn dips_measured_before_he_changed_the_clip_are_refused() {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        let it = s.active_sequence().unwrap().audio_tracks.iter().flat_map(|t| t.items.iter()).next().cloned().unwrap();
        // the worker's snapshot: the stamp it measured from
        let measured = stamp(s.active_sequence().unwrap(), it.id).expect("the clip is there");
        let second = it.start.0 + Tick::from_seconds_f64(1.0).0;
        let dips = json!({"ducks": [{"clip": it.id.0, "base": 0.0, "stamp": measured,
                                     "keys": [{"time": it.start.0, "levelDb": 0.0}, {"time": second, "levelDb": -12.0}]}]});
        // meanwhile he rides the music by hand
        let ride = Duck { clip: it.id, base: 0.0, keys: vec![(it.start, -3.0), (Tick(second), -3.0)], stamp: None };
        apply(&mut s, "his ride", vec![ride], false).unwrap();
        let his = s.active_sequence().unwrap().find_item(it.id).unwrap().1.clone();
        let r = s.execute(DUCK_MUSIC, dips.clone()).unwrap();
        assert_eq!(r["ducked"], 0, "nothing laid over his edit: {r}");
        assert_eq!(r["stale"], json!([it.id.0]), "and it says which clip");
        assert_eq!(s.active_sequence().unwrap().find_item(it.id).unwrap().1, &his, "his ride stays");
        // measured again from the clip as it is now, it goes in
        let mut again = dips;
        again["ducks"][0]["stamp"] = json!(stamp(s.active_sequence().unwrap(), it.id));
        assert_eq!(s.execute(DUCK_MUSIC, again).unwrap()["ducked"], 1);
    }
}
