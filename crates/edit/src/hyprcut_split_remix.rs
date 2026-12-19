//! Hyprcut: a cut through a fitted (remixed) music clip keeps the music going.
//!
//! A remixed clip plays from a plan stored in its hidden `remix` effect (format in
//! `filmcraft_render::remix`: `plan` is `xfade;src,len;src,len;…` in ticks, read from the clip's
//! own start). A split copies the effect to both halves, so the right half played the plan from
//! its first piece again: the music restarted at every cut (Jesper, 16 Dec 2026). Here the plan
//! is sliced at the cut instead: the left half keeps the pieces before it, the right half the
//! pieces after it, the piece under the cut is shared between them. Fit music's own state on the
//! same effect follows: the fade at each joint goes with its joint, the end fade-out stays on the
//! right half, the fit settings stay on both. Nothing changes for a clip without a plan.
//!
//! This crate sits below `filmcraft-audio-dsp` and `filmcraft-render`, so the plan text is
//! parsed here by hand; the format is theirs and settled (old files carry it).

use filmcraft_project::{Param, ParamValue, TrackItem};
use filmcraft_time::Tick;

const EFFECT: &str = "remix";
const PLAN: &str = "plan";
const TARGET: &str = "target";
const FADES: &str = "hyprcut.fades";
const END_FADE: &str = "hyprcut.endFade";

#[derive(Clone, Copy)]
struct Piece {
    src: i64,
    len: i64,
}

fn parse(text: &str) -> Option<(i64, Vec<Piece>)> {
    let mut it = text.split(';');
    let xfade = it.next()?.trim().parse().ok()?;
    let pieces = it
        .map(|p| {
            let (a, b) = p.split_once(',')?;
            Some(Piece { src: a.trim().parse().ok()?, len: b.trim().parse().ok()? })
        })
        .collect::<Option<Vec<_>>>()?;
    (!pieces.is_empty() && pieces.iter().all(|p| p.len > 0)).then_some((xfade, pieces))
}

fn text(xfade: i64, pieces: &[Piece]) -> String {
    let mut s = xfade.to_string();
    for p in pieces {
        s.push_str(&format!(";{},{}", p.src, p.len));
    }
    s
}

fn joint_fades(item: &TrackItem) -> Vec<i64> {
    let Some(e) = item.effects.iter().find(|e| e.effect == EFFECT) else { return Vec::new() };
    match e.param(FADES).map(|p| &p.value) {
        Some(ParamValue::Text(s)) if !s.is_empty() => s.split(',').map(|x| x.trim().parse().ok()).collect::<Option<Vec<i64>>>().unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Store one half: its pieces, the fades of its joints (each no longer than the pieces beside
/// it), its length as the target, and whether it keeps the end fade-out.
fn store(item: &mut TrackItem, xfade: i64, pieces: &[Piece], fades: Option<&[i64]>, keep_end: bool) {
    let duration = item.duration;
    let Some(e) = item.effects.iter_mut().find(|e| e.effect == EFFECT) else { return };
    // a stock plan of several pieces wants each piece at least one crossfade long
    let shortest = pieces.iter().map(|p| p.len).min().unwrap_or(0);
    let x = if pieces.len() > 1 { xfade.min(shortest) } else { xfade };
    e.params.insert(PLAN.to_string(), Param::new(ParamValue::Text(text(x, pieces))));
    e.params.insert(TARGET.to_string(), Param::new(ParamValue::Float(duration.0 as f64)));
    if let Some(f) = fades {
        if f.is_empty() {
            e.params.remove(FADES);
        } else {
            let v: Vec<String> = f.iter().enumerate().map(|(j, &t)| t.min(pieces[j].len).min(pieces[j + 1].len).max(0).to_string()).collect();
            e.params.insert(FADES.to_string(), Param::new(ParamValue::Text(v.join(","))));
        }
    }
    if !keep_end {
        e.params.remove(END_FADE);
    }
}

/// `left` was just cut `cut` after its start into `left` and `right` (both still carry the
/// whole plan). Slice the plan between them.
pub(crate) fn split(left: &mut TrackItem, right: &mut TrackItem, cut: Tick) {
    let Some(e) = left.effects.iter().find(|e| e.effect == EFFECT) else { return };
    let Some((xfade, pieces)) = (match e.param(PLAN).map(|p| &p.value) {
        Some(ParamValue::Text(s)) => parse(s),
        _ => None,
    }) else {
        return;
    };
    let c = cut.0;
    let mut acc = 0i64;
    let Some(k) = pieces.iter().position(|p| {
        let inside = c < acc + p.len;
        if !inside {
            acc += p.len;
        }
        inside
    }) else {
        return; // the cut lies past the end of the plan: nothing of it reaches the right half
    };
    let off = c - acc;
    let p = pieces[k];
    let mut l: Vec<Piece> = pieces[..k].to_vec();
    if off > 0 {
        l.push(Piece { src: p.src, len: off });
    }
    let mut r = vec![Piece { src: p.src + off, len: p.len - off }];
    r.extend_from_slice(&pieces[k + 1..]);
    // joint j sits between pieces j and j + 1; the right half starts with piece k
    let fades = joint_fades(left);
    let fades = (fades.len() + 1 == pieces.len()).then_some(fades);
    let lf = fades.as_ref().map(|f| &f[..l.len() - 1]);
    let rf = fades.as_ref().map(|f| &f[k..]);
    store(left, xfade, &l, lf, false);
    store(right, xfade, &r, rf, true);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use filmcraft_project::EffectInstance;

    use super::*;

    fn clip(plan: &str, fades: Option<&str>) -> TrackItem {
        let mut params = BTreeMap::new();
        params.insert(PLAN.to_string(), Param::new(ParamValue::Text(plan.into())));
        if let Some(f) = fades {
            params.insert(FADES.to_string(), Param::new(ParamValue::Text(f.into())));
        }
        params.insert(END_FADE.to_string(), Param::new(ParamValue::Float(50.0)));
        let mut it = bare();
        it.effects.push(EffectInstance {
            effect: EFFECT.into(),
            enabled: true,
            params,
            masks: Vec::new(),
            post_fader: false,
            essential: false,
            layer: None,
            analysis: None,
        });
        it
    }

    fn bare() -> TrackItem {
        serde_json::from_value(serde_json::json!({
            "id": 1, "item": 2, "name": "m", "label": "Violet", "start": 0, "duration": 300, "source_in": 0,
            "speed": 1.0, "enabled": true, "effects": []
        }))
        .unwrap()
    }

    fn get(it: &TrackItem, k: &str) -> Option<ParamValue> {
        it.effects[0].param(k).map(|p| p.value.clone())
    }

    fn plan(it: &TrackItem) -> (i64, Vec<(i64, i64)>) {
        let Some(ParamValue::Text(s)) = get(it, PLAN) else { panic!("no plan") };
        let (x, p) = parse(&s).unwrap();
        (x, p.iter().map(|p| (p.src, p.len)).collect())
    }

    #[test]
    fn the_right_half_carries_on_where_the_cut_is() {
        // three pieces: media 1000.. for 100, 5000.. for 100, 9000.. for 100; cut 150 in
        let mut l = clip("10;1000,100;5000,100;9000,100", Some("10,20"));
        let mut r = l.clone();
        split(&mut l, &mut r, Tick(150));
        assert_eq!(plan(&l).1, vec![(1000, 100), (5000, 50)]);
        assert_eq!(plan(&r).1, vec![(5050, 50), (9000, 100)]);
        // joint 0 stays left, joint 1 goes right; the end fade-out only on the right half
        assert_eq!(get(&l, FADES), Some(ParamValue::Text("10".into())));
        assert_eq!(get(&r, FADES), Some(ParamValue::Text("20".into())));
        assert!(get(&l, END_FADE).is_none() && get(&r, END_FADE).is_some());
    }

    #[test]
    fn a_cut_on_a_joint_and_a_sliver_keep_the_plan_playable() {
        let mut l = clip("10;1000,100;5000,100", Some("10"));
        let mut r = l.clone();
        split(&mut l, &mut r, Tick(100));
        assert_eq!(plan(&l).1, vec![(1000, 100)]);
        assert_eq!(plan(&r).1, vec![(5000, 100)]);
        assert!(get(&l, FADES).is_none() && get(&r, FADES).is_none(), "no joints left on either half");
        // a cut 4 before a joint leaves a 4-tick piece: crossfade and joint fade shrink to fit it
        let mut l = clip("10;1000,100;5000,100;9000,100", Some("10,10"));
        let mut r = l.clone();
        split(&mut l, &mut r, Tick(196));
        let (x, p) = plan(&r);
        assert!(x <= p[0].1, "crossfade {x} longer than the first piece {:?}", p[0]);
        assert_eq!(get(&r, FADES), Some(ParamValue::Text("4".into())));
    }

    #[test]
    fn a_clip_without_a_plan_is_left_alone() {
        let mut l = bare();
        let mut r = l.clone();
        split(&mut l, &mut r, Tick(10));
        assert_eq!(l, bare());
        assert_eq!(r, bare());
    }
}
