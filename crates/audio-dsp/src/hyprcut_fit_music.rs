//! Hyprcut: what Fit music shows of a track (Jesper Makes fork, wave 2, 16 Dec 2026): its bars,
//! its sections and the tempo fix, all from the stock remix analysis ([`crate::remix`]) and our
//! features ([`crate::hyprcut_fit_plan::Features`]), with no audio read again.
//!
//! ```text
//! bars:     every bar_beats-th beat from the downbeat phase (the felt bar: 6 or 8 grid beats
//!           when the grid runs at double time)
//! sections: Foote novelty at every bar: the beat self-similarity inside the 4 bars before and
//!           the 4 bars after, against across them; peaks above mean + 0.5 sd, at least 4 bars
//!           apart, at most 11. Named intro, A, B, C ... end: two sections get the same letter
//!           when their beats, side by side from their starts, are as alike as the most alike
//!           pairs of the track (top 40 % of the spread of all pair scores)
//! tempo:    half keeps every other beat (the stronger phase), double puts a beat between each
//!           two; the similarity, levels and accents are carried over, a jump of half an old beat
//!           scores half; the bar is rebuilt as the meter (3 or 4) of the new grid
//! ```
//!
//! Everything is deterministic and runs in well under a millisecond on a six-minute track,
//! except [`with_tempo`] `Double` (it builds a four times larger similarity matrix, a few ms).

use crate::hyprcut_fit_plan::{Features, beat_novelty, downbeat_phase, usable};
use crate::remix::{Analysis, RemixError};

/// The felt bar in grid beats and the downbeat phase (4 and 0 for an analysis without features).
pub fn bar_grid(a: &Analysis) -> (usize, usize) {
    if usable(a) { (a.fit.bar_beats, a.fit.bar_phase % a.fit.bar_beats) } else { (4, 0) }
}

/// Indices of the beats that start a bar.
pub fn bar_beats(a: &Analysis) -> Vec<usize> {
    let (bar, phase) = bar_grid(a);
    (0..a.beats.len()).filter(|i| i % bar == phase).collect()
}

/// Source positions (samples) where bars start.
pub fn bars(a: &Analysis) -> Vec<i64> {
    bar_beats(a).into_iter().map(|i| a.beats[i]).collect()
}

/// One section of the track: `name` (`intro`, `A`, `B` ... `end`) from `start` to `end` (samples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub name: String,
    pub start: i64,
    pub end: i64,
}

/// Bars on each side of a boundary that the novelty compares.
const KERNEL_BARS: usize = 4;
/// Shortest section, in bars.
const MIN_SECTION_BARS: usize = 4;
/// Most section boundaries.
const MAX_BOUNDARIES: usize = 10;

/// Mean similarity of the block rows `r0..r1`, columns `c0..c1` (0 for an empty block).
fn block(a: &Analysis, r0: usize, r1: usize, c0: usize, c1: usize) -> f32 {
    let m = a.beats.len();
    let (mut s, mut n) = (0f32, 0f32);
    for i in r0..r1.min(m) {
        let row = &a.sim[i * m..i * m + m];
        for v in &row[c0.min(m)..c1.min(m)] {
            s += v;
            n += 1.0;
        }
    }
    if n > 0.0 { s / n } else { 0.0 }
}

/// Mean similarity of the beats of two stretches laid side by side from their starts.
fn aligned(a: &Analysis, x0: usize, x1: usize, y0: usize, y1: usize) -> f32 {
    let m = a.beats.len();
    let n = (x1 - x0).min(y1 - y0);
    if n == 0 {
        return 0.0;
    }
    (0..n).map(|k| a.sim[(x0 + k) * m + y0 + k]).sum::<f32>() / n as f32
}

/// The sections of the track (see the module documentation). One section, `A`, for a track
/// without usable features or too short to split.
pub fn sections(a: &Analysis) -> Vec<Section> {
    let m = a.beats.len();
    let whole = || vec![Section { name: "A".into(), start: 0, end: a.len.max(0) }];
    if !usable(a) {
        return whole();
    }
    let (bar, _) = bar_grid(a);
    let starts = bar_beats(a);
    let l = KERNEL_BARS * bar;
    // novelty at each bar start with a full kernel on both sides
    let cand: Vec<(usize, f32)> = starts
        .iter()
        .copied()
        .filter(|&q| q >= l && q + l <= m)
        .map(|q| {
            let past = block(a, q - l, q, q - l, q);
            let fut = block(a, q, q + l, q, q + l);
            let across = block(a, q - l, q, q, q + l);
            (q, past + fut - 2.0 * across)
        })
        .collect();
    if cand.len() < 3 {
        return whole();
    }
    let n = cand.len() as f32;
    let mean = cand.iter().map(|c| c.1).sum::<f32>() / n;
    let sd = (cand.iter().map(|c| (c.1 - mean) * (c.1 - mean)).sum::<f32>() / n).sqrt();
    let floor = mean + 0.5 * sd;
    // local maxima over two bars on each side, strongest first
    let mut peaks: Vec<(usize, f32)> = cand
        .iter()
        .enumerate()
        .filter(|(k, c)| c.1 > floor && cand[k.saturating_sub(2)..(k + 3).min(cand.len())].iter().all(|o| o.1 <= c.1))
        .map(|(_, c)| *c)
        .collect();
    peaks.sort_by(|x, y| y.1.total_cmp(&x.1).then(x.0.cmp(&y.0)));
    let gap = MIN_SECTION_BARS * bar;
    let mut cuts: Vec<usize> = Vec::new();
    for (q, _) in peaks {
        if cuts.len() >= MAX_BOUNDARIES {
            break;
        }
        if q >= gap && m - q >= gap && cuts.iter().all(|&c| c.abs_diff(q) >= gap) {
            cuts.push(q);
        }
    }
    cuts.sort_unstable();
    // beat ranges of the sections
    let mut ranges = Vec::with_capacity(cuts.len() + 1);
    let mut s0 = 0;
    for &c in &cuts {
        ranges.push((s0, c));
        s0 = c;
    }
    ranges.push((s0, m));
    let names = name_sections(a, &ranges);
    ranges
        .iter()
        .zip(names)
        .map(|(&(b0, b1), name)| Section { name, start: if b0 == 0 { 0 } else { a.beats[b0] }, end: if b1 >= m { a.len } else { a.beats[b1] } })
        .collect()
}

/// Names for the sections (beat ranges): intro and end around lettered middles once there are
/// three or more, letters only below that.
fn name_sections(a: &Analysis, ranges: &[(usize, usize)]) -> Vec<String> {
    let n = ranges.len();
    let framed = n >= 3;
    let middle: Vec<usize> = if framed { (1..n - 1).collect() } else { (0..n).collect() };
    let score = |x: usize, y: usize| aligned(a, ranges[x].0, ranges[x].1, ranges[y].0, ranges[y].1);
    let mut all = Vec::new();
    for (k, &x) in middle.iter().enumerate() {
        for &y in &middle[k + 1..] {
            all.push(score(x, y));
        }
    }
    let lo = all.iter().copied().fold(f32::INFINITY, f32::min);
    let hi = all.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let same = |s: f32| if hi - lo < 0.02 { true } else { s >= lo + 0.6 * (hi - lo) };
    let mut letter: Vec<Option<usize>> = vec![None; n];
    let mut next = 0usize;
    for (k, &x) in middle.iter().enumerate() {
        let earlier = middle[..k].iter().find(|&&y| same(score(x, y))).and_then(|&y| letter[y]);
        letter[x] = Some(earlier.unwrap_or_else(|| {
            next += 1;
            next - 1
        }));
    }
    (0..n)
        .map(|k| {
            if framed && k == 0 {
                "intro".to_string()
            } else if framed && k == n - 1 {
                "end".to_string()
            } else {
                letter_name(letter[k].unwrap_or(0))
            }
        })
        .collect()
}

fn letter_name(k: usize) -> String {
    let base = char::from(b'A' + (k % 26) as u8);
    if k < 26 { base.to_string() } else { format!("{base}{}", k / 26 + 1) }
}

/// The tempo the beat grid is read at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tempo {
    /// Every other detected beat (the tracker counted twice the felt tempo).
    Half,
    /// As detected.
    #[default]
    Normal,
    /// A beat between each two detected ones (the tracker counted half the felt tempo).
    Double,
}

impl Tempo {
    pub fn parse(s: &str) -> Option<Tempo> {
        match s {
            "half" => Some(Tempo::Half),
            "normal" => Some(Tempo::Normal),
            "double" => Some(Tempo::Double),
            _ => None,
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Tempo::Half => "half",
            Tempo::Normal => "normal",
            Tempo::Double => "double",
        }
    }
}

/// Most cells a rebuilt similarity matrix may have (as the stock analysis).
const MAX_CELLS: usize = 4_000_000;

/// The meter (beats of a felt bar) of the analysis: 3 or 4.
fn meter(f: &Features) -> usize {
    let b = if f.double_time { f.bar_beats / 2 } else { f.bar_beats };
    if b == 3 { 3 } else { 4 }
}

fn power_mean_db(x: f32, y: f32) -> f32 {
    let p = |v: f32| 10f64.powf(f64::from(v) / 10.0);
    (10.0 * ((p(x) + p(y)) / 2.0).max(1e-12).log10()) as f32
}

/// The analysis read at `tempo`: beats, similarity, levels, accents and the bar rebuilt from `a`
/// (see the module documentation). `Normal` is a copy of `a`. Refuses an analysis without
/// usable features, too few beats to halve, or too many to double.
pub fn with_tempo(a: &Analysis, tempo: Tempo) -> Result<Analysis, RemixError> {
    if tempo == Tempo::Normal {
        return Ok(a.clone());
    }
    if !usable(a) {
        return Err(RemixError::TooShort);
    }
    let m = a.beats.len();
    let f = &a.fit;
    let (beats, sim, level_db, accent, period) = match tempo {
        Tempo::Half => {
            // the phase whose beats are accented more
            let sum = |p: usize| f.accent.iter().skip(p).step_by(2).sum::<f32>() / f.accent.iter().skip(p).step_by(2).count().max(1) as f32;
            let p = usize::from(sum(1) > sum(0));
            let idx: Vec<usize> = (p..m).step_by(2).collect();
            let n = idx.len();
            if n < 10 {
                return Err(RemixError::TooShort);
            }
            let mut sim = vec![0f32; n * n];
            for (x, &i) in idx.iter().enumerate() {
                for (y, &j) in idx.iter().enumerate() {
                    sim[x * n + y] = a.sim[i * m + j];
                }
            }
            let level = idx.iter().map(|&i| if i + 1 < m { power_mean_db(f.level_db[i], f.level_db[i + 1]) } else { f.level_db[i] }).collect();
            let acc = idx.iter().map(|&i| f.accent[i]).collect();
            (idx.iter().map(|&i| a.beats[i]).collect::<Vec<i64>>(), sim, level, acc, a.period * 2.0)
        }
        Tempo::Double => {
            let half = a.period / 2.0;
            // beat 2i is old beat i, beat 2i + 1 the point halfway to the next (after the last:
            // half a period on, inside the music)
            let mut beats = Vec::with_capacity(2 * m);
            let mut old = Vec::with_capacity(2 * m);
            for i in 0..m {
                beats.push(a.beats[i]);
                old.push((i, 0usize));
                let mid = match a.beats.get(i + 1) {
                    Some(&nx) => (a.beats[i] + nx) / 2,
                    None => a.beats[i] + half as i64,
                };
                if mid < a.len && mid > a.beats[i] {
                    beats.push(mid);
                    old.push((i, 1));
                }
            }
            let n = beats.len();
            if n.saturating_mul(n) > MAX_CELLS {
                return Err(RemixError::TooComplex);
            }
            let mut sim = vec![0f32; n * n];
            for (x, &(i, u)) in old.iter().enumerate() {
                let row = &a.sim[i * m..i * m + m];
                let dst = &mut sim[x * n..x * n + n];
                for (y, &(j, v)) in old.iter().enumerate() {
                    dst[y] = if u == v { row[j] } else { 0.5 * row[j] };
                }
            }
            let level = old.iter().map(|&(i, _)| f.level_db[i]).collect();
            let low = f.accent.iter().copied().fold(f32::INFINITY, f32::min);
            let acc = old.iter().map(|&(i, u)| if u == 0 { f.accent[i] } else { low }).collect();
            (beats, sim, level, acc, half)
        }
        Tempo::Normal => unreachable_normal(a),
    };
    let n = beats.len();
    let bar_beats = meter(f);
    let novelty = beat_novelty(&sim, n);
    let bar_phase = downbeat_phase(&accent, &novelty, bar_beats);
    let fit = Features { level_db, accent, bar_beats, double_time: false, bar_phase };
    Ok(Analysis { sample_rate: a.sample_rate, len: a.len, beats, period, bpm: 60.0 * f64::from(a.sample_rate) / period, sim, fit })
}

// `Normal` returns early; this arm only satisfies the match.
fn unreachable_normal(a: &Analysis) -> (Vec<i64>, Vec<f32>, Vec<f32>, Vec<f32>, f64) {
    (a.beats.clone(), a.sim.clone(), a.fit.level_db.clone(), a.fit.accent.clone(), a.period)
}
