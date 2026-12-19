//! Fit music (Jesper Makes fork, 16 Dec 2026): make a music clip as long as the film needs, cut at
//! matching beats so it still sounds made that long.
//!
//! `hyprcut.music.fit` plans with our planner (`filmcraft_audio_dsp::hyprcut_fit_rules`, which
//! without marks is exactly FilmCraft's remix, command `clip.remix`) and stores the plan as the
//! stock remix state, with one-click targets:
//!
//! | `to` | the music ends |
//! |---|---|
//! | `videoEnd` | where the last video clip of the sequence ends |
//! | `range` | at Out, after its start moved to In |
//! | `gap` | where the next clip on its track starts |
//! | `seconds` | `seconds` after it starts |
//! | `marker` | at the sequence marker named `marker` (the first of that name after the music starts) |
//! | `nextCut` | at the first video cut at least a bar after the music starts |
//! | `voEnd` | where the last voice-over clip ends (a clip on a VO track or from a VO folder, as Fix the Sound decides) |
//!
//! Params `{"clip":id?, "to":..., "seconds":f64?, "marker":str?, "segments":0..100?,
//! "variations":0..100?, "keep":[[s,e]]?, "skip":[[s,e]]?, "hits":[{"source":s,"film":t}]?,
//! "ending":"own"|"fade"?, "fade":s?, "tempo":"half"|"normal"|"double"?, "choice":n?,
//! "pinned":[]?}`; `clip` defaults to the selected audio clip. The marks and choices are stored
//! with the clip ([`crate::hyprcut_music_fit_settings`]) and kept by later fits unless a call
//! changes them. Returns what `clip.remix` returns plus `to`, `choice`, `description` and
//! `endFadeSeconds`. One undo step, the move to In included. For `range` and `gap` the room is a
//! hard limit: when the plan would come out longer, the target is lowered until it fits.
//!
//! The editor's joint work is in [`crate::hyprcut_music_fit_query`]: `hyprcut.music.fit.info`,
//! `.preview`, `.ghost`, `.match` (read-only, never read the drive) and `.joint` (one undo step).
//!
//! The analysis reads the whole track from the drive. The UI warms the analysis cache on a worker
//! first ([`warm_job`], [`Warm::run`]), so the command on the UI thread finds it there and never
//! touches the drive. Without that (CLI, tests) the command reads the drive itself.
//!
//! Hooks: `commands.rs` adds [`commands`]; `remix.rs` opens `analysis_with` and `report`.

use std::sync::Arc;

use filmcraft_audio_dsp::hyprcut_fit_music as music;
use filmcraft_audio_dsp::hyprcut_fit_rules as rules;
use filmcraft_audio_dsp::remix::{Analysis, Params};
use filmcraft_project::{ClipId, ItemId, Project, TrackKind};
use filmcraft_render::remix::Remix;
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, bad, f64_p, has_seq, u64_p};
use crate::hyprcut_music_fit_settings::{self as fs, Frame, Planned, Settings};
use crate::media_pool::MediaPool;
use crate::{EngineError, Result, Services, Session};

const ID: &str = "hyprcut.music.fit";

const TARGETS: &str = "`to` is videoEnd, range, gap, seconds, marker, nextCut or voEnd";

pub(crate) fn commands() -> Vec<CommandSpec> {
    let mut v = vec![CommandSpec {
        id: ID,
        label: "Fit Music to Length",
        menu: &[],
        shortcut: None,
        params: r#"{"clip":id?,"to":"videoEnd"|"range"|"gap"|"seconds"|"marker"|"nextCut"|"voEnd","seconds":f64?,"marker":str?,"segments":0..100?,"variations":0..100?,"keep":[[s,e]]?,"skip":[[s,e]]?,"hits":[{"source":s,"film":t}]?,"ending":"own"|"fade"?,"fade":s?,"tempo":"half"|"normal"|"double"?,"choice":n?,"pinned":[]?}"#,
        enabled: has_seq,
        run: fit,
        journal: true,
        named: crate::commands::NamedKeys::NONE,
    }];
    v.extend(crate::hyprcut_music_fit_query::commands());
    v
}

/// The music clip a call works on: `clip`, or the first selected clip on a sound track. Refuses
/// clips that are not sound with media behind them.
pub fn clip_of(s: &Session, p: &Value) -> std::result::Result<ClipId, String> {
    let seq = s.active_sequence().ok_or("no sequence is open")?;
    let on_sound = |c: &ClipId| seq.find_item(*c).and_then(|(t, _)| seq.track(t)).is_some_and(|t| t.kind == TrackKind::Audio);
    let c = match u64_p(p, "clip") {
        Some(c) => ClipId(c),
        None => s.state.selection.iter().copied().find(on_sound).ok_or("select a music clip first")?,
    };
    let (t, it) = seq.find_item(c).ok_or("that clip is not in the open sequence")?;
    if seq.track(t).is_none_or(|t| t.kind != TrackKind::Audio) {
        return Err("only a clip on a sound track can be fitted".into());
    }
    let item = s.project.item(it.item).ok_or("the clip has no media")?;
    if !matches!(item.kind, filmcraft_project::ItemKind::Media(_)) || !item.has_audio() {
        return Err("the clip has no sound file behind it".into());
    }
    Ok(c)
}

/// What the music is fitted to, and the length and start that gives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Goal {
    pub clip: ClipId,
    /// Where the clip starts after the fit (moved only for `range`).
    pub start: Tick,
    /// The length asked for.
    pub length: Tick,
    /// The most the clip may be (the room up to the next clip, for `range` and `gap`).
    pub room: Option<Tick>,
    /// `nextCut`: the length is to the first cut a bar or more in, which needs the beat (the
    /// fit finds it once the music is analysed; `length` is to the first cut after the start).
    pub next_cut: bool,
}

/// The start and end of every video clip in the sequence, sorted.
fn video_cuts(seq: &filmcraft_project::Sequence) -> Vec<Tick> {
    let mut v: Vec<Tick> = seq.video_tracks.iter().flat_map(|t| t.items.iter().flat_map(|i| [i.start, i.end()])).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Where the last voice-over clip of the sequence ends, other than `except`.
fn vo_end(project: &Project, seq: &filmcraft_project::Sequence, except: ClipId) -> Option<Tick> {
    seq.all_tracks()
        .flat_map(|t| t.items.iter().filter(|i| i.id != except && crate::hyprcut_sound::kind_of(project, &t.name, i) == Some("voice-over")).map(|i| i.end()))
        .max()
}

/// Work out the goal of a call without reading any media: refuses with a plain reason.
pub fn goal(s: &Session, p: &Value) -> std::result::Result<Goal, String> {
    let c = clip_of(s, p)?;
    let seq = s.active_sequence().ok_or("no sequence is open")?;
    let (tid, it) = seq.find_item(c).ok_or("that clip is not in the open sequence")?;
    let track = seq.track(tid).ok_or("that clip is not in the open sequence")?;
    // the first other clip on the track that starts at or after `t`
    let next_after = |t: Tick| track.items.iter().filter(|i| i.id != c && i.start >= t).map(|i| i.start).min();
    let to = p.get("to").and_then(Value::as_str).unwrap_or(if p.get("seconds").is_some() { "seconds" } else { "" });
    let (start, end, room) = match to {
        "videoEnd" => {
            let end = seq.video_tracks.iter().map(|t| t.end()).max().unwrap_or(Tick::ZERO);
            if end == Tick::ZERO {
                return Err("there is no video in the sequence to fit the music to".into());
            }
            if end <= it.start {
                return Err("the music starts after the last video ends".into());
            }
            (it.start, end, None)
        }
        "range" => {
            let (Some(i), Some(o)) = (seq.mark_in, seq.mark_out) else { return Err("set an In and an Out point first".into()) };
            if o <= i {
                return Err("the Out point is not after the In point".into());
            }
            if track.items.iter().any(|x| x.id != c && x.start < o && x.end() > i) {
                return Err(format!("another clip on {} is inside the In to Out range", track.name));
            }
            let room = next_after(i).map_or(o - i, |n| (n - i).min(o - i));
            (i, o, Some(room))
        }
        "gap" => {
            let Some(n) = next_after(it.start) else { return Err(format!("no clip after the music on {}: there is no gap to fill", track.name)) };
            (it.start, n, Some(n - it.start))
        }
        "seconds" => {
            let secs = f64_p(p, "seconds").ok_or("say how many seconds long")?;
            if !secs.is_finite() || secs <= 0.0 {
                return Err("the length must be more than 0 seconds".into());
            }
            (it.start, it.start + Tick::from_seconds_f64(secs), None)
        }
        "marker" => {
            let name = p.get("marker").and_then(Value::as_str).ok_or("say which marker: `marker` is its name")?;
            let named: Vec<Tick> = {
                let exact: Vec<Tick> = seq.markers.iter().filter(|m| m.name == name).map(|m| m.start).collect();
                if exact.is_empty() { seq.markers.iter().filter(|m| m.name.eq_ignore_ascii_case(name)).map(|m| m.start).collect() } else { exact }
            };
            if named.is_empty() {
                return Err(format!("there is no marker named \"{name}\""));
            }
            let end = named.iter().copied().filter(|t| *t > it.start).min().ok_or_else(|| format!("the marker \"{name}\" is before the music starts"))?;
            (it.start, end, None)
        }
        "nextCut" => {
            let end = video_cuts(seq).into_iter().find(|t| *t > it.start).ok_or("there is no video cut after the music starts")?;
            (it.start, end, None)
        }
        "voEnd" => {
            let end = vo_end(&s.project, seq, c).ok_or("there is no voice-over in the sequence (a clip on a VO track or from a VO folder)")?;
            if end <= it.start {
                return Err("the voice-over ends before the music starts".into());
            }
            (it.start, end, None)
        }
        "" => return Err(format!("say what to fit to: {TARGETS}")),
        other => return Err(format!("cannot fit to \"{other}\": {TARGETS}")),
    };
    if end <= start {
        return Err("there is no room to fit the music into".into());
    }
    Ok(Goal { clip: c, start, length: end - start, room, next_cut: to == "nextCut" })
}

/// What a worker needs to fill the remix analysis cache for one clip. Everything in it is `Send`;
/// make it on the UI thread with [`warm_job`] (no drive access), run it anywhere with [`Warm::run`].
pub struct Warm {
    pool: Arc<MediaPool>,
    project: Arc<Project>,
    services: Arc<dyn Services>,
    item: ItemId,
    source_in: Tick,
    original: Tick,
    sample_rate: u32,
}

/// The warm-up job for clip `c` (as `crate::remix` would analyse it).
pub fn warm_job(s: &Session, c: ClipId) -> std::result::Result<Warm, String> {
    let seq = s.active_sequence().ok_or("no sequence is open")?;
    let (_, it) = seq.find_item(c).ok_or("that clip is not in the open sequence")?;
    let original = Remix::of(it).map_or(it.duration, |r| r.original);
    Ok(Warm {
        pool: s.media.clone(),
        project: s.project.clone(),
        services: s.services.clone(),
        item: it.item,
        source_in: it.source_in,
        original,
        sample_rate: seq.settings.sample_rate.max(1),
    })
}

impl Warm {
    /// Read and analyse the clip's sound (seconds on a cold drive); the result lands in the cache.
    /// Reads its own copy of the file, so playback never waits for it.
    pub fn run(&self) -> Result<()> {
        let provider = self.pool.full_res_provider(self.project.clone(), self.services.clone()).own_sources();
        crate::remix::analysis_with(&provider, self.item, self.source_in, self.original, self.sample_rate).map(|_| ())
    }
}

/// The sliders of a call: given, else the clip's own, else 50.
pub(crate) fn sliders(p: &Value, cur: Option<&Remix>) -> Params {
    let segments = f64_p(p, "segments").or(cur.map(|r| r.segments)).unwrap_or(50.0).clamp(0.0, 100.0);
    let variations = f64_p(p, "variations").or(cur.map(|r| r.variations)).unwrap_or(50.0).clamp(0.0, 100.0);
    Params { segments, variations }
}

fn fit(s: &mut Session, p: &Value) -> Result<Value> {
    let g = goal(s, p).map_err(|e| bad(ID, e))?;
    let to = p.get("to").and_then(Value::as_str).unwrap_or("seconds").to_string();
    let (_, it) = Frame::of(s, g.clip).map_err(|e| bad(ID, e))?;
    let params = sliders(p, Remix::of(&it).as_ref());
    let settings = Settings::of(&it).merged(p).map_err(|e| bad(ID, e))?;
    let (a, planned) = s.edit_group("Fit Music to Length", |s| {
        if s.active_sequence().and_then(|q| q.find_item(g.clip)).is_some_and(|(_, it)| it.start != g.start) {
            move_to(s, g.clip, g.start)?;
        }
        let (f, _) = Frame::of(s, g.clip).map_err(|e| bad(ID, e))?;
        let base = fs::read(s, &f)?;
        let a = fs::at_tempo(&base, settings.tempo()).map_err(|e| bad(ID, e))?;
        let length = if g.next_cut { next_cut(s, &g, &a)? } else { g.length };
        let planned = fitting(&a, &f, &g, length, params, &settings)?;
        fs::apply(s, "Fit Music to Length", g.clip, &f, &planned, &settings)?;
        // the editor asks for the choices next: have them ready
        let _ = fs::choices(&a, planned.target.to_units_floor(i64::from(a.sample_rate)), params, &f.rules(&settings));
        Ok((a, planned))
    })?;
    let mut r = crate::remix::report(s, g.clip, Some(&a));
    r["to"] = json!(to);
    r["choice"] = json!(settings.choice);
    r["description"] = json!(rules::describe(&a, &fs::sections(&a), &planned.fit, planned_ending(&settings)));
    r["endFadeSeconds"] = json!(Tick::from_units(planned.fit.end_fade, i64::from(a.sample_rate)).seconds());
    Ok(r)
}

pub(crate) fn planned_ending(s: &Settings) -> rules::Ending {
    if s.ending == "fade" { rules::Ending::Fade(1) } else { rules::Ending::Own }
}

/// The length to the first video cut a bar or more after the music starts.
fn next_cut(s: &Session, g: &Goal, a: &Analysis) -> Result<Tick> {
    let (bar, _) = music::bar_grid(a);
    let bar_len = Tick::from_seconds_f64(a.period * bar as f64 / f64::from(a.sample_rate.max(1)));
    let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
    video_cuts(seq)
        .into_iter()
        .find(|t| *t >= g.start + bar_len)
        .map(|t| t - g.start)
        .ok_or_else(|| bad(ID, "there is no video cut a bar or more after the music starts"))
}

/// The fit to store: the chosen plan for the goal's length, lowered while it would overrun the room.
/// `hyprcut.music.fit.preview` plans through here too, so a drag shows what its release stores.
pub(crate) fn fitting(a: &Arc<Analysis>, f: &Frame, g: &Goal, length: Tick, params: Params, settings: &Settings) -> Result<Planned> {
    let r = f.rules(settings);
    let sr = i64::from(a.sample_rate);
    let mut target = g.room.map_or(length, |room| length.min(room));
    // plans come in steps of a beat or more: lower by the overrun plus a step that doubles each try
    let mut step = Tick::from_seconds_f64(0.05);
    for _ in 0..10 {
        let fit = fs::chosen(a, target.to_units_floor(sr), params, &r, settings.choice).map_err(|e| bad(ID, format!("cannot fit: {e}")))?;
        let d = Tick::from_units(fit.plan.len(), sr);
        match g.room {
            Some(room) if d > room => {
                target = target - (d - room) - step;
                step = step + step;
                if target.0 <= 0 {
                    break;
                }
            }
            _ => return Ok(Planned { fit, target, params }),
        }
    }
    Err(bad(ID, "the music cannot be cut short enough to fit the room"))
}

/// Move clip `c` (only it, not its linked partners) to start at `at` on its track.
fn move_to(s: &mut Session, c: ClipId, at: Tick) -> Result<()> {
    s.edit_sequence("Move Music to In", move |q, _, _| {
        let (tid, it) = q.find_item_mut(c).ok_or_else(|| EngineError::Other("no such clip".into()))?;
        it.start = at;
        if let Some(t) = q.track_mut(tid) {
            t.sort();
        }
        Ok(())
    })
}

#[cfg(test)]
#[path = "hyprcut_music_fit_tests.rs"]
mod tests;
