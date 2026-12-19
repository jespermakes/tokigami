//! Hyprcut: a fitted clip played with its own fade at each joint and a fade-out at the end
//! (Jesper Makes fork, wave 2, 16 Dec 2026). The stock render ([`crate::remix::render`]) uses
//! one crossfade length for every joint; Fit music lets the editor set one per joint and end on
//! a fade.
//!
//! Joint `k` (between piece `k` and `k + 1`, at output `J`) crossfades over
//! `[J - fades[k]/2, J + fades[k]/2)` with the stock equal-power gains; the last `end_fade`
//! output samples fade to silence on a quarter cosine. With every fade equal to the plan's
//! crossfade and no end fade the output is the stock render's, sample for sample. Fades that do
//! not fit the plan (one per joint, none negative, none longer than a piece beside it) are
//! ignored and the plan plays with its own crossfade.

use crate::remix::{Plan, render};

/// Whether `fades` (one per joint) fit `plan`: none negative, none longer than either piece
/// beside it, and every position the render reads fits in `i64`.
pub fn fades_fit(plan: &Plan, fades: &[i64]) -> bool {
    let k = plan.pieces.len().saturating_sub(1);
    if fades.len() != k {
        return false;
    }
    fades.iter().enumerate().all(|(j, &f)| {
        let (a, b) = (plan.pieces[j], plan.pieces[j + 1]);
        f >= 0 && f <= a.len && f <= b.len && a.src.checked_add(a.len).and_then(|e| e.checked_add(f)).is_some() && b.src.checked_sub(f).is_some()
    })
}

/// Output samples `[out0, out0 + n)` of `plan` with a crossfade of `fades[k]` at joint `k` and a
/// fade-out over the last `end_fade` samples (see the module documentation); `read` as for
/// [`render`].
pub fn render_faded(
    plan: &Plan,
    fades: &[i64],
    end_fade: i64,
    out0: i64,
    n: usize,
    channels: usize,
    read: &mut dyn FnMut(i64, usize) -> Vec<Vec<f32>>,
) -> Vec<Vec<f32>> {
    let custom = !fades.is_empty() && fades_fit(plan, fades);
    if !custom && end_fade <= 0 {
        return render(plan, out0, n, channels, read);
    }
    let mut out = if custom { joined(plan, fades, out0, n, channels, read) } else { render(plan, out0, n, channels, read) };
    let total = plan.len();
    let e = end_fade.min(total);
    if e > 0 {
        let f0 = total - e;
        let end = out0.saturating_add(n as i64);
        for o in f0.max(out0)..total.min(end) {
            let u = (o - f0) as f64 + 0.5;
            let g = (u / e as f64 * std::f64::consts::FRAC_PI_2).cos() as f32;
            let k = (o - out0) as usize;
            for ch in out.iter_mut() {
                ch[k] *= g;
            }
        }
    }
    out
}

/// The stock render's loop with the crossfade of each joint from `fades` (checked by the caller).
fn joined(plan: &Plan, fades: &[i64], out0: i64, n: usize, channels: usize, read: &mut dyn FnMut(i64, usize) -> Vec<Vec<f32>>) -> Vec<Vec<f32>> {
    let mut out = vec![vec![0f32; n]; channels];
    if !plan.is_playable() || out0.checked_add(n as i64).is_none() {
        return out;
    }
    let end = out0 + n as i64;
    let last = plan.pieces.len().saturating_sub(1);
    let mut d = 0i64;
    for (pi, p) in plan.pieces.iter().enumerate() {
        let (ds, de) = (d, d + p.len);
        d = de;
        let xi = if pi > 0 { fades[pi - 1] } else { 0 };
        let xo = if pi < last { fades[pi] } else { 0 };
        let (hi0, hi1) = (xi / 2, xi - xi / 2);
        let (ho0, ho1) = (xo / 2, xo - xo / 2);
        let fade_in = pi > 0 && xi > 0;
        let fade_out = pi < last && xo > 0;
        let s = if fade_in { ds - hi0 } else { ds };
        let e = if fade_out { de + ho1 } else { de };
        let (a, z) = (s.max(out0), e.min(end));
        if z <= a {
            continue;
        }
        let len = (z - a) as usize;
        let buf = read(p.src + (a - ds), len);
        for i in 0..len {
            let o = a + i as i64;
            let mut g = 1.0f64;
            if fade_in && o < ds + hi1 {
                let u = (o - (ds - hi0)) as f64 + 0.5;
                g *= (u / xi as f64 * std::f64::consts::FRAC_PI_2).sin();
            }
            if fade_out && o >= de - ho0 {
                let u = (o - (de - ho0)) as f64 + 0.5;
                g *= (u / xo as f64 * std::f64::consts::FRAC_PI_2).cos();
            }
            let g = g as f32;
            let k = (o - out0) as usize;
            for (c, dst) in out.iter_mut().enumerate() {
                let src = buf.get(c.min(buf.len().saturating_sub(1))).and_then(|ch| ch.get(i)).copied().unwrap_or(0.0);
                dst[k] += src * g;
            }
        }
    }
    out
}
