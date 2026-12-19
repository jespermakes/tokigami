//! Hyprcut: a shot's grade as one thing (the colour page's copy, paste and reset).
//!
//! A shot's grade is every Color Grading effect on the clip. `hyprcut.grade.paste` gives the grade
//! of one clip to others, in place of theirs; `hyprcut.grade.reset` takes a clip's grade off. Each
//! is one undo step. Other effects on the clips are left alone and keep their order.
//!
//! `hyprcut.grade.autoBalance` looks at the shot's picture with no grade on it and sets Temperature,
//! Tint and Exposure (`filmcraft_render::hyprcut_balance`), also one undo step. Like the stock
//! Apply Match it renders that one frame where it is called.
//!
//! One hook: `commands.rs` adds [`commands`] to the list.

use filmcraft_project::{ClipId, EffectInstance, ParamValue, Sequence, TrackKind};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad, clip_p, clips_p, has_seq};
use crate::{Result, Session};

const EFFECT: &str = "lumetri";

fn spec(id: &'static str, label: &'static str, params: &'static str, run: fn(&mut Session, &Value) -> Result<Value>) -> CommandSpec {
    CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: has_seq, run, journal: true, named: crate::commands::NamedKeys::NONE }
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        spec("hyprcut.grade.paste", "Paste Grade", r#"{"from":id,"clips":[id]?}"#, paste),
        spec("hyprcut.grade.reset", "Reset Grade", r#"{"clips":[id]?}"#, reset),
        spec("hyprcut.grade.autoBalance", "Auto Balance", r#"{"clip":id?}"#, auto_balance),
    ]
}

fn is_video(q: &Sequence, clip: ClipId) -> bool {
    q.find_item(clip).is_some_and(|(track, _)| q.track(track).is_some_and(|t| t.kind == TrackKind::Video))
}

/// The video clips among the command's `clips` (or the selection), without `skip`.
fn targets(s: &Session, p: &Value, skip: Option<ClipId>) -> Vec<ClipId> {
    let Some(q) = s.active_sequence() else { return Vec::new() };
    clips_p(s, p).into_iter().filter(|c| Some(*c) != skip && is_video(q, *c)).collect()
}

/// Puts `grade` on each of `clips` in place of the grade it has. Returns how many clips changed.
fn replace(s: &mut Session, label: &str, clips: &[ClipId], grade: &[EffectInstance]) -> Result<usize> {
    let n = s.edit_sequence(label, |q, _, _| {
        let mut n = 0;
        for track in q.video_tracks.iter_mut() {
            for it in track.items.iter_mut().filter(|it| clips.contains(&it.id)) {
                let had = it.effects.iter().any(|e| e.effect == EFFECT);
                if !had && grade.is_empty() {
                    continue;
                }
                it.effects.retain(|e| e.effect != EFFECT);
                it.effects.extend(grade.iter().cloned());
                n += 1;
            }
        }
        Ok(n)
    })?;
    Ok(n)
}

fn paste(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "hyprcut.grade.paste";
    let from = clip_p(p, "from").ok_or_else(|| bad(CMD, "need `from`, the clip whose grade is copied"))?;
    let q = s.active_sequence().ok_or_else(|| bad(CMD, "no active sequence"))?;
    let (_, source) = q.find_item(from).ok_or_else(|| bad(CMD, "the clip the grade was copied from is gone"))?;
    let grade: Vec<EffectInstance> = source.effects.iter().filter(|e| e.effect == EFFECT).cloned().collect();
    if grade.is_empty() {
        return Err(bad(CMD, "the clip the grade was copied from has no grade"));
    }
    let clips = targets(s, p, Some(from));
    if clips.is_empty() {
        return Err(bad(CMD, "no other video clip to paste on"));
    }
    let n = replace(s, "Paste Grade", &clips, &grade)?;
    Ok(json!({"from": from.0, "clips": n}))
}

fn reset(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "hyprcut.grade.reset";
    let clips = targets(s, p, None);
    if clips.is_empty() {
        return Err(bad(CMD, "no video clip to reset"));
    }
    let n = replace(s, "Reset Grade", &clips, &[])?;
    if n == 0 {
        return Err(bad(CMD, "nothing to reset: no grade on the clip"));
    }
    Ok(json!({"clips": n}))
}

fn auto_balance(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "hyprcut.grade.autoBalance";
    let seq = s.state.active_sequence.ok_or_else(|| bad(CMD, "no active sequence"))?;
    let clip = targets(s, p, None).into_iter().next().ok_or_else(|| bad(CMD, "select a video clip (or pass `clip`)"))?;
    let q = s.active_sequence().ok_or_else(|| bad(CMD, "no active sequence"))?;
    let (_, it) = q.find_item(clip).ok_or_else(|| bad(CMD, "no such clip"))?;
    let at = s.playhead().clamp(it.start, it.end() - filmcraft_time::Tick(1));
    // the shot as the grade gets it: the clip with every Color Grading switched off
    let mut probe = (*s.project).clone();
    if let Some((_, it)) = probe.sequence_mut(seq).and_then(|q| q.find_item_mut(clip)) {
        for e in it.effects.iter_mut().filter(|e| e.effect == EFFECT) {
            e.enabled = false;
        }
    }
    let provider = s.media.provider(s.project.clone(), s.services.clone());
    let opts = filmcraft_render::RenderOptions { scale: 0.25, working_output: true, ..Default::default() };
    let frame = filmcraft_render::render_clip(&probe, seq, clip, at, opts, &provider).ok_or_else(|| bad(CMD, "the clip has no picture"))?;
    let b = filmcraft_render::hyprcut_balance::solve(&frame).ok_or_else(|| bad(CMD, "nothing to balance on: the frame is black or empty"))?;
    let values = [
        ("temperature", ParamValue::Float(b.temperature as f64)),
        ("tint", ParamValue::Float(b.tint as f64)),
        ("exposure", ParamValue::Float(b.exposure as f64)),
        ("basic_on", ParamValue::Bool(true)),
    ];
    let neutral = filmcraft_project::find_effect(EFFECT).map(filmcraft_project::EffectDef::instance).ok_or_else(|| bad(CMD, "no Color Grading effect"))?;
    s.edit_sequence("Auto Balance", |q, _, _| {
        let (_, it) = q.find_item_mut(clip).ok_or(filmcraft_edit::EditError::NoItem(clip))?;
        let index = match it.effects.iter().position(|e| e.effect == EFFECT) {
            Some(index) => index,
            None => {
                it.effects.push(neutral.clone());
                it.effects.len() - 1
            }
        };
        let e = &mut it.effects[index];
        for (id, value) in &values {
            let param = e.params.entry(id.to_string()).or_insert_with(|| filmcraft_project::Param::new(value.clone()));
            param.keyframes.clear();
            param.value = value.clone();
        }
        e.enabled = true;
        Ok(())
    })?;
    Ok(json!({
        "clip": clip.0,
        "temperature": b.temperature, "tint": b.tint, "exposure": b.exposure,
        "foundGrey": b.found_grey, "green": b.green, "castBefore": b.cast_before, "castAfter": b.cast_after,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo() -> (Session, Vec<u64>) {
        let mut s = Session::default();
        s.execute("file.openDemoProject", json!({})).unwrap();
        let clips: Vec<u64> = s.active_sequence().unwrap().video_tracks[0].items.iter().map(|c| c.id.0).collect();
        assert!(clips.len() >= 3, "the demo film has several V1 clips");
        (s, clips)
    }

    fn effects(s: &Session, clip: u64) -> Vec<(String, Option<f64>)> {
        let it = s.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1;
        it.effects.iter().map(|e| (e.effect.clone(), e.param("exposure").map(|p| p.f64_at(filmcraft_time::Tick(0))))).collect()
    }

    fn grade(s: &mut Session, clip: u64, exposure: f64) {
        let r = s.execute("effects.apply", json!({"clips": [clip], "effect": EFFECT})).unwrap();
        let index = r["applied"][0]["index"].as_u64().unwrap();
        s.execute("effects.setParam", json!({"clip": clip, "effect": index, "param": "exposure", "value": exposure})).unwrap();
    }

    #[test]
    fn paste_replaces_the_grade_and_keeps_other_effects_and_is_one_undo() {
        let (mut s, clips) = demo();
        let (a, b, c) = (clips[0], clips[1], clips[2]);
        grade(&mut s, a, 1.5);
        s.execute("effects.apply", json!({"clips": [b], "effect": "gaussian_blur"})).unwrap();
        grade(&mut s, b, -2.0);
        let (before_b, before_c) = (effects(&s, b), effects(&s, c));

        // the source is among the targets (a whole selection): it is left as it is
        s.execute("hyprcut.grade.paste", json!({"from": a, "clips": [a, b, c]})).unwrap();
        let grade_of = |s: &Session, clip| effects(s, clip).into_iter().filter(|(e, _)| e == EFFECT).collect::<Vec<_>>();
        assert_eq!(grade_of(&s, b), grade_of(&s, a), "b has a's grade in place of its own");
        assert_eq!(grade_of(&s, c), grade_of(&s, a), "c, which had none, has it too");
        assert!(effects(&s, b).iter().any(|(e, _)| e == "gaussian_blur"), "b keeps its blur");
        assert_eq!(grade_of(&s, a).len(), 1, "the source is not doubled");

        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!((effects(&s, b), effects(&s, c)), (before_b, before_c), "one undo takes the whole paste back");
    }

    #[test]
    fn reset_takes_only_the_grade_off_and_says_so_when_there_is_none() {
        let (mut s, clips) = demo();
        let a = clips[0];
        s.execute("effects.apply", json!({"clips": [a], "effect": "gaussian_blur"})).unwrap();
        let before = effects(&s, a);
        grade(&mut s, a, 1.0);
        s.execute("hyprcut.grade.reset", json!({"clips": [a]})).unwrap();
        assert_eq!(effects(&s, a), before, "the blur and whatever else the clip had stay");
        assert!(s.execute("hyprcut.grade.reset", json!({"clips": [a]})).is_err(), "nothing left to reset is an error, not a silent success");
    }

    #[test]
    fn auto_balance_adds_the_grade_and_its_values_in_one_undo() {
        let (mut s, clips) = demo();
        let a = clips[0];
        let before = effects(&s, a);
        let r = s.execute("hyprcut.grade.autoBalance", json!({"clip": a})).unwrap();
        let it = s.active_sequence().unwrap().find_item(ClipId(a)).unwrap().1.clone();
        let e = it.effects.iter().find(|e| e.effect == EFFECT).expect("the clip has a grade now");
        let set = |id: &str| e.param(id).map(|p| p.f64_at(filmcraft_time::Tick(0))).unwrap();
        for id in ["temperature", "tint", "exposure"] {
            assert!((set(id) - r[id].as_f64().unwrap()).abs() < 1e-6, "{id} on the clip is what the command reported");
        }
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(effects(&s, a), before, "one undo takes the grade and its values off");
    }

    #[test]
    fn paste_from_a_clip_without_a_grade_is_refused() {
        let (mut s, clips) = demo();
        assert!(s.execute("hyprcut.grade.paste", json!({"from": clips[0], "clips": [clips[1]]})).is_err());
    }
}
