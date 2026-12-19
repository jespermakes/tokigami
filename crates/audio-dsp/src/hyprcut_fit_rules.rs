//! Hyprcut: Fit music with marks (Jesper Makes fork, wave 2, 16 Dec 2026). The planner of
//! [`crate::hyprcut_fit_plan`] bent around what the editor asks for:
//!
//! | mark | what the plan does |
//! |---|---|
//! | keep `[s, e]` | no joint leaves or lands inside it, and none jumps forwards over it: it plays whole |
//! | skip `[s, e]` | it never plays: a joint jumps over it (at the start or end of the track the music starts after it or ends before it) |
//! | hit `source -> out` | the source moment plays at that output moment, within a beat |
//! | pin `from -> to at out` | a joint the editor placed: it stays, the rest re-plans around it |
//! | ending fade `f` | the music plays on to a downbeat and fades out over about `f` (instead of its own ending) |
//!
//! ```text
//! anchors:  hits and pins, in output order, split the track into stretches: from the start (or
//!           the end of a skip at the start) to the first anchor, from there to the next ... to
//!           the end. A hit's stretches meet inside one piece; a pin's meet at its joint.
//! skips:    inside a stretch a skip is a forced joint from a beat before it to a beat after it,
//!           the pair of the two bars around its edges that scores best (whole bars first); the
//!           stretch's length is shared out over the parts around it by their length
//! stretch:  planned by our planner on its own (`hyprcut_fit_plan::plan_span`), joints landing
//!           inside it only; a stretch within half a beat of its length plays straight
//! errors:   each stretch aims at the next anchor's output time, so errors never add up: a hit
//!           or pin lands within a beat, the end within a beat of the target
//! fade:     no joints when the music has enough source left: play straight on, the fade starts
//!           on the downbeat nearest to `f` before the end and ends with the clip (its length
//!           may differ from `f` by half a bar); otherwise end the source `f` after a downbeat
//!           and plan joints to the length
//! ```
//!
//! Without any mark the plan is exactly [`crate::remix::plan`]'s. [`choices`] gives really
//! different fits of the same length and marks (other sections heard, or another number of
//! joints), each with a line naming the sections it plays ([`crate::hyprcut_fit_music::sections`])
//! and its joints. [`match_scores`],
//! [`moved_pin`], [`landing_pin`] and [`next_best`] serve the editor's joint handling. All
//! positions are samples of the analysed signal; everything is deterministic.

use crate::hyprcut_fit_music::{self as music, Section};
use crate::hyprcut_fit_plan::{self as fp, Span};
use crate::remix::{self, Analysis, MIN_PIECE_BEATS, Params, Piece, Plan, RemixError, XFADE_S};

/// How the fitted music ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ending {
    /// The track's own ending (the last piece runs to the end of the source).
    #[default]
    Own,
    /// Ends on a downbeat with a fade-out of about this many samples.
    Fade(i64),
}

/// A source moment that must play at an output moment (samples from the start of the fit).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub src: i64,
    pub out: i64,
}

/// A joint the editor placed: leave the source at `from`, continue at `to`, at output `out`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pin {
    pub from: i64,
    pub to: i64,
    pub out: i64,
}

/// The marks a fit must respect (source stretches `[start, end)` in samples).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    pub keep: Vec<(i64, i64)>,
    pub skip: Vec<(i64, i64)>,
    pub hits: Vec<Hit>,
    pub pins: Vec<Pin>,
    pub ending: Ending,
}

impl Rules {
    pub fn is_empty(&self) -> bool {
        self.keep.is_empty() && self.skip.is_empty() && self.hits.is_empty() && self.pins.is_empty() && self.ending == Ending::Own
    }
}

/// A fitted plan and the fade-out at its end (output samples, 0 for none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fit {
    pub plan: Plan,
    pub end_fade: i64,
}

/// Why the music cannot be fitted this way, in plain words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FitError(pub String);

impl std::fmt::Display for FitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for FitError {}

impl From<RemixError> for FitError {
    fn from(e: RemixError) -> Self {
        FitError(e.to_string())
    }
}

fn no(msg: impl Into<String>) -> FitError {
    FitError(msg.into())
}

/// `m:ss.s` of `samples` at `sr`.
pub fn clock(samples: i64, sr: u32) -> String {
    let t = samples.max(0) as f64 / f64::from(sr.max(1));
    let m = (t / 60.0).floor();
    format!("{}:{:04.1}", m as i64, t - 60.0 * m)
}

/// Most marks of each kind a fit takes.
pub const MAX_MARKS: usize = 64;

/// Plan `a` to `target` samples with `rules`.
pub fn fit(a: &Analysis, target: i64, params: Params, rules: &Rules) -> Result<Fit, FitError> {
    fit_with(a, target, params, rules, 1.0)
}

fn fit_with(a: &Analysis, target: i64, params: Params, rules: &Rules, bias: f64) -> Result<Fit, FitError> {
    if rules.is_empty() && bias == 1.0 {
        return Ok(Fit { plan: remix::plan(a, target, params)?, end_fade: 0 });
    }
    Ctx::new(a, params, bias, rules)?.run(target, rules)
}

/// A stretch boundary a mark sets: the source position the stretch before it ends at, the one the
/// stretch after it starts at, and the output position they meet at.
struct Anchor {
    src_in: i64,
    src_out: i64,
    out: i64,
    what: String,
}

struct Ctx<'a> {
    a: &'a Analysis,
    params: Params,
    bias: f64,
    keep: Vec<(i64, i64)>,
    skip: Vec<(i64, i64)>,
    period: f64,
    half: i64,
    min_piece: i64,
    bar: usize,
}

/// Sorted, clamped to `[0, len]`, empty ones dropped, overlapping ones merged.
fn normalise(r: &[(i64, i64)], len: i64) -> Vec<(i64, i64)> {
    let mut v: Vec<(i64, i64)> = r.iter().map(|&(s, e)| (s.clamp(0, len), e.clamp(0, len))).filter(|(s, e)| e > s).collect();
    v.sort_unstable();
    let mut out: Vec<(i64, i64)> = Vec::with_capacity(v.len());
    for (s, e) in v {
        match out.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out
}

impl<'a> Ctx<'a> {
    fn new(a: &'a Analysis, params: Params, bias: f64, rules: &Rules) -> Result<Ctx<'a>, FitError> {
        if !fp::usable(a) {
            return Err(no("this music has no bars to fit with marks: fit it again"));
        }
        if rules.keep.len() > MAX_MARKS || rules.skip.len() > MAX_MARKS || rules.hits.len() > MAX_MARKS || rules.pins.len() > MAX_MARKS {
            return Err(no(format!("too many marks: at most {MAX_MARKS} of each kind")));
        }
        let period = a.period;
        let keep = normalise(&rules.keep, a.len);
        let skip = normalise(&rules.skip, a.len);
        let sr = a.sample_rate;
        for &(ks, ke) in &keep {
            if let Some(&(ss, se)) = skip.iter().find(|&&(ss, se)| ss < ke && se > ks) {
                return Err(no(format!(
                    "the kept stretch {} to {} overlaps the skipped stretch {} to {}: a stretch cannot be both",
                    clock(ks, sr),
                    clock(ke, sr),
                    clock(ss, sr),
                    clock(se, sr)
                )));
            }
        }
        Ok(Ctx {
            a,
            params,
            bias,
            keep,
            skip,
            period,
            half: ((period / 2.0) as i64).max(1),
            min_piece: (MIN_PIECE_BEATS as f64 * period) as i64,
            bar: a.fit.bar_beats,
        })
    }

    fn sr(&self) -> u32 {
        self.a.sample_rate
    }

    fn in_skip(&self, x: i64) -> bool {
        self.skip.iter().any(|&(s, e)| s < x && x < e)
    }

    fn run(&self, target: i64, rules: &Rules) -> Result<Fit, FitError> {
        let a = self.a;
        let b = &a.beats;
        let len = a.len;
        let sr = self.sr();
        if target <= 0 {
            return Err(no("the length must be more than 0 seconds"));
        }
        if target < 2 * self.min_piece {
            return Err(RemixError::TargetTooShort.into());
        }
        // where the music may start and end: after a skip at the start, before one at the end
        let start = match self.skip.first() {
            Some(&(s, e)) if s <= self.half => {
                *b.iter().find(|&&x| x >= e).ok_or_else(|| no("the skipped stretch runs to the end: nothing is left to play"))?
            }
            _ => 0,
        };
        let end = match self.skip.last() {
            Some(&(s, e)) if e >= len - self.half => {
                *b.iter().rev().find(|&&x| x <= s).ok_or_else(|| no("the skipped stretch runs from the start: nothing is left to play"))?
            }
            _ => len,
        };
        if end - start < 2 * self.min_piece {
            return Err(no("too little music is left outside the skipped stretches"));
        }
        let anchors = self.anchors(target, rules, start, end)?;
        let mut pieces: Vec<Piece> = Vec::new();
        let (mut src, mut out) = (start, 0i64);
        for an in &anchors {
            let p = self.chunk(src, an.src_in, an.out - out, &an.what)?;
            out += p.iter().map(|p| p.len).sum::<i64>();
            pieces.extend(p);
            if (out - an.out).abs() as f64 > self.period {
                return Err(no(format!("{} cannot land within a beat of its place in the film", an.what)));
            }
            src = an.src_out;
        }
        let (p, end_fade) = self.last(src, end, target - out, rules.ending)?;
        pieces.extend(p);
        // a hit's two stretches meet inside one piece
        let mut merged: Vec<Piece> = Vec::with_capacity(pieces.len());
        for p in pieces {
            match merged.last_mut() {
                Some(l) if l.src + l.len == p.src => l.len += p.len,
                _ if p.len == 0 => {}
                _ => merged.push(p),
            }
        }
        let xfade = (XFADE_S * f64::from(sr)).round() as i64;
        let plan = Plan { pieces: merged, xfade };
        if (plan.len() - target).abs() as f64 > self.period {
            return Err(no(format!("these marks cannot make the music {} long (it comes out {})", clock(target, sr), clock(plan.len(), sr))));
        }
        if !plan.is_playable() {
            return Err(no("these marks leave a piece too short to play"));
        }
        Ok(Fit { end_fade: end_fade.clamp(0, plan.len()), plan })
    }

    /// Hits and pins in output order, checked.
    fn anchors(&self, target: i64, rules: &Rules, start: i64, end: i64) -> Result<Vec<Anchor>, FitError> {
        let sr = self.sr();
        let mut v: Vec<Anchor> = Vec::new();
        for h in &rules.hits {
            let what = format!("the hit point at {} of the music", clock(h.src, sr));
            if h.src < start || h.src > end {
                return Err(no(format!("{what} is outside the music that plays")));
            }
            if self.in_skip(h.src) {
                return Err(no(format!("{what} is in a skipped stretch")));
            }
            if h.out < 0 || h.out > target {
                return Err(no(format!("{what} lands outside the fitted music ({} long)", clock(target, sr))));
            }
            v.push(Anchor { src_in: h.src, src_out: h.src, out: h.out, what });
        }
        for p in &rules.pins {
            let what = format!("the joint at {} of the fit", clock(p.out, sr));
            if p.from < start || p.from > end || p.to < start || p.to >= end {
                return Err(no(format!("{what} jumps outside the music that plays")));
            }
            if self.in_skip(p.from) || self.in_skip(p.to) {
                return Err(no(format!("{what} leaves or lands in a skipped stretch")));
            }
            if fp::cuts_keep(&self.keep, p.from, p.to) {
                return Err(no(format!("{what} would cut a kept stretch")));
            }
            if p.out <= 0 || p.out >= target {
                return Err(no(format!("{what} is outside the fitted music ({} long)", clock(target, sr))));
            }
            v.push(Anchor { src_in: p.from, src_out: p.to, out: p.out, what });
        }
        v.sort_by_key(|x| (x.out, x.src_in));
        for w in v.windows(2) {
            if (w[1].out - w[0].out) < self.half {
                return Err(no(format!("{} and {} land on the same moment of the film", w[0].what, w[1].what)));
            }
        }
        Ok(v)
    }

    /// The pieces from source `a0` to `z0` in `d` output samples, jumping over the skips inside.
    fn chunk(&self, a0: i64, z0: i64, d: i64, what: &str) -> Result<Vec<Piece>, FitError> {
        let sr = self.sr();
        if z0 <= a0 {
            return Err(no(format!("{what} comes before an earlier mark in the music: the marks must follow the music's order")));
        }
        if d <= 0 {
            return Err(no(format!("{what} leaves no room for the music before it")));
        }
        let mut parts: Vec<(i64, i64)> = Vec::new();
        let mut cur = a0;
        for &(s, e) in self.skip.iter().filter(|&&(s, e)| s < z0 && e > a0) {
            let (i, j) = self.skip_joint(cur, s, e, z0)?;
            parts.push((cur, i));
            cur = j;
        }
        parts.push((cur, z0));
        let nat: Vec<i64> = parts.iter().map(|(x, y)| y - x).collect();
        if nat.iter().any(|&n| n <= 0) {
            return Err(no(format!("the music around a skipped stretch before {what} is too short")));
        }
        // share the change out over the parts that have room for a joint, by their length
        let delta = d - nat.iter().sum::<i64>();
        let room: Vec<bool> = nat.iter().map(|&n| n >= 2 * self.min_piece).collect();
        let room_len: i64 = nat.iter().zip(&room).filter(|(_, r)| **r).map(|(n, _)| n).sum();
        if room_len == 0 && delta.abs() > self.half {
            return Err(no(format!("the music up to {what} is too short to fit between the marks")));
        }
        let mut targets: Vec<i64> = nat.clone();
        if room_len > 0 {
            let mut given = 0i64;
            let last = room.iter().rposition(|r| *r).unwrap_or(0);
            for k in 0..parts.len() {
                if room[k] && k != last {
                    let share = (delta as i128 * nat[k] as i128 / room_len as i128) as i64;
                    targets[k] += share;
                    given += share;
                }
            }
            targets[last] += delta - given;
        }
        // a part without room plays straight; the others make up what the earlier parts missed
        let (mut pieces, mut out, mut want) = (Vec::new(), 0i64, 0i64);
        for (k, &(x, y)) in parts.iter().enumerate() {
            want += targets[k];
            let d = if room[k] { want - out } else { nat[k] };
            let p = self.part(x, y, d, sr).map_err(|e| no(format!("{what} cannot be reached: {e}")))?;
            out += p.iter().map(|p| p.len).sum::<i64>();
            pieces.extend(p);
        }
        Ok(pieces)
    }

    /// One stretch without skips: straight when it is within half a beat of `d`, else planned.
    fn part(&self, x: i64, y: i64, d: i64, sr: u32) -> Result<Vec<Piece>, FitError> {
        if (d - (y - x)).abs() <= self.half {
            return Ok(vec![Piece { src: x, len: y - x }]);
        }
        let between = || format!("the music from {} to {}", clock(x, sr), clock(y, sr));
        if d < 2 * self.min_piece || y - x < 2 * self.min_piece {
            return Err(no(format!("{} is too short to cut to {} between the marks", between(), clock(d.max(0), sr))));
        }
        fp::plan_span(self.a, Span { start: x, end: y, target: d }, self.params, &self.keep, self.bias)
            .map_err(|_| no(format!("{} cannot be cut to {} without cutting a kept stretch", between(), clock(d, sr))))
    }

    /// The forced joint over the skip `[s, e)`: from a beat in the two bars before `s` (after
    /// `cur`) to a beat in the two bars after `e` (before `z0`), whole bars first, then the best match.
    fn skip_joint(&self, cur: i64, s: i64, e: i64, z0: i64) -> Result<(i64, i64), FitError> {
        let b = &self.a.beats;
        let reach = 2 * self.bar;
        let p = self.period as i64;
        let before: Vec<usize> = (0..b.len()).filter(|&i| b[i] <= s && b[i] >= cur + p).collect();
        let after: Vec<usize> = (0..b.len()).filter(|&j| b[j] >= e && b[j] + p <= z0).collect();
        let before = &before[before.len().saturating_sub(reach)..];
        let after = &after[..after.len().min(reach)];
        let mut best: Option<(f32, usize, usize)> = None;
        for &i in before {
            for &j in after {
                if fp::cuts_keep(&self.keep, b[i], b[j]) {
                    continue;
                }
                // hug the skip: a small cost per beat of music dropped beside it
                let off = (before.len() - 1 - before.iter().position(|&x| x == i).unwrap_or(0)) + after.iter().position(|&x| x == j).unwrap_or(0);
                let q = fp::quality(self.a, i, j) - 0.02 * off as f32;
                if best.is_none_or(|(bq, bi, bj)| q > bq || (q == bq && (i, j) < (bi, bj))) {
                    best = Some((q, i, j));
                }
            }
        }
        let sr = self.sr();
        best.map(|(_, i, j)| (b[i], b[j])).ok_or_else(|| no(format!("the music cannot jump over the skipped stretch {} to {}", clock(s, sr), clock(e, sr))))
    }

    /// The last stretch, from `src` (output `d` to go) to the end the ending asks for.
    fn last(&self, src: i64, end: i64, d: i64, ending: Ending) -> Result<(Vec<Piece>, i64), FitError> {
        let sr = self.sr();
        let f = match ending {
            Ending::Own => return Ok((self.chunk(src, end, d, "the end")?, 0)),
            Ending::Fade(f) => f.max(0),
        };
        if d <= 0 {
            return Err(no("the marks leave no room for the end of the music"));
        }
        let keep_end = self.keep.iter().filter(|k| k.1 > src).map(|k| k.1).max().unwrap_or(src);
        let lo = (src + self.min_piece).max(keep_end);
        let downs: Vec<i64> = music::bars(self.a).into_iter().filter(|&x| x >= lo && x < end).collect();
        // where the fade would start if the music played straight on, past the skips
        let skipped = |to: i64| self.skip.iter().map(|&(s, e)| (e.min(to) - s.max(src)).max(0)).sum::<i64>();
        let mut want = src + d - f;
        for _ in 0..3 {
            want = src + d - f + skipped(want);
        }
        let nearest = |xs: &mut dyn Iterator<Item = i64>| xs.min_by_key(|&x| ((x - want).abs(), x));
        // play straight on and fade, when the source has the music and nothing to skip
        if src + d <= end && !self.skip.iter().any(|&(s, e)| s < src + d && e > src) {
            let cap = src + d - f / 4;
            if let Some(db) = nearest(&mut downs.iter().copied().filter(|&x| x <= cap)) {
                let bar_len = self.period * self.bar as f64;
                if ((db - want).abs() as f64) <= bar_len / 2.0 + self.period {
                    return Ok((vec![Piece { src, len: d }], src + d - db));
                }
            }
        }
        // end the source `f` after a downbeat and plan the length
        let db = nearest(&mut downs.iter().copied().filter(|&x| x + f <= end))
            .ok_or_else(|| no(format!("a {} fade is longer than the music left after {}", clock(f, sr), clock(lo, sr))))?;
        let p = self.chunk(src, db + f, d, "the fade ending")?;
        let tail = p.last().map_or(0, |p| p.len);
        Ok((p, f.min(tail)))
    }
}

// ------------------------------------------------------------------------------------- choices

/// One way to fit the music: the fit, a line saying what it plays, and how good its joints are
/// (0 to 1, the mean of [`joint_score`]; 1 without joints).
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub fit: Fit,
    pub description: String,
    pub score: f32,
}

/// Bias of the evenly spaced joints tried for the choices (1 is the best fit's): joints earlier
/// and later.
const BIASES: [f64; 3] = [1.0, 0.6, 1.5];

/// A choice shares at most this part of its music with every other choice, when the track allows.
const CHOICE_SAME: f64 = 0.75;

/// How far below the best fit's score a choice may be before the choices look elsewhere first.
const CHOICE_FLOOR: f32 = 0.3;

/// Up to `n` really different fits of the same length and marks, the best fit (exactly [`fit`])
/// first. Different means most of its music is music no other choice plays ([`CHOICE_SAME`]);
/// when the track has nothing more to offer, the least shared fits that still read differently.
/// Two fits that only move a joint are one choice, and the better one stays. Each line says what
/// plays and how many joints ([`choice_line`]), so no two read the same.
///
/// The others come from fits that keep one more section of the track whole (so another part of
/// the music plays), then from fits with joints fewer, more, earlier or later. Better scores come
/// first; one far below the best is offered only when nothing near it is different. Fails only
/// when the best fit fails.
pub fn choices(a: &Analysis, target: i64, params: Params, rules: &Rules, n: usize) -> Result<Vec<Choice>, FitError> {
    let secs = music::sections(a);
    let base = fit(a, target, params, rules)?;
    let mk = |f: Fit| {
        let description = choice_line(a, &secs, &f, rules.ending);
        let score = plan_score(a, &f.plan);
        Choice { fit: f, description, score }
    };
    let first = mk(base);
    if n <= 1 {
        return Ok(vec![first]);
    }
    let mut pool: Vec<Choice> = Vec::new();
    let add = |f: Fit, pool: &mut Vec<Choice>| {
        if f.plan != first.fit.plan && pool.iter().all(|o| o.fit.plan != f.plan) {
            pool.push(mk(f));
        }
    };
    // another section kept whole: another part of the music is heard
    let last = secs.len().saturating_sub(1);
    for (k, sec) in secs.iter().enumerate() {
        if k == 0 || k == last || rules.skip.iter().any(|&(s, e)| s < sec.end && e > sec.start) {
            continue;
        }
        let mut r = rules.clone();
        r.keep.push((sec.start, sec.end));
        if let Ok(f) = fit_with(a, target, params, &r, 1.0) {
            add(f, &mut pool);
        }
    }
    // joints fewer or more, earlier or later
    let s0 = params.segments.clamp(0.0, 100.0);
    let mut segs = vec![s0];
    for s in [s0 - 34.0, s0 + 34.0] {
        if (0.0..=100.0).contains(&s) {
            segs.push(s);
        }
    }
    for (k, &seg) in segs.iter().enumerate() {
        for (bi, &bias) in BIASES.iter().enumerate() {
            if k == 0 && bi == 0 {
                continue;
            }
            if let Ok(f) = fit_with(a, target, Params { segments: seg, ..params }, rules, bias) {
                add(f, &mut pool);
            }
        }
    }
    Ok(pick_choices(first, pool, n))
}

/// The choices from `first` and the other fits in `pool`: better scores first, each one heard as
/// something new (see [`choices`]). New means most of its music is not in a picked fit
/// ([`CHOICE_SAME`]) and it reads differently; failing that, it only reads differently.
fn pick_choices(first: Choice, mut pool: Vec<Choice>, n: usize) -> Vec<Choice> {
    pool.sort_by(|x, y| y.score.total_cmp(&x.score));
    let floor = first.score - CHOICE_FLOOR;
    let mut picked = vec![first];
    // other music near the best first, then other music at all, then only another reading
    for (same, near) in [(CHOICE_SAME, true), (CHOICE_SAME, false), (0.9, true), (1.0, false)] {
        for c in &pool {
            if picked.len() >= n {
                return picked;
            }
            let fresh = picked.iter().all(|p| p.description != c.description && shared(&p.fit.plan, &c.fit.plan) <= same);
            if fresh && (!near || c.score >= floor) {
                picked.push(c.clone());
            }
        }
    }
    picked
}

/// How much of `b`'s music `a` plays too, 0 to 1 (source time both play / `b`'s).
fn shared(a: &Plan, b: &Plan) -> f64 {
    let total: i64 = b.pieces.iter().map(|p| p.len.max(0)).sum();
    if total <= 0 {
        return 1.0;
    }
    let both: i64 =
        b.pieces.iter().map(|q| a.pieces.iter().map(|p| ((p.src + p.len).min(q.src + q.len) - p.src.max(q.src)).max(0)).sum::<i64>().min(q.len.max(0))).sum();
    both as f64 / total as f64
}

/// "intro, A 2:33, own ending · 2 joints": what a fit plays ([`describe`]) and its joints.
pub fn choice_line(a: &Analysis, secs: &[Section], f: &Fit, ending: Ending) -> String {
    let count = match f.plan.pieces.len().saturating_sub(1) {
        0 => "no joints".to_string(),
        1 => "1 joint".to_string(),
        j => format!("{j} joints"),
    };
    format!("{} · {count}", describe(a, secs, f, ending))
}

/// "intro, A 2:33, C, own ending": the sections the fit plays (each for at least two bars or
/// half its length), in play order, then how it ends. A name the track gives more than one
/// section carries where that one starts in the music, so fits that play different parts read
/// differently.
pub fn describe(a: &Analysis, secs: &[Section], f: &Fit, ending: Ending) -> String {
    let (bar, _) = music::bar_grid(a);
    let bar_len = (a.period * bar as f64) as i64;
    let mut heard: Vec<usize> = Vec::new();
    for p in &f.plan.pieces {
        for (k, s) in secs.iter().enumerate() {
            let over = (p.src + p.len).min(s.end) - p.src.max(s.start);
            if over > 0 && over >= (2 * bar_len).min((s.end - s.start) / 2) && heard.last() != Some(&k) {
                heard.push(k);
            }
        }
    }
    let ends_own = heard.last().is_some_and(|&k| secs[k].name == "end");
    if ending == Ending::Own && ends_own {
        heard.pop();
    }
    let mut out: Vec<String> = heard
        .iter()
        .map(|&k| {
            let s = &secs[k];
            if secs.iter().filter(|o| o.name == s.name).count() > 1 { format!("{} {}", s.name, minutes(s.start, a.sample_rate)) } else { s.name.clone() }
        })
        .collect();
    out.push(if ending == Ending::Own { "own ending".into() } else { "fade".into() });
    out.join(", ")
}

/// `m:ss` of `samples` at `sr`.
fn minutes(samples: i64, sr: u32) -> String {
    let t = (samples.max(0) as f64 / f64::from(sr.max(1))).round() as i64;
    format!("{}:{:02}", t / 60, t % 60)
}

/// Mean [`joint_score`] of the plan's joints (1 without joints).
pub fn plan_score(a: &Analysis, plan: &Plan) -> f32 {
    let cuts = plan.cuts();
    if cuts.is_empty() {
        return 1.0;
    }
    cuts.iter().map(|&(from, to)| joint_score(a, from, to)).sum::<f32>() / cuts.len() as f32
}

// ------------------------------------------------------------------------------------- joints

/// The beat nearest to source position `x`.
pub fn nearest_beat(a: &Analysis, x: i64) -> usize {
    let b = &a.beats;
    let m = b.len();
    if m == 0 {
        return 0;
    }
    let i = b.partition_point(|&v| v < x).min(m - 1);
    if i > 0 && (x - b[i - 1]).abs() <= (b[i] - x).abs() { i - 1 } else { i }
}

/// How good the joint leaving the source at `from` and continuing at `to` is, 0 to 1
/// ([`fp::quality`] at the nearest beats).
pub fn joint_score(a: &Analysis, from: i64, to: i64) -> f32 {
    fp::quality(a, nearest_beat(a, from), nearest_beat(a, to)).clamp(0.0, 1.0)
}

/// One joint of a plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Joint {
    pub index: usize,
    /// Output position.
    pub out: i64,
    /// Where it leaves and where it continues in the source.
    pub from: i64,
    pub to: i64,
    /// The jump in bars (negative = back).
    pub bars: f64,
    pub score: f32,
    /// What may be heard, in plain words.
    pub warn: Option<String>,
}

/// Level step (dB) above which a joint is flagged.
const WARN_LEVEL_DB: f32 = 6.0;
/// Score below which a joint is flagged.
const WARN_SCORE: f32 = 0.35;

/// The joints of `plan`.
pub fn joints(a: &Analysis, plan: &Plan) -> Vec<Joint> {
    let (bar, _) = music::bar_grid(a);
    let bar_len = a.period * bar as f64;
    plan.joints()
        .into_iter()
        .zip(plan.cuts())
        .enumerate()
        .map(|(index, (out, (from, to)))| {
            let (i, j) = (nearest_beat(a, from), nearest_beat(a, to));
            let score = joint_score(a, from, to);
            let mut warn = Vec::new();
            let jump = i.abs_diff(j);
            match fp::align_tier(bar, jump) {
                0 => {}
                1 => warn.push("jumps half a bar".to_string()),
                _ => warn.push(format!("jumps {jump} beats: off the bar")),
            }
            let lv = if a.fit.level_db.len() == a.beats.len() { fp::level_mismatch(a, i, j) } else { 0.0 };
            if lv > WARN_LEVEL_DB {
                warn.push(format!("level changes {lv:.0} dB"));
            }
            if score < WARN_SCORE {
                warn.push("weak match".to_string());
            }
            Joint {
                index,
                out,
                from,
                to,
                bars: if bar_len > 0.0 { (to - from) as f64 / bar_len } else { 0.0 },
                score,
                warn: if warn.is_empty() { None } else { Some(warn.join("; ")) },
            }
        })
        .collect()
}

fn joint_at(plan: &Plan, joint: usize) -> Result<(i64, i64, i64), FitError> {
    let outs = plan.joints();
    let cuts = plan.cuts();
    match (outs.get(joint), cuts.get(joint)) {
        (Some(&o), Some(&(f, t))) => Ok((o, f, t)),
        _ => Err(no(format!("the fit has no joint {joint} (it has {})", outs.len()))),
    }
}

/// Beats each side of a joint [`match_scores`] looks at.
pub const MATCH_REACH: i32 = 16;

/// For `k` in -16 ..= 16: how good the joint would be moved `k` beats along the music (leaving
/// and landing `k` beats later, so the length stays), 0 to 1, and whether that move is possible
/// (inside the music, pieces long enough, no kept or skipped stretch cut).
pub fn match_scores(a: &Analysis, plan: &Plan, joint: usize, rules: &Rules) -> Result<Vec<(i32, f32, bool)>, FitError> {
    let (_, from, to) = joint_at(plan, joint)?;
    let b = &a.beats;
    let m = b.len() as i64;
    let (i, j) = (nearest_beat(a, from) as i64, nearest_beat(a, to) as i64);
    let min_piece = (MIN_PIECE_BEATS as f64 * a.period) as i64;
    let before = plan.pieces[joint];
    let after = plan.pieces[joint + 1];
    let keep = normalise(&rules.keep, a.len);
    let skip = normalise(&rules.skip, a.len);
    Ok((-MATCH_REACH..=MATCH_REACH)
        .map(|k| {
            let (ii, jj) = (i + i64::from(k), j + i64::from(k));
            if ii < 1 || jj < 0 || ii >= m || jj >= m || ii == jj {
                return (k, 0.0, false);
            }
            let (f2, t2) = (b[ii as usize], b[jj as usize]);
            let score = fp::quality(a, ii as usize, jj as usize).clamp(0.0, 1.0);
            let ok = f2 - before.src >= min_piece
                && after.src + after.len - t2 >= min_piece
                && !fp::cuts_keep(&keep, f2, t2)
                && !skip.iter().any(|&(s, e)| (s < f2 && f2 < e) || (s < t2 && t2 < e));
            (k, score, ok)
        })
        .collect())
}

/// The pin that moves joint `joint` of `plan` by `bars` bars along the music (it leaves and
/// lands that many bars later, so the length stays; negative = earlier).
pub fn moved_pin(a: &Analysis, plan: &Plan, joint: usize, bars: i32) -> Result<Pin, FitError> {
    let (out, from, to) = joint_at(plan, joint)?;
    let (bar, _) = music::bar_grid(a);
    let b = &a.beats;
    let k = i64::from(bars) * bar as i64;
    let (i, j) = (nearest_beat(a, from) as i64 + k, nearest_beat(a, to) as i64 + k);
    let m = b.len() as i64;
    if i < 1 || j < 0 || i >= m || j >= m {
        return Err(no(format!("the joint cannot move {bars} bars: the music runs out")));
    }
    let f2 = b[i as usize];
    Ok(Pin { from: f2, to: b[j as usize], out: out + (f2 - from) })
}

/// The pin that keeps joint `joint` where it leaves and lands it at the beat nearest to `src`.
pub fn landing_pin(a: &Analysis, plan: &Plan, joint: usize, src: i64) -> Result<Pin, FitError> {
    let (out, from, _) = joint_at(plan, joint)?;
    let to = a.beats[nearest_beat(a, src)];
    if to == from {
        return Err(no("the joint cannot land where it leaves"));
    }
    Ok(Pin { from, to, out })
}

/// `rules` with `pin` in place of any pin on the joint that left at `from` and landed at `to`.
pub fn with_pin(rules: &Rules, from: i64, to: i64, pin: Pin, sample_rate: u32) -> Rules {
    let tol = i64::from(sample_rate / 500).max(1);
    let mut r = rules.clone();
    r.pins.retain(|p| (p.from - from).abs() > tol || (p.to - to).abs() > tol);
    r.pins.push(pin);
    r
}

/// Joint `joint` swapped for the next-best match: of the joints leaving within a bar of it and
/// landing within two bars of where it lands (the same way), the best that scores below it (the
/// best of all when it is the worst), as a pin, and the fit that pins it. Candidates the rest of
/// the plan cannot be fitted around are passed over.
pub fn next_best(a: &Analysis, target: i64, params: Params, rules: &Rules, plan: &Plan, joint: usize) -> Result<(Pin, Fit), FitError> {
    let (out, from, to) = joint_at(plan, joint)?;
    let b = &a.beats;
    let m = b.len();
    let (bar, _) = music::bar_grid(a);
    let (i, j) = (nearest_beat(a, from), nearest_beat(a, to));
    let forward = j > i;
    let mut cand: Vec<(f32, usize, usize, usize)> = Vec::new();
    for ii in i.saturating_sub(bar).max(1)..=(i + bar).min(m - 1) {
        for jj in j.saturating_sub(2 * bar)..=(j + 2 * bar).min(m - 1) {
            if ii == jj || (jj > ii) != forward {
                continue;
            }
            cand.push((fp::quality(a, ii, jj), ii.abs_diff(i) + jj.abs_diff(j), ii, jj));
        }
    }
    cand.sort_by(|x, y| y.0.total_cmp(&x.0).then(x.1.cmp(&y.1)).then((x.2, x.3).cmp(&(y.2, y.3))));
    let here = cand.iter().position(|c| c.2 == i && c.3 == j).unwrap_or(0);
    let order = cand[here + 1..].iter().chain(cand[..here].iter());
    for &(_, _, ii, jj) in order.take(32) {
        let pin = Pin { from: b[ii], to: b[jj], out: out + (b[ii] - from) };
        if pin.out <= 0 || pin.out >= target {
            continue;
        }
        if let Ok(f) = fit(a, target, params, &with_pin(rules, from, to, pin, a.sample_rate)) {
            return Ok((pin, f));
        }
    }
    Err(no("no other match for this joint fits the rest of the music"))
}
