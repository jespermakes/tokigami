//! Fit music's joint work for the editor (Jesper Makes fork, wave 2, 16 Dec 2026): what the fit
//! lane draws and the edits it makes. All times are seconds: source = position in the music file,
//! film = sequence time.
//!
//! | command | changes | what it does |
//! |---|---|---|
//! | `hyprcut.music.fit.info {"clip"}` | no | the track (beats, bars, sections), the fit (pieces, joints, settings) and the choices |
//! | `hyprcut.music.fit.preview {"clip","seconds"}` | no | the fit `hyprcut.music.fit {"to":"seconds","seconds"}` would store, with the clip's stored settings: what an edge drag shows (cached per clip, settings and length) |
//! | `hyprcut.music.fit.ghost {"clip","joint","bars"}` | no | the fit if joint `joint` moved `bars` bars along the music (negative = earlier) |
//! | `hyprcut.music.fit.match {"clip","joint"}` | no | `[{"beats","score","possible"}]` for moving the joint -16 to 16 beats |
//! | `hyprcut.music.fit.joint {"clip","joint", one of "moveBars" / "source" / "next" / "fade"}` | one undo step | move the joint (it stays pinned, the rest re-plans), land it at a file position, swap it for the next-best match, or set its fade |
//!
//! The read-only commands never read the drive: when the music is not analysed yet they answer
//! `{"needsAnalysis": true}` and the UI warms the analysis on its worker
//! (`hyprcut_music_fit::warm_job`). `joint` with `moveBars`, `source` or `next` needs the
//! analysis and reads the drive when it is not cached; the UI runs it through its worker. A
//! `fade` change needs no analysis.

use std::sync::Arc;

use filmcraft_audio_dsp::hyprcut_fit_music as music;
use filmcraft_audio_dsp::hyprcut_fit_rules::{self as rules, Fit, Pin};
use filmcraft_audio_dsp::remix::{Analysis, Params, Plan};
use filmcraft_project::ClipId;
use filmcraft_render::remix::Remix;
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad, f64_p, has_seq, u64_p};
use crate::hyprcut_music_fit::{clip_of, sliders};
use crate::hyprcut_music_fit_settings::{self as fs, Frame, JointFade, MAX_FADE_SECONDS, Planned, Settings, same};
use crate::{Result, Session};

const INFO: &str = "hyprcut.music.fit.info";
const PREVIEW: &str = "hyprcut.music.fit.preview";
const GHOST: &str = "hyprcut.music.fit.ghost";
const MATCH: &str = "hyprcut.music.fit.match";
const JOINT: &str = "hyprcut.music.fit.joint";

type Run = fn(&mut Session, &Value) -> Result<Value>;

fn spec(id: &'static str, label: &'static str, params: &'static str, run: Run, journal: bool) -> CommandSpec {
    CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: has_seq, run, journal, named: crate::commands::NamedKeys::NONE }
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        spec(INFO, "Fit Music Info", r#"{"clip":id?}"#, info, false),
        spec(PREVIEW, "Fit Music Preview", r#"{"clip":id?,"seconds":f64}"#, preview, false),
        spec(GHOST, "Fit Music Ghost", r#"{"clip":id?,"joint":n,"bars":n}"#, ghost, false),
        spec(MATCH, "Fit Music Match", r#"{"clip":id?,"joint":n}"#, matches, false),
        spec(JOINT, "Move Music Joint", r#"{"clip":id?,"joint":n,"moveBars":n?,"source":s?,"next":true?,"fade":s?}"#, joint, true),
    ]
}

/// What the commands work from: the clip, its frame, its fit, settings and stored fades, and the
/// analysis at the settings' tempo (`None` when the music is not analysed yet).
struct Ctx {
    clip: ClipId,
    f: Frame,
    rm: Option<Remix>,
    settings: Settings,
    /// The stored crossfade per joint (empty = the plan's own) and the end's fade-out.
    fades: (Vec<Tick>, Tick),
    a: Option<Arc<Analysis>>,
}

/// The context of a call. `read`: read the drive when the analysis is not cached (changing
/// commands only); otherwise `a` is what the cache holds.
fn ctx(s: &Session, p: &Value, cmd: &str, read: bool) -> Result<Ctx> {
    let clip = clip_of(s, p).map_err(|e| bad(cmd, e))?;
    let (f, it) = Frame::of(s, clip).map_err(|e| bad(cmd, e))?;
    let rm = Remix::of(&it).filter(|r| !r.pieces.is_empty());
    let settings = Settings::of(&it);
    let fades = filmcraft_render::hyprcut_fit::fades(&it);
    let base = if read { Some(fs::read(s, &f)?) } else { fs::cached(&f) };
    let a = match base {
        Some(base) => Some(fs::at_tempo(&base, settings.tempo()).map_err(|e| bad(cmd, e))?),
        None => None,
    };
    Ok(Ctx { clip, f, rm, settings, fades, a })
}

fn needs_analysis() -> Value {
    json!({"needsAnalysis": true})
}

impl Ctx {
    fn fitted(&self, cmd: &str) -> Result<&Remix> {
        self.rm.as_ref().ok_or_else(|| bad(cmd, "the clip is not fitted yet: fit it first"))
    }
    fn params(&self) -> Params {
        sliders(&json!({}), self.rm.as_ref())
    }
    fn target(&self, rm: &Remix) -> i64 {
        rm.target.to_units_floor(i64::from(self.f.sr))
    }
    fn joint_index(&self, p: &Value, plan: &Plan, cmd: &str) -> Result<usize> {
        let n = plan.pieces.len().saturating_sub(1);
        let j = u64_p(p, "joint").ok_or_else(|| bad(cmd, "say which joint: `joint` is its number, from 0"))? as usize;
        if j >= n {
            return Err(bad(cmd, format!("the fit has no joint {j} (it has {n})")));
        }
        Ok(j)
    }

    /// The joints of `plan` as the editor sees them (`fades`: stored per joint, else the plan's own).
    fn joints_json(&self, a: &Analysis, plan: &Plan, fades: &[Tick]) -> Value {
        let f = &self.f;
        let own = Tick::from_units(plan.xfade, i64::from(f.sr));
        Value::Array(
            rules::joints(a, plan)
                .into_iter()
                .map(|j| {
                    let (from, to) = (f.src_secs(j.from), f.src_secs(j.to));
                    let fade = fades.get(j.index).copied().unwrap_or(own);
                    let pinned = self.settings.pinned.iter().any(|p| same(p.from, from) && same(p.to, to));
                    let mut v = json!({
                        "index": j.index, "film": f.film_secs(j.out), "from": from, "to": to,
                        "fade": fade.seconds(), "bars": j.bars, "score": j.score, "pinned": pinned,
                    });
                    if let Some(w) = j.warn {
                        v["warn"] = json!(w);
                    }
                    v
                })
                .collect(),
        )
    }

    /// A fit as the editor sees it; the stored fades apply when it is the clip's own plan.
    fn fit_json(&self, a: &Analysis, fit: &Fit, target: i64) -> Value {
        let plan = &fit.plan;
        let own = self.rm.as_ref().map(|rm| self.f.plan(rm));
        let fades: &[Tick] = if own.as_ref() == Some(plan) { &self.fades.0 } else { &[] };
        json!({
            "seconds": self.f.secs(plan.len()),
            "pieces": self.f.pieces_json(plan),
            "joints": self.joints_json(a, plan, fades),
            "endFade": self.f.secs(fit.end_fade),
            "lengthError": self.f.secs(plan.len() - target),
            "score": rules::plan_score(a, plan),
        })
    }
}

fn info(s: &mut Session, p: &Value) -> Result<Value> {
    let c = ctx(s, p, INFO, false)?;
    let Some(a) = c.a.clone() else { return Ok(needs_analysis()) };
    let f = &c.f;
    let beats: Vec<f64> = a.beats.iter().map(|&b| f.src_secs(b)).collect();
    let bars: Vec<f64> = music::bars(&a).into_iter().map(|b| f.src_secs(b)).collect();
    let sections: Vec<Value> = fs::sections(&a).iter().map(|x| json!({"name": x.name, "start": f.src_secs(x.start), "end": f.src_secs(x.end)})).collect();
    let source = json!({"seconds": f.secs(a.len), "start": f.src_secs(0), "bpm": a.bpm, "beats": beats, "bars": bars, "sections": sections});
    let Some(rm) = c.rm.clone() else {
        return Ok(json!({"source": source, "fit": Value::Null, "choices": [], "settings": c.settings.to_json()}));
    };
    let target = c.target(&rm);
    let end_fade = c.fades.1.to_units_floor(i64::from(f.sr));
    let mut fit = c.fit_json(&a, &Fit { plan: f.plan(&rm), end_fade }, target);
    fit["settings"] = c.settings.to_json();
    fit["target"] = json!(rm.target.seconds());
    let choices: Vec<Value> = match fs::choices(&a, target, c.params(), &f.rules(&c.settings)) {
        Ok(all) => all
            .iter()
            .enumerate()
            .map(|(i, ch)| {
                json!({"index": i, "description": ch.description, "pieces": f.pieces_json(&ch.fit.plan),
                       "lengthError": f.secs(ch.fit.plan.len() - target), "score": ch.score})
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    Ok(json!({"source": source, "fit": fit, "choices": choices}))
}

/// The previews last answered: (analysis, everything the answer depends on, the answer). An edge
/// drag asks once per frame and the length moves a frame at a time, so a few are enough.
struct PreviewEntry(std::sync::Weak<Analysis>, String, Value);

fn preview_cache() -> &'static std::sync::Mutex<Vec<PreviewEntry>> {
    static C: std::sync::OnceLock<std::sync::Mutex<Vec<PreviewEntry>>> = std::sync::OnceLock::new();
    C.get_or_init(Default::default)
}

/// Entries the preview cache keeps.
const PREVIEWS: usize = 16;

/// `preview`: the fit `hyprcut.music.fit {"to": "seconds", "seconds"}` would store, planned by the
/// same code from the clip's stored settings (marks, ending, tempo, choice, moved joints) and its
/// sliders. Read-only, never reads the drive.
fn preview(s: &mut Session, p: &Value) -> Result<Value> {
    let secs = f64_p(p, "seconds").filter(|x| x.is_finite() && *x > 0.0).ok_or_else(|| bad(PREVIEW, "`seconds` is the length to preview, more than 0"))?;
    let c = ctx(s, p, PREVIEW, false)?;
    let Some(a) = c.a.clone() else { return Ok(needs_analysis()) };
    let (_, it) = Frame::of(s, c.clip).map_err(|e| bad(PREVIEW, e))?;
    // as `hyprcut.music.fit` takes them: the clip's own sliders, the length as ticks
    let params = sliders(&json!({}), Remix::of(&it).as_ref());
    let length = Tick::from_seconds_f64(secs);
    let f = c.f;
    let key = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}",
        f.item.0,
        f.source_in.0,
        f.original.0,
        f.start.0,
        f.sr,
        params.segments.to_bits(),
        params.variations.to_bits(),
        length.0,
        serde_json::to_string(&c.settings).unwrap_or_default()
    );
    {
        let cache = preview_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = cache.iter().find(|e| e.1 == key && e.0.upgrade().is_some_and(|b| Arc::ptr_eq(&b, &a))) {
            return Ok(e.2.clone());
        }
    }
    let goal = crate::hyprcut_music_fit::Goal { clip: c.clip, start: f.start, length, room: None, next_cut: false };
    let v = match crate::hyprcut_music_fit::fitting(&a, &f, &goal, length, params, &c.settings) {
        Ok(planned) => {
            let plan = &planned.fit.plan;
            let target = planned.target.to_units_floor(i64::from(f.sr));
            let own = Tick::from_units(plan.xfade, i64::from(f.sr));
            // each joint's fade as storing this plan would keep it
            let fades: Vec<Tick> =
                plan.cuts().iter().map(|&(x, y)| fs::fade_of(&c.settings, f.src_secs(x), f.src_secs(y)).map_or(own, Tick::from_seconds_f64)).collect();
            let mut v = json!({
                "possible": true,
                "seconds": f.secs(plan.len()),
                "target": planned.target.seconds(),
                "pieces": f.pieces_json(plan),
                "joints": c.joints_json(&a, plan, &fades),
                "endFade": f.secs(planned.fit.end_fade),
                "lengthError": f.secs(plan.len() - target),
                "score": rules::plan_score(&a, plan),
                "choice": c.settings.choice,
            });
            v["description"] = json!(rules::choice_line(&a, &fs::sections(&a), &planned.fit, crate::hyprcut_music_fit::planned_ending(&c.settings)));
            v
        }
        Err(crate::EngineError::BadParams { msg, .. }) => json!({"possible": false, "reason": msg}),
        Err(e) => return Err(e),
    };
    let mut cache = preview_cache().lock().unwrap_or_else(|e| e.into_inner());
    cache.push(PreviewEntry(Arc::downgrade(&a), key, v.clone()));
    if cache.len() > PREVIEWS {
        cache.remove(0);
    }
    Ok(v)
}

fn bars_p(p: &Value, key: &str, cmd: &str) -> Result<i32> {
    p.get(key)
        .and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| n.abs() <= 10_000)
        .ok_or_else(|| bad(cmd, format!("`{key}` is a whole number of bars (negative = earlier)")))
}

/// The rules of the clip with `pin` in place of whatever pinned joint `joint` of `plan`.
fn pinned_rules(c: &Ctx, plan: &Plan, joint: usize, pin: Pin) -> rules::Rules {
    let (from, to) = plan.cuts()[joint];
    rules::with_pin(&c.f.rules(&c.settings), from, to, pin, c.f.sr)
}

fn ghost(s: &mut Session, p: &Value) -> Result<Value> {
    let c = ctx(s, p, GHOST, false)?;
    let Some(a) = c.a.clone() else { return Ok(needs_analysis()) };
    let rm = c.fitted(GHOST)?;
    let plan = c.f.plan(rm);
    let j = c.joint_index(p, &plan, GHOST)?;
    let n = bars_p(p, "bars", GHOST)?;
    let target = c.target(rm);
    let out = rules::moved_pin(&a, &plan, j, n).and_then(|pin| rules::fit(&a, target, c.params(), &pinned_rules(&c, &plan, j, pin)).map(|f| (pin, f)));
    Ok(match out {
        Ok((pin, fit)) => {
            let mut v = c.fit_json(&a, &fit, target);
            v["possible"] = json!(true);
            v["score"] = json!(rules::joint_score(&a, pin.from, pin.to));
            v["planScore"] = json!(rules::plan_score(&a, &fit.plan));
            v
        }
        Err(e) => json!({"possible": false, "reason": e.0}),
    })
}

fn matches(s: &mut Session, p: &Value) -> Result<Value> {
    let c = ctx(s, p, MATCH, false)?;
    let Some(a) = c.a.clone() else { return Ok(needs_analysis()) };
    let rm = c.fitted(MATCH)?;
    let plan = c.f.plan(rm);
    let j = c.joint_index(p, &plan, MATCH)?;
    let v = rules::match_scores(&a, &plan, j, &c.f.rules(&c.settings)).map_err(|e| bad(MATCH, e.0))?;
    Ok(Value::Array(v.into_iter().map(|(k, score, possible)| json!({"beats": k, "score": score, "possible": possible})).collect()))
}

fn joint(s: &mut Session, p: &Value) -> Result<Value> {
    let kinds = ["moveBars", "source", "next", "fade"];
    let given: Vec<&str> = kinds.iter().copied().filter(|k| p.get(*k).is_some()).collect();
    if given.len() != 1 {
        return Err(bad(JOINT, "say one of `moveBars` (bars), `source` (seconds in the music), `next` (true) or `fade` (seconds)"));
    }
    if given[0] == "fade" {
        return joint_fade(s, p);
    }
    let c = ctx(s, p, JOINT, true)?;
    let a = c.a.clone().ok_or_else(|| bad(JOINT, "the music is not analysed"))?;
    let rm = c.fitted(JOINT)?;
    let plan = c.f.plan(rm);
    let j = c.joint_index(p, &plan, JOINT)?;
    let target = c.target(rm);
    let params = c.params();
    let r = c.f.rules(&c.settings);
    let (pin, fit) = match given[0] {
        "next" => {
            if p.get("next") != Some(&json!(true)) {
                return Err(bad(JOINT, "`next` is true"));
            }
            rules::next_best(&a, target, params, &r, &plan, j)
        }
        "moveBars" => {
            let n = bars_p(p, "moveBars", JOINT)?;
            rules::moved_pin(&a, &plan, j, n).and_then(|pin| rules::fit(&a, target, params, &pinned_rules(&c, &plan, j, pin)).map(|f| (pin, f)))
        }
        _ => {
            let src = f64_p(p, "source").filter(|x| x.is_finite()).ok_or_else(|| bad(JOINT, "`source` is seconds in the music"))?;
            rules::landing_pin(&a, &plan, j, c.f.src(src)).and_then(|pin| rules::fit(&a, target, params, &pinned_rules(&c, &plan, j, pin)).map(|f| (pin, f)))
        }
    }
    .map_err(|e| bad(JOINT, e.0))?;
    // the joint stays where it was put: replace any pin it had, the choice starts over from the best
    let (from, to) = plan.cuts()[j];
    let (from_s, to_s) = (c.f.src_secs(from), c.f.src_secs(to));
    let mut settings = c.settings.clone();
    settings.pinned.retain(|m| !(same(m.from, from_s) && same(m.to, to_s)));
    settings.pinned.push(c.f.pin_mark(pin));
    settings.choice = 0;
    // the moved joint keeps its fade
    if let Some(fd) = fs::fade_of(&c.settings, from_s, to_s) {
        settings.fades.push(JointFade { from: c.f.src_secs(pin.from), to: c.f.src_secs(pin.to), fade: fd });
    }
    let planned = Planned { fit, target: rm.target, params };
    fs::apply(s, "Move Music Joint", c.clip, &c.f, &planned, &settings)?;
    let _ = fs::choices(&a, target, params, &c.f.rules(&settings));
    let mut v = crate::remix::report(s, c.clip, Some(&a));
    let (_, it) = Frame::of(s, c.clip).map_err(|e| bad(JOINT, e))?;
    let fades = filmcraft_render::hyprcut_fit::fades(&it).0;
    v["joints"] = c.joints_json(&a, &planned.fit.plan, &fades);
    v["joint"] = json!(rules::joints(&a, &planned.fit.plan).iter().position(|x| x.out == pin.out || (x.from == pin.from && x.to == pin.to)));
    Ok(v)
}

/// `fade`: set one joint's crossfade (no re-plan, no analysis).
fn joint_fade(s: &mut Session, p: &Value) -> Result<Value> {
    let c = ctx(s, p, JOINT, false)?;
    let rm = c.fitted(JOINT)?;
    let plan = c.f.plan(rm);
    let j = c.joint_index(p, &plan, JOINT)?;
    let secs = f64_p(p, "fade").filter(|x| x.is_finite() && *x >= 0.0 && *x <= MAX_FADE_SECONDS);
    let secs = secs.ok_or_else(|| bad(JOINT, format!("`fade` is seconds, 0 to {MAX_FADE_SECONDS}")))?;
    let fade = c.f.samples(secs);
    let (a_len, b_len) = (plan.pieces[j].len, plan.pieces[j + 1].len);
    if fade > a_len.min(b_len) {
        return Err(bad(JOINT, format!("a {secs:.2} s fade is longer than the music on one side of the joint ({:.2} s)", c.f.secs(a_len.min(b_len)))));
    }
    let (from, to) = plan.cuts()[j];
    let (from_s, to_s) = (c.f.src_secs(from), c.f.src_secs(to));
    let mut settings = c.settings.clone();
    settings.fades.retain(|x| !(same(x.from, from_s) && same(x.to, to_s)));
    settings.fades.push(JointFade { from: from_s, to: to_s, fade: secs });
    let end_fade = c.fades.1.to_units_floor(i64::from(c.f.sr));
    let planned = Planned { fit: Fit { plan: plan.clone(), end_fade }, target: rm.target, params: c.params() };
    // the stored plan, re-stored: only the fades change
    fs::apply(s, "Joint Fade", c.clip, &c.f, &planned, &settings)?;
    let (_, it) = Frame::of(s, c.clip).map_err(|e| bad(JOINT, e))?;
    let fades = filmcraft_render::hyprcut_fit::fades(&it).0;
    let per: Vec<f64> = (0..plan.pieces.len() - 1).map(|k| fades.get(k).map_or(c.f.secs(plan.xfade), |t| t.seconds())).collect();
    Ok(json!({"clip": c.clip.0, "joint": j, "fade": secs, "fades": per}))
}

#[cfg(test)]
#[path = "hyprcut_music_fit_query_tests.rs"]
mod tests;
