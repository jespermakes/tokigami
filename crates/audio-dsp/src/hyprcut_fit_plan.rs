//! Hyprcut: where Fit music cuts a track. Our planner on top of the stock remix analysis
//! ([`crate::remix`]); the plan format, the render and the crossfade stay the stock ones.
//!
//! The listening test of 16 Dec 2026 (`docs/hyprcut/music-fit-listening-2026-12-16.md`) measured
//! the stock planner on the 16 tracks of the music kit: only 38 % of the joints jumped a whole
//! number of bars, a few skipped or repeated a single beat, a short track stretched far played its
//! intro three times, and the level could lurch by up to 19 dB at a joint. This planner keeps the
//! stock search (evenly spaced joints, each moved within the Variations window to the best match)
//! and changes what "best" means:
//!
//! ```text
//! bar:     B beats per bar, from how the beat accents and the chord changes fold over 3 and 4
//!          beats (4 unless 3 clearly stands out), doubled to 6 or 8 when the grid is faster than
//!          130 BPM and every other beat is clearly weaker (the tracker locked on twice the felt
//!          tempo)
//! jump:    at least one bar; a shorter jump only when the length cannot be reached otherwise
//! score:   stock context similarity J(i, j)
//!          − 0.2 per 6 dB that the beat levels around the joint differ from what the source
//!            would have played (capped at 3 × 6 dB)
//!          − 0.12 for a jump of half a bar, 0.2 a quarter bar, 0.3 any other count of beats
//!          − 0.1 for a last joint that leaves the length more than half a beat off
//!          − 0.08 per earlier play of the stretch a backwards joint lands in
//!          − 0.15 for a backwards joint that lands in the first two bars
//! joints:  as many as the Segments slider asks for, but no more than there are whole bars to
//!          absorb (shortening 3.5 beats is one 4-beat jump, not a 1 and a 2); with up to 8
//!          joints each is chosen together with the best joint after it
//! stretch: the first piece plays on until the jump back lands after the first two bars (the
//!          body loops, the intro plays once)
//! ```
//!
//! **The length.** Whole-bar jumps move the length in steps of a bar, so the last joint usually
//! has to choose between the bar and the last half beat. It is never more than one beat off (as
//! the stock planner promises); it is within half a beat when a whole-bar or a good half-bar joint
//! gets there. On the kit this moved the mean length error from 0.13 s to about 0.2 s.
//!
//! An analysis without these features (one built by hand, or damaged) is planned by the stock
//! planner. Everything is deterministic.

use crate::remix::{Analysis, CONTEXT, MIN_PIECE_BEATS, Params, Piece, Plan, RemixError, XFADE_S, beat_lead, joints_for};

/// Per-beat facts the planner needs beyond the stock analysis.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Features {
    /// Level of each beat: dB of the mean square of `[beats[i], beats[i + 1])` (the last runs to
    /// the end).
    pub level_db: Vec<f32>,
    /// Onset strength at each beat (the stock onset envelope, unit standard deviation).
    pub accent: Vec<f32>,
    /// Beats per bar as the planner counts them: 3 or 4, or 6 or 8 when [`Self::double_time`].
    /// 0 when the analysis has no features.
    pub bar_beats: usize,
    /// The beat grid runs at twice the felt tempo (every other beat is an off-beat).
    pub double_time: bool,
    /// Which beat of a bar is the downbeat: beat `i` starts a bar when `i % bar_beats ==
    /// bar_phase` (the phase where the accents and the chord changes fold strongest).
    pub bar_phase: usize,
}

/// The onset envelope the beats were tracked on: values, STFT frame and hop (samples).
#[derive(Clone, Copy, Debug)]
pub struct Onsets<'a> {
    pub env: &'a [f32],
    pub frame: usize,
    pub hop: usize,
}

/// Features of the analysed music. `mono` is the analysed signal, `beats` the stock beats, `sim`
/// the stock beat self-similarity (`beats.len()²`).
pub fn features(mono: &[f32], sample_rate: u32, beats: &[i64], onsets: Onsets<'_>, sim: &[f32]) -> Features {
    let m = beats.len();
    let level_db = beat_levels(mono, beats);
    let accent = beat_accents(sample_rate, beats, onsets);
    let novelty = beat_novelty(sim, m);
    let bpm = grid_bpm(sample_rate, beats);
    let (bar_beats, double_time) = bar_of(&accent, &novelty, bpm);
    let bar_phase = downbeat_phase(&accent, &novelty, bar_beats);
    Features { level_db, accent, bar_beats, double_time, bar_phase }
}

/// Tempo of the beat grid from its median beat length.
fn grid_bpm(sample_rate: u32, beats: &[i64]) -> f64 {
    let mut d: Vec<i64> = beats.windows(2).map(|w| w[1] - w[0]).collect();
    d.sort_unstable();
    match d.get(d.len() / 2) {
        Some(&p) if p > 0 => 60.0 * f64::from(sample_rate) / p as f64,
        _ => 0.0,
    }
}

fn beat_levels(mono: &[f32], beats: &[i64]) -> Vec<f32> {
    let len = mono.len() as i64;
    (0..beats.len())
        .map(|i| {
            let s = beats[i].clamp(0, len) as usize;
            let e = beats.get(i + 1).copied().unwrap_or(len).clamp(0, len) as usize;
            let x = mono.get(s..e.max(s)).unwrap_or(&[]);
            let ms = x.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / x.len().max(1) as f64;
            (10.0 * (ms + 1e-12).log10()) as f32
        })
        .collect()
}

/// Onset strength at each beat: the strongest envelope value within two hops of the beat's frame
/// (the stock analysis puts beat `t` at `t·hop + frame − ¾·hop − lead`).
fn beat_accents(sample_rate: u32, beats: &[i64], o: Onsets<'_>) -> Vec<f32> {
    let hop = o.hop.max(1) as i64;
    let back = beat_lead(sample_rate) + 3 * hop / 4 - o.frame as i64;
    beats
        .iter()
        .map(|&b| {
            let t = (b.saturating_add(back) / hop).max(0) as usize;
            let lo = t.saturating_sub(2).min(o.env.len());
            let hi = (t + 3).min(o.env.len());
            o.env[lo..hi.max(lo)].iter().copied().fold(0.0, f32::max)
        })
        .collect()
}

fn zscore(x: &[f32]) -> Vec<f32> {
    let n = x.len().max(1) as f32;
    let mean = x.iter().sum::<f32>() / n;
    let sd = (x.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n).sqrt();
    x.iter().map(|v| if sd > 1e-9 { (v - mean) / sd } else { 0.0 }).collect()
}

/// Mean of `x` at each phase of a fold over `p` beats (`x` z-scored).
fn fold(x: &[f32], p: usize) -> Vec<f32> {
    let mut sum = vec![0f32; p];
    let mut cnt = vec![0f32; p];
    for (i, v) in x.iter().enumerate() {
        sum[i % p] += v;
        cnt[i % p] += 1.0;
    }
    sum.iter().zip(&cnt).map(|(s, c)| s / c.max(1.0)).collect()
}

/// How strongly `x` repeats every `p` beats: the largest phase mean of the fold (0 when nothing
/// stands out or the music is shorter than two folds).
fn fold_contrast(x: &[f32], p: usize) -> f32 {
    if p == 0 || x.len() < 2 * p {
        return 0.0;
    }
    fold(x, p).into_iter().fold(0.0, f32::max)
}

/// How far the weaker half of the beat grid sits below the stronger one: the gap between the
/// weakest of two phases of a 4-fold and the strongest of the other two, best pairing (accents
/// z-scored). Large when every other beat is an off-beat.
fn off_beat_gap(za: &[f32]) -> f32 {
    if za.len() < 8 {
        return 0.0;
    }
    let f = fold(za, 4);
    let even = f[0].min(f[2]) - f[1].max(f[3]);
    let odd = f[1].min(f[3]) - f[0].max(f[2]);
    even.max(odd)
}

/// Above this [`off_beat_gap`] every other beat is an off-beat: the grid is double time.
pub const DOUBLE_TIME_GAP: f32 = 0.4;
/// A grid slower than this is never called double time (the felt tempo would be under 65 BPM).
pub const DOUBLE_TIME_MIN_BPM: f64 = 130.0;
/// How much more a fold over 3 beats must stand out than one over 4 (or 2) to call the music 3/4.
const TRIPLE_MARGIN: f32 = 1.5;

/// Beats per bar and whether the grid is double time, from per-beat accents and chord changes and
/// the grid's tempo.
pub fn bar_of(accent: &[f32], novelty: &[f32], bpm: f64) -> (usize, bool) {
    let za = zscore(accent);
    let zn = zscore(novelty);
    let x: Vec<f32> = za.iter().zip(&zn).map(|(a, n)| a + n).collect();
    let double_time = bpm >= DOUBLE_TIME_MIN_BPM && off_beat_gap(&za) > DOUBLE_TIME_GAP;
    let (c2, c3, c4) = (fold_contrast(&x, 2), fold_contrast(&x, 3), fold_contrast(&x, 4));
    let triple = c3 > TRIPLE_MARGIN * c4.max(c2) && c3 > 0.3;
    let bar = if triple { 3 } else { 4 };
    if double_time { (bar * 2, true) } else { (bar, false) }
}

/// The downbeat's phase in a bar of `bar` beats: where the accents and the chord changes (both
/// z-scored) fold strongest; the first such phase on a tie, 0 for an empty grid.
pub fn downbeat_phase(accent: &[f32], novelty: &[f32], bar: usize) -> usize {
    if bar == 0 || accent.is_empty() {
        return 0;
    }
    let za = zscore(accent);
    let zn = zscore(novelty);
    let x: Vec<f32> = za.iter().zip(zn.iter().chain(std::iter::repeat(&0.0))).map(|(a, n)| a + n).collect();
    let f = fold(&x, bar);
    let mut best = 0;
    for (k, v) in f.iter().enumerate() {
        if *v > f[best] {
            best = k;
        }
    }
    best
}

/// Novelty of each beat: how unlike the beat before it is (1 - similarity), 0 for the first.
pub fn beat_novelty(sim: &[f32], m: usize) -> Vec<f32> {
    (0..m).map(|i| if i > 0 && sim.len() == m * m { 1.0 - sim[(i - 1) * m + i] } else { 0.0 }).collect()
}

/// Whether the analysis carries features this planner can use (per beat, a sane bar).
pub fn usable(a: &Analysis) -> bool {
    let m = a.beats.len();
    let f = &a.fit;
    m >= 2
        && f.level_db.len() == m
        && f.accent.len() == m
        && (2..=16).contains(&f.bar_beats)
        && a.sim.len() == m * m
        && a.period.is_finite()
        && a.period > 0.0
        && a.len > 0
}

// ------------------------------------------------------------------------------------- planning

/// Score lost per [`LEVEL_UNIT_DB`] that the levels around a joint differ.
const W_LEVEL: f32 = 0.2;
const LEVEL_UNIT_DB: f32 = 6.0;
const LEVEL_CAP: f32 = 3.0;
/// Score lost per earlier play of the stretch a backwards joint lands in.
const W_REPEAT: f32 = 0.08;
/// Score lost by a backwards joint that lands in the first [`INTRO_BARS`] bars.
const W_INTRO: f32 = 0.15;
const INTRO_BARS: usize = 2;
/// Score lost by a jump of half a bar, a quarter of a bar (a felt beat on a double-time grid), or
/// any other number of beats, against a whole number of bars.
const ALIGN_COST: [f32; 4] = [0.0, 0.12, 0.2, 0.3];
/// Score lost by a last joint that leaves the plan more than half a beat off the target.
const LONG_COST: f32 = 0.1;
/// Up to this many joints, each joint is chosen together with the best one after it.
const LOOKAHEAD_MAX_JOINTS: usize = 8;
/// Most joints a plan may use (as the stock planner).
const MAX_PLAN_JOINTS: usize = 1024;
/// The widest window (beats) a joint is looked for in when marks leave nothing in the usual one.
const WIDEST_WINDOW: usize = 64;

/// Whether the joint `from -> to` cuts one of the `keep` stretches or jumps forwards over one.
pub fn cuts_keep(keep: &[(i64, i64)], from: i64, to: i64) -> bool {
    keep.iter().any(|&(s, e)| (s < from && from < e) || (s < to && to < e) || (to > from && from <= s && to >= e))
}

/// Plan with bars, or `None` when the analysis carries no usable [`Features`] (the stock planner
/// then plans). The caller has refused an invalid period, an identity target and a target under
/// two minimum pieces.
pub fn plan(a: &Analysis, target: i64, params: Params) -> Option<Result<Plan, RemixError>> {
    if !usable(a) || target <= 0 {
        return None;
    }
    let xfade = (XFADE_S * a.sample_rate as f64).round() as i64;
    Some(Planner::new(a, Span { start: 0, end: a.len, target }, params, &[], 1.0).run().map(|pieces| Plan { pieces, xfade }))
}

/// A stretch of the source planned on its own (Fit music's marks split a track into these):
/// play from `start` to `end` of the source in `target` samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: i64,
    pub end: i64,
    pub target: i64,
}

/// The pieces of one [`Span`]: joints only on beats inside it, none inside a `keep` stretch or
/// jumping forwards over one. `bias` scales where the joints sit (1 = evenly spaced, as
/// [`plan`]; the choices try others). The caller has checked [`usable`], that the span needs a
/// joint (its length is more than half a beat off) and that it has room for two minimum pieces.
pub fn plan_span(a: &Analysis, span: Span, params: Params, keep: &[(i64, i64)], bias: f64) -> Result<Vec<Piece>, RemixError> {
    Planner::new(a, span, params, keep, bias).run()
}

/// One possible joint: leave the source at beat `i`, continue at beat `j`.
#[derive(Clone, Copy, Debug)]
struct Cand {
    tier: u8,
    /// The tier of the best joint after this one (0 for the last joint).
    next_tier: u8,
    score: f32,
    /// This joint's score plus the best next joint's.
    total: f32,
    err: i64,
    i: usize,
    j: usize,
}

impl Cand {
    fn beats(&self, o: &Cand) -> bool {
        (self.tier, self.next_tier, o.total.total_cmp(&self.total), self.err, self.i, self.j)
            < (o.tier, o.next_tier, self.total.total_cmp(&o.total), o.err, o.i, o.j)
    }
}

struct Planner<'a> {
    a: &'a Analysis,
    /// Output samples of the span.
    target: i64,
    /// Where the span starts and ends in the source.
    start: i64,
    end: i64,
    period: f64,
    min_piece: i64,
    half: i64,
    bar: usize,
    window: usize,
    joints: usize,
    /// How many times each beat has been played so far.
    played: Vec<u32>,
    /// Stretches no joint may cut or jump forwards over.
    keep: &'a [(i64, i64)],
    /// Scales the evenly spaced piece length (1 = even).
    bias: f64,
}

impl<'a> Planner<'a> {
    fn new(a: &'a Analysis, span: Span, params: Params, keep: &'a [(i64, i64)], bias: f64) -> Planner<'a> {
        let period = a.period;
        let min_piece = (MIN_PIECE_BEATS as f64 * period) as i64;
        let mut p = Planner {
            a,
            target: span.target,
            start: span.start,
            end: span.end,
            period,
            min_piece,
            half: ((period / 2.0) as i64).max(1),
            bar: a.fit.bar_beats,
            window: 1 + (7.0 * params.variations.clamp(0.0, 100.0) / 100.0).round() as usize,
            joints: 1,
            played: vec![0; a.beats.len()],
            keep,
            bias: if bias.is_finite() && bias > 0.0 { bias } else { 1.0 },
        };
        p.joints = p.joint_count(params);
        p
    }

    /// Joints: the Segments slider's count, but each must have at least a bar to jump, and none
    /// may make a piece shorter than the minimum; a long stretch adds joints until each backwards
    /// jump fits between the intro and the outro (as the stock planner).
    /// Source samples of the span.
    fn src_len(&self) -> i64 {
        self.end - self.start
    }

    fn joint_count(&self, params: Params) -> usize {
        let len = self.src_len();
        let need_bars = (self.target - len).abs() as f64 / self.period / self.bar as f64;
        let mut k = joints_for(params.segments).min(need_bars.floor().max(1.0) as usize);
        while k > 1 && self.target / (k as i64 + 1) < self.min_piece {
            k -= 1;
        }
        if self.target > len {
            let max_span = (len - 2 * self.min_piece).max(self.period as i64);
            while k < MAX_PLAN_JOINTS && ((self.target - len) as f64 / k as f64) > max_span as f64 * 0.9 && (self.target / (k as i64 + 2)) >= self.min_piece {
                k += 1;
            }
        }
        k
    }

    /// The end of the first [`INTRO_BARS`] bars of the span (a source position).
    fn intro(&self) -> i64 {
        let first = self.a.beats.partition_point(|&v| v < self.start);
        let k = (first + INTRO_BARS * self.bar).min(self.a.beats.len() - 1);
        self.a.beats[k]
    }

    /// Whether the joint `from -> to` cuts a kept stretch or jumps forwards over one.
    fn cuts_keep(&self, from: i64, to: i64) -> bool {
        cuts_keep(self.keep, from, to)
    }

    fn closest(&self, x: i64) -> usize {
        let b = &self.a.beats;
        let m = b.len();
        let i = b.partition_point(|&v| v < x).min(m - 1);
        if i > 0 && (x - b[i - 1]).abs() <= (b[i] - x).abs() { i - 1 } else { i }
    }

    fn run(mut self) -> Result<Vec<Piece>, RemixError> {
        let b = &self.a.beats;
        let mut pieces = Vec::new();
        let (mut src, mut out) = (self.start, 0i64);
        for jn in 0..self.joints {
            let left = (self.joints - jn) as i64;
            let look = self.joints <= LOOKAHEAD_MAX_JOINTS;
            // nothing in the window (marks in the way): look further, one joint at a time
            let mut found = self.choose(src, out, left, look, self.window);
            let mut w = self.window;
            while found.is_none() && w < WIDEST_WINDOW {
                w = (w * 2).min(WIDEST_WINDOW);
                found = self.choose(src, out, left, false, w);
            }
            let Some(c) = found else {
                return Err(RemixError::TargetTooShort);
            };
            pieces.push(Piece { src, len: b[c.i] - src });
            let from = b.partition_point(|&v| v < src);
            for p in &mut self.played[from..c.i] {
                *p = p.saturating_add(1);
            }
            out += b[c.i] - src;
            src = b[c.j];
        }
        pieces.push(Piece { src, len: self.end - src });
        Ok(pieces)
    }

    /// The best joint from source position `src` with `out` samples made and `left` joints to
    /// place (this one included). With `look`, a joint before the last is judged together with
    /// the best joint that can follow it, so the first joint does not leave the next one only bad
    /// choices (a loud stretch into a quiet outro, say).
    fn choose(&self, src: i64, out: i64, left: i64, look: bool, window: usize) -> Option<Cand> {
        let b = &self.a.beats;
        let m = b.len();
        let out_left = self.target - out;
        let even = if self.bias == 1.0 {
            out_left / (left + 1)
        } else {
            let lo = self.min_piece.min(out_left);
            ((out_left as f64 / (left + 1) as f64 * self.bias) as i64).clamp(lo, (out_left - self.min_piece).max(lo))
        };
        let span = (self.end - src - out_left) / left;
        // stretching: play on far enough that the jump back lands after the intro (a long first
        // piece, then the body loops), as long as the outro piece keeps its minimum
        let piece =
            if span < 0 { even.max(self.intro().saturating_sub(span).saturating_sub(src)).min(self.end - self.min_piece - src).max(even) } else { even };
        let ni = self.closest(src.saturating_add(piece));
        let reach = window + self.bar;
        let next_beats = ((piece as f64 / self.period).round().max(1.0) as usize).min(m);
        let mut best: Option<Cand> = None;
        for i in ni.saturating_sub(window)..=(ni + window).min(m - 1) {
            if b[i] - src < self.min_piece {
                continue;
            }
            let nj = self.closest(b[i] + span);
            for j in nj.saturating_sub(reach)..=(nj + reach).min(m - 1) {
                let new_out = out + (b[i] - src);
                let Some(mut c) = self.candidate(i, j, new_out, left, next_beats) else {
                    continue;
                };
                if look && left > 1 {
                    let Some(next) = self.choose(b[j], new_out, left - 1, false, window) else {
                        continue;
                    };
                    c.next_tier = next.tier;
                    c.total = c.score + next.score;
                }
                if best.as_ref().is_none_or(|o| c.beats(o)) {
                    best = Some(c);
                }
            }
        }
        best
    }

    /// The joint `i → j` with `new_out` samples made once it is taken, or `None` when it breaks a
    /// hard rule (piece lengths, direction, the length promise).
    fn candidate(&self, i: usize, j: usize, new_out: i64, left: i64, next_beats: usize) -> Option<Cand> {
        let b = &self.a.beats;
        if j == i || self.end - b[j] < self.min_piece || b[j] < self.start || b[i] > self.end || (b[j] > b[i]) != (self.target < self.src_len()) {
            return None;
        }
        if !self.keep.is_empty() && self.cuts_keep(b[i], b[j]) {
            return None;
        }
        let jump = i.abs_diff(j);
        let rest_src = self.end - b[j];
        let rem_out = self.target - new_out;
        let (tier, err) = if left == 1 {
            let err = (rem_out - rest_src).abs();
            if err > 2 * self.half {
                return None;
            }
            (u8::from(jump < self.bar), err)
        } else {
            (self.mid_tier(rest_src, rem_out, left, jump)?, 0)
        };
        let long = if err > self.half { LONG_COST } else { 0.0 };
        let score = self.score(i, j, next_beats) - ALIGN_COST[self.align(jump)] - long;
        Some(Cand { tier, next_tier: 0, score, total: score, err, i, j })
    }

    /// How well a jump of `jump` beats keeps the bar: 0 whole bars, 1 half bars, 2 quarter bars
    /// (a double-time grid's felt beats), 3 anything else.
    fn align(&self, jump: usize) -> usize {
        align_tier(self.bar, jump)
    }

    /// A joint before the last: 0 when it jumps at least a bar and leaves every later joint at
    /// least a bar to jump, 1 when it jumps at least a bar, 2 otherwise; `None` when the later
    /// joints could not keep the stock rule (each a beat or more, pieces of the minimum length).
    fn mid_tier(&self, rest_src: i64, rem_out: i64, left: i64, jump: usize) -> Option<u8> {
        if rem_out < left * self.min_piece {
            return None;
        }
        let rem = rest_src - rem_out;
        let dir = (self.src_len() - self.target).signum();
        if rem.signum() != dir {
            return None;
        }
        let later = (left - 1) as f64 * self.period * 0.75;
        if (rem.abs() as f64) < later {
            return None;
        }
        let roomy = rem.abs() as f64 >= later * self.bar as f64;
        Some(match (jump >= self.bar, roomy) {
            (true, true) => 0,
            (true, false) => 1,
            (false, _) => 2,
        })
    }

    fn score(&self, i: usize, j: usize, next_beats: usize) -> f32 {
        let mut s = self.a.jump_score(i, j) - W_LEVEL * (self.level_mismatch(i, j) / LEVEL_UNIT_DB).min(LEVEL_CAP);
        if j < i {
            let m = self.played.len();
            let stretch = &self.played[j..(j + next_beats).min(m)];
            let replays = stretch.iter().map(|&p| p as f32).sum::<f32>() / stretch.len().max(1) as f32;
            s -= W_REPEAT * replays;
            if j < INTRO_BARS * self.bar {
                s -= W_INTRO;
            }
        }
        s
    }

    /// Mean level difference (dB) of the beats around the joint: what plays after it against what
    /// would have played without it, and the same before it, over [`CONTEXT`] beats; the beats
    /// right at the joint count twice.
    fn level_mismatch(&self, i: usize, j: usize) -> f32 {
        level_mismatch(self.a, i, j)
    }
}

/// How well a jump of `jump` beats keeps a bar of `bar` beats: 0 whole bars, 1 half bars, 2
/// quarter bars (a double-time grid's felt beats), 3 anything else.
pub fn align_tier(bar: usize, jump: usize) -> usize {
    if bar == 0 || jump.is_multiple_of(bar) {
        0
    } else if bar.is_multiple_of(2) && jump.is_multiple_of(bar / 2) {
        1
    } else if bar.is_multiple_of(4) && bar >= 8 && jump.is_multiple_of(bar / 4) {
        2
    } else {
        3
    }
}

/// Mean level difference (dB) of the beats around the joint from beat `i` to beat `j`: what plays
/// after it against what would have played without it, and the same before it, over [`CONTEXT`]
/// beats; the beats right at the joint count twice. 0 without levels.
pub fn level_mismatch(a: &Analysis, i: usize, j: usize) -> f32 {
    let l = &a.fit.level_db;
    let m = l.len();
    let (mut s, mut n) = (0f32, 0f32);
    for k in 0..CONTEXT {
        let w = if k == 0 { 2.0 } else { 1.0 };
        if i + k < m && j + k < m {
            s += w * (l[i + k] - l[j + k]).abs();
            n += w;
        }
        if i > k && j > k {
            s += w * (l[i - 1 - k] - l[j - 1 - k]).abs();
            n += w;
        }
    }
    if n > 0.0 && s.is_finite() { s / n } else { 0.0 }
}

/// How good the joint from beat `i` to beat `j` is on its own, as this planner scores it: the
/// stock context similarity less the level and the bar costs (no repeat or intro costs, which
/// depend on the rest of the plan). About 0 to 1; 1 is a perfect match.
pub fn quality(a: &Analysis, i: usize, j: usize) -> f32 {
    let m = a.beats.len();
    if i >= m || j >= m || a.sim.len() != m * m {
        return 0.0;
    }
    let bar = if usable(a) { a.fit.bar_beats } else { 4 };
    let level = if a.fit.level_db.len() == m { W_LEVEL * (level_mismatch(a, i, j) / LEVEL_UNIT_DB).min(LEVEL_CAP) } else { 0.0 };
    a.jump_score(i, j) - level - ALIGN_COST[align_tier(bar, i.abs_diff(j))]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_find_the_strong_beat() {
        // accent every 4th beat, no chord changes: 4 beats a bar, not double time
        let acc: Vec<f32> = (0..64).map(|i| if i % 4 == 0 { 3.0 } else { 1.0 + (i % 2) as f32 * 0.1 }).collect();
        let nov = vec![0.0; 64];
        assert_eq!(bar_of(&acc, &nov, 150.0), (4, false));
        // every 3rd beat
        let acc: Vec<f32> = (0..63).map(|i| if i % 3 == 0 { 3.0 } else { 1.0 }).collect();
        assert_eq!(bar_of(&acc, &nov[..63], 120.0).0, 3);
        // every other beat weak (off-beats): double time
        let acc: Vec<f32> = (0..64).map(|i| if i % 2 == 0 { 2.0 } else { 0.5 }).collect();
        assert_eq!(bar_of(&acc, &nov, 150.0), (8, true));
        // ...but not at a slow grid
        assert_eq!(bar_of(&acc, &nov, 100.0), (4, false));
    }
}
