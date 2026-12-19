//! Hyprcut: what Fit music adds to a fitted clip's stored state (Jesper Makes fork, wave 2,
//! 16 Dec 2026), and its playback with a fade per joint and a fade-out at the end.
//!
//! The stock remix state is a hidden effect instance ([`crate::remix::EFFECT`]) with the plan in
//! its parameters. Fit music keeps its own state in three more parameters of that same instance:
//!
//! | param | value |
//! |---|---|
//! | [`FADES`] | text `t0,t1,...`: the crossfade at each joint (ticks); absent = the plan's own crossfade at every joint |
//! | [`END_FADE`] | the fade-out at the end of the clip (ticks, as a float); absent = none |
//! | [`SETTINGS`] | the editor's fit settings (JSON text, read and written by the engine) |
//!
//! They live and die with the plan: undo, save, copy and paste carry them with it, Revert drops
//! them with it, and a stock re-plan (`clip.remix`, Remix Properties) rebuilds the instance
//! without them, which is right because its joints are new. Old files have none of them and
//! play exactly as before. One hook: `remix::read` renders through [`render`].

use filmcraft_audio_dsp::hyprcut_fit_render::render_faded;
use filmcraft_audio_dsp::remix::{self as dsp};
use filmcraft_project::{EffectInstance, Param, ParamValue, TrackItem};
use filmcraft_time::Tick;

use crate::remix::EFFECT;

/// Crossfade per joint (text, ticks).
pub const FADES: &str = "hyprcut.fades";
/// Fade-out at the end (float, ticks).
pub const END_FADE: &str = "hyprcut.endFade";
/// The fit settings (JSON text).
pub const SETTINGS: &str = "hyprcut.fit";
/// Most joints a stored fade list may name (as many as a plan may have pieces).
const MAX_FADES: usize = dsp::MAX_PIECES;

fn instance(item: &TrackItem) -> Option<&EffectInstance> {
    item.effects.iter().find(|e| e.effect == EFFECT)
}

fn instance_mut(item: &mut TrackItem) -> Option<&mut EffectInstance> {
    item.effects.iter_mut().find(|e| e.effect == EFFECT)
}

/// The stored crossfade of each joint and the fade-out at the end (empty and zero when the clip
/// has none, or what is stored is damaged).
pub fn fades(item: &TrackItem) -> (Vec<Tick>, Tick) {
    let Some(e) = instance(item) else { return (Vec::new(), Tick::ZERO) };
    let list = match e.param(FADES).map(|p| &p.value) {
        Some(ParamValue::Text(s)) if !s.is_empty() => {
            let v: Option<Vec<Tick>> = s.split(',').take(MAX_FADES + 1).map(|x| x.trim().parse::<i64>().ok().filter(|t| *t >= 0).map(Tick)).collect();
            v.filter(|v| v.len() <= MAX_FADES).unwrap_or_default()
        }
        _ => Vec::new(),
    };
    let end = e
        .param(END_FADE)
        .and_then(|p| p.value.as_f64())
        .filter(|v| v.is_finite() && *v > 0.0 && *v < Tick::MAX.0 as f64)
        .map_or(Tick::ZERO, |v| Tick(v as i64));
    (list, end)
}

/// Store the crossfade of each joint (empty = the plan's own everywhere) and the end fade-out on
/// the clip's remix state. Nothing happens on a clip without one.
pub fn set_fades(item: &mut TrackItem, joints: &[Tick], end: Tick) {
    let Some(e) = instance_mut(item) else { return };
    if joints.is_empty() {
        e.params.remove(FADES);
    } else {
        let text = joints.iter().map(|t| t.0.max(0).to_string()).collect::<Vec<_>>().join(",");
        e.params.insert(FADES.to_string(), Param::new(ParamValue::Text(text)));
    }
    if end > Tick::ZERO {
        e.params.insert(END_FADE.to_string(), Param::new(ParamValue::Float(end.0 as f64)));
    } else {
        e.params.remove(END_FADE);
    }
}

/// The stored fit settings (JSON text), if any.
pub fn settings(item: &TrackItem) -> Option<String> {
    match instance(item)?.param(SETTINGS).map(|p| &p.value) {
        Some(ParamValue::Text(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

/// Store the fit settings on the clip's remix state (`None` removes them).
pub fn set_settings(item: &mut TrackItem, json: Option<String>) {
    let Some(e) = instance_mut(item) else { return };
    match json {
        Some(s) => {
            e.params.insert(SETTINGS.to_string(), Param::new(ParamValue::Text(s)));
        }
        None => {
            e.params.remove(SETTINGS);
        }
    }
}

/// The fitted clip's audio for output samples `[rel0, rel0 + n)` of `plan` (the clip's plan at
/// `sr`): with the stored fades, or the stock render when it has none.
pub(crate) fn render(
    item: &TrackItem,
    plan: &dsp::Plan,
    rel0: i64,
    n: usize,
    channels: usize,
    read: &mut dyn FnMut(i64, usize) -> Vec<Vec<f32>>,
    sr: u32,
) -> Vec<Vec<f32>> {
    let (joints, end) = fades(item);
    if joints.is_empty() && end == Tick::ZERO {
        return dsp::render(plan, rel0, n, channels, read);
    }
    let r = i64::from(sr);
    let f: Vec<i64> = joints.iter().map(|t| t.to_units_floor(r)).collect();
    render_faded(plan, &f, end.to_units_floor(r), rel0, n, channels, read)
}
